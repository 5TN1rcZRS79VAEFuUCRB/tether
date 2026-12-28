import XCTest

/// The App Store's screenshots, for ios/screenshots.sh, which has the app
/// linked to the account that design/people/week.py made. Not part of the
/// usual tests.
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

    private func shot(_ name: String) {
        // Until its pictures are there and the line has come to rest.
        sleep(5)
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

        launch(call: "cameras")
        open("Cabin trip")
        app.buttons["Video Call"].tap()
        shot("5-video")
    }
}
