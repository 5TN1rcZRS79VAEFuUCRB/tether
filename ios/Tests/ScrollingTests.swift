import XCTest

@testable import Tether

/// How a chat's list moves, or doesn't.
final class ScrollingTests: XCTestCase {
    /// A chat's list with nothing to see: rows are only as high as they say.
    private final class List {
        var scrolling = Scrolling()
        var ids: [String] = []
        var highs: [String: CGFloat] = [:]
        /// How often a row's height was asked for.
        var asked = 0
        private var next = 0

        /// Its window is 600 high and begins with this many rows, 0 the oldest.
        init(_ count: Int, high: CGFloat = 50, opensAt: Scrolling.Spot = .end) {
            scrolling.window(top: 0, high: 600)
            come(count, high: high, opensAt: opensAt)
        }

        func measure(_ number: Int) -> CGFloat {
            asked += 1
            return highs[ids[number]]!
        }

        private func new(_ count: Int, _ high: CGFloat) -> [String] {
            (0..<count).map { _ in
                defer { next += 1 }
                highs["\(next)"] = high
                return "\(next)"
            }
        }

        func take(mine: Bool = false, opensAt: Scrolling.Spot = .end) {
            scrolling.take(ids, mine: mine, opensAt: opensAt, measure)
            fill()
        }

        func come(_ count: Int = 1, high: CGFloat = 50, mine: Bool = false, opensAt: Scrolling.Spot = .end) {
            ids += new(count, high)
            take(mine: mine, opensAt: opensAt)
        }

        func older(_ count: Int, high: CGFloat = 50) {
            ids = new(count, high) + ids
            take()
        }

        func grow(_ id: String, to high: CGFloat) {
            highs[id] = high
            scrolling.settle(measure)
            fill()
        }

        func window(_ high: CGFloat) {
            scrolling.window(top: scrolling.top, high: high)
            fill()
        }

        func go(to spot: Scrolling.Spot) {
            scrolling.go(to: spot, measure)
            fill()
        }

        func fill() { while !scrolling.fill(spare: { true }, measure) {} }

        /// A finger pulls the rows down by this much, as far as there are any, and lets go.
        func pull(_ far: CGFloat) {
            scrolling.grabbed()
            for _ in 0..<10 {
                let top = max(scrolling.top - far / 10, scrolling.limits.lowerBound)
                scrolling.window(top: min(top, scrolling.limits.upperBound), high: scrolling.high, held: true)
                fill()
            }
            scrolling.rested()
        }

        /// Until it has arrived. What comes back is how long that took.
        @discardableResult
        func glide(_ each: (CGFloat) -> Void = { _ in }) -> Double {
            var steps = 0
            while scrolling.going != nil, steps < 1000 {
                scrolling.step(after: 1 / 60)
                fill()
                each(scrolling.top)
                steps += 1
            }
            return Double(steps) / 60
        }

        /// Where on the screen a row begins.
        func at(_ id: String) -> CGFloat? { scrolling.rows.place(of: id).map { $0.top - scrolling.top } }

        /// Those that show, from the top down.
        var shown: [String] {
            scrolling.rows.made.filter { $0.end > scrolling.top && $0.top < scrolling.top + scrolling.high }.map(\.id)
        }

        /// How far the list's end is from the window's lower edge.
        var short: CGFloat { scrolling.short }

        /// What's wrong with the rows, if anything is: each lies right under the one before it, and the window is full.
        var fault: String? {
            let made = scrolling.rows.made
            guard !ids.isEmpty else { return nil }
            guard let first = made.first, let last = made.last else { return "nothing's made" }
            for (number, row) in made.enumerated() {
                if ids[scrolling.rows.first + number] != row.id { return "the wrong row" }
                if row.high != highs[row.id] { return "the wrong height" }
                if number > 0, abs(made[number - 1].end - row.top) > 0.001 { return "a gap" }
            }
            let (from, to) = (scrolling.top, scrolling.top + scrolling.high)
            guard scrolling.leaving.isEmpty else {
                return scrolling.leaving.contains { $0.top < last.end - 0.001 && first.top < $0.end - 0.001 } ? "one over the other" : nil
            }
            if first.top > from + 0.001, !scrolling.rows.topKnown { return "nothing at the top" }
            if last.end < to - 0.001, !scrolling.rows.endKnown { return "nothing at the end" }
            return nil
        }
    }

    /// The same numbers every time.
    private struct Dice: RandomNumberGenerator {
        var state: UInt64
        mutating func next() -> UInt64 {
            state = state &* 6_364_136_223_846_793_005 &+ 1_442_695_040_888_963_407
            return (state >> 33) ^ state
        }
    }

    func testAnythingInAnyOrder() {
        for seed in 1...40 {
            var dice = Dice(state: UInt64(seed))
            func roll(_ range: ClosedRange<Int>) -> Int { Int.random(in: range, using: &dice) }
            let list = List(roll(1...200), high: CGFloat(roll(30...90)))
            for round in 0..<120 {
                let before = list.scrolling
                let still = before.rows.made.first { $0.top >= before.top && $0.top < before.top + before.high }
                let at = still.map { $0.top - before.top }
                let one = before.rows.made.randomElement(using: &dice)!.id
                var stays = false
                if roll(0...5) == 0 { list.scrolling.expect() }
                if roll(0...5) == 0 { list.scrolling.expectNoMore(list.measure) }
                switch roll(0...8) {
                case 0...2:
                    let mine = roll(0...3) == 0
                    list.come(roll(1...4), high: CGFloat(roll(20...300)), mine: mine)
                    stays = !mine
                case 3:
                    list.older(roll(1...60), high: CGFloat(roll(20...300)))
                    stays = true
                case 4 where list.ids.count > 1:
                    list.ids.removeAll { $0 == one }
                    list.take()
                    stays = one != still?.id
                case 5:
                    list.grow(one, to: CGFloat(roll(10...900)))
                    stays = true
                case 6:
                    list.scrolling.soon = CGFloat(roll(200...900))
                    if roll(0...3) > 0 { list.window(list.scrolling.soon) } else { list.window(CGFloat(roll(200...900))) }
                case 7: list.pull(CGFloat(roll(-2000...2000)))
                default:
                    let all = list.ids.randomElement(using: &dice)!
                    list.go(to: [.top, .end, .middle(all), .upper(all)].randomElement(using: &dice)!)
                }
                // Further up nothing moves by itself.
                if stays, !before.following, before.leaving.isEmpty, let still, let at, let now = list.at(still.id) {
                    XCTAssertEqual(now, at, accuracy: 0.001, "\(seed), \(round)")
                }
                XCTAssertNil(list.fault, "\(seed), \(round)")
                for _ in 0..<roll(0...20) where list.scrolling.going != nil {
                    list.scrolling.step(after: 1 / 60)
                    list.fill()
                    XCTAssertNil(list.fault, "\(seed), \(round), on the way")
                }
                if roll(0...2) == 0 {
                    list.scrolling.expectNoMore(list.measure)
                    XCTAssertLessThan(list.glide(), 1.5, "\(seed), \(round)")
                    let limits = list.scrolling.rows.limits(list.scrolling.high)
                    XCTAssertGreaterThan(list.scrolling.top, limits.lowerBound - 0.6, "\(seed), \(round)")
                    XCTAssertLessThan(list.scrolling.top, limits.upperBound + 0.6, "\(seed), \(round)")
                    list.scrolling.straighten()
                }
                if testRun?.failureCount ?? 0 > 0 { return }
            }
        }
    }

    func testOpensAtTheNewest() {
        let list = List(1000)
        XCTAssertEqual(list.shown, (988..<1000).map(String.init))
        XCTAssertEqual(list.short, 0)
        XCTAssertTrue(list.scrolling.following)
        XCTAssertFalse(list.scrolling.away)
        XCTAssertLessThan(list.asked, 40, "only what shows and what's next to that is made")
    }

    func testOpensWhereYouLeftOff() {
        let list = List(1000, opensAt: .upper("500"))
        XCTAssertEqual(list.at("500")!, 72, accuracy: 0.01)
        XCTAssertFalse(list.scrolling.following)
        XCTAssertTrue(list.scrolling.away)
        // What's new fits into the window, so that all of it shows.
        let near = List(1000, opensAt: .upper("995"))
        XCTAssertEqual(near.short, 0)
        XCTAssertTrue(near.scrolling.following)
    }

    func testAShortChatLiesAtTheEnd() {
        let list = List(3)
        XCTAssertEqual(list.at("2"), 550)
        list.scrolling.room(head: 12, foot: 26, list.measure)
        XCTAssertEqual(list.at("2")!, 524, accuracy: 0.01)
        list.come()
        list.glide()
        XCTAssertEqual(list.at("3")!, 524, accuracy: 0.01)
        XCTAssertTrue(list.scrolling.atEnd)
    }

    /// That it's shorter than its window may only turn out once it's there.
    func testAShortChatIsNeverBeyondItsEnd() {
        let list = List(3, high: 100)
        list.come(high: 100)
        XCTAssertTrue(list.scrolling.land())
        for (id, high) in [("one", CGFloat(60)), ("two", 100)] {
            list.highs[id] = high
            list.ids.insert(id, at: 3)
        }
        list.scrolling.take(list.ids, list.measure)
        // There's no time for more than what shows.
        for _ in 0..<2 {
            _ = list.scrolling.fill(spare: { false }, list.measure)
            list.scrolling.step(after: 1 / 60)
        }
        XCTAssertNil(list.scrolling.going)
        XCTAssertEqual(list.short, 0, accuracy: 0.001)
        XCTAssertNil(list.fault)
    }

    func testNewOnesGlideIn() {
        let list = List(100)
        list.come(high: 90)
        XCTAssertEqual(list.at("100"), 600, "it comes from under the window")
        var last = list.scrolling.top
        let took = list.glide { top in
            XCTAssertGreaterThanOrEqual(top, last - 0.001, "not back up")
            last = top
        }
        XCTAssertEqual(list.short, 0, accuracy: 0.01)
        XCTAssertLessThan(took, 0.7)
        XCTAssertTrue(list.scrolling.following)
    }

    func testManyInARowNeverStopTheGlide() {
        let list = List(100)
        var before = list.scrolling.top
        var most: CGFloat = 0
        for _ in 0..<40 {
            list.come(high: 70)
            for _ in 0..<4 {
                list.scrolling.step(after: 1 / 60)
                list.fill()
                XCTAssertGreaterThanOrEqual(list.scrolling.top, before)
                most = max(most, list.scrolling.top - before)
                before = list.scrolling.top
            }
        }
        XCTAssertLessThan(most, 40, "no jumps in between")
        list.glide()
        XCTAssertEqual(list.short, 0, accuracy: 0.01)
    }

    func testNothingMovesFurtherUp() {
        let list = List(1000)
        list.pull(3010)
        let shown = list.shown
        let at = list.at(shown[1])!
        XCTAssertFalse(list.scrolling.following)
        list.come(5, high: 80)
        XCTAssertNil(list.scrolling.going)
        XCTAssertEqual(list.at(shown[1])!, at, accuracy: 0.001)
        list.older(300, high: 33)
        XCTAssertEqual(list.at(shown[1])!, at, accuracy: 0.001)
        // Something half out of sight grows upwards, something further down moves only what's under it.
        list.grow(shown[0], to: 170)
        XCTAssertEqual(list.at(shown[1])!, at, accuracy: 0.001)
        list.grow(shown[4], to: 170)
        XCTAssertEqual(list.at(shown[4])!, at + 150, accuracy: 0.001)
        XCTAssertEqual(list.at(shown[5])!, at + 320, accuracy: 0.001)
        list.ids.removeAll { $0 == shown[2] }
        list.take()
        XCTAssertEqual(list.at(shown[1])!, at, accuracy: 0.001)
        XCTAssertEqual(list.at(shown[3])!, at + 50, accuracy: 0.001)
    }

    func testAtTheEndWhatGrowsPushesUp() {
        let list = List(100)
        list.grow("97", to: 120)
        XCTAssertEqual(list.short, 0)
        XCTAssertEqual(list.at("99"), 550)
        XCTAssertEqual(list.at("97"), 380)
        list.grow("99", to: 80)
        XCTAssertEqual(list.short, 0)
        XCTAssertEqual(list.at("99"), 520)
        XCTAssertNil(list.scrolling.going, "there's nowhere to go to")
    }

    func testWhatGoesAtTheEndGlidesTogether() {
        let list = List(100)
        list.ids.removeLast(2)
        list.take()
        XCTAssertEqual(list.at("97"), 450, "not all at once")
        list.glide()
        XCTAssertEqual(list.at("97")!, 550, accuracy: 0.01)
    }

    func testYourOwnTakesYouToTheEnd() {
        let list = List(1000)
        list.pull(20_000)
        XCTAssertTrue(list.scrolling.away)
        list.come(mine: true)
        XCTAssertEqual(list.scrolling.going, .end)
        XCTAssertFalse(list.scrolling.leaving.isEmpty, "it's far")
        list.glide()
        XCTAssertEqual(list.at("1000")!, 550, accuracy: 0.01)
        XCTAssertTrue(list.scrolling.following)
    }

    /// What you've written goes from one place to the other: the room it gives free where you write is for the new message.
    /// Nothing drops there, only to be pushed up again.
    func testYourOwnTakesTheRoomWhereItWasWritten() {
        // As it comes before that room is all there, just then, or later.
        for comes in [0, 1, 4, 11, 12, 20] {
            for before in [false, true] {
                let list = List(100)
                // Maybe right after another one.
                if before { list.come(high: 50, mine: true) }
                list.scrolling.expect()
                list.scrolling.soon = 660
                var last = list.scrolling.top
                let began = last
                for step in 0..<60 {
                    if step == comes { list.come(high: 90, mine: true) }
                    if step < 12 { list.window(list.scrolling.high + 5) }
                    list.scrolling.step(after: 1 / 60)
                    list.fill()
                    XCTAssertGreaterThanOrEqual(list.scrolling.top, last - 0.001, "\(comes), \(step)")
                    XCTAssertNil(list.fault, "\(comes), \(step)")
                    last = list.scrolling.top
                }
                XCTAssertNil(list.scrolling.going)
                XCTAssertEqual(last, began + (before ? 80 : 30), accuracy: 0.01)
                XCTAssertEqual(list.short, 0, accuracy: 0.01)
                // From then on it's as ever.
                list.window(600)
                list.window(660)
                XCTAssertEqual(list.scrolling.top, last, accuracy: 0.01)
            }
        }
    }

    /// The display moves it there by itself: its goal is set at once, where a glide would have ended.
    func testTheWayToTheEndIsTheDisplays() {
        // Without room kept where it was written, with less of it than it needs, and with more.
        for room: CGFloat in [0, 60, 110] {
            let list = List(100)
            let before = list.scrolling.top
            if room > 0 {
                list.scrolling.expect()
                list.scrolling.soon = 600 + room
            }
            list.come(high: 90, mine: true)
            XCTAssertEqual(list.scrolling.top, before, accuracy: 0.001, "\(room)")
            XCTAssertTrue(list.scrolling.land())
            XCTAssertEqual(list.scrolling.top, before + 90 - room, accuracy: 0.001, "\(room)")
            // It's on its way still, but not twice.
            XCTAssertEqual(list.scrolling.going, .end)
            XCTAssertFalse(list.scrolling.land())
            // The box gets lower meanwhile, which moves nothing any more.
            for step in 0..<12 where room > 0 { list.window(600 + room * CGFloat(step + 1) / 12) }
            XCTAssertEqual(list.scrolling.top, before + 90 - room, accuracy: 0.001, "\(room)")
            list.glide()
            XCTAssertNil(list.scrolling.going)
            XCTAssertEqual(list.scrolling.top, before + 90 - room, accuracy: 0.001, "\(room)")
            XCTAssertEqual(list.short, 0, accuracy: 0.001)
            XCTAssertNil(list.fault)
        }
    }

    /// It counts as there at once, but shows all that's on the way there first.
    func testWhatsOnTheWayStays() {
        for far: CGFloat in [300, 1300, 2000] {
            let list = List(1000)
            list.pull(far)
            let from = list.scrolling.top
            list.go(to: .end)
            XCTAssertTrue(list.scrolling.leaving.isEmpty, "\(far)")
            XCTAssertTrue(list.scrolling.land())
            list.fill()
            XCTAssertLessThanOrEqual(list.scrolling.rows.made[0].top, from, "\(far)")
            // Another one comes meanwhile.
            list.come(mine: true)
            XCTAssertTrue(list.scrolling.land())
            list.fill()
            XCTAssertLessThanOrEqual(list.scrolling.rows.made[0].top, from, "\(far)")
            // And many of those go, so that others have to be there.
            if far == 2000 {
                list.ids.removeAll { list.scrolling.rows.place(of: $0).map { $0.top > from - 1000 && $0.end < from + 1300 } ?? false }
                list.scrolling.take(list.ids, list.measure)
                _ = list.scrolling.fill(spare: { false }, list.measure)
            }
            XCTAssertLessThanOrEqual(list.scrolling.rows.made[0].top, from, "\(far)")
            XCTAssertNil(list.fault)
            // Then there's no need for them.
            list.glide()
            XCTAssertGreaterThan(list.scrolling.rows.made[0].top, list.scrolling.top - 1300, "\(far)")
        }
    }

    /// When the phone is turned meanwhile, nothing is where it was, and all have to be made anew.
    func testTurningThePhoneEndsTheWay() {
        let list = List(1000)
        list.pull(2000)
        list.go(to: .end)
        XCTAssertTrue(list.scrolling.land())
        list.asked = 0
        list.scrolling.turn(high: 300, head: 0, foot: 0, list.measure)
        _ = list.scrolling.fill(spare: { false }, list.measure)
        XCTAssertLessThan(list.asked, 20)
        XCTAssertNil(list.fault)
    }

    /// Elsewhere it glides by itself, and under a finger it goes nowhere.
    func testNoOtherWayIsTheDisplays() {
        let list = List(1000)
        XCTAssertFalse(list.scrolling.land(), "it's there")
        // Not even where the end is close.
        for there in ["985", "500"] {
            list.go(to: .middle(there))
            list.scrolling.step(after: 1 / 30)
            let top = list.scrolling.top
            XCTAssertFalse(list.scrolling.land(), there)
            XCTAssertEqual(list.scrolling.top, top, there)
            list.glide()
        }
        list.scrolling.grabbed()
        list.come(mine: true)
        XCTAssertEqual(list.scrolling.going, .end)
        let top = list.scrolling.top
        XCTAssertFalse(list.scrolling.land())
        XCTAssertEqual(list.scrolling.top, top)
    }

    /// What you send flies to the end of the chat where hardly anything has to move for it, and only there.
    func testWhereYourWordsFlyTo() {
        let list = List(1000)
        XCTAssertTrue(list.scrolling.ends)
        list.pull(20)
        XCTAssertTrue(list.scrolling.ends, "a bit doesn't matter")
        list.pull(15)
        XCTAssertFalse(list.scrolling.ends, "further up")
        XCTAssertTrue(list.scrolling.atEnd)
        list.go(to: .end)
        list.glide()
        XCTAssertTrue(list.scrolling.ends)
        list.scrolling.grabbed()
        XCTAssertFalse(list.scrolling.ends, "a finger is on it")
        // On its way there, only once it's nearly there.
        let far = List(1000)
        far.pull(20_000)
        XCTAssertFalse(far.scrolling.ends)
        far.go(to: .end)
        XCTAssertFalse(far.scrolling.ends)
        far.glide()
        XCTAssertTrue(far.scrolling.ends)
        XCTAssertTrue(List(3).scrolling.ends, "a short one")
        XCTAssertTrue(List(0).scrolling.ends, "the first one of all")
    }

    /// One that doesn't come leaves no hole, nor does one that joins the last row, or somebody else's.
    func testARoomNobodyTakesCloses() {
        func waiting() -> List {
            let list = List(100)
            list.scrolling.expect()
            list.scrolling.soon = 660
            list.window(660)
            XCTAssertEqual(list.at("99")!, 550, accuracy: 0.001, "it stays")
            XCTAssertNil(list.scrolling.going)
            return list
        }
        let none = waiting()
        none.scrolling.expectNoMore(none.measure)
        XCTAssertEqual(none.at("99")!, 550, accuracy: 0.001, "not at once")
        none.glide()
        XCTAssertEqual(none.at("99")!, 610, accuracy: 0.4)

        let joined = waiting()
        joined.grow("99", to: 200)
        XCTAssertEqual(joined.at("99")!, 550, accuracy: 0.001)
        joined.glide()
        XCTAssertEqual(joined.at("99")!, 460, accuracy: 0.4)

        let little = waiting()
        little.grow("99", to: 70)
        XCTAssertNil(little.scrolling.going, "there's room for it")
        XCTAssertEqual(little.at("99")!, 550, accuracy: 0.001)
        little.come(high: 90, mine: true)
        little.glide()
        XCTAssertEqual(little.at("100")!, 570, accuracy: 0.4)

        let other = waiting()
        other.come(high: 90)
        other.glide()
        XCTAssertEqual(other.at("100")!, 570, accuracy: 0.4)
        other.come(high: 40, mine: true)
        other.glide()
        XCTAssertEqual(other.at("101")!, 620, accuracy: 0.4)

        // Further up nothing is waited for.
        let up = List(100)
        up.pull(1000)
        let low = up.shown.last!, at = up.at(low)!
        up.scrolling.expect()
        up.window(660)
        XCTAssertEqual(up.at(low)!, at + 60, accuracy: 0.001)
    }

    func testAJumpShowsNothingEmpty() {
        // The last two while it's well on its way the other way.
        let all = [
            (100, "900", nil), (900, "100", nil), (500, "520", nil), (500, "480", nil), (500, "100", "530"), (500, "900", "470"),
        ]
        for (from, to, on) in all {
            let list = List(1000, opensAt: .middle("\(from)"))
            if let on {
                list.go(to: .middle(on))
                for _ in 0..<4 {
                    list.scrolling.step(after: 1 / 60)
                    list.fill()
                }
            }
            list.asked = 0
            func full(_ top: CGFloat) {
                let there = (list.scrolling.leaving + list.scrolling.rows.made).sorted { $0.top < $1.top }
                var covered = there[0].top <= top ? top : -.infinity
                for row in there where row.top <= covered + 0.001 { covered = max(covered, row.end) }
                XCTAssertGreaterThanOrEqual(covered, top + 660 - 0.001, "\(from) to \(to)")
            }
            list.go(to: .middle(to))
            // The quote you've answered goes meanwhile, so that there's more room.
            list.window(660)
            full(list.scrolling.top)
            list.glide(full)
            XCTAssertEqual(list.at(to)!, 305, accuracy: 0.4)
            XCTAssertLessThan(list.asked, 100, "\(from) to \(to)")
        }
    }

    func testTheKeyboardCoversNothingOfTheEnd() {
        let list = List(100)
        list.window(300)
        XCTAssertEqual(list.short, 0)
        list.window(600)
        XCTAssertEqual(list.short, 0)
        // Further up what's right over it stays there, until the list's top is in the way.
        list.pull(1000)
        let low = list.shown.last!
        let at = list.at(low)!
        list.window(300)
        XCTAssertEqual(list.at(low)!, at - 300, accuracy: 0.001)
        list.pull(10_000)
        XCTAssertEqual(list.at("0"), 0)
        list.window(600)
        XCTAssertEqual(list.at("0"), 0)
        // Even if the rows up there hadn't been made yet.
        let near = List(100, opensAt: .middle("10"))
        near.window(150)
        near.scrolling.window(top: near.scrolling.top, high: 900)
        near.fill()
        XCTAssertEqual(near.at("0"), 0)
    }

    func testALongOneIsShownFromItsBeginning() {
        let list = List(100)
        list.grow("50", to: 4000)
        list.go(to: .middle("50"))
        list.glide()
        XCTAssertEqual(list.at("50")!, 60, accuracy: 0.4)
    }

    func testTheChangedOneStaysInView() {
        // Nothing moves for one that's in view.
        let list = List(100, opensAt: .middle("50"))
        let at = list.at("50")!
        list.scrolling.keep("50", list.measure)
        list.glide()
        XCTAssertEqual(list.at("50")!, at)
        // The keyboard comes, and it goes along with that, as far as it has to.
        list.window(250)
        list.scrolling.hurry()
        XCTAssertNil(list.scrolling.going)
        XCTAssertEqual(list.at("50")!, 8, accuracy: 0.001)
        list.grow("50", to: 180)
        XCTAssertEqual(list.at("50")!, 8, accuracy: 0.001)
        // Another line in its box: that one's end is what has to be seen.
        list.grow("50", to: 240)
        XCTAssertNil(list.scrolling.going)
        XCTAssertEqual(list.at("50")! + 240, 242, accuracy: 0.001)
    }

    /// What the name of an emoji could be comes over the box, and goes.
    func testWhatsWrittenStaysWhileSomethingComesOverIt() {
        for (id, spot) in [("55", .middle("50")), ("99", .end)] as [(String, Scrolling.Spot)] {
            let list = List(100, opensAt: spot)
            list.scrolling.keep(id, list.measure)
            list.window(400)
            list.scrolling.hurry()
            list.glide()
            let end = list.at(id)! + 50
            list.scrolling.rises = true
            for high in [60, 100, 170, 250, 200, 90, 50] as [CGFloat] {
                list.grow(id, to: high)
                XCTAssertNil(list.scrolling.going)
                XCTAssertEqual(list.at(id)! + high, end, accuracy: 0.001, "\(id) \(high)")
            }
            // What gets higher under it doesn't push it up. At the end of the chat there's no room for that.
            list.scrolling.rises = false
            guard id == "55" else { continue }
            list.grow("54", to: 40)
            list.grow(id, to: 70)
            XCTAssertEqual(list.at(id)! + 50, end - 10, accuracy: 0.001)
        }
        // At the window's upper edge there's no room for it: then it gets that, and only as much as it takes.
        let list = List(100, opensAt: .upper("50"))
        list.scrolling.keep("50", list.measure)
        XCTAssertEqual(list.at("50")!, 72, accuracy: 0.001)
        list.scrolling.rises = true
        list.grow("50", to: 250)
        list.glide()
        XCTAssertEqual(list.at("50")!, 8, accuracy: 0.4)
        // Further up or down than what shows, it's only another row that changes.
        for (far, id) in [(1000.0, "30"), (-1000, "70")] {
            let list = List(100, opensAt: .middle("50"))
            list.scrolling.keep("50", list.measure)
            list.pull(far)
            let at = list.at(id)!
            list.scrolling.rises = true
            list.grow("50", to: 250)
            XCTAssertEqual(list.at(id)!, at, accuracy: 0.001)
        }
    }

    func testTheChangedOneIsGlidedToAsFarAsNeeded() {
        let list = List(100, opensAt: .middle("50"))
        let at = list.at("55")!
        XCTAssertEqual(at, 525, accuracy: 0.001)
        list.scrolling.keep("55", list.measure)
        list.glide()
        XCTAssertEqual(list.at("55")!, at)
        // Its box would end under the window.
        list.grow("55", to: 130)
        XCTAssertEqual(list.at("55")!, at)
        list.glide()
        XCTAssertEqual(list.at("55")! + 130, 592, accuracy: 0.4)
        // The next one's further up, and the way there isn't any longer than needed either.
        list.scrolling.keep("44", list.measure)
        list.glide()
        XCTAssertEqual(list.at("44")!, 8, accuracy: 0.4)
        // What's higher than the window isn't rushed through before it says how high its box is.
        list.grow("44", to: 4000)
        list.glide()
        list.pull(1000)
        let top = list.scrolling.top
        list.scrolling.keep(nil, list.measure)
        list.scrolling.keep("44", list.measure)
        list.scrolling.hurry()
        XCTAssertEqual(list.scrolling.top, top)
        XCTAssertNotNil(list.scrolling.going)
        // From far away, it's in the middle.
        let far = List(1000, opensAt: .middle("500"))
        far.scrolling.keep("100", far.measure)
        far.glide()
        XCTAssertEqual(far.at("100")!, 275, accuracy: 0.4)
    }

    func testBackToTheEndOnceItsChanged() {
        func change(_ id: String, _ meanwhile: (List) -> Void = { _ in }) -> List {
            let list = List(100)
            list.scrolling.keep(id, list.measure)
            list.window(300)
            list.scrolling.hurry()
            list.grow(id, to: 130)
            list.glide()
            XCTAssertNotNil(list.at(id))
            meanwhile(list)
            list.scrolling.keep(nil, list.measure)
            list.grow(id, to: 50)
            list.window(600)
            list.glide()
            return list
        }
        XCTAssertEqual(change("99").short, 0, accuracy: 0.4)
        XCTAssertEqual(change("93").short, 0, accuracy: 0.4)
        // Not if you've looked for something further up meanwhile.
        XCTAssertGreaterThan(change("93") { $0.pull(1000) }.short, 500)
        // Nor if it wasn't there before.
        let up = List(100, opensAt: .middle("50"))
        up.scrolling.keep("50", up.measure)
        up.glide()
        up.grow("50", to: 130)
        up.scrolling.keep(nil, up.measure)
        up.grow("50", to: 50)
        XCTAssertNil(up.scrolling.going)
        XCTAssertNotNil(up.at("50"))
    }

    func testWhatBeginsAtTheEdgeStaysThere() {
        // Half a pixel over it is still there.
        let list = List(100, opensAt: .middle("50"))
        list.pull(-25.3)
        XCTAssertEqual(list.at("45")!, -0.3, accuracy: 0.001)
        list.grow("45", to: 20)
        XCTAssertEqual(list.at("45")!, -0.3, accuracy: 0.001)
    }

    /// The box that a very long one is changed in is a lot lower, and it's to be there at once, not somewhere further up.
    func testALongOneThatGetsLowStaysInView() {
        // Its end was somewhere under the window.
        let list = List(100)
        list.grow("99", to: 4000)
        list.pull(1000)
        let top = list.scrolling.top
        list.scrolling.keep("99", list.measure)
        XCTAssertEqual(list.scrolling.top, top)
        list.grow("99", to: 300)
        XCTAssertEqual(list.at("99")!, 300, accuracy: 8.001)
        // Its end was in view, and it was about to be shown from its beginning.
        let other = List(100)
        other.grow("99", to: 4000)
        other.scrolling.go(to: .middle("99"), other.measure)
        other.grow("99", to: 300)
        XCTAssertEqual(other.at("99")!, 300, accuracy: 0.001)
        other.glide()
        XCTAssertEqual(other.at("99")!, 300, accuracy: 0.4)
    }

    func testOlderOnesComingInDontCarryItAlong() {
        let list = List(300)
        list.go(to: .top)
        list.scrolling.step(after: 1 / 60)
        list.older(300)
        list.glide()
        XCTAssertEqual(list.at("0")!, 72, accuracy: 0.4)
    }

    func testAFingerStopsAGlide() {
        let list = List(1000)
        list.go(to: .top)
        list.scrolling.step(after: 1 / 60)
        list.pull(0)
        XCTAssertNil(list.scrolling.going)
        XCTAssertTrue(list.scrolling.leaving.isEmpty)
        let top = list.scrolling.top
        list.scrolling.step(after: 1 / 60)
        XCTAssertEqual(list.scrolling.top, top)
    }

    /// It runs on over its edge and comes back, by a part of what's left at each picture. Were the last steps taken back
    /// for being so small, it would hang there and never rest.
    func testWhatRunsOnComesToRest() {
        let list = List(100)
        let edge = list.scrolling.limits.upperBound
        list.scrolling.grabbed()
        list.scrolling.window(top: edge + 80, high: 600, held: true)
        for _ in 0..<240 {
            let top = list.scrolling.top
            list.scrolling.window(top: top - 0.08 * (top - edge), high: 600, coasting: true)
        }
        XCTAssertEqual(list.scrolling.top, edge, accuracy: 0.01)
    }

    func testTurningThePhoneKeepsThePlace() {
        let list = List(1000, opensAt: .middle("500"))
        let first = list.scrolling.rows.made.first { $0.top >= list.scrolling.top }!.id
        let at = list.at(first)!
        for id in list.ids { list.highs[id] = 30 }
        list.scrolling.turn(high: 300, head: 0, foot: 0, list.measure)
        list.fill()
        XCTAssertEqual(list.at(first)!, at, accuracy: 0.001)
        let end = List(1000)
        end.scrolling.room(head: 12, foot: 20, end.measure)
        for id in end.ids { end.highs[id] = 30 }
        // What's under the last one isn't as high as it was either.
        end.scrolling.turn(high: 300, head: 8, foot: 11, end.measure)
        end.fill()
        XCTAssertEqual(end.short, 0)
        XCTAssertEqual(end.at("999")!, 300 - 11 - 30)
        XCTAssertTrue(end.scrolling.following)
    }
}
