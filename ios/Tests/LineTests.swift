import XCTest

@testable import Tether

/// Everybody in a call on their line, and how they get there from where they were shown before. (The rest of it is in
/// LookTests.)
final class LineTests: XCTestCase {
    private let high = Line.Seat(at: Spot(200, 250), width: 90).upright
    private let low = Line.Seat(at: Spot(200, 500), width: 90).upright
    /// With a camera on.
    private let filmed = Line.Seat(at: Spot(340, 580), width: 70, height: 105).upright
    /// A picture over all of the display.
    private let large = Pose(place: CGRect(x: 0, y: 0, width: 400, height: 800), face: 120)
    /// Somebody's face at the top of it.
    private let small = Pose(
        place: CGRect(x: 157, y: 120, width: 86, height: 86), face: 78, ring: 3.5, round: 1, corners: SIMD4(repeating: 14)
    )

    private func line(you: Line.Seat? = nil, atOnce: Bool = true, calm: Bool = false, from: [String: Pose] = [:]) -> Line {
        let line = Line(thick: 5, slack: 1.09, room: 4)
        set(line, you: you, atOnce: atOnce, calm: calm, from: from)
        return line
    }

    private func set(_ line: Line, you: Line.Seat? = nil, atOnce: Bool = false, calm: Bool = false, from: [String: Pose] = [:]) {
        line.set(
            sides: 0...400, people: [(Line.Tied(id: "bob"), high), (Line.Tied(id: "you"), you ?? low)], calm: calm, atOnce: atOnce, from: from
        )
    }

    /// Nobody sways by themselves. Whether anything still moves in the end.
    @discardableResult
    private func run(_ line: Line, _ seconds: Double, _ each: () -> Void = {}) -> Bool {
        var busy = true
        for _ in 0..<Int((seconds * 60).rounded()) {
            busy = line.step(1 / 60, sway: 0)
            each()
        }
        return busy
    }

    private func assertNear(_ wanted: Spot, _ there: Spot?, _ off: Double = 0.5, line: UInt = #line) {
        guard let there else { return XCTFail("nobody's there", line: line) }
        XCTAssert(abs(wanted.x - there.x) <= off && abs(wanted.y - there.y) <= off, "\(there) and not \(wanted)", line: line)
    }

    private func falls(_ ways: [Double]) -> Bool { zip(ways, ways.dropFirst()).allSatisfy { $1 < $0 } }

    func testTheFirstTimeEverybodyIsInTheirPlace() {
        let line = line()
        let you = line.knot("you")!
        assertNear(low.at, you.at, 0)
        XCTAssertEqual(line.come, 1)
        XCTAssertEqual(you.pose.face, 72, "the ring, and a little of the ground")
        XCTAssertEqual(you.pose.cut[0], 45, "round")
        // One after the other they grow there.
        XCTAssertEqual(you.scale, 0)
        XCTAssertFalse(run(line, 8))
        XCTAssertEqual(line.knot("you")!.scale, 1)
    }

    /// Turning a camera on: a round picture becomes one with corners, and the other way round.
    func testARingOpensAndCloses() {
        let line = line()
        run(line, 2)
        set(line, you: filmed)
        XCTAssertEqual(line.knot("you")!.pose.place.width, 90, "not at once")
        XCTAssertEqual(line.knot("you")!.round, 1)
        var seen: [Double] = []
        run(line, 0.25) { seen.append(line.knot("you")!.round) }
        XCTAssert(falls(seen) && seen.contains { (0.2...0.8).contains($0) }, "\(seen)")
        XCTAssert((90...110).contains(line.knot("you")!.pose.place.height))
        XCTAssertFalse(run(line, 4))
        let you = line.knot("you")!
        XCTAssertEqual(you.pose.place.size, CGSize(width: 70, height: 105))
        XCTAssertEqual([you.round, you.pose.ring, you.pose.cut[0]], [0, 4, Line.corner(105)])
        assertNear(filmed.at, you.at)
        set(line)
        run(line, 4)
        XCTAssertEqual([line.knot("you")!.pose.cut[0], line.knot("you")!.pose.face], [45, 72])
    }

    /// They were among the pictures: that's where they begin.
    func testEverybodyGoesOnFromWhereTheyWere() {
        let line = line(you: filmed, atOnce: false, from: ["bob": small, "you": large])
        assertNear(Spot(200, 400), line.knot("you")?.at, 0)
        assertNear(Spot(200, 163), line.knot("bob")?.at, 0)
        let you = line.knot("you")!
        XCTAssertEqual(you.pose.place, large.place)
        XCTAssertEqual(you.pose.cut, .zero, "corners as they were")
        XCTAssertEqual(you.scale, 1, "nobody grows out of nothing")
        XCTAssertEqual(line.knot("bob")!.pose.cut[0], 43)
        XCTAssertEqual(line.poses(), ["bob": small, "you": large])
        // It's nearly there after a third of a second, and doesn't go much too far.
        var ways: [Double] = []
        func look() { ways.append(line.knot("you")!.pose.place.width) }
        run(line, 0.35, look)
        XCTAssert(falls(ways) && ways.last! < 110, "\(ways)")
        run(line, 0.5, look)
        XCTAssertGreaterThan(ways.min()!, filmed.width - 12)
        XCTAssertFalse(run(line, 4))
        assertNear(filmed.at, line.knot("you")?.at)
        assertNear(high.at, line.knot("bob")?.at)
        XCTAssertEqual(line.knot("you")!.pose.cut[0], Line.corner(105))
    }

    /// Where it's shown is where it goes on from, also while somebody is talking or still growing.
    func testWhatsSeenIsWhatGoesOn() {
        let line = line()
        run(line, 2)
        line.setLoud("bob", 1)
        run(line, 0.2)
        let bob = line.knot("bob")!
        XCTAssertGreaterThan(bob.scale, 1.02)
        XCTAssertEqual(line.poses()["bob"]!.place.width, 90 * bob.scale, accuracy: 0.001)
        XCTAssertEqual(line.poses()["bob"]!.face, 72 * bob.scale, accuracy: 0.001)
        XCTAssertEqual(line.poses()["bob"]!.scale, 1)
        XCTAssertEqual(line.poses()["bob"]!.place.midX, bob.at.x, accuracy: 0.001)
    }

    /// The line and the names come once everybody is nearly there, and the line doesn't pull at them before.
    func testTheLineWaitsForThem() {
        let near = line(you: filmed, atOnce: false, from: ["bob": small, "you": large])
        XCTAssertEqual(near.come, 0)
        run(near, 0.15) {
            // It hangs as if they had always been there, and doesn't swing once it's seen.
            let link = near.links[0]
            XCTAssertEqual(link.off, link.hang(near.from(link), near.to(link)))
        }
        XCTAssertEqual(near.come, 0)
        run(near, 0.15)
        XCTAssert((0.3...0.8).contains(near.come), "\(near.come)")
        run(near, 0.3)
        XCTAssertEqual(near.come, 1)

        // Whoever is there already isn't pulled along by somebody who comes from far away.
        var (bob, you) = (small, large)
        bob.place = CGRect(x: 155, y: 205, width: 90, height: 90)
        you.place.origin.y = 2000
        let far = line(atOnce: false, from: ["bob": bob, "you": you])
        var most = 0.0
        run(far, 0.3) { most = max(most, (far.knot("bob")!.at - high.at).long) }
        XCTAssertLessThan(most, 1)
        // Later it does, when somebody is pulled at.
        run(far, 4)
        far.hold("you", at: Spot(200, 660))
        run(far, 0.5)
        XCTAssertGreaterThan(far.knot("bob")!.at.y, high.at.y + 10)
    }

    /// Whoever wasn't shown before grows out of nothing, as ever.
    func testSomebodyNewGrows() {
        let line = line(you: filmed, atOnce: false, from: ["you": large])
        XCTAssertEqual(line.knot("bob")!.scale, 0)
        assertNear(high.at, line.knot("bob")?.at, 0)
        run(line, 0.5)
        XCTAssertEqual(line.knot("bob")!.scale, 1)
        // And who's on the line already doesn't begin anew.
        set(line, you: filmed)
        XCTAssertEqual(line.knot("bob")!.scale, 1)
    }

    /// The head and the buttons have found their places a moment after the page has come: nobody glides because of that.
    func testAtFirstNobodyGlides() {
        let line = line()
        run(line, 0.1)
        let grown = line.knot("bob")!.scale
        XCTAssert((0.1...0.9).contains(grown))
        set(line, you: filmed, atOnce: true)
        assertNear(filmed.at, line.knot("you")?.at, 0)
        XCTAssertEqual(line.knot("you")!.pose.place.width, 70)
        XCTAssertEqual(line.knot("bob")!.scale, grown, "but it goes on growing")
    }

    func testWithMovementSwitchedOffTheyAreThereAtOnce() {
        let line = line(you: filmed, atOnce: false, calm: true, from: ["bob": small, "you": large])
        assertNear(filmed.at, line.knot("you")?.at, 0)
        XCTAssertEqual(line.knot("you")!.pose.place.width, 70)
        XCTAssertEqual(line.knot("you")!.scale, 1)
        XCTAssertEqual(line.come, 1)
        XCTAssertFalse(run(line, 0.1))
    }

    /// A picture that took long to draw doesn't throw anybody further than they belong.
    func testASlowPictureIsNoJump() {
        let line = line(you: filmed, atOnce: false, from: ["you": large])
        line.step(0.4, sway: 0)
        XCTAssertGreaterThan(line.knot("you")!.pose.place.width, 300)
    }

    /// Places are counted from somewhere else: nobody notices, and the line doesn't swing.
    func testPlacesCanBeCountedFromSomewhereElse() {
        let way = Spot(120, -80)
        let (one, other) = (line(), line())
        for line in [one, other] {
            run(line, 2)
            set(line, you: filmed)
            run(line, 0.1)
            line.hold("bob", at: Spot(150, 200))
        }
        other.shift(way)
        for _ in 0..<2 {
            for id in ["bob", "you"] {
                assertNear(one.knot(id)!.at + way, other.knot(id)!.at, 0.001)
                XCTAssertEqual(other.knot(id)!.home.place.minX, one.knot(id)!.home.place.minX + 120, accuracy: 0.001)
            }
            for (here, there) in zip(one.points(0, count: 6), other.points(0, count: 6)) { assertNear(here + way, there, 0.001) }
            run(one, 0.1)
            run(other, 0.1)
        }
    }

    func testWhoeverIsGoneIsForgotten() {
        let line = line()
        line.clear()
        XCTAssert(line.knots.isEmpty && line.poses().isEmpty)
        // The next time they come from where they were shown in between.
        set(line, you: filmed, from: ["bob": small, "you": large])
        XCTAssertEqual(line.knot("you")!.pose.place.width, 400)
    }

    /// A finger lands on what's seen there: also on the corners of a moving picture, but not beside a round one.
    func testAFingerFindsWhoeverIsSeenThere() {
        let line = line(you: filmed)
        run(line, 3)
        XCTAssertEqual(line.under(Spot(310, 532)), "you")
        XCTAssertNil(line.under(Spot(301, 580)))
        XCTAssertEqual(line.under(Spot(200, 292)), "bob")
        XCTAssertNil(line.under(Spot(160, 210)), "that's beside the ring")
    }

    // MARK: Somebody comes, leaves, or gets another seat

    private func set(_ line: Line, _ ids: [String], mine: Double? = nil, calm: Bool = false, atOnce: Bool = false) {
        let seats = Seats.inCall(ids.count, mine: mine, size: Spot(360, 560))
        line.set(
            sides: 0...360, people: Array(zip(ids.map { Line.Tied(id: $0, away: $0 == "group") }, seats)), calm: calm, atOnce: atOnce
        )
    }

    private func set(_ line: Line, _ ids: String, mine: Double? = nil) { set(line, ids.components(separatedBy: " "), mine: mine) }

    /// All of them have been there for a while.
    private func inCall(_ ids: [String], mine: Double? = nil, goodbye: Bool = true) -> Line {
        let line = Line(thick: 5, slack: 1.09, room: 4, goodbye: goodbye)
        set(line, ids, mine: mine)
        line.settle()
        return line
    }

    private func inCall(_ ids: String, mine: Double? = nil) -> Line { inCall(ids.components(separatedBy: " "), mine: mine) }

    /// All there's to see of the line, from the first one to the last: the points along each piece of it.
    private func rope(_ line: Line) -> [[Spot]] {
        line.links.indices.filter { line.links[$0].grown > 0.1 }.map { line.points($0, count: 24) }
    }

    /// How far the one that's further from the other is from it.
    private func apart(_ one: [[Spot]], _ other: [[Spot]]) -> Double {
        func far(_ from: [[Spot]], _ to: [[Spot]]) -> Double {
            let ways = to.flatMap { zip($0, $0.dropFirst()).map { (from: $0, way: $1 - $0) } }
            return from.joined().map { spot in
                ways.map { from, way in
                    let off = spot - from
                    let along = (off.x * way.x + off.y * way.y) / max(way.x * way.x + way.y * way.y, 0.001)
                    return (off - way * min(max(along, 0), 1)).long
                }.min() ?? .infinity
            }.max() ?? 0
        }
        return max(far(one, other), far(other, one))
    }

    /// What's seen of everybody, by their id.
    private func faces(_ line: Line) -> [String: CGRect] {
        Dictionary(uniqueKeysWithValues: line.knots.map { ($0.who.id, $0.pose.drawn.place) })
    }

    /// Everybody who has been on a line of up to seven, one of them at a time, with your camera on and without.
    private func each(_ what: (_ all: [String], _ who: String, _ mine: Double?) -> Void) {
        for count in 3...7 {
            let all = (1..<count).map { "\($0)" } + ["you"]
            for mine in [nil, 16 / 9.0] { for who in all.dropLast() { what(all, who, mine) } }
        }
    }

    func testNothingJumpsWhenSomebodyLeaves() {
        each { all, who, mine in
            // All but two of them came later, out of the line.
            let line = inCall([all[0], "you"], mine: mine)
            set(line, all, mine: mine)
            run(line, 8)
            let (rope, faces) = (rope(line), faces(line))
            set(line, all.filter { $0 != who }, mine: mine)
            XCTAssertLessThan(apart(rope, self.rope(line)), 1, "\(who) of \(all)")
            XCTAssertEqual(self.faces(line), faces, "\(who) of \(all)")
            if who == all[0] {
                // In front of who's the first from now on there's no line any more. It's drawn in towards them.
                let other = inCall(all, mine: mine)
                set(other, Array(all.dropFirst()), mine: mine)
                run(other, 0.1)
                let there = other.links[0].there
                XCTAssert((0.2...0.6).contains(there.from) && there.until == 1, "\(who) of \(all): \(there)")
            }
            // Later neither, when they aren't on it any more: then it goes no further than just before or after.
            var (ropes, dropped) = ([self.rope(line)], 0)
            run(line, 0.6) {
                if line.knot(who) != nil { dropped = ropes.count }
                ropes.append(self.rope(line))
            }
            XCTAssertEqual(line.knots.count, all.count - 1)
            guard dropped > 0, dropped + 2 < ropes.count else { return XCTFail("\(who) of \(all): \(dropped)") }
            let steps = (-1...1).map { apart(ropes[dropped + $0], ropes[dropped + $0 + 1]) }
            XCTAssertLessThan(steps[1], max(steps[0], steps[2]) + 1, "\(who) of \(all): \(steps)")
            XCTAssertFalse(run(line, 8), "\(who) of \(all)")
            XCTAssertLessThan(apart(self.rope(inCall(all.filter { $0 != who }, mine: mine)), self.rope(line)), 1, "\(who) of \(all)")
        }
    }

    /// They glide to where the line will run without them, not past it, and it pulls at nobody who stays where they are.
    func testWhoeverLeavesGlidesAway() {
        each { all, who, mine in
            let line = inCall(all, mine: mine)
            run(line, 8)
            set(line, all.filter { $0 != who }, mine: mine)
            let from = line.knot(who)!.at
            let stay = line.knots.filter { !$0.goes && ($0.at - $0.seat.at).long < 1 }
            var (at, speed, far, before) = (from, 0.0, 0.0, angles(line))
            run(line, 0.6) {
                if let knot = line.knot(who) {
                    let now = (knot.at - at).long
                    XCTAssertLessThan(now, speed + 10, "\(who) of \(all) jumps")
                    (at, speed) = (knot.at, now)
                    far = max(far, (at - from).long)
                }
                for knot in stay { assertNear(knot.seat.at, knot.at) }
                before = assertTurnsSlowly(line, before, 25)
            }
            XCTAssertLessThan(far, (at - from).long + 1, "\(who) of \(all)")
        }
    }

    /// Each goes to where the line will be nearest to them.
    func testTwoWhoLeaveAtOnceDoNotRunIntoEachOther() {
        let line = inCall("a b c d you", mine: 16 / 9)
        set(line, "a d you", mine: 16 / 9)
        let (b, c) = (line.knot("b")!, line.knot("c")!)
        run(line, 0.2) { XCTAssertGreaterThan((b.at - c.at).long, b.pose.drawn.place.width * 0.8) }
    }

    /// As long as there's something to see of them, the line stays tied to the sides of them it runs to.
    func testTheLineDoesNotRunThroughWhoeverLeaves() {
        let line = inCall("a b c you")
        set(line, "a b you")
        let leaves = line.knot("c")!
        run(line, 0.2) {
            for link in line.links where link.first === leaves || link.second === leaves {
                let course = line.course(link)
                let nearest = (0...20).map { (course.at(Double($0) / 20) - leaves.at).long }.min()!
                XCTAssertGreaterThan(nearest, leaves.pose.drawn.place.width / 2 - 1)
            }
        }
    }

    /// Who's there is said again whenever anything changes. That's nothing to whoever is on their way out.
    func testWhoeverLeavesGoesOnWhateverElseChanges() {
        let (one, other) = (inCall("a b c you", mine: 16 / 9), inCall("a b c you", mine: 16 / 9))
        for line in [one, other] {
            set(line, "a c you", mine: 16 / 9)
            run(line, 0.1)
        }
        set(other, "a c you", mine: 16 / 9)
        for line in [one, other] { run(line, 0.05) }
        assertNear(one.knot("b")!.at, other.knot("b")?.at, 0.1)
        XCTAssertLessThan(apart(rope(one), rope(other)), 0.1)
    }

    /// The first of them is gone while the other one still goes, and takes the line along.
    func testNothingJumpsWhenOneOfTwoWhoLeaveIsGone() {
        let line = inCall("a b c you")
        set(line, "a c you")
        run(line, 0.12)
        set(line, "a you")
        var (steps, counts, last) = ([Double](), [Int](), rope(line))
        run(line, 0.8) {
            let now = rope(line)
            steps.append(apart(last, now))
            counts.append(line.knots.count)
            last = now
        }
        XCTAssertEqual(Set(counts), [4, 3, 2])
        // No further in any step than in those beside it.
        for at in 1..<(steps.count - 1) { XCTAssertLessThan(steps[at], max(steps[at - 1], steps[at + 1]) + 1, "\(at) of \(steps), \(counts)") }
    }

    /// You hold somebody far above the others, and the rows change.
    func testTheLineIsNotWoundRoundAnybody() {
        let line = inCall("a b c d you")
        line.hold("d", at: Spot(300, 30))
        run(line, 1)
        set(line, "b c d you")
        var before = angles(line)
        run(line, 0.5) { before = assertTurnsSlowly(line, before, 20) }
    }

    /// Where the pieces between two of them are tied, to one and to the other.
    private func angles(_ line: Line) -> [[ObjectIdentifier]: [Double]] {
        Dictionary(uniqueKeysWithValues: line.links.map { link in
            ([link.first, link.second].map(ObjectIdentifier.init), [line.leaves(link), line.comes(link)])
        })
    }

    private func assertTurnsSlowly(
        _ rope: Line, _ before: [[ObjectIdentifier]: [Double]], _ most: Double, line: UInt = #line
    ) -> [[ObjectIdentifier]: [Double]] {
        let now = angles(rope)
        for (ends, turned) in now {
            for (a, b) in zip(turned, before[ends] ?? turned) { XCTAssertEqual(a, b, accuracy: most, line: line) }
        }
        return now
    }

    /// Whoever is back before they were gone goes to their seat as fast as anybody who comes from somewhere else.
    func testWhoeverIsBackInAMomentIsSoonWhereTheyBelong() {
        let line = inCall("a b you")
        set(line, "a you")
        run(line, 0.15)
        let bob = line.knot("b")!
        let off = (bob.at - bob.seat.at).long
        set(line, "a b you")
        XCTAssert(line.knot("b") === bob)
        run(line, 0.35)
        XCTAssertGreaterThan(off, 50)
        assertNear(bob.seat.at, bob.at, 3)
    }

    func testNothingJumpsWhenSomebodyComes() {
        each { all, who, mine in
            let line = inCall(all.filter { $0 != who }, mine: mine)
            let (rope, faces) = (rope(line), faces(line))
            set(line, all, mine: mine)
            let new = line.knot(who)!
            XCTAssertEqual(self.faces(line).filter { $0.key != who }, faces, "\(who) of \(all)")
            XCTAssertEqual(new.scale, 0, "they're still to grow")
            if who != all[0] {
                XCTAssertLessThan(apart(rope, self.rope(line)), 1, "\(who) of \(all)")
                XCTAssertLessThan(rope.joined().map { ($0 - new.at).long }.min()!, 3, "out of the line")
            } else {
                // In front of the first one there's no line yet. It grows out of who was the first until now.
                run(line, 0.1)
                let there = line.links[0].there
                XCTAssert((0.5...0.8).contains(there.from) && there.until == 1, "\(who) of \(all): \(there)")
            }
            run(line, 0.35)
            XCTAssertEqual(new.scale, 1)
            XCTAssertFalse(run(line, 8), "\(who) of \(all)")
            XCTAssertLessThan(apart(self.rope(inCall(all, mine: mine)), self.rope(line)), 1, "\(who) of \(all)")
        }
    }

    /// Also while everything still moves from the last time, and they come back at once.
    func testNothingJumpsWhenTheyComeAndLeaveQuickly() {
        let line = inCall("a b c you")
        let waits = [0.05, 0.12, 0.02, 0.2, 0.07, 0.3, 0.1]
        for (at, people) in ["a c you", "a b c you", "a you", "a b you", "b c you", "a b c you", "you", "a you", "c you"].enumerated() {
            let (rope, faces) = (rope(line), faces(line))
            set(line, people)
            XCTAssertLessThan(apart(rope, self.rope(line)), 1, people)
            XCTAssertEqual(self.faces(line).filter { faces[$0.key] != nil }, faces, people)
            var then = Dictionary(uniqueKeysWithValues: line.knots.map { (ObjectIdentifier($0), ($0.at, 0.0)) })
            run(line, waits[at % waits.count]) {
                for knot in line.knots {
                    guard let (last, speed) = then[ObjectIdentifier(knot)] else { return XCTFail("\(people): \(knot.who.id) is somebody else") }
                    let now = (knot.at - last).long
                    if knot.goes { XCTAssertLessThan(now, speed + 15, "\(people): \(knot.who.id) jumps") }
                    then[ObjectIdentifier(knot)] = (knot.at, now)
                }
            }
        }
        XCTAssertFalse(run(line, 8))
        XCTAssertEqual(line.knots.map(\.who.id), ["c", "you"])
        XCTAssertLessThan(apart(rope(inCall("c you")), rope(line)), 1)
    }

    /// What runs between two of them only from now on hangs there as it should, and doesn't begin to swing.
    func testANewPieceDoesNotSwing() {
        let line = inCall("a b you")
        set(line, "a b c you")
        XCTAssert(line.links[1].second === line.knot("c"))
        for link in line.links.dropFirst() { assertNear(link.hang(line.from(link), line.to(link)), link.off, 0.001) }
    }

    /// Whoever comes or leaves between two of them is on the line of those two until they're there or gone: so its colours
    /// go on, too.
    func testWhatIsBesideThemIsAPartOfTheLineWithoutThem() {
        let line = inCall("a b you")
        XCTAssert(line.links.allSatisfy { line.part($0) == nil })
        func assertPart(_ at: Int, _ begin: Double, _ end: Double, of: String, file: StaticString = #filePath, _ number: UInt = #line) {
            guard let part = line.part(line.links[at]) else { return XCTFail("it's no part", file: file, line: number) }
            XCTAssertEqual([part.all.first.who.id, part.all.second.who.id], of.components(separatedBy: " "), file: file, line: number)
            XCTAssertEqual(part.begin, begin, accuracy: 0.001, file: file, line: number)
            XCTAssertEqual(part.end, end, accuracy: 0.001, file: file, line: number)
        }
        set(line, "a c d b you")
        for at in 0..<3 { assertPart(at, Double(at) / 3, Double(at + 1) / 3, of: "a b") }
        XCTAssertNil(line.part(line.links[3]))
        run(line, 8)
        XCTAssert(line.links.allSatisfy { line.part($0) == nil })
        // They ride on it where it's nearest to them.
        set(line, "a d b you")
        guard let rope = line.part(line.links[0])?.all else { return XCTFail("it's no part") }
        let along = line.course(rope).nearest(line.knot("c")!.at)
        XCTAssert((0.1...0.9).contains(along), "\(along)")
        assertPart(0, 0, along, of: "a d")
        assertPart(1, along, 1, of: "a d")
        XCTAssertNil(line.part(line.links[2]))
    }

    /// The line doesn't pull everybody together when there are fewer of them: they go to their seats like anybody who's moved.
    func testNobodyIsThrownAbout() {
        let line = inCall("a b you")
        set(line, "a you")
        let a = line.knot("a")!
        let (from, to) = (a.at, a.seat.at)
        var most = 0.0
        run(line, 1.5) { most = max(most, (a.at - from).long) }
        XCTAssertLessThan(most, (to - from).long * 1.1)
    }

    /// The first one who answers in a group takes the place of its picture, and nothing of the line moves.
    func testWhoeverAnswersTakesThePlaceOfTheGroup() {
        let line = inCall("group you")
        let (rope, place) = (rope(line), line.knot("group")!.at)
        set(line, "bob you")
        XCTAssertEqual(self.rope(line), rope)
        XCTAssertEqual(line.knots.map(\.who.id), ["bob", "you"])
        let bob = line.knot("bob")!
        assertNear(place, bob.at, 0)
        XCTAssertEqual(bob.scale, 1)
        // Until they've taken it, both are there.
        XCTAssert(line.knot("group") === bob)
        XCTAssertEqual([line.seen("bob"), line.seen("group")], [0, 1])
        XCTAssertEqual(bob.here, 0, "still on dots")
        run(line, 0.1)
        XCTAssert((0.3...0.6).contains(line.seen("bob")), "\(line.seen("bob"))")
        run(line, 0.2)
        XCTAssertEqual([line.seen("bob"), line.seen("group"), bob.here], [1, 0, 1])
        // And the other way round, when nobody else is left.
        set(line, "group you")
        XCTAssertEqual(line.knots.map(\.who.id), ["group", "you"])
        run(line, 0.3)
        XCTAssertEqual(line.knot("group")!.here, 0)
    }

    /// Somebody who leaves can't be held, heard or found any more, and is shown until they're gone.
    func testWhoeverLeavesIsLeftInPeace() {
        let line = inCall("a b you")
        let there = line.knot("b")!.at
        XCTAssertEqual(line.under(there), "b")
        line.hold("b", at: Spot(200, 400))
        line.setLoud("b", 1)
        run(line, 0.1)
        set(line, "a you")
        line.hold("b", at: Spot(10, 10))
        line.setLoud("b", 1)
        let b = line.knot("b")!
        XCTAssertNil(b.held)
        XCTAssertEqual(b.louder, 0)
        XCTAssertNil(line.under(b.at))
        XCTAssertEqual(Set(line.poses().keys), ["a", "b", "you"], "shown in another way they fade where they are")
        run(line, 0.3)
        XCTAssertEqual(b.scale, 0)
        XCTAssertNotNil(line.knot("b"), "until the line has hung itself straight")
        run(line, 0.7)
        XCTAssertNil(line.knot("b"))
    }

    /// With movement switched off, and where nobody would be shown, they're gone at once.
    func testWhoeverLeavesIsGoneAtOnceWhereNothingMoves() {
        func left(calm: Bool = false, atOnce: Bool = false, goodbye: Bool = true) -> [String] {
            let line = inCall(["a", "b", "you"], goodbye: goodbye)
            set(line, ["a", "you"], calm: calm, atOnce: atOnce)
            return line.knots.map(\.who.id)
        }
        XCTAssertEqual(left(), ["a", "b", "you"])
        XCTAssertEqual(left(calm: true), ["a", "you"])
        XCTAssertEqual(left(atOnce: true), ["a", "you"])
        XCTAssertEqual(left(goodbye: false), ["a", "you"])
        let line = inCall("a b you")
        set(line, "a you")
        line.settle()
        XCTAssertEqual(line.knots.count, 2)
    }

    /// Their name goes from one side of their picture to the other, and isn't there at once.
    func testANameGoesToTheOtherSide() {
        let line = inCall("a b you")
        XCTAssertEqual(line.knots.map(\.above), [0, 0, 0])
        set(line, "a you")
        XCTAssertEqual(line.knot("a")!.above, 0)
        run(line, 0.1)
        XCTAssertEqual(line.knot("a")!.above, 2 / 3, accuracy: 0.01)
        run(line, 0.1)
        XCTAssertEqual(line.knot("a")!.above, 1)
        XCTAssertEqual(inCall("a you").knots.map(\.above), [1, 0])
    }

    private func overTheChats(_ line: Line, _ ids: String, ends: Bool = false) {
        let all = ids.components(separatedBy: " ")
        let seats = Seats.besideEachOther(all.count)
        line.set(
            sides: 0...490, people: Array(zip(all.map { Line.Tied(id: $0) }, seats)),
            start: ends ? Line.End(at: Spot(-12, seats[0].at.y)) : nil, end: ends ? Line.End(at: Spot(500, seats.last!.at.y)) : nil
        )
    }

    /// Over the chats the line runs on past both ends, and nobody of the others jumps when the one who wrote last goes to the
    /// front.
    func testTheLineOverTheChatsGoesOnToo() {
        let line = Line(thick: 3.2, slack: 1.2, deepest: 18)
        overTheChats(line, "a b c d", ends: true)
        line.settle()
        for now in ["c a b d", "c a d", "c e a d", "d c e a"] {
            let rope = rope(line)
            overTheChats(line, now, ends: true)
            let off = self.rope(line).joined().map { a in rope.joined().map { (a - $0).long }.min()! }.max()!
            // No further than from the middle of a face to its edge: it runs on over whoever isn't between two of them any more.
            XCTAssertLessThan(off, 37, now)
            run(line, 0.2)
        }
        XCTAssertFalse(run(line, 8))
    }

    /// Two of them change places over the chats: what runs between them stays where it was, whoever it begins at now.
    func testTheRopeBetweenTwoWhoChangePlacesStays() {
        let line = Line(thick: 3.2, slack: 1.2, deepest: 18)
        overTheChats(line, "a b c")
        line.settle()
        let rope = line.points(0, count: 50)
        overTheChats(line, "b a c")
        for (was, now) in zip(rope, line.points(0, count: 50).reversed()) { assertNear(was, now) }
    }
}
