import XCTest
@testable import Tether

final class ChatScrollTests: XCTestCase {
    func testRowToReach() {
        let messages = ["a", "b", "c", "d"]
        XCTAssertNil(rowToReach(in: messages, drawn: ["a", "b"]), "the oldest is there")
        XCTAssertEqual(rowToReach(in: messages, drawn: ["c", "d"]), "b", "the one just above")
        XCTAssertNil(rowToReach(in: messages, drawn: []), "nothing drawn yet")
        XCTAssertNil(rowToReach(in: [], drawn: []))
    }
}
