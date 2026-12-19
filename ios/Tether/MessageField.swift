import SwiftUI

/// The message being written. The text view holds the text itself: with
/// SwiftUI's own field, a pending autocorrection could put a message back in
/// the box just after it was sent.
@MainActor @Observable
final class Draft {
    /// Nothing but spaces so far.
    fileprivate(set) var blank = true
    fileprivate(set) var empty = true
    @ObservationIgnored fileprivate lazy var view = GrowingTextView()

    var text: String { view.text ?? "" }

    /// What's written, with any pending correction applied, leaving the box empty.
    func take() -> String {
        // Says the cursor moved, which makes the keyboard finish the word.
        view.inputDelegate?.selectionWillChange(view)
        view.inputDelegate?.selectionDidChange(view)
        view.unmarkText()
        let text = view.text ?? ""
        put("")
        return text
    }

    func put(_ text: String) {
        view.text = text
        changed()
    }

    func focus() { view.becomeFirstResponder() }

    fileprivate func changed() {
        let text = view.text ?? ""
        if empty != text.isEmpty { empty = text.isEmpty }
        let blank = text.allSatisfy(\.isWhitespace)
        if self.blank != blank { self.blank = blank }
        view.invalidateIntrinsicContentSize()
    }
}

/// Unsent messages, per chat: they're still there when you come back, even
/// after the app was closed.
@MainActor
enum Drafts {
    private static let key = "drafts"
    private static var all = UserDefaults.standard.dictionary(forKey: key) as? [String: String] ?? [:]

    static subscript(conversation: String) -> String {
        get { all[conversation] ?? "" }
        set {
            guard all[conversation, default: ""] != newValue else { return }
            all[conversation] = newValue.isEmpty ? nil : newValue
            UserDefaults.standard.set(all, forKey: key)
        }
    }
}

/// Where a message is written: grows up to six lines, then scrolls.
struct MessageField: UIViewRepresentable {
    let draft: Draft
    let onEdit: () -> Void
    /// Up arrow on a keyboard while the box is empty.
    var onUp: () -> Void = {}

    func makeCoordinator() -> Coordinator { Coordinator() }

    func makeUIView(context: Context) -> GrowingTextView {
        let view = draft.view
        view.delegate = context.coordinator
        return view
    }

    func updateUIView(_ view: GrowingTextView, context: Context) {
        context.coordinator.draft = draft
        context.coordinator.onEdit = onEdit
        view.onUp = onUp
        view.isEditable = context.environment.isEnabled
    }

    func sizeThatFits(_ proposal: ProposedViewSize, uiView: GrowingTextView, context: Context) -> CGSize? {
        guard let width = proposal.width, width.isFinite, width > 0 else { return nil }
        return CGSize(width: width, height: uiView.height(for: width))
    }

    @MainActor
    final class Coordinator: NSObject, UITextViewDelegate {
        var draft: Draft?
        var onEdit: () -> Void = {}

        func textViewDidChange(_ view: UITextView) {
            draft?.changed()
            onEdit()
        }
    }
}

final class GrowingTextView: UITextView {
    var onUp: () -> Void = {}

    override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        let plain: UIKeyModifierFlags = [.shift, .control, .alternate, .command]
        if let key = presses.first?.key, key.keyCode == .keyboardUpArrow,
           key.modifierFlags.intersection(plain).isEmpty, (text ?? "").isEmpty {
            onUp()
            return
        }
        super.pressesBegan(presses, with: event)
    }

    init() {
        super.init(frame: .zero, textContainer: nil)
        font = .preferredFont(forTextStyle: .body)
        adjustsFontForContentSizeCategory = true
        backgroundColor = .clear
        textContainerInset = UIEdgeInsets(top: 8, left: 7, bottom: 8, right: 7)
        accessibilityLabel = "Message"
        accessibilityIdentifier = "message"
        setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    func height(for width: CGFloat) -> CGFloat {
        let line = font?.lineHeight ?? 20
        let most = (line * 6 + textContainerInset.top + textContainerInset.bottom).rounded(.up)
        return min(sizeThatFits(CGSize(width: width, height: .greatestFiniteMagnitude)).height.rounded(.up), most)
    }
}
