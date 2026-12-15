import XCTest

final class ScrollProbe: XCTestCase {
    func testScroll() {
        let app = XCUIApplication()
        app.launchEnvironment["TETHER_SERVER"] = "http://127.0.0.1:18095"
        app.launch()
        XCTAssert(app.buttons["Create an Account"].waitForExistence(timeout: 60))
        app.buttons["Create an Account"].tap()
        let username = app.textFields["Username"]
        XCTAssert(username.waitForExistence(timeout: 30))
        username.tap(); username.typeText("alice")
        app.buttons["Agree and Create Account"].tap()
        XCTAssert(app.buttons["New Chat"].waitForExistence(timeout: 30))
        app.buttons["New Chat"].tap()
        let them = app.textFields["Their Username"]
        XCTAssert(them.waitForExistence(timeout: 30))
        them.tap(); them.typeText("bob")
        app.buttons["Start"].tap()
        // Bob may not be signed up yet.
        for _ in 1...10 where !app.textViews["message"].waitForExistence(timeout: 6) {
            if app.buttons["Start"].exists { app.buttons["Start"].tap() }
        }
        let message = app.textViews["message"]
        XCTAssert(message.waitForExistence(timeout: 30))
        message.tap(); message.typeText("hello from the iPhone")
        app.buttons["Send"].tap()
        XCTAssert(app.scrollViews.staticTexts["end of the pictures"].waitForExistence(timeout: 600))
        sleep(10)
        var report = ""
        for round in 1...8 {
            app.terminate()
            app.launch()
            let bob = app.staticTexts["bob"].firstMatch
            guard bob.waitForExistence(timeout: 60) else { report += "round \(round): no list\n"; continue }
            bob.tap()
            _ = app.scrollViews.staticTexts["end of the pictures"].waitForExistence(timeout: 30)
            sleep(3)
            let first = app.scrollViews.staticTexts["hello from the iPhone"]
            let from = app.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.2))
            var flicks = 0
            while flicks < 70, !first.exists {
                from.press(forDuration: 0.01, thenDragTo: from.withOffset(CGVector(dx: 0, dy: 450)), withVelocity: .fast, thenHoldForDuration: 0)
                flicks += 1
            }
            report += "round \(round): \(first.exists ? "reached the first message" : "STUCK") after \(flicks)\n"
            let picture = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
            picture.name = "round-\(round)"; picture.lifetime = .keepAlways; add(picture)
        }
        let text = XCTAttachment(string: report)
        text.name = "report"; text.lifetime = .keepAlways; add(text)
    }
}
