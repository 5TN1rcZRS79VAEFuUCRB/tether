import XCTest

/// The App Store's screenshots, for ios/screenshots.sh, which has the app
/// linked to the account that design/people/week.py made. Not part of the
/// usual tests. And if that's asked for, pictures of all kinds of calls. They
/// run in the order of their names: testStoreScreenshots links the account.
final class StoreScreenshots: XCTestCase {
    private let app = XCUIApplication()

    override func setUp() {
        continueAfterFailure = false
        app.launchEnvironment["TETHER_SERVER"] = "http://127.0.0.1:18095"
        app.launchEnvironment["TETHER_TEST_PICTURES"] = ProcessInfo.processInfo.environment["TETHER_CAMERAS"]
    }

    /// Anew, somewhere where it's 9:41 in the morning, as the status bar says.
    private func launch(call: String = "talk") {
        app.terminate()
        let now = Int(Date.now.timeIntervalSince1970) / 60 % 1440
        let ahead = (9 * 60 + 41 - now + 2160) % 1440 - 720
        app.launchEnvironment["TZ"] = String(format: "GMT\(ahead < 0 ? "-" : "+")%02d%02d", abs(ahead) / 60, abs(ahead) % 60)
        app.launchEnvironment["TETHER_TEST_CALL"] = call
        app.launch()
    }

    /// Its pictures have to be there, and the line has to come to rest.
    private func shot(_ name: String, after seconds: UInt32 = 5) {
        sleep(seconds)
        let attachment = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    private func wait(_ element: XCUIElement, _ seconds: TimeInterval = 60, line: UInt = #line) {
        if !element.waitForExistence(timeout: seconds) {
            shot("missing")
            XCTFail("\(element) never appeared", line: line)
        }
    }

    private func open(_ name: String) {
        let row = app.staticTexts[name].firstMatch
        wait(row)
        row.tap()
        wait(app.textViews["message"])
    }

    func testStoreScreenshots() throws {
        launch()
        wait(app.buttons["I Already Have One"])
        app.buttons["I Already Have One"].tap()
        let code = app.staticTexts["link-code"]
        wait(code)
        // Another of the account's devices approves it there.
        let file = try XCTUnwrap(ProcessInfo.processInfo.environment["TETHER_CODE"])
        try code.label.write(toFile: file, atomically: true, encoding: .utf8)
        wait(app.staticTexts["Cabin trip"], 180)

        launch()
        wait(app.staticTexts["Cabin trip"])
        shot("1-people")
        open("Cabin trip")
        shot("2-group")

        launch()
        open("mira")
        shot("3-chat")

        launch(call: "talk")
        open("Cabin trip")
        app.buttons["Call"].tap()
        shot("4-call")

        launch(call: "talk uuuuu")
        open("Cabin trip")
        app.buttons["Video Call"].tap()
        shot("5-video", after: 3)
    }

    /// To look at: with how many people, with a screen that's shared, with somebody large, and on its side.
    func testVideoCalls() throws {
        try XCTSkipIf(ProcessInfo.processInfo.environment["TETHER_LOOK"] != "1", "nobody asked for them")
        let middle = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.45))
        call("ring u", "mira", "a-ring")
        call("talk uu", "mira", "b-two")
        call("talk uu--u", "Cabin trip", "c-three")
        call("talk uuu-u", "Cabin trip", "d-four")
        call("talk uuuuu", "Cabin trip", "e-five") {
            // Somebody large, with everybody else on the line.
            app.coordinate(withNormalizedOffset: CGVector(dx: 0.25, dy: 0.3)).doubleTap()
            shot("f-large", after: 3)
            middle.doubleTap()
        }
        call("share uuuuu", "Cabin trip", "g-share")
        XCUIDevice.shared.orientation = .landscapeLeft
        defer { XCUIDevice.shared.orientation = .portrait }
        shot("h-share-sideways", after: 3)
        call("talk uuuuu", "Cabin trip", "i-sideways")
        call("talk uu", "mira", "j-two-sideways")
        XCUIDevice.shared.orientation = .portrait
        call("talk ----u", "Cabin trip", "k-only-you")
        call("share ----u", "Cabin trip", "l-share-only-you")
    }

    /// The same of calls in groups, which wait for whoever wants to join: who isn't there can be rung.
    func testWaitingInGroups() throws {
        try XCTSkipIf(ProcessInfo.processInfo.environment["TETHER_LOOK"] != "1", "nobody asked for them")
        let bell = app.buttons["Ring Somebody"], list = app.staticTexts["Not in the call"]
        call("ring - priya", "Cabin trip", "m-waiting", with: "Call")
        XCTAssert(app.buttons["Ringing priya…"].exists, "it doesn't say that it rings")
        app.buttons["Ring theo"].tap()
        wait(app.buttons["Ringing theo…"], 5)
        call("ring u priya", "Cabin trip", "n-waiting-filmed")
        call("talk --- -theo,priya", "Cabin trip", "o-list", with: "Call") { bell.tap() }
        // In the list it's a button at the end of their row.
        app.buttons["Ring theo"].buttons["Ring"].tap()
        wait(app.buttons["Ringing theo…"], 5)
        call("talk uuu -theo,priya", "Cabin trip", "p-list-over-pictures") {
            // Over pictures the buttons go by themselves: not just when one is tapped. (Gone, they still "exist".)
            sleep(4)
            app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.45)).tap()
            bell.tap()
            wait(list, 5)
        }
        XCUIDevice.shared.orientation = .landscapeLeft
        defer { XCUIDevice.shared.orientation = .portrait }
        shot("q-list-sideways", after: 3)
        XCTAssert(list.exists, "turning closes the list")
        let title = list.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        title.press(forDuration: 0.05, thenDragTo: title.withOffset(CGVector(dx: 0, dy: 300)))
        XCTAssert(list.waitForNonExistence(timeout: 5), "it can't be closed sideways")
        call("ring - priya", "Cabin trip", "r-waiting-sideways", with: "Call")
    }

    /// Two pictures of a made-up call: with its buttons, and a while later.
    private func call(_ scene: String, _ chat: String, _ name: String, with button: String = "Video Call", then: () -> Void = {}) {
        launch(call: scene)
        open(chat)
        app.buttons[button].tap()
        shot("\(name)-buttons", after: 3)
        then()
        shot(name, after: 8)
    }
}
