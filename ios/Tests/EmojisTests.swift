import SwiftUI
import UniformTypeIdentifiers
import XCTest

@testable import Tether

/// The emojis that people make themselves: what's read out of their files, where they're drawn, and what becomes of their names
/// while they're written.
@MainActor
final class EmojisTests: XCTestCase {
    private let toast = CustomEmoji(id: "01", name: "toast")
    private let duck = CustomEmoji(id: "02", name: "warm_duck")
    private let gone = CustomEmoji(id: "03", name: "gone")
    private var window: UIWindow?

    override func tearDown() async throws {
        window?.rootViewController = nil
        window?.isHidden = true
    }

    // MARK: Out of a file

    func testAStillOneIsThereInEverySize() throws {
        let file = try png(halves(.red, .blue, 512, 200))
        guard case .here(let sizes, let largest) = EmojiLook.read(file, side: 64) else { return XCTFail("nothing") }
        XCTAssert(largest)
        XCTAssertEqual(sizes.map(\.wide), [64, 128, 256])
        XCTAssertEqual(sizes.map(\.high), [25, 50, 100])
        for size in sizes {
            XCTAssertEqual(size.stays, [])
            XCTAssertEqual(size.part(0), CGRect(x: 0, y: 0, width: 1, height: 1))
            XCTAssertEqual(colour(size.image, size.wide / 4, size.high / 2), .red)
            XCTAssertEqual(colour(size.image, size.wide * 3 / 4, size.high / 2), .blue)
        }
    }

    func testAMovingOneIsThereWithAllItsPictures() throws {
        let file = try gif([(plain(.red, 40, 20), 0.1), (plain(.green, 40, 20), 0.2), (plain(.blue, 40, 20), 0.35)])
        guard case .here(let sizes, let largest) = EmojiLook.read(file, side: 64), let size = sizes.first else { return XCTFail("nothing") }
        XCTAssert(largest, "there's nothing more in the file")
        XCTAssertEqual(sizes.count, 1)
        XCTAssertEqual([size.wide, size.high], [40, 20])
        XCTAssertEqual(size.stays, [0.1, 0.2, 0.35])
        for (at, right) in [Colour.red, .green, .blue].enumerated() {
            let part = size.part(at).applying(CGAffineTransform(scaleX: CGFloat(size.image.width), y: CGFloat(size.image.height)))
            XCTAssertEqual(part.width, 40, accuracy: 0.001)
            XCTAssertEqual(part.height, 20, accuracy: 0.001)
            // From one corner to the other, and there's nothing of the next one beside it.
            let (left, top) = (Int(part.minX.rounded()), Int(part.minY.rounded()))
            XCTAssertEqual(colour(size.image, left, top), right)
            XCTAssertEqual(colour(size.image, left + 39, top + 19), right)
            XCTAssertEqual(colour(size.image, left + 40, top), .clear)
            XCTAssertEqual(colour(size.image, left, top + 20), .clear)
        }
        guard case .here(_, largest: false) = EmojiLook.read(file, side: 30) else { return XCTFail("there's more in it than that") }

        // There's a smaller one as well for smaller places, unless it's small itself.
        let large = try gif([(plain(.red, 200, 100), 0.1), (plain(.blue, 200, 100), 0.1)])
        for (side, wide) in [(192, [96, 192]), (256, [100, 200]), (96, [96])] {
            guard case .here(let sizes, _) = EmojiLook.read(large, side: side) else { return XCTFail("nothing") }
            XCTAssertEqual(sizes.map(\.wide), wide)
            XCTAssertEqual(sizes.map(\.stays), wide.map { _ in [0.1, 0.1] })
        }
    }

    func testWhatIsNoPictureIsNone() {
        for file in ["", "nothing", "GIF89a and nothing else"] {
            guard case .gone = EmojiLook.read(Data(file.utf8), side: 64) else { return XCTFail(file) }
        }
    }

    /// Only what's shown larger than before is read again, and only while there's more to be had.
    func testReadsNoMoreThanItNeeds() async {
        var asked: [Int] = []
        let (small, large) = (plain(.red, 64, 32), plain(.red, 192, 96))
        let look = EmojiLook { side in
            asked.append(side)
            return .here([side < 150 ? self.size(small) : self.size(large)], largest: side >= 190)
        }
        XCTAssertFalse(look.here)
        XCTAssertNil(look.size(for: 40))
        for (pixels, sides) in [
            (40.0, [64]), (64, [64]), (120, [64, 128]), (50, [64, 128]), (150, [64, 128, 192]), (100, [64, 128, 192]), (400, [64, 128, 192]),
        ] {
            await look.needs(pixels)?.value
            XCTAssertEqual(asked, sides, "\(pixels)")
        }
        XCTAssertEqual([40, 65, 66, 193, 500].map { look.size(for: $0)?.wide }, [64, 64, 192, 192, 192])
        XCTAssertFalse(look.gone)
    }

    func testTheSmallestIsTheFirst() async throws {
        let look = EmojiLook(try gif([(plain(.red, 200, 100), 0.1), (plain(.blue, 200, 100), 0.1)]))
        await look.needs(90)?.value
        XCTAssertEqual(look.sizes.map(\.wide), [96])
        await look.needs(128)?.value
        XCTAssertEqual(look.sizes.map(\.wide), [64, 96, 128])
        await look.needs(192)?.value
        XCTAssertEqual(look.sizes.map(\.wide), [64, 96, 128, 192])
    }

    /// Whatever somebody chooses becomes something small that's the right way up.
    func testWhatIsKeptOfAPicture() async throws {
        let (photo, name) = try await Chosen(file: jpeg(lying: halves(.red, .blue, 800, 400)), name: "Butter-Toast.jpeg").emoji()
        XCTAssertEqual(name, "butter_toast")
        let image = try XCTUnwrap(UIImage(data: photo)?.cgImage)
        XCTAssertEqual([image.width, image.height], [96, 192])
        XCTAssertEqual(colour(image, 48, 40), .red)
        XCTAssertEqual(colour(image, 48, 150), .blue)

        let moving = try gif([(plain(.red, 300, 300), 0.1), (plain(.blue, 300, 300), 0.1)])
        let (kept, none) = try await Chosen(file: moving, name: "IMG_2041.GIF").emoji()
        XCTAssertEqual(none, "")
        XCTAssert(pictureMoves(file: kept))

        for broken in ["", "nothing", "GIF89a and nothing else"] {
            do {
                _ = try await Chosen(file: Data(broken.utf8), name: "broken.gif").emoji()
                XCTFail(broken)
            } catch { XCTAssertEqual(error.text, "That picture can't be read.") }
        }
    }

    // MARK: Which ones

    func testTheOnesToSave() async {
        let emojis = emojis(own: [toast])
        await emojis.look(up: [gone.id: 20])
        let said = message(.text(text: ":toast: :warm_duck: :gone:", replyTo: nil, emojis: [toast, duck, gone]))
        XCTAssertEqual(emojis.theirs(in: [said]), [duck])
        let shown = message(.attachment(attachment: Attachment(
            blobId: "", key: Data(), sha256: Data(), size: 1, mime: "image/jpeg", name: "Photo.jpg", caption: ":toast: :warm_duck:", voice: false,
            durationMs: nil, loudness: Data(), width: 4, height: 3, album: nil, emojis: [toast, duck]
        )))
        XCTAssertEqual(emojis.theirs(in: [shown]), [duck])
        let many = (10..<20).map { CustomEmoji(id: "\($0)", name: "number_\($0)") }
        let reacted = message(.deleted, [Reaction(emoji: "👍", custom: nil, count: 1, names: ["You"], mine: true)] + many.map {
            Reaction(emoji: ":\($0.name):", custom: $0, count: 1, names: ["bob"], mine: false)
        })
        XCTAssertEqual(emojis.theirs(in: [said, said, reacted]), [duck] + many.prefix(5))
    }

    func testReactions() {
        let own = Reaction(emoji: ":warm_duck:", custom: duck, count: 1, names: ["You"], mine: true)
        XCTAssertEqual([own.sent, own.spoken], ["02", "warm duck"])
        let usual = Reaction(emoji: "❤️", custom: nil, count: 1, names: ["You"], mine: true)
        XCTAssertEqual([usual.sent, usual.spoken], ["❤️", "❤️"])
        XCTAssert("❤️".isSame(emoji: "\u{2764}"))
        XCTAssert("\u{2764}".isSame(emoji: "❤️"))
        XCTAssertFalse("❤️".isSame(emoji: "🧡"))
        XCTAssertFalse("❤️".isSame(emoji: nil))
    }

    /// What a chat opens with is read as large as it's shown there.
    func testWhatIsReadBeforeAChatOpens() {
        let conversation = Conversation(
            id: "chat", kind: .dm, title: "bob", state: .active, members: [], unread: 0, markedUnread: false, lastActivity: 0, lastMessage: nil,
            lastSender: nil, lastUnsent: false, warning: nil, pinned: false, muted: false, mutedUntil: nil, mentioned: false, ongoingCall: nil
        )
        let messages = [
            message(.text(text: ":warm_duck:", replyTo: nil, emojis: [duck]), [
                Reaction(emoji: ":gone:", custom: gone, count: 1, names: ["You"], mine: true),
            ]),
            message(.text(text: "a :toast: b", replyTo: nil, emojis: [toast]), [
                Reaction(emoji: ":warm_duck:", custom: duck, count: 1, names: ["You"], mine: true),
            ], id: "2"),
        ]
        let sides = Opening(conversation, messages, asked: 40, newFrom: nil).emojis(letters: 20)
        XCTAssertEqual(sides, ["01": 29, "02": 58, "03": 29])
    }

    // MARK: Among words

    func testNamesAreReadOut() {
        let emojis = emojis()
        let spans = spans("breakfast? :toast::warm_duck: ok", [toast, duck])
        XCTAssertEqual(emojis.spoken(spans).map(\.text).joined(), "breakfast?  toast  warm duck  ok")
        XCTAssert(emojis.spoken(spans).allSatisfy { $0.emoji == nil })
        XCTAssert(emojis.any(of: spans))
        XCTAssertFalse(emojis.any(of: self.spans("breakfast?", [toast])))
    }

    func testTheyStandAmongTheWords() async throws {
        let seen = try await drawn(":toast:", before: "HH ", after: " HH")
        XCTAssertEqual(seen.emoji.width, 16 * 1.45, accuracy: 1)
        XCTAssertEqual(seen.emoji.height, 16 * 1.45, accuracy: 1)
        let (before, after) = try (XCTUnwrap(seen.before), XCTUnwrap(seen.after))
        XCTAssertGreaterThan(seen.emoji.minX, before.maxX + 1)
        XCTAssertLessThan(seen.emoji.maxX, after.minX - 1)
        XCTAssertLessThan(after.minX - before.maxX, 40, "there's no more room than it needs")
        // Capitals: their middle is that of a line.
        XCTAssertEqual(seen.emoji.midY, before.midY, accuracy: 1)
        XCTAssertEqual(before.midY, after.midY, accuracy: 0.6)
    }

    func testTheyStandInTheirLine() async throws {
        let seen = try await drawn(":toast:", before: "HHHHHHHHH ", after: " HH", wide: 120)
        let after = try XCTUnwrap(seen.after)
        XCTAssertGreaterThan(seen.emoji.minY, 14, "it's in the first line")
        XCTAssertLessThan(seen.emoji.minX, 6)
        XCTAssertEqual(seen.emoji.midY, after.midY, accuracy: 1)
    }

    /// Words with one of them in between stand about as far apart as any others.
    func testALineGetsHardlyHigher() {
        func high(_ text: String) -> CGFloat {
            let words = WordsWithEmojis(spans: spans(text, [toast]), letters: 16, emojis: emojis()) { AttributedString($0.map(\.text).joined()) }
            return UIHostingController(rootView: words.font(.system(size: 16))).sizeThatFits(in: CGSize(width: 300, height: 1000)).height
        }
        XCTAssertGreaterThanOrEqual(high("HH :toast: HH"), high("HH HH"))
        XCTAssertLessThan(high("HH :toast: HH"), high("HH HH") + 3)
        XCTAssertLessThan(high("HH :toast: HH\nHH :toast:"), high("HH HH\nHH") + 6)
    }

    func testAFewAloneAreLarge() async throws {
        let seen = try await drawn(":toast:", before: "", after: "", letters: 40)
        XCTAssertEqual(seen.emoji.width, 58, accuracy: 1)
        XCTAssertEqual(seen.emoji.height, 58, accuracy: 1)
    }

    /// Of one that isn't here there's its name.
    func testANameHasToDo() async throws {
        let emojis = emojis()
        await emojis.look(up: [gone.id: 20])
        let spans = spans("a :gone: b :toast:", [gone, toast])
        XCTAssertEqual(emojis.spoken(spans).map(\.text).joined(), "a :gone: b  toast ")
        XCTAssertFalse(emojis.any(of: self.spans("a :gone:", [gone])))
    }

    func testMovesByItself() async throws {
        let size = EmojiLook.Size(image: plain(.magenta, 82, 21), wide: 40, high: 20, across: 2, stays: [0.1, 0.3])
        let (moving, still) = (EmojiLook { _ in .here([size], largest: true) }, EmojiLook { _ in .here([self.size(size.image)], largest: true) })
        try show(HStack { Emoji(moving, 28); Emoji(still, 28) })
        await moving.needs(28)?.value
        await still.needs(28)?.value
        func layers(_ layer: CALayer) -> [CALayer] { [layer] + (layer.sublayers ?? []).flatMap(layers) }
        var there: [CALayer] = []
        for _ in 0..<40 where there.count < 2 {
            await wait(0.05)
            there = layers(try XCTUnwrap(window).layer).filter { $0.contents != nil && abs($0.frame.width - 28) < 0.01 }
        }
        XCTAssertEqual(there.count, 2)
        let moves = there.compactMap { $0.animation(forKey: "moves") as? CAKeyframeAnimation }
        XCTAssertEqual(moves.count, picturesMayMove ? 1 : 0)
        guard let move = moves.first else { return }
        XCTAssertEqual(move.duration, 0.4, accuracy: 0.0001)
        XCTAssertEqual(move.keyTimes?.map(\.doubleValue) ?? [], [0, 0.25, 1])
        XCTAssertEqual(move.values as? [CGRect], [size.part(0), size.part(1)])
        XCTAssertEqual(move.calculationMode, .discrete)
        // All that show the same one show the same picture of it at any time.
        XCTAssertGreaterThan(move.beginTime, 0)
        let late = (move.beginTime - move.timeOffset).truncatingRemainder(dividingBy: 0.4)
        XCTAssertLessThan(min(late, 0.4 - late), 0.05)
    }

    // MARK: Written

    func testANameThatIsWrittenOut() async throws {
        let (draft, view) = try await box(own: [toast, CustomEmoji(id: "05", name: "cat")])
        for (typed, there) in [
            (":fire:", "🔥"), ("a :Fire: b", "a 🔥 b"), ("at 9:30:15", "at 9:30:15"), (":toast:", ":toast:"), (":cat:", ":cat:"),
            (":nothing_at_all:", ":nothing_at_all:"),
            ("no:fire:", "no:fire:"), ("(:fire:)", "(🔥)"),
        ] {
            draft.put("")
            for letter in typed { view.insertText(String(letter)) }
            XCTAssertEqual(draft.text, there)
        }
        // Pasted, or only come to light again.
        for typed in [[":fire:"], [":fire:x", "\u{8}"]] {
            draft.put("")
            for some in typed { if some == "\u{8}" { view.deleteBackward() } else { view.insertText(some) } }
            XCTAssertEqual(draft.text, ":fire:")
        }
    }

    /// The names of yours stand out, and no others.
    func testYoursStandOut() async throws {
        let (draft, view) = try await box(own: [toast])
        for letter in "🙂 a :toast: b :duck: :toast" { view.insertText(String(letter)) }
        let plain = try XCTUnwrap(view.textStorage.attribute(.foregroundColor, at: 0, effectiveRange: nil) as? UIColor)
        var others = ""
        view.textStorage.enumerateAttribute(.foregroundColor, in: NSRange(location: 0, length: view.textStorage.length)) { colour, range, _ in
            if colour as? UIColor != plain { others += (view.text as NSString).substring(with: range) + "|" }
        }
        XCTAssertEqual(others, ":toast:|")
        XCTAssertEqual(draft.text, "🙂 a :toast: b 🦆 :toast")
    }

    func testOneTakesThePlaceOfWhatIsWritten() async throws {
        let (draft, view) = try await box(own: [toast])
        for (before, after, there, cursor) in [
            ("a :to", "", "a :toast: ", 10), ("a :to", " b", "a :toast: b", 10), ("a :to", "b", "a :toast: b", 10), ("🙂 :to", ".", "🙂 :toast: .", 11),
        ] {
            draft.put(before + after)
            view.selectedRange = NSRange(location: (before as NSString).length, length: 0)
            XCTAssertEqual(draft.named, "to")
            draft.finishEmoji(":toast:")
            XCTAssertEqual(draft.text, there)
            XCTAssertEqual(view.selectedRange, NSRange(location: cursor, length: 0), there)
            XCTAssertNil(draft.named)
        }
        draft.put("a :top")
        view.selectedRange = NSRange(location: 5, length: 1)
        XCTAssertNil(draft.named, "something's selected")
    }

    /// The keyboard corrects what it takes for a mistake, also in the middle of a name.
    func testAKeyboardLeavesNamesAlone() async throws {
        let (draft, view) = try await box(own: [CustomEmoji(id: "04", name: "teh")])
        func corrects(_ word: String) -> Bool {
            let whole = view.text as NSString
            return view.delegate?.textView?(view, shouldChangeTextIn: whole.range(of: word, options: .backwards), replacementText: "the") ?? true
        }
        for (text, may) in [
            (":teh", false), (":TEH", false), ("teh", true), ("a:teh", true), (": teh", true),
            // The start of one, or of somebody's.
            (":tehe", false), ("@teh", false), ("a@teh", true),
        ] {
            draft.put(text)
            XCTAssertEqual(corrects(String(text.drop { !$0.isLetter || $0 == "a" })), may, text)
        }
        draft.put("teh :fir")
        XCTAssert(corrects("teh"), "another word")
    }

    /// What the keyboard guesses that's next is in the box, too, right after the cursor.
    func testAGuessIsNotWritten() async throws {
        let (draft, view) = try await box(own: [toast])
        func guesses(_ more: String, after typed: String) {
            draft.put("")
            for letter in typed { view.insertText(String(letter)) }
            view.setMarkedText(more, selectedRange: NSRange(location: 0, length: 0))
            XCTAssertEqual(view.text, typed + more)
        }
        func returnSends() -> Bool { view.keyCommands?.contains { $0.input == "\r" && $0.title == "Send" } == true }

        guesses("rrow", after: "see you tomo")
        XCTAssertEqual(draft.text, "see you tomo")
        XCTAssert(returnSends())
        // An emoji takes the place of what's written of its name, and nothing is left of the guess.
        guesses("morrow", after: "a :to")
        XCTAssertEqual(draft.named, "to")
        draft.finishEmoji(":toast:")
        XCTAssertEqual(view.text, "a :toast: ")
        XCTAssertNil(view.markedTextRange)
        // What goes out is what's to be seen, as in Messages.
        guesses("rrow", after: "see you tomo")
        XCTAssertEqual(draft.finish(), "see you tomorrow")

        // What's still being put together is no guess: the cursor is at its end.
        draft.put("")
        view.setMarkedText("にほ", selectedRange: NSRange(location: 2, length: 0))
        XCTAssertEqual(draft.text, "にほ")
        XCTAssertFalse(returnSends())
    }

    // MARK: A new name

    func testANameIsPutRightAsItIsWritten() async throws {
        final class Name { var text = "", returned = 0 }
        let name = Name()
        let field = NameField(text: Binding { name.text } set: { name.text = $0 }, place: NameField.Place()) { name.returned += 1 }
        try show(HStack(spacing: 0) { field; Spacer(minLength: 0) }.frame(width: 300))
        await wait(0.2)
        let view = try XCTUnwrap(find(UITextField.self))
        XCTAssert(view.becomeFirstResponder())
        /// As a keyboard does it.
        func type(_ text: String) {
            guard let range = view.selectedTextRange else { return XCTFail("no cursor") }
            let from = view.offset(from: view.beginningOfDocument, to: range.start)
            let which = NSRange(location: from, length: view.offset(from: range.start, to: range.end))
            if view.delegate?.textField?(view, shouldChangeCharactersIn: which, replacementString: text) ?? true { view.insertText(text) }
        }
        for (typed, there) in [("B", "b"), ("utter", "butter"), (" ", "butter_"), ("T🙂ôast!", "butter_toast")] {
            type(typed)
            XCTAssertEqual(view.text, there)
            XCTAssertEqual(name.text, there)
        }
        let after = try XCTUnwrap(view.position(from: view.beginningOfDocument, offset: 6))
        view.selectedTextRange = view.textRange(from: after, to: after)
        type("Y")
        XCTAssertEqual(name.text, "buttery_toast")
        XCTAssertEqual(try view.offset(from: view.beginningOfDocument, to: XCTUnwrap(view.selectedTextRange).start), 7)
        type(String(repeating: "x", count: 40))
        XCTAssertEqual(name.text, "buttery" + String(repeating: "x", count: 19) + "_toast")
        XCTAssertEqual(name.text.count, 32)
        view.selectAll(nil)
        type("Crab " + String(repeating: "y", count: 40))
        XCTAssertEqual(name.text, "crab_" + String(repeating: "y", count: 27))
        XCTAssertEqual(view.delegate?.textFieldShouldReturn?(view), false)
        XCTAssertEqual(name.returned, 1)
    }

    /// What's beside it stays right beside it.
    func testANamesFieldIsAsWideAsTheName() throws {
        func wide(_ text: String) -> CGFloat {
            let field = NameField(text: .constant(text), place: NameField.Place()) {}
            return UIHostingController(rootView: field).sizeThatFits(in: CGSize(width: 300, height: 100)).width
        }
        func letters(_ text: String) -> CGFloat { (text as NSString).size(withAttributes: [.font: UIFont.look(17)]).width }
        for text in ["ab", "toast", "a_name_that_is_longer"] { XCTAssertEqual(wide(text), letters(text), accuracy: 0.5, text) }
        XCTAssertEqual(wide(""), letters("name"), accuracy: 0.5)
        XCTAssertLessThanOrEqual(wide(String(repeating: "mw", count: 16)), 300)
    }

    // MARK: What it needs

    private func wait(_ seconds: Double) async { try? await Task.sleep(for: .seconds(seconds)) }

    /// All of them are plain magenta, but the one that's gone.
    private func emojis(own: [CustomEmoji] = []) -> Emojis {
        let (gone, size) = (gone.id, size(plain(.magenta, 128, 128)))
        return Emojis({ nil }, own: own) { id, _ in id == gone ? .gone : .here([size], largest: true) }
    }

    private func size(_ image: CGImage) -> EmojiLook.Size { EmojiLook.Size(image: image, wide: image.width, high: image.height) }

    private func spans(_ text: String, _ emojis: [CustomEmoji]) -> [TextSpan] {
        guard case .paragraph(let spans) = formatText(text: text, people: [], emojis: emojis).first else { return [] }
        return spans
    }

    private func message(_ body: MessageBody, _ reactions: [Reaction] = [], id: String = "1") -> Message {
        Message(
            id: id, conversationId: "chat", senderUserId: "bob", senderUsername: "bob", outgoing: false, sentAt: 0, receivedAt: 0, body: body,
            preview: "", status: .received, edited: false, reactions: reactions, seenBy: 0, readers: [], reply: nil, link: nil, uploaded: nil
        )
    }

    @discardableResult
    private func show(_ view: some View) throws -> UIView {
        window?.isHidden = true
        let window = UIWindow(windowScene: try XCTUnwrap(UIApplication.shared.connectedScenes.first as? UIWindowScene))
        window.frame = CGRect(x: 0, y: 0, width: 390, height: 300)
        let page = UIHostingController(rootView: view.frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading).background(.black).ignoresSafeArea())
        window.rootViewController = page
        window.makeKeyAndVisible()
        self.window = window
        return page.view
    }

    private func find<Wanted: UIView>(_ kind: Wanted.Type) -> Wanted? {
        func look(_ view: UIView) -> Wanted? { view as? Wanted ?? view.subviews.lazy.compactMap(look).first }
        return window.flatMap(look)
    }

    /// Where somebody writes, and those are theirs.
    private func box(own: [CustomEmoji]) async throws -> (Writing, GrowingTextView) {
        let (draft, emojis) = (Writing(), emojis(own: own))
        try show(MessageField(draft: draft, turn: 0, emojis: emojis, own: own) {}.frame(width: 300))
        await wait(0.2)
        let view = try XCTUnwrap(find(GrowingTextView.self))
        XCTAssert(view.becomeFirstResponder())
        return (draft, view)
    }

    /// Where the emoji is in such a text, and where the words are that are before and after it in its line, in points.
    private func drawn(
        _ emoji: String, before: String, after: String, letters: CGFloat = 16, wide: CGFloat = 300
    ) async throws -> (emoji: CGRect, before: CGRect?, after: CGRect?) {
        let emojis = emojis()
        let words = WordsWithEmojis(spans: spans(before + emoji + after, [toast]), letters: letters, emojis: emojis) {
            AttributedString($0.map(\.text).joined())
        }
        let view = try show(words.font(.system(size: letters)).foregroundStyle(.white).frame(width: wide, alignment: .topLeading))
        var last: (CGRect, CGRect?, CGRect?)?
        for _ in 0..<60 {
            await wait(0.05)
            let format = UIGraphicsImageRendererFormat()
            format.scale = 2
            let image = UIGraphicsImageRenderer(bounds: view.bounds, format: format).image { _ in
                view.drawHierarchy(in: view.bounds, afterScreenUpdates: true)
            }
            let pixels = try Pixels(XCTUnwrap(image.cgImage))
            guard let there = pixels.box({ $0 > 200 && $1 < 80 && $2 > 200 }) else { continue }
            func words(_ part: (Int) -> Bool) -> CGRect? {
                pixels.box({ $0 > 120 && $1 > 120 && $2 > 120 }) { x, y in part(x) && y >= Int(there.minY) && y < Int(there.maxY) }
            }
            let (left, right) = (words { $0 < Int(there.minX) }, words { $0 >= Int(there.maxX) })
            func points(_ box: CGRect) -> CGRect { box.applying(CGAffineTransform(scaleX: 0.5, y: 0.5)) }
            let seen = (points(there), left.map(points), right.map(points))
            // It fades in.
            if let last, last == seen { return seen }
            last = seen
        }
        return try (XCTUnwrap(nil as CGRect?, "there's no emoji to be seen"), nil, nil)
    }

    private struct Pixels {
        let (wide, high): (Int, Int)
        let bytes: [UInt8]

        init(_ image: CGImage) {
            (wide, high) = (image.width, image.height)
            var bytes = [UInt8](repeating: 0, count: wide * high * 4)
            let context = CGContext(
                data: &bytes, width: wide, height: high, bitsPerComponent: 8, bytesPerRow: wide * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
            )!
            context.draw(image, in: CGRect(x: 0, y: 0, width: wide, height: high))
            self.bytes = bytes
        }

        /// Around all that are like that.
        func box(_ fits: (UInt8, UInt8, UInt8) -> Bool, _ among: (Int, Int) -> Bool = { _, _ in true }) -> CGRect? {
            var box: CGRect?
            for y in 0..<high {
                for x in 0..<wide where among(x, y) {
                    let at = (y * wide + x) * 4
                    guard fits(bytes[at], bytes[at + 1], bytes[at + 2]) else { continue }
                    let one = CGRect(x: x, y: y, width: 1, height: 1)
                    box = box?.union(one) ?? one
                }
            }
            return box
        }
    }

    private enum Colour { case red, green, blue, clear, other }

    /// Roughly: GIFs and photos don't keep them exactly.
    private func colour(_ image: CGImage, _ x: Int, _ y: Int) -> Colour {
        let pixels = Pixels(image)
        let at = (y * pixels.wide + x) * 4
        let bright = pixels.bytes[at..<(at + 4)].map { $0 > 128 }
        return switch (bright[0], bright[1], bright[2], bright[3]) {
        case (true, false, false, true): .red
        case (false, true, false, true): .green
        case (false, false, true, true): .blue
        case (_, _, _, false): .clear
        default: .other
        }
    }

    private func picture(_ wide: Int, _ high: Int, _ draw: (CGContext) -> Void) -> CGImage {
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        return UIGraphicsImageRenderer(size: CGSize(width: wide, height: high), format: format).image { draw($0.cgContext) }.cgImage!
    }

    private func plain(_ colour: UIColor, _ wide: Int, _ high: Int) -> CGImage { halves(colour, colour, wide, high) }

    private func halves(_ left: UIColor, _ right: UIColor, _ wide: Int, _ high: Int) -> CGImage {
        picture(wide, high) { context in
            for (at, colour) in [left, right].enumerated() {
                context.setFillColor(colour.cgColor)
                context.fill([CGRect(x: at * wide / 2, y: 0, width: wide / 2, height: high)])
            }
        }
    }

    private func file(_ type: UTType, _ pictures: [(CGImage, [CFString: Any])]) throws -> Data {
        let data = NSMutableData()
        let into = try XCTUnwrap(CGImageDestinationCreateWithData(data, type.identifier as CFString, pictures.count, nil))
        for (image, how) in pictures { CGImageDestinationAddImage(into, image, how as CFDictionary) }
        XCTAssert(CGImageDestinationFinalize(into))
        return data as Data
    }

    private func png(_ image: CGImage) throws -> Data { try file(.png, [(image, [:])]) }

    /// As a camera writes it that was held on its side: its left side belongs at the top.
    private func jpeg(lying image: CGImage) throws -> Data { try file(.jpeg, [(image, [kCGImagePropertyOrientation: 6])]) }

    private func gif(_ pictures: [(CGImage, Double)]) throws -> Data {
        try file(.gif, pictures.map { ($0, [kCGImagePropertyGIFDictionary: [kCGImagePropertyGIFDelayTime: $1]]) })
    }
}
