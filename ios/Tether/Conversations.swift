import SwiftUI

struct ConversationsView: View {
    let client: TetherClient
    @Environment(AppModel.self) private var model
    @Environment(\.horizontalSizeClass) private var width
    @State private var conversations: [Conversation] = []
    /// The conversation that's open: beside the list on an iPad, over it on an iPhone.
    @State private var open: String?
    /// A message to show in it, once it's open.
    @State private var goTo: String?
    @State private var columns = NavigationSplitViewVisibility.all
    @State private var sheet: Sheet?
    @State private var search = ""
    @State private var searching = false
    /// Messages with what's searched for in them.
    @State private var hits: [Hit] = []
    @State private var typing: [String: [String]] = [:]
    /// False until the chats were read, so it doesn't say there are none first.
    @State private var loaded = false
    @State private var starting = false
    @State private var startError: String?
    /// Being asked for how long, after swiping.
    @State private var muting: Conversation?
    /// A group you're out of, on its way off the list.
    @State private var deleting: Conversation?

    private enum Sheet: String, Identifiable {
        case new, group, account
        var id: String { rawValue }
    }

    var body: some View {
        NavigationSplitView(columnVisibility: $columns) {
            List(selection: $open) {
                ForEach(found, id: \.id) { conversation in
                    NavigationLink(value: conversation.id) {
                        ConversationRow(
                            conversation: conversation, isOpen: open == conversation.id, typing: typing[conversation.id] ?? []
                        ) { model.calls.start(conversation, callId: $0, video: false) }
                    }
                    .swipeActions(edge: .leading) {
                        pinButton(conversation).tint(.orange)
                        if conversation.state == .active { readButton(conversation).tint(.blue) }
                    }
                    .swipeActions(edge: .trailing) {
                        if conversation.state == .left {
                            // Not marked destructive: the row would go before you've said so.
                            deleteButton(conversation).tint(.red)
                        } else if conversation.muted {
                            unmuteButton(conversation).tint(.indigo)
                        } else {
                            Button("Mute", systemImage: "bell.slash") { muting = conversation }.tint(.indigo)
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
                            Menu("Mute", systemImage: "bell.slash") { MuteChoices { mute(conversation, until: $0) } }
                        }
                    } preview: {
                        ChatPeek(client: client, chat: conversation).environment(model)
                    }
                }
                if let username = searchedUsername { startRow(username) }
                if !hits.isEmpty {
                    Section("Messages") {
                        ForEach(hits, id: \.message.id) { hit in
                            if let chat = conversations.first(where: { $0.id == hit.message.conversationId }) {
                                Button {
                                    goTo = hit.message.id
                                    open = chat.id
                                } label: { HitRow(hit: hit, chat: chat) }
                                    .buttonStyle(.plain)
                            }
                        }
                    }
                }
            }
            .chatListStyle(besideChat: width == .regular)
            .safeAreaInset(edge: .top, spacing: 0) { OfflineBar() }
            .searchable(text: $search, isPresented: $searching, prompt: "Search or type a username")
            .background {
                // For a keyboard only.
                Button("Search") { searching = true }.keyboardShortcut("f").opacity(0).accessibilityHidden(true)
            }
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            .onChange(of: search) { startError = nil }
            .task(id: search) {
                // Not for every letter.
                guard (try? await Task.sleep(for: .milliseconds(150))) != nil else { return }
                let found = await messages(client, with: search)
                if !Task.isCancelled { hits = found }
            }
            .overlay {
                if loaded, conversations.isEmpty, search.isEmpty {
                    ContentUnavailableView {
                        Label("No Chats Yet", systemImage: "bubble.left.and.bubble.right")
                    } description: {
                        Text("All you need is someone's username.")
                    } actions: {
                        Button("Start a Chat") { sheet = .new }.buttonStyle(.borderedProminent)
                    }
                } else if found.isEmpty, hits.isEmpty, !search.isEmpty, searchedUsername == nil {
                    ContentUnavailableView.search(text: search)
                }
            }
            .navigationTitle("Tether")
            .toolbar {
                ToolbarItem(placement: .topBarLeading) {
                    let me = client.account()
                    Button { sheet = .account } label: {
                        Avatar(name: me.username, size: 32, picture: model.picture(me.userId))
                    }
                    .keyboardShortcut(",")
                    .accessibilityLabel("Account")
                }
                ToolbarItem(placement: .topBarTrailing) {
                    Button("New Chat", systemImage: "square.and.pencil") { sheet = .new }.keyboardShortcut("n")
                }
            }
        } detail: {
            if let open {
                // Not in a NavigationStack of its own: on an iPhone that's a
                // stack in the split view's, and it sometimes came up black.
                ChatView(client: client, id: open, goTo: $goTo) { self.open = nil }.id(open)
            } else if conversations.isEmpty {
                // The list beside it says how to start.
                Text(loaded ? "Your chats open here." : "").foregroundStyle(.secondary)
            } else {
                ContentUnavailableView {
                    Label("Pick Up Where You Left Off", systemImage: "bubble.left.and.bubble.right")
                } description: {
                    Text("Choose a chat from the list, or start a new one.")
                } actions: {
                    Button("New Chat") { sheet = .new }.buttonStyle(.bordered)
                }
            }
        }
        .navigationSplitViewStyle(.balanced)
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
                if open == chat.id { open = nil }
                try? client.forget(conversationId: chat.id)
            }
        } message: { _ in
            Text("It goes from your list, with all its messages on this \(UIDevice.current.model). The others keep theirs.")
        }
        .task { await reload() }
        .onReceive(model.events) { event in
            if case .typing(let conversation) = event {
                typing[conversation] = client.typing(conversationId: conversation)
            } else {
                Task { await reload() }
            }
        }
        // Back from a chat: what was read there isn't unread here. (The list
        // may have counted a message that came in before the chat marked it read.)
        .onChange(of: open) { Task { await reload() } }
        .onChange(of: model.openRequest, initial: true) {
            guard let wanted = model.openRequest else { return }
            model.openRequest = nil
            if !model.showingKey { sheet = nil }
            open = wanted
        }
        // A sheet would cover the call.
        .onChange(of: model.calls.active?.uuid) { if !model.showingKey { sheet = nil } }
        .sheet(item: $sheet) { sheet in
            switch sheet {
            case .new: NewChatView(client: client) { self.sheet = .group } onStarted: { open = $0 }
            case .group:
                PeopleSheet(client: client, title: "New Group", action: "Create", named: true) { name, people in
                    open = try await client.createGroup(name: name, usernames: people)
                }
            case .account: AccountView(client: client)
            }
        }
    }

    private func pinButton(_ chat: Conversation) -> some View {
        Button(chat.pinned ? "Unpin" : "Pin", systemImage: chat.pinned ? "pin.slash" : "pin") {
            try? client.setPinned(conversationId: chat.id, pinned: !chat.pinned)
        }
    }

    private func unmuteButton(_ chat: Conversation) -> some View {
        Button("Unmute", systemImage: "bell") { try? client.setMuted(conversationId: chat.id, muted: false, until: nil) }
    }

    private func mute(_ chat: Conversation, until: Int64?) {
        try? client.setMuted(conversationId: chat.id, muted: true, until: until)
    }

    @ViewBuilder
    private func readButton(_ chat: Conversation) -> some View {
        if chat.unread > 0 || chat.markedUnread {
            Button("Mark as Read", systemImage: "checkmark.message") { Task { await model.read(chat.id) } }
        } else {
            Button("Mark as Unread", systemImage: "message.badge") {
                // Open beside the list, it would be read again at once.
                if open == chat.id { open = nil }
                Task { try? await offMain { try client.markUnread(conversationId: chat.id) } }
            }
        }
    }

    private func deleteButton(_ chat: Conversation, role: ButtonRole? = nil) -> some View {
        Button("Delete Chat", systemImage: "trash", role: role) { deleting = chat }
    }

    private func reload() async {
        let client = client
        if let read = try? await offMain({ try client.conversations() }) {
            // A chat that moved, as when it's pinned, is seen to move.
            withAnimation(loaded ? .snappy(duration: 0.25) : nil) { conversations = read }
        }
        loaded = true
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
                    open = id
                } catch {
                    startError = error.text
                }
                starting = false
            }
        } label: {
            HStack(spacing: 12) {
                Avatar(name: username, size: 52, picture: nil)
                VStack(alignment: .leading, spacing: 2) {
                    Text("Message @\(username)").font(.body.weight(.medium))
                    Text(startError ?? (starting ? "Looking…" : "Start a new chat"))
                        .font(.subheadline)
                        .foregroundStyle(startError == nil ? AnyShapeStyle(.secondary) : AnyShapeStyle(.red))
                }
            }
        }
        .buttonStyle(.plain)
        .disabled(starting)
    }
}

private extension View {
    /// Beside a chat, on an iPad, the one that's open lies on a rounded ground.
    @ViewBuilder func chatListStyle(besideChat: Bool) -> some View {
        if besideChat { listStyle(.sidebar) } else { listStyle(.plain) }
    }
}

private struct ConversationRow: View {
    let conversation: Conversation
    /// Beside the list, on an iPad.
    let isOpen: Bool
    let typing: [String]
    /// Get into the call that's going on, or back to it.
    let onJoin: (String) -> Void
    @Environment(AppModel.self) private var model
    @Environment(\.dynamicTypeSize) private var textSize

    private var unread: UInt32 { isOpen && model.active ? 0 : conversation.unread }

    /// Something to read, or marked as such.
    private var standsOut: Bool { unread > 0 || conversation.markedUnread }

    /// What's written here but not sent.
    private var draft: String { isOpen ? "" : Drafts[conversation.id].trimmingCharacters(in: .whitespacesAndNewlines) }

    private var subtitle: Text {
        switch conversation.state {
        case .request: return Text(conversation.kind == .group ? "You were added" : "Wants to message you").foregroundStyle(.tint)
        case .left: return Text("You're no longer in it")
        case .active: break
        }
        if let someone = typing.first {
            return Text(conversation.kind == .group ? "\(someone) is typing…" : "typing…").foregroundStyle(.tint)
        }
        if !draft.isEmpty { return Text("Draft: ").foregroundStyle(.red) + Text(verbatim: draft) }
        guard let last = conversation.lastMessage else { return Text("No messages yet") }
        if conversation.lastUnsent { return Text("Not sent: ").foregroundStyle(.red) + Text(verbatim: last) }
        return Text(verbatim: conversation.lastSender.map { "\($0): \(last)" } ?? last)
    }

    private var time: some View {
        Text(Date(timeIntervalSince1970: Double(conversation.lastActivity) / 1000).brief)
            .font(.footnote)
            .foregroundStyle(standsOut ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
    }

    var body: some View {
        // Beside very large text nothing else fits.
        let large = textSize.isAccessibilitySize
        HStack(spacing: 12) {
            Avatar(name: conversation.title, size: 52, picture: model.picture(conversation.pictureId))
            VStack(alignment: .leading, spacing: 2) {
                HStack(alignment: .firstTextBaseline) {
                    Text(conversation.title).font(.body.weight(standsOut ? .semibold : .medium))
                    if conversation.muted {
                        Image(systemName: "bell.slash.fill").font(.caption).foregroundStyle(.secondary).accessibilityLabel(conversation.mutedNote ?? "Muted")
                    }
                    Spacer(minLength: 8)
                    if !large { time }
                }
                HStack {
                    subtitle.font(.subheadline).foregroundStyle(standsOut ? .primary : .secondary).lineLimit(large ? 2 : 1)
                    Spacer(minLength: 8)
                    if conversation.pinned {
                        Image(systemName: "pin.fill").font(.caption).foregroundStyle(.secondary).accessibilityLabel("Pinned")
                    }
                    if unread > 0 {
                        if conversation.mentioned { badge("@", behind: .tint).accessibilityLabel("Someone mentioned you") }
                        // Muted: it's there, but doesn't call out.
                        badge(unread > 99 ? "99+" : "\(unread)", behind: conversation.muted ? AnyShapeStyle(.gray) : AnyShapeStyle(.tint))
                            .accessibilityLabel("\(unread) unread")
                    } else if conversation.markedUnread {
                        Circle()
                            .fill(conversation.muted ? AnyShapeStyle(.gray) : AnyShapeStyle(.tint))
                            .frame(width: 12, height: 12)
                            .accessibilityElement()
                            .accessibilityLabel("Marked as unread")
                    }
                }
                if large { time }
            }
            .lineLimit(1)
            if let call = conversation.ongoingCall, conversation.state == .active {
                let word = model.calls.active?.callId == call ? "Return" : "Join"
                // With a look of its own, or a tap would open the chat.
                Button { onJoin(call) } label: {
                    Group {
                        if large { Image(systemName: "phone.fill") } else { Label(word, systemImage: "phone.fill") }
                    }
                    .font(.subheadline.weight(.semibold))
                    .accessibilityLabel(word)
                }
                .buttonStyle(.borderedProminent)
                .buttonBorderShape(.capsule)
                .controlSize(.small)
                .tint(.green)
                .fixedSize()
            }
        }
        .padding(.vertical, 2)
    }

    private func badge(_ text: String, behind: some ShapeStyle) -> some View {
        Text(text)
            .font(.caption.weight(.semibold))
            .foregroundStyle(.white)
            .padding(.horizontal, 7)
            .padding(.vertical, 2)
            .background(behind, in: .capsule)
    }
}

/// The end of a chat, while it's held in the list. Looking in doesn't count
/// as having read it.
private struct ChatPeek: View {
    let client: TetherClient
    let chat: Conversation
    @Environment(AppModel.self) private var model
    /// Nil until they've been read.
    @State private var rows: [ShownMessage]?
    private let actions = RowActions()

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                Avatar(name: chat.title, size: 30, picture: model.picture(chat.pictureId))
                Text(chat.title).font(.headline).lineLimit(1)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 10)
            Divider()
            // As high as there's room for, with the newest at the bottom.
            Color(.systemBackground)
                .overlay(alignment: .bottom) {
                    VStack(alignment: .leading, spacing: 0) {
                        ForEach(rows ?? []) { shown in
                            if shown.day != nil { ChatDivider(day: shown.day, new: false) }
                            MessageRow(
                                client: client, shown: shown, group: chat.kind == .group, showSeen: false, canAnswer: false,
                                highlighted: false, editing: false, actions: actions
                            )
                        }
                    }
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.bottom, 12)
                }
                .overlay { if rows?.isEmpty == true { Text("No messages yet").foregroundStyle(.secondary) } }
                .clipped()
        }
        .frame(width: 340, height: 420)
        .background(Color(.systemBackground))
        .environment(\.people, chat.members.map(\.username) + [client.account().username])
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

/// Their picture, or their initials on a colour that goes with the name.
struct Avatar: View {
    let name: String
    let size: CGFloat
    let picture: UIImage?

    var body: some View {
        Group {
            if let picture {
                Image(uiImage: picture).resizable().scaledToFill()
            } else {
                let face = faceOf(name: name)
                let colours = [face.top, face.bottom].map { Color(uiColor: UIColor(rgb: $0)) }
                LinearGradient(colors: colours, startPoint: .top, endPoint: .bottom).overlay {
                    Text(face.initials)
                        .font(.system(size: size * 0.42, weight: .bold))
                        .foregroundStyle(Color(uiColor: UIColor(rgb: face.letters)))
                        .fixedSize()
                }
            }
        }
        .frame(width: size, height: size)
        .clipShape(.circle)
        .accessibilityHidden(true)
    }
}

/// Someone you know, anyone by username, or a group.
private struct NewChatView: View {
    let client: TetherClient
    let onGroup: () -> Void
    let onStarted: (String) -> Void
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var known: [Person] = []
    @State private var username = ""
    @State private var busy = false
    @State private var error: String?

    var body: some View {
        EntrySheet(title: "New Chat", action: "Start", ready: isUsername(typed), busy: busy, submit: submit) {
            Section {
                TextField("Their Username", text: $username)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .submitLabel(.go)
                    .onSubmit(submit)
            } footer: {
                ErrorText(error)
            }
            Section {
                Button("New Group", systemImage: "person.2", action: onGroup)
                ShareLink(item: client.invitation()) { Label("Invite a Friend", systemImage: "square.and.arrow.up") }
            }
            let found = known.filter { typed.isEmpty || $0.username.contains(typed) }
            if !found.isEmpty {
                Section("People You Know") {
                    ForEach(found, id: \.userId) { person in
                        Button { start(person.username) } label: {
                            PersonLabel(name: person.username, initial: person.username, picture: model.picture(person.userId))
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
        }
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
                let id = try await client.startDm(username: wanted)
                dismiss()
                onStarted(id)
            } catch {
                self.error = error.text
            }
            busy = false
        }
    }
}

struct LinkDeviceView: View {
    let client: TetherClient
    @Environment(\.dismiss) private var dismiss
    @State private var code = ""
    @State private var busy = false
    @State private var error: String?

    var body: some View {
        EntrySheet(title: "Link a Device", action: "Link", ready: !code.isEmpty, busy: busy, submit: submit) {
            Section {
                TextField("1234-5678-9012", text: $code)
                    .keyboardType(.numbersAndPunctuation)
                    .font(.title3.monospaced())
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .submitLabel(.go)
                    .onSubmit(submit)
            } footer: {
                VStack(alignment: .leading, spacing: 8) {
                    Text("On the new device, choose “I Already Have One”, then type the 12-digit code it shows.")
                    Text("Only do this for your own devices: they can read your messages.")
                    ErrorText(error)
                }
            }
        }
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
                self.error = error.text
            }
            busy = false
        }
    }
}

/// A small form with Cancel and one action.
private struct EntrySheet<Content: View>: View {
    let title: String
    let action: String
    let ready: Bool
    let busy: Bool
    let submit: () -> Void
    @ViewBuilder let content: Content
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Form { content }
                .disabled(busy)
                .navigationTitle(title)
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Cancel") { dismiss() }.disabled(busy)
                    }
                    ToolbarItem(placement: .confirmationAction) {
                        if busy { ProgressView() } else { Button(action, action: submit).disabled(!ready) }
                    }
                }
        }
        .presentationDetents([.medium, .large])
        .interactiveDismissDisabled(busy)
    }
}
