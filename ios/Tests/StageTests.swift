import XCTest
@testable import Tether

/// Where everybody's picture is in a video call, how they get there, and the line between them.
final class StageTests: XCTestCase {
    private let display = Spot(400, 800)
    private let hues = ["bob": Hue(3), "robin": Hue(5), "sam": Hue(1), "you": Hue(4)]

    private func who(_ ids: [String]) -> [(id: String, hue: Hue)] { ids.map { ($0, hues[$0]!) } }

    /// Where a piece is on somebody's right side, it has nearly reached the second of their colours.
    private let (right, left) = (Hue.spot(Spot(1, 0)), Hue.spot(Spot(-1, 0)))

    /// It goes from there in the one's colours to there in the other's.
    private func assertEnds(_ wire: Stage.Wire, _ one: String, _ leaves: Double, _ other: String, _ comes: Double, line: UInt = #line) {
        assertSame(wire.colours.first, hues[one]!.at((leaves * 8).rounded() / 8), line: line)
        assertSame(wire.colours.last, hues[other]!.at((comes * 8).rounded() / 8), line: line)
    }

    private func pane(_ kind: PaneKind, _ x: Double, _ y: Double, _ width: Double, _ height: Double) -> CallPane {
        CallPane(kind: kind, x: x, y: y, width: width, height: height)
    }

    private func places(
        _ people: [CallPane], screen: CallPane? = nil, pieces: [CallPiece] = [], knots: [CallKnot] = [], strung: [UInt32] = [], beyond: UInt32? = nil
    ) -> CallPanes {
        CallPanes(people: people, screen: screen, pieces: pieces, knots: knots, strung: strung, beyond: beyond)
    }

    private func piece(_ from: Spot, _ to: Spot, _ beside: [UInt32], of: UInt32? = nil) -> CallPiece {
        CallPiece(fromX: from.x, fromY: from.y, toX: to.x, toY: to.y, beside: beside, of: of)
    }

    private var corner: CallPane { pane(.small, 300, 660, 86, 129) }

    /// One other, and you in the corner.
    private var two: CallPanes { places([pane(.whole, 0, 0, 400, 800), corner], strung: [1], beyond: 0) }

    /// One above the other, and you in the corner.
    private var three: CallPanes {
        places(
            [pane(.filling, 0, 0, 400, 396), pane(.filling, 0, 404, 400, 396), corner],
            pieces: [piece(Spot(0, 400), Spot(400, 400), [0, 1])], strung: [2]
        )
    }

    /// The first one large, and everybody else on the line.
    private var large: CallPanes {
        places([pane(.whole, 0, 0, 400, 800), pane(.small, 200, 690, 58, 87), corner], strung: [1, 2], beyond: 0)
    }

    private func stage(_ places: CallPanes, _ ids: [String], still: Bool = false) -> Stage {
        let stage = Stage()
        stage.set(size: display, who: who(ids), places: places, still: still)
        return stage
    }

    @discardableResult
    private func run(_ stage: Stage, _ seconds: Double) -> Bool {
        var busy = true
        for _ in 0..<Int((seconds * 60).rounded()) { busy = stage.step(1 / 60) }
        return busy
    }

    private func assertAt(_ wanted: CGRect, _ pane: Stage.Pane?, line: UInt = #line) {
        guard let there = pane?.place else { return XCTFail("nobody's there", line: line) }
        let far = [wanted.minX - there.minX, wanted.minY - there.minY, wanted.width - there.width, wanted.height - there.height]
        XCTAssert(far.allSatisfy { abs($0) < 0.1 }, "\(there) and not \(wanted)", line: line)
    }

    /// The straight way, or the bow it hangs in.
    private func calm(_ wire: Stage.Wire, _ part: Double) -> Spot {
        wire.from + (wire.to - wire.from) * part + wire.sag * (4 * part * (1 - part))
    }

    /// How far the piece goes away from that at most.
    private func swing(_ wire: Stage.Wire, _ steps: ClosedRange<Int> = 0...60) -> Double {
        steps.map { (wire.point(Double($0) / 60) - calm(wire, Double($0) / 60)).long }.max()!
    }

    func testEverythingIsThereWhenItBegins() {
        let stage = stage(three, ["bob", "robin", "you"])
        assertAt(CGRect(x: 0, y: 404, width: 400, height: 396), stage.pane("robin"))
        assertAt(CGRect(x: 300, y: 660, width: 86, height: 129), stage.pane("you"))
        XCTAssert(stage.panes.allSatisfy { $0.there == 1 })
        XCTAssertEqual(stage.come, 1)
        XCTAssertFalse(run(stage, 0.1), "there's nothing left to do")
        XCTAssertFalse(stage.gliding)
    }

    func testWhoeverComesIsWhereTheyBelongAndTheOthersMakeRoom() {
        let stage = stage(two, ["bob", "you"])
        stage.set(size: display, who: who(["bob", "robin", "you"]), places: three, still: false)
        assertAt(CGRect(x: 0, y: 404, width: 400, height: 396), stage.pane("robin"))
        XCTAssertEqual(stage.pane("robin")?.there, 0)
        assertAt(CGRect(x: 0, y: 0, width: 400, height: 800), stage.pane("bob"))
        XCTAssertEqual(stage.pane("bob")?.there, 1)

        XCTAssert(run(stage, 0.1))
        XCTAssert(stage.gliding)
        XCTAssert((0.3...0.5).contains(stage.pane("robin")!.there), "\(stage.pane("robin")!.there)")
        XCTAssert((420...780).contains(stage.pane("bob")!.place.height), "\(stage.pane("bob")!.place)")
        XCTAssertFalse(run(stage, 2), "it never stops")
        assertAt(CGRect(x: 0, y: 0, width: 400, height: 396), stage.pane("bob"))
        XCTAssertEqual(stage.pane("robin")?.there, 1)

        // And whoever goes is gone.
        stage.set(size: display, who: who(["bob", "you"]), places: two, still: false)
        XCTAssertNil(stage.pane("robin"))
    }

    /// They'd run right across them otherwise.
    func testTheLineWaitsUntilThePicturesHaveMadeRoom() {
        let stage = stage(two, ["bob", "you"])
        stage.set(size: display, who: who(["bob", "robin", "you"]), places: three, still: false)
        XCTAssertEqual(stage.come, 0)
        run(stage, 0.15)
        XCTAssertEqual(stage.come, 0)
        run(stage, 0.1)
        XCTAssert((0.1...0.9).contains(stage.come), "\(stage.come)")
        run(stage, 0.3)
        XCTAssertEqual(stage.come, 1)
        // It stays when only something else is new.
        var other = three
        other.people[2] = pane(.small, 14, 660, 86, 129)
        stage.set(size: display, who: who(["bob", "robin", "you"]), places: other, still: false)
        XCTAssertEqual(stage.come, 1)
        // At the same place, it's between others from now on, who aren't there yet.
        stage.set(size: display, who: who(["robin", "bob", "you"]), places: three, still: false)
        XCTAssertEqual(stage.come, 0)
    }

    /// Also when the pictures have hardly anywhere to go.
    func testItOnlyRestsOnceTheLineIsThere() {
        let stage = stage(three, ["bob", "robin", "you"])
        var lower = three
        lower.pieces = [piece(Spot(0, 400.5), Spot(400, 400.5), [0, 1])]
        stage.set(size: display, who: who(["bob", "robin", "you"]), places: lower, still: false)
        var steps = 0
        while stage.step(1 / 60), steps < 100 { steps += 1 }
        XCTAssertLessThan(steps, 100, "it never stops")
        XCTAssertEqual(stage.come, 1)
    }

    func testAVoiceShakesWhatsBesideItInItsColour() {
        let stage = stage(three, ["bob", "robin", "you"])
        let calm = stage.between()[0]
        XCTAssertFalse(calm.shakes)
        assertEnds(calm, "bob", 0, "robin", 1)

        stage.setLoud("robin", 1)
        XCTAssert(run(stage, 0.3))
        XCTAssertFalse(stage.gliding, "only the line trembles")
        let wire = stage.between()[0]
        XCTAssert(wire.shakes)
        XCTAssert((3...9).contains(swing(wire)), "\(swing(wire))")
        for (part, end) in [(0.0, Spot(0, 400)), (1, Spot(400, 400))] {
            XCTAssertLessThan((wire.point(part) - end).long, 0.1, "it's torn off at \(part)")
        }
        // All of it has the talker's.
        assertEnds(wire, "robin", 0, "robin", 1)
        stage.step(1 / 60)
        XCTAssertGreaterThan((stage.between()[0].point(0.5) - wire.point(0.5)).long, 0.2, "it stands still")

        stage.setLoud("robin", 0)
        XCTAssertFalse(run(stage, 1), "it never stops")
        XCTAssertFalse(stage.between()[0].shakes)
        assertEnds(stage.between()[0], "bob", 0, "robin", 1)
    }

    /// With several of them, each piece belongs to those beside it.
    func testOnlyWhatsBesideAVoiceShakes() {
        let halves = places(
            [pane(.filling, 0, 0, 400, 396), pane(.filling, 0, 404, 196, 396), pane(.filling, 204, 404, 196, 396)],
            pieces: [
                piece(Spot(0, 400), Spot(200, 400), [0, 1]), piece(Spot(200, 400), Spot(400, 400), [0, 2]),
                piece(Spot(200, 400), Spot(200, 800), [1, 2], of: 2),
            ],
            knots: [CallKnot(x: 200, y: 400, upright: false, of: 0)]
        )
        let stage = stage(halves, ["bob", "robin", "you"])
        // It's in one person's where the core says whose it is.
        assertEnds(stage.between()[2], "you", 0, "you", 1)
        stage.setLoud("robin", 0.8)
        run(stage, 0.3)
        XCTAssertEqual(stage.between().map(\.shakes), [true, false, true])
        XCTAssertEqual(stage.knots.map(\.by.id), ["bob"])
        XCTAssertEqual(stage.knots[0].at, Spot(200, 400))
        XCTAssertFalse(stage.knots[0].upright)
    }

    func testTheLineGoesFromYouToTheNearerEdge() {
        let stage = stage(two, ["bob", "you"])
        let edge = stage.small()[0]
        XCTAssertEqual(edge.from, Spot(386, 724.5))
        XCTAssertEqual(edge.to, Spot(403, 724.5))
        // At its other end is whoever has the display.
        assertEnds(edge, "you", right, "bob", left)

        var other = two
        other.people[1] = pane(.small, 14, 660, 86, 129)
        stage.set(size: display, who: who(["bob", "you"]), places: other, still: false)
        run(stage, 3)
        let turned = stage.small()[0]
        XCTAssertEqual(turned.from.x, 14, accuracy: 0.1)
        XCTAssertEqual(turned.to.x, -3)
        assertEnds(turned, "you", left, "bob", right)
        // Between the others there's nobody at its other end.
        assertEnds(self.stage(three, ["bob", "robin", "you"]).small()[0], "you", right, "you", right)
    }

    func testSmallOnesAreTiedToEachOther() {
        let wires = stage(large, ["bob", "robin", "you"]).small()
        XCTAssertEqual(wires.map(\.from.x), [258, 386])
        XCTAssertEqual(wires[0].to.x, 300)
        assertEnds(wires[0], "robin", right, "you", left)
        // From right to left as well.
        let other = places([large.people[0], pane(.small, 142, 690, 58, 87), pane(.small, 14, 660, 86, 129)], strung: [1, 2], beyond: 0)
        let turned = stage(other, ["bob", "robin", "you"]).small()
        XCTAssertEqual(turned.map(\.from.x), [142, 14])
        XCTAssertEqual(turned.map(\.to.x), [100, -3])
    }

    /// Your rope shakes from the edge when it's whoever fills the display who talks.
    func testTheLineShakesFromWhereTheVoiceIs() {
        func shares(_ loud: String) -> (near: Double, beyond: Double) {
            let stage = stage(two, ["bob", "you"])
            // In the middle between two corners, so that the rope is long.
            stage.hold("you", at: Spot(100, 100))
            run(stage, 1)
            stage.setLoud(loud, 1)
            var (near, beyond) = (0.0, 0.0)
            for _ in 0..<60 {
                stage.step(1 / 60)
                let rope = stage.small()[0]
                XCTAssertLessThan((rope.point(0) - rope.from).long, 0.01)
                XCTAssertLessThan((rope.point(1) - rope.to).long, 0.01)
                (near, beyond) = (max(near, swing(rope, 1...20)), max(beyond, swing(rope, 40...59)))
            }
            return (near, beyond)
        }
        let (yours, theirs) = (shares("you"), shares("bob"))
        XCTAssertGreaterThan(yours.near, yours.beyond * 1.3)
        XCTAssertGreaterThan(theirs.beyond, theirs.near * 1.3)
    }

    func testYouGoWithAFingerAndOnToTheCornerFromThere() {
        let stage = stage(two, ["bob", "you"])
        func off() -> Double { stage.pane("you").map { (Spot($0.place.minX, $0.place.minY) - Spot(100, 200)).long }! }
        stage.hold("you", at: Spot(100, 200))
        run(stage, 0.25)
        XCTAssertLessThan(off(), 20, "it's slow to follow")
        XCTAssert(run(stage, 3), "it rests under a finger")
        XCTAssertLessThan(off(), 1)
        // The line hangs from the edge meanwhile, but not without end.
        XCTAssertGreaterThan(stage.small()[0].sag.y, 10)
        stage.hold("you", at: Spot(120, 100))
        run(stage, 0.5)
        XCTAssertEqual(stage.small()[0].sag.y, 26)

        stage.release("you", speed: Spot(-900, 0))
        XCTAssertFalse(run(stage, 3), "it never stops")
        assertAt(CGRect(x: 300, y: 660, width: 86, height: 129), stage.pane("you"))
        // Nobody holds it, so there's nothing to let go of.
        stage.release("you", speed: Spot(5000, 0))
        stage.step(1 / 60)
        assertAt(CGRect(x: 300, y: 660, width: 86, height: 129), stage.pane("you"))
    }

    func testAThrowCarriesYouAlong() {
        func soon(_ speed: Spot) -> Spot {
            let stage = stage(two, ["bob", "you"])
            stage.hold("you", at: Spot(100, 200))
            run(stage, 0.5)
            stage.release("you", speed: speed)
            stage.step(1 / 60)
            let place = stage.pane("you")!.place
            return Spot(place.minX, place.minY)
        }
        let by = soon(Spot(-900, 600)) - soon(.zero)
        XCTAssert((-15 ... -6).contains(by.x) && (4...10).contains(by.y), "\(by)")
    }

    func testNothingMovesWhenItMayNot() {
        let stage = stage(two, ["bob", "you"], still: true)
        stage.set(size: display, who: who(["bob", "robin", "you"]), places: three, still: true)
        assertAt(CGRect(x: 0, y: 0, width: 400, height: 396), stage.pane("bob"))
        XCTAssertEqual(stage.pane("robin")?.there, 1)
        XCTAssertEqual(stage.come, 1)
        // Who talks is only seen by the colour, at once.
        stage.setLoud("robin", 1)
        let wire = stage.between()[0]
        XCTAssertFalse(wire.shakes)
        XCTAssertEqual(swing(wire), 0, accuracy: 0.01)
        assertEnds(wire, "robin", 0, "robin", 1)
        XCTAssertEqual(stage.loud(stage.pane("robin")!), 1)
        // Also when that's chosen in the middle of a word.
        let talks = self.stage(three, ["bob", "robin", "you"])
        talks.setLoud("robin", 1)
        run(talks, 0.3)
        talks.set(size: display, who: who(["bob", "robin", "you"]), places: three, still: true)
        XCTAssertFalse(talks.between()[0].shakes)
    }

    func testAVoiceIsThereAtOnceAndGoesSlowly() {
        let stage = stage(three, ["bob", "robin", "you"])
        let bob = stage.pane("bob")!
        stage.setLoud("bob", 3)
        run(stage, 0.1)
        XCTAssert((0.9...1).contains(bob.loud), "\(bob.loud)")
        stage.setLoud("bob", 0)
        run(stage, 0.1)
        XCTAssert((0.3...0.6).contains(bob.loud), "\(bob.loud)")
        // Somebody who isn't there makes no trouble.
        stage.setLoud("kim", 1)
    }

    /// What ties somebody who has just come is as pale as they are.
    func testANewSmallOneBringsItsPieceOfTheLine() {
        for ids in [["bob", "robin", "sam", "you"], ["bob", "sam", "robin", "you"]] {
            let stage = stage(large, ["bob", "robin", "you"])
            let four = places(
                [large.people[0], pane(.small, 123, 690, 58, 87), pane(.small, 200, 690, 58, 87), corner], strung: [1, 2, 3], beyond: 0
            )
            stage.set(size: display, who: who(ids), places: four, still: false)
            XCTAssertEqual(stage.small().map(\.there), ids[1] == "sam" ? [0, 1, 1] : [0, 0, 1])
        }
    }

    /// Their picture has been looked at meanwhile.
    func testSomebodysColourCanChange() {
        let stage = stage(two, ["bob", "you"])
        stage.set(size: display, who: [("bob", Hue(6)), ("you", hues["you"]!)], places: two, still: false)
        assertSame(stage.small()[0].colours.last, Hue(6).at((left * 8).rounded() / 8))
    }

    /// What a finger lands on is what's seen there.
    func testWhatsOnTopIsUnderAFinger() {
        let few = stage(three, ["bob", "robin", "you"])
        XCTAssertEqual(few.under(Spot(200, 100))?.id, "bob")
        XCTAssertEqual(few.under(Spot(200, 500))?.id, "robin")
        XCTAssertEqual(few.under(Spot(340, 700))?.id, "you")
        XCTAssertNil(few.under(Spot(200, 400)), "that's the line")
        let one = stage(large, ["bob", "robin", "you"])
        XCTAssertEqual(one.under(Spot(230, 700))?.id, "robin")
        XCTAssertEqual(one.under(Spot(340, 700))?.id, "you")
        XCTAssertEqual(one.under(Spot(20, 700))?.id, "bob")
        // You're over whoever you're dragged across.
        one.hold("you", at: Spot(190, 680))
        run(one, 1)
        XCTAssertEqual(one.under(Spot(230, 700))?.id, "you")
        // The shared screen comes after everybody.
        let screen = places([pane(.filling, 0, 300, 400, 500), corner], screen: pane(.filling, 0, 60, 400, 225), strung: [1])
        let shared = Stage()
        shared.set(size: display, who: who(["bob", "you"]) + [("/shared", hues["bob"]!)], places: screen, still: false)
        XCTAssertEqual(shared.under(Spot(200, 100))?.id, "/shared")
        XCTAssertEqual(shared.under(Spot(200, 320))?.id, "bob")
    }

    func testNamesGlideOutOfTheWay() {
        let stage = Stage()
        func set(_ low: Double, still: Bool = false, atOnce: Bool = false) {
            stage.set(size: display, who: who(["bob", "you"]), places: two, low: low, still: still, atOnce: atOnce)
        }
        set(690)
        XCTAssertEqual(stage.low, 690)
        XCTAssertFalse(run(stage, 0.1))
        set(782)
        XCTAssertEqual(stage.low, 690)
        var steps: [Double] = []
        for _ in 0..<60 {
            let before = stage.low
            stage.step(1 / 60)
            // Straight there, and not further.
            XCTAssertGreaterThanOrEqual(stage.low, before)
            XCTAssertLessThanOrEqual(stage.low, 782)
            if stage.low < 782 { XCTAssertTrue(stage.gliding) }
            if stage.low != before { steps.append(stage.low - before) }
        }
        XCTAssertEqual(stage.low, 782)
        XCTAssertLessThan(steps.last!, 0.1, "it comes to rest, and doesn't jump there")
        XCTAssertFalse(stage.step(1 / 60))
        set(690, still: true)
        XCTAssertEqual(stage.low, 690)
        set(782, atOnce: true)
        XCTAssertEqual(stage.low, 782)
    }

    private func name(_ kind: PaneKind, _ place: CGRect, low: Double = 700, cornered: Bool = false, small: [CGRect] = []) -> NamePlace {
        NamePlace(
            kind: kind, place: place, wide: place.width, display: CGSize(width: 400, height: 800), left: 20, right: 30, head: 110, low: low,
            cornered: cornered, small: small
        )
    }

    func testNamesAreInTheLowerCornerWhereNothingCoversThem() {
        let words = CGSize(width: 100, height: 32)
        XCTAssertEqual(name(.filling, CGRect(x: 0, y: 0, width: 400, height: 396)).at(words), CGPoint(x: 30, y: 354))
        XCTAssertEqual(name(.filling, CGRect(x: 204, y: 0, width: 196, height: 396)).at(words), CGPoint(x: 214, y: 354))
        // Over the buttons.
        let lower = CGRect(x: 0, y: 404, width: 400, height: 396)
        XCTAssertEqual(name(.filling, lower).at(words), CGPoint(x: 30, y: 658))
        // Over whoever is small there, if they'd meet at all.
        let you = CGRect(x: 14, y: 560, width: 86, height: 129)
        XCTAssertEqual(name(.filling, lower, small: [you]).at(words), CGPoint(x: 30, y: 520))
        XCTAssertEqual(name(.filling, lower, small: [you, you.offsetBy(dx: 60, dy: -20)]).at(words), CGPoint(x: 30, y: 500))
        XCTAssertEqual(name(.filling, lower, small: [you.offsetBy(dx: 286, dy: 0)]).at(words), CGPoint(x: 30, y: 658))
        XCTAssertEqual(name(.filling, lower, small: [you.offsetBy(dx: 0, dy: -300)]).at(words), CGPoint(x: 30, y: 658))
        let right = CGRect(x: 204, y: 404, width: 196, height: 396)
        XCTAssertEqual(name(.filling, right, small: [you.offsetBy(dx: 100, dy: 0)]).at(words), CGPoint(x: 214, y: 658))
        XCTAssertEqual(name(.filling, right, small: [you.offsetBy(dx: 110, dy: 0)]).at(words), CGPoint(x: 214, y: 520))
        // But always on the picture it's about.
        XCTAssertEqual(name(.filling, CGRect(x: 0, y: 640, width: 400, height: 160), low: 660).at(words), CGPoint(x: 30, y: 646))
        // Under the head, across from you.
        let all = CGRect(x: 0, y: 0, width: 400, height: 800)
        XCTAssertEqual(name(.whole, all).at(words), CGPoint(x: 256, y: 110))
        XCTAssertEqual(name(.whole, all, cornered: true).at(words), CGPoint(x: 34, y: 110))
        // Under a round one, in the middle.
        XCTAssertEqual(name(.round, CGRect(x: 100, y: 300, width: 58, height: 58)).at(CGSize(width: 40, height: 21)), CGPoint(x: 109, y: 362))
    }

    func testNamesHaveAsMuchRoomAsThereIs() {
        XCTAssertEqual(name(.filling, CGRect(x: 0, y: 0, width: 196, height: 396)).most, 176)
        XCTAssertEqual(name(.filling, CGRect(x: 0, y: 0, width: 90, height: 160)).most, 80)
        // There may be hardly any yet.
        XCTAssertEqual(name(.filling, CGRect(x: 0, y: 0, width: 4, height: 160)).most, 1)
        XCTAssertEqual(name(.whole, CGRect(x: 0, y: 0, width: 400, height: 800)).most, 240)
        XCTAssertEqual(name(.round, CGRect(x: 0, y: 0, width: 58, height: 58)).most, 75)
        XCTAssertNil(name(.round, CGRect(x: 0, y: 0, width: 37, height: 37)).most)
        XCTAssertNil(name(.small, CGRect(x: 0, y: 0, width: 58, height: 87)).most)
        XCTAssertTrue(name(.filling, CGRect(x: 0, y: 0, width: 99, height: 160)).tiny)
        XCTAssertFalse(name(.filling, CGRect(x: 0, y: 0, width: 100, height: 160)).tiny)
        XCTAssertTrue(name(.round, CGRect(x: 0, y: 0, width: 120, height: 120)).tiny)
    }

    func testTheOtherCameraIsWhereAThumbGetsAtIt() {
        func at(_ kind: PaneKind, _ place: CGRect) -> CGRect? { turning(kind, place, above: 110, below: 100) }
        let side = CGSize(width: 46, height: 46)
        XCTAssertEqual(at(.small, CGRect(x: 300, y: 660, width: 86, height: 129)), CGRect(origin: CGPoint(x: 340, y: 743), size: side))
        XCTAssertEqual(at(.filling, CGRect(x: 200, y: 0, width: 200, height: 396)), CGRect(origin: CGPoint(x: 350, y: 110), size: side))
        XCTAssertEqual(at(.filling, CGRect(x: 200, y: 404, width: 200, height: 396)), CGRect(origin: CGPoint(x: 350, y: 410), size: side))
        XCTAssertEqual(at(.whole, CGRect(x: 0, y: 0, width: 400, height: 800)), CGRect(origin: CGPoint(x: 347, y: 654), size: side))
        XCTAssertNil(at(.round, CGRect(x: 300, y: 660, width: 58, height: 58)))
    }

    func testTheirVolumeIsInAFreeCorner() {
        let (upper, lower) = (CGRect(x: 0, y: 0, width: 400, height: 396), CGRect(x: 0, y: 404, width: 400, height: 396))
        let (low, high) = (CGRect(x: 300, y: 660, width: 86, height: 129), CGRect(x: 300, y: 118, width: 86, height: 129))
        func at(_ place: CGRect, left: Double = 0, _ small: CGRect...) -> CGPoint { loudness(place, above: 110, left: left, small: small).origin }
        XCTAssertEqual(at(upper, low), CGPoint(x: 350, y: 110), "under the head")
        XCTAssertEqual(at(lower, low), CGPoint(x: 350, y: 410))
        XCTAssertEqual(at(upper, high), CGPoint(x: 4, y: 110), "you're up there")
        XCTAssertEqual(at(upper, left: 59, high), CGPoint(x: 63, y: 110), "not under the camera")
        XCTAssertEqual(at(upper, high, CGRect(x: 0, y: 118, width: 86, height: 129)), CGPoint(x: 350, y: 110), "there's no better place")
    }

    /// The page has just come, and who was on it before belongs elsewhere by now.
    func testEverybodyCanBeThereAtOnce() {
        let stage = stage(two, ["bob", "you"])
        stage.set(size: display, who: who(["bob", "robin", "you"]), places: three, still: false, atOnce: true)
        assertAt(CGRect(x: 0, y: 0, width: 400, height: 396), stage.pane("bob"))
        XCTAssertEqual(stage.pane("robin")?.there, 1)
        XCTAssertEqual(stage.come, 1)
        // Whatever comes later gets there as usual.
        stage.set(size: display, who: who(["bob", "you"]), places: two, still: false)
        assertAt(CGRect(x: 0, y: 0, width: 400, height: 396), stage.pane("bob"))
    }

    /// Whatever shows the pictures is only drawn again while they move, and the line while it does.
    @MainActor
    func testItsKeptMovingForAsLongAsSomethingDoes() {
        let motion = StageMotion()
        var now = Date(timeIntervalSince1970: 1000)
        func go(_ seconds: Double) -> (places: Int, line: Int) {
            let before = (motion.places, motion.pictures)
            for _ in 0..<Int((seconds * 60).rounded()) {
                now += 1 / 60
                motion.step(to: now)
            }
            return (motion.places - before.0, motion.pictures - before.1)
        }
        motion.stage.set(size: display, who: who(["bob", "you"]), places: two, still: false)
        XCTAssertFalse(motion.awake)
        XCTAssertEqual(go(1).line, 0, "nobody has said that there's anything new")
        motion.wake()
        XCTAssert(motion.awake)
        _ = go(1)
        XCTAssertFalse(motion.awake)
        // Somebody comes, long after: only the time since then counts.
        now += 600
        motion.stage.set(size: display, who: who(["bob", "robin", "you"]), places: three, still: false)
        motion.wake()
        motion.step(to: now)
        XCTAssertLessThan(motion.stage.pane("robin")!.there, 0.1)
        let come = go(3)
        XCTAssertGreaterThan(come.places, 15)
        XCTAssertGreaterThanOrEqual(come.line, come.places)
        XCTAssertFalse(motion.awake)
        assertAt(CGRect(x: 0, y: 404, width: 400, height: 396), motion.stage.pane("robin"))
        XCTAssertEqual(go(1).line, 0)
        // A voice only moves the line.
        var loud = 0.8
        motion.hears = {
            motion.stage.setLoud("bob", loud)
            return loud > 0
        }
        motion.wake()
        _ = go(0.1)
        let voice = go(2)
        XCTAssertEqual(voice.places, 0)
        XCTAssertEqual(voice.line, 120)
        loud = 0
        _ = go(2)
        XCTAssertFalse(motion.awake)
        // This phone had other things to do for a while.
        motion.stage.hold("you", at: Spot(100, 100))
        motion.wake()
        motion.step(to: now)
        now += 5
        motion.step(to: now)
        XCTAssertGreaterThan(motion.stage.pane("you")!.place.minY, 300)
    }

    /// Whatever the screen is like: nobody is elsewhere without being drawn there, and it takes as long as anywhere. Only
    /// when its pictures are very far apart they don't make up for it, as that would look like jumps.
    @MainActor
    func testItKeepsTimeOnAnyScreen() {
        let screens: [Double] = [1 / 120, 1 / 60, 1 / 30, 0.1]
        for apart in screens {
            let each = min(apart, 0.035)
            var (passed, last) = (0.0, 0.0)
            let motion = StageMotion()
            motion.stage.set(size: display, who: who(["bob", "you"]), places: two, still: false)
            motion.stage.set(size: display, who: who(["bob", "robin", "you"]), places: three, still: false)
            motion.wake()
            let robin = motion.stage.pane("robin")!
            let bob = motion.stage.pane("bob")!
            for at in 0...Int((3 / each).rounded()) {
                let before = (motion.places, bob.place)
                motion.step(to: Date(timeIntervalSince1970: 1000 + Double(at) * apart))
                if bob.place != before.1 { XCTAssertNotEqual(motion.places, before.0, "\(bob.place), and nobody sees it") }
                // On a slow one it takes some pictures until they're as far apart.
                last = at == 0 ? 1 / 60 : min(each, last * 1.25)
                passed += last
                if passed < 0.25 { XCTAssertEqual(robin.there, passed * 4, accuracy: 0.001) }
            }
            XCTAssertFalse(motion.awake)
            assertAt(CGRect(x: 0, y: 0, width: 400, height: 396), bob)
        }
        // Somebody sets the clock back.
        let motion = StageMotion()
        motion.stage.set(size: display, who: who(["bob", "you"]), places: two, still: false)
        motion.stage.set(size: display, who: who(["bob", "robin", "you"]), places: three, still: false)
        motion.wake()
        for at in 0..<6 { motion.step(to: Date(timeIntervalSince1970: 1000 + Double(at) / 60)) }
        let before = motion.stage.pane("bob")!.place
        motion.step(to: Date(timeIntervalSince1970: 400))
        XCTAssertEqual(motion.stage.pane("bob")!.place, before)
        motion.step(to: Date(timeIntervalSince1970: 400 + 1.0 / 60))
        XCTAssertLessThan(motion.stage.pane("bob")!.place.height, before.height)
    }

    /// The picture in which a lot is new takes long. Nobody is twice as far on their way in the next one.
    @MainActor
    func testAfterASlowPictureNobodyJumps() {
        func far(_ slow: Double) -> [Double] {
            let motion = StageMotion()
            motion.stage.set(size: display, who: who(["bob", "you"]), places: two, still: false)
            motion.stage.set(size: display, who: who(["bob", "robin", "you"]), places: three, still: false)
            motion.wake()
            return [0, 1 / 60, 1 / 60 + slow, 2 / 60 + slow, 3 / 60 + slow].map { at in
                let before = motion.stage.pane("bob")!.place.height
                motion.step(to: Date(timeIntervalSince1970: 1000 + at))
                return before - motion.stage.pane("bob")!.place.height
            }
        }
        let (even, slow) = (far(1 / 60), far(0.2))
        for (at, way) in slow.enumerated() {
            XCTAssertGreaterThan(way, 0)
            XCTAssertLessThan(way, even[at] * 1.35, "picture \(at)")
        }
    }

    /// They were on the line: that's where they begin.
    func testEverybodyGoesOnFromWhereTheyWereShown() {
        let bob = Pose(place: CGRect(x: 155, y: 200, width: 90, height: 90), face: 72, ring: 5, round: 1, corners: SIMD4(repeating: 15))
        let you = Pose(place: CGRect(x: 305, y: 560, width: 70, height: 105), face: 29, ring: 4, corners: SIMD4(repeating: 16))
        let stage = Stage()
        func set(still: Bool = false, _ from: [String: Pose]) {
            stage.set(size: display, who: who(["bob", "robin", "you"]), places: three, still: still, from: from)
        }
        set(["bob": bob, "you": you])
        assertAt(bob.place, stage.pane("bob"))
        XCTAssertEqual(stage.poses().filter { $0.key != "robin" }, ["bob": bob, "you": you])
        XCTAssertEqual(stage.pane("bob")!.pose.cut, SIMD4(repeating: 45), "round")
        XCTAssertFalse(stage.pane("bob")!.pose.large)
        XCTAssertEqual(stage.pane("bob")!.there, 1, "they've been there all the while")
        XCTAssertEqual(stage.pane("robin")!.there, 0, "whoever wasn't shown comes")
        XCTAssertEqual(stage.beside, 0, "names and signs wait")
        XCTAssertEqual(stage.come, 0, "and so does the line")

        // The ring opens, and gets thinner.
        var rounds: [Double] = []
        for _ in 0..<20 {
            stage.step(1 / 60)
            rounds.append(stage.pane("bob")!.pose.round)
        }
        XCTAssert(zip(rounds, rounds.dropFirst()).allSatisfy { $1 <= $0 } && rounds.contains { (0.2...0.8).contains($0) }, "\(rounds)")
        XCTAssertLessThan(stage.pane("bob")!.pose.cut[0], 20)

        XCTAssertFalse(run(stage, 3))
        let (large, small) = (stage.pane("bob")!.pose, stage.pane("you")!.pose)
        assertAt(CGRect(x: 0, y: 0, width: 400, height: 396), stage.pane("bob"))
        XCTAssert(large.large, "nothing is left of the ring")
        XCTAssertEqual(large.cut, .zero)
        XCTAssertEqual(large.face, 120)
        XCTAssertEqual([small.cut[2], small.ring, small.lift], [16, 2.5, 8])
        XCTAssertEqual(stage.beside, 1)

        // Nobody begins anew whose picture is there already.
        set(["bob": bob])
        assertAt(CGRect(x: 0, y: 0, width: 400, height: 396), stage.pane("bob"))
        // Once they're shown elsewhere, they do.
        stage.clear()
        XCTAssert(stage.poses().isEmpty)
        set(["bob": bob])
        assertAt(bob.place, stage.pane("bob"))
        // With movement switched off everybody is there at once.
        stage.clear()
        set(still: true, ["bob": bob])
        assertAt(CGRect(x: 0, y: 0, width: 400, height: 396), stage.pane("bob"))
        XCTAssertEqual(stage.beside, 1)
    }

    /// While it rings you see yourself, and a small round picture of whom you're calling, which the core doesn't know of.
    func testWhomYouCallIsOverYourPicture() {
        let stage = Stage()
        let called = Pose(place: CGRect(x: 150, y: 110, width: 99, height: 99), face: 86, ring: 3.5, round: 1)
        let alone = places([pane(.whole, 0, 0, 400, 800)], beyond: 0)
        stage.set(
            size: display, who: who(["you"]), places: alone, called: .init(id: "bob", hue: hues["bob"]!, home: called), still: false
        )
        assertAt(called.place, stage.pane("bob"))
        XCTAssertEqual(stage.pane("bob")?.kind, .round)
        XCTAssertEqual(stage.under(Spot(200, 150))?.id, "bob")
        XCTAssertEqual(stage.under(Spot(200, 400))?.id, "you")
        XCTAssertFalse(run(stage, 1))
        // They come, and their picture grows from there, while you get smaller.
        stage.set(size: display, who: who(["bob", "you"]), places: two, still: false)
        assertAt(called.place, stage.pane("bob"))
        assertAt(CGRect(x: 0, y: 0, width: 400, height: 800), stage.pane("you"))
        XCTAssertEqual(stage.beside, 0, "their name waits")
        XCTAssertFalse(run(stage, 3))
        assertAt(CGRect(x: 0, y: 0, width: 400, height: 800), stage.pane("bob"))
        XCTAssertEqual(stage.beside, 1)
    }

    /// Places are counted from somewhere else: everybody goes on from there, as fast as they just went, and so does a name.
    func testPlacesCanBeCountedFromSomewhereElse() {
        let way = Spot(-30, 200)
        let (one, other) = (stage(two, ["bob", "you"]), stage(two, ["bob", "you"]))
        for stage in [one, other] {
            run(stage, 1)
            stage.set(size: display, who: who(["bob", "robin", "you"]), places: three, low: 500, still: false)
            run(stage, 0.1)
            stage.hold("robin", at: Spot(50, 60))
        }
        other.shift(way)
        XCTAssertEqual(other.low, one.low + 200, accuracy: 0.001)
        for _ in 0..<2 {
            for pane in one.panes {
                assertAt(pane.place.offsetBy(dx: way.x, dy: way.y), other.pane(pane.id))
                XCTAssertEqual(other.pane(pane.id)!.home, pane.home.offsetBy(dx: way.x, dy: way.y))
            }
            run(one, 0.1)
            run(other, 0.1)
        }
    }

    /// Whoever is rung wobbles in their place, and is where they belong afterwards.
    func testARungOneWobbles() {
        let stage = stage(two, ["bob", "you"])
        run(stage, 1)
        stage.pull(at: "you")
        var ways: [Double] = []
        for _ in 0..<41 {
            XCTAssert(stage.step(1 / 60))
            ways.append(stage.pane("you")!.pose.place.minY - 660)
        }
        XCTAssertGreaterThan(ways.max()!, 4)
        XCTAssertLessThan(ways.min()!, -3)
        XCTAssertLessThan(zip(ways, ways.dropFirst()).map { abs($1 - $0) }.max()!, 2.2, "it doesn't jump")
        XCTAssertFalse(run(stage, 0.1))
        XCTAssertEqual(stage.pane("you")!.pose.place.minY, 660)
    }

    /// Large pictures have round corners where they meet others, and none at the edge of the display.
    func testLargeOnesHaveCornersWhereTheyMeet() {
        let four = places([
            pane(.filling, 0, 0, 196, 396), pane(.filling, 204, 0, 196, 396), pane(.filling, 0, 404, 196, 396), pane(.filling, 204, 404, 196, 396),
        ])
        let stage = stage(four, ["bob", "robin", "sam", "you"])
        func corners(_ id: String) -> [Double] { (0..<4).map { stage.pane(id)!.pose.cut[$0] } }
        // The upper left one, and on from there to the right.
        XCTAssertEqual(corners("bob"), [0, 0, 20, 0])
        XCTAssertEqual(corners("robin"), [0, 0, 0, 20])
        XCTAssertEqual(corners("sam"), [0, 20, 0, 0])
        XCTAssertEqual(corners("you"), [20, 0, 0, 0])
    }

    @MainActor
    func testNothingGoesOnWhenItMayNot() {
        let motion = StageMotion()
        motion.stage.set(size: display, who: who(["bob", "you"]), places: two, still: true)
        motion.wake(still: true)
        XCTAssertEqual(motion.places, 1)
        XCTAssertEqual(motion.pictures, 1)
        XCTAssertFalse(motion.awake)
        // It has just been switched off, while something was moving.
        motion.wake()
        motion.wake(still: true)
        XCTAssertFalse(motion.awake)
    }

    func testOneColourGoesOverIntoAnother() {
        let (red, blue) = (Tone(0.8, 0.1, 20), Tone(0.6, 0.1, 260))
        XCTAssertEqual(red.towards(blue, 0), red)
        XCTAssertEqual(red.towards(blue, 2), blue)
        // Halfway it's paler, as the way is through the middle.
        let half = red.towards(blue, 0.5)
        XCTAssertEqual(half.light, 0.7, accuracy: 0.001)
        XCTAssertEqual(half.strong, 0.05, accuracy: 0.001)
        // Two of the same strength are the same way from it.
        XCTAssertEqual((half.kind + 360).truncatingRemainder(dividingBy: 360), 320, accuracy: 0.001)
    }
}
