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
        let said = Message(saying: "hi", in: "chat", by: me, after: last, answering: last)
        let another = Message(saying: "hi", in: "chat", by: me, after: said, answering: nil)
        for message in [said, another] {
            XCTAssertEqual(message.id.count, 32)
            XCTAssert(message.id.allSatisfy { "0123456789abcdef".contains($0) }, message.id)
            XCTAssertEqual(message.status, .sending)
            XCTAssert(message.outgoing)
        }
        XCTAssertNotEqual(said.id, another.id)
        XCTAssertGreaterThan(said.receivedAt, last.receivedAt)
        XCTAssertGreaterThan(another.receivedAt, said.receivedAt)
        XCTAssertEqual(said.body, .text(text: "hi", replyTo: "1"))
        XCTAssertEqual(another.body, .text(text: "hi", replyTo: nil))
        XCTAssertNil(another.reply)

        let quote = try XCTUnwrap(said.reply)
        XCTAssertEqual(quote.messageId, "1")
        XCTAssertEqual(quote.senderUsername, "bob")
        XCTAssertEqual(quote.picture, picture(0))
        let own = try XCTUnwrap(Message(saying: "hi", in: "chat", by: me, after: said, answering: said).reply)
        XCTAssertEqual(own.senderUsername, "You")
        XCTAssertEqual(own.preview, "hi")
        XCTAssertNil(own.picture)
    }

    private func text(_ number: Int) -> Message { message(number, .text(text: "hi", replyTo: nil)) }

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
            durationMs: nil, loudness: Data(), width: 4, height: 3, album: Album(id: "trip", index: UInt32(place), count: 4)
        )
    }
}
