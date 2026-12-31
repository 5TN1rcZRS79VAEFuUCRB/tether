import XCTest

@testable import Tether

/// What one card turns up and down.
final class VolumeTests: XCTestCase {
    /// ann shares her screen, and dan's phone can't be heard yet. The screens come first, and you're in between: nobody hears themselves.
    private let there = [
        tile("ann/screen", of: "ann", "ann's screen"), tile("ben", of: "ben", "ben"), tile("you", of: "you", "You"),
        tile("ann", of: "ann", "ann"), tile("dan", of: "dan", "dan", sound: false), tile("cat", of: "cat", "cat"),
    ]

    private static func tile(_ id: String, of identity: String, _ name: String, sound: Bool = true) -> Tile {
        Tile(
            id: id, identity: identity, name: name, local: identity == "you", screen: id.hasSuffix("/screen"), muted: false,
            undecryptable: false, sound: sound
        )
    }

    private func sounds(_ id: String, everybody: Bool = false) -> [String] {
        there.sounds(from: there.first { $0.id == id }!, everybody: everybody).map(\.id)
    }

    func testAVoiceAndTheScreenGoTogether() {
        XCTAssertEqual(sounds("ann"), ["ann", "ann/screen"], "what was asked for comes first")
        XCTAssertEqual(sounds("ann/screen"), ["ann/screen", "ann"])
        XCTAssertEqual(sounds("ben"), ["ben"])
        XCTAssertEqual(sounds("dan"), [], "there's nothing to turn down yet")
        XCTAssertEqual(sounds("you"), [])
    }

    func testEverybodyIsThereInFullScreen() {
        XCTAssertEqual(sounds("ann/screen", everybody: true), ["ann/screen", "ann", "ben", "cat"])
        XCTAssertEqual(sounds("dan", everybody: true), ["ann/screen", "ben", "ann", "cat"], "also when theirs has no sound")
    }

    func testItGoesWithWhoeverItsAbout() {
        func asked(_ id: String, _ everybody: Bool) -> CallPage.Asked { CallPage.Asked(id: id, everybody: everybody, beside: .zero) }
        XCTAssertEqual(there.sounds(asked("ann/screen", true)).map(\.id), ["ann/screen", "ann", "ben", "cat"])
        XCTAssertEqual(there.sounds(asked("ann/screen", false)).map(\.id), ["ann/screen", "ann"])
        XCTAssertEqual(there.sounds(asked("eve", true)).map(\.id), [], "she has left")
    }

    /// Under what it's about, or over it, and nowhere beyond the display.
    func testWhereTheCardIs() {
        let room = CGRect(x: 0, y: 0, width: 400, height: 800), size = CGSize(width: 280, height: 160)
        func at(_ x: Double, _ y: Double, _ size: CGSize, _ room: CGRect) -> CGPoint {
            VolumeCard.at(beside: CGRect(x: x, y: y, width: 32, height: 32), size, in: room)
        }
        XCTAssertEqual(at(184, 100, size, room), CGPoint(x: 60, y: 140))
        XCTAssertEqual(at(357, 100, size, room), CGPoint(x: 110, y: 140), "at the right edge")
        XCTAssertEqual(at(16, 100, size, room), CGPoint(x: 10, y: 140))
        XCTAssertEqual(at(184, 700, size, room), CGPoint(x: 60, y: 532), "there's no room under it")
        XCTAssertEqual(at(100, 100, size, CGRect(x: 59, y: 0, width: 200, height: 200)), CGPoint(x: 69, y: 30), "nor over it")
    }

    /// A button can be pressed just as all of them go away, and it's back at its place a moment later.
    @MainActor
    func testTheCardStaysBesideItsButton() {
        let page = CallPage(), (hers, his) = (NSObject(), NSObject())
        func at(_ y: Double) -> CGRect { CGRect(x: 357, y: y, width: 32, height: 32) }
        page.moved(hers, to: at(73))
        XCTAssertNil(page.asked)
        page.ask(there[1], beside: at(73), button: hers)
        page.moved(his, to: at(400))
        XCTAssertEqual(page.asked?.beside, at(73), "that's another one")
        page.moved(hers, to: at(135))
        XCTAssertEqual(page.asked?.beside, at(135))
        XCTAssertEqual(page.asked?.id, "ben")
        // Held in a picture, where there's no button.
        page.ask(there[1], beside: at(300))
        page.moved(hers, to: at(73))
        XCTAssertEqual(page.asked?.beside, at(300))
    }

    func testTheCardLeavesTheButtonInSight() {
        func most(_ y: Double, _ high: Double) -> Double {
            VolumeCard.most(beside: CGRect(x: 0, y: y, width: 32, height: 32), in: CGRect(x: 0, y: 0, width: 800, height: high))
        }
        XCTAssertEqual(most(12, 372), 310)
        XCTAssertEqual(most(320, 372), 302, "over it there's more")
        XCTAssertEqual(most(170, 372), 352, "all there is, if there's little on either side")
    }

    func testAScreenIsNamedByWhoSharesIt() {
        XCTAssertEqual(there.map(\.owner), ["ann", "ben", "You", "ann", "dan", "cat"])
    }
}
