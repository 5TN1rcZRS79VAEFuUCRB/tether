import QuickLook
import SwiftUI

/// At most this many messages for one search.
private let mostHits: UInt32 = 200

/// Messages with these words in them, in one chat or in all of them.
func messages(_ client: TetherClient, with words: String, in conversation: String? = nil) async -> [Hit] {
    guard words.contains(where: { !$0.isWhitespace }) else { return [] }
    return (try? await offMain { try client.search(query: words, conversationId: conversation, limit: mostHits) }) ?? []
}

/// A message that was searched for: whose, when, and the words. In the list
/// of chats, the chat's name comes first.
struct HitRow: View {
    let hit: Hit
    var chat: Conversation?
    @Environment(AppModel.self) private var model

    private var sender: String { hit.message.outgoing ? "You" : hit.message.senderUsername }
    private var name: String { chat?.title ?? hit.message.senderUsername }
    private var hue: Hue { Hues.of(name) }

    /// The words, with those that were searched for standing out.
    private var words: Text {
        hit.snippet.reduce(Text(verbatim: "")) { whole, piece in
            whole + (piece.hit ? Text(verbatim: piece.text).font(.look(14, .bold, like: .subheadline)).foregroundStyle(hue.line) : Text(verbatim: piece.text))
        }
    }

    var body: some View {
        HStack(alignment: .top, spacing: 13) {
            Avatar(name: name, size: 38, picture: model.picture(chat.map(\.pictureId) ?? hit.message.senderUserId))
                // Its words line up with the chats' above it.
                .frame(width: 46)
            VStack(alignment: .leading, spacing: 1) {
                HStack(alignment: .firstTextBaseline) {
                    Text(chat?.title ?? sender).font(.look(15.5, .semibold)).foregroundStyle(.ink).lineLimit(1)
                    Spacer(minLength: 8)
                    Text(hit.message.date.brief).font(.look(12, like: .caption)).foregroundStyle(.faint)
                }
                // In a list of chats, whose words they are too, unless that's plain.
                (chat != nil && sender != chat?.title ? Text(verbatim: "\(sender): ") + words : words)
                    .font(.look(14, like: .subheadline))
                    .foregroundStyle(.dim)
                    .lineLimit(2)
            }
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 8)
        .contentShape(.rect)
        .accessibilityElement(children: .combine)
        .accessibilityHint("Shows it in the chat")
    }
}

/// One chat's messages, by the words in them.
struct SearchChatView: View {
    let client: TetherClient
    let conversation: Conversation
    let onShow: (String) -> Void
    @Environment(\.ground) private var ground
    @State private var words = ""
    @FocusState private var searching: Bool
    /// Nil before anything was looked for.
    @State private var hits: [Hit]?
    /// What they were found with.
    @State private var sought = ""

    var body: some View {
        Page("Search", .back) {
            VStack(spacing: 0) {
                SearchField(prompt: "Words in a message", text: $words, focused: $searching, ground: ground.row)
                    .textInputAutocapitalization(.never)
                    .padding(.horizontal, 14)
                    .padding(.top, 4)
                    .padding(.bottom, 8)
                ZStack {
                    if hits?.isEmpty == true {
                        Nothing("Nothing Found", .search, "No message here has “\(sought)” in it.")
                    } else if hits == nil {
                        Nothing("Search in \(conversation.title)", .search, "Find a message by the words in it.")
                    } else {
                        List(hits ?? [], id: \.message.id) { hit in
                            Button { onShow(hit.message.id) } label: { HitRow(hit: hit) }.buttonStyle(.dims).plainRow()
                        }
                        .listStyle(.plain)
                        .scrollContentBackground(.hidden)
                        .scrollDismissesKeyboard(.immediately)
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .melts(with: sought)
            }
        }
        // Ready to type.
        .onAppear { searching = true }
        .task(id: words) {
            // Not for every letter.
            guard (try? await Task.sleep(for: .milliseconds(150))) != nil else { return }
            let found = await Tether.messages(client, with: words, in: conversation.id)
            guard !Task.isCancelled else { return }
            (hits, sought) = (words.allSatisfy(\.isWhitespace) ? nil : found, words)
        }
    }
}

private let pageSize: UInt32 = 60

/// A list read a page at a time, as it's scrolled to its end.
@MainActor @Observable
private final class Paged<Item: Sendable> {
    /// Nil until the first have been read.
    private(set) var items: [Item]?
    @ObservationIgnored private var done = false
    @ObservationIgnored private var reading = false
    @ObservationIgnored private let at: (Item) -> Int64
    @ObservationIgnored private let read: @Sendable (Int64?) throws -> [Item]

    init(at: @escaping (Item) -> Int64, read: @escaping @Sendable (Int64?) throws -> [Item]) {
        self.at = at
        self.read = read
    }

    /// The next ones, unless there are none.
    func more() async {
        guard !done, !reading else { return }
        reading = true
        let before = items?.last.map(at)
        let read = read
        let next = (try? await offMain { try read(before) }) ?? []
        items = (items ?? []) + next
        done = next.isEmpty
        reading = false
    }

    /// This one is on screen: near the end, read on.
    func showing(_ index: Int) async {
        if index >= (items?.count ?? 0) - Int(pageSize) / 2 { await more() }
    }
}

/// Everything that was sent in a chat besides words: photos and videos,
/// files, and links.
struct SharedView: View {
    enum Kind: String, CaseIterable { case photos = "Photos", files = "Files", links = "Links" }

    let client: TetherClient
    let conversation: Conversation
    let onShow: (String) -> Void
    @State private var kind = Kind.photos
    @State private var forwarding: Forwarded?
    @State private var said: String?

    var body: some View {
        Page("Photos, Files and Links", .back) {
            VStack(spacing: 0) {
                Segments(choices: Kind.allCases.map { ($0, $0.rawValue) }, chosen: $kind)
                    .frame(maxWidth: 480)
                    .padding(.horizontal, 14)
                    .padding(.top, 4)
                    .padding(.bottom, 8)
                ZStack {
                    switch kind {
                    case .photos: SharedPhotos(client: client, id: conversation.id, onShow: onShow, onForward: forward, said: $said)
                    case .files: SharedFiles(client: client, id: conversation.id, onShow: onShow, onForward: forward)
                    case .links: SharedLinks(client: client, id: conversation.id, onShow: onShow)
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .melts(with: kind)
            }
        }
        .sheet(item: $forwarding) { ForwardView(client: client, from: conversation.id, messages: $0.ids) { said = $0 } }
        .saying($said)
    }

    private func forward(_ message: Message) { forwarding = Forwarded(ids: [message.id]) }
}

/// Messages on their way to another chat.
struct Forwarded: Identifiable {
    let ids: [String]
    var id: String { ids.joined(separator: " ") }
}

private struct SharedPhotos: View {
    let client: TetherClient
    let id: String
    let onShow: (String) -> Void
    let onForward: (Message) -> Void
    @Binding var said: String?
    @Environment(AppModel.self) private var model
    @State private var photos: Paged<Message>
    @State private var viewing: Sight?

    init(client: TetherClient, id: String, onShow: @escaping (String) -> Void, onForward: @escaping (Message) -> Void, said: Binding<String?>) {
        (self.client, self.id, self.onShow, self.onForward, _said) = (client, id, onShow, onForward, said)
        _photos = State(initialValue: Paged(at: { $0.receivedAt }) {
            try client.shared(conversationId: id, kind: .media, before: $0, limit: pageSize)
        })
    }

    private struct Place: Identifiable {
        let index: Int
        let sight: Sight
        var id: String { sight.id }
    }

    private struct Month: Identifiable {
        /// Its name.
        let id: String
        var places: [Place] = []
    }

    /// Month by month, the newest first.
    private var months: [Month] {
        var found: [Month] = []
        for (index, message) in (photos.items ?? []).enumerated() {
            guard case .attachment(let attachment) = message.body else { continue }
            let name = message.date.monthName
            if found.last?.id != name { found.append(Month(id: name)) }
            found[found.count - 1].places.append(Place(index: index, sight: Sight(attachment: attachment, message: message)))
        }
        return found
    }

    var body: some View {
        ScrollView {
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 108), spacing: 3)], spacing: 3) {
                ForEach(months) { month in
                    Section {
                        ForEach(month.places) { place in
                            Button { show(place.sight) } label: {
                                SmallPicture(client: client, attachment: place.sight.attachment).origin(of: place.id, corner: 5)
                            }
                                .buttonStyle(.plain)
                                .contextMenu { SharedMenu(message: place.sight.message, onShow: onShow, onForward: onForward) }
                                .task { await photos.showing(place.index) }
                        }
                    } header: {
                        Heading(month.id).frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 12).padding(.top, 12).padding(.bottom, 4)
                    }
                }
            }
            .padding(3)
        }
        .accessibilityIdentifier("shared photos")
        .overlay { if photos.items?.isEmpty == true { NoneYet(kind: "Photos and Videos", sign: .images) } }
        .task { await photos.more() }
        .fullScreenCover(item: $viewing) { sight in
            Viewer(client: client, sights: months.flatMap { $0.places.map(\.sight) }, start: sight, onForward: onForward) { show(nil) }
        }
        // It would cover the call.
        .onChange(of: model.calls.active?.uuid) { viewing = nil }
    }

    private func show(_ sight: Sight?) { withTransaction(.still) { viewing = sight } }
}

private struct SharedFiles: View {
    let client: TetherClient
    let id: String
    let onShow: (String) -> Void
    let onForward: (Message) -> Void
    @State private var files: Paged<Message>
    @State private var opened = OpenedFile()

    init(client: TetherClient, id: String, onShow: @escaping (String) -> Void, onForward: @escaping (Message) -> Void) {
        (self.client, self.id, self.onShow, self.onForward) = (client, id, onShow, onForward)
        _files = State(initialValue: Paged(at: { $0.receivedAt }) {
            try client.shared(conversationId: id, kind: .files, before: $0, limit: pageSize)
        })
    }

    var body: some View {
        List {
            if let error = opened.error { ErrorText(error).padding(.horizontal, 10).plainRow() }
            ForEach(Array((files.items ?? []).enumerated()), id: \.element.id) { index, message in
                if case .attachment(let attachment) = message.body {
                    Button { opened.open(client, attachment) } label: {
                        SharedLabel(
                            sign: .fileText, title: attachment.name,
                            detail: "\(Int64(attachment.size).formatted(.byteCount(style: .file))) · \(message.from)"
                        ) { if opened.loading == attachment.fileId { Fetching(client: client, attachment: attachment) } }
                    }
                    .buttonStyle(.dims)
                    .contextMenu { SharedMenu(message: message, onShow: onShow, onForward: onForward) }
                    .task { await files.showing(index) }
                    .plainRow()
                }
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .overlay { if files.items?.isEmpty == true { NoneYet(kind: "Files", sign: .fileText) } }
        .task { await files.more() }
        .opening(opened)
    }
}

private struct SharedLinks: View {
    let client: TetherClient
    let id: String
    let onShow: (String) -> Void
    @State private var links: Paged<SharedLink>
    @Environment(\.openURL) private var openURL

    init(client: TetherClient, id: String, onShow: @escaping (String) -> Void) {
        (self.client, self.id, self.onShow) = (client, id, onShow)
        _links = State(initialValue: Paged(at: { $0.message.receivedAt }) {
            try client.sharedLinks(conversationId: id, before: $0, limit: pageSize)
        })
    }

    var body: some View {
        List {
            ForEach(Array((links.items ?? []).enumerated()), id: \.offset) { index, link in
                Button { if let url = URL(string: link.url) { openURL(url) } } label: {
                    SharedLabel(
                        sign: .link, title: link.title ?? link.address,
                        detail: (link.title == nil ? "" : "\(link.address) · ") + link.message.from
                    ) {}
                }
                .buttonStyle(.dims)
                .contextMenu {
                    Button("Show in Chat", sign: .messageSquare) { onShow(link.message.id) }
                    Button("Copy Link", sign: .copy) { UIPasteboard.general.string = link.url }
                }
                .task { await links.showing(index) }
                .plainRow()
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .overlay { if links.items?.isEmpty == true { NoneYet(kind: "Links", sign: .link) } }
        .task { await links.more() }
    }
}

private struct SharedMenu: View {
    let message: Message?
    let onShow: (String) -> Void
    let onForward: (Message) -> Void

    var body: some View {
        if let message {
            Button("Show in Chat", sign: .messageSquare) { onShow(message.id) }
            Button("Forward…", sign: .forward) { onForward(message) }
        }
    }
}

private struct NoneYet: View {
    let kind: String
    let sign: Sign

    var body: some View { Nothing("No \(kind)", sign, "Those sent in this chat show up here.") }
}

/// A file or a link: what it is, and whose.
private struct SharedLabel<Trailing: View>: View {
    let sign: Sign
    let title: String
    let detail: String
    @ViewBuilder let trailing: Trailing
    @Environment(\.mine) private var mine

    var body: some View {
        HStack(spacing: 12) {
            Image(sign: sign)
                .across(20)
                .foregroundStyle(mine.line)
                .frame(width: 40, height: 40)
                .background(mine.middle, in: .rect(cornerRadius: 10))
            VStack(alignment: .leading, spacing: 1) {
                Text(title).font(.look(15.5, .medium)).foregroundStyle(.ink).lineLimit(1).truncationMode(.middle)
                Text(detail).font(.look(13, like: .footnote)).foregroundStyle(.dim).lineLimit(1)
            }
            Spacer(minLength: 0)
            trailing
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 7)
        .contentShape(.rect)
    }
}

private extension SharedLink {
    /// The link without what every link starts with.
    var address: String {
        let rest = url.split(separator: "://", maxSplits: 1).last.map { String($0) } ?? url
        let short = rest.hasPrefix("www.") ? String(rest.dropFirst(4)) : rest
        return short.hasSuffix("/") ? String(short.dropLast()) : short
    }
}

private extension Message {
    /// "You, Yesterday"
    @MainActor
    var from: String { "\(outgoing ? "You" : senderUsername), \(date.brief)" }
}

/// A file being looked at, in the iPhone's own viewer. Its decrypted copy
/// goes once that closes.
@MainActor @Observable
final class OpenedFile {
    private(set) var file: SharedFile?
    /// Which one is being fetched.
    private(set) var loading: String?
    private(set) var error: String?

    func open(_ client: TetherClient, _ attachment: Attachment) {
        guard loading == nil, !attachment.made else { return }
        loading = attachment.fileId
        error = nil
        Task {
            do { file = try SharedFile(try await client.downloadAttachment(attachment: attachment), name: attachment.name) } catch {
                self.error = error.text
            }
            loading = nil
        }
    }

    func close() {
        file?.delete()
        file = nil
    }
}

extension View {
    func opening(_ opened: OpenedFile) -> some View {
        quickLookPreview(Binding { opened.file?.url } set: { if $0 == nil { opened.close() } })
    }
}

/// Whom to send messages on to: one chat or several.
struct ForwardView: View {
    let client: TetherClient
    /// The chat they're from.
    let from: String
    let messages: [String]
    /// What to say once they're on their way.
    let onSent: (String) -> Void
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var chats: [Conversation] = []
    @State private var chosen: [String] = []
    @State private var search = ""
    @FocusState private var searching: Bool
    @State private var busy = false
    @State private var error: String?

    private var found: [Conversation] { matching(chats, search) }

    var body: some View {
        Page("Forward to…", .cancel, busy: busy) {
            VStack(spacing: 0) {
                SearchField(prompt: "Search", text: $search, focused: $searching, ground: .higher)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .padding(.horizontal, 14)
                    .padding(.top, 4)
                    .padding(.bottom, 8)
                ErrorText(error).font(.look(14, like: .footnote)).padding(.horizontal, 18).padding(.bottom, 6)
                ZStack {
                    if found.isEmpty, !search.isEmpty {
                        Nothing("Nobody Found", .search, "No chat or person is called “\(search)”.")
                    } else {
                        ScrollView {
                            Folk {
                                ForEach(found, id: \.id) { chat in
                                    let on = chosen.contains(chat.id)
                                    Button {
                                        if on { chosen.removeAll { $0 == chat.id } } else { chosen.append(chat.id) }
                                    } label: {
                                        TickLabel(name: chat.title, picture: model.picture(chat.pictureId), on: on)
                                    }
                                    .buttonStyle(.person)
                                    .accessibilityAddTraits(on ? .isSelected : [])
                                }
                            }
                            .padding(.horizontal, 18)
                        }
                        .scrollDismissesKeyboard(.immediately)
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .melts(with: search)
            }
        } foot: {
            MainButton(title: chosen.count > 1 ? "Send to \(chosen.count)" : "Send", ready: !chosen.isEmpty, busy: busy, action: send)
        }
        .window()
        .task {
            let client = client
            chats = ((try? await offMain { try client.conversations() }) ?? []).filter { $0.state == .active }
        }
    }

    private func send() {
        let wanted = chats.filter { chosen.contains($0.id) }
        (busy, error) = (true, nil)
        Task {
            var failed: [Conversation] = []
            for chat in wanted {
                do { try await client.forward(conversationId: from, messageIds: messages, to: chat.id) } catch { failed.append(chat) }
            }
            if failed.isEmpty {
                onSent(wanted.count == 1 ? "Sent to \(wanted[0].title)" : "Sent to \(wanted.count) chats")
                dismiss()
            } else {
                // Only those are tried again.
                (chosen, busy) = (failed.map(\.id), false)
                error = "Couldn't send it to \(failed.map(\.title).joined(separator: ", "))."
            }
        }
    }
}

/// Someone, or a chat, to tick.
struct TickLabel: View {
    let name: String
    let picture: UIImage?
    let on: Bool

    var body: some View {
        HStack {
            PersonLabel(name: name, initial: name, picture: picture)
            Tick(on: on, hue: Hues.of(name))
        }
    }
}

/// The chats whose name, or someone in them, has what's searched for: the
/// best matches first.
func matching(_ chats: [Conversation], _ search: String) -> [Conversation] {
    let wanted = tidy(search)
    guard !wanted.isEmpty else { return chats }
    let names = chats.filter { $0.title.lowercased().contains(wanted) }
    let members = chats.filter { chat in
        !chat.title.lowercased().contains(wanted) && chat.members.contains { $0.username.contains(wanted) }
    }
    return names.filter { $0.title.lowercased().hasPrefix(wanted) } + names.filter { !$0.title.lowercased().hasPrefix(wanted) } + members
}

/// What was typed to find someone, as usernames are written.
func tidy(_ typed: String) -> String {
    String(typed.trimmingCharacters(in: .whitespaces).lowercased().drop { $0 == "@" })
}

/// Whether someone could be called that.
func isUsername(_ name: String) -> Bool {
    name.range(of: "^[a-z][a-z0-9_.]{2,31}$", options: .regularExpression) != nil
}

extension View {
    /// Says that something worked, for a moment.
    func saying(_ text: Binding<String?>) -> some View { modifier(Saying(text: text)) }
}

private struct Saying: ViewModifier {
    @Binding var text: String?

    func body(content: Content) -> some View {
        content
            .overlay(alignment: .top) {
                if let text {
                    Text(text)
                        .font(.look(14.5, .semibold, like: .subheadline))
                        .foregroundStyle(.print)
                        .padding(.horizontal, 16)
                        .padding(.vertical, 10)
                        .background(.paper, in: .rect(cornerRadius: 12))
                        .shadow(color: .black.opacity(0.3), radius: 10, y: 4)
                        .padding(12)
                        .transition(.move(edge: .top).combined(with: .opacity))
                }
            }
            .animation(.snappy(duration: 0.25), value: text)
            .task(id: text) {
                guard let text else { return }
                AccessibilityNotification.Announcement(text).post()
                if (try? await Task.sleep(for: .seconds(2.5))) != nil { self.text = nil }
            }
    }
}
