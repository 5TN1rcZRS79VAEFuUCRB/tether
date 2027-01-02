import XCTest
@testable import Tether

/// Whose picture there is in a video call, which page that makes, and how it's looked at.
final class CamerasTests: XCTestCase {
    private var eyes = Eyes()

    private func on(_ id: String, _ shape: Double) -> Eyes.Eye { Eyes.Eye(id: id, shape: shape, on: true) }

    private func off(_ id: String) -> Eyes.Eye { Eyes.Eye(id: id, shape: nil, on: false) }

    /// Its first picture hasn't come yet.
    private func dark(_ id: String) -> Eyes.Eye { Eyes.Eye(id: id, shape: nil, on: true) }

    private func look(_ now: Double, _ others: Eyes.Eye..., you: Eyes.Eye? = nil, lost: Bool = false) -> Cameras {
        eyes.look(others, you: you ?? on("you", 1.5), lost: lost, now: now)
    }

    func testYouSeeYourselfWhileItRings() {
        let first = look(0)
        XCTAssert(first.pictures)
        XCTAssertEqual(first.shapes, ["you": 1.5])
        XCTAssertNil(first.until)
        XCTAssert(look(60).pictures)
        XCTAssertFalse(look(61, you: off("you")).pictures, "without a camera")
    }

    /// A camera takes a moment longer than whoever holds it.
    func testThePageStaysForAMomentWhenSomebodyComes() {
        _ = look(0)
        let come = look(1, off("bob"))
        XCTAssert(come.pictures)
        XCTAssertEqual(come.until, 3)
        XCTAssert(look(2.999, off("bob")).pictures)
        let later = look(3, off("bob"))
        XCTAssertFalse(later.pictures, "only your own camera is on")
        XCTAssertEqual(Set(later.shapes.keys), ["you"], "your picture is there all the same")
        XCTAssertNil(later.until)
        // It's not made longer by whoever comes later.
        XCTAssertFalse(look(3.5, off("bob"), off("kim")).pictures)
    }

    func testACameraCountsOnceItsPictureIsThere() {
        _ = look(0)
        let come = look(1, dark("bob"))
        XCTAssertEqual(Set(come.shapes.keys), ["you"])
        XCTAssertEqual(come.until, 3)
        let seen = look(1.5, on("bob", 1.7))
        XCTAssert(seen.pictures)
        XCTAssertEqual(seen.shapes["bob"], 1.7)
        XCTAssertNil(seen.until)
        // They turn the phone, and then the camera off.
        XCTAssertEqual(look(5, on("bob", 0.6)).shapes["bob"], 0.6)
        let gone = look(9, off("bob"))
        XCTAssertFalse(gone.pictures)
        XCTAssertNil(gone.shapes["bob"])
    }

    /// Whoever sees nothing of a camera that's on for long sees whose it is, on the same page all the while.
    func testACameraWithoutAPictureCountsLater() {
        _ = look(0)
        _ = look(1, dark("bob"))
        let soon = look(3.5, dark("bob"))
        XCTAssert(soon.pictures, "it's about to come")
        XCTAssertNil(soon.shapes["bob"])
        XCTAssertEqual(soon.until, 4)
        let late = look(4, dark("bob"))
        XCTAssert(late.pictures)
        XCTAssertEqual(late.shapes["bob"], Eyes.upright)
        XCTAssertNil(late.until)
        // Another one has its own time.
        let two = look(5, dark("bob"), dark("kim"))
        XCTAssertEqual(Set(two.shapes.keys), ["bob", "you"])
        XCTAssertEqual(two.until, 8)
        XCTAssertEqual(Set(look(8, dark("bob"), dark("kim")).shapes.keys), ["bob", "kim", "you"])
        // Whichever is first.
        _ = look(8.25, dark("bob"), dark("kim"), dark("sam"))
        XCTAssertEqual(look(8.5, dark("bob"), dark("kim"), dark("sam"), dark("leo")).until, 11.25)
        // Off and on again, it begins anew.
        _ = look(9, off("bob"), off("kim"))
        XCTAssertEqual(Set(look(9.5, dark("bob"), off("kim")).shapes.keys), ["you"])
    }

    /// Who's on the line with everybody doesn't see only themselves for a moment before it's both of them.
    func testFromTheLineItGoesToThePicturesOnceThereAreOnes() {
        _ = look(0)
        _ = look(1, off("bob"))
        XCTAssertFalse(look(3, off("bob")).pictures)
        let soon = look(5, dark("bob"))
        XCTAssertFalse(soon.pictures)
        XCTAssertEqual(soon.until, 8, "it looks again once that takes too long")
        XCTAssert(look(5.5, on("bob", 1.7)).pictures)
        // Theirs goes off. Now somebody new comes, and turns theirs on.
        XCTAssertFalse(look(9, off("bob")).pictures)
        XCTAssertFalse(look(9.25, off("bob"), dark("kim")).pictures)
        XCTAssert(look(9.5, off("bob"), on("kim", 1.7)).pictures)
        // Without one, there's room for it at some time.
        XCTAssertFalse(look(10, off("bob"), off("kim")).pictures)
        XCTAssertFalse(look(10.25, dark("bob"), off("kim")).pictures)
        XCTAssert(look(13.25, dark("bob"), off("kim")).pictures)
    }

    /// Turning your camera on a moment after somebody came.
    func testYourOwnCameraStaysOnTheLineToo() {
        XCTAssertFalse(look(0, you: off("you")).pictures)
        XCTAssertFalse(look(1, off("bob"), you: off("you")).pictures)
        let yours = look(1.5, off("bob"))
        XCTAssertFalse(yours.pictures)
        XCTAssertNil(yours.until)
        XCTAssertFalse(look(1.75, dark("bob")).pictures)
        // Alone again, you see yourself.
        XCTAssert(look(2).pictures)
    }

    /// Whoever answers finds them there already. Your own picture wouldn't be large for more than a moment.
    func testWhoeverAnswersSeesThemOnTheLineFirst() {
        XCTAssertFalse(look(0, off("bob")).pictures)
        XCTAssertFalse(look(1, dark("bob")).pictures)
        XCTAssert(look(1.2, on("bob", 1.7)).pictures)
    }

    /// Without a camera of your own there's no page of pictures until there's one of somebody else.
    func testNothingIsShownOfACameraThatIsOnlyAboutToCome() {
        _ = look(0, you: off("you"))
        XCTAssertFalse(look(1, dark("bob"), you: off("you")).pictures)
        XCTAssert(look(4, dark("bob"), you: off("you")).pictures)
    }

    func testEverybodyStaysWhileTheConnectionIsGone() {
        _ = look(0, on("bob", 1.7), off("kim"))
        let lost = look(1, off("bob"), off("kim"), you: off("you"), lost: true)
        XCTAssert(lost.pictures)
        XCTAssertEqual(lost.shapes, ["bob": 1.7, "you": 1.5])
        // Whoever isn't back is gone, and the others' first pictures take a moment.
        let back = look(60, dark("bob"))
        XCTAssert(back.pictures)
        XCTAssertEqual(back.shapes["bob"], 1.7)
        XCTAssertFalse(look(61, off("bob"), off("kim")).pictures)
    }

    private func screen(_ shape: Double?, _ id: String = "screen", waits: Double = 1.5) -> Eyes.Eye {
        Eyes.Eye(id: id, shape: shape, on: true, waits: waits, usual: 9 / 16)
    }

    /// There's room for a shared screen once it's known how much it needs. That doesn't take as long as with a camera.
    func testAScreenGetsItsRoomWithItsFirstPicture() {
        func look(_ now: Double, _ screens: Eyes.Eye...) -> Cameras {
            eyes.look([on("bob", 1.5)], you: off("you"), screens: screens, lost: false, now: now)
        }
        let soon = look(0, screen(nil))
        XCTAssertEqual(soon.shapes, ["bob": 1.5])
        XCTAssertEqual(soon.until, 1.5)
        XCTAssertEqual(look(1.25, screen(0.625)).shapes["screen"], 0.625)
        XCTAssertNil(look(1.5, screen(0.625)).until)
        // It's taken back, and there's another one of which nothing comes.
        XCTAssertNil(look(2).shapes["screen"])
        XCTAssertEqual(look(3, screen(nil)).until, 4.5)
        XCTAssertNil(look(4.25, screen(nil)).shapes["screen"])
        let late = look(4.5, screen(nil))
        XCTAssertEqual(late.shapes["screen"], 9 / 16)
        XCTAssertNil(late.until)
        // Nothing will come of this one, so nobody waits for it.
        XCTAssertEqual(look(5, screen(nil), screen(nil, "other", waits: 0)).shapes["other"], 9 / 16)
    }

    /// What somebody shares is shown among the pictures if there are any, and otherwise over the line.
    func testAScreenChangesNothingAboutTheCameras() {
        func look(_ now: Double, _ others: Eyes.Eye..., screen: Eyes.Eye) -> Cameras {
            eyes.look(others, you: off("you"), screens: [screen], lost: false, now: now)
        }
        XCTAssertFalse(look(0, off("bob"), screen: screen(nil)).pictures)
        XCTAssertFalse(look(0.5, off("bob"), screen: screen(0.625)).pictures)
        // Whichever of the two is first.
        XCTAssertEqual(look(1, dark("bob"), screen: screen(nil, "other")).until, 2.5)
        XCTAssertEqual(look(2.5, dark("bob"), screen: screen(nil, "other")).until, 4)
        XCTAssert(look(3, on("bob", 1.5), screen: screen(nil, "other")).pictures)
    }

    /// Nothing moves when a picture comes in a smaller size that's a line too high.
    func testAPixelMoreOrLessChangesNothing() {
        _ = look(0, on("bob", 1280 / 720))
        XCTAssertEqual(look(1, on("bob", 321 / 180)).shapes["bob"], 1280 / 720)
        XCTAssertEqual(look(2, on("bob", 319 / 180)).shapes["bob"], 1280 / 720)
        XCTAssertEqual(look(3, on("bob", 1.5)).shapes["bob"], 1.5)
    }

    /// The server names them in any order each time this iPhone joins.
    func testEverybodyKeepsTheirPlace() {
        var came: [String] = []
        func order(_ now: String...) -> [String] { inTheirOrder(now, &came) { $0 } }
        XCTAssertEqual(order("bob", "kim", "sam"), ["bob", "kim", "sam"])
        XCTAssertEqual(order("sam", "bob", "kim"), ["bob", "kim", "sam"])
        XCTAssertEqual(order("leo", "sam", "bob"), ["bob", "sam", "leo"])
        // Whoever comes back is where they were.
        XCTAssertEqual(order("leo", "sam", "bob", "kim"), ["bob", "kim", "sam", "leo"])
        XCTAssertEqual(order(), [])
        XCTAssertEqual(came.count, 4)
        // Those without a name yet come last, as they are.
        XCTAssertEqual(inTheirOrder(["", "sam", " ", "bob"], &came) { $0.count < 2 ? nil : $0 }, ["bob", "sam", "", " "])
    }

    func testASecondTapSoonAfterIsOne() {
        var taps = Taps()
        var now = 1.0
        func tap(_ after: Double, _ on: String) -> Bool {
            now += after
            return taps.second(on: on, now: now)
        }
        XCTAssertFalse(tap(0, "bob"))
        XCTAssert(tap(0.2, "bob"))
        XCTAssertFalse(tap(0.2, "bob"), "the third begins anew")
        XCTAssert(tap(0.3, "bob"))
        XCTAssertFalse(tap(1, "bob"))
        XCTAssertFalse(tap(0.33, "bob"), "too late")
        XCTAssertFalse(tap(0.1, "kim"), "on somebody else")
        XCTAssert(tap(0.1, "kim"))
    }

    // MARK: Zooming

    private let screen = CGSize(width: 1000, height: 2000)

    private func assertAt(_ x: Double, _ y: Double, _ there: Spot, line: UInt = #line) {
        XCTAssertEqual(there.x, x, accuracy: 0.01, "\(there)", line: line)
        XCTAssertEqual(there.y, y, accuracy: 0.01, "\(there)", line: line)
    }

    func testWhatsUnderTheFingersStaysThere() {
        var zoom = Zoom()
        let fingers = Spot(200, -300)
        zoom.to(2, at: fingers, picture: covering(2, screen), box: screen)
        let there = fingers * zoom.scale + zoom.offset
        assertAt(200, -300, there)
        // Further in, elsewhere: what's there now is under them then too.
        let others = Spot(-100, 400)
        let under = (others - zoom.offset) / zoom.scale
        zoom.to(3, at: others, picture: covering(2, screen), box: screen)
        assertAt(-100, 400, under * zoom.scale + zoom.offset)
    }

    func testItGoesAlongWithTheFingersUntilItsEdge() {
        var zoom = Zoom()
        zoom.to(2, at: .zero, picture: covering(2, screen), box: screen)
        zoom.to(2, at: .zero, picture: covering(2, screen), box: screen, pan: Spot(120, -40))
        assertAt(120, -40, zoom.offset)
        zoom.to(2, at: .zero, picture: covering(2, screen), box: screen, pan: Spot(5000, -5000))
        assertAt(500, -1000, zoom.offset)
    }

    /// What's cut off can be looked at too, but only once it's zoomed into.
    func testWhatsCutOffComesIntoViewLittleByLittle() {
        // As high as the screen, 1250 wide: 125 are cut off on each side.
        var zoom = Zoom()
        zoom.to(1, at: .zero, picture: covering(1.6, screen), box: screen, pan: Spot(5000, 5000))
        assertAt(0, 0, zoom.offset)
        zoom.to(1.5, at: .zero, picture: covering(1.6, screen), box: screen, pan: Spot(5000, 0))
        XCTAssertEqual(zoom.offset.x, 562.5 * 1.5 - 500, accuracy: 0.01)
        zoom.to(2, at: .zero, picture: covering(1.6, screen), box: screen, pan: Spot(5000, 5000))
        assertAt(750, 1000, zoom.offset)
        // As wide as the screen, 2500 high: 200 are cut off at the top, and 300 at the bottom.
        var high = Zoom()
        high.to(2, at: .zero, picture: covering(2.5, screen), box: screen, pan: Spot(0, 5000))
        assertAt(0, 1200 * 2 - 1000, high.offset)
        high.to(2, at: .zero, picture: covering(2.5, screen), box: screen, pan: Spot(0, -10000))
        assertAt(0, 1000 - 1300 * 2, high.offset)
    }

    /// A shared screen is smaller than the display: there's room over it and under it, or beside it.
    func testNothingButThePictureComesIntoView() {
        // As wide as the screen and 500 high: three times that is still less than the screen's height.
        let all = CGRect(origin: .zero, size: screen)
        var wide = Zoom()
        wide.to(3, at: Spot(0, 100), picture: fitting(0.5, all), box: screen, pan: Spot(5000, 5000))
        assertAt(1000, 0, wide.offset)
        // Six times isn't: 3000 high, and 500 of that on each side of the screen.
        wide.to(6, at: .zero, picture: fitting(0.5, all), box: screen, pan: Spot(0, 5000))
        XCTAssertEqual(wide.offset.y, 500, accuracy: 0.01)
        // As high as the screen and 200 wide.
        var high = Zoom()
        high.to(4, at: .zero, picture: fitting(10, all), box: screen, pan: Spot(5000, 5000))
        assertAt(0, 3000, high.offset)
    }

    /// It lies in the middle of its box, as large as there's room for it.
    func testAllOfAPictureFitsIntoItsBox() {
        let box = CGRect(x: 8, y: 100, width: 400, height: 300)
        XCTAssertEqual(fitting(0.5, box), CGRect(x: 8, y: 150, width: 400, height: 200))
        XCTAssertEqual(fitting(2, box), CGRect(x: 133, y: 100, width: 150, height: 300))
        XCTAssertEqual(fitting(0.75, box), box)
    }

    /// It goes on from there when it's shown in another way.
    func testItsPlaceIsWhereItIsSeen() {
        let place = CGRect(x: 0, y: 300, width: 400, height: 200)
        var zoom = Zoom()
        XCTAssertEqual(zoom.of(place), place)
        zoom.to(2, at: .zero, picture: CGRect(x: 0, y: 300, width: 400, height: 200), box: CGSize(width: 400, height: 800), pan: Spot(100, 0))
        XCTAssertEqual(zoom.of(place), CGRect(x: -100, y: 200, width: 800, height: 400))
        XCTAssertEqual(zoom.undone(CGRect(x: -100, y: 200, width: 800, height: 400)), place, "and back")
    }

    func testFacesStayInSight() {
        XCTAssertEqual(covering(1.6, screen), CGRect(x: -125, y: 0, width: 1250, height: 2000))
        XCTAssertEqual(covering(2.5, screen), CGRect(x: 0, y: -200, width: 1000, height: 2500))
        XCTAssertEqual(covering(2, screen), CGRect(x: 0, y: 0, width: 1000, height: 2000))
    }

    func testItsNeverSmallerThanTheWholeNorEndlesslyLarge() {
        var zoom = Zoom()
        zoom.to(4, at: Spot(400, 400), picture: covering(2, screen), box: screen)
        XCTAssert(zoom.zoomed)
        zoom.to(0.2, at: Spot(400, 400), picture: covering(2, screen), box: screen)
        XCTAssertFalse(zoom.zoomed)
        assertAt(0, 0, zoom.offset)
        zoom.to(100, at: .zero, picture: covering(2, screen), box: screen)
        XCTAssertEqual(zoom.scale, 8)
        zoom.twice(at: .zero, picture: covering(2, screen), box: screen)
        XCTAssertFalse(zoom.zoomed)
        zoom.twice(at: Spot(100, 200), picture: covering(2, screen), box: screen)
        XCTAssertEqual(zoom.scale, 2.5)
        assertAt(-150, -300, zoom.offset)
    }
}
