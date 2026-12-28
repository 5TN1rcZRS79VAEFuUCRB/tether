import UIKit
import XCTest

@testable import Tether

/// Whom the small window shows, once Tether is left.
@MainActor
final class SmallWindowTests: XCTestCase {
    private var watching = Watching()
    private var there: [String] = []
    private var films: Set<String> = []

    /// Its tile's id, when these talk.
    private func shown(_ talking: String..., large: String? = nil) -> String? {
        watching.choose(there.map { id in
            Tile(
                id: id, identity: id, name: id, local: id == "me", screen: id.hasSuffix("/screen"), muted: false, undecryptable: false,
                sound: true, loud: talking.contains(id) ? 0.6 : 0, still: films.contains(id) ? UIImage() : nil
            )
        }, large: large)?.id
    }

    func testWhoTalksIsShownAndStays() {
        there = ["me", "ann", "ben", "cat"]
        films = ["me", "ann", "ben"]
        XCTAssertEqual(shown(), "ann")
        XCTAssertEqual(shown("ben"), "ben")
        XCTAssertEqual(shown(), "ben", "nobody jumps back when it's quiet")
        XCTAssertEqual(shown("cat"), "ben", "nor to somebody without a camera")
        XCTAssertEqual(shown("ann", "ben"), "ben", "both at once: still the same")
        XCTAssertEqual(shown("ann"), "ann")
    }

    func testASharedScreenComesFirst() {
        there = ["ann", "ben", "ben/screen"]
        films = ["ann", "ben", "ben/screen"]
        XCTAssertEqual(shown("ann"), "ben/screen")
        XCTAssertEqual(shown("ben", large: "ann"), "ann", "unless somebody has the whole display")
        XCTAssertEqual(shown(large: "gone"), "ben/screen")
        there.removeLast()
        XCTAssertEqual(shown("ben"), "ben")
    }

    func testWithoutAPictureItsStillThem() {
        there = ["ann", "ben"]
        films = ["ben"]
        XCTAssertEqual(shown(), "ben")
        films = []
        XCTAssertEqual(shown(), "ben", "their camera went off")
        there = ["ann"]
        XCTAssertEqual(shown(), "ann")
        there = []
        XCTAssertEqual(shown(), "ann", "dropped out")
        there = ["ann"]
        XCTAssertEqual(shown(), "ann")
    }

    func testAScreenThatEndsLeavesAPerson() {
        there = ["ann/screen", "ann"]
        films = ["ann/screen"]
        XCTAssertEqual(shown(), "ann/screen")
        there.removeFirst()
        XCTAssertEqual(shown(), "ann")
    }

    func testNobodyThereYet() {
        there = ["me"]
        films = ["me"]
        XCTAssertNil(shown())
    }
}
