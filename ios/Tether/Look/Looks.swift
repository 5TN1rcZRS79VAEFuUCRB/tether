import SwiftUI

/// What can be chosen about how Tether looks. It's kept on this device.
enum Looks {
    static let line = "line"
    static let moves = "movement"
}

private struct StrungKey: EnvironmentKey {
    static let defaultValue = true
}

private struct StillKey: EnvironmentKey {
    static let defaultValue = false
}

extension EnvironmentValues {
    /// The line runs through chats.
    var strung: Bool {
        get { self[StrungKey.self] }
        set { self[StrungKey.self] = newValue }
    }

    /// Nothing moves by itself: chosen here, or with Reduce Motion in the phone's settings.
    var still: Bool {
        get { self[StillKey.self] }
        set { self[StillKey.self] = newValue }
    }
}

/// Around everything there is.
struct AsChosen: ViewModifier {
    @AppStorage(Looks.line) private var line = true
    @AppStorage(Looks.moves) private var moves = true
    @Environment(\.accessibilityReduceMotion) private var calm

    func body(content: Content) -> some View {
        content.environment(\.strung, line).environment(\.still, calm || !moves)
    }
}
