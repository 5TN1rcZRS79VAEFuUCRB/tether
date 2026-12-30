import XCTest

extension XCUIElement {
    /// Types it and waits until all of it is there. A busy Mac is behind with
    /// the keys that were pressed, and what they switch on is still off then.
    func type(_ text: String) {
        takeKeyboard()
        typeText(text)
        let until = Date.now + 20
        // The iPhone makes a nicer apostrophe of it.
        while !(value as? String ?? "").replacingOccurrences(of: "’", with: "'").hasSuffix(text), Date.now < until { usleep(200_000) }
        usleep(200_000)
    }

    /// Tapped just before, it's what the keyboard writes in. Such a tap can get lost on a busy Mac, so then it's tapped
    /// once more: typing without the keyboard would be the end of the test.
    private func takeKeyboard() {
        let mine = "hasKeyboardFocus"
        guard responds(to: Selector((mine))) else { return }
        for _ in 0..<4 {
            for _ in 0..<15 {
                if value(forKey: mine) as? Bool == true { return }
                usleep(200_000)
            }
            tap()
        }
    }
}
