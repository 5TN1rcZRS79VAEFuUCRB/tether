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
            let (from, to) = near.tips(0)
            XCTAssertEqual(near.links[0].off, near.links[0].hang(from, to))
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
}
