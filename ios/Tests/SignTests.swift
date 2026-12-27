import UIKit
import XCTest

@testable import Tether

/// The look's own signs.
final class SignTests: XCTestCase {
    func testEveryOneHasItsPicture() {
        for sign in Sign.allCases { XCTAssertNotNil(UIImage(named: "sign/\(sign.rawValue)"), sign.rawValue) }
        XCTAssertNil(UIImage(named: "sign/of-nothing"))
    }

    func testTheyTakeThePlaceOfTheEmojiInTheList() {
        func about(_ words: String) -> [String]? { Sign.of(words).map { [$0.sign.rawValue, $0.rest] } }
        XCTAssertEqual(about("🎤 Voice message (0:03)"), ["mic", "Voice message (0:03)"])
        XCTAssertEqual(about("📎 packing list.pdf"), ["file-text", "packing list.pdf"])
        XCTAssertEqual(about("📞 Missed call"), ["phone-missed", "Missed call"])
        XCTAssertEqual(about("📹 Missed video call"), ["phone-missed", "Missed video call"])
        XCTAssertEqual(about("📞 Call · 2:03"), ["phone", "Call · 2:03"])
        XCTAssertEqual(about("📹 Video call · 12:30"), ["video", "Video call · 12:30"])
        // Somebody's own words stay as they are.
        XCTAssertNil(about("see you at 8"))
        XCTAssertNil(about("🎤"))
        XCTAssertNil(about("🎉 it works"))
    }

    func testALicenceFitsANarrowPage() {
        XCTAssertEqual(
            "---\nPREAMBLE\nThe goals of the Open Font License (OFL) are to stimulate worldwide\ndevelopment.\n\nThe end.".unbroken,
            "\nPREAMBLE\nThe goals of the Open Font License (OFL) are to stimulate worldwide development.\n\nThe end."
        )
    }
}
