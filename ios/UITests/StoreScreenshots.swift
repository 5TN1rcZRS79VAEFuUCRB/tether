import XCTest

/// The App Store's screenshots (see ios/screenshots.sh, which plays Jordan's
/// friends). Not part of the usual tests.
final class StoreScreenshots: XCTestCase {
    private let app = XCUIApplication()

    override func setUp() {
        continueAfterFailure = false
        app.launchEnvironment["TETHER_SERVER"] = "http://127.0.0.1:18095"
        app.launchEnvironment["TETHER_TEST_CALL"] = "1"
    }

    private func shot(_ name: String) {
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

    /// Open a conversation from the list, accepting it if it's a request.
    private func open(_ name: String) {
        app.terminate()
        app.launch()
        let row = app.staticTexts[name].firstMatch
        wait(row)
        row.tap()
        let accept = app.buttons["Accept"]
        if accept.waitForExistence(timeout: 5) { accept.tap() }
    }

    private func say(_ text: String) {
        let message = app.textViews["message"]
        wait(message)
        message.tap()
        message.typeText(text)
        app.buttons["Send"].tap()
    }

    func testStoreScreenshots() {
        app.launch()
        wait(app.buttons["Create an Account"])
        app.buttons["Create an Account"].tap()
        let username = app.textFields["Username"]
        wait(username)
        username.tap()
        username.typeText("jordan")
        app.buttons["Agree and Create Account"].tap()
        wait(app.staticTexts["maya"], 180)

        open("Weekend trip")
        say("I've got the speaker and snacks")
        wait(app.staticTexts["Legend 🙌"])
        open("sam")
        open("maya")
        say("Yes! 10 at the usual place?")
        wait(app.staticTexts["Perfect, see you there ☕"])
        wait(app.buttons["👍"])
        say("on my way soon")
        // Again, without the keyboard.
        open("maya")
        wait(app.staticTexts["Perfect, see you there ☕"])
        sleep(3)
        shot("2-chat")

        open("Weekend trip")
        wait(app.images["The view from the deck 😍"])
        sleep(3)
        shot("3-group")

        app.terminate()
        app.launch()
        wait(app.staticTexts["Did it work?"])
        sleep(3)
        shot("1-list")

        open("maya")
        app.buttons["Call"].tap()
        wait(app.buttons["Full Screen"])
        sleep(3)
        shot("4-call")
    }
}
