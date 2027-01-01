import XCTest

@testable import Tether

/// What everything on a call's page moves with; and a shared screen there, which goes to where it belongs from where it was
/// shown before.
@MainActor
final class SoloTests: XCTestCase {
    /// Over everybody on one line.
    private let home = CGRect(x: 8, y: 300, width: 384, height: 216)
    /// Among the pictures.
    private let large = Pose(place: CGRect(x: 0, y: 48, width: 400, height: 225), face: 1, corners: SIMD4(repeating: 6))
    /// On the whole display.
    private let whole = CGRect(x: 0, y: 300, width: 400, height: 225)

    @discardableResult
    private func run(_ solo: Solo, _ seconds: Double, _ each: () -> Void = {}) -> Bool {
        var busy = true
        for _ in 0..<Int((seconds * 60).rounded()) {
            busy = solo.move(1 / 60)
            each()
        }
        return busy
    }

    private func place(_ solo: Solo) -> CGRect { solo.pose.place }

    private func assertAt(_ middle: Spot, _ wide: Double, _ place: CGRect, line: UInt = #line) {
        let far = [middle.x - place.midX, middle.y - place.midY, wide - place.width, wide * 225 / 400 - place.height]
        XCTAssert(far.allSatisfy { abs($0) < 0.01 }, "\(place)", line: line)
    }

    // MARK: Springs

    /// Every number of a pose gets there, without going much too far, and then it rests.
    func testAPoseGetsWhereItShouldBe() {
        var springs = Springs()
        springs.begins(Pose(place: CGRect(x: 10, y: 20, width: 90, height: 90), face: 72, ring: 5, round: 1, corners: SIMD4(1, 2, 3, 4)))
        let goal = Pose(place: CGRect(x: 0, y: 400, width: 400, height: 396), face: 120, corners: SIMD4(20, 20, 0, 0), lift: 8)
        springs.home = goal
        XCTAssertFalse(springs.rests)
        var (downs, steps) = ([Double](), 0)
        while springs.step(1 / 60) {
            downs.append(springs.now.place.minY)
            steps += 1
            if steps > 300 { return XCTFail("it never stops") }
        }
        XCTAssertEqual(springs.now, goal)
        XCTAssert(springs.rests)
        XCTAssertGreaterThan(downs[20], 380, "it's nearly there after a third of a second")
        XCTAssertLessThan(downs.max()!, 404)
        // It takes about as long however often it's looked at.
        var often = Springs()
        often.begins(Pose(place: CGRect(x: 10, y: 20, width: 90, height: 90)))
        often.home = goal
        for _ in 0..<12 { _ = often.step(1 / 120) }
        XCTAssertEqual(often.now.place.minY, downs[5], accuracy: 20)
    }

    /// Nothing gets smaller than nothing on the way, where it goes a little too far.
    func testNothingIsLessThanNothing() {
        var springs = Springs()
        springs.begins(
            Pose(place: CGRect(x: 0, y: 0, width: 800, height: 800), face: 300, ring: 30, round: 1, corners: SIMD4(repeating: 60), lift: 90)
        )
        springs.home = Pose(place: CGRect(x: 0, y: 0, width: 2, height: 2), face: 1)
        for _ in 0..<120 {
            _ = springs.step(1 / 60)
            let now = springs.now
            XCTAssert(now.place.width >= 1 && now.place.height >= 1 && now.face >= 1)
            XCTAssert(now.ring >= 0 && now.lift >= 0 && (0...1).contains(now.round) && now.corners.min() >= 0)
        }
    }

    /// Whatever waits comes after a moment, a little at a time, and it begins anew each time.
    func testWhatWaitsComesLater() {
        var later = Later()
        XCTAssertEqual(later.come, 1)
        later.again()
        XCTAssertEqual(later.come, 0)
        for _ in 0..<9 { XCTAssert(later.step(1 / 60)) }
        XCTAssertEqual(later.come, 0)
        for _ in 0..<8 { XCTAssert(later.step(1 / 60)) }
        XCTAssert((0.3...0.7).contains(later.come), "\(later.come)")
        for _ in 0..<12 { _ = later.step(1 / 60) }
        XCTAssertEqual(later.come, 1)
        XCTAssertFalse(later.step(1 / 60))
        later.again()
        later.atOnce()
        XCTAssertEqual(later.come, 1)
    }

    /// What isn't wanted any more goes from however much of it there is, and quickly.
    func testWhatIsntWantedGoesAtOnce() {
        var later = Later()
        XCTAssertFalse(later.step(1 / 60))
        later.end()
        XCTAssertFalse(later.over)
        for _ in 0..<4 { XCTAssert(later.step(1 / 60)) }
        XCTAssert((0.3...0.6).contains(later.come), "\(later.come)")
        for _ in 0..<4 { _ = later.step(1 / 60) }
        XCTAssertEqual(later.come, 0)
        XCTAssertFalse(later.step(1 / 60))
        XCTAssert(later.over)
        // It hadn't come yet.
        var soon = Later()
        soon.again()
        XCTAssertFalse(soon.over)
        soon.end()
        XCTAssert(soon.over)
    }

    /// Somebody who's drawn a little larger goes on from there, and not from where they'd be without that.
    func testAPoseThatsDrawnLargerIsThatLarge() {
        let pose = Pose(place: CGRect(x: 100, y: 100, width: 100, height: 50), face: 40, ring: 5, scale: 1.1).drawn
        XCTAssertEqual(pose.place.minX, 95, accuracy: 0.001)
        XCTAssertEqual(pose.place.height, 55, accuracy: 0.001)
        XCTAssertEqual(pose.face, 44, accuracy: 0.001)
        XCTAssertEqual(pose.ring, 5.5, accuracy: 0.001)
        XCTAssertEqual(pose.scale, 1)
    }

    // MARK: A shared screen

    func testItGoesOnFromWhereItWas() {
        let solo = Solo()
        solo.comes(from: large)
        solo.belongs(home, corner: 14, still: false)
        XCTAssertEqual(place(solo), large.place)
        XCTAssertEqual(solo.pose.cut[0], 6)
        XCTAssertEqual(solo.below(home), Spot(0, 273 - 516), "what's under it goes along")
        XCTAssertEqual(solo.beside, 0, "and can't be seen yet")
        XCTAssertEqual(solo.seen, large, "that's also where the next one goes on from")
        // It's nearly there after a third of a second, and doesn't go much too far.
        var ways: [Double] = []
        func look() { ways.append(place(solo).minY) }
        run(solo, 0.35, look)
        XCTAssert(zip(ways, ways.dropFirst()).allSatisfy { $1 > $0 } && ways.first! < 80 && ways.last! > 280, "\(ways)")
        run(solo, 0.5, look)
        XCTAssertLessThan(ways.max()!, 306)
        XCTAssertFalse(run(solo, 3), "it never stops")
        XCTAssertEqual(place(solo), home)
        XCTAssertEqual([solo.pose.cut[0], solo.below(home).y, solo.beside], [14, 0, 1])
        XCTAssert(solo.rests)
    }

    /// It's shared from now on: it appears where it belongs.
    func testWhereNothingWasItAppearsInItsPlace() {
        let solo = Solo()
        XCTAssertNil(solo.seen)
        solo.comes(from: nil)
        solo.belongs(home, corner: 14, still: false)
        XCTAssertEqual(place(solo), home)
        XCTAssertEqual(solo.pose.there, 0)
        run(solo, 0.1)
        XCTAssert((0.2...0.6).contains(solo.pose.there))
        XCTAssertFalse(run(solo, 1))
        XCTAssertEqual(solo.pose.there, 1)
        // The page is closed, and comes again.
        solo.comes(from: nil)
        XCTAssertNil(solo.seen)
    }

    func testOnTheSamePageItGlides() {
        let solo = Solo()
        solo.belongs(home, corner: 14, still: false, atOnce: true)
        XCTAssertEqual(solo.pose.there, 1)
        let lower = home.offsetBy(dx: 0, dy: 60)
        solo.belongs(lower, corner: 14, still: false)
        XCTAssertEqual(place(solo), home)
        run(solo, 0.1)
        XCTAssert((305...355).contains(place(solo).minY), "\(place(solo))")
        // It's said again and again meanwhile, which changes nothing.
        let there = place(solo)
        solo.belongs(lower, corner: 14, still: false)
        XCTAssertEqual(place(solo), there)
        // It turns round where it is, if that's another place again.
        solo.belongs(home, corner: 14, still: false)
        XCTAssertEqual(place(solo), there)
        run(solo, 3)
        XCTAssertEqual(place(solo), home)
    }

    func testWithMovementSwitchedOffItIsThereAtOnce() {
        let solo = Solo()
        solo.comes(from: large)
        solo.belongs(home, corner: 14, still: true)
        XCTAssertEqual(place(solo), home)
        XCTAssertEqual([solo.pose.cut[0], solo.pose.there, solo.beside], [14, 1, 1])
        XCTAssertFalse(solo.awake)
        XCTAssertFalse(run(solo, 0.1))
    }

    /// It stays under the finger, and is a little smaller further down. Nothing else moves it meanwhile.
    func testAFingerTakesItAlong() {
        let solo = Solo()
        solo.belongs(whole, corner: 0, still: false, atOnce: true)
        XCTAssert(solo.rests)
        solo.pull(Spot(10, 60))
        solo.pull(Spot(10, 40))
        XCTAssertEqual(solo.pulled, Spot(20, 100))
        XCTAssertFalse(solo.rests)
        assertAt(Spot(220, 512.5), 360, place(solo))
        XCTAssertFalse(run(solo, 0.5), "it's held")
        assertAt(Spot(220, 512.5), 360, place(solo))
        // Never much smaller, and not at all further up.
        solo.pull(Spot(0, 700))
        XCTAssertEqual(place(solo).width, 280, accuracy: 0.01)
        solo.pull(Spot(0, -900))
        assertAt(Spot(220, 312.5), 400, place(solo))
    }

    /// With the finger's speed: first it still goes on, then it turns round.
    func testLetGoItGoesBack() {
        let solo = Solo()
        solo.belongs(whole, corner: 0, still: false, atOnce: true)
        solo.pull(Spot(0, 50))
        solo.letGo(Spot(0, 900))
        XCTAssertEqual(solo.pulled, .zero)
        var ways = [place(solo).minY]
        run(solo, 0.5) { ways.append(place(solo).minY) }
        XCTAssert(ways[2] > ways[0] + 5 && ways.last! < ways[0], "\(ways)")
        XCTAssertFalse(run(solo, 3))
        XCTAssertEqual(place(solo), whole)
        XCTAssert(solo.rests)
        // Somebody takes it again: that counts from there.
        solo.pull(Spot(0, 30))
        XCTAssertEqual(solo.pulled, Spot(0, 30))
    }

    /// Pulled far enough, it goes from there to where it's shown next.
    func testPulledAwayItGoesOnFromThere() {
        let solo = Solo()
        solo.belongs(whole, corner: 0, still: false, atOnce: true)
        solo.pull(Spot(30, 200))
        let pulled = place(solo)
        solo.letGo(.zero)
        solo.belongs(home, corner: 14, still: false)
        XCTAssertEqual(place(solo), pulled)
        XCTAssertEqual(solo.seen?.place, pulled)
        run(solo, 3)
        XCTAssertEqual(place(solo), home)
    }

    /// Places are counted from somewhere else: it goes on from there, as fast as it just went.
    func testPlacesCanBeCountedFromSomewhereElse() {
        let (one, other) = (Solo(), Solo())
        for solo in [one, other] {
            solo.comes(from: large)
            solo.belongs(home, corner: 14, still: false)
            run(solo, 0.1)
        }
        other.shift(Spot(-60, 90))
        for _ in 0..<2 {
            XCTAssertEqual(place(other).midX, place(one).midX - 60, accuracy: 0.001)
            XCTAssertEqual(place(other).minY, place(one).minY + 90, accuracy: 0.001)
            XCTAssertEqual(other.home.place, one.home.place.offsetBy(dx: -60, dy: 90))
            run(one, 0.1)
            run(other, 0.1)
        }
        // What's under it goes along across as well.
        XCTAssertEqual(other.below(home.offsetBy(dx: -60, dy: 90)).y, one.below(home).y, accuracy: 0.001)
        XCTAssertEqual(other.below(home).x, -60, accuracy: 0.001)
    }

    /// Whatever shows it is drawn again with each picture while it moves, and not at all afterwards.
    func testItSleepsOnceItRests() {
        let solo = Solo()
        solo.comes(from: large)
        solo.belongs(home, corner: 14, still: false)
        XCTAssert(solo.awake)
        var now = Date(timeIntervalSince1970: 1000)
        for _ in 0..<240 {
            let (before, number) = (solo.pose, solo.places)
            now += 1 / 60
            solo.step(to: now)
            if solo.pose != before { XCTAssertNotEqual(solo.places, number, "nobody sees it") }
        }
        XCTAssertFalse(solo.awake)
        let number = solo.places
        solo.step(to: now + 1)
        XCTAssertEqual(solo.places, number)
    }
}
