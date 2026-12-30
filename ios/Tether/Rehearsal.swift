import SwiftUI

/// The first chat would open late: what Swift and SwiftUI look up only once takes longer than all the rest of it. So
/// that's done ahead, while nobody waits.
enum Rehearsal {
    /// What any text is made of, away from the main thread.
    static func begin() {
        Task.detached(priority: .utility) {
            let text = AttributedString("a")
            _ = NSAttributedString(text)
            _ = try? NSAttributedString(text, including: \.swiftUI)
            _ = try? NSAttributedString(text, including: \.uiKit)
        }
    }
}
