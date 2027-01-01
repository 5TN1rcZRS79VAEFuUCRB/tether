import PhotosUI
import SwiftUI

/// What the window below is for.
struct Making: Identifiable {
    enum About {
        /// A new one, with as much of its name as there is,
        case new(String)
        /// one of yours, to call it something else or to delete it,
        case yours(CustomEmoji)
        /// or somebody else's, when one of yours has its name already.
        case theirs(CustomEmoji)
    }

    let id = UUID()
    let about: About
    /// It's there, and that's what it's called now.
    var made: (String) -> Void = { _ in }
}

/// Here a picture or a GIF becomes an emoji. The same window gives one another name, or somebody else's a name that's still free.
struct MakingEmoji: View {
    private let making: Making
    private let there: CustomEmoji?
    private let title: String
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @Environment(\.mine) private var mine
    @State private var name: String
    @State private var field = NameField.Place()
    /// As it'll be kept,
    @State private var picture: Data?
    /// and what that looks like.
    @State private var look: EmojiLook?
    /// The name out of the last file's, which the next one's takes the place of.
    @State private var suggested = ""
    /// What didn't work.
    @State private var wrong: String?
    @State private var picked: PhotosPickerItem?
    @State private var reading: Task<Void, Never>?
    @State private var busy = false
    @State private var deleting = false
    @State private var high = 320.0
    /// As they were: once it's added, its name is taken, and by nothing else.
    @State private var own: [CustomEmoji]?

    init(_ making: Making) {
        self.making = making
        let first: String
        switch making.about {
        case .new(let name): (there, title, first) = (nil, "New Emoji", emojiName(written: name))
        case .yours(let one): (there, title, first) = (one, "Change Emoji", one.name)
        case .theirs(let one): (there, title, first) = (one, "Save Emoji", one.name)
        }
        _name = State(initialValue: first)
    }

    private var says: Naming {
        if reading != nil { return Naming(says: "Reading that picture…", bad: false, fine: false) }
        if there == nil, picture == nil { return Naming(says: "Choose a picture or a GIF.", bad: false, fine: false) }
        return naming(name: name, own: own ?? model.emojis.own, id: yours?.id)
    }

    private var yours: CustomEmoji? { if case .yours(let one) = making.about { one } else { nil } }

    var body: some View {
        Page(title, .cancel, busy: busy) {
            ScrollViewReader { reader in
                ScrollView {
                    VStack(alignment: .leading, spacing: 20) {
                        HStack(spacing: there == nil ? 18 - Self.hangs : 18) {
                            tile
                            EmojiPreview(look: look ?? there.map { model.emojis.look($0.id) }).padding(.bottom, there == nil ? Self.hangs : 0)
                        }
                        called.padding(.bottom, 8).id("called").padding(.bottom, -8)
                        MainButton(title: there == nil ? "Add Emoji" : "Save", ready: says.fine, busy: busy, action: finish)
                        if let yours { delete(yours) }
                    }
                    .padding(.horizontal, 18)
                    .padding(.top, 8)
                    .padding(.bottom, 14)
                    .frame(maxWidth: 620)
                    .frame(maxWidth: .infinity)
                    .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { high = $0 }
                }
                .scrollBounceBehavior(.basedOnSize)
                // Beside the keyboard there may not be room for all of it. Then it's the name, and what there is to say about it.
                .onGeometryChange(for: CGFloat.self) { $0.size.height - $0.safeAreaInsets.bottom } action: { _ in
                    if field.writes { reader.scrollTo("called", anchor: .bottom) }
                }
            }
        }
        // As high as what's in it, and its head.
        .window(.window, [.height(high + 60)])
        .onAppear {
            own = model.emojis.own
            // Somebody else's is only here for another name.
            if case .theirs = making.about { field.write() }
        }
        .onChange(of: picked) {
            guard let picked else { return }
            self.picked = nil
            read(picked)
        }
    }

    /// How far the button hangs over the picture's corner.
    private static let hangs: CGFloat = 10

    /// The picture, large, and what chooses another.
    @ViewBuilder
    private var tile: some View {
        if let there {
            Emoji(model.emojis.look(there.id), 92).frame(width: 118, height: 118).background(.higher, in: .rect(cornerRadius: 18))
        } else {
            PhotosPicker(selection: $picked, matching: .images, preferredItemEncoding: .current) {
                Group {
                    if let look { Emoji(look, 92) } else { Image(sign: .image).across(40).foregroundStyle(.faint) }
                }
                .frame(width: 118, height: 118)
                .background(.higher, in: .rect(cornerRadius: 18))
                .padding([.trailing, .bottom], Self.hangs)
                .overlay(alignment: .bottomTrailing) {
                    Image(sign: .image)
                        .across(19)
                        .foregroundStyle(mine.on)
                        .frame(width: 38, height: 38)
                        .background(mine.line, in: .circle)
                        .padding(3)
                        .background(.up, in: .circle)
                }
                .contentShape(.rect)
            }
            .buttonStyle(.dims)
            .accessibilityLabel(look == nil ? "Choose a Picture" : "Choose Another Picture")
        }
    }

    /// The name as it's written in a chat, and what there is to say about it.
    private var called: some View {
        // What went wrong comes first. The picture from before is still there, and can be added.
        let says = says
        let problem = wrong ?? (says.bad ? says.says : nil)
        return VStack(alignment: .leading, spacing: 9) {
            HStack(spacing: 1) {
                Text(":").foregroundStyle(.dim)
                NameField(text: $name, place: field, onReturn: finish)
                Text(":").foregroundStyle(.dim)
                Spacer(minLength: 0)
            }
            .font(.look(17))
            .padding(.horizontal, 16)
            .frame(minHeight: 50)
            .background(.higher, in: .rect(cornerRadius: 13))
            .contentShape(.rect)
            .onTapGesture { field.write() }
            Text(problem ?? says.says)
                .font(.look(14, like: .footnote))
                .foregroundStyle(problem == nil ? .dim : .bad)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.horizontal, 2)
        }
        .onChange(of: name) { wrong = nil }
    }

    private func delete(_ one: CustomEmoji) -> some View {
        Button("Delete…", role: .destructive) { deleting = true }
            .buttonStyle(.quiet(wide: true))
            .disabled(busy)
            .padding(.top, -8)
            .confirmationDialog("Delete “\(one.name)”?", isPresented: $deleting, titleVisibility: .visible) {
                Button("Delete", role: .destructive) { work { client in try await offMain { try client.removeEmoji(id: one.id) } } }
            } message: {
                Text("It stays in the messages where you used it.")
            }
    }

    private func read(_ item: PhotosPickerItem) {
        reading?.cancel()
        wrong = nil
        reading = Task {
            do {
                let (made, called) = try await Chosen.emoji(out: item)
                if Task.isCancelled { return }
                picture = made
                look = EmojiLook(made)
                // Unless somebody wrote one.
                if name == suggested {
                    (name, suggested) = (called, called)
                    // To write another over it.
                    field.write(all: true)
                }
            } catch {
                if Task.isCancelled { return }
                wrong = error.text
            }
            reading = nil
        }
    }

    private func finish() {
        guard says.fine, !busy else { return }
        let (name, picture, there) = (name, picture, there)
        work { client in
            if let there { try await offMain { try client.saveEmoji(id: there.id, name: name) } } else if let picture {
                try await client.addEmoji(name: name, picture: picture)
            }
            making.made(name)
        }
    }

    private func work(_ does: @escaping (TetherClient) async throws -> Void) {
        guard let client = model.client else { return }
        busy = true
        wrong = nil
        Task {
            do {
                try await does(client)
                dismiss()
            } catch {
                wrong = error.text
                busy = false
            }
        }
    }
}

/// How it will look in a message, and as a reaction.
private struct EmojiPreview: View {
    let look: EmojiLook?
    @Environment(AppModel.self) private var model
    @Environment(\.mine) private var mine
    @Environment(\.locale) private var locale

    var body: some View {
        if let me = model.client?.account() {
            HStack(alignment: .top, spacing: 10) {
                Avatar(name: me.username, size: 36, picture: model.picture(me.userId)).padding(.top, 2)
                VStack(alignment: .leading, spacing: 2) {
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        Text(me.username).font(.look(15, .bold, like: .subheadline)).foregroundStyle(mine.across)
                        Text(Date.now, style: .time).font(.look(12, like: .caption)).foregroundStyle(.faint).layoutPriority(1)
                    }
                    HStack(spacing: 5) {
                        Text("breakfast?").font(.look(16))
                        emoji(23)
                    }
                    HStack(spacing: 6) {
                        emoji(19)
                        Text("2").font(.look(12.5, .semibold, like: .caption)).monospacedDigit().foregroundStyle(mine.count)
                    }
                    .padding(.leading, 8)
                    .padding(.trailing, 10)
                    .frame(minHeight: 28)
                    .background(mine.mine, in: .rect(cornerRadius: 9))
                    .padding(.top, 4)
                }
                .lineLimit(1)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .accessibilityHidden(true)
        }
    }

    @ViewBuilder
    private func emoji(_ side: CGFloat) -> some View {
        if let look { Emoji(look, side) } else { RoundedRectangle(cornerRadius: 5).fill(.higher).frame(width: side, height: side) }
    }
}

/// A picture somebody chose, and what its file is called.
struct Chosen: Transferable {
    let file: Data
    let name: String

    static var transferRepresentation: some TransferRepresentation {
        FileRepresentation(importedContentType: .image) { received in
            Chosen(file: try Data(contentsOf: received.file), name: received.file.lastPathComponent)
        }
    }

    static func emoji(out item: PhotosPickerItem) async throws -> (Data, String) {
        guard let chosen = try await item.loadTransferable(type: Chosen.self) else { throw Failure.unreadable }
        return try await chosen.emoji()
    }

    /// What's kept of it, a small picture or a small GIF, and what it could be called.
    func emoji() async throws -> (Data, String) {
        let still = try await offMain { [file] () -> Data? in
            // Nobody makes an emoji of a GIF that's longer. (A photo may be.)
            if file.count <= 30_000_000, pictureMoves(file: file) { return nil }
            guard let small = upright(file, longest: 192), let made = UIImage(cgImage: small).pngData() else { throw Failure.unreadable }
            return made
        }
        return (try await emojiOutOf(file: still ?? file), emojiNameOfFile(file: name))
    }

    private struct Failure: LocalizedError {
        let errorDescription: String?
        static let unreadable = Failure(errorDescription: "That picture can't be read.")
    }
}

/// An emoji's name: whatever can't be in one becomes what can, or goes, at once, and the cursor stays where it belongs. As wide as
/// what's in it.
struct NameField: UIViewRepresentable {
    @Binding var text: String
    let place: Place
    let onReturn: () -> Void

    /// Where it is, for whoever wants to write in it.
    @MainActor
    final class Place {
        fileprivate weak var view: UITextField? { didSet { if waits { write() } } }
        private var waits = false
        var writes: Bool { view?.isFirstResponder == true }

        /// `all`: over what's there.
        func write(all: Bool = false) {
            guard let view else { return waits = true }
            waits = false
            // Once what has just been put there is in it.
            Task {
                view.becomeFirstResponder()
                if all { view.selectAll(nil) }
            }
        }
    }

    final class Coordinator: NSObject, UITextFieldDelegate {
        var field: NameField
        init(_ field: NameField) { self.field = field }

        @objc func changed(_ view: UITextField) { field.text = view.text ?? "" }

        func textField(_ view: UITextField, shouldChangeCharactersIn range: NSRange, replacementString new: String) -> Bool {
            let fine = emojiName(written: new)
            let there = (view.text ?? "").utf16.count - range.length
            let fits = String(fine.prefix(max(0, 32 - there)))
            if fits == new { return true }
            guard let from = view.position(from: view.beginningOfDocument, offset: range.location),
                  let to = view.position(from: from, offset: range.length), let over = view.textRange(from: from, to: to) else { return false }
            view.replace(over, withText: fits)
            changed(view)
            return false
        }

        func textFieldShouldReturn(_ view: UITextField) -> Bool {
            field.onReturn()
            return false
        }
    }

    /// It's a bit wider than its room, or it would move what's in it before there's more of that for the next letter.
    final class Room: UIView {
        let field = UITextField()
        /// For the name alone: the colon stands right after it, as in any text, and the cursor between them. By itself, a field
        /// is never less wide than for what it says when there's none.
        var ideal: CGFloat {
            let name = field.text ?? ""
            let words = (name.isEmpty ? field.placeholder ?? "" : name) as NSString
            return words.size(withAttributes: field.font.map { [.font: $0] }).width
        }

        override func layoutSubviews() {
            super.layoutSubviews()
            field.frame = CGRect(x: 0, y: 0, width: bounds.width + (ideal > bounds.width + 20 ? 0 : 40), height: bounds.height)
        }
    }

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeUIView(context: Context) -> Room {
        let room = Room()
        let view = room.field
        room.addSubview(view)
        view.delegate = context.coordinator
        view.addTarget(context.coordinator, action: #selector(Coordinator.changed), for: .editingChanged)
        view.attributedPlaceholder = NSAttributedString(string: "name", attributes: [.foregroundColor: Tone.dim])
        view.font = .look(17)
        view.adjustsFontForContentSizeCategory = true
        view.textColor = Tone.ink.ui
        view.autocapitalizationType = .none
        view.autocorrectionType = .no
        view.spellCheckingType = .no
        view.smartQuotesType = .no
        view.smartDashesType = .no
        view.keyboardType = .asciiCapable
        view.returnKeyType = .done
        view.accessibilityLabel = "Name"
        view.accessibilityIdentifier = "emoji name"
        return room
    }

    func updateUIView(_ room: Room, context: Context) {
        let view = room.field
        context.coordinator.field = self
        view.isEnabled = context.environment.isEnabled
        view.tintColor = UIColor(context.environment.mine.line)
        if view.text != text { view.text = text }
        place.view = view
    }

    func sizeThatFits(_ proposal: ProposedViewSize, uiView room: Room, context: Context) -> CGSize? {
        CGSize(width: min(room.ideal, max(proposal.width ?? .infinity, 0)), height: room.field.intrinsicContentSize.height)
    }
}

/// All of yours.
struct YourEmojis: View {
    @Environment(AppModel.self) private var model
    @Environment(\.mine) private var mine
    @State private var making: Making?

    var body: some View {
        let own = model.emojis.own
        Page("Your Emojis", .back) {
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 98), spacing: 10)], spacing: 10) {
                        one("New", mine.line, "New Emoji", .new("")) {
                            Image(sign: .plus).across(28).foregroundStyle(mine.line)
                        }
                        .overlay { RoundedRectangle(cornerRadius: 18).strokeBorder(.highest, lineWidth: 1.5) }
                        ForEach(own) { emoji in
                            one(emoji.name, .dim, emoji.spoken, .yours(emoji)) { Emoji(model.emojis.look(emoji.id), 55) }
                                .background(.higher, in: .rect(cornerRadius: 18))
                        }
                    }
                    Text(
                        own.isEmpty ? "Pick a picture or a GIF and give it a name. Then you can use it in any chat, and as a reaction."
                            : "Tap one to change its name or delete it. They're on all your devices, end-to-end encrypted."
                    )
                    .font(.look(14.5, like: .subheadline))
                    .foregroundStyle(.dim)
                    .padding(.horizontal, 2)
                }
                .padding(.horizontal, 18)
                .padding(.top, 8)
                .padding(.bottom, 24)
                .frame(maxWidth: 620)
                .frame(maxWidth: .infinity)
                .animation(.snappy, value: own)
            }
        }
        .sheet(item: $making) { MakingEmoji($0) }
    }

    private func one(
        _ name: String, _ colour: Color, _ says: String, _ about: Making.About, @ViewBuilder picture: () -> some View
    ) -> some View {
        Button { making = Making(about: about) } label: {
            VStack(spacing: 10) {
                picture().frame(width: 55, height: 55)
                Text(name).font(.look(14.5, like: .subheadline)).foregroundStyle(colour).lineLimit(1)
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 12)
            .frame(maxWidth: .infinity, minHeight: 122)
            .contentShape(.rect)
        }
        .buttonStyle(.dims)
        .accessibilityLabel(says)
    }
}
