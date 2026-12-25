import SwiftUI
import UniformTypeIdentifiers

/// The message being written. The text view holds the text itself: with
/// SwiftUI's own field, a pending autocorrection could put a message back in
/// the box just after it was sent.
@MainActor @Observable
final class Writing {
    /// Nothing but spaces so far.
    fileprivate(set) var blank = true
    fileprivate(set) var empty = true
    /// The start of an @name being typed, without its @.
    fileprivate(set) var mention: String?
    @ObservationIgnored fileprivate lazy var view = GrowingTextView()
    /// Put there, and not written in since.
    @ObservationIgnored private var restored = false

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
        restored = !text.isEmpty
        cursorToEnd()
        changed()
    }

    private func cursorToEnd() {
        view.selectedRange = NSRange(location: ((view.text ?? "") as NSString).length, length: 0)
    }

    /// The box was tapped. To go on writing after what was put there, not
    /// before: the tap itself places the cursor too, a moment later.
    fileprivate func began() {
        guard restored else { return }
        restored = false
        let before = text
        cursorToEnd()
        Task {
            for wait in [50, 200] {
                try? await Task.sleep(for: .milliseconds(wait))
                guard text == before, view.selectedRange.length == 0 else { return }
                cursorToEnd()
            }
        }
    }

    func focus() { view.becomeFirstResponder() }

    /// The whole name in place of its start.
    func finishMention(_ username: String) {
        guard let mention else { return }
        let end = view.selectedRange.location
        // Letters, digits, dots and underscores: one unit each.
        guard let from = view.position(from: view.beginningOfDocument, offset: end - mention.count),
              let to = view.position(from: view.beginningOfDocument, offset: end),
              let range = view.textRange(from: from, to: to) else { return }
        view.replace(range, withText: username + " ")
        changed()
    }

    fileprivate func look() {
        let mention = mentionNow()
        if self.mention != mention { self.mention = mention }
    }

    private func mentionNow() -> String? {
        let whole = text
        guard view.selectedRange.length == 0,
              let range = Range(NSRange(location: 0, length: view.selectedRange.location), in: whole) else { return nil }
        let typed = whole[range]
        guard let at = typed.lastIndex(of: "@"),
              at == typed.startIndex || typed[typed.index(before: at)].isWhitespace else { return nil }
        let name = typed[typed.index(after: at)...]
        guard name.allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "_" || $0 == ".") }) else { return nil }
        return name.lowercased()
    }

    fileprivate func changed() {
        look()
        let text = view.text ?? ""
        if empty != text.isEmpty { empty = text.isEmpty }
        let blank = text.allSatisfy(\.isWhitespace)
        if self.blank != blank { self.blank = blank }
        view.invalidateIntrinsicContentSize()
    }
}

/// Unsent messages, per chat: they're still there when you come back, even
/// after the app was closed. They're in the encrypted database.
@MainActor
enum Drafts {
    private static var all: [String: Draft] = [:]
    private static var client: TetherClient?
    /// Changed since they were last written down, and when that will be.
    private static var changed: [String: Draft] = [:]
    private static var saving: Task<Void, Never>?
    private static let writer = DispatchQueue(label: "drafts")
    /// Where they were until 0.2.48: the app's settings, unencrypted.
    private static let before = "drafts"

    /// This account's, or nobody's.
    static func open(_ client: TetherClient?) {
        self.client = client
        (all, changed) = ([:], [:])
        for draft in (try? client?.drafts()) ?? [] { all[draft.conversationId] = draft }
        guard let texts = UserDefaults.standard.dictionary(forKey: before) as? [String: String] else { return }
        if client != nil {
            for (conversation, text) in texts where all[conversation] == nil { keep(text, in: conversation) }
            save()
        }
        UserDefaults.standard.removeObject(forKey: before)
    }

    static subscript(conversation: String) -> String { all[conversation]?.text ?? "" }

    /// The message a draft answers.
    static func answered(in conversation: String) -> String? { all[conversation]?.replyTo }

    static func keep(_ text: String, answering reply: String? = nil, in conversation: String) {
        let empty = reply == nil && text.allSatisfy(\.isWhitespace)
        let draft = Draft(conversationId: conversation, text: empty ? "" : text, replyTo: reply)
        guard all[conversation] != (empty ? nil : draft) else { return }
        all[conversation] = empty ? nil : draft
        changed[conversation] = draft
        saving?.cancel()
        saving = Task {
            try? await Task.sleep(for: .milliseconds(500))
            if !Task.isCancelled { save() }
        }
    }

    /// Write them down now: the chat is left, or the app.
    static func save() {
        saving?.cancel()
        guard let client, !changed.isEmpty else { return }
        let drafts = Array(changed.values)
        changed = [:]
        writer.async { for draft in drafts { try? client.keepDraft(draft: draft) } }
    }
}

/// Where a message is written: grows up to six lines, then scrolls.
struct MessageField: UIViewRepresentable {
    let draft: Writing
    let onEdit: () -> Void
    /// Up arrow on a keyboard while the box is empty.
    var onUp: () -> Void = {}
    /// Return on a keyboard. (The one on the screen starts a new line.)
    var onReturn: () -> Void = {}
    /// Escape, while there's something to call off.
    var onEscape: (() -> Void)?
    /// Pictures pasted in, to be read.
    var onPasted: ([@Sendable () throws -> Outgoing]) -> Void = { _ in }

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
        view.onReturn = onReturn
        view.onEscape = onEscape
        view.onPasted = onPasted
        view.isEditable = context.environment.isEnabled
    }

    func sizeThatFits(_ proposal: ProposedViewSize, uiView: GrowingTextView, context: Context) -> CGSize? {
        guard let width = proposal.width, width.isFinite, width > 0 else { return nil }
        return CGSize(width: width, height: uiView.height(for: width))
    }

    @MainActor
    final class Coordinator: NSObject, UITextViewDelegate {
        var draft: Writing?
        var onEdit: () -> Void = {}

        func textViewDidBeginEditing(_ view: UITextView) { draft?.began() }

        func textViewDidChange(_ view: UITextView) {
            draft?.changed()
            onEdit()
        }

        func textViewDidChangeSelection(_ view: UITextView) { draft?.look() }
    }
}

final class GrowingTextView: UITextView {
    var onUp: () -> Void = {}
    var onReturn: () -> Void = {}
    var onEscape: (() -> Void)?
    var onPasted: ([@Sendable () throws -> Outgoing]) -> Void = { _ in }

    override func canPerformAction(_ action: Selector, withSender sender: Any?) -> Bool {
        if action == #selector(paste(_:)), UIPasteboard.general.hasImages { return isEditable }
        return super.canPerformAction(action, withSender: sender)
    }

    override func paste(_ sender: Any?) {
        let copied = UIPasteboard.general
        // Copied from a web page, a picture often comes with words: those then.
        if copied.hasImages, !copied.hasStrings, let pictures = copied.images {
            if let gif = copied.data(forPasteboardType: UTType.gif.identifier), moves(gif) {
                onPasted([{ try Outgoing(gif: gif) }])
            } else {
                onPasted(pictures.map { picture in { try Outgoing(photo: picture) } })
            }
        } else {
            super.paste(sender)
        }
    }

    /// Only a keyboard's own keys come here, not those on the screen. With
    /// Shift, Return starts a new line as ever. (As key commands, Return and
    /// Escape would do nothing at all.)
    private var tryCommands: Bool { UserDefaults.standard.bool(forKey: "tryCommands") }

    override var keyCommands: [UIKeyCommand]? {
        guard tryCommands, markedTextRange == nil else { return super.keyCommands }
        var mine = [UIKeyCommand(title: "Send", action: #selector(returned), input: "\r")]
        if onEscape != nil { mine.append(UIKeyCommand(title: "Cancel", action: #selector(escaped), input: UIKeyCommand.inputEscape)) }
        for command in mine { command.wantsPriorityOverSystemBehavior = true }
        return mine + (super.keyCommands ?? [])
    }

    @objc private func returned() { NSLog("TRY command return"); onReturn() }

    @objc private func escaped() { NSLog("TRY command escape"); onEscape?() }

    override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        NSLog("TRY press %@ marked %d", "\(presses.map { "\($0.key?.keyCode.rawValue ?? -1) \($0.key?.modifierFlags.rawValue ?? -1)" })", markedTextRange == nil ? 0 : 1)
        if tryCommands, presses.first?.key?.keyCode != .keyboardUpArrow { return super.pressesBegan(presses, with: event) }
        let held: UIKeyModifierFlags = [.shift, .control, .alternate, .command]
        // While writing Japanese, say, they choose among the suggestions.
        if let key = presses.first?.key, markedTextRange == nil, key.modifierFlags.isDisjoint(with: held) {
            switch key.keyCode {
            case .keyboardReturnOrEnter, .keypadEnter: return onReturn()
            case .keyboardUpArrow where (text ?? "").isEmpty: return onUp()
            case .keyboardEscape: if let onEscape { return onEscape() }
            default: break
            }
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
