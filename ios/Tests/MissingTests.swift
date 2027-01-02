import XCTest

@testable import Tether

/// Who of a group isn't in its call, and what comes of ringing them.
@MainActor
final class MissingTests: XCTestCase {
    private func person(_ name: String, blocked: Bool = false) -> Person {
        Person(userId: "id-\(name)", username: name, verified: false, keyChanged: false, contact: false, blocked: blocked)
    }

    private var group: [Person] { [person("jonas"), person("kit", blocked: true), person("mira"), person("theo")] }

    /// What it says of each of them.
    private func news(_ others: Others) -> [String] { others.missing.map { "\($0.name): \($0.news ?? "-")" } }

    func testWhoeverIsntThereCanBeRung() {
        func missing(_ there: String...) -> [Missing] {
            Missing.of(group, there: Set(there.map { "id-\($0)" })) { $0 == "id-theo" ? .now : .no }
        }
        // In the order they came in, but nobody that you've blocked.
        XCTAssertEqual(missing().map(\.name), ["jonas", "mira", "theo"])
        XCTAssertEqual(missing().map(\.rings), [false, false, true])
        XCTAssertEqual(missing("mira").map(\.name), ["jonas", "theo"])
        // Somebody who isn't in the group any more, or one of your own devices.
        XCTAssertEqual(missing("jonas", "theo", "robin").map(\.name), ["mira"])
        XCTAssertEqual(missing("jonas", "mira", "theo"), [])
    }

    /// In a call that's joined or answered, before it says itself who's there.
    func testWhoeverRangIsInIt() {
        func there(_ known: String..., rang: String? = nil) -> [String] {
            Call.whoIsThere(group, known: known.map { person($0) }, rang: rang.map { "id-\($0)" }).map(\.username)
        }
        XCTAssertEqual(there("mira", "theo"), ["mira", "theo"])
        // Not everybody has got round to telling the server.
        XCTAssertEqual(there(rang: "mira"), ["mira"])
        XCTAssertEqual(there("theo", rang: "mira"), ["mira", "theo"])
        XCTAssertEqual(there("theo", "mira", rang: "mira"), ["theo", "mira"])
        // You, with another device; and somebody who isn't in the group any more.
        XCTAssertEqual(there("alice", "mira"), ["mira"])
        XCTAssertEqual(there(rang: "robin"), [])
    }

    func testItSaysWhatCameOfIt() {
        func said(_ state: Ringing) -> [String?] {
            let who = Missing(id: "1", name: "mira", state: state)
            return [who.news, who.said, who.says]
        }
        XCTAssertEqual(said(.no), [nil, nil, "Ring mira"])
        XCTAssertEqual(said(.now), ["Ringing…", "Ringing mira…", "Ringing mira…"])
        XCTAssertEqual(said(.turnedDown), ["Declined", "mira declined", "mira declined. Ring again"])
        XCTAssertEqual(said(.noAnswer), ["No answer", "No answer from mira", "No answer from mira. Ring again"])
    }

    func testNobodyIsMissingBeforeItsKnownWhoIsThere() {
        let others = Others(group)
        others.look(members: group + [person("ada")])
        XCTAssertEqual(news(others), [])
        others.look(there: ["id-mira"])
        XCTAssertEqual(news(others), ["jonas: -", "theo: -", "ada: -"])
        // Theo has left the group, and ada comes.
        others.look(members: [person("jonas"), person("mira"), person("ada")])
        others.look(there: ["id-mira", "id-ada"])
        XCTAssertEqual(news(others), ["jonas: -"])
    }

    func testNobodyIsRungTwiceAtOnce() {
        let others = Others(group)
        others.look(there: [])
        XCTAssertFalse(others.rings)
        XCTAssertTrue(others.ring("id-mira", fromHere: true))
        XCTAssertFalse(others.ring("id-mira", fromHere: true))
        // Nor when somebody else wants to.
        XCTAssertFalse(others.ring("id-mira", fromHere: false))
        XCTAssertEqual(news(others), ["jonas: -", "mira: Ringing…", "theo: -"])
        XCTAssertTrue(others.rings)
        // The server couldn't be reached.
        others.stop("id-mira")
        XCTAssertEqual(news(others), ["jonas: -", "mira: -", "theo: -"])
        XCTAssertTrue(others.ring("id-mira", fromHere: true))
    }

    func testItStopsRingingForWhoeverComes() {
        let others = Others(group)
        others.look(there: [])
        XCTAssertTrue(others.ring("id-mira", fromHere: true))
        XCTAssertTrue(others.ring("id-theo", fromHere: false))
        others.look(there: ["id-mira"])
        XCTAssertEqual(news(others), ["jonas: -", "theo: Ringing…"])
        XCTAssertFalse(others.turnedDown("id-mira"), "it rang on two of their devices")
        // Also once they've left again.
        others.look(there: [])
        XCTAssertEqual(news(others), ["jonas: -", "mira: -", "theo: Ringing…"])
    }

    /// Where it can be seen nothing has to be said, nor by whoever didn't ring them.
    func testADeclineIsSaidWhereNobodySeesIt() {
        let others = Others(group)
        others.look(there: [])
        XCTAssertFalse(others.turnedDown("id-mira"), "nobody rang")
        _ = others.ring("id-mira", fromHere: false)
        XCTAssertFalse(others.turnedDown("id-mira"), "somebody else rang")
        XCTAssertEqual(news(others), ["jonas: -", "mira: Declined", "theo: -"])
        _ = others.ring("id-jonas", fromHere: true)
        XCTAssertTrue(others.turnedDown("id-jonas"))
        XCTAssertFalse(others.turnedDown("id-jonas"), "once is enough")
        others.shown = 1
        _ = others.ring("id-theo", fromHere: true)
        XCTAssertFalse(others.turnedDown("id-theo"), "it's on the display")
        XCTAssertEqual(news(others), ["jonas: Declined", "mira: Declined", "theo: Declined"])
    }

    /// After a few seconds they can be rung again, without anything else happening.
    func testADeclineIsForgotten() async throws {
        let others = Others(group)
        others.look(there: ["id-jonas", "id-theo"])
        _ = others.ring("id-mira", fromHere: true)
        _ = others.turnedDown("id-mira")
        XCTAssertEqual(news(others), ["mira: Declined"])
        for _ in 0..<200 where others.missing.first?.state != .no { try await Task.sleep(for: .milliseconds(100)) }
        XCTAssertEqual(news(others), ["mira: -"])
    }
}
