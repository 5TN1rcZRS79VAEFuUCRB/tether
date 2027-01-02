import SwiftUI

/// The keyboard takes down with it what's at the bottom of the page, but only if nothing else changes at that moment: then all
/// of that would be down there at once. So whatever is to change waits until this is done.
@MainActor
func closeKeyboard(_ focused: FocusState<Bool>.Binding) async {
    guard focused.wrappedValue else { return }
    focused.wrappedValue = false
    try? await Task.sleep(for: .milliseconds(50))
}

/// Whoever has the keyboard. If they went with it, it would be gone at once: this way it can be seen going.
@MainActor
func closeKeyboard() {
    UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
}

/// A line to type into, on a page that does something with it. SwiftUI's own one lets go of the keyboard at every return: on
/// the way to the next line that would go down and come up again, and while the page is at work it would be gone, only to be
/// called back if that went wrong. This one keeps it until the page goes, or whoever has the focus gives it up.
struct EntryLine: UIViewRepresentable {
    let title: String
    @Binding var text: String
    /// Whether what's typed goes in here. Not every iOS has SwiftUI's own way to say so reach a line of UIKit's.
    @Binding var focused: Bool
    /// What stands there as long as there's nothing in it, if not the title.
    var sample: String?
    var font = UIFont.look(16)
    var keyboard = UIKeyboardType.asciiCapable
    var capitals = UITextAutocapitalizationType.none
    /// It's words: iOS may make suggestions.
    var words = false
    /// Nobody else is to read it. SwiftUI would take another line for that: the keyboard closes, and iOS asks to save a password.
    var dots = false
    /// What iOS may have saved for it. Having to guess, it takes its bar for that off the keyboard and puts it back on the way from
    /// one line to the next.
    var kind: UITextContentType?
    var key = UIReturnKeyType.go
    let onDone: () -> Void

    func makeCoordinator() -> Told { Told(self) }

    func makeUIView(context: Context) -> Line {
        let line = Line()
        line.delegate = context.coordinator
        line.addTarget(context.coordinator, action: #selector(Told.changed), for: .editingChanged)
        (line.font, line.adjustsFontForContentSizeCategory, line.textColor) = (font, true, Tone.ink.ui)
        line.autocapitalizationType = capitals
        if !words {
            (line.autocorrectionType, line.spellCheckingType, line.smartQuotesType, line.smartDashesType) = (.no, .no, .no, .no)
        }
        (line.keyboardType, line.isSecureTextEntry, line.textContentType, line.returnKeyType) = (keyboard, dots, kind, key)
        return line
    }

    func updateUIView(_ line: Line, context: Context) {
        context.coordinator.entry = self
        if line.text != text { line.text = text }
        if line.isSecureTextEntry != dots { line.isSecureTextEntry = dots }
        (line.placeholder, line.accessibilityLabel) = (sample ?? title, title)
        if line.returnKeyType != key {
            line.returnKeyType = key
            if line.isFirstResponder { line.reloadInputViews() }
        }
        line.sent = context.environment.atWork
        line.waits = focused && line.window == nil
        if focused, !line.waits, !line.isFirstResponder { _ = line.becomeFirstResponder() }
        // By then it may be another line's turn. That one takes the keyboard over where it is.
        if !focused, line.isFirstResponder { DispatchQueue.main.async { if !focused { _ = line.resignFirstResponder() } } }
    }

    /// A finger finds all of its height.
    func sizeThatFits(_ room: ProposedViewSize, uiView line: Line, context: Context) -> CGSize? {
        CGSize(width: room.width ?? line.intrinsicContentSize.width, height: max(line.intrinsicContentSize.height, 44))
    }

    final class Told: NSObject, UITextFieldDelegate {
        var entry: EntryLine

        init(_ entry: EntryLine) { self.entry = entry }

        @objc func changed(_ line: UITextField) {
            let now = line.text ?? ""
            if entry.text != now { entry.text = now }
        }

        func textFieldDidBeginEditing(_ line: UITextField) { if !entry.focused { entry.focused = true } }

        func textFieldDidEndEditing(_ line: UITextField) { if entry.focused { entry.focused = false } }

        func textFieldShouldReturn(_ line: UITextField) -> Bool {
            entry.onDone()
            return false
        }
    }

    /// One with dots starts anew with the first letter that's typed after it has become one, or after the keyboard is back.
    /// What's in there counts as typed just now instead, so that it goes on.
    final class Line: UITextField {
        /// To type into as soon as it's on the display.
        var waits = false
        /// The page is at work with it.
        var sent = false
        private static weak var holder: Line?
        override var isSecureTextEntry: Bool { didSet { if isFirstResponder { goOn() } } }

        /// Going back without having used it, nobody is to be asked whether to save it.
        override func willMove(toWindow window: UIWindow?) {
            super.willMove(toWindow: window)
            if window == nil, textContentType == .password, !sent { text = "" }
        }

        override func didMoveToWindow() {
            super.didMoveToWindow()
            if window != nil, waits { _ = becomeFirstResponder() }
        }

        override func becomeFirstResponder() -> Bool {
            if Self.holder != nil, Self.holder !== self { Handover.now.go() }
            let can = super.becomeFirstResponder()
            if can {
                Self.holder = self
                goOn()
            }
            return can
        }

        override func resignFirstResponder() -> Bool {
            let can = super.resignFirstResponder()
            if can, Self.holder === self { Self.holder = nil }
            return can
        }

        /// On the way back, the keyboard slides off with its page, as a picture. There's none to be had of one for dots, so that
        /// one goes down instead: it would be gone at once.
        static func leave() { UIApplication.shared.sendAction(#selector(left), to: nil, from: nil, for: nil) }

        @objc private func left() { if isSecureTextEntry { _ = resignFirstResponder() } }

        private func goOn() {
            guard isSecureTextEntry, let typed = text, !typed.isEmpty else { return }
            text = ""
            insertText(typed)
        }
    }
}

/// The keyboard going over from one line to another. It can get lower or higher by that, at once: for words there's a bar above
/// it, and for a username there's none. What stands on it is to glide there.
@MainActor @Observable
final class Handover {
    static let now = Handover()
    private(set) var going = false
    @ObservationIgnored private var done: Task<Void, Never>?

    fileprivate func go() {
        going = true
        done?.cancel()
        done = Task {
            try? await Task.sleep(for: .milliseconds(300))
            if !Task.isCancelled { going = false }
        }
    }
}

extension Binding {
    /// Whether it's this one, among those there are.
    func at<Place: Equatable>(_ place: Place) -> Binding<Bool> where Value == Place? {
        Binding<Bool> { wrappedValue == place } set: { on in
            if on { wrappedValue = place } else if wrappedValue == place { wrappedValue = nil }
        }
    }
}
