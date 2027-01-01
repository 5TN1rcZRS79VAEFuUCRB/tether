import XCTest

@testable import Tether

/// How a piece of the line runs, and how it's cut into parts and put together again.
final class CourseTests: XCTestCase {
    private let way = Course(from: Spot(0, 0), one: Spot(40, 90), two: Spot(150, 120), to: Spot(200, 20), leaves: 60, comes: 110)
    private let parts = (0...10).map { Double($0) / 10 }

    private func assertNear(_ wanted: Spot, _ there: Spot, _ off: Double = 0.001, line: UInt = #line) {
        XCTAssertLessThanOrEqual((wanted - there).long, off, "\(there) and not \(wanted)", line: line)
    }

    func testAPartRunsWhereTheWholeDoes() {
        let part = way.part(0.3, 0.8)
        for at in parts { assertNear(way.at(0.3 + 0.5 * at), part.at(at)) }
        // There it leaves and comes the way it runs, and at the ends as it did.
        assertNear(.towards(part.leaves), way.way(0.3) / way.way(0.3).long)
        assertNear(.towards(part.comes), -way.way(0.8) / way.way(0.8).long)
        XCTAssertEqual(way.part(0, 0.8).leaves, 60)
        XCTAssertEqual(way.part(0.3, 1).comes, 110)
    }

    func testItsPartsTogetherAreTheWholeAgain() {
        for cut in [0.2, 0.5, 0.85] {
            let whole = way.part(0, cut).then(way.part(cut, 1))
            for at in parts { assertNear(way.at(at), whole.at(at)) }
            XCTAssertEqual([whole.leaves, whole.comes], [60, 110])
        }
    }

    /// They end and begin at two sides of somebody who's gone now, and point elsewhere there.
    func testTwoThatMeetAtACornerAreOneThroughTheMiddle() {
        let next = Course(from: Spot(220, 30), one: Spot(230, 120), two: Spot(330, 90), to: Spot(400, 0), leaves: 80, comes: 130)
        let whole = way.then(next)
        assertNear(Spot(0, 0), whole.from)
        assertNear(Spot(400, 0), whole.to)
        let middle = Spot(210, 25)
        assertNear(middle, whole.at(whole.nearest(middle)), 0.1)
        XCTAssertEqual([whole.leaves, whole.comes], [60, 130])
    }

    func testFromItsEndItRunsBack() {
        for at in parts { assertNear(way.at(1 - at), way.back.at(at)) }
        XCTAssertEqual([way.back.leaves, way.back.comes], [110, 60])
    }

    func testWhatsBesideItIsNearestToOnePointOfIt() {
        for at in [0.03, 0.33, 0.71, 1] {
            let way = self.way.way(at)
            XCTAssertEqual(self.way.nearest(self.way.at(at) + Spot(-way.y, way.x) / way.long * 9), at, accuracy: 0.001)
        }
        XCTAssertEqual(way.nearest(Spot(-50, -20)), 0)
    }

    func testItComesOutOfAFaceAtItsEdge() {
        let face = way.at(0.4)
        for end in [0.0, 1] {
            let edge = way.edge(face, 22, from: 0.4, to: end)
            XCTAssertEqual((way.at(edge) - face).long, 22, accuracy: 0.1)
            XCTAssertEqual(edge > 0.4, end > 0.4)
        }
        // Who it doesn't run through cuts nothing off.
        XCTAssertEqual(way.edge(face + Spot(0, 50), 22, from: 0.4, to: 1), 0.4)
    }

    func testATurnIsTheShorterWayRound() {
        for (turn, shorter) in [(10.0, 10.0), (350, -10), (-350, 10), (190, -170), (720, 0)] {
            XCTAssertEqual(shortest(turn), shorter, accuracy: 0.001)
        }
    }
}
