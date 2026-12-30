import SwiftUI
import UniformTypeIdentifiers

extension Animation {
    /// Where you write gets higher or lower.
    static let box = Animation.smooth(duration: 0.2)
}

/// The message being written. The text view holds the text itself: with
/// SwiftUI's own field, a pending autocorrection could put a message back in
/// the box just after it was sent.
@MainActor @Observable
final class Writing {
    /// Nothing but spaces so far.
    fileprivate(set) var blank = true
    fileprivate(set) var empty = true
    /// It's empty as what was there is on its way to the chat.
    private(set) var gone = false
    /// The box was tapped, and the keyboard is up for it.
    fileprivate(set) var writing = false
    /// The start of an @name being typed, without its @.
    fileprivate(set) var mention: String?
    /// Every time the box has to get higher or lower for what's written, this is another.
    private(set) var turn = 0
    /// What a message said until now that's changed where it is. None for a new one.
    @ObservationIgnored private let sent: String?
    @ObservationIgnored fileprivate lazy var view = GrowingTextView(changing: sent)
    /// Put there, and not written in since.
    @ObservationIgnored private var restored = false

    init(changing sent: String? = nil) { self.sent = sent }

    var text: String { view.written }

    /// What's written, with any pending correction applied.
    func finish() -> String {
        // Says the cursor moved, which makes the keyboard finish the word.
        view.inputDelegate?.selectionWillChange(view)
        view.inputDelegate?.selectionDidChange(view)
        view.unmarkText()
        return text
    }

    /// The same, leaving the box empty.
    func take() -> String {
        let text = finish()
        gone = true
        view.leave()
        changed()
        return text
    }

    func put(_ text: String, eased: Bool = false) {
        view.put(text)
        restored = !text.isEmpty
        cursorToEnd()
        changed(eased: eased)
    }

    private func cursorToEnd() {
        view.selectedRange = NSRange(location: ((view.text ?? "") as NSString).length, length: 0)
    }

    /// Where what's written sets out from. `plain`: with nothing in it that looks different in the chat.
    func start(plain: Bool, large: UIFont?) -> Hops.Start { view.start(plain: plain, large: large) }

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

    /// The words aren't shown any more, whatever becomes of what's around them.
    func vanish() { view.alpha = 0 }

    /// At once, or as soon as the box is there.
    func focus() {
        if view.window == nil { view.wanted = true } else { view.becomeFirstResponder() }
    }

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

    fileprivate func changed(eased: Bool = true) {
        look()
        let text = text
        let (empty, blank, turns) = (text.isEmpty, text.allSatisfy(\.isWhitespace), view.turns())
        // Nothing around the box has to know of every letter.
        guard empty != self.empty || blank != self.blank || turns else { return }
        withAnimation(eased ? .box : nil) {
            if empty != self.empty { self.empty = empty }
            if !empty, gone { gone = false }
            if blank != self.blank { self.blank = blank }
            if turns { turn += 1 }
        }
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

    /// The chat became part of that one.
    static func move(from conversation: String, to kept: String) {
        guard let draft = all.removeValue(forKey: conversation) else { return }
        changed[conversation] = nil
        keep(draft.text, answering: draft.replyTo, in: kept)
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

extension UIResponder {
    private static weak var found: UIResponder?

    /// What the keyboard writes in.
    static var first: UIResponder? {
        found = nil
        UIApplication.shared.sendAction(#selector(isFirst), to: nil, from: nil, for: nil)
        return found
    }

    @objc private func isFirst() { UIResponder.found = self }
}

/// Where a message is written, or changed: gets higher up to some lines, then scrolls.
struct MessageField: UIViewRepresentable {
    let draft: Writing
    /// The draft's own: when it's another, the box asks for its height anew.
    let turn: Int
    let onEdit: () -> Void
    /// Up arrow on a keyboard while the box is empty.
    var onUp: () -> Void = {}
    /// Return on a keyboard. (The one on the screen starts a new line.)
    var onReturn: () -> Void = {}
    /// Escape, while there's something to call off.
    var onEscape: (() -> Void)?
    /// Pictures pasted in, to be read, or a very long text.
    var onPasted: (([@Sendable () throws -> Outgoing]) -> Void)?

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

        func textViewDidBeginEditing(_ view: UITextView) {
            draft?.writing = true
            draft?.began()
        }

        func textViewDidEndEditing(_ view: UITextView) { draft?.writing = false }

        /// What's too long for a message goes as a file, wherever it's pasted
        /// from, and one that's dropped here too.
        func textView(_ view: UITextView, shouldChangeTextIn range: NSRange, replacementText pasted: String) -> Bool {
            guard let onPasted = (view as? GrowingTextView)?.onPasted, pasted.utf16.count > 1 else { return true }
            let text = view.text as NSString
            let replaced = NSIntersectionRange(range, NSRange(location: 0, length: text.length))
            let there = text.replacingCharacters(in: replaced, with: "")
            guard pastedAsFile(there: there, pasted: pasted) else { return true }
            onPasted([{ try Outgoing(text: pasted) }])
            if replaced.length > 0, let selected = view.selectedTextRange { view.replace(selected, withText: "") }
            return false
        }

        func textViewDidChange(_ view: UITextView) {
            draft?.changed()
            onEdit()
        }

        func textViewDidChangeSelection(_ view: UITextView) { draft?.look() }
    }
}

final class GrowingTextView: UITextView {
    /// How high it is for a width and a size of letters.
    private var known: (wide: CGFloat, line: CGFloat, high: CGFloat)?
    /// How high it was to be last, and for which width.
    private var given: (wide: CGFloat, high: CGFloat) = (0, 0)
    /// All that's written shows, or will once the box is high enough. It stays where it is until then, rather than being
    /// scrolled to the cursor and back.
    private var fits = true
    /// How many lines are the most it shows at once,
    private let lines: CGFloat
    /// and what's between two of them.
    private let apart: CGFloat
    /// It still has to go to the end of what there is to change.
    private var starts = false
    /// What's been sent, as long as it's still in here.
    private var left: String?
    /// To be written in as soon as it's there.
    fileprivate var wanted = false

    var onUp: () -> Void = {}
    var onReturn: () -> Void = {}
    var onEscape: (() -> Void)?
    var onPasted: (([@Sendable () throws -> Outgoing]) -> Void)?

    /// Only a keyboard's own keys come here, not those on the screen. With
    /// Shift, Return starts a new line as ever.
    override var keyCommands: [UIKeyCommand]? {
        // While writing Japanese, say, they choose among the suggestions.
        guard markedTextRange == nil else { return super.keyCommands }
        var mine = [UIKeyCommand(title: "Send", action: #selector(returned), input: "\r")]
        if onEscape != nil { mine.append(UIKeyCommand(title: "Cancel", action: #selector(escaped), input: UIKeyCommand.inputEscape)) }
        for command in mine { command.wantsPriorityOverSystemBehavior = true }
        return mine + (super.keyCommands ?? [])
    }

    @objc private func returned() { onReturn() }

    @objc private func escaped() { onEscape?() }

    override func canPerformAction(_ action: Selector, withSender sender: Any?) -> Bool {
        if action == #selector(paste(_:)), onPasted != nil, UIPasteboard.general.hasImages { return isEditable }
        return super.canPerformAction(action, withSender: sender)
    }

    override func paste(_ sender: Any?) {
        let copied = UIPasteboard.general
        // Copied from a web page, a picture often comes with words: those then.
        if let onPasted, copied.hasImages, !copied.hasStrings, let pictures = copied.images {
            if let gif = copied.data(forPasteboardType: UTType.gif.identifier), moves(gif) {
                onPasted([{ try Outgoing(gif: gif) }])
            } else {
                onPasted(pictures.map { picture in { try Outgoing(photo: picture) } })
            }
        } else {
            super.paste(sender)
        }
    }

    override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        let plain: UIKeyModifierFlags = [.shift, .control, .alternate, .command]
        if let key = presses.first?.key, key.keyCode == .keyboardUpArrow,
           key.modifierFlags.intersection(plain).isEmpty, (text ?? "").isEmpty {
            onUp()
            return
        }
        super.pressesBegan(presses, with: event)
    }

    /// To change a message that's been sent, the lines are as far apart as they are in the chat.
    init(changing sent: String?) {
        (lines, apart) = sent == nil ? (6, 0) : (10, 3.5)
        super.init(frame: .zero, textContainer: nil)
        font = .look(16)
        textColor = Tone.ink.ui
        adjustsFontForContentSizeCategory = true
        backgroundColor = .clear
        textContainerInset = UIEdgeInsets(top: 9, left: 0, bottom: 9, right: 0)
        textContainer.lineFragmentPadding = 4
        accessibilityLabel = sent == nil ? "Message" : "Edit Message"
        accessibilityIdentifier = sent == nil ? "message" : "edit message"
        setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        guard let sent else { return }
        let style = NSMutableParagraphStyle()
        style.lineSpacing = apart
        typingAttributes = [.font: UIFont.look(16), .foregroundColor: Tone.ink.ui, .paragraphStyle: style]
        attributedText = NSAttributedString(string: sent, attributes: typingAttributes)
        selectedRange = NSRange(location: (sent as NSString).length, length: 0)
        starts = true
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    func height(for width: CGFloat) -> CGFloat {
        let line = font?.lineHeight ?? 20
        if let known, known.wide == width, known.line == line { return known.high }
        let most = ((line + apart) * lines + textContainerInset.top + textContainerInset.bottom).rounded(.up)
        let all = left == nil
            ? sizeThatFits(CGSize(width: width, height: .greatestFiniteMagnitude)).height.rounded(.up)
            : (line + textContainerInset.top + textContainerInset.bottom).rounded(.up)
        fits = all <= most
        known = (width, line, min(all, most))
        return min(all, most)
    }

    /// What's in here, but for what's been sent.
    var written: String {
        let all = text ?? ""
        guard let left else { return all }
        return all.hasPrefix(left) ? String(all.dropFirst(left.count)) : ""
    }

    /// Nothing that's in here shows any more. It's really taken out a moment later: the keyboard then gets ready for the
    /// next message, and everything else waits for that, just as this one sets out for the chat.
    func leave() {
        left = text
        alpha = 0
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.04) { [weak self] in
            guard let self, left != nil else { return }
            put(written)
            _ = turns()
        }
    }

    func put(_ words: String) {
        text = words
        left = nil
        alpha = 1
    }

    /// Where what's in here sets out from.
    func start(plain: Bool, large: UIFont?) -> Hops.Start {
        var corner = CGPoint(x: textContainerInset.left + textContainer.lineFragmentPadding, y: textContainerInset.top)
        let shown = bounds.inset(by: textContainerInset)
        var scale: CGFloat = 1
        if let font, let large {
            // Small emoji are larger than their font says.
            func wide(_ font: UIFont) -> CGFloat { (text as NSString).size(withAttributes: [.font: font]).width }
            scale = wide(font) / max(1, wide(large))
            corner.y = shown.midY
        }
        var start = Hops.Start(at: convert(corner, to: nil), middle: large != nil, scale: scale)
        if !fits { start.room = convert(shown, to: nil) }
        start.before = snapshotView(afterScreenUpdates: false).map { ($0, convert(bounds.origin, to: nil)) }
        // Lines aren't as far apart here as they are there, and may break elsewhere.
        start.same = plain && shown.height < 1.5 * (font?.lineHeight ?? 20)
        return start
    }

    /// Something else is written now: whether that needs another height.
    func turns() -> Bool {
        known = nil
        let high = height(for: bounds.width)
        defer { given = (bounds.width, high) }
        return high != given.high
    }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        guard wanted, window != nil else { return }
        wanted = false
        becomeFirstResponder()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        if bounds.width != given.wide { given = (bounds.width, height(for: bounds.width)) }
        guard starts, bounds.width > 0, bounds.height > 0 else { return }
        starts = false
        guard !fits else { return }
        // How high lines are that haven't been shown yet is only guessed, so the cursor would be somewhere else. And the
        // keyboard may be coming: that isn't to let all of them run past.
        UIView.performWithoutAnimation {
            if let all = textLayoutManager { all.ensureLayout(for: all.documentRange) }
            scrollRangeToVisible(selectedRange)
        }
    }

    override var contentOffset: CGPoint {
        get { super.contentOffset }
        set { super.contentOffset = held(newValue) }
    }

    override func setContentOffset(_ offset: CGPoint, animated: Bool) { super.setContentOffset(held(offset), animated: animated) }

    private func held(_ offset: CGPoint) -> CGPoint { fits ? CGPoint(x: offset.x, y: 0) : offset }
}
