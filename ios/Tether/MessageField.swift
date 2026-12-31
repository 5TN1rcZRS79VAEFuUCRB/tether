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
    /// The start of an emoji's name being typed, without its colon,
    private(set) var named: String?
    /// and which ones it could be.
    private(set) var offers: [OfferedEmoji] = []
    /// A new one is being made, to be put here.
    var makes = false
    /// There's to be a list of what a name could be. (A chat that's opened to be read has none, whatever is half-written there.)
    var names: Bool { writing || makes }
    /// Every time the box has to get higher or lower for what's written, this is another.
    private(set) var turn = 0
    /// What a message said until now that's changed where it is. None for a new one.
    @ObservationIgnored private let sent: String?
    @ObservationIgnored fileprivate lazy var view = GrowingTextView(changing: sent)
    /// Put there, and not written in since.
    @ObservationIgnored private var restored = false
    @ObservationIgnored private var emojis: Emojis?
    @ObservationIgnored private var finding: Task<Void, Never>?
    /// What was written before the last change,
    @ObservationIgnored private var before = ""
    /// and in what colour the names of your emojis are.
    @ObservationIgnored private var colour = UIColor.clear

    init(changing sent: String? = nil) { self.sent = sent }

    /// What's written, without what the keyboard only guesses that's next.
    var text: String { view.written(guessed: false) }

    /// The same, with that, and with any pending correction applied: what goes out is what's to be seen.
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
        before = text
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

    /// The whole name in place of its start. (Letters, digits, dots and underscores: one unit each.)
    func finishMention(_ username: String) { if let mention { replace(mention.utf16.count, with: username + " ") } }

    /// An emoji, or the name of one of yours, in place of what's written of it and the colon before that.
    func finishEmoji(_ emoji: String) { if let named { replace(named.utf16.count + 1, with: emoji + " ") } }

    /// That many letters before the cursor go, and this comes in their place. A blank that's there already is enough.
    private func replace(_ letters: Int, with new: String) {
        view.forget()
        let (whole, end) = ((view.text ?? "") as NSString, view.selectedRange.location)
        let more = new.hasSuffix(" ") && end < whole.length && whole.character(at: end) == 32 ? 1 : 0
        guard let from = view.position(from: view.beginningOfDocument, offset: end - letters),
              let to = view.position(from: view.beginningOfDocument, offset: end + more),
              let range = view.textRange(from: from, to: to) else { return }
        // The keyboard may have a word in mind there that it's about to put right.
        view.inputDelegate?.textWillChange(view)
        view.replace(range, withText: new)
        view.inputDelegate?.textDidChange(view)
        changed()
    }

    /// Whose emojis they are, and how their names stand out here.
    fileprivate func know(_ emojis: Emojis, _ colour: UIColor) {
        self.emojis = emojis
        guard colour != self.colour || !emojis.own.isEmpty else { return }
        self.colour = colour
        mark()
    }

    private func mark() {
        let (whole, own) = (view.text ?? "", emojis?.own ?? [])
        let places = own.isEmpty || !whole.contains(":") ? [] : emojiPlaces(text: whole, known: own)
        view.mark(places.map { NSRange(location: Int($0.start), length: Int($0.end - $0.start)) }, colour)
    }

    /// A name whose second colon has only just been written turns into its emoji. What was pasted, or only comes to light again,
    /// stays as it is.
    private func finishNamed() {
        let (was, now, cursor) = (before as NSString, text as NSString, view.selectedRange.location)
        before = now as String
        guard !view.composes, view.selectedRange.length == 0, cursor >= 2, cursor <= now.length,
              now.character(at: cursor - 1) == 58 else { return }
        let first = now.range(of: ":", options: .backwards, range: NSRange(location: 0, length: cursor - 1)).location
        guard first != NSNotFound, was.length > first, was.substring(to: first + 1) == now.substring(to: first + 1),
              was.length < cursor || was.substring(to: cursor) != now.substring(to: cursor),
              let named = emojiInPlace(text: now.substring(with: NSRange(location: first, length: cursor - first)), own: emojis?.own ?? []),
              named.emoji.isDrawnAsEmoji else { return }
        // Not a time, or whatever else has a letter right before its first colon.
        guard let typed, emojiBefore(text: String(typed.dropLast())) != nil else { return }
        replace(Int(named.letters), with: named.emoji)
    }

    /// It's what's written of a name, which the keyboard would turn into a word it knows.
    fileprivate func isNamed(_ range: NSRange) -> Bool {
        guard let start = named ?? mention, !start.isEmpty else { return false }
        return range.length == start.utf16.count && NSMaxRange(range) == view.selectedRange.location
    }

    fileprivate func look() {
        let typed = typed
        let mention = typed.flatMap(mention(in:))
        if self.mention != mention { self.mention = mention }
        // No name is longer than that.
        let named = typed.flatMap { emojiBefore(text: String($0.suffix(80))) }
        guard self.named != named else { return }
        self.named = named
        finding?.cancel()
        guard let named, let emojis else {
            if !offers.isEmpty { offers = [] }
            return
        }
        finding = Task {
            let found = await emojis.find(named)
            if !Task.isCancelled, offers != found { offers = found }
        }
    }

    /// What's written before the cursor, if nothing's selected.
    private var typed: Substring? {
        let whole = text
        guard view.selectedRange.length == 0, let range = Range(NSRange(location: 0, length: view.selectedRange.location), in: whole)
        else { return nil }
        return whole[range]
    }

    private func mention(in typed: Substring) -> String? {
        guard let at = typed.lastIndex(of: "@"),
              at == typed.startIndex || typed[typed.index(before: at)].isWhitespace else { return nil }
        let name = typed[typed.index(after: at)...]
        guard name.allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "_" || $0 == ".") }) else { return nil }
        return name.lowercased()
    }

    /// The person has written something.
    fileprivate func wrote() {
        finishNamed()
        changed()
    }

    fileprivate func changed(eased: Bool = true) {
        look()
        mark()
        let text = view.written()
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
    let emojis: Emojis
    /// Those are known by now.
    let own: [CustomEmoji]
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
        draft.know(emojis, UIColor(context.environment.mine.line))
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
            if !pasted.isEmpty, view.selectedRange.length == 0, draft?.isNamed(range) == true { return false }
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
            draft?.wrote()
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
        guard !composes else { return super.keyCommands }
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

    /// What the keyboard only guesses that's next is in here, too: grey, and right after the cursor.
    private var guess: UITextRange? {
        guard let marked = markedTextRange, !marked.isEmpty, let cursor = selectedTextRange, cursor.isEmpty,
              compare(cursor.start, to: marked.start) == .orderedSame else { return nil }
        return marked
    }

    /// Something is still being put together, in Japanese, say. The cursor is at its end then.
    var composes: Bool { markedTextRange != nil && guess == nil }

    /// Whatever is guessed goes.
    func forget() { if guess != nil { setMarkedText(nil, selectedRange: NSRange(location: 0, length: 0)) } }

    /// What's in here, but for what's been sent.
    func written(guessed: Bool = true) -> String {
        var all = text ?? ""
        if !guessed, let guess {
            let place = NSRange(location: offset(from: beginningOfDocument, to: guess.start), length: offset(from: guess.start, to: guess.end))
            all = (all as NSString).replacingCharacters(in: place, with: "")
        }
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
            put(written())
            _ = turns()
        }
    }

    func put(_ words: String) {
        text = words
        left = nil
        alpha = 1
    }

    /// Whether any of it stands out.
    private var marked = false

    /// Only those parts of it have that colour.
    func mark(_ places: [NSRange], _ colour: UIColor) {
        // What's still being put together, in Japanese, say, looks as the keyboard wants it.
        guard marked || !places.isEmpty, markedTextRange == nil else { return }
        marked = !places.isEmpty
        textStorage.beginEditing()
        textStorage.addAttribute(.foregroundColor, value: Tone.ink.ui, range: NSRange(location: 0, length: textStorage.length))
        for place in places where NSMaxRange(place) <= textStorage.length {
            textStorage.addAttribute(.foregroundColor, value: colour, range: place)
        }
        textStorage.endEditing()
        // The next letter would look like the one before it.
        typingAttributes[.foregroundColor] = Tone.ink.ui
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
