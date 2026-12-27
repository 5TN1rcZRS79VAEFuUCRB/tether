import XCTest

extension XCUIElement {
    /// Types it and waits until all of it is there. A busy Mac is behind with
    /// the keys that were pressed, and what they switch on is still off then.
    func type(_ text: String) {
        typeText(text)
        let until = Date.now + 20
        // The iPhone makes a nicer apostrophe of it.
        while !(value as? String ?? "").replacingOccurrences(of: "’", with: "'").hasSuffix(text), Date.now < until { usleep(200_000) }
        usleep(200_000)
    }
}
