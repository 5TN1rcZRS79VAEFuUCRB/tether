import UIKit
import XCTest

@testable import Tether

/// Which messages are shown with which, as more of a chat loads.
final class RowsTests: XCTestCase {
    /// When the oldest one loaded is in the middle of an album, or of several
    /// deleted, it has no row of its own once the ones before it are there.
    func testOldestInTheMiddle() {
        let album = (4..<8).map { message($0, .attachment(attachment: picture($0 - 4))) }
        let deleted = (4..<8).map { message($0, .deleted) }
        for middle in [album, deleted] {
            let all = (0..<4).map { text($0) } + middle + (8..<12).map { text($0) }
            let page = shownMessages(all.suffix(6), newFrom: nil, all: false).map(\.id)
            let rows = shownMessages(all, newFrom: nil, all: true).map(\.id)
            XCTAssertEqual(page, ["6", "8", "9", "10", "11"])
            XCTAssertEqual(rows, ["0", "1", "2", "3", "4", "8", "9", "10", "11"])
            XCTAssertEqual(rowShowing("6", in: all, newFrom: nil), "4")
            for message in all { XCTAssert(rows.contains(rowShowing(message.id, in: all, newFrom: nil)), message.id) }
        }
    }

    /// The line over what's new starts another run of deleted ones.
    func testLineInTheMiddle() {
        let all = (0..<6).map { message($0, .deleted) }
        XCTAssertEqual(shownMessages(all, newFrom: "3", all: true).map(\.id), ["0", "3"])
        XCTAssertEqual(rowShowing("2", in: all, newFrom: "3"), "0")
        XCTAssertEqual(rowShowing("5", in: all, newFrom: "3"), "3")
    }

    /// What you say is in the chat before it's stored: under the id it'll have, after everything else.
    func testWhatYouSayIsThereAtOnce() throws {
        let me = Account(userId: "me", username: "robin", deviceId: "phone", serverUrl: "https://example.org")
        var last = message(1, .attachment(attachment: picture(0)))
        // Its sender's clock is an hour ahead.
        last.receivedAt = Int64(Date.now.timeIntervalSince1970 * 1000) + 3_600_000
        let said = Message(saying: "hi :toast:", [toast], in: "chat", by: me, after: last, answering: last)
        let another = Message(saying: "hi", [], in: "chat", by: me, after: said, answering: nil)
        for message in [said, another] {
            XCTAssertEqual(message.id.count, 32)
            XCTAssert(message.id.allSatisfy { "0123456789abcdef".contains($0) }, message.id)
            XCTAssertEqual(message.status, .sending)
            XCTAssert(message.outgoing)
        }
        XCTAssertNotEqual(said.id, another.id)
        XCTAssertGreaterThan(said.receivedAt, last.receivedAt)
        XCTAssertGreaterThan(another.receivedAt, said.receivedAt)
        XCTAssertEqual(said.body, .text(text: "hi :toast:", replyTo: "1", emojis: [toast]))
        XCTAssertEqual(another.body, .text(text: "hi", replyTo: nil, emojis: []))
        XCTAssertNil(another.reply)

        let quote = try XCTUnwrap(said.reply)
        XCTAssertEqual(quote.messageId, "1")
        XCTAssertEqual(quote.senderUsername, "bob")
        XCTAssertEqual(quote.picture, picture(0))
        let own = try XCTUnwrap(Message(saying: "hi", [], in: "chat", by: me, after: said, answering: said).reply)
        XCTAssertEqual(own.senderUsername, "You")
        XCTAssertEqual(own.preview, "hi :toast:")
        XCTAssertNil(own.picture)
    }

    /// So are pictures and files: what's written goes with the last of them, and what they answer with the first.
    @MainActor
    func testWhatYouPickIsThereAtOnce() throws {
        let me = Account(userId: "me", username: "robin", deviceId: "phone", serverUrl: "https://example.org")
        let photo = UIGraphicsImageRenderer(size: CGSize(width: 40, height: 30)).image { _ in }
        let picked = [
            Picks.Ready(file: try Outgoing(photo: photo), preview: photo), Picks.Ready(file: try Outgoing(text: "a log"), preview: nil),
            Picks.Ready(file: try Outgoing(photo: photo), preview: photo),
        ]
        defer { for one in picked { one.file.delete() } }
        func messages(_ files: ArraySlice<Picks.Ready>, _ text: String) -> [Message] {
            Going(text: text, emojis: [toast], answered: self.text(1), files: files.map { ($0, nil) }, start: Hops.Start(at: .zero))
                .messages(in: "chat", by: me, after: self.text(1))
        }
        func files(_ messages: [Message]) -> [Attachment] {
            messages.compactMap { if case .attachment(let file) = $0.body { file } else { nil } }
        }

        let all = messages(picked[...], "look")
        XCTAssertEqual(Set(all.map(\.id)).count, 3)
        for message in all {
            XCTAssertEqual(message.id.count, 32)
            XCTAssertEqual(message.status, .sending)
            XCTAssert(message.outgoing && message.made)
        }
        for (one, next) in zip([text(1)] + all, all) { XCTAssertGreaterThan(next.receivedAt, one.receivedAt) }
        XCTAssertEqual(all.map { $0.reply?.messageId }, ["1", nil, nil])
        let made = files(all)
        XCTAssertEqual(made.map(\.caption), [nil, nil, "look"])
        XCTAssertEqual(made.map(\.emojis), [[], [], [toast]])
        XCTAssertEqual(made.map(\.name), ["Photo.jpg", "Pasted text.txt", "Photo.jpg"])
        XCTAssertEqual(made.map(\.size)[1], 5)
        XCTAssertEqual(made.map(\.width), [UInt32(40 * photo.scale), nil, UInt32(40 * photo.scale)])
        XCTAssertEqual(made.compactMap { $0.album?.index }, [0, 1, 2])
        XCTAssertEqual(Set(made.map { $0.album?.id }).count, 1)
        XCTAssertEqual(made[0].album?.count, 3)
        // They're one row, and stay that when they're stored.
        XCTAssertEqual(shownMessages([text(1)] + all, newFrom: nil, all: true).map(\.id), ["1", all[0].id])
        XCTAssertEqual(Set(made.map(\.fileId)).count, 3)

        let alone = messages(picked[..<1], "")
        XCTAssertEqual(alone.count, 1)
        XCTAssertNil(files(alone)[0].album)
        XCTAssertNil(files(alone)[0].caption)
        // What's too long for a message goes as another file, which nobody has made yet.
        let long = String(repeating: "word ", count: 13_000)
        XCTAssertEqual(files(messages(picked[..<1], long)).map(\.caption), [nil])
        XCTAssertEqual(messages([], long), [])
        XCTAssertEqual(messages([], "hi").map(\.body), [.text(text: "hi", replyTo: "1", emojis: [toast])])

        // The picture that's there doesn't go when the file is another one.
        Thumbnails.keep(photo, for: made[0])
        var stored = made[0]
        (stored.key, stored.sha256) = (Data([1]), Data([2]))
        XCTAssertFalse(stored.made)
        XCTAssertNil(Thumbnails.known(stored))
        Thumbnails.keep(made[0], as: stored)
        XCTAssertIdentical(Thumbnails.known(stored), photo)
        XCTAssertNil(Thumbnails.known(made[2]))
    }

    /// Those that couldn't be sent are there to be sent again, but not when some of them have gone.
    @MainActor
    func testWhatCantBeSentComesBack() throws {
        let model = AppModel()
        let picks = model.picks("chat")
        let files = try ["one", "two"].map { Picks.Ready(file: try Outgoing(text: $0), preview: nil) }
        let later = Picks.Ready(file: try Outgoing(text: "three"), preview: nil)
        XCTAssert(picks.giveBack([later]))
        XCTAssert(picks.giveBack(files))
        XCTAssertEqual(picks.ready.map(\.id), files.map(\.id) + [later.id])

        let taken = picks.take()
        XCTAssertEqual(taken.map(\.id), files.map(\.id) + [later.id])
        XCTAssertFalse(picks.any)
        // The core has read that one, so it's sent, or will be.
        taken[1].file.delete()
        XCTAssertFalse(picks.giveBack(taken))
        XCTAssertFalse(picks.any)
        for one in taken { one.file.delete() }
    }

    /// All the way down a chat the line goes on from what it was like just above: at whatever height the chat is cut off,
    /// where one writes can go on from there.
    @MainActor
    func testTheLineIsWholeAllTheWayDown() throws {
        let (mine, bob) = (Hue(3), Hues.of("bob"))
        XCTAssertNotEqual(mine, bob)
        var all = (0..<9).map { text($0) }
        all[3] = message(3, .call(callId: "call", video: false, ended: true, text: "Call", missed: false))
        for number in [2, 5, 6, 8] { (all[number].outgoing, all[number].senderUserId, all[number].senderUsername) = (true, "me", "robin") }
        // A day later.
        for number in 5..<9 { (all[number].sentAt, all[number].receivedAt) = (all[number].sentAt + 86_400_000, all[number].receivedAt + 86_400_000) }
        all.append(message(9, .call(callId: "another", video: false, ended: true, text: "Call", missed: false)))
        all.append(message(10, .notice(text: "Something happened")))
        for number in 9...10 { (all[number].sentAt, all[number].receivedAt) = (all[8].sentAt + 1, all[8].receivedAt + 1) }
        let rows = shownMessages(all, newFrom: "7", all: true)
        XCTAssertEqual(rows.count, 11)
        XCTAssertEqual(rows.filter(\.marked).map(\.id), ["0", "5", "7"])
        let high = 140.0
        var before: LineAt?
        var (most, least, colours) = (0.0, 0.0, Set<CGColor>())
        for number in rows.indices {
            for y in stride(from: 0, to: high, by: 0.1) {
                let own = rows[number].line(at: y, of: high, mine: mine, other: bob)
                guard let line = own ?? (number > 0 ? rows[number - 1].line(at: high + y, of: high, mine: mine, other: bob) : nil) else {
                    XCTAssertEqual(number, 0, "nothing's over the first one")
                    continue
                }
                if let before {
                    XCTAssertEqual(line.aside, before.aside, accuracy: 0.1, "\(number) \(y)")
                    for (one, other) in zip(line.colour.components ?? [], before.colour.components ?? []) {
                        XCTAssertEqual(one, other, accuracy: 0.03, "\(number) \(y)")
                    }
                }
                (most, least) = (max(most, line.aside), min(least, line.aside))
                colours.insert(line.colour)
                before = line
            }
        }
        // Through both of everybody's.
        for tone in [mine.first, mine.second, bob.first, bob.second] {
            XCTAssertTrue(colours.contains { $0.looks(like: tone) }, "\(tone)")
        }
        XCTAssertGreaterThan(most - least, Strand.aside)
        // It ends upright, in your second colour: beside where you write it goes on to the first.
        let end = try XCTUnwrap(rows.last?.line(at: high + Strand.end, of: high, mine: mine, other: bob))
        XCTAssertEqual(end.aside, 0, accuracy: 0.01)
        assertSame(end.colour, mine.second)
    }

    /// Beside a few in a row it goes from one colour to the other, there and back. That stays as it is when it turns out that
    /// they weren't the first ones in a row, and when more of them come.
    func testTheLineGoesThereAndBackBesideAFewInARow() {
        let shown = (3...7).map { text($0) }
        var before = shownMessages(shown, newFrom: nil, all: false)
        XCTAssertEqual(before.map(\.tie.back), [false, true, false, true, false])
        for older in 1...3 {
            let all = ((3 - older)..<3).map { text($0) } + shown + [text(8)]
            let after = shownMessages(all, newFrom: nil, all: true).bending(like: before)
            let now = Dictionary(uniqueKeysWithValues: after.map { ($0.id, $0.tie.back) })
            for row in before where row.id != "8" { XCTAssertEqual(now[row.id], row.tie.back, "\(older): \(row.id)") }
            for (one, other) in zip(after, after.dropFirst()) { XCTAssertNotEqual(one.tie.back, other.tie.back) }
            XCTAssertEqual(shownMessages(all, newFrom: nil, all: true).bending(like: after), after)
            before = after
        }
    }

    /// While a row gets higher, what's under it is there sooner than the row's own end. The line goes on until there.
    @MainActor
    func testTheLineReachesWhatsUnderAGrowingRow() {
        for (high, there) in [(100.0, 126.0), (108, 134), (80, 126), (300, 138)] {
            let line = StrandCurve(bend: Bend(Tie(below: 26)), from: 37, start: 56, high: high)
            XCTAssertEqual(line.path(in: CGRect(x: 0, y: 0, width: 56, height: 100)).boundingRect.maxY, there, accuracy: 0.01)
        }
    }

    /// Beside where one writes, it goes from there to its place over your picture, and through your second colour to the first.
    @MainActor
    func testTheLineGoesBackToItsPlace() throws {
        let view = StrandEndView(Hue(3), half: 19)
        view.frame = CGRect(x: 0, y: 0, width: 56, height: 40)
        view.layoutIfNeeded()
        func box() throws -> CGRect { try XCTUnwrap((view.layer.mask as? CAShapeLayer)?.path?.boundingBoxOfPath) }
        func assertGoes(_ stops: [(Double, Tone)], line: UInt = #line) throws {
            let layer = try XCTUnwrap(view.layer as? CAGradientLayer)
            let (colours, places) = (try XCTUnwrap(layer.colors as? [CGColor]), try XCTUnwrap(layer.locations))
            XCTAssertEqual(colours.count, stops.count, line: line)
            for (number, (place, tone)) in stops.enumerated() {
                assertSame(colours[number], tone, line: line)
                XCTAssertEqual(places[number].doubleValue, place, accuracy: 0.001, line: line)
            }
        }
        let mine = Hue(3)
        XCTAssertEqual(try box(), CGRect(x: Strand.x, y: 0, width: 0, height: 40))
        // At the end of a chat it has the second already.
        try assertGoes([(0, mine.second), (0, mine.second), (21.0 / 40, mine.first)])
        view.goOn(from: LineAt(aside: -5, colour: Hue(16).first.cg), eased: false)
        XCTAssertEqual(try box(), CGRect(x: Strand.x - 5, y: 0, width: 5, height: 40))
        try assertGoes([(0, Hue(16).first), (0.45 * 21 / 40, mine.second), (21.0 / 40, mine.first)])
        view.frame.size.height = 90
        view.layoutIfNeeded()
        XCTAssertEqual(try box().height, 90)
        try assertGoes([(0, Hue(16).first), (0.45 * 71 / 90, mine.second), (71.0 / 90, mine.first)])
        view.goOn(from: nil, eased: false)
        XCTAssertEqual(try box().width, 0)
        try assertGoes([(0, mine.second), (0, mine.second), (71.0 / 90, mine.first)])
    }

    private func text(_ number: Int) -> Message { message(number, .text(text: "hi", replyTo: nil, emojis: [])) }

    private let toast = CustomEmoji(id: "1", name: "toast")

    private func message(_ number: Int, _ body: MessageBody) -> Message {
        let time = 1_700_000_000_000 + Int64(number) * 1000
        return Message(
            id: "\(number)", conversationId: "chat", senderUserId: "bob", senderUsername: "bob", outgoing: false, sentAt: time,
            receivedAt: time, body: body, preview: "", status: .received, edited: false, reactions: [], seenBy: 0, readers: [],
            reply: nil, link: nil, uploaded: nil
        )
    }

    private func picture(_ place: Int) -> Attachment {
        Attachment(
            blobId: "", key: Data(), sha256: Data(), size: 1, mime: "image/jpeg", name: "Photo.jpg", caption: nil, voice: false,
            durationMs: nil, loudness: Data(), width: 4, height: 3, album: Album(id: "trip", index: UInt32(place), count: 4), emojis: []
        )
    }
}
