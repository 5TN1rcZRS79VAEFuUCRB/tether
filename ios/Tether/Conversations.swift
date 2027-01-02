import SwiftUI

struct ConversationsView: View {
    let client: TetherClient
    @Binding var settings: Settings?
    @Environment(AppModel.self) private var model
    @Environment(\.mine) private var mine
    @Environment(\.horizontalSizeClass) private var width
    @Environment(\.verticalSizeClass) private var height
    @State private var conversations: [Conversation] = []
    /// Who's on the line over the chats. It's by who wrote last, but only at first: nobody should jump to and fro.
    @State private var people: [String] = []
    @State private var around = PeopleLine.Around()
    /// The conversation that's open: beside the list on an iPad, over it on an iPhone.
    @State private var open: String?
    /// The one that's about to, once what it opens with has been read.
    @State private var coming: String?
    @State private var openings = Openings()
    /// A message to show in it, once it's open.
    @State private var goTo: String?
    @State private var sheet: Sheet?
    @State private var search = ""
    @FocusState private var searching: Bool
    /// Messages with what's searched for in them.
    @State private var hits: [Hit] = []
    /// What was searched for last, and is done.
    @State private var sought = ""
    @State private var typing: [String: [String]] = [:]
    @State private var again = Again()
    /// False until the chats were read, so it doesn't say there are none first.
    @State private var loaded = false
    /// How often a notification's chat took the place of the one that was open: it doesn't slide in then.
    @State private var turned = 0
    /// Tether has only just begun, for a chat. Until that's there, the list isn't either.
    @State private var begins = false
    @State private var starting = false
    @State private var startError: String?
    /// Somebody on the line couldn't be written to.
    @State private var problem: String?
    /// Being asked for how long, after swiping.
    @State private var muting: Conversation?
    /// A group you're out of, on its way off the list.
    @State private var deleting: Conversation?

    private enum Sheet: String, Identifiable {
        case new, group
        var id: String { rawValue }
    }

    /// There's room for the list and a chat beside each other. Not on a large iPhone held sideways: it's too low.
    private var beside: Bool { width == .regular && height == .regular }

    var body: some View {
        pages
            .opacity(begins ? 0 : 1)
            .confirmationDialog(
                "Mute \(muting?.title ?? "")", isPresented: Binding { muting != nil } set: { if !$0 { muting = nil } },
                titleVisibility: .visible, presenting: muting
            ) { chat in
                MuteChoices { mute(chat, until: $0) }
            }
            .confirmationDialog(
                "Delete \(deleting?.title ?? "")?", isPresented: Binding { deleting != nil } set: { if !$0 { deleting = nil } },
                titleVisibility: .visible, presenting: deleting
            ) { chat in
                Button("Delete Chat", role: .destructive) {
                    if showing == chat.id { open = nil }
                    try? client.forget(conversationId: chat.id)
                }
            } message: { _ in
                Text("It goes from your list, with all its messages on this \(UIDevice.current.model). The others keep theirs.")
            }
            .alert(problem ?? "", isPresented: Binding { problem != nil } set: { if !$0 { problem = nil } }) { Button("OK") {} }
            .task { refresh() }
            .onReceive(model.events) { _ in refresh() }
            // Back from a chat: what was read there isn't unread here. (The list
            // may have counted a message that came in before the chat marked it read.)
            .onChange(of: open) { refresh() }
            .onChange(of: open != nil && !beside, initial: true) { _, covered in
                if covered { return around.covered = true }
                // Once its page has gone.
                Task {
                    try? await Task.sleep(for: .milliseconds(450))
                    if open == nil || beside { around.covered = false }
                }
            }
            .onChange(of: model.openRequest, initial: true) { before, _ in
                guard let wanted = model.openRequest else { return }
                model.openRequest = nil
                // From a notification, Tether may only be coming into sight, or have just begun. Then the chat is there already,
                // and doesn't come in over the list.
                let slides = before != wanted && UIApplication.shared.applicationState == .active
                if slides { closeWindows() } else { atOnce { closeWindows() } }
                begins = before == wanted
                go(to: wanted, slides: slides)
            }
            // A sheet would cover the call.
            .onChange(of: model.calls.active?.uuid) { closeWindows() }
            .sheet(item: $sheet) { sheet in
                switch sheet {
                case .new: NewChatView(client: client) { self.sheet = .group } onStarted: { await begin($0) }
                case .group:
                    PeopleSheet(client: client, title: "New Group", action: "Create", named: true) { name, people in
                        await begin(try await client.createGroup(name: name, usernames: people))
                    }
                }
            }
    }

    private func closeWindows() {
        if !model.showingKey { (sheet, settings) = (nil, nil) }
    }

    @ViewBuilder
    private var pages: some View {
        if beside {
            HStack(spacing: 0) {
                list.frame(width: 340)
                ZStack {
                    if let open { chat(open) } else { nothingOpen }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(.ground)
                .melts(with: open, beyond: .all)
            }
        } else {
            NavigationStack(path: Binding { open.map { [$0] } ?? [] } set: { open = $0.last }) {
                list.ownHead().navigationDestination(for: String.self) { chat($0).ownHead() }
            }
            .melts(with: turned, beyond: .all)
        }
    }

    private func chat(_ id: String) -> some View {
        ChatPage(client: client, first: id, goTo: $goTo, beside: beside, opening: openings.of(id)) { open = nil }.id(id)
    }

    /// Open that chat, at this message if there's one. Its page comes in with everything on it: what it opens with is read
    /// first, which takes no time anybody would notice.
    private func go(to chat: String, at message: String? = nil, slides: Bool = true) {
        guard chat != coming else { return }
        if chat == open, coming == nil {
            if let message { goTo = message }
            return
        }
        coming = chat
        Task {
            await openings.read(client, model.emojis, chat, wanted: message)
            // Another one was chosen meanwhile.
            guard coming == chat else { return }
            coming = nil
            goTo = message
            if open != nil {
                closeKeyboard()
                if slides { turned += 1 }
            }
            if slides { open = chat } else { atOnce { open = chat } }
            begins = false
        }
    }

    /// A chat from a window: it's there already as that goes.
    private func begin(_ chat: String) async {
        closeKeyboard()
        await openings.read(client, model.emojis, chat, wanted: nil)
        (coming, goTo) = (nil, nil)
        atOnce { open = chat }
        // Once its page has been made.
        try? await Task.sleep(for: .milliseconds(80))
        sheet = nil
    }

    /// The open one as the list has it: it may have become part of another.
    private var showing: String? { (coming ?? open).map { model.partOf[$0] ?? $0 } }

    @ViewBuilder
    private var nothingOpen: some View {
        if conversations.isEmpty {
            // The list beside it says how to start.
            Text(loaded ? "Your chats open here." : "").foregroundStyle(.dim)
        } else {
            Nothing("Pick Up Where You Left Off", .messagesSquare, "Choose a chat from the list, or start a new one.") {
                Button("New Chat") { sheet = .new }.buttonStyle(.quiet())
            }
        }
    }

    // MARK: The list

    private var list: some View {
        // Only beside its chat does the list have a chosen row. On the way back to a list that has a page to itself, giving
        // the choice up as the finger lets go made iOS leave out the rest of the way: the chat was gone in one picture.
        List(selection: Binding { beside ? showing : nil } set: { if let chat = $0 { go(to: chat) } else { open = nil } }) {
            if search.isEmpty, !people.isEmpty {
                PeopleLine(mates: mates, around: around, onTap: talk)
                    .plainRow(.init(top: 0, leading: 0, bottom: 6, trailing: 0))
                    .selectionDisabled()
            }
            ForEach(Array(found.enumerated()), id: \.element.id) { at, conversation in
                // The one that goes up goes over the others.
                row(conversation).background(InFront(by: -at).allowsHitTesting(false)).plainRow()
            }
            if let username = searchedUsername { startRow(username).plainRow().selectionDisabled() }
            if !hits.isEmpty {
                Text("Messages")
                    .font(.look(13, .semibold, like: .footnote))
                    .foregroundStyle(.dim)
                    .accessibilityAddTraits(.isHeader)
                    .plainRow(.init(top: 14, leading: 18, bottom: 6, trailing: 18))
                    .selectionDisabled()
                ForEach(hits, id: \.message.id) { hit in
                    if let chat = conversations.first(where: { $0.id == hit.message.conversationId }) {
                        Button { go(to: chat.id, at: hit.message.id) } label: { HitRow(hit: hit, chat: chat) }
                            .buttonStyle(.dims)
                            .plainRow()
                            .selectionDisabled()
                    }
                }
            }
        }
        .listStyle(.plain)
        .onScroll { around.scrolls = $0 }
        .scrollContentBackground(.hidden)
        .environment(\.defaultMinListRowHeight, 0)
        .contentMargins(.bottom, 10, for: .scrollContent)
        .scrollDismissesKeyboard(.immediately)
        .overlay { emptyList }
        .melts(with: [search, sought])
        .safeAreaInset(edge: .top, spacing: 0) { head }
        .safeAreaInset(edge: .bottom, spacing: 0) { you.hidden() }
        // Under the keyboard too: there may be a moment before that's drawn.
        .background { Color.side.ignoresSafeArea() }
        // The keyboard of the chat beside it, or of the one that's just been left, isn't the list's.
        .ignoresSafeArea(.keyboard, edges: searching ? [] : .bottom)
        // The one for searching slides over it.
        .overlay {
            VStack(spacing: 0) {
                Spacer(minLength: 0)
                me.leftOut(while: searching)
            }
            .ignoresSafeArea(.keyboard, edges: .bottom)
        }
        .onChange(of: search) { startError = nil }
        .task(id: search) {
            // Not for every letter.
            guard (try? await Task.sleep(for: .milliseconds(150))) != nil else { return }
            let found = await messages(client, with: search)
            if !Task.isCancelled { (hits, sought) = (found, search) }
        }
    }

    private var head: some View {
        VStack(spacing: 0) {
            if height == .compact {
                // Held sideways there's little room above each other.
                HStack(spacing: 12) {
                    name(28)
                    field
                    newChat
                }
                .padding(.leading, 16)
                .padding(.trailing, 10)
                .padding(.vertical, 6)
            } else {
                HStack(spacing: 0) {
                    name(36)
                    Spacer(minLength: 0)
                    newChat
                }
                .padding(.leading, 16)
                .padding(.trailing, 10)
                .frame(height: 62)
                field.padding(.horizontal, 14).padding(.bottom, 12)
            }
            OfflineBar()
        }
        .background(.side)
        .background {
            // For a keyboard only.
            Button("Search") { searching = true }.keyboardShortcut("f").opacity(0).accessibilityHidden(true)
        }
    }

    private func name(_ high: CGFloat) -> some View {
        Image("drawn-name")
            .resizable()
            .scaledToFit()
            .frame(height: high)
            .accessibilityLabel("Tether")
            .accessibilityAddTraits(.isHeader)
    }

    private var field: some View {
        SearchField(prompt: "Search or type a username", text: $search, focused: $searching)
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
    }

    private var newChat: some View {
        SignButton("New Chat", .squarePen, across: 22) { sheet = .new }
            .foregroundStyle(.dim)
            .keyboardShortcut("n")
            .accessibilityIdentifier("compose")
    }

    /// You, and the way to everything about you.
    private var me: some View {
        Button { settings = Settings(client: client) } label: { you }
            .buttonStyle(.dims)
            .keyboardShortcut(",")
            .accessibilityElement(children: .ignore)
            .accessibilityAddTraits(.isButton)
            .accessibilityLabel("Account")
            .background(.side)
    }

    private var you: some View {
        let account = client.account()
        return HStack(spacing: 10) {
            Avatar(name: account.username, size: 34, picture: model.picture(account.userId))
            Text(account.username).font(.look(14.5, .semibold, like: .subheadline)).foregroundStyle(.ink).lineLimit(1)
            Spacer(minLength: 0)
            Image(sign: .settings2).across(21).foregroundStyle(.dim)
        }
        .padding(.leading, 18)
        .padding(.trailing, 20)
        .frame(minHeight: height == .compact ? 48 : 58)
        .contentShape(.rect)
    }

    @ViewBuilder
    private var emptyList: some View {
        if loaded, conversations.isEmpty, search.isEmpty {
            Nothing("No Chats Yet", .messagesSquare, "All you need is someone's username.") {
                Button("Start a Chat") { sheet = .new }.buttonStyle(.tinted())
            }
        } else if found.isEmpty, hits.isEmpty, !search.isEmpty, sought == search, searchedUsername == nil {
            Nothing("No Results for “\(search)”", .search, "Check the spelling or try something else.")
        }
    }

    private func row(_ conversation: Conversation) -> some View {
        ConversationRow(
            conversation: conversation, isOpen: showing == conversation.id, typing: typing[conversation.id] ?? []
        ) { model.calls.start(conversation, callId: $0, video: false) }
            .swipeActions(edge: .leading) {
                pinButton(conversation).tint(.highest)
                if conversation.state == .active { readButton(conversation).tint(Hues.of(conversation.title).high) }
            }
            .swipeActions(edge: .trailing) {
                if conversation.state == .left {
                    // Not marked destructive: the row would go before you've said so.
                    deleteButton(conversation).tint(.leave)
                } else if conversation.muted {
                    unmuteButton(conversation).tint(.highest)
                } else {
                    Button("Mute", sign: .bellOff) { muting = conversation }.tint(.highest)
                }
            }
            .contextMenu {
                // Accepting a request comes first.
                if conversation.state == .active { readButton(conversation) }
                pinButton(conversation)
                if conversation.state == .left {
                    deleteButton(conversation, role: .destructive)
                } else if conversation.muted {
                    unmuteButton(conversation)
                } else {
                    Menu("Mute", sign: .bellOff) { MuteChoices { mute(conversation, until: $0) } }
                }
            } preview: {
                ChatPeek(client: client, chat: conversation).environment(model).environment(\.mine, mine)
            }
    }

    private func pinButton(_ chat: Conversation) -> some View {
        Button(chat.pinned ? "Unpin" : "Pin", sign: chat.pinned ? .pinOff : .pin) {
            try? client.setPinned(conversationId: chat.id, pinned: !chat.pinned)
        }
    }

    private func unmuteButton(_ chat: Conversation) -> some View {
        Button("Unmute", sign: .bell) { try? client.setMuted(conversationId: chat.id, muted: false, until: nil) }
    }

    private func mute(_ chat: Conversation, until: Int64?) {
        try? client.setMuted(conversationId: chat.id, muted: true, until: until)
    }

    @ViewBuilder
    private func readButton(_ chat: Conversation) -> some View {
        if chat.news > 0 || chat.markedUnread {
            Button("Mark as Read", sign: .messageSquareCheck) { Task { await model.read(chat.id) } }
        } else {
            Button("Mark as Unread", sign: .messageSquareDot) {
                // Open beside the list, it would be read again at once.
                if showing == chat.id { open = nil }
                Task { try? await offMain { try client.markUnread(conversationId: chat.id) } }
            }
        }
    }

    private func deleteButton(_ chat: Conversation, role: ButtonRole? = nil) -> some View {
        Button("Delete Chat", sign: .trash2, role: role) { deleting = chat }
    }

    // MARK: Who and what there is

    /// Something changed.
    private func refresh() { again.read { await reload() } }

    private func reload() async {
        let (client, known) = (client, conversations.map(\.id))
        if let (types, read, hues) = try? await offMain({
            // First, and shown with them: what somebody has written takes the place of the word that they're typing.
            let types = Dictionary(uniqueKeysWithValues: known.map { ($0, client.typing(conversationId: $0)) })
            let read = try client.conversations()
            return (types, read, Hues.given(read, client))
        }) {
            await model.look(up: read.compactMap(\.pictureId) + read.flatMap(\.members).prefix(60).map(\.userId))
            Hues.shared.know(hues)
            learn(read)
            // A chat that moved, as when it's pinned, is seen to move.
            if read != conversations { withAnimation(loaded ? .snappy(duration: 0.25) : nil) { conversations = read } }
            if types != typing { typing = types }
        }
        loaded = true
    }

    /// Who's on the line.
    private func learn(_ chats: [Conversation]) {
        let account = client.account()
        var names = [account.userId: account.username]
        for person in chats.flatMap(\.members) { names[person.userId] = person.username }
        model.ids = Dictionary(names.map { ($0.value, $0.key) }) { one, _ in one }
        var there = Set<String>()
        let now = chats.filter { $0.state == .active }.flatMap(\.members)
            .filter { !$0.blocked && there.insert($0.userId).inserted }.map(\.userId)
        let known = Set(people)
        people = people.filter(there.contains) + now.filter { !known.contains($0) }
    }

    private var mates: [PeopleLine.Mate] {
        let chats = conversations.filter { $0.state == .active }
        let known = Dictionary(chats.flatMap(\.members).map { ($0.userId, $0.username) }) { one, _ in one }
        let writing = Set(chats.flatMap { typing[$0.id] ?? [] })
        return people.prefix(40).compactMap { id in
            known[id].map { .init(id: id, name: $0, hue: Hues.of($0), picture: model.picture(id), typing: writing.contains($0)) }
        }
    }

    /// Open the chat with only them, or start it.
    private func talk(to mate: PeopleLine.Mate) {
        if let chat = conversations.first(where: { $0.kind == .dm && $0.members.first?.userId == mate.id }) {
            go(to: chat.id)
            return
        }
        guard !starting else { return }
        starting = true
        Task {
            do { go(to: try await client.startDm(username: mate.name)) } catch { problem = error.text }
            starting = false
        }
    }

    private var found: [Conversation] { matching(conversations, search) }

    /// What's searched for, if it could be the username of someone you have no chat with.
    private var searchedUsername: String? {
        let name = tidy(search)
        return isUsername(name) && !conversations.contains { $0.kind == .dm && $0.title == name } ? name : nil
    }

    private func startRow(_ username: String) -> some View {
        Button {
            starting = true
            startError = nil
            Task {
                do {
                    let id = try await client.startDm(username: username)
                    search = ""
                    searching = false
                    go(to: id)
                } catch {
                    startError = error.text
                }
                starting = false
            }
        } label: {
            HStack(spacing: 13) {
                Avatar(name: username, size: 46, picture: nil)
                VStack(alignment: .leading, spacing: 1) {
                    Text("Message @\(username)").font(.look(16, .semibold)).foregroundStyle(.ink)
                    Text(startError ?? (starting ? "Looking…" : "Start a new chat"))
                        .font(.look(14, like: .subheadline))
                        .foregroundStyle(startError == nil ? .dim : .bad)
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 8)
            .frame(minHeight: 66)
            .contentShape(.rect)
        }
        .buttonStyle(.dims)
        .disabled(starting)
    }
}

extension Conversation {
    /// The call that's going on in it, if it's yours to join.
    var call: OngoingCall? { state == .active ? ongoingCall : nil }

    /// How much is unread. That a call began isn't counted while it goes on: the list says so by itself.
    var news: UInt32 { call?.unread == true && unread > 0 ? unread - 1 : unread }
}

/// The chat a page was opened for. When that becomes part of another with the
/// same person, it goes on in place as that one, keyboard and all.
private struct ChatPage: View {
    let client: TetherClient
    let first: String
    @Binding var goTo: String?
    let beside: Bool
    let opening: Opening?
    let onClose: () -> Void
    @Environment(AppModel.self) private var model

    var body: some View {
        ChatView(client: client, id: model.partOf[first] ?? first, goTo: $goTo, beside: beside, opening: opening, onClose: onClose)
    }
}

private struct ConversationRow: View {
    let conversation: Conversation
    let isOpen: Bool
    let typing: [String]
    /// Get into the call that's going on, or back to it.
    let onJoin: (String) -> Void
    @Environment(AppModel.self) private var model
    @Environment(\.dynamicTypeSize) private var textSize

    private var hue: Hue { Hues.of(conversation.title) }

    private var unread: UInt32 { isOpen && model.reading ? 0 : conversation.news }

    /// Something to read, or marked as such.
    private var standsOut: Bool { unread > 0 || conversation.markedUnread }

    private var call: OngoingCall? { conversation.call }
    /// You're in it, on this iPhone.
    private var joined: Bool { call != nil && model.calls.active?.callId == call?.callId }

    /// What's written here but not sent.
    private var draft: String { isOpen ? "" : Drafts[conversation.id].trimmingCharacters(in: .whitespacesAndNewlines) }

    private var subtitle: Text {
        if let call { return Text(joined ? "You're in this call" : call.words ?? "There's a call").foregroundStyle(hue.line) }
        switch conversation.state {
        case .request: return Text(conversation.kind == .group ? "You were added" : "Wants to message you").foregroundStyle(hue.line)
        case .left: return Text("You're no longer in it")
        case .active: break
        }
        if let someone = typing.first {
            return Text(conversation.kind == .group ? "\(someone) is typing…" : "typing…").foregroundStyle(Hues.of(someone).line)
        }
        if !draft.isEmpty { return Text("Draft: ").foregroundStyle(.warned) + Text(verbatim: draft) }
        guard let last = conversation.lastMessage else { return Text("No messages yet") }
        let words = Text(about: last)
        if conversation.lastUnsent { return Text("Not sent: ").foregroundStyle(.bad) + words }
        return conversation.lastSender.map { Text(verbatim: "\($0): ") + words } ?? words
    }

    @ViewBuilder
    private var time: some View {
        if let call {
            let since = Date(timeIntervalSince1970: Double(call.since) / 1000)
            TimelineView(.periodic(from: since, by: 60)) { now in
                let lasts = Lasting(now.date.timeIntervalSince(since))
                Text(lasts.brief).font(.look(13, like: .caption)).foregroundStyle(hue.soft).accessibilityLabel(lasts.said)
            }
        } else {
            Text(Date(timeIntervalSince1970: Double(conversation.lastActivity) / 1000).brief)
                .font(.look(12, like: .caption))
                .foregroundStyle(isOpen ? hue.soft : .faint)
        }
    }

    var body: some View {
        // Beside very large text nothing else fits.
        let large = textSize.isAccessibilitySize
        let lit = call != nil || isOpen
        HStack(spacing: 13) {
            Avatar(name: conversation.title, size: 46, picture: model.picture(conversation.pictureId))
            VStack(alignment: .leading, spacing: 1) {
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    Text(conversation.title).font(.look(16, .semibold)).foregroundStyle(.ink)
                    if conversation.muted {
                        Image(sign: .bellOff, says: conversation.mutedNote ?? "Muted").across(14).foregroundStyle(lit ? hue.soft : .faint)
                    }
                    if !large, call != nil { time }
                    Spacer(minLength: 8)
                    if !large, call == nil { time }
                }
                HStack(spacing: 6) {
                    subtitle
                        .font(.look(14, like: .subheadline))
                        .foregroundStyle(standsOut ? .ink : lit ? hue.soft : .dim)
                        .lineLimit(large || call != nil ? 2 : 1)
                    Spacer(minLength: 8)
                    if conversation.pinned {
                        Image(sign: .pin, says: "Pinned").across(14).foregroundStyle(lit ? hue.soft : .faint)
                    }
                    if unread > 0 {
                        if conversation.mentioned { Count(text: "@", hue: hue).accessibilityLabel("Someone mentioned you") }
                        // Muted: it's there, but doesn't call out.
                        Count(text: unread > 99 ? "99+" : "\(unread)", hue: conversation.muted ? nil : hue)
                            .accessibilityLabel("\(unread) unread")
                    } else if conversation.markedUnread {
                        Circle()
                            .fill(conversation.muted ? .highest : hue.line)
                            .frame(width: 11, height: 11)
                            .accessibilityElement()
                            .accessibilityLabel("Marked as unread")
                    }
                }
                .frame(minHeight: 19)
                if large { time }
            }
            .lineLimit(1)
            if let call {
                let word = joined ? "Return" : "Join"
                // With a look of its own, or a tap would open the chat.
                Button { onJoin(call.callId) } label: {
                    Group {
                        if large { Image(sign: .phone).across(20) } else { Text(word) }
                    }
                    .accessibilityLabel(word)
                }
                .buttonStyle(.tinted(hue, small: true))
                .fixedSize()
            }
        }
        .padding(.horizontal, 10)
        // With large letters they'd stand right under one another.
        .padding(.vertical, 8)
        .frame(minHeight: 66)
        .background(lit ? hue.middle : .side, in: .rect(cornerRadius: 14))
        .contentShape(.rect(cornerRadius: 14))
        // What it says is there at once, also when the row moves.
        .transaction(value: conversation) { $0.animation = nil }
        .animation(.easeOut(duration: 0.25), value: isOpen)
    }
}

/// In a list: when one row passes another, which of them is in front.
private struct InFront: UIViewRepresentable {
    let by: Int

    func makeUIView(context: Context) -> Mark { Mark() }
    func updateUIView(_ mark: Mark, context: Context) { mark.by = by }

    final class Mark: UIView {
        var by = 0 { didSet { place() } }

        override func didMoveToWindow() {
            super.didMoveToWindow()
            place()
        }

        private func place() {
            var around = superview
            while let view = around, !(view is UICollectionViewCell) { around = view.superview }
            around?.layer.zPosition = CGFloat(by)
        }
    }
}

/// The end of a chat, while it's held in the list. Looking in doesn't count
/// as having read it.
private struct ChatPeek: View {
    let client: TetherClient
    let chat: Conversation
    @Environment(AppModel.self) private var model
    @Environment(\.mine) private var mine
    /// Nil until they've been read.
    @State private var rows: [ShownMessage]?
    private let actions = RowActions()
    private var people: [String] { chat.members.map(\.username) + [client.account().username] }

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                Ringed(name: chat.title, size: 34, picture: model.picture(chat.pictureId))
                Text(chat.title).font(.look(16, .bold)).foregroundStyle(.ink).lineLimit(1)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 9)
            .background(Hues.of(chat.title).low)
            // As high as there's room for, with the newest at the bottom.
            Color.ground
                .overlay(alignment: .bottom) {
                    VStack(alignment: .leading, spacing: 0) {
                        ForEach(rows ?? []) { shown in
                            if shown.day != nil {
                                ChatDivider(day: shown.day, new: false, hue: shown.hue(mine), tie: shown.marks)
                            }
                            MessageRow(
                                client: client, shown: shown, group: chat.kind == .group, showSeen: false, canAnswer: false,
                                highlighted: false, editing: false, actions: actions
                            )
                        }
                    }
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.bottom, 12)
                }
                .overlay { if rows?.isEmpty == true { Text("No messages yet").foregroundStyle(.dim) } }
                .clipped()
        }
        .frame(width: 340, height: 420)
        .background(.ground)
        .environment(\.people, people)
        .task {
            let (client, id) = (client, chat.id)
            let newest = (try? await offMain { try client.messages(conversationId: id, before: nil, limit: 20) }) ?? []
            rows = shownMessages(newest, newFrom: nil, all: false)
        }
    }
}

extension Conversation {
    /// Whose picture it shows: the group's own, or the other person's.
    var pictureId: String? { kind == .group ? id : members.first?.userId }
}

/// Someone you know, anyone by username, or a group.
private struct NewChatView: View {
    let client: TetherClient
    let onGroup: () -> Void
    /// It's for that to close the window.
    let onStarted: (String) async -> Void
    @Environment(AppModel.self) private var model
    @State private var known: [Person] = []
    @State private var username = ""
    @State private var busy = false
    @State private var error: String?
    @State private var focused = false

    var body: some View {
        let found = known.filter { typed.isEmpty || $0.username.contains(typed) }
        Page("New Chat", .cancel, busy: busy) {
            Rows {
                VStack(alignment: .leading, spacing: 10) {
                    EntryLine(title: "Their Username", text: $username, focused: $focused, onDone: submit)
                        .modifier(Field(focused: focused))
                    ErrorText(error).font(.look(14, like: .footnote))
                }
                Bunch {
                    Button("New Group", sign: .usersRound, action: onGroup)
                    ShareLink(item: client.invitation(usualServer: model.serverURL)) { Label("Invite a Friend", sign: .userRoundPlus) }
                }
                .buttonStyle(.row)
                if !found.isEmpty {
                    VStack(alignment: .leading, spacing: 6) {
                        Heading("People You Know")
                        Folk {
                            ForEach(found, id: \.userId) { person in
                                Button { start(person.username) } label: {
                                    PersonLabel(name: person.username, initial: person.username, picture: model.picture(person.userId))
                                }
                                .buttonStyle(.person)
                            }
                        }
                    }
                }
            }
        } foot: {
            MainButton(title: "Start", ready: isUsername(typed), busy: busy, action: submit)
        }
        .window()
        .onChange(of: username) { error = nil }
        .task { known = await peopleYouKnow(client) }
    }

    private var typed: String { tidy(username) }

    private func submit() { start(typed) }

    private func start(_ wanted: String) {
        guard !busy, !wanted.isEmpty else { return }
        busy = true
        error = nil
        Task {
            do {
                await onStarted(try await client.startDm(username: wanted))
            } catch {
                (self.error, busy) = (error.text, false)
            }
        }
    }
}

struct LinkDeviceView: View {
    private static let figures = UIFontMetrics(forTextStyle: .title3).scaledFont(for: .monospacedSystemFont(ofSize: 20, weight: .regular))

    let client: TetherClient
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var code = ""
    @State private var busy = false
    @State private var error: String?
    @State private var focused = false

    var body: some View {
        Page("Link a Device", .cancel, busy: busy) {
            Rows {
                VStack(alignment: .leading, spacing: 12) {
                    Text(client.howToLink(usualServer: model.serverURL))
                    EntryLine(
                        title: "Link code", text: $code, focused: $focused, sample: "1234-5678-9012", font: Self.figures,
                        keyboard: .numbersAndPunctuation, onDone: submit
                    )
                    .modifier(Field(focused: focused))
                    ErrorText(error).font(.look(14, like: .footnote))
                    Text("Only do this for your own devices: they can read your messages.")
                        .font(.look(14, like: .footnote))
                        .foregroundStyle(.dim)
                }
            }
        } foot: {
            MainButton(title: "Link", ready: !code.isEmpty, busy: busy, action: submit)
        }
        .window(.window, [.medium, .large])
        .onAppear { focused = true }
        .onChange(of: code) { error = nil }
    }

    private func submit() {
        let code = code.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !busy, !code.isEmpty else { return }
        busy = true
        error = nil
        Task {
            do {
                try await client.approveLink(code: code)
                dismiss()
            } catch {
                (self.error, busy) = (error.text, false)
            }
        }
    }
}
