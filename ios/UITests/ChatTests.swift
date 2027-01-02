import XCTest

/// The whole app against a throwaway server, with tether-cli as the other
/// person (see ios/test.sh, which plays Bob).
final class ChatTests: XCTestCase {
    private let app = XCUIApplication()

    override func setUp() {
        continueAfterFailure = false
        app.launchEnvironment["TETHER_SERVER"] = ProcessInfo.processInfo.environment["TETHER_SERVER"] ?? "http://127.0.0.1:18095"
        app.launchEnvironment["TETHER_TEST_CALL"] = "1"
    }

    private func shot(_ name: String) {
        let attachment = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    private func wait(_ element: XCUIElement, _ seconds: TimeInterval = 30, line: UInt = #line) {
        if !element.waitForExistence(timeout: seconds) {
            shot("missing")
            XCTFail("\(element) never appeared", line: line)
        }
    }

    /// Presses something that turns the display, until that's what it has done. iOS takes no touches while it turns, on a busy
    /// Mac for a second or more, and whoever presses in vain presses again.
    private func press(_ button: XCUIElement, until there: XCUIElement, line: UInt = #line) {
        for _ in 1...3 {
            button.tap()
            if there.waitForExistence(timeout: 5) || !button.exists { break }
        }
        wait(there, line: line)
    }

    /// Nothing is in the message box any more. A busy Mac is behind with the keys that were pressed.
    private func waitTillEmpty(_ message: XCUIElement, _ why: String = "", line: UInt = #line) {
        let until = Date.now + 10
        while !(message.value as? String ?? "").isEmpty, Date.now < until { usleep(200_000) }
        XCTAssertEqual(message.value as? String ?? "", "", why, line: line)
    }

    /// A tap near the top of the screen, where the system's own notices slide
    /// in over the app and take it ("Ready for Apple Intelligence").
    private func tapTop(_ button: XCUIElement) {
        for _ in 1...3 {
            let notice = XCUIApplication(bundleIdentifier: "com.apple.springboard").otherElements["NotificationShortLookView"]
            if notice.exists {
                notice.swipeUp()
                _ = notice.waitForNonExistence(timeout: 10)
            }
            button.tap()
            sleep(1)
            if app.state == .runningForeground { return }
            app.activate()
            sleep(2)
        }
    }

    /// It gets onto the screen: a chat can take a while to find its place.
    private func shows(_ element: XCUIElement, _ why: String, line: UInt = #line) {
        let there = expectation(for: NSPredicate(format: "exists == true AND isHittable == true"), evaluatedWith: element)
        XCTAssertEqual(XCTWaiter().wait(for: [there], timeout: 20), .completed, why, line: line)
    }

    /// The one over the list: an iPad has another beside it.
    private var newChat: XCUIElement { app.buttons["compose"] }

    /// Over a chat: who it's with, and the buttons to call them.
    private var head: XCUIElement { app.otherElements["head"] }

    /// Over what's in a window: its name, and the way out.
    private func page(_ title: String) -> XCUIElement { app.otherElements["page \(title)"] }

    /// Somewhere to write, by what it says while nothing is in it.
    private func field(_ prompt: String) -> XCUIElement {
        app.descendants(matching: .any).matching(NSPredicate(format: "placeholderValue == %@", prompt)).firstMatch
    }

    /// The window with everything about you, at one of its tabs.
    private func settings(_ tab: String) {
        let tabs = app.otherElements["settings"]
        if !tabs.exists {
            tapTop(app.buttons["Account"])
            wait(tabs, 10)
        }
        tapTop(tabs.buttons[tab])
        wait(page(tab), 10)
    }

    /// Hold something until its menu is there: a Mac that's busy can take
    /// the whole press for a tap, which opens the chat when it's in the list.
    private func hold(_ element: XCUIElement, for item: XCUIElement, line: UInt = #line) {
        let inList = newChat.exists
        let back = app.buttons["BackButton"].firstMatch
        for seconds in [1.0, 2.0] {
            element.press(forDuration: seconds)
            if item.waitForExistence(timeout: 8) { return }
            if inList, !newChat.exists, back.exists {
                tapTop(back)
                wait(newChat, 10, line: line)
            }
            // Its menu can be there with nothing in it for the test to see: away with it, then.
            if !element.isHittable {
                app.coordinate(withNormalizedOffset: CGVector(dx: 0.95, dy: 0.9)).tap()
                sleep(2)
            }
        }
        element.press(forDuration: 3)
        wait(item, line: line)
    }

    /// Back by a swipe: from further in, where iOS has that, and from the page's edge. A swipe that
    /// isn't quick enough is one that's given up, for iOS.
    private func swipeBack(_ head: XCUIElement, line: UInt = #line) {
        var starts: [CGFloat] = [-4]
        if #available(iOS 26, *) { starts.insert(120, at: 0) }
        for start in starts + starts {
            let from = head.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: start, dy: 200))
            from.press(forDuration: 0.01, thenDragTo: from.withOffset(CGVector(dx: 220, dy: 0)), withVelocity: 1500, thenHoldForDuration: 0)
            if head.waitForNonExistence(timeout: 5) { return }
        }
        XCTFail("a swipe doesn't go back", line: line)
    }

    /// Swipe to what's on the right. A slow Mac loses a swipe now and then, so
    /// it's made again when nothing came of it.
    private func swipeLeft(_ element: XCUIElement, to item: XCUIElement, line: UInt = #line) {
        for _ in 1...2 {
            element.swipeLeft()
            if item.waitForExistence(timeout: 8) { return }
        }
        element.swipeLeft()
        wait(item, 10, line: line)
    }

    /// A tap that many points off the middle of a button.
    private func tapBeside(_ button: XCUIElement, dx: CGFloat, dy: CGFloat) {
        button.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).withOffset(CGVector(dx: dx, dy: dy)).tap()
    }

    /// Where the numbered lines between the pictures are on the screen.
    private func lines() -> [String: CGFloat] {
        guard let snapshot = try? app.snapshot() else { return [:] }
        var found: [String: CGFloat] = [:]
        func look(_ element: XCUIElementSnapshot) {
            if element.label.hasPrefix("line "), element.elementType == .staticText { found[element.label] = element.frame.minY }
            element.children.forEach(look)
        }
        look(snapshot)
        return found
    }

    /// Dragging up through pictures that haven't been shown since the app
    /// started moves the chat as far as the finger, and it stays there.
    private func scrollThroughPictures() {
        app.staticTexts["bob"].firstMatch.tap()
        let message = app.textViews["message"]
        wait(message)
        message.tap()
        message.type("send pictures")
        app.buttons["Send"].tap()
        wait(app.scrollViews.staticTexts["end of the pictures"], 180)
        app.terminate()
        app.launch()
        wait(app.staticTexts["bob"])
        app.staticTexts["bob"].firstMatch.tap()
        wait(app.scrollViews.staticTexts["end of the pictures"])
        sleep(3)
        shot("4-pictures")
        let from = app.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.35))
        let to = app.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.65))
        let distance = to.screenPoint.y - from.screenPoint.y
        var moves: [String] = []
        var jumps = 0
        var compared = 0
        for _ in 1...20 {
            let before = lines()
            from.press(forDuration: 0.01, thenDragTo: to, withVelocity: .slow, thenHoldForDuration: 0.3)
            sleep(1)
            let after = lines()
            let moved = after.compactMap { line, y in before[line].map { y - $0 } }
            // On a slow Mac the finger can seem to stay put, which opens the menu
            // of the message under it.
            if moved.isEmpty, app.buttons["Reply"].exists {
                app.coordinate(withNormalizedOffset: CGVector(dx: 0.97, dy: 0.5)).tap()
                XCTAssert(app.buttons["Reply"].waitForNonExistence(timeout: 10), "the menu closes")
            }
            compared += moved.isEmpty ? 0 : 1
            // The first few points only start the scrolling.
            if moved.contains(where: { abs($0 - distance) > 30 }) { jumps += 1 }
            moves.append("\(moved.map { Int($0) })")
        }
        shot("4-scrolled-up")
        let report = "dragged \(Int(distance)) each time, moved \(moves.joined(separator: " "))"
        let attachment = XCTAttachment(string: report)
        attachment.name = "4-scrolling"
        attachment.lifetime = .keepAlways
        add(attachment)
        XCTAssertGreaterThan(compared, 10, report)
        XCTAssertEqual(jumps, 0, report)
    }

    /// Several photos at once from the library, one of them saved sideways
    /// (ios/test.sh adds it). Bob says how they came.
    private func sendPhotos() {
        app.buttons["Send a File"].tap()
        wait(app.buttons["Photo or Video"])
        app.buttons["Photo or Video"].tap()
        let photos = app.images.matching(NSPredicate(format: "label BEGINSWITH 'Photo'"))
        wait(photos.firstMatch, 20)
        sleep(2)
        // The picker is another app's: what it shows, in case it changes.
        let tree = XCTAttachment(string: app.debugDescription)
        tree.name = "5-picker-tree"
        tree.lifetime = .keepAlways
        add(tree)
        shot("5-picker")
        let count = min(photos.count, 8)
        XCTAssertGreaterThanOrEqual(count, 2, "photos to pick")
        // Its photos don't count as hittable, so by where they are.
        for index in 0..<count {
            photos.element(boundBy: index).coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
            usleep(300_000)
        }
        shot("5-picked")
        let confirm = app.buttons.matching(NSPredicate(format: "label IN {'Add', 'Done'} OR identifier IN {'Add', 'Done'}")).firstMatch
        wait(confirm, 10)
        confirm.tap()
        // They wait above the box; what's written there is their caption.
        // They come in one by one, as each is read.
        let picked = app.buttons.matching(identifier: "picked")
        let all = expectation(for: NSPredicate(format: "count == %d", count), evaluatedWith: picked)
        wait(for: [all], timeout: 60)
        XCTAssertEqual(picked.count, count)
        let caption = app.textViews["message"]
        caption.tap()
        caption.type("our photos")
        shot("5-before-sending")
        app.buttons["Send"].tap()
        let verdict = app.scrollViews.staticTexts
            .matching(NSPredicate(format: "label BEGINSWITH 'photos' OR label BEGINSWITH 'the sideways'")).firstMatch
        wait(verdict, 180)
        shot("5-photos-sent")
        XCTAssertEqual(verdict.label, "photos upright")
        // Picked together, they show together, with one caption.
        wait(app.scrollViews.staticTexts["our photos"], 30)
        wait(app.scrollViews.staticTexts["1 of \(count)"], 30)
        XCTAssertEqual(app.scrollViews.staticTexts.matching(NSPredicate(format: "label == 'our photos'")).count, 1)
        shot("5-album")
        // Swiping shows the next one.
        swipeLeft(app.scrollViews.buttons.matching(identifier: "Photo.jpg").firstMatch, to: app.scrollViews.staticTexts["2 of \(count)"])
        shot("5-album-swiped")
        // Held, there's more to do with all of them.
        hold(app.scrollViews.staticTexts["our photos"], for: app.buttons["Save All \(count)"])
        shot("5-album-held")
        app.buttons["Forward…"].tap()
        wait(page("Forward to…"), 10)
        sleep(1)
        shot("5-forward")
        app.buttons["Cancel"].firstMatch.tap()
        XCTAssert(page("Forward to…").waitForNonExistence(timeout: 10), "forwarding can be called off")
        // A tap shows a picture on the whole screen.
        let last = app.scrollViews.buttons.matching(identifier: "Photo.jpg").firstMatch
        wait(last, 30)
        last.tap()
        let done = app.buttons["Done"]
        wait(done, 10)
        sleep(2)
        shot("5-picture-large")
        XCTAssert(app.buttons["Share"].exists, "it can be shared from there")
        // A tap leaves just the picture; another brings the buttons back.
        let middle = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        middle.tap()
        XCTAssert(done.waitForNonExistence(timeout: 5), "only the picture is left")
        shot("5-picture-alone")
        middle.tap()
        wait(done, 5)
        // Pulled down, it closes.
        middle.press(forDuration: 0.05, thenDragTo: middle.withOffset(CGVector(dx: 0, dy: 250)))
        XCTAssert(done.waitForNonExistence(timeout: 5), "pulling it down closes it")
        wait(app.textViews["message"], 10)
    }

    /// A chat whose newest message is taller than the screen opens at that
    /// message's end, and scrolls back down there in one go.
    private func openAtTheBottomOfALongMessage() {
        let long = app.scrollViews.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'A very long message'")).firstMatch
        let message = app.textViews["message"]
        let atTheEnd = { long.frame.maxY <= message.frame.minY + 2 && long.frame.maxY >= message.frame.minY - 120 }
        // It comes while you're away with the chat open, as on a phone.
        message.tap()
        message.type("back in a minute")
        app.buttons["Send"].tap()
        wait(app.scrollViews.staticTexts["back in a minute"], 10)
        sleep(2)
        XCUIDevice.shared.press(.home)
        sleep(45)
        app.activate()
        wait(long, 60)
        sleep(3)
        shot("6-came-back")
        XCTAssert(atTheEnd(), "coming back shows its end: message ends at \(long.frame.maxY), the box starts at \(message.frame.minY)")
        XCTAssert(app.scrollViews.descendants(matching: .any)["New"].exists, "what came meanwhile has the line over it")
        app.terminate()
        app.launch()
        wait(app.staticTexts["bob"])
        app.staticTexts["bob"].firstMatch.tap()
        wait(message)
        wait(long)
        sleep(3)
        shot("6-long-message")
        XCTAssert(atTheEnd(), "opens at the end: message ends at \(long.frame.maxY), the box starts at \(message.frame.minY)")
        // Up a little, then one swipe back down.
        let middle = app.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.4))
        middle.press(forDuration: 0.01, thenDragTo: middle.withOffset(CGVector(dx: 0, dy: 300)), withVelocity: .slow, thenHoldForDuration: 0.2)
        sleep(1)
        middle.withOffset(CGVector(dx: 0, dy: 200)).press(forDuration: 0.01, thenDragTo: middle.withOffset(CGVector(dx: 0, dy: -300)))
        sleep(2)
        shot("6-back-down")
        XCTAssert(atTheEnd(), "one swipe gets back to the end: message ends at \(long.frame.maxY), the box starts at \(message.frame.minY)")
    }

    /// Two voice messages in a row play one after the other, and the second
    /// plays on while new messages push it off the screen.
    private func voiceKeepsPlaying() {
        let plays = app.buttons.matching(identifier: "Play")
        let before = plays.count
        let message = app.textViews["message"]
        message.tap()
        message.type("play it")
        app.buttons["Send"].tap()
        let arrived = expectation(for: NSPredicate(format: "count > %d", before + 1), evaluatedWith: plays)
        wait(for: [arrived], timeout: 60)
        sleep(2)
        plays.element(boundBy: plays.count - 2).tap()
        wait(app.buttons["Pause"], 30)
        message.tap()
        message.type("it's playing")
        app.buttons["Send"].tap()
        wait(app.scrollViews.staticTexts["after the voice 25"], 90)
        sleep(2)
        shot("7-pushed-away")
        // Back up to it: it's still going.
        let from = app.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.3))
        for _ in 1...8 where !app.buttons["Pause"].exists {
            from.press(forDuration: 0.01, thenDragTo: from.withOffset(CGVector(dx: 0, dy: 300)), withVelocity: .slow, thenHoldForDuration: 0.2)
            sleep(1)
        }
        shot("7-still-playing")
        XCTAssert(app.buttons["Pause"].exists, "the second voice message plays, and still does")
        app.buttons["Speed 1×"].tap()
        wait(app.buttons["Speed 1.5×"], 5)
        shot("7-faster")
        app.buttons["Pause"].firstMatch.tap()
    }

    /// More messages than a chat loads at once: scrolling up to the oldest
    /// shown brings the ones before it, back to the very first.
    private func olderMessagesLoad() {
        let message = app.textViews["message"]
        message.tap()
        message.type("send lots")
        app.buttons["Send"].tap()
        wait(app.scrollViews.staticTexts["end of the filler"], 400)
        let first = app.scrollViews.staticTexts["hello from the iPhone"]
        // Flicks down in the chat, above the keyboard: toward older messages.
        let from = app.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.15))
        for _ in 1...150 where !first.exists {
            from.press(forDuration: 0.01, thenDragTo: from.withOffset(CGVector(dx: 0, dy: 250)), withVelocity: .fast, thenHoldForDuration: 0)
        }
        shot("8-first-message")
        XCTAssert(first.exists, "scrolling up reaches the first message")
    }

    /// A GIF plays by itself, and what answers it shows it small.
    private func gifMoves() {
        let message = app.textViews["message"]
        message.tap()
        message.type("send a gif")
        app.buttons["Send"].tap()
        let gif = app.buttons["moving.gif"]
        wait(gif, 60)
        sleep(3)
        let first = gif.screenshot().pngRepresentation
        let moved = (1...5).contains { _ in
            usleep(300_000)
            return gif.screenshot().pngRepresentation != first
        }
        XCTAssert(moved, "it plays")
        hold(gif, for: app.buttons["Reply"])
        app.buttons["Reply"].tap()
        wait(app.buttons["Cancel Reply"], 10)
        sleep(1)
        shot("8-answering-a-gif")
        message.type("that counts")
        app.buttons["Send"].tap()
        wait(app.scrollViews.staticTexts["that counts"])
        XCTAssertFalse(app.buttons["Cancel Reply"].exists, "the next one is no answer")
        sleep(1)
        shot("8-answered-a-gif")
    }

    /// Dragging a message to the left answers it, holding it has reactions a
    /// tap away, and a tap says when it was sent.
    private func answerAndReact() {
        let theirs = app.scrollViews.staticTexts["see https://example.com"].firstMatch
        wait(theirs, 60)
        // Up to it, if the voice message under it pushed it away.
        let from = app.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.3))
        for _ in 1...4 where !theirs.isHittable {
            from.press(forDuration: 0.01, thenDragTo: from.withOffset(CGVector(dx: 0, dy: 150)), withVelocity: .slow, thenHoldForDuration: 0.2)
            sleep(1)
        }
        let start = theirs.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.5))
        // Like a press, a drag can get lost on a busy Mac.
        for _ in 1...3 {
            start.press(forDuration: 0.01, thenDragTo: start.withOffset(CGVector(dx: -110, dy: 0)), withVelocity: .slow, thenHoldForDuration: 0.1)
            if app.buttons["Cancel Reply"].waitForExistence(timeout: 5) { break }
            shot("missed-drag")
        }
        wait(app.buttons["Cancel Reply"], 1)
        shot("3-dragged-to-answer")
        // A finger that lands beside the icon counts as well.
        tapBeside(app.buttons["Cancel Reply"], dx: -16, dy: 0)
        XCTAssert(app.buttons["Cancel Reply"].waitForNonExistence(timeout: 5), "no answer after all")
        let loves = app.buttons.matching(NSPredicate(format: "label == '❤️'"))
        hold(theirs, for: loves.firstMatch)
        sleep(1)
        shot("3-quick-reactions")
        // Whoever has it read out hears of the rest of the menu too.
        for entry in ["Reply", "Forward…", "Copy Text", "Report…"] { XCTAssert(app.buttons[entry].exists, entry) }
        loves.firstMatch.tap()
        XCTAssert(app.buttons["Reply"].waitForNonExistence(timeout: 10), "the menu closes")
        wait(app.scrollViews.buttons["❤️ from You"], 10)
        shot("3-reacted")
    }

    /// With more unread than fits on the screen, a chat opens where you left
    /// off; with less, at its end.
    private func opensWhereYouLeftOff() {
        let message = app.textViews["message"]
        let said = app.scrollViews.staticTexts
        func leave(saying text: String, until last: String) {
            message.tap()
            message.type(text)
            app.buttons["Send"].tap()
            wait(said[text], 10)
            sleep(2)
            app.terminate()
            sleep(30)
            app.launch()
            wait(app.staticTexts[last], 60)
            app.staticTexts["bob"].firstMatch.tap()
            wait(message)
            sleep(4)
        }
        leave(saying: "leaving for a bit", until: "missed 60")
        shot("9-left-off")
        let first = said["missed 1"], before = said["leaving for a bit"]
        shows(first, "the first one you missed is on the screen")
        shows(before, "and the last one you had read")
        XCTAssertLessThan(first.frame.maxY, app.frame.height / 2, "it's near the top")
        XCTAssertFalse(said["missed 60"].exists && said["missed 60"].isHittable, "the newest is further down")
        // Beside its arrow, a tap once went to the message under the button.
        tapBeside(app.buttons["Go to the Newest Message"], dx: 13, dy: 11)
        shows(said["missed 60"], "one tap goes to the newest")
        shot("9-newest")

        leave(saying: "leaving again", until: "missed 62")
        shot("9-few-unread")
        let last = said["missed 62"]
        shows(last, "a few are all on the screen")
        XCTAssertGreaterThan(last.frame.maxY, message.frame.minY - 120, "with the newest at the bottom")
    }

    /// What's being written is still there after the app was ended.
    private func draftStays() {
        let message = app.textViews["message"]
        message.tap()
        message.type("not done yet")
        sleep(1)
        app.terminate()
        app.launch()
        let listed = app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'Draft: not done yet'")).firstMatch
        wait(listed)
        shot("3-draft")
        app.staticTexts["bob"].firstMatch.tap()
        wait(message)
        XCTAssertEqual(message.value as? String, "not done yet")
        message.tap()
        message.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 12))
        waitTillEmpty(message)
        sleep(1)
        app.terminate()
        app.launch()
        wait(app.staticTexts["bob"])
        XCTAssertFalse(listed.exists, "nothing is left of it")
    }

    /// From the list: a chat pinned by swiping, muted by holding it.
    private func pinAndMute() {
        let row = app.staticTexts["bob"].firstMatch
        hold(row, for: app.buttons["Mute"])
        shot("4-held")
        app.buttons["Mute"].tap()
        wait(app.buttons["For 1 Hour"], 10)
        shot("4-mute-for")
        app.buttons["Until You Turn It Back On"].tap()
        wait(app.images["Muted"], 10)
        // Across the whole row: along just the name is short enough to be a tap.
        app.cells.containing(.staticText, identifier: "bob").firstMatch.swipeRight(velocity: .slow)
        if app.buttons["Pin"].waitForExistence(timeout: 5) { app.buttons["Pin"].tap() }
        wait(app.images["Pinned"], 10)
        // To come back to: it stands out until it's read.
        hold(row, for: app.buttons["Mark as Unread"])
        app.buttons["Mark as Unread"].tap()
        wait(app.descendants(matching: .any)["Marked as unread"].firstMatch, 10)
        shot("4-pinned-and-muted")
        tapTop(newChat)
        wait(app.buttons["New Group"], 10)
        shot("4-new-chat")
        app.buttons["Cancel"].tap()
        wait(app.buttons["Account"], 10)
    }

    /// From the list: a message found by its words. From the chat: who it's
    /// with, and the photos, files and links in it.
    private func findThings() {
        let search = field("Search or type a username")
        wait(search, 10)
        search.tap()
        search.type("answering")
        let hit = app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'answering you'")).firstMatch
        let row = app.buttons.matching(NSPredicate(format: "label CONTAINS 'answering you'")).firstMatch
        wait(app.staticTexts["Messages"], 10)
        shot("9-found")
        if row.exists { row.tap() } else { hit.tap() }
        wait(app.textViews["message"], 10)
        shows(app.scrollViews.staticTexts["answering you"], "it's shown in the chat")
        shot("9-shown")

        tapTop(head.buttons.matching(NSPredicate(format: "label CONTAINS 'bob'")).firstMatch)
        wait(page("Details"), 10)
        sleep(1)
        shot("9-details")
        app.scrollViews.buttons["Search"].firstMatch.tap()
        let words = field("Words in a message")
        wait(words, 10)
        words.tap()
        words.type("bob")
        let said = app.buttons.matching(NSPredicate(format: "label CONTAINS 'hi from bob'")).firstMatch
        wait(said, 10)
        shot("9-search-chat")
        said.tap()
        XCTAssert(words.waitForNonExistence(timeout: 10), "back to the chat")
        shows(app.scrollViews.staticTexts["hi from bob"], "it's shown in the chat")

        tapTop(head.buttons.matching(NSPredicate(format: "label CONTAINS 'bob'")).firstMatch)
        wait(page("Details"), 10)
        app.buttons.matching(NSPredicate(format: "label CONTAINS 'Photos, Files and Links'")).firstMatch.tap()
        wait(page("Photos, Files and Links"), 10)
        sleep(2)
        shot("9-photos")
        // Here: the same ones can be in the chat behind this. The picture, not
        // the video before it, whose buttons go by themselves as it plays.
        app.scrollViews["shared photos"].buttons.element(boundBy: 1).tap()
        wait(app.buttons["Share"], 10)
        shot("9-photo-large")
        tapTop(app.buttons["Done"].firstMatch)
        wait(app.buttons["Links"], 10)
        app.buttons["Links"].tap()
        wait(app.buttons.matching(NSPredicate(format: "label CONTAINS 'example.com'")).firstMatch, 10)
        shot("9-links")
        app.buttons["Files"].tap()
        wait(app.staticTexts["No Files"], 10)
        shot("9-files")
        tapTop(page("Photos, Files and Links").buttons["Back"])
        wait(page("Details"), 10)
        tapTop(app.buttons["Done"])
        wait(app.textViews["message"], 10)
    }

    /// A group with Bob: picking people, mentioning them, and leaving it for good.
    private func group() {
        app.terminate()
        app.launch()
        wait(app.staticTexts["bob"])
        tapTop(newChat)
        wait(app.buttons["New Group"], 10)
        app.buttons["New Group"].tap()
        let name = app.textFields["Group Name"]
        wait(name, 10)
        name.tap()
        name.type("Lake trip")
        // Not the one on the line over the list, behind this window.
        let bob = app.scrollViews.buttons.matching(NSPredicate(format: "label == 'bob'")).firstMatch
        wait(bob, 10)
        bob.tap()
        XCTAssert(bob.isSelected, "ticked")
        shot("10-new-group")
        tapTop(app.buttons["Create"])
        let message = app.textViews["message"]
        wait(message)
        let header = head.buttons.matching(NSPredicate(format: "label CONTAINS 'Lake trip'")).firstMatch
        wait(header, 30)
        message.tap()
        message.type("hey @b")
        let mention = app.buttons["Mention bob"]
        wait(mention, 10)
        shot("10-mention")
        mention.tap()
        XCTAssertEqual(message.value as? String, "hey @bob ")
        message.type("are you coming?")
        app.buttons["Send"].tap()
        wait(app.scrollViews.staticTexts["hey @bob are you coming?"], 10)
        sleep(1)
        shot("10-group")

        // Bob answers while it isn't open: the list says it's for you.
        app.terminate()
        app.launch()
        wait(app.staticTexts["Someone mentioned you"], 60)
        shot("10-mentioned")
        app.staticTexts["Lake trip"].firstMatch.tap()
        wait(app.scrollViews.staticTexts["@alice sure"], 10)

        tapTop(header)
        wait(page("Details"), 10)
        sleep(1)
        shot("10-details")
        let leave = app.buttons["Leave Group"]
        for _ in 1...4 where !leave.isHittable { app.swipeUp(velocity: .slow) }
        leave.tap()
        wait(app.buttons["Leave"], 10)
        shot("10-leaving")
        app.buttons["Leave"].firstMatch.tap()
        // Back in the list, or beside it: what's left of it can go too.
        let row = app.cells.containing(.staticText, identifier: "Lake trip").firstMatch
        wait(row, 30)
        wait(app.staticTexts["You're no longer in it"].firstMatch, 30)
        hold(row, for: app.buttons["Delete Chat"])
        shot("10-left")
        app.buttons["Delete Chat"].firstMatch.tap()
        wait(app.staticTexts["Delete Lake trip?"], 10)
        shot("10-deleting")
        app.buttons["Delete Chat"].firstMatch.tap()
        XCTAssert(row.waitForNonExistence(timeout: 10), "it's off the list")
    }

    /// What every push is checked with: a new account chats with Bob.
    func testQuickly() {
        signUpAndChat()
        answerAndReact()
        draftStays()
        pinAndMute()
        findThings()
        group()
        linkLaptop()
        // Removed from there, this device says so and starts over.
        tapTop(app.buttons["Done"])
        app.staticTexts["bob"].firstMatch.tap()
        let message = app.textViews["message"]
        wait(message)
        message.tap()
        message.type("take this phone off")
        app.buttons["Send"].tap()
        wait(app.staticTexts["Signed Out"], 60)
        sleep(1)
        shot("11-signed-out")
        app.buttons["Erase and Start Over"].tap()
        wait(app.buttons["Erase"], 10)
        app.buttons["Erase"].firstMatch.tap()
        wait(app.buttons["Create an Account"])
        privateServer()
    }

    /// On a server that's somebody's own, and only for those with a code. In the end everything is as it was.
    private func privateServer() {
        let given = (ProcessInfo.processInfo.environment["TETHER_PRIVATE"] ?? "").split(separator: " ").map(String.init)
        guard given.count == 2 else { return XCTFail("no private server to try it on") }
        func begins(_ words: String) -> XCUIElement {
            app.descendants(matching: .any).matching(NSPredicate(format: "label BEGINSWITH %@", words)).firstMatch
        }
        app.buttons["Use Another Server"].tap()
        let address = app.textFields["The server's address"]
        wait(address)
        address.tap()
        address.type(given[0])
        wait(begins("This is a private server"))
        sleep(1)
        shot("12-private-server")
        app.buttons["Use This Server"].tap()
        wait(begins("Server: \(given[0])"))
        app.buttons["Create an Account"].tap()
        let username = app.textFields["Username"], code = app.textFields["Invite Code"]
        wait(code)
        username.tap()
        username.type("sam")
        code.tap()
        code.type("a-wrong-one")
        app.buttons["Agree and Create Account"].tap()
        wait(app.staticTexts["That invite code isn't right, or it was used already."])
        shot("12-wrong-code")
        code.tap()
        code.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 12))
        // As people type it who were only told it.
        code.type(given[1].replacingOccurrences(of: "-", with: "").uppercased())
        app.buttons["Agree and Create Account"].tap()
        wait(app.buttons["New Chat"])
        settings("You")
        wait(app.staticTexts["on \(given[0])"])
        shot("12-on-another-server")
        deleteAccount("sam")
        wait(app.buttons["Use Another Server"])
    }

    /// What saves a step here and there: a keyboard's Return, what's in a
    /// message's menu, looking into a chat from the list, and a shared screen
    /// that stays while you're in the chat.
    func testTouches() {
        // One of them not working says nothing about the next.
        continueAfterFailure = true
        app.launch()
        // The other test deletes its account in the end, if it gets that far.
        if app.buttons["Create an Account"].waitForExistence(timeout: 20) {
            signUp("carol")
            wait(app.buttons["New Chat"])
            tapTop(newChat)
            let them = app.textFields["Their Username"]
            wait(them)
            them.tap()
            them.type("bob")
            app.buttons["Start"].tap()
        } else {
            app.staticTexts["bob"].firstMatch.tap()
        }
        let message = app.textViews["message"]
        wait(message)
        message.tap()
        message.type("look at https://example.org please")
        let mine = app.scrollViews.staticTexts["look at https://example.org please"].firstMatch
        // A test has no keyboard of its own on an iPhone.
        if UIDevice.current.userInterfaceIdiom == .pad {
            // `.return` would come as Control-M.
            app.typeKey("\n", modifierFlags: [])
            XCTAssert(mine.waitForExistence(timeout: 5), "Return on a keyboard sends")
        }
        if !mine.exists { app.buttons["Send"].tap() }
        wait(mine, 10)
        sleep(2)
        hold(mine, for: app.buttons["Copy Link"])
        shot("12-menu")
        app.buttons["Copy Link"].tap()
        sleep(1)
        hold(mine, for: app.buttons["Select Text"])
        app.buttons["Select Text"].tap()
        wait(app.textViews["select text"], 10)
        sleep(2)
        shot("12-select-text")
        XCTAssertFalse(app.keyboards.firstMatch.exists, "there's nothing to type")
        app.buttons["Done"].firstMatch.tap()

        app.terminate()
        app.launch()
        wait(app.staticTexts["bob"])
        hold(app.staticTexts["bob"].firstMatch, for: app.buttons["Mark as Unread"])
        sleep(1)
        shot("12-peek")
        app.buttons["Pin"].firstMatch.tap()
        wait(app.images["Pinned"], 10)
        app.staticTexts["bob"].firstMatch.tap()
        wait(message)

        tapTop(app.buttons["Call"])
        wait(app.buttons["Full Screen"])
        app.buttons["Mute"].tap()
        wait(app.buttons["Unmute"], 10)
        app.buttons["Full Screen"].tap()
        // Once the buttons are gone.
        wait(app.images["You're muted"], 20)
        shot("12-muted")
        app.buttons["Exit Full Screen"].tap()
        wait(app.buttons["Full Screen"])
        tapBeside(app.buttons["Back to Chat"], dx: 0, dy: 16)
        let watched = app.buttons["Watching bob's screen"]
        wait(watched, 10)
        sleep(1)
        shot("12-watching")
        XCTAssert(head.buttons["Video Call"].isHittable, "it isn't over the chat's buttons")
        watched.press(forDuration: 0.1, thenDragTo: message)
        sleep(1)
        shot("12-watching-below")
        XCTAssertLessThanOrEqual(watched.frame.maxY, message.frame.minY, "nor over the message box")
        if UIDevice.current.userInterfaceIdiom == .pad {
            // A simulated iPhone can't show anything over other apps.
            let small = XCUIApplication(bundleIdentifier: "com.apple.springboard").windows["Picture in Picture"]
            XCUIDevice.shared.press(.home)
            XCTAssert(small.waitForExistence(timeout: 10), "what bob shows goes on over other apps")
            sleep(1)
            shot("12-small-window")
            app.activate()
            XCTAssert(small.waitForNonExistence(timeout: 10), "it's back in Tether")
            XCTAssert(watched.exists, "the call stays behind the chat")
            XCUIDevice.shared.press(.home)
            wait(small, 10)
            sleep(2)
            small.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
        } else {
            watched.tap()
        }
        wait(app.buttons["Full Screen"], 10)
        // While the call's page comes in, the bar it comes out of still has such a button, too.
        let leave = app.buttons.matching(identifier: "Leave")
        wait(for: [expectation(for: NSPredicate(format: "count == 1"), evaluatedWith: leave)], timeout: 10)
        leave.element.tap()
        wait(message, 10)

        videoCall(message)
        recordByHolding()
        largestTextInTheDark()
    }

    /// Cameras fill the display. What's over them gets out of the way after a moment, and a tap brings it back.
    private func videoCall(_ message: XCUIElement) {
        tapTop(head.buttons["Video Call"])
        let leave = app.buttons["Leave"], bob = app.buttons["picture of bob"]
        let you = app.descendants(matching: .any)["picture of You"].firstMatch
        wait(bob)
        shot("12-video")
        // A test still sees them, but nobody could press them.
        XCTAssert(leave.wait(for: \.isHittable, toEqual: false, timeout: 30), "the buttons get out of the way")
        sleep(1)
        shot("12-video-quiet")
        XCTAssertEqual(bob.frame.width, app.frame.width, accuracy: 1, "his picture fills the display")
        XCTAssertEqual(bob.frame.height, app.frame.height, accuracy: 1)
        // Yours is small, and can be put into another corner. It only stays where it is as long as the buttons don't come or go.
        XCTAssertGreaterThan(you.frame.midX, app.frame.midX, "you're at the right")
        XCTAssertGreaterThan(you.frame.midY, app.frame.midY, "and at the bottom")
        let corner = app.coordinate(withNormalizedOffset: CGVector(dx: 0.2, dy: 0.2))
        you.coordinate(withNormalizedOffset: CGVector(dx: 0.4, dy: 0.3)).press(forDuration: 0.1, thenDragTo: corner)
        sleep(2)
        shot("12-video-corner")
        XCTAssertLessThan(you.frame.midX, app.frame.midX, "you're at the left")
        XCTAssertLessThan(you.frame.midY, app.frame.midY, "and at the top")
        let middle = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.4))
        middle.tap()
        XCTAssert(leave.wait(for: \.isHittable, toEqual: true, timeout: 10), "a tap brings them back")
        // Holding a finger on somebody sets how loud they are.
        middle.press(forDuration: 1.5)
        wait(app.sliders["Volume"], 10)
        sleep(1)
        shot("12-video-volume")
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.95)).tap()
        XCTAssert(app.sliders["Volume"].waitForNonExistence(timeout: 10), "it goes with a tap beside it")
        bob.pinch(withScale: 2, velocity: 2)
        sleep(1)
        shot("12-video-close")
        bob.pinch(withScale: 0.3, velocity: -2)
        XCUIDevice.shared.orientation = .landscapeLeft
        sleep(3)
        shot("12-video-sideways")
        XCUIDevice.shared.orientation = .portrait
        sleep(3)
        if !leave.isHittable { middle.tap() }
        tapBeside(app.buttons["Back to Chat"], dx: 0, dy: 16)
        let watched = app.buttons["Watching bob's camera"]
        wait(watched, 10)
        sleep(1)
        shot("12-video-watched")
        watched.tap()
        wait(bob, 10)
        XCTAssertLessThan(you.frame.midX, app.frame.midX, "you're still where you were")
        leaveVideoCall()
        wait(message, 10)
    }

    /// Its buttons come and go, and a tap in the moment they go only brings them back.
    private func leaveVideoCall(line: UInt = #line) {
        let leave = app.buttons["Leave"]
        for _ in 1...4 {
            if !leave.isHittable { app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.4)).tap() }
            leave.tap()
            if app.buttons["Back to Chat"].waitForNonExistence(timeout: 5) { return }
        }
        XCTFail("the call goes on", line: line)
    }

    /// A chat opens with its newest message right over where you write, however you get there. Now and then it was a message too
    /// high, and only a hard tug brought the rest.
    func testWhereItOpens() {
        // Each time it's looked at says something.
        continueAfterFailure = true
        app.launch()
        if app.buttons["Create an Account"].waitForExistence(timeout: 20) { signUp("dana") }
        wait(app.buttons["New Chat"])
        tapTop(newChat)
        let them = app.textFields["Their Username"]
        wait(them)
        them.tap()
        them.type("erin")
        app.buttons["Start"].tap()
        let message = app.textViews["message"], said = app.scrollViews.staticTexts
        /// Sends it and waits until it's there, or until `answer` is: on a fast Mac hers push it out of sight at once.
        func write(_ text: String, until answer: String? = nil, _ seconds: TimeInterval = 10) {
            wait(message)
            message.tap()
            message.type(text)
            app.buttons["Send"].tap()
            wait(said[answer ?? text].firstMatch, seconds)
        }
        write("talk to me", until: "that's all for now", 240)

        var newest = "that's all for now", came = 0, gaps: [String] = []
        /// How far the newest message is over the message box, a moment after it opened and once it had the time to settle.
        func look(_ how: String) {
            for seconds in [1.0, 3.0] {
                Thread.sleep(forTimeInterval: seconds)
                let last = said[newest].firstMatch
                let gap = last.exists ? message.frame.minY - last.frame.maxY : -999
                gaps.append("\(how): \(Int(gap.rounded())), \(last.exists ? last.frame : .null)")
                if gap < 0 || gap > 90 {
                    shot("13-\(how)")
                    XCTFail("\(how): the newest message is \(gap) over the message box")
                }
            }
            guard how.hasSuffix(".1") else { return }
            shot("13-\(how)")
            let tree = XCTAttachment(string: app.debugDescription)
            tree.name = "13-tree-\(how)"
            tree.lifetime = .keepAlways
            add(tree)
        }
        func open() {
            let erin = app.staticTexts["erin"].firstMatch
            wait(erin)
            erin.tap()
            wait(message)
        }
        for round in 1...6 {
            // Something of yours last, then some of hers, which come while you're looking or away.
            if round % 2 == 0 {
                write("\(round)th of mine")
                newest = "\(round)th of mine"
            } else {
                write("\(round) more")
                came += round
                newest = "answer \(came)"
                if round % 3 == 0 { wait(said[newest], 30) }
            }
            if UIDevice.current.userInterfaceIdiom == .phone {
                for again in 1...2 {
                    tapTop(app.buttons["BackButton"].firstMatch)
                    wait(newChat, 10)
                    open()
                    look("in again \(round).\(again)")
                }
            }
            app.terminate()
            app.launch()
            open()
            look("started \(round)")
            XCUIDevice.shared.press(.home)
            sleep(round % 2 == 0 ? 12 : 2)
            app.activate()
            wait(message)
            look("back \(round)")
        }
        let all = XCTAttachment(string: gaps.joined(separator: "\n"))
        all.name = "13-gaps"
        all.lifetime = .keepAlways
        add(all)
    }

    /// Slid up it goes on without the finger, slid to the left nothing goes
    /// out, and let go of it's sent.
    private func recordByHolding() {
        let microphone = app.buttons["Record a Voice Message"]
        let throwAway = app.buttons["Throw Away the Recording"]
        let sent = app.buttons.matching(identifier: "Play")
        wait(microphone, 10)
        let place = microphone.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        let window = app.windows.firstMatch.frame
        place.press(forDuration: 1.5, thenDragTo: place.withOffset(CGVector(dx: 0, dy: -120)))
        // An iPad makes the window smaller by its corner.
        XCTAssertEqual(app.windows.firstMatch.frame, window, "sliding is for the microphone")
        guard throwAway.waitForExistence(timeout: 5) else {
            shot("13-not-recording")
            // A Mac with nothing to record from.
            if app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH \"Couldn't record\"")).count == 0 {
                XCTFail("Slid up, it goes on recording")
            }
            return
        }
        sleep(2)
        shot("13-recording")
        app.buttons["Send"].tap()
        wait(sent.element(boundBy: 0), 15)
        wait(microphone, 10)
        sleep(3)
        // An iPad has room for Bob's too.
        let shown = sent.count
        place.press(forDuration: 1.5, thenDragTo: place.withOffset(CGVector(dx: -220, dy: 0)))
        sleep(2)
        shot("13-thrown-away")
        XCTAssertFalse(throwAway.exists, "it's over")
        XCTAssertEqual(sent.count, shown, "slid to the left, nothing goes out")
        XCTAssertEqual(app.windows.firstMatch.frame, window, "sliding is for the microphone")
        place.press(forDuration: 2.5)
        wait(sent.element(boundBy: shown), 15)
        shot("13-recorded")
    }

    /// Nothing cut off or on top of something else, to look at.
    private func largestTextInTheDark() {
        app.terminate()
        app.launchArguments += ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXXXL"]
        XCUIDevice.shared.appearance = .dark
        defer { XCUIDevice.shared.appearance = .light }
        app.launch()
        wait(app.staticTexts["bob"].firstMatch)
        shot("14-large-list")
        app.staticTexts["bob"].firstMatch.tap()
        wait(app.textViews["message"])
        sleep(2)
        shot("14-large-chat")
        tapTop(app.buttons["Call"])
        wait(app.buttons["Leave"])
        shot("14-large-call")
        app.buttons["Leave"].tap()
        wait(app.textViews["message"])
    }

    /// Another device joins the account with the code it shows (which Bob
    /// passes on here), and is in the list then.
    private func linkLaptop() {
        app.terminate()
        app.launch()
        wait(app.staticTexts["bob"])
        app.staticTexts["bob"].firstMatch.tap()
        let message = app.textViews["message"]
        wait(message)
        message.tap()
        message.type("link my laptop")
        app.buttons["Send"].tap()
        let said = app.scrollViews.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'the code is'")).firstMatch
        wait(said, 60)
        let code = String(said.label.suffix(14))
        app.terminate()
        app.launch()
        wait(app.staticTexts["bob"])
        settings("Devices")
        let link = app.buttons["Link a Device"]
        for _ in 1...4 where !link.isHittable {
            app.swipeUp(velocity: .slow)
            sleep(1)
        }
        link.tap()
        let field = app.textFields["1234-5678-9012"]
        wait(field, 10)
        field.tap()
        field.type(code)
        shot("11-link")
        app.buttons["Link"].tap()
        wait(app.buttons["Remove Laptop"], 60)
        sleep(1)
        shot("11-devices")
    }

    /// From the first page. In a simulator that has only just been made, the first touch sometimes gets lost.
    private func signUp(_ name: String) {
        let create = app.buttons["Create an Account"], username = app.textFields["Username"]
        create.tap()
        if !username.waitForExistence(timeout: 10), create.exists { create.tap() }
        wait(username)
        username.tap()
        username.type(name)
        app.buttons["Agree and Create Account"].tap()
    }

    /// A new account, and Bob's answers to its first message.
    private func signUpAndChat() {
        app.launch()
        wait(app.buttons["Create an Account"])
        shot("1-welcome")
        signUp("alice")

        wait(app.buttons["New Chat"])
        shot("2-empty")
        tapTop(newChat)
        let them = app.textFields["Their Username"]
        wait(them)
        them.tap()
        them.type("bob")
        app.buttons["Start"].tap()

        let message = app.textViews["message"]
        wait(message)
        message.tap()
        message.type("hello from the iPhone")
        app.buttons["Send"].tap()
        waitTillEmpty(message, "sending empties the box")
        // Bob accepts, then sends a text, a reply, a reaction, a picture and a voice message.
        wait(app.staticTexts["hi from bob"], 60)
        wait(app.staticTexts["answering you"], 60)
        wait(app.buttons["👍 from bob"], 60)
        wait(app.buttons["a picture"], 60)
        wait(app.buttons["Play"], 60)
        // The newest message stays in view while the picture above it loads.
        let inView = expectation(for: NSPredicate(format: "isHittable == true"), evaluatedWith: app.buttons["Play"])
        let result = XCTWaiter().wait(for: [inView], timeout: 10)
        shot("3-chat")
        XCTAssertEqual(result, .completed, "the newest message is in view")
    }

    func testSignUpChatAndComeBack() {
        signUpAndChat()
        let message = app.textViews["message"]
        answerAndReact()
        // Change a message, then delete it.
        message.tap()
        message.type("my message")
        app.buttons["Send"].tap()
        let mine = app.scrollViews.staticTexts["my message"]
        wait(mine)
        sleep(2)
        shot("3-sent")
        XCTAssertLessThanOrEqual(mine.frame.maxY, message.frame.minY, "what you send is in view")
        hold(mine, for: app.buttons["Edit"])
        shot("3-menu")
        app.buttons["Edit"].tap()
        // Changed where it is, not down in the message box.
        let editor = app.descendants(matching: .any).matching(identifier: "edit message").firstMatch
        wait(editor)
        shot("3-editing")
        XCTAssertEqual(editor.value as? String, "my message")
        XCTAssertEqual(message.value as? String ?? "", "", "the message box stays as it was")
        editor.type(" fixed")
        app.buttons["Save"].tap()
        wait(app.scrollViews.staticTexts["my message fixed"])
        XCTAssertFalse(editor.exists)
        hold(app.scrollViews.staticTexts["my message fixed"], for: app.buttons["Delete"])
        app.buttons["Delete"].tap()
        wait(app.staticTexts["Delete for everyone?"])
        app.buttons["Delete"].firstMatch.tap()
        wait(app.scrollViews.staticTexts["Message deleted"])
        shot("3-deleted")
        app.buttons["Play"].tap()
        wait(app.buttons["Pause"], 10)

        // Videos play in the app, with a way out.
        // Its element is as wide as the chat; the picture is at its start.
        let video = app.buttons["Play Video"]
        video.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0.5)).withOffset(CGVector(dx: 98, dy: 0)).tap()
        wait(app.buttons["Done"])
        sleep(1)
        shot("3-video")
        // The buttons leave the picture once it plays; a tap brings them back.
        sleep(3)
        if !app.buttons["Done"].exists { app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.3)).tap() }
        wait(app.buttons["Done"], 5)
        tapTop(app.buttons["Done"])
        wait(message)

        // On a call, with a screen being shared: there's always a way out of
        // full screen, and the bar for the call leaves the chat's buttons be.
        tapTop(app.buttons["Call"])
        wait(app.buttons["Full Screen"])
        shot("3-shared-screen")
        // Fingers land beside the little arrows, so all around them counts.
        tapBeside(app.buttons["Full Screen"], dx: -14, dy: 0)
        let exit = app.buttons["Exit Full Screen"]
        wait(exit)
        sleep(5)
        shot("3-full-screen")
        XCTAssert(exit.isHittable, "the way out stays")
        press(exit, until: app.buttons["Full Screen"])
        press(app.buttons["Full Screen"], until: exit)
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.25))
            .press(forDuration: 0.05, thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.85)))
        wait(app.buttons["Full Screen"])
        // Turning the app round and back froze it now and then.
        for _ in 1...4 {
            press(app.buttons["Full Screen"], until: exit)
            sleep(1)
            press(exit, until: app.buttons["Full Screen"])
        }
        // Deafened, you hear nobody and are muted; undeafened, the microphone is as it was.
        let talking = app.buttons["Mute"].exists
        app.buttons["Deafen"].tap()
        wait(app.buttons["Undeafen"], 10)
        wait(app.buttons["Unmute"], 10)
        shot("3-deafened")
        app.buttons["Undeafen"].tap()
        wait(app.buttons["Deafen"], 10)
        wait(app.buttons[talking ? "Mute" : "Unmute"], 10)
        tapBeside(app.buttons["Back to Chat"], dx: 0, dy: 16)
        let bar = app.buttons["Return to Call"]
        wait(bar)
        sleep(1)
        shot("3-call-bar")
        let header = head.buttons["Video Call"]
        XCTAssert(header.isHittable, "the bar isn't over the chat's buttons")
        XCTAssertGreaterThanOrEqual(header.frame.minY, bar.frame.maxY - 1)
        // Leaving from the bar; then just the two of you.
        app.buttons["Leave"].tap()
        XCTAssert(bar.waitForNonExistence(timeout: 10), "the bar goes with the call")
        header.tap()
        wait(app.buttons["Back to Chat"])
        XCTAssertFalse(app.buttons["Full Screen"].exists, "nobody shares a screen")
        sleep(1)
        shot("3-call-of-two")
        leaveVideoCall()
        wait(message)

        // The account is still there after a restart.
        draftStays()
        scrollThroughPictures()
        sendPhotos()
        openAtTheBottomOfALongMessage()
        voiceKeepsPlaying()
        olderMessagesLoad()
        gifMoves()
        opensWhereYouLeftOff()
        app.terminate()
        app.launch()
        wait(app.staticTexts["bob"])
        findThings()
        app.terminate()
        app.launch()
        wait(app.staticTexts["bob"])
        shot("4-list")
        group()
        pinAndMute()
        linkLaptop()
        app.buttons["Remove Laptop"].tap()
        wait(app.buttons["Remove Device"], 10)
        shot("11-removing")
        app.buttons["Remove Device"].firstMatch.tap()
        XCTAssert(app.buttons["Remove Laptop"].waitForNonExistence(timeout: 20), "it's gone from the list")
        shot("11-one-device")
        settings("You")
        shot("6-you")
        let recovery = app.buttons["Set Up Recovery Key"]
        for _ in 1...4 where !recovery.isHittable {
            app.swipeUp(velocity: .slow)
            sleep(1)
        }
        wait(recovery)
        recovery.tap()
        wait(app.buttons["I've Saved It"])
        // It stays until it's been saved.
        sleep(3)
        XCTAssert(app.buttons["I've Saved It"].isHittable)
        shot("5-recovery-key")
        app.buttons["I've Saved It"].tap()
        wait(app.buttons["Make a New Recovery Key"])
        shot("6-account")

        settings("Notifications")
        wait(app.switches.firstMatch, 10)
        shot("6-notifications")
        app.descendants(matching: .any).matching(NSPredicate(format: "label BEGINSWITH 'Name Only'")).firstMatch.tap()
        settings("Look")
        wait(app.switches.firstMatch, 10)
        shot("6-look")
        settings("You")
        app.buttons["Blocked People"].tap()
        wait(app.staticTexts["Nobody's Blocked"], 10)
        shot("6-blocked")
        tapTop(page("Blocked People").buttons["Back"])
        wait(app.buttons["Blocked People"], 10)
        let credits = app.buttons["Credits"]
        for _ in 1...4 where !credits.isHittable { app.swipeUp(velocity: .slow) }
        credits.tap()
        wait(app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'SIL Open Font License'")).firstMatch, 10)
        shot("6-credits")
        swipeBack(page("Credits"))
        wait(credits, 10)

        deleteAccount("alice")
    }

    /// From your page in the settings. It starts over.
    private func deleteAccount(_ name: String) {
        let delete = app.buttons["Delete Account"]
        for _ in 1...4 where !delete.isHittable { app.swipeUp(velocity: .slow) }
        delete.tap()
        let confirm = app.textFields["Your Username"]
        wait(confirm)
        confirm.tap()
        confirm.type(name)
        shot("7-delete")
        app.buttons["Delete Account"].tap()
        wait(app.buttons["Create an Account"])
    }
}
