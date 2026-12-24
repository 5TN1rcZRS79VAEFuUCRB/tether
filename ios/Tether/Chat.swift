import AVFoundation
import AVKit
import PhotosUI
import SwiftUI

struct ChatView: View {
    let client: TetherClient
    let id: String
    let onClose: () -> Void
    @Environment(AppModel.self) private var model
    @State private var conversation: Conversation?
    @State private var messages: [Message] = []
    @State private var typing: [String] = []
    @State private var error: String?
    @State private var replyingTo: Message?
    @State private var editing: Message?
    @State private var deleting: Message?
    @State private var reactingTo: Message?
    @State private var selecting: Message?
    @State private var sharing: SharedFile?
    @State private var lastShared: SharedFile?
    /// The message just jumped to from a reply, lit up for a moment.
    @State private var highlighted: String?
    @State private var reporting: ReportView.Subject?
    @State private var showingDetails = false
    /// The first message you hadn't read when you came in: the line over it stays while you're here.
    @State private var newFrom: String?
    /// Well up from the newest message, and what was newest when you left it.
    @State private var away = false
    @State private var lastSeen: String?
    /// How many messages to show: more load as you scroll up to the oldest.
    @State private var limit: UInt32 = Self.page
    @State private var loadingOlder = false
    @State private var openedAt = Date.now
    private static let page: UInt32 = 300

    var body: some View {
        ScrollViewReader { scroll in
            ScrollView {
                VStack(spacing: 0) {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        if messages.count >= Int(limit) {
                            ProgressView().frame(maxWidth: .infinity).padding(8)
                                .onAppear { loadOlder(scroll) }
                        }
                        let newestMine = messages.last { $0.outgoing }?.id
                        let albums = albumsOf(messages)
                        ForEach(Array(messages.enumerated()), id: \.element.id) { index, message in
                            // The rest of an album shows with its first.
                            if albums[message.id]?.isEmpty != true {
                                row(message, after: index > 0 ? messages[index - 1] : nil, newestMine: newestMine,
                                    album: albums[message.id], scroll: scroll)
                            }
                        }
                    }
                    .padding(.top, 12)
                    // What the chat scrolls to: the same place as its scroll
                    // anchor, or the two would pull against each other.
                    Color.clear.frame(height: 12).id(FollowNewest.end)
                }
            }
            .defaultScrollAnchor(.bottom)
            .scrollDismissesKeyboard(.interactively)
            .modifier(FollowNewest(newest: messages.last, scroll: scroll, away: $away))
            .overlay(alignment: .bottomTrailing) { if away { downButton(scroll) } }
            .animation(.snappy(duration: 0.2), value: away)
            .onChange(of: away, initial: true) { lastSeen = messages.last?.id }
            .overlay { if messages.isEmpty, conversation?.state == .active { hello } }
            // The message being changed comes into view, so its box can take the cursor.
            .onChange(of: editing?.id) {
                if let id = editing?.id { withAnimation { scroll.scrollTo(id, anchor: .center) } }
            }
        }
        .safeAreaInset(edge: .top, spacing: 0) {
            VStack(spacing: 0) {
                OfflineBar()
                if let warning = conversation?.warning {
                    Text(warning).font(.footnote).padding(12).frame(maxWidth: .infinity).background(.red.opacity(0.2)).background(.bar)
                }
            }
        }
        .safeAreaInset(edge: .bottom, spacing: 0) { bottomBar.background(.bar) }
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .principal) {
                Button { showingDetails = true } label: {
                    HStack {
                        Avatar(name: conversation?.title ?? "", size: 32, picture: model.picture(conversation?.pictureId))
                        VStack(alignment: .leading, spacing: 0) {
                            Text(conversation?.title ?? "").font(.headline)
                            if let under {
                                Text(under)
                                    .font(.caption)
                                    .foregroundStyle(typing.isEmpty ? AnyShapeStyle(.secondary) : AnyShapeStyle(.tint))
                            }
                        }
                        .lineLimit(1)
                    }
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .disabled(conversation == nil)
                .accessibilityHint("Shows details")
            }
            if let conversation, conversation.state == .active {
                ToolbarItemGroup(placement: .topBarTrailing) {
                    Button("Call", systemImage: "phone") { model.calls.start(conversation, video: false) }
                    Button("Video Call", systemImage: "video") { model.calls.start(conversation, video: true) }
                }
            }
        }
        .sheet(isPresented: $showingDetails) {
            if let conversation {
                DetailsView(
                    client: client, conversation: conversation,
                    onChanged: { Task { await reload() } },
                    onGone: onClose,
                    onReport: { person in
                        // Once this one is out of the way.
                        Task {
                            try? await Task.sleep(for: .milliseconds(600))
                            reporting = .init(person: person)
                        }
                    }
                )
            }
        }
        // It would cover the call.
        .onChange(of: model.calls.active?.uuid) { showingDetails = false }
        .sheet(item: $reporting) { subject in
            ReportView(client: client, subject: subject) {
                if conversation?.kind == .dm { onClose() }
            }
        }
        .task { await reload() }
        // Pictures and videos further up are here before you scroll to them.
        .task { try? await client.fetchMedia(conversationId: id) }
        .onAppear {
            model.visible = id
            model.notifications.clear(id)
        }
        .onDisappear {
            if model.visible == id { model.visible = nil }
            // A voice message plays while its chat is open.
            VoicePlayer.stopCurrent()
        }
        .onReceive(model.events, perform: heard)
        .onChange(of: model.active) { if model.active { Task { await reload() } } }
        .sheet(item: $reactingTo) { message in
            let mine = message.reactions.first { $0.mine }?.emoji
            // Choosing your current reaction again takes it back.
            ReactionPicker(mine: mine) { react(message, $0 == mine ? nil : $0) }
        }
        .confirmationDialog(
            "Delete for everyone?",
            isPresented: Binding { deleting != nil } set: { if !$0 { deleting = nil } },
            titleVisibility: .visible,
            presenting: deleting
        ) { message in
            Button("Delete", role: .destructive) { delete(message) }
        } message: { _ in
            Text("It disappears for everyone in this conversation.")
        }
        .sheet(item: $selecting) { SelectTextView(text: $0.preview(full: true)) }
        .sheet(item: $sharing, onDismiss: { lastShared?.delete() }) { ShareSheet(file: $0) }
    }

    /// Under the name: who's typing, or how many are in it.
    private var under: String? {
        let group = conversation?.kind == .group
        switch typing.count {
        case 0: return group ? "\((conversation?.members.count ?? 0) + 1) people" : nil
        case 1: return group ? "\(typing[0]) is typing…" : "typing…"
        case 2: return "\(typing[0]) and \(typing[1]) are typing…"
        default: return "Several people are typing…"
        }
    }

    /// Nothing here yet.
    private var hello: some View {
        VStack(spacing: 8) {
            Avatar(name: conversation?.title ?? "", size: 80, picture: model.picture(conversation?.pictureId))
            Text(conversation?.title ?? "").font(.title3.weight(.semibold))
            Text("Say hello. Only the people in this chat can read it.")
                .font(.subheadline)
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
        }
        .padding(32)
        .accessibilityElement(children: .combine)
    }

    /// Back to the newest message, with how many came while you were away from it.
    private func downButton(_ scroll: ScrollViewProxy) -> some View {
        let missed = messages.reversed().prefix { $0.id != lastSeen }.filter { !$0.outgoing }.count
        return Button("Go to the Newest Message", systemImage: "chevron.down") {
            withAnimation(.snappy(duration: 0.25)) { scroll.scrollTo(FollowNewest.end, anchor: .bottom) }
        }
        .labelStyle(.iconOnly)
        .font(.body.weight(.semibold))
        .frame(width: 40, height: 40)
        .background(.regularMaterial, in: .circle)
        .overlay(alignment: .top) {
            if missed > 0 {
                Text(missed > 99 ? "99+" : "\(missed)")
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(.white)
                    .padding(.horizontal, 6)
                    .padding(.vertical, 1)
                    .background(.tint, in: .capsule)
                    .offset(y: -8)
            }
        }
        .shadow(color: .black.opacity(0.15), radius: 4, y: 1)
        .padding(12)
        .transition(.scale.combined(with: .opacity))
    }

    @ViewBuilder
    private var bottomBar: some View {
        switch conversation?.state {
        case .request:
            if let conversation { RequestBar(client: client, conversation: conversation, onAccepted: reload, onBlocked: onClose) {
                reporting = conversation.members.first.map { .init(person: $0) }
            } }
        case .left:
            Text("You're no longer in this conversation.").foregroundStyle(.secondary).padding().frame(maxWidth: .infinity)
        default:
            Composer(client: client, id: id, to: conversation?.title, replyingTo: $replyingTo, error: $error) {
                if let last = messages.last(where: \.editable) {
                    replyingTo = nil
                    editing = last
                }
            }
                .disabled(conversation == nil)
        }
    }

    @ViewBuilder
    private func row(_ message: Message, after previous: Message?, newestMine: String?, album: [Message]?, scroll: ScrollViewProxy) -> some View {
        let new = newFrom != nil && (message.id == newFrom || album?.contains { $0.id == newFrom } == true)
        // Over the oldest one only once there's nothing before it to load.
        let day = previous.map { !Calendar.current.isDate($0.date, inSameDayAs: message.date) } ?? (messages.count < Int(limit))
        if day || new { ChatDivider(day: day ? message.date.dayName : nil, new: new) }
        let heading = new || !message.continues(previous)
        MessageRow(
            client: client,
            message: message,
            album: album,
            group: conversation?.kind == .group,
            heading: heading,
            showSeen: message.id == newestMine,
            canAnswer: conversation?.state == .active,
            highlighted: highlighted == message.id,
            onQuote: { show($0, scroll) },
            onReact: { react(message, $0) },
            onAction: { action in
                switch action {
                case .saveAll: if let album { saveAll(album) }
                case .resend, .discard: handleUnsent((album ?? [message]).filter(\.unsent), again: action == .resend)
                default: act(action, on: message)
                }
            },
            editing: editing?.id == message.id,
            onSaveEdit: { save(message, $0) },
            onCancelEdit: { editing = nil }
        )
        .id(message.id)
    }

    private func act(_ action: MessageRow.Action, on message: Message) {
        switch action {
        case .react: reactingTo = message
        case .reply:
            editing = nil
            replyingTo = message
        case .edit:
            replyingTo = nil
            editing = message
        case .delete: deleting = message
        case .join:
            if let conversation, case .call(let callId, let video, _) = message.body {
                model.calls.start(conversation, callId: callId, video: video)
            }
        case .select: selecting = message
        // Need the whole album: the row's caller handles them.
        case .saveAll, .resend, .discard: break
        case .report:
            if let person = try? client.person(userId: message.senderUserId) {
                reporting = .init(person: person, message: message)
            }
        case .save:
            guard case .attachment(let attachment) = message.body else { return }
            Task {
                do {
                    let file = try SharedFile(try await client.downloadAttachment(attachment: attachment), name: attachment.name)
                    lastShared = file
                    sharing = file
                } catch {
                    self.error = error.text
                }
            }
        }
    }

    /// Everything sent together, into the share sheet (which offers Save to Photos).
    private func saveAll(_ album: [Message]) {
        Task {
            do {
                var files: [(Data, String)] = []
                for member in album {
                    guard case .attachment(let attachment) = member.body else { continue }
                    files.append((try await client.downloadAttachment(attachment: attachment), attachment.name))
                }
                let file = try SharedFile(files)
                lastShared = file
                sharing = file
            } catch {
                self.error = error.text
            }
        }
    }

    private func show(_ quoted: String, _ scroll: ScrollViewProxy) {
        guard messages.contains(where: { $0.id == quoted }) else {
            error = "That message is too far back to show."
            return
        }
        withAnimation {
            scroll.scrollTo(quoted, anchor: .center)
            highlighted = quoted
        }
        Task {
            try? await Task.sleep(for: .seconds(1.5))
            if highlighted == quoted { withAnimation { highlighted = nil } }
        }
    }

    private func save(_ message: Message, _ text: String) {
        editing = nil
        let text = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty, text != message.preview(full: true) else { return }
        Task {
            do { try await client.editMessage(conversationId: id, messageId: message.id, text: text) } catch {
                self.error = error.text
            }
        }
    }

    private func delete(_ message: Message) {
        if replyingTo?.id == message.id { replyingTo = nil }
        if editing?.id == message.id { editing = nil }
        Task {
            do { try await client.deleteMessage(conversationId: id, messageId: message.id) } catch {
                self.error = error.text
            }
        }
    }

    /// Try messages that weren't sent again, or delete them.
    private func handleUnsent(_ messages: [Message], again: Bool) {
        Task {
            for message in messages {
                do {
                    if again {
                        try await client.resend(conversationId: id, messageId: message.id)
                    } else {
                        try await client.deleteMessage(conversationId: id, messageId: message.id)
                    }
                } catch {
                    self.error = error.text
                }
            }
        }
    }

    private func react(_ message: Message, _ emoji: String?) {
        Task {
            do { try await client.react(conversationId: id, messageId: message.id, emoji: emoji) } catch {
                self.error = error.text
            }
        }
    }

    private func heard(_ event: Event) {
        switch event {
        case .message(let message, _) where message.conversationId == id: Task { await reload() }
        case .messageChanged(let conversation, _) where conversation == id: Task { await reload() }
        case .seen(let conversation) where conversation == id: Task { await reload() }
        case .typing(let conversation) where conversation == id: typing = client.typing(conversationId: id)
        case .conversationsChanged: Task { await reload() }
        default: break
        }
    }

    /// Scrolled up to the oldest message shown: the ones before it load,
    /// and the one you were at stays where it was.
    private func loadOlder(_ scroll: ScrollViewProxy) {
        // Not while the chat is still opening at the newest message.
        guard !loadingOlder, messages.count >= Int(limit), Date.now.timeIntervalSince(openedAt) > 1 else { return }
        loadingOlder = true
        let oldest = messages.first?.id
        limit += Self.page
        Task {
            await reload()
            if let oldest { scroll.scrollTo(oldest, anchor: .top) }
            loadingOlder = false
        }
    }

    private func reload() async {
        let (client, id, limit) = (client, id, limit)
        // Only what's on screen counts as read.
        let reading = model.active
        let loaded = try? await offMain {
            let loaded = (try client.conversation(conversationId: id), try client.messages(conversationId: id, before: nil, limit: limit))
            if reading { try client.markRead(conversationId: id) }
            return loaded
        }
        if reading { model.notifications.count() }
        if let loaded {
            // What's under messages eases in. New messages don't: scrolling
            // to them is the movement, and the two animated together made
            // the chat drop and spring back when you sent one.
            let arrived = loaded.1.last?.id != messages.last?.id || loaded.1.count != messages.count
            if conversation == nil {
                // What you hadn't read, as far as it's here.
                let theirs = loaded.1.filter { if case .notice = $0.body { false } else { !$0.outgoing } }
                let unread = Int(loaded.0.unread)
                newFrom = unread > 0 && unread <= theirs.count ? theirs[theirs.count - unread].id : nil
            } else if arrived, loaded.1.last?.outgoing == true {
                newFrom = nil
            }
            withAnimation(arrived ? nil : .snappy(duration: 0.25)) { (conversation, messages) = loaded }
        }
        if reading { try? await client.sendReadReceipt(conversationId: id) }
    }
}

/// Keeps the newest message in view as messages come, pictures load and the
/// keyboard opens, unless you've scrolled away from it.
private struct FollowNewest: ViewModifier {
    static let end = "end of the chat"
    let newest: Message?
    let scroll: ScrollViewProxy
    /// Well up from the newest message.
    @Binding var away: Bool
    @State private var following = true
    /// The chat opens at the newest message without gliding there.
    @State private var opened = Date.now
    /// Scrolling that's animated until then is from here, not the person.
    @State private var glidingUntil = Date.distantPast
    @State private var settling = false
    /// A finger on the chat: past its end then is the finger's doing.
    @State private var touching = false
    @State private var pastEnd = false
    @Environment(\.scenePhase) private var phase

    private var gliding: Bool { Date.now < glidingUntil }

    func body(content: Content) -> some View {
        let moved = content.onChange(of: newest?.id) { old, _ in
            // Not while reading further up, unless you sent it.
            guard following || newest?.outgoing == true else { return }
            following = true
            toNewest(animated: old != nil)
        }
        if #available(iOS 18, *) {
            moved
                .onScrollPhaseChange { old, new, context in
                    touching = new == .tracking || new == .interacting
                    if gliding, new == .animating || old == .animating {
                        // A picture loading halfway can leave it short.
                        if new == .idle, following { toNewest(animated: false) }
                    } else if new == .idle {
                        if old != .tracking {
                            following = context.geometry.contentSize.height - context.geometry.visibleRect.maxY < 60
                            // A glide that took long can end a little short too.
                            if following, old == .animating { toNewest(animated: false) }
                        }
                    } else if new != .tracking {
                        following = false
                    }
                }
                .onScrollGeometryChange(for: [CGFloat].self) {
                    [$0.contentSize.height, $0.containerSize.height, $0.contentInsets.bottom]
                } action: { _, _ in
                    // Once the layout is done, not during it: scrolling can
                    // change the heights again, and the app would freeze
                    // going round and round.
                    guard following, !settling else { return }
                    settling = true
                    Task {
                        try? await Task.sleep(for: .milliseconds(20))
                        settling = false
                        guard following else { return }
                        toNewest(animated: opened.timeIntervalSinceNow < -1)
                        // Heights that settled on the way can leave it short.
                        try? await Task.sleep(for: .milliseconds(400))
                        if following { toNewest(animated: false) }
                    }
                }
                .onScrollGeometryChange(for: Bool.self) {
                    $0.contentSize.height + $0.contentInsets.bottom - $0.visibleRect.maxY > $0.containerSize.height / 2
                } action: { _, now in
                    away = now
                }
                // Left below its end, as when the keyboard went away with the
                // app in the background: blank space under the newest message.
                .onScrollGeometryChange(for: Bool.self) {
                    $0.visibleRect.maxY - $0.contentSize.height - $0.contentInsets.bottom > 30
                } action: { _, past in
                    pastEnd = past
                    if past, !touching { toNewest(animated: true) }
                }
                // Scrolling while in the background can come to nothing.
                .onChange(of: phase) {
                    if phase == .active, pastEnd { toNewest(animated: false) }
                }
        } else {
            moved
        }
    }

    private func toNewest(animated: Bool) {
        guard newest != nil else { return }
        if animated { glidingUntil = .now + 1 }
        withAnimation(animated ? .snappy(duration: 0.25) : nil) { scroll.scrollTo(Self.end, anchor: .bottom) }
    }
}

extension Message: Identifiable {
    /// Part of a run of messages from one person, which shows their name once.
    func continues(_ previous: Message?) -> Bool {
        guard let previous, previous.senderUserId == senderUserId else { return false }
        if case .notice = previous.body { return false }
        return sentAt - previous.sentAt < 5 * 60 * 1000 && Calendar.current.isDate(previous.date, inSameDayAs: date)
    }

    var date: Date { Date(timeIntervalSince1970: Double(sentAt) / 1000) }

    /// Wasn't sent, and can be tried again.
    var unsent: Bool {
        guard status == .failed else { return false }
        switch body {
        case .text, .attachment: return true
        default: return false
        }
    }

    /// Yours, text, and sent (or on its way).
    var editable: Bool {
        guard outgoing, status != .failed, case .text = body else { return false }
        return true
    }

    func preview(full: Bool) -> String {
        if full, case .text(let text, _) = body { return text }
        return preview
    }
}

/// Pictures, videos and files sent together, by message: the first of each
/// album gets the whole album in order, the rest an empty list (they show
/// with the first). Ones on their own aren't in it.
func albumsOf(_ messages: [Message]) -> [String: [Message]] {
    func key(_ message: Message) -> String? {
        guard case .attachment(let attachment) = message.body, !attachment.voice, let album = attachment.album else { return nil }
        return message.senderUserId + " " + album.id
    }
    var groups: [String: [Message]] = [:]
    for message in messages { if let key = key(message) { groups[key, default: []].append(message) } }
    var found: [String: [Message]] = [:]
    for members in groups.values where members.count > 1 {
        let ordered = members.sorted {
            guard case .attachment(let a) = $0.body, case .attachment(let b) = $1.body else { return false }
            return (a.album?.index ?? 0) < (b.album?.index ?? 0)
        }
        for member in members { found[member.id] = member.id == members[0].id ? ordered : [] }
    }
    return found
}

struct MessageRow: View {
    enum Action { case react, reply, edit, delete, select, save, saveAll, join, report, resend, discard }

    let client: TetherClient
    let message: Message
    /// Everything sent together with it, when this one shows them all.
    var album: [Message]? = nil
    let group: Bool
    let heading: Bool
    /// Your newest message: say whether it's been seen.
    let showSeen: Bool
    let canAnswer: Bool
    let highlighted: Bool
    let onQuote: (String) -> Void
    let onReact: (String?) -> Void
    let onAction: (Action) -> Void
    /// Being changed, where it is: its text is a box.
    var editing = false
    var onSaveEdit: (String) -> Void = { _ in }
    var onCancelEdit: () -> Void = {}
    @Environment(AppModel.self) private var model
    /// Sending usually takes a moment; only say so when it takes longer.
    @State private var slow = false
    /// Tapped: says when it was sent.
    @State private var timed = false
    /// How far it's been dragged aside, to answer it.
    @State private var pulled: CGFloat = 0

    private var name: String {
        message.senderUsername.isEmpty ? (message.outgoing ? "You" : "Someone") : message.senderUsername
    }

    var body: some View {
        if case .notice(let text) = message.body {
            Text(text)
                .font(.footnote)
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
                .frame(maxWidth: .infinity)
                .padding(8)
        } else {
            HStack(alignment: .top, spacing: 10) {
                if heading {
                    Avatar(name: name, size: 36, picture: model.picture(message.senderUserId))
                } else {
                    Color.clear.frame(width: 36, height: 1)
                }
                VStack(alignment: .leading, spacing: 2) {
                    if heading {
                        HStack(alignment: .firstTextBaseline) {
                            Text(name).font(.subheadline.weight(.semibold)).foregroundStyle(message.outgoing ? AnyShapeStyle(.tint) : AnyShapeStyle(.primary))
                            Text(message.date, style: .time).font(.caption2).foregroundStyle(.secondary)
                        }
                    }
                    if let quote = message.reply { QuoteView(quote: quote) { onQuote(quote.messageId) } }
                    content
                    if !notes.isEmpty || !seen.isEmpty {
                        HStack(spacing: 6) {
                            if !notes.isEmpty {
                                Text(notes).font(.caption2).foregroundStyle(message.status == .failed || anyUnsent ? AnyShapeStyle(.red) : AnyShapeStyle(.secondary))
                            }
                            if !seen.isEmpty { seenFaces }
                        }
                        .transition(.opacity)
                    }
                    if !message.reactions.isEmpty { reactions }
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 2)
            .background(highlighted ? AnyShapeStyle(.tint.opacity(0.2)) : AnyShapeStyle(.background))
            .contentShape(.rect)
            // The first of a run says when already.
            .onTapGesture { if !heading { withAnimation(.snappy(duration: 0.2)) { timed.toggle() } } }
            .contextMenu { menu }
            .modifier(PullToReply(pulled: $pulled, enabled: answerable && !editing) { onAction(.reply) })
            .task(id: message.status) {
                slow = false
                guard message.status == .sending, (try? await Task.sleep(for: .seconds(1.5))) != nil else { return }
                withAnimation { slow = true }
            }
            .padding(.top, heading ? 12 : 0)
        }
    }

    @ViewBuilder
    private var content: some View {
        switch message.body {
        case .text(let text, _) where editing:
            EditBox(original: text, onSave: onSaveEdit, onCancel: onCancelEdit)
        case .text(let text, _):
            if text.isFewEmoji { Text(text).font(.system(size: 44)) } else { FormattedText(text) }
            if let link = message.link { LinkCard(client: client, link: link) }
        case .attachment where album != nil:
            AlbumView(client: client, attachments: (album ?? []).compactMap {
                if case .attachment(let attachment) = $0.body { attachment } else { nil }
            }) { onAction(.saveAll) }
        case .attachment(let attachment):
            if attachment.voice {
                VoiceMessageView(client: client, attachment: attachment)
            } else {
                AttachmentView(client: client, attachment: attachment) { onAction(.save) }
            }
        case .call(_, let video, let ended):
            HStack(spacing: 12) {
                Label((video ? "Video call" : "Call") + (ended ? " ended" : ""), systemImage: video ? "video.fill" : ended ? "phone.down.fill" : "phone.fill")
                    .foregroundStyle(ended ? .secondary : .primary)
                if !ended, canAnswer { Button("Join") { onAction(.join) }.buttonStyle(.borderedProminent).controlSize(.small) }
            }
            .messageCard()
        case .deleted:
            Text("Message deleted").italic().foregroundStyle(.secondary)
        case .notice:
            EmptyView()
        }
    }

    /// Something shown here wasn't sent.
    private var anyUnsent: Bool { (album ?? [message]).contains(where: \.unsent) }

    /// Only when there's something to say.
    private var notes: String {
        var notes = timed && !heading ? [message.date.formatted(date: .omitted, time: .shortened)] : []
        if message.edited { notes.append("Edited") }
        switch message.status {
        case .sending: if slow { notes.append("Sending…") }
        case .failed: notes.append("Not sent")
        case _ where anyUnsent: notes.append("Some not sent")
        // A group shows who instead, with their pictures.
        default: if showSeen, message.seenBy > 0, !group { notes.append("Seen") }
        }
        return notes.joined(separator: " · ")
    }

    /// In a group, who has read your newest message.
    private var seen: [Reader] {
        showSeen && group && message.status == .sent ? message.readers : []
    }

    private var seenFaces: some View {
        let shown = 8
        return HStack(spacing: 2) {
            ForEach(seen.prefix(shown), id: \.userId) { reader in
                Avatar(name: reader.username, size: 16, picture: model.picture(reader.userId))
            }
            if seen.count > shown {
                Text("+\(seen.count - shown)").font(.caption2).foregroundStyle(.secondary)
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Seen by " + seen.map(\.username).joined(separator: ", "))
    }

    private var reactions: some View {
        HStack(spacing: 4) {
            ForEach(message.reactions, id: \.emoji) { reaction in
                Button(reaction.count > 1 ? "\(reaction.emoji) \(reaction.count)" : reaction.emoji) {
                    onReact(reaction.mine ? nil : reaction.emoji)
                }
                .buttonStyle(.plain)
                .padding(.horizontal, 10)
                .padding(.vertical, 4)
                .background(reaction.mine ? AnyShapeStyle(.tint.opacity(0.2)) : AnyShapeStyle(.quaternary), in: .capsule)
                .overlay { if reaction.mine { Capsule().strokeBorder(.tint, lineWidth: 1) } }
                .disabled(!canAnswer)
            }
        }
    }

    @ViewBuilder
    private var menu: some View {
        Section(message.date.formatted(date: .abbreviated, time: .shortened)) {
            if anyUnsent {
                if canAnswer { Button("Try Again", systemImage: "arrow.clockwise") { onAction(.resend) } }
                Button("Delete", systemImage: "trash", role: .destructive) { onAction(.discard) }
            }
            switch message.body {
            case .text(let text, _):
                answers
                Button("Copy Text", systemImage: "doc.on.doc") { UIPasteboard.general.string = text }
                Button("Select Text", systemImage: "text.cursor") { onAction(.select) }
            case .attachment(let attachment):
                answers
                if album != nil { Button("Save All", systemImage: "square.and.arrow.down") { onAction(.saveAll) } }
                if !attachment.voice { Button("Save or Share", systemImage: "square.and.arrow.up") { onAction(.save) } }
            default:
                EmptyView()
            }
            if message.outgoing { changes }
            if !message.outgoing { Button("Report…", systemImage: "exclamationmark.bubble") { onAction(.report) } }
        }
    }

    @ViewBuilder
    private var changes: some View {
        switch message.body {
        case .text, .attachment:
            if canAnswer, message.status != .failed {
                if message.editable { Button("Edit", systemImage: "pencil") { onAction(.edit) } }
                Button("Delete", systemImage: "trash", role: .destructive) { onAction(.delete) }
            }
        default:
            EmptyView()
        }
    }

    @ViewBuilder
    private var answers: some View {
        if answerable {
            let mine = message.reactions.first { $0.mine }?.emoji
            ControlGroup {
                ForEach(commonReactions, id: \.self) { emoji in
                    // Choosing your current reaction again takes it back.
                    Button { onReact(emoji == mine ? nil : emoji) } label: {
                        Label { Text(emoji) } icon: { reactionPictures[emoji]?.renderingMode(.original) }
                    }
                }
            }
            .controlGroupStyle(.palette)
            // A row like this otherwise leaves the menu open.
            .menuActionDismissBehavior(.enabled)
            Button("More Reactions…", systemImage: "face.smiling") { onAction(.react) }
            Button("Reply", systemImage: "arrowshape.turn.up.left") { onAction(.reply) }
        }
    }

    /// Something someone said, that you can react or reply to.
    private var answerable: Bool {
        guard canAnswer, message.status != .failed else { return false }
        switch message.body {
        case .text, .attachment: return true
        default: return false
        }
    }
}

/// Dragging a message to the left answers it. (To the right goes back to
/// the list, from anywhere on the screen on newer iPhones.)
private struct PullToReply: ViewModifier {
    @Binding var pulled: CGFloat
    let enabled: Bool
    let onReply: () -> Void
    /// Far enough to answer once let go.
    private static let far: CGFloat = 56

    func body(content: Content) -> some View {
        if #available(iOS 18, *) {
            content
                .offset(x: -pulled)
                .background(alignment: .trailing) {
                    if pulled > 0 {
                        Image(systemName: "arrowshape.turn.up.left.fill")
                            .foregroundStyle(pulled >= Self.far ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
                            .scaleEffect(min(1, pulled / Self.far))
                            .opacity(min(1, pulled / Self.far))
                            .padding(.trailing, 20)
                            .accessibilityHidden(true)
                    }
                }
                .sensoryFeedback(.impact, trigger: pulled >= Self.far) { _, now in now }
                .gesture(SidewaysPan(enabled: enabled) { distance in
                    // Slower the further it goes.
                    pulled = distance < Self.far ? distance : Self.far + (distance - Self.far) / 4
                } onEnd: {
                    if pulled >= Self.far { onReply() }
                    withAnimation(.snappy(duration: 0.25)) { pulled = 0 }
                })
        } else {
            content
        }
    }
}

/// A drag to the left that starts out sideways. SwiftUI's own drag would
/// take the chat's scrolling with it.
@available(iOS 18, *)
private struct SidewaysPan: UIGestureRecognizerRepresentable {
    let enabled: Bool
    let onMove: (CGFloat) -> Void
    let onEnd: () -> Void

    func makeCoordinator(converter: CoordinateSpaceConverter) -> Coordinator { Coordinator() }

    func makeUIGestureRecognizer(context: Context) -> UIPanGestureRecognizer {
        let pan = UIPanGestureRecognizer()
        pan.maximumNumberOfTouches = 1
        pan.delegate = context.coordinator
        pan.isEnabled = enabled
        return pan
    }

    func updateUIGestureRecognizer(_ pan: UIPanGestureRecognizer, context: Context) {
        if pan.isEnabled != enabled { pan.isEnabled = enabled }
    }

    func handleUIGestureRecognizerAction(_ pan: UIPanGestureRecognizer, context: Context) {
        switch pan.state {
        case .began, .changed: onMove(max(0, -pan.translation(in: pan.view).x))
        case .ended, .cancelled, .failed: onEnd()
        default: break
        }
    }

    final class Coordinator: NSObject, UIGestureRecognizerDelegate {
        func gestureRecognizerShouldBegin(_ recognizer: UIGestureRecognizer) -> Bool {
            guard let pan = recognizer as? UIPanGestureRecognizer, let view = pan.view else { return false }
            let speed = pan.velocity(in: view)
            guard speed.x < 0, -speed.x > abs(speed.y) * 1.5 else { return false }
            // Photos sent together turn like pages, and a voice message has a slider.
            var under = view.hitTest(pan.location(in: view), with: nil)
            while let here = under {
                if here is UISlider { return false }
                if let scroll = here as? UIScrollView, scroll.contentSize.width > scroll.bounds.width + 1 { return false }
                under = here.superview
            }
            return true
        }
    }
}

private struct QuoteView: View {
    let quote: Quote
    let onTap: () -> Void

    var body: some View {
        Button(action: onTap) {
            VStack(alignment: .leading) {
                if !quote.senderUsername.isEmpty { Text(quote.senderUsername).font(.caption.weight(.semibold)) }
                Text(quote.preview).font(.caption).lineLimit(2).multilineTextAlignment(.leading)
            }
            .padding(.leading, 10)
            .overlay(alignment: .leading) { Capsule().fill(.tint).frame(width: 3).opacity(0.6) }
            .foregroundStyle(.secondary)
        }
        .buttonStyle(.plain)
        .accessibilityHint("Shows the message")
    }
}

private struct SelectTextView: View {
    let text: String
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            // A text view selects word by word; SwiftUI's Text only copies it all.
            TextEditor(text: .constant(text))
                .padding(.horizontal)
                .navigationTitle("Select Text")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
        }
    }
}

private struct RequestBar: View {
    let client: TetherClient
    let conversation: Conversation
    let onAccepted: () async -> Void
    let onBlocked: () -> Void
    let onReport: () -> Void
    @State private var error: String?

    var body: some View {
        VStack(spacing: 12) {
            Text(conversation.kind == .group
                ? "You were added to \(conversation.title). Messages appear once you accept."
                : "\(conversation.title) wants to message you.")
            ErrorText(error)
            HStack {
                Button("Report…", action: onReport).buttonStyle(.bordered)
                Button("Block", role: .destructive) {
                    Task {
                        do {
                            for person in conversation.members { try await client.block(userId: person.userId) }
                            onBlocked()
                        } catch {
                            self.error = error.text
                        }
                    }
                }
                .buttonStyle(.bordered)
                Button("Accept") {
                    do { try client.acceptRequest(conversationId: conversation.id) } catch { self.error = error.text }
                    Task { await onAccepted() }
                }
                .buttonStyle(.borderedProminent)
            }
        }
        .padding()
        .frame(maxWidth: .infinity)
    }
}

private struct Composer: View {
    let client: TetherClient
    let id: String
    /// Who it goes to.
    let to: String?
    @Binding var replyingTo: Message?
    @Binding var error: String?
    /// Up on a keyboard, in an empty box: change your last message.
    let onEditLast: () -> Void
    @Environment(AppModel.self) private var model
    @State private var draft = Draft()
    @State private var recorder: VoiceRecorder?
    @State private var takingPhoto = false
    @State private var choosingPhoto = false
    @State private var choosingFile = false
    @State private var photos: [PhotosPickerItem] = []
    @State private var sending = 0
    @State private var preparing = 0
    /// Picked to send: shown above the box until sent, with what's written
    /// there as their caption.
    @State private var picked: [Picked] = []
    /// Shown big, from the row of picked ones.
    @State private var looking: Picked?

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            if let message = replyingTo {
                HStack {
                    VStack(alignment: .leading, spacing: 1) {
                        Text("Replying to \(message.outgoing ? "yourself" : message.senderUsername)")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(.tint)
                        Text(message.preview).font(.caption).foregroundStyle(.secondary)
                    }
                    .lineLimit(1)
                    .padding(.leading, 10)
                    .overlay(alignment: .leading) { Capsule().fill(.tint).frame(width: 3) }
                    Spacer()
                    Button("Cancel Reply", systemImage: "xmark") { replyingTo = nil }.labelStyle(.iconOnly)
                }
            }
            if preparing > 0 { Text("Getting it ready…").font(.caption).foregroundStyle(.secondary) }
            if sending > 0 { Text("Sending the file…").font(.caption).foregroundStyle(.secondary) }
            if let error { ErrorText(error).font(.caption) }
            if recorder == nil, !picked.isEmpty { pickedRow }
            if let recorder { recording(recorder) } else { entry }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .onChange(of: replyingTo?.id) { if replyingTo != nil { draft.focus() } }
        // What you were writing is still there when you come back.
        .onAppear { if draft.empty, !Drafts[id].isEmpty { draft.put(Drafts[id]) } }
        .onDisappear {
            recorder?.cancel()
            Drafts[id] = draft.text
            if !draft.empty { Task { try? await client.setTyping(conversationId: id, typing: false) } }
        }
        .fullScreenCover(isPresented: $takingPhoto) {
            CameraView { photo in prepare([{ try await offMain { try Outgoing(photo: photo) } }]) }.ignoresSafeArea()
        }
        .fullScreenCover(item: $looking) { item in
            PickedView(item: item) { looking = nil }
        }
        // It would cover the call.
        .onChange(of: model.calls.active?.uuid) { takingPhoto = false }
        .photosPicker(
            isPresented: $choosingPhoto, selection: $photos, maxSelectionCount: 20, selectionBehavior: .ordered,
            matching: .any(of: [.images, .videos])
        )
        .onChange(of: photos) {
            guard !photos.isEmpty else { return }
            let picked = photos
            photos = []
            prepare(picked.map { item in { try await Outgoing(photo: item) } })
        }
        .fileImporter(isPresented: $choosingFile, allowedContentTypes: [.item], allowsMultipleSelection: true) { result in
            switch result {
            case .success(let urls): prepare(urls.map { url in { try await offMain { try Outgoing(file: url) } } })
            case .failure(let failure): error = failure.localizedDescription
            }
        }
    }

    private var entry: some View {
        HStack(alignment: .bottom) {
            Menu("Send a File", systemImage: "plus.circle.fill") {
                if CameraView.available { Button("Take Photo", systemImage: "camera") { takingPhoto = true } }
                Button("Photo or Video", systemImage: "photo") { choosingPhoto = true }
                Button("File", systemImage: "folder") { choosingFile = true }
            }
            .labelStyle(.iconOnly)
            .font(.title)
            MessageField(draft: draft, onEdit: edited, onUp: onEditLast)
                .overlay(alignment: .topLeading) {
                    if draft.empty {
                        Text(to.map { "Message \($0)" } ?? "Message")
                            .foregroundStyle(.tertiary)
                            .lineLimit(1)
                            // Not under the camera.
                            .padding(.trailing, 32)
                            .padding(.horizontal, 12)
                            .padding(.vertical, 8)
                            .allowsHitTesting(false)
                            .accessibilityHidden(true)
                    }
                }
                .overlay(alignment: .trailing) {
                    if CameraView.available, draft.empty {
                        Button("Take Photo", systemImage: "camera") { takingPhoto = true }
                            .labelStyle(.iconOnly)
                            .padding(.horizontal, 12)
                    }
                }
                .background(.quaternary, in: .rect(cornerRadius: 20))
            if draft.blank, picked.isEmpty {
                Button("Record a Voice Message", systemImage: "mic.circle.fill", action: record).labelStyle(.iconOnly).font(.title)
            } else {
                Button("Send", systemImage: "arrow.up.circle.fill", action: sendText).labelStyle(.iconOnly).font(.title)
            }
        }
    }

    /// What's picked to send: tap one to see it, or take it out.
    private var pickedRow: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                ForEach(picked) { item in
                    Button { looking = item } label: { thumbnail(item) }
                        .buttonStyle(.plain)
                        .accessibilityLabel(item.file.name)
                        .accessibilityIdentifier("picked")
                        .overlay(alignment: .topTrailing) {
                            Button("Remove \(item.file.name)", systemImage: "xmark.circle.fill") {
                                picked.removeAll { $0.id == item.id }
                            }
                            .labelStyle(.iconOnly)
                            .symbolRenderingMode(.palette)
                            .foregroundStyle(.white, .black.opacity(0.6))
                            .font(.title3)
                            .padding(2)
                        }
                }
            }
            .padding(.vertical, 2)
        }
    }

    private func thumbnail(_ item: Picked) -> some View {
        Group {
            if let preview = item.preview {
                Image(uiImage: preview).resizable().scaledToFill()
                    .overlay {
                        if item.file.mime.hasPrefix("video/") {
                            Image(systemName: "play.fill").foregroundStyle(.white).shadow(radius: 2)
                        }
                    }
            } else {
                VStack(spacing: 2) {
                    Image(systemName: "doc")
                    Text(item.file.name).font(.caption2).lineLimit(2).multilineTextAlignment(.center)
                }
                .padding(4)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(.quaternary)
            }
        }
        .frame(width: 72, height: 72)
        .clipShape(.rect(cornerRadius: 10))
    }

    private func recording(_ recorder: VoiceRecorder) -> some View {
        HStack {
            Button("Throw Away the Recording", systemImage: "trash", role: .destructive) {
                recorder.cancel()
                self.recorder = nil
            }
            .labelStyle(.iconOnly)
            .font(.title2)
            Image(systemName: "circle.fill").foregroundStyle(.red).accessibilityHidden(true)
            TimelineView(.periodic(from: recorder.startedAt, by: 0.5)) { context in
                Text("Recording \(clock(max(0, context.date.timeIntervalSince(recorder.startedAt))))").monospacedDigit()
            }
            Spacer()
            Button("Send", systemImage: "arrow.up.circle.fill") { sendRecording(recorder) }.labelStyle(.iconOnly).font(.title)
        }
    }

    private func edited() {
        if !draft.empty { error = nil }
        Drafts[id] = draft.text
        let typing = !draft.empty
        Task { try? await client.setTyping(conversationId: id, typing: typing) }
    }

    private func sendText() {
        let text = draft.take().trimmingCharacters(in: .whitespacesAndNewlines)
        Drafts[id] = ""
        if !picked.isEmpty {
            // What's written goes with them, as their caption.
            let files = picked.map(\.file)
            picked = []
            return send(files, caption: text)
        }
        guard !text.isEmpty else { return }
        let reply = replyingTo?.id
        replyingTo = nil
        Task {
            do { _ = try await client.sendReply(conversationId: id, text: text, replyTo: reply) } catch {
                // It's in the chat as "Not sent", to try again there.
                self.error = error.text
            }
        }
    }

    /// Read what was picked, to show it before it goes.
    private func prepare(_ loads: [() async throws -> Outgoing]) {
        preparing += 1
        error = nil
        Task {
            for load in loads {
                do {
                    let file = try await load()
                    picked.append(Picked(file: file, preview: await preview(file)))
                } catch {
                    self.error = error.text
                }
            }
            preparing -= 1
        }
    }

    /// Send files one after another, in the order they were picked; the
    /// caption goes with the last, right under them all.
    private func send(_ files: [Outgoing], caption: String) {
        let albumId = UUID().uuidString
        sending += 1
        Task {
            for (at, file) in files.enumerated() {
                do {
                    _ = try await client.sendAttachment(
                        conversationId: id, bytes: file.data, mime: file.mime, name: file.name,
                        caption: at == files.count - 1 && !caption.isEmpty ? caption : nil,
                        // Sent together, they're shown together.
                        album: files.count > 1 ? Album(id: albumId, index: UInt32(at), count: UInt32(files.count)) : nil
                    )
                } catch {
                    self.error = error.text
                }
            }
            sending -= 1
        }
    }

    private func record() {
        guard model.calls.active == nil else {
            error = "You can record once your call is over."
            return
        }
        error = nil
        Task {
            guard await AVAudioApplication.requestRecordPermission() else {
                error = "Tether needs the microphone to record. You can allow it in Settings."
                return
            }
            do { recorder = try VoiceRecorder() } catch { self.error = "Couldn't record: \(error.text)" }
        }
    }

    private func sendRecording(_ recorder: VoiceRecorder) {
        self.recorder = nil
        Task {
            do {
                guard let (sound, length) = try recorder.finish() else {
                    error = "Too short to send."
                    return
                }
                _ = try await client.sendVoice(conversationId: id, bytes: sound, mime: "audio/ogg", durationMs: length)
            } catch {
                self.error = error.text
            }
        }
    }
}

/// Something picked to send, before it goes.
private struct Picked: Identifiable {
    let id = UUID()
    let file: Outgoing
    let preview: UIImage?
}

/// A small picture of a picture or a video's first frame, for the check before sending.
private func preview(_ file: Outgoing) async -> UIImage? {
    if file.mime.hasPrefix("image/") {
        let data = file.data
        return (try? await offMain { () -> UIImage? in
            guard let source = CGImageSourceCreateWithData(data as CFData, nil) else { return nil }
            let options: [CFString: Any] = [
                kCGImageSourceCreateThumbnailFromImageAlways: true,
                kCGImageSourceCreateThumbnailWithTransform: true,
                kCGImageSourceThumbnailMaxPixelSize: 1600,
            ]
            return CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary).map { UIImage(cgImage: $0) }
        }) ?? nil
    }
    guard file.mime.hasPrefix("video/"), let copy = try? SharedFile(file.data, name: file.name) else { return nil }
    defer { copy.delete() }
    let generator = AVAssetImageGenerator(asset: AVURLAsset(url: copy.url))
    generator.appliesPreferredTrackTransform = true
    generator.maximumSize = CGSize(width: 1600, height: 1600)
    return (try? await generator.image(at: .zero).image).map { UIImage(cgImage: $0) }
}

/// One picked thing, big, before it's sent.
private struct PickedView: View {
    let item: Picked
    let onDone: () -> Void
    /// A video plays, as it will once sent, from a copy kept while it's shown.
    @State private var video: (file: SharedFile, player: AVPlayer)?

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Text(item.file.name).lineLimit(1)
                Spacer()
                Button("Done", action: onDone).bold()
            }
            .padding()
            Group {
                if let video {
                    VideoPlayer(player: video.player)
                } else if let preview = item.preview {
                    Image(uiImage: preview)
                        .resizable()
                        .scaledToFit()
                        .overlay {
                            if item.file.mime.hasPrefix("video/") {
                                Image(systemName: "play.fill")
                                    .font(.title2)
                                    .frame(width: 54, height: 54)
                                    .background(.black.opacity(0.6), in: .circle)
                                    .foregroundStyle(.white)
                            }
                        }
                        .accessibilityLabel(item.file.name)
                } else {
                    Label(item.file.name, systemImage: "doc").padding()
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .background(.black)
        .environment(\.colorScheme, .dark)
        .onAppear {
            guard item.file.mime.hasPrefix("video/"), video == nil,
                  let file = try? SharedFile(item.file.data, name: item.file.name) else { return }
            let player = AVPlayer(url: file.url)
            video = (file, player)
            VoicePlayer.stopCurrent()
            VoicePlayer.useSpeaker()
            player.play()
        }
        .onDisappear {
            guard let video else { return }
            video.player.pause()
            video.file.delete()
            self.video = nil
            VoicePlayer.doneWithSpeaker()
        }
    }
}

/// Changing a message where it is. On a keyboard, Return saves,
/// Shift+Return starts a new line and Escape puts it back.
private struct EditBox: View {
    let original: String
    let onSave: (String) -> Void
    let onCancel: () -> Void
    @State private var text = ""
    @FocusState private var focused: Bool

    var body: some View {
        VStack(alignment: .trailing, spacing: 6) {
            TextField("Edit Message", text: $text, axis: .vertical)
                .lineLimit(1...10)
                .focused($focused)
                .padding(.horizontal, 12)
                .padding(.vertical, 8)
                .background(.quaternary, in: .rect(cornerRadius: 16))
                .accessibilityIdentifier("edit message")
                .onKeyPress(.return, phases: .down) { press in
                    if press.modifiers.contains(.shift) { return .ignored }
                    onSave(text)
                    return .handled
                }
                .onKeyPress(.escape) {
                    onCancel()
                    return .handled
                }
            HStack {
                Button("Cancel", action: onCancel).buttonStyle(.bordered)
                Button("Save") { onSave(text) }.buttonStyle(.borderedProminent)
            }
            .controlSize(.small)
        }
        .padding(.vertical, 4)
        .onAppear {
            text = original
            focused = true
        }
    }
}
