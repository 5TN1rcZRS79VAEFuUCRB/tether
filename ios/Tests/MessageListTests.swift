import SwiftUI
import UIKit
import XCTest

@testable import Tether

/// The chat's list as it's really shown. Where its rows ought to be is up to `ScrollingTests`. This looks where they are,
/// at every picture.
@MainActor
final class MessageListTests: XCTestCase {
    private var window: UIWindow!
    private var eyes: Watcher!
    private var dice = Dice(state: 3)
    private var made = 0

    /// However many there are, and however high: from the first picture on, its end is where the list ends.
    func testOpensAtItsEnd() async throws {
        for count in [1, 3, 12, 60, 400] {
            try show(Chat(rows(count)))
            var ends: [CGFloat] = []
            eyes.each = { ends.append($0.short ?? .infinity) }
            await wait(0.6)
            XCTAssertGreaterThan(ends.count, 3)
            XCTAssertLessThan(ends.map(abs).max() ?? .infinity, 0.6, "of \(count): \(ends.prefix(5))")
            XCTAssertLessThan(eyes.hole, 1, "of \(count): \(eyes.worst)")
        }
    }

    func testOpensAtWhatsNew() async throws {
        try show(Chat(rows(200), opensAt: .upper("150")))
        var tops: [CGFloat] = []
        eyes.each = { tops.append($0.top("150") ?? .infinity) }
        await wait(0.6)
        XCTAssertGreaterThan(tops.count, 3)
        for top in tops { XCTAssertEqual(top, 0.12 * Self.high, accuracy: 0.6) }
        XCTAssertLessThan(eyes.hole, 1, eyes.worst)
    }

    /// Wanted somewhere before there's anything to see: it isn't shown anywhere else first.
    func testOpensWhereItsWanted() async throws {
        let chat = Chat(rows(200))
        chat.place.show("70")
        try show(chat)
        var tops: [CGFloat] = []
        eyes.each = { tops.append($0.top("70") ?? .infinity) }
        await wait(0.6)
        XCTAssertGreaterThan(tops.count, 3)
        for top in tops { XCTAssertEqual(top, tops[0], accuracy: 0.6) }
        XCTAssertLessThan(tops[0], Self.high)
        XCTAssertLessThan(eyes.hole, 1, eyes.worst)
    }

    /// What comes pushes the rest up, and nothing ever goes down for it.
    func testNewOnesComeInAtItsEnd() async throws {
        let chat = try show(Chat(rows(60)))
        await wait(0.4)
        var down: CGFloat = 0, most = "", before: Picture?
        eyes.each = { picture in
            // What's under the last one makes room for the next, though, and the list only follows then.
            for row in picture.rows where row.id != "end" {
                guard let was = before?.top(row.id), row.top - was > down else { continue }
                (down, most) = (row.top - was, row.id)
            }
            before = picture
        }
        for wait in [0.5, 0.05, 0.1, 0.3, 0.02, 0.02, 0.02] {
            withAnimation(.snappy(duration: 0.25)) { chat.rows += rows(1) }
            await self.wait(wait)
        }
        for _ in 0..<5 {
            chat.rows += rows(2)
            await wait(0.08)
        }
        await wait(1)
        XCTAssertLessThan(down, 1, most)
        XCTAssertLessThan(eyes.hole, 4, eyes.worst)
        XCTAssertEqual(try XCTUnwrap(before?.short), 0, accuracy: 0.6)
        XCTAssertNotNil(before?.top(chat.rows.last!.id))
    }

    /// Further up, whatever comes, goes or grows out of sight, nothing that shows moves.
    func testNothingMovesFurtherUp() async throws {
        let chat = try show(Chat(rows(300)))
        chat.place.show("150")
        await wait(1.2)
        let there = try XCTUnwrap(eyes.see())
        var strayed: CGFloat = 0, most = ""
        eyes.each = { picture in
            for row in picture.rows {
                guard let was = there.top(row.id), abs(row.top - was) > strayed else { continue }
                (strayed, most) = (abs(row.top - was), row.id)
            }
        }
        // Right over what shows, and right under it.
        let shown = chat.rows.indices.filter { there.top(chat.rows[$0].id) != nil }
        let (first, last) = try (XCTUnwrap(shown.first), XCTUnwrap(shown.last))
        withAnimation(.snappy(duration: 0.25)) { chat.rows += rows(3) }
        await wait(0.3)
        withAnimation(.snappy(duration: 0.25)) { chat.rows[first - 1].high += 130 }
        await wait(0.4)
        chat.rows[last + 1].high = 5
        await wait(0.1)
        chat.grown[chat.rows[first - 2].id] = 60
        await wait(0.4)
        chat.rows.remove(at: first - 1)
        await wait(0.1)
        chat.rows.insert(contentsOf: rows(100), at: 0)
        await wait(0.4)
        chat.rows.removeLast(40)
        await wait(0.4)
        XCTAssertLessThan(strayed, 0.6, most)
        XCTAssertLessThan(eyes.hole, 1, eyes.worst)
        XCTAssertTrue(chat.place.away)
        XCTAssertFalse(chat.place.atEnd)
    }

    /// The keyboard pushes everything up with it, and takes it down again.
    func testTheKeyboardCoversNothing() async throws {
        let chat = try show(Chat(rows(100)))
        await wait(0.4)
        var slipped: CGFloat = 0
        for (spot, id) in [("its end", "end"), ("further up", "40")] {
            if id != "end" {
                chat.place.show(id)
                await wait(1)
            }
            // What's at the lower edge stays there.
            let there = try XCTUnwrap(eyes.see()), low = try XCTUnwrap(there.rows.last { $0.top < there.high - 5 })
            slipped = 0
            eyes.each = { picture in
                let far = picture.rows.first { $0.id == low.id }.map { ($0.top - picture.high) - (low.top - there.high) }
                slipped = max(slipped, far.map(abs) ?? .infinity)
            }
            for high in [300, 260, 0] {
                withAnimation(.easeOut(duration: 0.25)) { chat.keyboard = CGFloat(high) }
                await wait(0.5)
            }
            eyes.each = nil
            XCTAssertLessThan(slipped, 1.1, spot)
        }
        XCTAssertLessThan(eyes.hole, 1.5, eyes.worst)
    }

    /// A row that's being changed isn't covered either.
    func testTheKeyboardDoesntCoverWhatsChanged() async throws {
        let chat = try show(Chat(rows(100, high: 90)))
        chat.place.show("50")
        await wait(1)
        let low = try XCTUnwrap(eyes.see()?.rows.last { $0.end < Self.high })
        chat.kept = low.id
        chat.keyboard = 300
        await wait(0.5)
        XCTAssertLessThan(try XCTUnwrap(eyes.see()?.rows.first { $0.id == low.id }).end, Self.high - 300 + 0.6)
        // Wherever it's scrolled to, it's still there: somebody is writing in it.
        chat.place.goToEnd()
        await wait(1)
        XCTAssertTrue(Mark.all.contains { $0.id == low.id && $0.window != nil })
        chat.kept = nil
        await wait(0.3)
        XCTAssertFalse(Mark.all.contains { $0.id == low.id && $0.window != nil })
    }

    /// "Read" comes under one, a picture is there now: its end stays where it is, and so does what's further up.
    func testARowGrowsByItself() async throws {
        let chat = try show(Chat(rows(100)))
        await wait(0.6)
        chat.grown["97"] = 40
        await wait(0.6)
        XCTAssertEqual(try XCTUnwrap(eyes.see()?.short), 0, accuracy: 0.6)
        chat.place.show("50")
        await wait(1)
        let there = try XCTUnwrap(eyes.see())
        // The first one that begins in there stays where it is, and the rest makes room.
        let rows = there.rows.filter { $0.top >= 0 }
        chat.grown[rows[1].id] = 40
        await wait(0.6)
        let then = try XCTUnwrap(eyes.see())
        XCTAssertEqual(try XCTUnwrap(then.top(rows[0].id)), rows[0].top, accuracy: 0.6)
        XCTAssertEqual(try XCTUnwrap(then.top(rows[1].id)), rows[1].top, accuracy: 0.6)
        if let next = then.top(rows[2].id) { XCTAssertEqual(next, rows[2].top + 40, accuracy: 0.6) }
        XCTAssertLessThan(eyes.hole, 4, eyes.worst)
    }

    func testGoesWhereItsWanted() async throws {
        let chat = try show(Chat(rows(300)))
        await wait(0.4)
        XCTAssertTrue(chat.place.atEnd)
        for id in ["20", "280", "150", "145"] {
            chat.place.show(id)
            await wait(0.9)
            let row = try XCTUnwrap(eyes.see()?.rows.first { $0.id == id }, id)
            XCTAssertEqual((row.top + row.end) / 2, Self.high / 2, accuracy: 1, id)
        }
        XCTAssertTrue(chat.place.away)
        XCTAssertFalse(chat.place.atEnd)
        // Before one is there, it's waited for.
        let wanted = rows(1)[0]
        chat.place.show(wanted.id)
        await wait(0.3)
        chat.rows.insert(wanted, at: 5)
        await wait(0.9)
        XCTAssertNotNil(eyes.see()?.top(wanted.id))
        chat.place.goToEnd()
        await wait(0.9)
        XCTAssertEqual(try XCTUnwrap(eyes.see()?.short), 0, accuracy: 0.6)
        XCTAssertTrue(chat.place.atEnd)
        XCTAssertFalse(chat.place.away)
        XCTAssertLessThan(eyes.hole, 1.5, eyes.worst)
        XCTAssertTrue(isInOrder(chat), "read out in another order than they're shown")
        // UIKit takes what lies outside of the view it's in for out of sight, and nobody gets to hear of it.
        let holds = try XCTUnwrap(holds)
        for row in holds.subviews where !row.isHidden { XCTAssertTrue(holds.bounds.insetBy(dx: -1, dy: -1).contains(row.frame), "\(row.frame) in \(holds.bounds)") }
        XCTAssertEqual(holds.frame, holds.bounds)
    }

    /// The display does the gliding there. What it passes shows until it's past.
    func testShowsWhatsOnTheWayToItsEnd() async throws {
        let chat = try show(Chat(rows(300)))
        await wait(0.4)
        for far: CGFloat in [400, 1000, 1500, 1900, 2400, 4000] {
            var left = far
            let there = try XCTUnwrap(chat.rows.last { row in
                left -= row.high
                return left < 0
            })
            chat.place.show(there.id)
            await wait(0.9)
            XCTAssertFalse(chat.place.ends)
            chat.place.goToEnd()
            await wait(1.1)
            XCTAssertEqual(try XCTUnwrap(eyes.see()?.short), 0, accuracy: 0.6)
            XCTAssertLessThan(eyes.hole, 1.5, "\(Int(far)): \(eyes.worst)")
        }
    }

    /// What you've written sets out from there, and never goes back. It's where it belongs as soon as the chat is.
    func testYourWordsFlyToTheirPlace() async throws {
        let chat = try show(Chat(rows(60)))
        await wait(0.4)
        // The next one while the first is still on its way, too.
        for pause in [0.15, 0.15, 1] {
            let (id, eyes) = (write(in: chat), try XCTUnwrap(eyes))
            var ways: [CGRect] = [], shown: [Double] = []
            eyes.each = { _ in
                eyes.find("copy of \(id)").map { ways.append($0) }
                if !ways.isEmpty { shown.append(eyes.shows("copy of \(id)") + eyes.shows("words of \(id)")) }
            }
            await wait(pause)
            let first = try XCTUnwrap(ways.first)
            XCTAssertEqual(first.minX, Self.written.x, accuracy: 8)
            XCTAssertEqual(first.minY, Self.written.y, accuracy: 12)
            for (one, next) in zip(ways, ways.dropFirst()) {
                XCTAssertLessThan(next.minY, one.minY + 0.6)
                XCTAssertLessThan(next.minX, one.minX + 0.6)
            }
            for sum in shown { XCTAssertEqual(sum, 1, accuracy: 0.01, "once, in every picture") }
            guard pause > 0.5, let last = ways.last, let row = eyes.find(id) else { continue }
            XCTAssertEqual(last.minX, 56, accuracy: 1)
            XCTAssertEqual(last.minY, row.minY, accuracy: 1)
            XCTAssertEqual(last.width, 121, accuracy: 0.6, "as wide as its place, and a bit")
            XCTAssertGreaterThan(shown.count, ways.count)
        }
        XCTAssertFalse(chat.rows.contains { $0.flies })
        XCTAssertFalse(Mark.all.contains { $0.id.hasPrefix("copy") && $0.window != nil })
        XCTAssertLessThan(eyes.hole, 4, eyes.worst)
    }

    /// With a finger on the list they go along with the rows, and do the rest of their way there.
    func testAFingerTakesYourWordsAlong() async throws {
        let chat = try show(Chat(rows(60)))
        await wait(0.4)
        let id = write(in: chat)
        await wait(0.12)
        let (list, eyes) = (try XCTUnwrap(list), try XCTUnwrap(eyes))
        func apart() -> CGFloat? {
            guard let copy = eyes.find("copy of \(id)"), let row = eyes.find(id) else { return nil }
            return copy.minY - row.minY
        }
        var ways = [try XCTUnwrap(apart())], shown: [Double] = []
        XCTAssertGreaterThan(ways[0], 3)
        list.delegate?.scrollViewWillBeginDragging?(list)
        list.contentOffset.y -= 80
        // What's only just been put among the rows is nowhere until it's been on the screen once.
        CATransaction.flush()
        eyes.each = { _ in
            apart().map { ways.append($0) }
            shown.append(eyes.shows("copy of \(id)") + eyes.shows("words of \(id)"))
        }
        await wait(0.1)
        XCTAssertTrue(chat.rows.last!.flies)
        list.contentOffset.y -= 40
        await wait(0.3)
        XCTAssertFalse(chat.rows.last!.flies)
        XCTAssertNil(apart())
        XCTAssertGreaterThan(ways.count, 5)
        for (one, next) in zip(ways, ways.dropFirst()) { XCTAssertLessThan(next, one + 0.6) }
        XCTAssertEqual(ways.last!, 0, accuracy: 1)
        for sum in shown { XCTAssertEqual(sum, 1, accuracy: 0.01, "once, in every picture") }
    }

    /// Whatever goes wrong, nobody's words stay away.
    func testWordsWithoutAPlaceShowAllTheSame() async throws {
        let chat = try show(Chat(rows(3)))
        var shows = false
        chat.place.hops.start("nobody") { shows = true }
        chat.place.hops.add(.words, of: "nobody", from: Hops.Start(at: Self.written), Mark(id: "copy of nobody"))
        await wait(1)
        XCTAssertFalse(shows)
        await wait(0.8)
        XCTAssertTrue(shows)
        XCTAssertNil(eyes.find("copy of nobody"))
    }

    /// A tap on the clock. UIKit alone would go as far as rows were made by then.
    func testATapOnTheClockGoesToTheTop() async throws {
        try show(Chat(rows(300)))
        await wait(0.4)
        let list = try XCTUnwrap(list)
        XCTAssertEqual(list.delegate?.scrollViewShouldScrollToTop?(list), false)
        await wait(0.9)
        XCTAssertEqual(try XCTUnwrap(eyes.see()?.top("top")), 0, accuracy: 0.6)
        XCTAssertLessThan(eyes.hole, 1.5, eyes.worst)
    }

    /// A finger does, or VoiceOver.
    func testAnotherHandMovesIt() async throws {
        let chat = try show(Chat(rows(60), more: true))
        await wait(0.4)
        XCTAssertEqual(chat.asked, 0)
        let list = try XCTUnwrap(list)
        for _ in 0..<200 where list.contentOffset.y > -list.contentInset.top {
            list.contentOffset.y = max(list.contentOffset.y - 70, -list.contentInset.top)
            await wait(0.015)
        }
        await wait(0.5)
        XCTAssertLessThan(eyes.hole, 1.5, eyes.worst)
        XCTAssertNotNil(eyes.see()?.top("0"))
        // There are older ones. They're asked for before the top shows, and only once.
        XCTAssertEqual(chat.asked, 1)
        let there = try XCTUnwrap(eyes.see()?.top("0"))
        chat.rows.insert(contentsOf: rows(100), at: 0)
        await wait(0.6)
        XCTAssertEqual(try XCTUnwrap(eyes.see()?.top("0")), there, accuracy: 0.6)
        XCTAssertEqual(chat.asked, 1)
        // To UIKit a list begins at 0, and it goes to nothing that's before there.
        await wait(1.2)
        XCTAssertEqual(list.contentInset.top, 0, accuracy: 0.6)
        XCTAssertEqual(try XCTUnwrap(eyes.see()?.top("0")), there, accuracy: 0.6)
    }

    /// Then every row is higher or lower than before.
    func testTurningThePhone() async throws {
        let chat = try show(Chat(rows(200)))
        await wait(0.4)
        window.frame.size = CGSize(width: 700, height: 390 + Self.bar)
        await wait(0.6)
        XCTAssertEqual(try XCTUnwrap(eyes.see()?.short), 0, accuracy: 0.6)
        chat.place.show("100")
        await wait(1)
        let there = try XCTUnwrap(eyes.see()?.rows.first { $0.top >= 0 })
        window.frame.size = CGSize(width: 390, height: Self.high + Self.bar)
        await wait(0.6)
        XCTAssertEqual(try XCTUnwrap(eyes.see()?.top(there.id)), there.top, accuracy: 0.6)
    }

    func testEmptyAndFullAgain() async throws {
        let chat = try show(Chat([]))
        await wait(0.3)
        for count in [2, 80] {
            chat.rows = rows(count)
            await wait(0.5)
            XCTAssertEqual(try XCTUnwrap(eyes.see()?.short), 0, accuracy: 0.6)
            XCTAssertNotNil(eyes.see()?.top(chat.rows.last!.id))
            chat.rows = []
            await wait(0.5)
            XCTAssertEqual(eyes.see()?.rows.map(\.id), [])
        }
        XCTAssertTrue(chat.place.atEnd)
    }

    /// Whatever is in it, the app goes on. SwiftUI's own list didn't always see to that.
    func testARowThatNeverSettlesDoesntStopTheApp() async throws {
        let chat = try show(Chat(rows(50)))
        await wait(0.4)
        chat.restless = "48"
        await wait(0.2)
        let before = eyes.pictures
        await wait(1)
        XCTAssertGreaterThan(eyes.pictures, before + 10)
        chat.restless = nil
        await wait(0.6)
        XCTAssertEqual(try XCTUnwrap(eyes.see()?.short), 0, accuracy: 0.6)
    }

    func testIsGoneWithItsPage() async throws {
        try show(Chat(rows(50)))
        await wait(0.4)
        weak var gone: UIView?
        gone = list
        XCTAssertNotNil(gone)
        window.rootViewController = nil
        await wait(1)
        XCTAssertNil(gone)
    }

    // MARK: What it needs

    /// The list's height, over the bar, without a keyboard.
    private static let high: CGFloat = 640
    private static let bar: CGFloat = 50

    override func tearDown() async throws {
        eyes?.close()
        window?.rootViewController = nil
        window?.isHidden = true
    }

    /// Now this chat is on the screen, and as large on every phone.
    @discardableResult
    private func show(_ chat: Chat) throws -> Chat {
        eyes?.close()
        window?.isHidden = true
        window = UIWindow(windowScene: try XCTUnwrap(UIApplication.shared.connectedScenes.first as? UIWindowScene))
        window.frame = CGRect(x: 0, y: 0, width: 390, height: Self.high + Self.bar)
        window.rootViewController = UIHostingController(rootView: Showing(chat: chat, bar: Self.bar))
        window.isHidden = false
        eyes = Watcher(window)
        return chat
    }

    private func wait(_ seconds: Double) async { try? await Task.sleep(for: .seconds(seconds)) }

    /// That many more, each as high as it happens to be. The first of all is "0".
    private func rows(_ count: Int, high: CGFloat? = nil) -> [Chat.Row] {
        (0..<count).map { _ in
            defer { made += 1 }
            return Chat.Row(id: "\(made)", high: high ?? CGFloat(Int.random(in: 20...240, using: &dice)))
        }
    }

    private var list: RowsView? {
        func find(_ view: UIView) -> RowsView? { view as? RowsView ?? view.subviews.lazy.compactMap(find).first }
        return find(window)
    }

    /// Where a message is written, on the screen.
    private static let written = CGPoint(x: 90, y: high + 15)

    /// A new message of your own that flies from there.
    private func write(in chat: Chat) -> String {
        var row = rows(1, high: 40)[0]
        (row.speaks, row.flies) = (true, true)
        chat.place.hops.start(row.id) { chat.rows.firstIndex { $0.id == row.id }.map { chat.rows[$0].flies = false } }
        chat.place.hops.add(.words, of: row.id, from: Hops.Start(at: Self.written, same: true), Mark(id: "copy of \(row.id)"))
        withAnimation(.snappy(duration: 0.25)) {
            chat.mine = true
            chat.rows.append(row)
        }
        return row.id
    }

    /// What the rows are in. UIKit puts views of its own into the list too, on iOS 27 before this one.
    private var holds: UIView? { list?.subviews.first { $0.subviews.contains { $0 is RowHost } } }

    /// Whether its rows are one after the other in there too.
    private func isInOrder(_ chat: Chat) -> Bool {
        func id(_ view: UIView) -> String? { (view as? Mark.Spot)?.id ?? view.subviews.lazy.compactMap(id).first }
        let ids = holds?.subviews.compactMap(id) ?? []
        let numbers = ids.compactMap { id in chat.rows.firstIndex { $0.id == id } }
        return numbers.count > 3 && numbers == numbers.sorted()
    }

    /// The same numbers every time.
    private struct Dice: RandomNumberGenerator {
        var state: UInt64
        mutating func next() -> UInt64 {
            state = state &* 6_364_136_223_846_793_005 &+ 1_442_695_040_888_963_407
            return (state >> 33) ^ state
        }
    }
}

/// Its rows are only as high as they say.
@MainActor @Observable
private final class Chat {
    struct Row: Equatable {
        let id: String
        var high: CGFloat
        /// There are words in it, and they're still on their way.
        var speaks = false
        var flies = false
    }

    var rows: [Row]
    var mine = false
    let opensAt: Scrolling.Spot
    let more: Bool
    let place = ListPlace()
    var kept: String?
    var keyboard: CGFloat = 0
    /// By how much a row has got higher by itself.
    var grown: [String: CGFloat] = [:]
    /// This one is never done with its height.
    var restless: String?
    /// How often older ones were asked for.
    @ObservationIgnored var asked = 0

    init(_ rows: [Row], opensAt: Scrolling.Spot = .end, more: Bool = false) {
        (self.rows, self.opensAt, self.more) = (rows, opensAt, more)
    }
}

private struct Showing: View {
    let chat: Chat
    let bar: CGFloat

    var body: some View {
        let rows = chat.rows
        VStack(spacing: 0) {
            MessageList(
                place: chat.place, ids: rows.map(\.id), opensAt: chat.opensAt, mine: chat.mine, kept: chat.kept,
                older: chat.more ? { chat.asked += 1 } : nil,
                input: { part -> Chat.Row in
                    switch part {
                    case .top: Chat.Row(id: "top", high: 12)
                    case .end: Chat.Row(id: "end", high: 20)
                    case .row(let number): rows[number]
                    }
                }
            ) { row in
                Block(high: row.high + (chat.grown[row.id] ?? 0)) { Mark(id: row.id) }
                    .overlay(alignment: .topLeading) {
                        if row.speaks {
                            Mark(id: "words of \(row.id)")
                                .opacity(row.flies ? 0 : 1)
                                .background { if row.flies { HopsEnd(hops: chat.place.hops, what: .words, id: row.id) } }
                                .frame(width: 120, height: 20)
                                .padding(.leading, 56)
                        }
                    }
                    .modifier(Restless(is: chat.restless == row.id))
            }
            Mark(id: "bar").frame(height: bar + chat.keyboard)
        }
        .overlay { HopsAir(hops: chat.place.hops).allowsHitTesting(false) }
        .ignoresSafeArea()
    }
}

/// Lower when there's more room beside it, as a text is.
private struct Block: Layout {
    let high: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let wide = proposal.replacingUnspecifiedDimensions().width
        return CGSize(width: wide, height: (high * 390 / max(wide, 1)).rounded())
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        subviews.first?.place(at: bounds.origin, proposal: ProposedViewSize(bounds.size))
    }
}

private struct Restless: ViewModifier {
    let `is`: Bool
    @State private var more: CGFloat = 0

    func body(content: Content) -> some View {
        content
            .padding(.bottom, `is` ? 1 + more : 0)
            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { _ in more = more == 0 ? 7 : 0 }
    }
}

/// Marks a part of the screen, so that it can be found there.
private struct Mark: UIViewRepresentable {
    let id: String

    func makeUIView(context: Context) -> Spot { Spot() }
    func updateUIView(_ spot: Spot, context: Context) { spot.id = id }

    final class Spot: UIView {
        var id = ""

        init() {
            super.init(frame: .zero)
            Mark.spots.add(self)
        }

        @available(*, unavailable)
        required init?(coder: NSCoder) { fatalError("not from a file") }
    }

    @MainActor private static let spots = NSHashTable<Spot>.weakObjects()
    @MainActor static var all: [Spot] { spots.allObjects }
}

/// What there was to see in one picture: the list's window begins at 0.
private struct Picture {
    var rows: [(id: String, top: CGFloat, end: CGFloat)]
    let high: CGFloat

    func top(_ id: String) -> CGFloat? { rows.first { $0.id == id }?.top }

    /// How far it is from the window's lower edge to the list's end, if that shows.
    var short: CGFloat? { rows.first { $0.id == "end" }.map { $0.end - high } }

    var words: String { rows.map { "\($0.id) at \(Int($0.top))-\(Int($0.end))" }.joined(separator: ", ") + " of \(Int(high))" }

    /// The highest strip with nothing in it, though there's more to show.
    var hole: CGFloat {
        guard let first = rows.first else { return 0 }
        var (hole, end) = (first.id == "top" ? 0 : first.top, first.end)
        for row in rows.dropFirst() {
            hole = max(hole, row.top - end)
            end = max(end, row.end)
        }
        return max(hole, high - end)
    }
}

/// Looks at every picture where the rows are.
@MainActor
private final class Watcher: NSObject {
    var each: ((Picture) -> Void)?
    private(set) var pictures = 0
    /// The highest there was, and what there was to see then.
    private(set) var hole: CGFloat = 0
    private(set) var worst = ""
    private let window: UIWindow
    private var link: CADisplayLink?

    init(_ window: UIWindow) {
        self.window = window
        super.init()
        link = CADisplayLink(target: self, selector: #selector(look))
        link?.add(to: .main, forMode: .common)
    }

    func close() { link?.invalidate() }

    @objc private func look() {
        guard let picture = see() else { return }
        pictures += 1
        if picture.hole > hole { (hole, worst) = (picture.hole, picture.words) }
        each?(picture)
    }

    /// Nil as long as there's nothing on the screen.
    func see() -> Picture? {
        let spots = Mark.all.filter { $0.window === window && !$0.id.contains(" of ") }.compactMap { spot in rect(spot).map { (spot.id, $0) } }
        guard let high = spots.first(where: { $0.0 == "bar" })?.1.minY else { return nil }
        let rows = spots.filter { $0.0 != "bar" && $0.1.maxY > 0.5 && $0.1.minY < high - 0.5 }
        return Picture(rows: rows.map { ($0.0, $0.1.minY, $0.1.maxY) }.sorted { $0.1 < $1.1 }, high: high)
    }

    func find(_ id: String) -> CGRect? { Mark.all.first { $0.window === window && $0.id == id }.flatMap(rect) }

    /// How much of it there is to see: 1 is all of it.
    func shows(_ id: String) -> Double {
        guard let view = Mark.all.first(where: { $0.window === window && $0.id == id }), rect(view) != nil else { return 0 }
        return sequence(first: view.layer, next: \.superlayer).reduce(1) { $0 * Double($1.presentation()?.opacity ?? 0) }
    }

    /// As it was on the screen just now, movements and all.
    private func rect(_ view: UIView) -> CGRect? {
        var rect = view.bounds
        var here: UIView? = view
        while let now = here, now !== window {
            guard let layer = now.layer.presentation(), !layer.isHidden else { return nil }
            rect = rect.offsetBy(dx: layer.frame.minX - layer.bounds.minX, dy: layer.frame.minY - layer.bounds.minY)
            here = now.superview
        }
        return here == nil ? nil : rect
    }
}
