import AVFoundation
import AVKit
import PhotosUI
import SwiftUI

struct ChatView: View {
    let client: TetherClient
    let id: String
    /// A message to show, such as one that was searched for in the list of chats.
    @Binding var goTo: String?
    /// The list of chats is beside it, so there's nothing to go back to.
    let beside: Bool
    let onClose: () -> Void
    @Environment(AppModel.self) private var model
    @Environment(\.mine) private var mine
    @State private var conversation: Conversation?
    @State private var messages: [Message] = []
    /// How they're shown; kept, as working it out takes a while in a long chat.
    @State private var rows: [ShownMessage] = []
    @State private var actions = RowActions()
    @State private var looker = Looker()
    /// Loading them, and whether something changed since that began.
    @State private var refreshing = false
    @State private var stale = false
    @State private var typing: [String] = []
    @State private var error: String?
    @State private var replyingTo: Message?
    @State private var editing: Message?
    /// To delete for everyone, once that's been confirmed: a message, or all of an album.
    @State private var deleting: [Message] = []
    @State private var forwarding: Forwarded?
    @State private var viewing: Sight?
    @State private var opened = OpenedFile()
    /// Something that worked, for a moment.
    @State private var said: String?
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
    /// The row with that line, where the chat opens.
    @State private var leftOff: String?
    /// The newest message is kept in view as more come.
    @State private var following = true
    /// Well up from the newest message, and whether it shows.
    @State private var away = false
    @State private var atEnd = true
    /// How often the button to the newest message was tapped.
    @State private var goneDown = 0
    /// How many messages to show: more load as you scroll up to the oldest.
    @State private var limit: UInt32 = Self.page
    @State private var loadingOlder = false
    @State private var openedAt = Date.now
    /// Still finding its place: a chat opens there without gliding, and
    /// laying out a long one can take seconds. Only from iOS 18 on is there
    /// a way to tell when it has.
    @State private var opening = true
    @State private var place = Place()
    /// Another number is another list, made from nothing.
    @State private var list = 0
    /// Between the rows there's nothing, or so little that nobody sees it: a
    /// change of it has the list guess anew how high all of them are.
    @State private var hair: CGFloat = 0
    private static let page: UInt32 = 300
    /// Opening a chat, at most this many are loaded to show where you left off.
    private static let mostUnread: UInt32 = 2000

    var body: some View {
        ScrollViewReader { scroll in
            let _ = prepare(scroll)
            ScrollView {
                LazyVStack(alignment: .leading, spacing: hair) {
                    if messages.count >= Int(limit) {
                        ProgressView().frame(maxWidth: .infinity).padding(8)
                            .task(id: loadingOlder) { await loadOlder(scroll) }
                            .onAppear { place.signs += 1 }
                            .onDisappear { place.signs -= 1 }
                    }
                    let newestMine = messages.last { $0.outgoing }?.id
                    let oldest = rows.first?.id
                    // One view for each, whatever it has over it: SwiftUI
                    // has to lay out all of them to count them otherwise,
                    // at every change.
                    ForEach(rows) { shown in
                        VStack(alignment: .leading, spacing: 0) {
                            if shown.marked {
                                ChatDivider(day: shown.day, new: shown.new, hue: shown.hue(mine), below: shown.beadUnderMark)
                            }
                            MessageRow(
                                client: client,
                                shown: shown,
                                group: conversation?.kind == .group,
                                showSeen: shown.latest.id == newestMine,
                                canAnswer: conversation?.state == .active,
                                highlighted: highlighted == shown.id,
                                editing: editing?.id == shown.id,
                                actions: actions
                            )
                        }
                        .overlay(alignment: .topLeading) {
                            if shown.id == oldest {
                                StrandBeyond(hue: shown.hue(mine)).offset(y: shown.beadBegins - StrandBeyond.long)
                            }
                        }
                        .modifier(Counted(row: shown.id, place: place))
                    }
                    // What the chat scrolls to: the same place as its scroll
                    // anchor, or the two would pull against each other. It's
                    // one of the list's rows, so going there makes the list
                    // lay out what's there. Below the list it would be where
                    // the list guesses that it ends, which it does anew
                    // whenever the keyboard or the reply bar comes or goes,
                    // and by far too much after a few pictures: the chat
                    // jumped, and could stay there with nothing in it.
                    ChatEnd(typing: rows.isEmpty ? [] : typing, line: !rows.isEmpty).id(FollowNewest.end)
                }
                .padding(.top, 12)
                .id(list)
            }
            .defaultScrollAnchor(.bottom)
            .scrollDismissesKeyboard(.interactively)
            .modifier(FollowNewest(
                newest: messages.last, leftOff: leftOff, goneDown: goneDown, scroll: scroll, place: place,
                following: $following, away: $away, atEnd: $atEnd, opening: $opening, hair: $hair
            ))
            .task { for await _ in place.losses() { await findRows(scroll) } }
            .overlay(alignment: .bottomTrailing) {
                DownButton(messages: messages, following: $following, away: $away, atEnd: $atEnd) { goneDown += 1 }
            }
            .overlay { if messages.isEmpty, conversation?.state == .active { hello } }
            // The message being changed comes into view, so its box can take the cursor.
            .onChange(of: editing?.id) {
                guard let id = editing?.id else { return }
                place.leave()
                withAnimation { scroll.scrollTo(id, anchor: .center) }
            }
            .task(id: goTo) {
                guard let wanted = goTo else { return }
                await show(wanted, scroll)
                // Also when the chat was left before it got there: the next one isn't to look for it.
                if goTo == wanted { goTo = nil }
            }
        }
        .environment(\.look, looker)
        .environment(\.people, (conversation?.members.map(\.username) ?? []) + [client.account().username])
        .environment(opened)
        .opening(opened)
        .saying($said)
        .safeAreaInset(edge: .top, spacing: 0) {
            VStack(spacing: 0) {
                head
                OfflineBar()
                if let warning = conversation?.warning {
                    HStack(alignment: .top, spacing: 9) {
                        Image(sign: .shieldAlert).across(18).accessibilityHidden(true)
                        Text(warning).font(.look(14, like: .footnote))
                    }
                    .foregroundStyle(.warned)
                    .padding(.horizontal, 16)
                    .padding(.vertical, 10)
                    .frame(maxWidth: .infinity)
                    .background(.up)
                }
            }
        }
        // Down to the end of the screen, under the keyboard too: the line goes on
        // under where you write, and would show through it.
        .safeAreaInset(edge: .bottom, spacing: 0) { bottomBar.background { Color.ground.ignoresSafeArea() } }
        .background { Color.ground.ignoresSafeArea() }
        .sheet(isPresented: $showingDetails) {
            if let conversation {
                DetailsView(
                    client: client, conversation: conversation,
                    onChanged: { Task { await reload() } },
                    onGone: onClose,
                    onShow: { goTo = $0 },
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
        .onChange(of: model.calls.active?.uuid) {
            showingDetails = false
            viewing = nil
        }
        .onChange(of: opened.error) { if let problem = opened.error { error = problem } }
        .fullScreenCover(item: $viewing) { sight in
            Viewer(client: client, sights: sights(in: messages), start: sight, onForward: { forwarding = Forwarded(ids: [$0.id]) }) { viewing = nil }
        }
        .sheet(item: $forwarding) { ForwardView(client: client, from: id, messages: $0.ids) { said = $0 } }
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
            VoicePlayer.shared.following = (id, nextVoice)
        }
        .onDisappear {
            if model.visible == id { model.visible = nil }
            // A voice message plays while its chat is open.
            VoicePlayer.stopCurrent()
            if VoicePlayer.shared.following?.chat == id { VoicePlayer.shared.following = nil }
        }
        .onReceive(model.events, perform: heard)
        .onChange(of: model.active) { if model.active { refresh() } }
        .sheet(item: $reactingTo) { message in
            let mine = message.reactions.first { $0.mine }?.emoji
            // Choosing your current reaction again takes it back.
            ReactionPicker(mine: mine) { react(message, $0 == mine ? nil : $0) }
        }
        .confirmationDialog(
            deleting.count > 1 ? "Delete all \(deleting.count) for everyone?" : "Delete for everyone?",
            isPresented: Binding { !deleting.isEmpty } set: { if !$0 { deleting = [] } },
            titleVisibility: .visible,
            presenting: deleting
        ) { messages in
            Button("Delete", role: .destructive) { delete(messages) }
        } message: { messages in
            Text("\(messages.count > 1 ? "They disappear" : "It disappears") for everyone in this conversation.")
        }
        .sheet(item: $selecting) { SelectTextView(text: $0.preview(full: true)) }
        .sheet(item: $sharing, onDismiss: { lastShared?.delete() }) { ShareSheet(file: $0) }
    }

    /// Who it's with, and the way to call them.
    private var head: some View {
        let hue = Hues.of(conversation?.title ?? "")
        return HStack(spacing: 2) {
            if !beside {
                SignButton("Tether", .arrowLeft, across: 23) { onClose() }
                    .foregroundStyle(hue.soft)
                    .accessibilityIdentifier("BackButton")
            }
            Button { showingDetails = true } label: {
                HStack(spacing: 11) {
                    Ringed(name: conversation?.title ?? "", size: 38, picture: model.picture(conversation?.pictureId))
                    VStack(alignment: .leading, spacing: 0) {
                        Text(conversation?.title ?? "").font(.look(16.5, .bold, like: .headline)).foregroundStyle(.ink)
                        if let under {
                            Text(under).font(.look(13, like: .caption)).foregroundStyle(typing.isEmpty ? hue.soft : hue.line)
                        }
                    }
                    .lineLimit(1)
                    Spacer(minLength: 0)
                }
                .padding(.leading, beside ? 14 : 2)
                .frame(minHeight: 60)
                .contentShape(.rect)
            }
            .buttonStyle(.dims)
            .disabled(conversation == nil)
            .accessibilityHint("Shows details")
            if let conversation, conversation.state == .active {
                if let going {
                    Button("Join Call") { model.calls.start(conversation, callId: going.callId, video: going.video) }
                        .buttonStyle(.tinted(hue, small: true))
                        .fixedSize()
                        .padding(.trailing, 6)
                } else {
                    SignButton("Call", .phone, across: 20, room: 44) { model.calls.start(conversation, video: false) }
                        .foregroundStyle(hue.line)
                        .background(hue.middle, in: .rect(cornerRadius: 11).inset(by: 2))
                    SignButton("Video Call", .video, across: 20, room: 44) { model.calls.start(conversation, video: true) }
                        .foregroundStyle(hue.soft)
                }
            }
        }
        .padding(.leading, 4)
        .padding(.trailing, 6)
        .background(hue.low)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("head")
    }

    /// The newest call here, if others are in it and you aren't: wherever
    /// you've scrolled to, it can be joined.
    private var going: (callId: String, video: Bool)? {
        for message in messages.reversed() {
            guard case .call(let callId, let video, let ended, _, _) = message.body else { continue }
            return ended || model.calls.active?.callId == callId ? nil : (callId: callId, video: video)
        }
        return nil
    }

    /// Under the name: who's typing, or how many are in it.
    private var under: String? {
        let group = conversation?.kind == .group
        switch typing.count {
        case 0 where conversation?.state == .left: return nil
        case 0: return group ? "\((conversation?.members.count ?? 0) + 1) people" : nil
        case 1: return group ? "\(typing[0]) is typing…" : "typing…"
        case 2: return "\(typing[0]) and \(typing[1]) are typing…"
        default: return "Several people are typing…"
        }
    }

    /// Nothing here yet.
    private var hello: some View {
        VStack(spacing: 6) {
            Ringed(name: conversation?.title ?? "", size: 92, picture: model.picture(conversation?.pictureId), thick: 4, gap: 3)
                .padding(.bottom, 8)
            Text(conversation?.title ?? "").font(.look(22, .title, like: .title2))
            Text("Say hello. Only the people in this chat can read it.")
                .font(.look(15, like: .subheadline))
                .foregroundStyle(.dim)
                .multilineTextAlignment(.center)
        }
        .padding(.horizontal, Strand.words + 8)
        .accessibilityElement(children: .combine)
    }

    @ViewBuilder
    private var bottomBar: some View {
        switch conversation?.state {
        case .request:
            if let conversation { RequestBar(client: client, conversation: conversation, onAccepted: reload, onDeclined: onClose) {
                reporting = conversation.members.first.map { .init(person: $0) }
            } }
        case .left:
            if let conversation { LeftBar(client: client, conversation: conversation, onDeleted: onClose) }
        default:
            Composer(client: client, id: id, to: conversation?.title, people: conversation?.kind == .group ? conversation?.members ?? [] : [], begun: !messages.isEmpty, replyingTo: $replyingTo, error: $error) {
                if let last = messages.last(where: \.editable) {
                    replyingTo = nil
                    editing = last
                }
            }
                .disabled(conversation == nil)
        }
    }

    /// What messages call when they're tapped or held. They aren't handed
    /// closures of their own: those would count as new each time, and every
    /// message on screen be drawn again.
    private func prepare(_ scroll: ScrollViewProxy) {
        place.newest = rows.last?.id
        place.oldest = rows.first?.id
        place.more = messages.count >= Int(limit)
        looker.show = { viewing = $0 }
        actions.quote = { quoted in Task { await show(quoted, scroll) } }
        actions.react = { react($0, $1) }
        actions.save = { save($0, $1) }
        actions.cancel = { editing = nil }
        actions.act = { action, shown in
            let all = shown.album ?? [shown.message]
            switch action {
            case .save: save(all)
            case .share: share(all)
            case .forward: forwarding = Forwarded(ids: all.map(\.id))
            case .delete: deleting = all
            case .resend, .discard: handleUnsent(all.filter(\.unsent), again: action == .resend)
            default: act(action, on: shown.message)
            }
        }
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
        case .join, .callBack:
            if let conversation, case .call(let callId, let video, _, _, _) = message.body {
                model.calls.start(conversation, callId: action == .join ? callId : nil, video: video)
            }
        case .select: selecting = message
        case .report:
            if let person = try? client.person(userId: message.senderUserId) {
                reporting = .init(person: person, message: message)
            }
        // About the whole album: the row's caller handles them.
        case .save, .share, .forward, .delete, .resend, .discard: break
        }
    }

    private func attachments(_ messages: [Message]) -> [Attachment] {
        messages.compactMap { if case .attachment(let attachment) = $0.body { attachment } else { nil } }
    }

    /// The voice message right after another from the same person, if there's one.
    private func nextVoice(after fileId: String) -> Attachment? {
        guard let at = messages.firstIndex(where: { attachments([$0]).first?.fileId == fileId }), at + 1 < messages.count,
              messages[at + 1].senderUserId == messages[at].senderUserId else { return nil }
        return attachments([messages[at + 1]]).first { $0.voice }
    }

    /// Pictures and videos go to Photos; the share sheet has a place for anything else.
    private func save(_ messages: [Message]) {
        let all = attachments(messages)
        guard all.allSatisfy(\.viewable) else { return share(messages) }
        Task {
            do { said = try await saveToPhotos(client, all) } catch { self.error = error.text }
        }
    }

    private func share(_ messages: [Message]) {
        Task {
            do {
                var files: [(Data, String)] = []
                for attachment in attachments(messages) {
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

    /// Scroll to a message, however far back, and light it up for a moment.
    private func show(_ wanted: String, _ scroll: ScrollViewProxy) async {
        // Asked for while the chat is still opening.
        for _ in 0..<100 where conversation == nil { try? await Task.sleep(for: .milliseconds(50)) }
        let far = !messages.contains { $0.id == wanted }
        // Finding its place anew: nothing takes it back to the newest message.
        let settling = far || opening && Date.now.timeIntervalSince(openedAt) < 10
        following = false
        opening = settling
        place.goingTo = wanted
        if far {
            let (client, id) = (client, id)
            guard let depth = (try? await offMain { try client.depth(conversationId: id, messageId: wanted) }).flatMap({ $0 }) else {
                error = "That message isn't on this \(UIDevice.current.model) any more."
                opening = false
                if #available(iOS 18, *) { following = place.short < 60 } else { following = true }
                return
            }
            limit = max(limit, depth + 50)
            await reload()
            // Unless more were asked for meanwhile: then they come with those.
            for _ in 0..<100 where !messages.contains(where: { $0.id == wanted }) { try? await Task.sleep(for: .milliseconds(50)) }
        }
        guard !Task.isCancelled else { return }
        let row = rowShowing(wanted, in: messages, newFrom: newFrom)
        withAnimation { highlighted = row }
        if settling {
            // Unless another was asked for meanwhile.
            guard await place.go(to: row, at: .center, scroll, while: { opening && !following }) else { return }
            // You may have sent something meanwhile.
            if #available(iOS 18, *), opening, !following { following = place.short < 60 }
            opening = false
        } else {
            withAnimation { scroll.scrollTo(row, anchor: .center) }
        }
        // Before iOS 18 nothing tells when the person scrolls back down.
        if #unavailable(iOS 18) { following = true }
        Task {
            try? await Task.sleep(for: .seconds(1.8))
            if highlighted == row { withAnimation { highlighted = nil } }
            // One right at the end moves nothing, so nothing else says that it's there.
            if #available(iOS 18, *), !following, !opening, place.short < 8 { following = true }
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

    private func delete(_ messages: [Message]) {
        if messages.contains(where: { $0.id == replyingTo?.id }) { replyingTo = nil }
        if messages.contains(where: { $0.id == editing?.id }) { editing = nil }
        Task {
            for message in messages {
                do { try await client.deleteMessage(conversationId: id, messageId: message.id) } catch {
                    self.error = error.text
                }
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
        case .message(let message, _) where message.conversationId == id: refresh()
        case .messageChanged(let conversation, _) where conversation == id: refresh()
        case .seen(let conversation) where conversation == id: refresh()
        case .typing(let conversation) where conversation == id: typing = client.typing(conversationId: id)
        case .conversationsChanged: refresh()
        default: break
        }
    }

    /// The top of what's loaded shows, scrolled up to or because all of it
    /// fits on the screen: the messages before it load, and the one you were
    /// at stays where it was.
    private func loadOlder(_ scroll: ScrollViewProxy) async {
        // It can show for a moment while the chat is still opening.
        if #available(iOS 18, *) {
            while opening, !Task.isCancelled { try? await Task.sleep(for: .milliseconds(100)) }
        } else {
            try? await Task.sleep(for: .seconds(max(0, 1 - Date.now.timeIntervalSince(openedAt))))
        }
        try? await Task.sleep(for: .milliseconds(50))
        guard !Task.isCancelled, !loadingOlder, messages.count >= Int(limit) else { return }
        loadingOlder = true
        place.loading = true
        let oldest = messages.first?.id
        limit += Self.page
        Task {
            await reload()
            // Where that one is now is known once they're all drawn.
            await Task.yield()
            var stays = true
            if #available(iOS 18, *) { stays = !following }
            if stays, let oldest { scroll.scrollTo(rowShowing(oldest, in: messages, newFrom: newFrom), anchor: .top) }
            loadingOlder = false
            place.loading = false
        }
    }

    /// A list busy laying out has no rows for a moment. One that has lost
    /// them stays empty until a finger moves it: it's sent to where it was,
    /// then away and back, and then it's made anew.
    private func findRows(_ scroll: ScrollViewProxy) async {
        var tries = 0, fine = 0
        while tries < 5, fine < 5 {
            try? await Task.sleep(for: .milliseconds(200))
            guard !Task.isCancelled else { return }
            guard place.blank, let newest = place.newest else { fine += 1; continue }
            (tries, fine) = (tries + 1, 0)
            let row = following ? newest : place.left ?? place.goingTo ?? newest
            if tries == 2 { scroll.scrollTo(row, anchor: .top) }
            if tries == 3 { list += 1 }
            if tries > 1 { try? await Task.sleep(for: .milliseconds(50)) }
            scroll.scrollTo(row, anchor: following ? .bottom : .center)
        }
    }

    /// Something changed. While that's being loaded more may: that's one
    /// more time in the end, however much it is.
    private func refresh() {
        stale = true
        guard !refreshing else { return }
        refreshing = true
        Task {
            while stale {
                stale = false
                await reload()
            }
            refreshing = false
        }
    }

    private func reload() async {
        let (client, id) = (client, id)
        var limit = limit
        // Only what's on screen counts as read.
        let reading = model.active
        let firstTime = conversation == nil
        var left: String?
        if firstTime {
            // From where you left off, unless that's very far.
            let found = try? await offMain { () -> (String, UInt32)? in
                guard let left = try client.firstUnread(conversationId: id) else { return nil }
                return (left, try client.depth(conversationId: id, messageId: left) ?? 0)
            }
            if let (first, depth) = found {
                left = first
                if depth >= limit, depth <= Self.mostUnread { limit = depth + 50 }
            }
            self.limit = max(self.limit, limit)
        }
        let most = limit
        let loaded = try? await offMain {
            let loaded = (try client.conversation(conversationId: id), try client.messages(conversationId: id, before: nil, limit: most))
            if reading { try client.markRead(conversationId: id) }
            return loaded
        }
        if reading { model.notifications.count() }
        // More were asked for meanwhile: those are on their way.
        if let loaded, most == self.limit {
            // What's under messages eases in. New messages don't: scrolling
            // to them is the movement, and the two animated together made
            // the chat drop and spring back when you sent one.
            let arrived = loaded.1.last?.id != messages.last?.id || loaded.1.count != messages.count
            // Something may have come in during the first time: that makes two,
            // and the second finds everything read already.
            if firstTime, let left {
                newFrom = left
            } else if arrived, loaded.1.last?.outgoing == true {
                newFrom = nil
            }
            let rows = shownMessages(loaded.1, newFrom: newFrom, all: loaded.1.count < Int(most)).bending(like: self.rows)
            if firstTime, leftOff == nil { leftOff = rows.first(where: \.new)?.id }
            if conversation != loaded.0 || messages != loaded.1 || self.rows != rows {
                withAnimation(arrived ? nil : .snappy(duration: 0.25)) {
                    (conversation, messages) = (loaded.0, loaded.1)
                    self.rows = rows
                }
            }
        }
        // Nothing waits for that: on a bad connection it takes a while.
        if reading { Task { try? await client.sendReadReceipt(conversationId: id) } }
    }
}

/// Where the chat is. Written at every step of a scroll, which draws nothing anew.
@MainActor
private final class Place {
    /// How far it is from here to the end. Only known from iOS 18 on.
    var short: CGFloat = 0
    /// The row it's finding its way to.
    var goingTo: String? { didSet { turn += 1 } }
    /// Only the last one asked for goes on.
    private var turn = 0
    /// Going to the newest message was just asked for: what starts to glide
    /// now is that, and not a tap on the clock, which goes to the top.
    private(set) var justAsked = false
    private var asks = 0

    func ask() {
        justAsked = true
        asks += 1
        let mine = asks
        Task {
            // For a second, in steps: a phone too busy to draw starts to glide
            // seconds later, and only one step goes by meanwhile.
            for _ in 0..<10 {
                try? await Task.sleep(for: .milliseconds(100))
                guard asks == mine else { return }
            }
            justAsked = false
        }
    }

    /// Going elsewhere: what starts to glide now is that.
    func leave() {
        asks += 1
        justAsked = false
    }

    /// Where the bottom edge was when something nobody asked for here began to glide.
    var glidesFrom: CGFloat?

    /// The rows the list has made: those on the screen and a few around it.
    private var rows: [UUID: String] = [:]
    /// The one that went last: where the chat was, when none is left.
    private(set) var left: String?
    /// The chat's last row, once its messages have loaded.
    var newest: String? { didSet { if oldValue == nil, newest != nil { lost?.yield() } } }
    private var lost: AsyncStream<Void>.Continuation?

    /// There are messages, but the list shows none of them.
    var blank: Bool { rows.isEmpty && newest != nil }

    /// Each time that could be so.
    func losses() -> AsyncStream<Void> {
        AsyncStream(bufferingPolicy: .bufferingNewest(1)) {
            lost = $0
            $0.yield()
        }
    }

    /// What it begins with: its first row, and as long as there are older
    /// messages to load the sign over it, which the list has made or not.
    var oldest: String?
    var more = false
    var signs = 0
    var loading = false
    /// It's at the top of the height it believes in. Known from iOS 18 on, as is whether anything moves it.
    var atTop = false
    var idle = true
    var makingRoom = false

    /// It's at its top, but what it begins with is further up, where nobody can get to.
    var falseTop: Bool {
        guard atTop, idle, !loading else { return false }
        return more ? signs == 0 : oldest.map { !rows.values.contains($0) } ?? false
    }

    func came(_ me: UUID, _ row: String) { rows[me] = row }

    func went(_ me: UUID) {
        guard let row = rows.removeValue(forKey: me) else { return }
        left = row
        if rows.isEmpty { lost?.yield() }
    }

    /// Go to a row without gliding. What's on the way there isn't laid out
    /// yet, so where it is only shows as it gets there: until it has stayed
    /// put for a second, or `wanted` no more. False if it was sent elsewhere
    /// meanwhile.
    @discardableResult
    func go(to row: String, at anchor: UnitPoint, _ scroll: ScrollViewProxy, while wanted: () -> Bool) async -> Bool {
        goingTo = row
        let mine = turn
        var steady = 0, before: CGFloat = .infinity
        // Before iOS 18 nothing tells that a finger wants to go elsewhere.
        var tries = 4
        if #available(iOS 18, *) { tries = 200 }
        for _ in 0..<tries where steady < 10 && turn == mine && wanted() && !Task.isCancelled {
            scroll.scrollTo(row, anchor: anchor)
            try? await Task.sleep(for: .milliseconds(100))
            steady = abs(short - before) < 1 ? steady + 1 : 0
            before = short
        }
        return turn == mine && !Task.isCancelled
    }
}

/// Tells the chat's place while the list has this row.
private struct Counted: ViewModifier {
    let row: String
    let place: Place
    /// Not the message: a new row can come for it before the old one goes.
    @State private var me = UUID()

    func body(content: Content) -> some View {
        content
            .onAppear { place.came(me, row) }
            .onDisappear { place.went(me) }
    }
}

/// Keeps the newest message in view as messages come, pictures load and the
/// keyboard opens, unless you've scrolled away from it.
private struct FollowNewest: ViewModifier {
    static let end = "end of the chat"
    let newest: Message?
    /// Where to open instead, with what's new under it: the row the line is
    /// over. When all of that fits, the newest message is at the bottom all
    /// the same.
    let leftOff: String?
    /// How often you asked for the newest message, wherever it is from here.
    let goneDown: Int
    let scroll: ScrollViewProxy
    let place: Place
    @Binding var following: Bool
    /// Well up from the newest message.
    @Binding var away: Bool
    /// The newest message shows.
    @Binding var atEnd: Bool
    @Binding var opening: Bool
    @Binding var hair: CGFloat
    /// The first messages came.
    @State private var begun = false
    /// On its way to the newest message, for as long as it takes: on a busy phone that can be seconds.
    @State private var gliding = false
    @State private var settling = false
    /// A finger on the chat: past its end then is the finger's doing.
    @State private var touching = false
    @State private var pastEnd = false
    @Environment(\.scenePhase) private var phase

    func body(content: Content) -> some View {
        let moved = content.onChange(of: newest?.id) { old, _ in
            // Not while reading further up, unless you sent it. The first ones
            // to load weren't sent just now.
            guard following || old != nil && newest?.outgoing == true else { return }
            following = true
            if old == nil {
                begun = true
                if #available(iOS 18, *), leftOff != nil { following = false }
            }
            if following { toNewest(animated: !opening) }
        }
        .onChange(of: goneDown) {
            opening = false
            following = true
            toNewest(animated: true)
        }
        if #available(iOS 18, *) {
            moved
                .onScrollPhaseChange { old, new, context in
                    touching = new == .tracking || new == .interacting
                    if touching { opening = false }
                    place.idle = new == .idle
                    makeRoom()
                    place.glidesFrom = nil
                    switch new {
                    case .tracking:
                        break
                    case .animating:
                        // What moves while the chat opens is SwiftUI making
                        // room, even when nothing here asked for a glide.
                        gliding = opening || place.justAsked
                        // Later it can be that too, or going to somewhere else
                        // in the chat: which one shows on the way.
                        if !gliding { place.glidesFrom = context.geometry.bottom }
                    case .idle:
                        if following, gliding || old == .animating {
                            // A picture loading halfway, or a phone too busy to draw, can leave it short.
                            toNewest(animated: false)
                        } else if old != .tracking || !following, !opening {
                            // A tap too, when it came while the chat was still finding its place.
                            following = context.geometry.short < 60
                            // A glide to somewhere near can end a little short too.
                            if following, old == .animating { toNewest(animated: false) }
                        }
                        gliding = false
                    default:
                        gliding = false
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
                        // Until it shows where that's going.
                        if place.glidesFrom != nil { try? await Task.sleep(for: .milliseconds(100)) }
                        settling = false
                        guard following else { return }
                        toNewest(animated: !opening)
                        // Heights that settled on the way can leave it short, on a busy phone more than once.
                        for _ in 0..<5 {
                            try? await Task.sleep(for: .milliseconds(400))
                            guard following, place.short > 1 else { return }
                            toNewest(animated: false)
                        }
                    }
                }
                .onScrollGeometryChange(for: [CGFloat].self) { [$0.short, $0.bottom] } action: { _, now in
                    place.short = now[0]
                    // Up, away from the newest message, as after a tap on the
                    // clock. Room for something new is made going down.
                    if let from = place.glidesFrom, now[1] < from - 30, now[0] > 30 {
                        place.glidesFrom = nil
                        following = false
                    }
                }
                .task(id: begun) {
                    guard begun else { return }
                    if let leftOff, place.goingTo == nil { return await open(at: leftOff) }
                    // Until it has stayed at its end for a second, but not forever.
                    var steady = 0
                    for _ in 0..<200 where steady < 10 && opening && following {
                        if place.short > 8 { toNewest(animated: false) }
                        steady = place.short > 8 ? 0 : steady + 1
                        try? await Task.sleep(for: .milliseconds(100))
                    }
                    // Unless it's on its way to a message meanwhile.
                    if !Task.isCancelled, following { opening = false }
                }
                .onScrollGeometryChange(for: Bool.self) { $0.short > $0.containerSize.height / 2 } action: { _, now in
                    away = now
                }
                .onScrollGeometryChange(for: Bool.self) { $0.short < 60 } action: { _, now in
                    atEnd = now
                }
                .onScrollGeometryChange(for: Bool.self) { $0.contentOffset.y + $0.contentInsets.top < 1 } action: { _, now in
                    place.atTop = now
                    makeRoom()
                }
                // Left below its end, as when the keyboard went away with the
                // app in the background: blank space under the newest message.
                .onScrollGeometryChange(for: Bool.self) { $0.short < -30 } action: { _, past in
                    pastEnd = past
                    if past, !touching { toNewest(animated: true) }
                }
                // Scrolling while in the background can come to nothing.
                .onChange(of: phase) {
                    if phase == .active, pastEnd { toNewest(animated: false) }
                }
        } else {
            moved.task(id: begun) {
                guard begun, let leftOff, place.goingTo == nil else { return }
                await place.go(to: leftOff, at: Self.leftOffAt, scroll) { true }
            }
        }
    }

    /// The list guesses how high the rows are that it hasn't made yet. On the
    /// way up it can believe that it's at its top while the first messages are
    /// still above that, and nothing scrolls there. When it guesses anew it
    /// makes room for them, and what's on the screen stays where it is.
    private func makeRoom() {
        guard place.falseTop, !opening, !place.makingRoom else { return }
        place.makingRoom = true
        Task {
            for _ in 0..<20 {
                // What's missing may just be coming.
                try? await Task.sleep(for: .milliseconds(50))
                guard place.falseTop else { break }
                hair = hair == 0 ? 0.001 : 0
                try? await Task.sleep(for: .milliseconds(250))
            }
            place.makingRoom = false
        }
    }

    /// Near the top, with the end of what you had read over it.
    private static let leftOffAt = UnitPoint(x: 0.5, y: 0.12)

    private func open(at row: String) async {
        // Unless it's on its way to a message meanwhile.
        guard await place.go(to: row, at: Self.leftOffAt, scroll, while: { opening && !following }), opening else { return }
        opening = false
        // You may have sent something meanwhile.
        if !following { following = place.short < 60 }
    }

    private func toNewest(animated: Bool) {
        guard newest != nil else { return }
        place.ask()
        withAnimation(animated ? .snappy(duration: 0.25) : nil) { scroll.scrollTo(Self.end, anchor: .bottom) }
    }
}

@available(iOS 18, *)
extension ScrollGeometry {
    /// Where in the chat the bottom edge is, over the message box. What's under the bars counts as visible.
    fileprivate var bottom: CGFloat { visibleRect.maxY - contentInsets.bottom }
    /// How far it is from there to the end.
    fileprivate var short: CGFloat { contentSize.height - bottom }
}

/// Back to the newest message: well up from it, or when something came that
/// doesn't show, however little is missing. With how many came meanwhile.
private struct DownButton: View {
    let messages: [Message]
    // Bindings, so that only this is drawn anew when they change, not the chat.
    @Binding var following: Bool
    @Binding var away: Bool
    @Binding var atEnd: Bool
    let action: () -> Void
    /// The newest one that showed.
    @State private var seen: String?
    @Environment(\.mine) private var mine

    private var missed: Int {
        guard let last = messages.lastIndex(where: { $0.id == seen }) else { return 0 }
        return messages[(last + 1)...].filter { !$0.outgoing }.count
    }

    var body: some View {
        let missed = missed
        let shows = following || atEnd
        let wanted = away || !shows && missed > 0
        ZStack {
            // Something that's always there, for what follows to hold on to.
            Color.clear.frame(width: 0, height: 0)
            if wanted {
                Button(action: action) {
                    Image(sign: .arrowDown)
                        .across(20)
                        .foregroundStyle(.ink)
                        .frame(width: 40, height: 40)
                        .background(.higher, in: .circle)
                        .contentShape(Circle().inset(by: -4))
                }
                .buttonStyle(.dims)
                .accessibilityLabel("Go to the Newest Message")
                .overlay(alignment: .top) {
                    if missed > 0 { Count(text: missed > 99 ? "99+" : "\(missed)", hue: mine).offset(y: -9) }
                }
                .shadow(color: .black.opacity(0.35), radius: 6, y: 2)
                .padding(12)
                .transition(.scale.combined(with: .opacity))
            }
        }
        .animation(.snappy(duration: 0.2), value: wanted)
        // What was there when you came in isn't new here.
        .onChange(of: messages.last?.id, initial: true) { _, new in if seen == nil { seen = new } }
        .task(id: shows ? messages.last?.id : nil) {
            // Once it's laid out, a new one may not show after all.
            guard shows, (try? await Task.sleep(for: .milliseconds(300))) != nil else { return }
            seen = messages.last?.id
        }
    }
}

extension Message: Identifiable {
    /// Part of a run of messages from one person, which shows their name once.
    func continues(_ previous: Message?) -> Bool {
        guard let previous, previous.senderUserId == senderUserId, !previous.happened else { return false }
        return sentAt - previous.sentAt < 5 * 60 * 1000 && Calendar.current.isDate(previous.date, inSameDayAs: date)
    }

    var date: Date { Date(timeIntervalSince1970: Double(sentAt) / 1000) }

    /// Nobody said it: a call, or somebody came or went.
    var happened: Bool {
        switch body {
        case .notice, .call: true
        default: false
        }
    }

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

/// Of messages deleted right after another by the same person: the first of
/// them, with how many there are, and the rest with 0.
func deletedRuns(_ messages: [Message], newFrom: String?) -> [String: Int] {
    var found: [String: Int] = [:]
    var run: [Message] = []
    func close() {
        for message in run { found[message.id] = 0 }
        if let first = run.first { found[first.id] = run.count }
        run = []
    }
    for message in messages {
        guard case .deleted = message.body else {
            close()
            continue
        }
        // The line over what's new stays where it is.
        if let last = run.last, message.id == newFrom || last.senderUserId != message.senderUserId
            || !Calendar.current.isDate(last.date, inSameDayAs: message.date) { close() }
        run.append(message)
    }
    close()
    return found
}

/// A message, and what's shown with it.
struct ShownMessage: Identifiable, Equatable {
    let message: Message
    /// Everything sent together with it, when this one shows them all.
    let album: [Message]?
    /// How many deleted in a row it stands for, when it was.
    let deleted: Int
    /// The day over it, if it's the first of one.
    let day: String?
    /// The line over what's new is above it.
    let new: Bool
    /// Who it's from: not again for the next ones.
    let heading: Bool
    /// How the line beside it goes on to the next one.
    var tie = Tie()

    var id: String { message.id }
    /// There's a mark on the line over it.
    var marked: Bool { day != nil || new }
    /// Whoever has seen this one has seen all that's shown with it.
    var latest: Message { album?.max { $0.receivedAt < $1.receivedAt } ?? message }
}

/// `all`: there's nothing before them.
func shownMessages(_ messages: [Message], newFrom: String?, all: Bool) -> [ShownMessage] {
    let albums = albumsOf(messages)
    let deleted = deletedRuns(messages, newFrom: newFrom)
    var rows: [ShownMessage] = []
    var previous: Message?
    for message in messages {
        defer { previous = message }
        // The rest of an album shows with its first. And of several deleted
        // in a row, one says so for all.
        if albums[message.id]?.isEmpty == true || deleted[message.id] == 0 { continue }
        let album = albums[message.id]
        let new = newFrom != nil && (message.id == newFrom || album?.contains { $0.id == newFrom } == true)
        // Over the oldest one only once there's nothing before it to load.
        let day = previous.map { !Calendar.current.isDate($0.date, inSameDayAs: message.date) } ?? all
        rows.append(ShownMessage(
            message: message, album: album, deleted: deleted[message.id] ?? 1,
            day: day ? message.date.dayName : nil, new: new, heading: !message.happened && (new || !message.continues(previous))
        ))
    }
    // From each to the next, on one side and then on the other.
    var right = false
    for at in rows.indices {
        let first = rows[at].heading || rows[at].message.happened
        if first { right.toggle() }
        rows[at].tie = Tie(first: first, right: right, below: Strand.end, ends: true)
        guard at + 1 < rows.count else { break }
        let next = rows[at + 1]
        rows[at].tie.last = next.heading || next.message.happened
        rows[at].tie.below = next.beadAt
        rows[at].tie.next = next.message.outgoing ? .you : .somebody(next.message.senderUsername)
        rows[at].tie.ends = false
    }
    return rows
}

extension ShownMessage {
    /// How far under its upper edge the first thing is that it has on the line. Nothing, in the middle of a few from
    /// the same person: 0.
    fileprivate var beadAt: Double { marked ? Strand.dayAt : beadUnderMark }
    /// The same without the mark of a day.
    var beadUnderMark: Double { heading ? Strand.faceAt : message.happened ? Strand.signAt : 0 }
    /// Where that begins.
    fileprivate var beadBegins: Double {
        beadAt - (marked ? 9 : heading ? Strand.face / 2 : message.happened ? Strand.sign / 2 : 0)
    }

    @MainActor
    func hue(_ mine: Hue) -> Hue { message.outgoing ? mine : Hues.of(message.senderUsername) }
}

extension [ShownMessage] {
    /// The line beside them bends to the same sides as before, whatever came above them.
    fileprivate func bending(like before: [ShownMessage]) -> [ShownMessage] {
        guard let known = before.first(where: \.tie.first), let same = first(where: { $0.id == known.id }),
              same.tie.right != known.tie.right else { return self }
        return map {
            var other = $0
            other.tie.right.toggle()
            return other
        }
    }
}

/// The row a message is in: one of an album, or of several deleted, is shown
/// with the first of them.
func rowShowing(_ id: String, in messages: [Message], newFrom: String?) -> String {
    if let album = albumsOf(messages).first(where: { $0.value.contains { $0.id == id } })?.key { return album }
    let deleted = deletedRuns(messages, newFrom: newFrom)
    guard deleted[id] == 0 else { return id }
    return messages.prefix { $0.id != id }.last { (deleted[$0.id] ?? 0) > 0 }?.id ?? id
}

/// What a chat does for its messages.
@MainActor
final class RowActions {
    var quote: (String) -> Void = { _ in }
    var react: (Message, String?) -> Void = { _, _ in }
    var act: (MessageRow.Action, ShownMessage) -> Void = { _, _ in }
    var save: (Message, String) -> Void = { _, _ in }
    var cancel: () -> Void = {}
}

struct MessageRow: View {
    enum Action { case react, reply, forward, edit, delete, select, save, share, join, callBack, report, resend, discard }

    let client: TetherClient
    let shown: ShownMessage
    let group: Bool
    /// Your newest message: say whether it's been seen.
    let showSeen: Bool
    let canAnswer: Bool
    let highlighted: Bool
    /// Being changed, where it is: its text is a box.
    let editing: Bool
    let actions: RowActions
    @Environment(AppModel.self) private var model
    /// Sending usually takes a moment; only say so when it takes longer.
    @State private var slow = false
    /// Tapped: says when it was sent.
    @State private var timed = false
    /// How far it's been dragged aside, to answer it.
    @State private var pulled: CGFloat = 0
    @Environment(\.mine) private var mine

    private var message: Message { shown.message }
    private var hue: Hue { shown.hue(mine) }
    private var album: [Message]? { shown.album }
    private var deleted: Int { shown.deleted }
    private var heading: Bool { shown.heading }

    private func onAction(_ action: Action) { actions.act(action, shown) }
    private func onReact(_ emoji: String?) { actions.react(message, emoji) }

    private var name: String {
        message.senderUsername.isEmpty ? (message.outgoing ? "You" : "Someone") : message.senderUsername
    }

    var body: some View {
        switch message.body {
        case .notice(let text):
            happened {
                Circle().fill(hue.line).frame(width: 9, height: 9)
            } _: {
                Text(text).font(.look(14.5, like: .subheadline)).foregroundStyle(.dim)
            }
        case .call(let callId, let video, let ended, let text, let missed):
            happened {
                Image(sign: missed ? .phoneMissed : video ? .video : .phone)
                    .across(16)
                    .foregroundStyle(missed ? .bad : ended ? .ink : hue.on)
                    .frame(width: Strand.sign, height: Strand.sign)
                    .background(ended ? .higher : hue.line, in: .circle)
            } _: {
                HStack(spacing: 10) {
                    // Without the time, if there's no room for it.
                    ViewThatFits(in: .horizontal) {
                        called(text, missed: missed, time: true)
                        called(text, missed: missed, time: false)
                    }
                    if !ended, canAnswer {
                        Button(model.calls.active?.callId == callId ? "Return" : "Join") { onAction(.join) }
                            .buttonStyle(.tinted(hue, small: true))
                    } else if missed, canAnswer {
                        Button("Call Back") { onAction(.callBack) }.buttonStyle(.quiet(small: true))
                    }
                }
            }
            .contextMenu { menu }
        default: said
        }
    }

    /// Who called, if that's not plain, what became of it, and when.
    private func called(_ text: String, missed: Bool, time: Bool) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 7) {
            if group, !message.outgoing { Text(name).font(.look(14.5, .semibold, like: .subheadline)).foregroundStyle(hue.line) }
            Text(text).font(.look(14.5, like: .subheadline)).foregroundStyle(missed ? .bad : .dim)
            if time { Text(message.date, style: .time).font(.look(12, like: .caption)).foregroundStyle(.faint) }
        }
        .lineLimit(1)
    }

    /// Something that nobody said, with a sign on the line.
    private func happened(@ViewBuilder _ sign: () -> some View, @ViewBuilder _ words: () -> some View) -> some View {
        HStack(alignment: .top, spacing: 0) {
            sign()
                .accessibilityHidden(true)
                .frame(width: Strand.x * 2, height: Strand.sign)
                .padding(.top, Strand.signAt - 10 - Strand.sign / 2)
            words()
                .frame(minHeight: 40)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.trailing, 14)
        .background(.ground)
        .contentShape(.rect)
        .overlay { strand(from: Strand.signAt - 10, half: happenedHalf) }
        .padding(.top, 10)
    }

    /// Half of how high the sign is.
    private var happenedHalf: Double { if case .notice = message.body { 4.5 } else { Strand.sign / 2 } }

    /// This row's piece of the line, from what it has on it.
    private func strand(from: Double, half: Double) -> some View {
        let next: Hue = switch shown.tie.next {
        case .you: mine
        case .somebody(let name): Hues.of(name)
        }
        return StrandPiece(tie: shown.tie, hue: hue, next: next, from: from, start: half > 0 ? from + half + 1 : from)
    }

    private var said: some View {
        HStack(alignment: .top, spacing: 0) {
            Group {
                if heading {
                    Avatar(name: name, size: Strand.face, picture: model.picture(message.senderUserId)).padding(.top, 3)
                } else {
                    Color.clear.frame(height: 1)
                }
            }
            .frame(width: Strand.words)
            VStack(alignment: .leading, spacing: 2) {
                if heading {
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        Text(name).font(.look(15, .bold, like: .subheadline)).foregroundStyle(hue.line)
                        Text(message.date, style: .time).font(.look(12, like: .caption)).foregroundStyle(.faint)
                    }
                    .lineLimit(1)
                }
                if let quote = message.reply { QuoteView(client: client, quote: quote) { actions.quote(quote.messageId) } }
                content
                if !message.reactions.isEmpty { reactions }
                if !notes.isEmpty {
                    HStack(spacing: 6) {
                        Text(notes)
                            .font(.look(12, like: .caption))
                            .foregroundStyle(message.status == .failed || anyUnsent ? .bad : .faint)
                        if anyUnsent, canAnswer {
                            Button { onAction(.resend) } label: {
                                Text("Try Again").font(.look(13, .semibold, like: .caption)).padding(8).contentShape(.rect)
                            }
                            .buttonStyle(.dims)
                            .foregroundStyle(mine.line)
                        }
                    }
                    .transition(.opacity)
                }
                // Room for their pictures on the line.
                if !seen.isEmpty { Color.clear.frame(height: 18).transition(.opacity) }
            }
            .environment(\.speaker, hue)
            .frame(maxWidth: 680, alignment: .leading)
            .background {
                RoundedRectangle(cornerRadius: 9).fill(hue.middle).padding(.horizontal, -7).padding(.vertical, -3)
                    .opacity(highlighted ? 1 : 0)
            }
            .offset(x: -pulled)
            Spacer(minLength: 0)
        }
        .padding(.trailing, 14)
        .padding(.vertical, 2)
        // Held, it's lifted off the chat: it isn't seen through. Over it the line comes in.
        .background { Color.ground.padding(.top, heading ? 3 : 0) }
        .contentShape(.rect)
        // The first of a run says when already.
        .onTapGesture { if !heading { withAnimation(.snappy(duration: 0.2)) { timed.toggle() } } }
        .contextMenu { menu }
        .modifier(PullToReply(pulled: $pulled, enabled: answerable && !editing) { onAction(.reply) })
        .overlay { strand(from: heading ? Strand.faceAt - 14 : 0, half: heading ? Strand.face / 2 : 0) }
        .overlay(alignment: .topLeading) { if message.reply != nil, !heading { QuoteHook(hue: hue, right: shown.tie.right) } }
        .overlay(alignment: .bottomLeading) { if !seen.isEmpty { seenFaces.transition(.opacity) } }
        .task(id: sending) {
            slow = false
            guard sending, (try? await Task.sleep(for: .seconds(1.5))) != nil else { return }
            withAnimation { slow = true }
        }
        .padding(.top, heading ? 14 : 0)
    }

    @ViewBuilder
    private var content: some View {
        switch message.body {
        case .text(let text, _) where editing:
            EditBox(original: text, onSave: { actions.save(message, $0) }, onCancel: { actions.cancel() })
        case .text(let text, _):
            if text.isFewEmoji { Text(text).font(.system(size: 40)) } else { FormattedText(text) }
            if let link = message.link { LinkCard(client: client, link: link) }
        case .attachment where album != nil:
            AlbumView(client: client, members: album ?? [])
        case .attachment(let attachment):
            if attachment.voice {
                VoiceMessageView(client: client, attachment: attachment)
            } else {
                AttachmentView(client: client, sight: Sight(attachment: attachment, message: message), named: true)
            }
        case .deleted:
            Text(deleted > 1 ? "\(deleted) messages deleted" : "Message deleted").font(.look(16, .leaning)).foregroundStyle(.faint)
        case .notice, .call:
            EmptyView()
        }
    }

    /// Something shown here is on its way.
    private var sending: Bool { (album ?? [message]).contains { $0.status == .sending } }

    /// How far the files are, if they take a while.
    private var progress: String {
        let shown = album ?? [message]
        let gone = shown.map { $0.status == .sending ? Int($0.uploaded ?? 0) : 100 }.reduce(0, +) / shown.count
        return gone > 0 ? "Sending… \(gone)%" : "Sending…"
    }

    /// Something shown here wasn't sent.
    private var anyUnsent: Bool { (album ?? [message]).contains(where: \.unsent) }

    /// Only when there's something to say.
    private var notes: String {
        var notes = timed && !heading ? [message.date.formatted(date: .omitted, time: .shortened)] : []
        if message.edited { notes.append("Edited") }
        switch message.status {
        case .failed: notes.append("Not sent")
        case _ where sending: if slow { notes.append(progress) }
        case _ where anyUnsent: notes.append("Some not sent")
        // Their pictures on the line say who.
        default: if showSeen, shown.latest.seenBy > 0, seen.isEmpty { notes.append("Seen") }
        }
        return notes.joined(separator: " · ")
    }

    /// Who has read your newest message.
    private var seen: [Reader] { showSeen && shown.latest.status == .sent ? shown.latest.readers : [] }

    /// Small, on the line, one half over the next.
    private var seenFaces: some View {
        let most = 8
        return HStack(spacing: -5) {
            ForEach(seen.prefix(most), id: \.userId) { reader in
                Avatar(name: reader.username, size: 16, picture: model.picture(reader.userId))
                    .background { Circle().fill(.ground).padding(-2) }
            }
            if seen.count > most {
                Text("+\(seen.count - most)").font(.look(12, like: .caption)).foregroundStyle(.faint).padding(.leading, 10)
            }
        }
        .padding(.leading, Strand.x - 8)
        .padding(.bottom, 3)
        .allowsHitTesting(false)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Seen by " + seen.map(\.username).joined(separator: ", "))
    }

    private var reactions: some View {
        Wrapped(spacing: 5) {
            ForEach(message.reactions, id: \.emoji) { reaction in
                Button { onReact(reaction.mine ? nil : reaction.emoji) } label: {
                    HStack(spacing: 6) {
                        Text(reaction.emoji).font(.look(14, like: .subheadline))
                        Text("\(reaction.count)")
                            .font(.look(12.5, .semibold, like: .caption))
                            .monospacedDigit()
                            .foregroundStyle(reaction.mine ? mine.count : .dim)
                    }
                    .padding(.leading, 8)
                    .padding(.trailing, 10)
                    .frame(minHeight: 28)
                    .background(reaction.mine ? mine.mine : .up, in: .rect(cornerRadius: 9))
                    .contentShape(Rectangle().inset(by: -4))
                }
                .buttonStyle(.plain)
                .disabled(!canAnswer)
                .accessibilityLabel("\(reaction.emoji) from \(reaction.names.joined(separator: ", "))")
                .accessibilityHint(reaction.mine ? "Takes yours back" : "Reacts the same")
            }
        }
        .padding(.top, 4)
        .padding(.bottom, 3)
    }

    @ViewBuilder
    private var menu: some View {
        Section([message.date.moment, seenNote].compactMap { $0 }.joined(separator: " · ")) {
            if anyUnsent {
                if canAnswer { Button("Try Again", sign: .rotateCw) { onAction(.resend) } }
                Button("Delete", sign: .trash2, role: .destructive) { onAction(.discard) }
            }
            switch message.body {
            case .text(let text, _):
                answers
                Button("Copy Text", sign: .copy) { UIPasteboard.general.string = text }
                CopyLinks(text: text)
                Button("Select Text", sign: .textSelect) { onAction(.select) }
            case .attachment(let attachment):
                answers
                // What a picture or file has written with it can be copied too.
                if !captions.isEmpty { Button("Copy Text", sign: .copy) { UIPasteboard.general.string = captions } }
                if !attachment.voice {
                    if attachments.allSatisfy(\.viewable) {
                        Button(attachments.count > 1 ? "Save All \(attachments.count)" : "Save", sign: .download) { onAction(.save) }
                    }
                    Button("Share…", sign: .share) { onAction(.share) }
                }
            default:
                EmptyView()
            }
            if message.outgoing { changes }
            if !message.outgoing { Button("Report…", sign: .messageSquareWarning) { onAction(.report) } }
        }
        // With one person, whose it is shows already.
        if group, !message.reactions.isEmpty {
            Section {
                ForEach(message.reactions, id: \.emoji) { Text("\($0.emoji)  \($0.names.joined(separator: ", "))") }
            }
        }
    }

    private var attachments: [Attachment] {
        (album ?? [message]).compactMap { if case .attachment(let attachment) = $0.body { attachment } else { nil } }
    }

    private var captions: String { attachments.compactMap(\.caption).joined(separator: "\n") }

    /// Of your own: whether, and in a group by whom, it's been seen.
    private var seenNote: String? {
        guard message.outgoing, message.status == .sent, answerable else { return nil }
        if shown.latest.seenBy == 0 { return "Sent" }
        return group ? "Seen by " + shown.latest.readers.map(\.username).joined(separator: ", ") : "Seen"
    }

    @ViewBuilder
    private var changes: some View {
        switch message.body {
        case .text, .attachment:
            if canAnswer, message.status != .failed {
                if message.editable { Button("Edit", sign: .pencil) { onAction(.edit) } }
                Button("Delete", sign: .trash2, role: .destructive) { onAction(.delete) }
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
                // An iPad's menu is narrower: a sixth would be cut in half.
                ForEach(commonReactions.prefix(UIDevice.current.userInterfaceIdiom == .pad ? 5 : 6), id: \.self) { emoji in
                    // Choosing your current reaction again takes it back.
                    Button { onReact(emoji == mine ? nil : emoji) } label: {
                        Label { Text(emoji) } icon: { reactionPictures[emoji]?.renderingMode(.original) }
                    }
                }
            }
            .controlGroupStyle(.palette)
            // A row like this otherwise leaves the menu open.
            .menuActionDismissBehavior(.enabled)
            Button("More Reactions…", sign: .smilePlus) { onAction(.react) }
            Button("Reply", sign: .reply) { onAction(.reply) }
            if attachments.allSatisfy({ !$0.voice }) {
                Button("Forward…", sign: .forward) { onAction(.forward) }
            }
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

/// One after another, going on in another row where there's no more room.
private struct Wrapped: Layout {
    let spacing: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        places(subviews, in: proposal.width ?? .infinity).size
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        for (view, place) in zip(subviews, places(subviews, in: bounds.width).points) {
            view.place(at: CGPoint(x: bounds.minX + place.x, y: bounds.minY + place.y), proposal: .unspecified)
        }
    }

    private func places(_ views: Subviews, in width: CGFloat) -> (points: [CGPoint], size: CGSize) {
        var points: [CGPoint] = [], size = CGSize.zero, next = CGPoint.zero, row: CGFloat = 0
        for view in views {
            let each = view.sizeThatFits(.unspecified)
            // Half a point for rounding: the width given back is what's asked for.
            if next.x > 0, next.x + each.width > width + 0.5 { next = CGPoint(x: 0, y: next.y + row + spacing); row = 0 }
            points.append(next)
            row = max(row, each.height)
            size = CGSize(width: max(size.width, next.x + each.width), height: next.y + row)
            next.x += each.width + spacing
        }
        return (points, size)
    }
}

/// Dragging a message to the left answers it. (To the right goes back to
/// the list, from anywhere on the screen on newer iPhones.)
private struct PullToReply: ViewModifier {
    @Binding var pulled: CGFloat
    let enabled: Bool
    let onReply: () -> Void
    @Environment(\.mine) private var mine
    /// Far enough to answer once let go.
    private static let far: CGFloat = 56

    func body(content: Content) -> some View {
        if #available(iOS 18, *) {
            content
                .overlay(alignment: .trailing) {
                    if pulled > 0 {
                        Image(sign: .reply)
                            .across(21)
                            .foregroundStyle(pulled >= Self.far ? mine.on : .dim)
                            .frame(width: 38, height: 38)
                            .background(pulled >= Self.far ? mine.line : .higher, in: .circle)
                            .scaleEffect(min(1, pulled / Self.far))
                            .opacity(min(1, pulled / Self.far))
                            .padding(.trailing, 10)
                            .allowsHitTesting(false)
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
    let client: TetherClient
    let quote: Quote
    let onTap: () -> Void
    @Environment(AppModel.self) private var model
    @Environment(\.mine) private var mine

    var body: some View {
        // The core says "You" for your own.
        let you = quote.senderUsername == "You"
        let name = you ? client.account().username : quote.senderUsername
        let known = !quote.senderUsername.isEmpty
        Button(action: onTap) {
            HStack(spacing: 6) {
                if known {
                    Avatar(name: name, size: 17, picture: model.picture(named: name))
                    Text(quote.senderUsername)
                        .font(.look(14, .semibold, like: .subheadline))
                        .foregroundStyle(you ? mine.line : Hues.of(name).line)
                        .layoutPriority(1)
                }
                if let picture = quote.picture {
                    SmallPicture(client: client, attachment: picture).frame(width: 22).accessibilityHidden(true)
                }
                Text(about: quote.preview).font(.look(14, like: .subheadline)).foregroundStyle(.dim)
            }
            .lineLimit(1)
            .frame(minHeight: 22)
            .contentShape(Rectangle().inset(by: -4))
        }
        .buttonStyle(.dims)
        .accessibilityHint("Shows the message")
    }
}

/// From the line to what a message answers, where there's no picture beside it.
private struct QuoteHook: View {
    let hue: Hue
    /// The side the line is on here.
    let right: Bool

    var body: some View {
        Path { path in
            let x = Strand.x + (right ? Strand.aside : -Strand.aside)
            path.move(to: CGPoint(x: x, y: -5))
            path.addLine(to: CGPoint(x: x, y: 2))
            path.addQuadCurve(to: CGPoint(x: x + 11, y: 13), control: CGPoint(x: x, y: 13))
            path.addLine(to: CGPoint(x: Strand.words - 6, y: 13))
        }
        .stroke(hue.line, style: StrokeStyle(lineWidth: 2.2, lineCap: .round))
        .opacity(0.85)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}

/// Under the newest message: the line goes on to where you write. Whoever is writing just now is on it.
private struct ChatEnd: View {
    let typing: [String]
    /// There are messages, so there's a line.
    let line: Bool
    @Environment(AppModel.self) private var model
    @Environment(\.mine) private var mine

    var body: some View {
        Color.clear
            .frame(height: Strand.end)
            .overlay(alignment: .topLeading) { if line { StrandBeyond(hue: mine).offset(y: Strand.end) } }
            .overlay(alignment: .leading) {
                if let first = typing.first {
                    HStack(spacing: 0) {
                        Avatar(name: first, size: 20, picture: model.picture(named: first))
                            .background { Circle().fill(.ground).padding(-2) }
                            .frame(width: Strand.words)
                        Text(typing.count > 1 ? "\(typing.joined(separator: " and ")) are typing" : "\(first) is typing")
                            .font(.look(13, like: .footnote))
                            .foregroundStyle(.dim)
                            .lineLimit(1)
                    }
                    .transition(.opacity)
                    // Under the name it says so too.
                    .accessibilityHidden(true)
                }
            }
            .animation(.easeOut(duration: 0.2), value: typing)
    }
}

/// For the links in a message: holding one opens the message's menu.
private struct CopyLinks: View {
    let text: String

    var body: some View {
        // Copying all of it does the same when it's nothing but a link.
        let whole = text.trimmingCharacters(in: .whitespacesAndNewlines)
        let found = links.filter { $0 != whole }
        if found.count == 1 {
            Button("Copy Link", sign: .link) { UIPasteboard.general.string = found[0] }
        } else if found.count > 1 {
            Menu("Copy Link", sign: .link) {
                ForEach(found, id: \.self) { link in Button(link) { UIPasteboard.general.string = link } }
            }
        }
    }

    private var links: [String] {
        var found: [String] = []
        for block in formatText(text: text, people: []) {
            var spans: [TextSpan] = []
            switch block {
            case .paragraph(let words), .quote(let words): spans = words
            case .item(_, _, let words): spans = words
            case .code: break
            }
            for link in spans.compactMap(\.link) where !found.contains(link) { found.append(link) }
        }
        return found
    }
}

private struct SelectTextView: View {
    let text: String

    var body: some View {
        Page("Select Text") { SelectableText(text: text).ignoresSafeArea(edges: .bottom) }.window(.window, [.medium, .large])
    }
}

/// A text view selects word by word; SwiftUI's Text only copies it all. It
/// starts with everything selected.
private struct SelectableText: UIViewRepresentable {
    let text: String

    func makeUIView(context: Context) -> UITextView {
        let view = UITextView()
        view.isEditable = false
        view.backgroundColor = .clear
        view.textColor = Tone.ink.ui
        view.font = .look(16)
        view.adjustsFontForContentSizeCategory = true
        view.textContainerInset = UIEdgeInsets(top: 8, left: 13, bottom: 24, right: 13)
        view.text = text
        view.accessibilityIdentifier = "select text"
        Task {
            // Once it's on the screen.
            try? await Task.sleep(for: .milliseconds(400))
            view.becomeFirstResponder()
            view.selectAll(nil)
        }
        return view
    }

    func updateUIView(_ view: UITextView, context: Context) {}
}

/// Where the message box was, in a group you're out of.
private struct LeftBar: View {
    let client: TetherClient
    let conversation: Conversation
    let onDeleted: () -> Void
    @State private var deleting = false

    var body: some View {
        VStack(spacing: 12) {
            Text("You're no longer in this group.").font(.look(15, like: .subheadline)).foregroundStyle(.dim)
            Button("Delete Chat", role: .destructive) { deleting = true }
                .buttonStyle(.quiet())
                .deletingChat(conversation, $deleting) {
                    try? client.forget(conversationId: conversation.id)
                    onDeleted()
                }
        }
        .padding()
        .frame(maxWidth: .infinity)
    }
}

extension View {
    /// Asks before a group you're out of goes from the list.
    func deletingChat(_ chat: Conversation, _ shown: Binding<Bool>, delete: @escaping () -> Void) -> some View {
        confirmationDialog("Delete \(chat.title)?", isPresented: shown, titleVisibility: .visible) {
            Button("Delete Chat", role: .destructive, action: delete)
        } message: {
            Text("It goes from your list, with all its messages on this \(UIDevice.current.model). The others keep theirs.")
        }
    }
}

/// Someone new: let them in or not.
private struct RequestBar: View {
    let client: TetherClient
    let conversation: Conversation
    let onAccepted: () async -> Void
    let onDeclined: () -> Void
    let onReport: () -> Void
    @Environment(AppModel.self) private var model
    @State private var error: String?
    @State private var busy = false

    private var group: Bool { conversation.kind == .group }

    var body: some View {
        VStack(spacing: 6) {
            Ringed(name: conversation.title, size: 66, picture: model.picture(conversation.pictureId), thick: 3).padding(.bottom, 6)
            Text(group ? "You were added to \(conversation.title)" : "\(conversation.title) wants to message you")
                .font(.look(18, .title, like: .headline))
            Text(group
                ? "With \(conversation.members.map(\.username).joined(separator: ", ")). You can write here once you accept."
                : "You can write to each other once you accept. If you block them, they aren't told.")
                .font(.look(15, like: .subheadline))
                .foregroundStyle(.dim)
            ErrorText(error)
            HStack(spacing: 10) {
                Button(group ? "Leave" : "Block", role: .destructive) { decline() }.buttonStyle(.quiet(wide: true))
                Button("Accept") {
                    do { try client.acceptRequest(conversationId: conversation.id) } catch { self.error = error.text }
                    Task { await onAccepted() }
                }
                .buttonStyle(.tinted(Hues.of(conversation.title), wide: true))
            }
            .frame(maxWidth: 420)
            .padding(.top, 12)
            if !group {
                Button("Report…", action: onReport)
                    .font(.look(14, .semibold, like: .subheadline))
                    .foregroundStyle(.dim)
                    .buttonStyle(.dims)
                    .padding(8)
            }
        }
        .multilineTextAlignment(.center)
        .disabled(busy)
        .padding()
        .frame(maxWidth: .infinity)
    }

    private func decline() {
        busy = true
        error = nil
        Task {
            do {
                // Being added to a group says nothing about everyone in it.
                if group {
                    try await client.leave(conversationId: conversation.id)
                    try client.forget(conversationId: conversation.id)
                } else {
                    for person in conversation.members { try await client.block(userId: person.userId) }
                }
                onDeclined()
            } catch {
                self.error = error.text
            }
            busy = false
        }
    }
}

private struct Composer: View {
    let client: TetherClient
    let id: String
    /// Who it goes to.
    let to: String?
    /// Who can be mentioned.
    let people: [Person]
    /// There's something in the chat already: then the line comes down to you.
    let begun: Bool
    @Binding var replyingTo: Message?
    @Binding var error: String?
    /// Up on a keyboard, in an empty box: change your last message.
    let onEditLast: () -> Void
    @Environment(AppModel.self) private var model
    @Environment(\.mine) private var mine
    @State private var draft = Writing()
    /// What the draft from last time answers, until that's been looked up.
    @State private var answered: String?
    @State private var recorder: VoiceRecorder?
    /// Recording for as long as the microphone is held, and how far the
    /// finger has gone towards throwing it away.
    @State private var holding = false
    @State private var slid = 0.0
    @State private var takingPhoto = false
    @State private var choosingPhoto = false
    @State private var choosingFile = false
    @State private var photos: [PhotosPickerItem] = []
    /// Picked to send: shown above the box until sent, with what's written
    /// there as their caption.
    private var picks: Picks { model.picks(id) }
    /// Shown big, from the row of picked ones.
    @State private var looking: Picks.Ready?

    var body: some View {
        let account = client.account()
        VStack(alignment: .leading, spacing: 6) {
            Group {
                if let message = replyingTo { answering(message) }
                if let error = picks.error ?? error { ErrorText(error).font(.look(13, like: .caption)) }
                if recorder == nil, picks.any { pickedRow }
                if recorder == nil, !meant.isEmpty { mentions }
            }
            .padding(.leading, Strand.words)
            HStack(alignment: .bottom, spacing: 0) {
                // You, at the end of the line.
                Avatar(name: account.username, size: Self.you, picture: model.picture(account.userId))
                    .padding(.bottom, 5)
                    .frame(width: Self.box, alignment: .leading)
                    .padding(.leading, Strand.x - Self.you / 2)
                entry
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.trailing, 10)
        .padding(.top, 4)
        .padding(.bottom, 8)
        .background(alignment: .topLeading) {
            if begun {
                Rectangle().fill(mine.line)
                    .frame(width: Strand.thick)
                    .padding(.leading, Strand.x - Strand.thick / 2)
                    .padding(.bottom, 13 + Self.you / 2)
            }
        }
        .onChange(of: replyingTo?.id) {
            keepDraft()
            if replyingTo != nil, answered == nil { draft.focus() }
        }
        // What you were writing is still there when you come back.
        .onAppear {
            guard draft.empty else { return }
            if !Drafts[id].isEmpty { draft.put(Drafts[id]) }
            if replyingTo == nil { answered = Drafts.answered(in: id) }
        }
        .task(id: answered) { await findAnswered() }
        .onDisappear {
            recorder?.cancel()
            keepDraft()
            Drafts.save()
            if !draft.empty { Task { try? await client.setTyping(conversationId: id, typing: false) } }
        }
        .fullScreenCover(isPresented: $takingPhoto) {
            CameraView { photo in picks.add(made: [{ try Outgoing(photo: photo) }]) } onVideo: { picks.add(taken: $0) }
                .ignoresSafeArea()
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
            picks.add(photos: photos)
            photos = []
        }
        .fileImporter(isPresented: $choosingFile, allowedContentTypes: [.item], allowsMultipleSelection: true) { result in
            switch result {
            case .success(let urls): picks.add(files: urls)
            case .failure(let failure): error = failure.localizedDescription
            }
        }
    }

    /// How large your picture is beside the box, and where the box begins.
    private static let you = 38.0
    private static let box = 53.0 - Strand.x + you / 2

    private func answering(_ message: Message) -> some View {
        let hue = message.outgoing ? mine : Hues.of(message.senderUsername)
        return HStack(spacing: 8) {
            Image(sign: .reply).across(16).foregroundStyle(hue.line).accessibilityHidden(true)
            HStack(spacing: 6) {
                Text(message.outgoing ? "You" : message.senderUsername)
                    .font(.look(13.5, .semibold, like: .footnote))
                    .foregroundStyle(hue.line)
                    .layoutPriority(1)
                if case .attachment(let file) = message.body, file.mime.hasPrefix("image/") {
                    SmallPicture(client: client, attachment: file).frame(width: 24).accessibilityHidden(true)
                }
                Text(about: message.preview).font(.look(13.5, like: .footnote)).foregroundStyle(.dim)
            }
            .lineLimit(1)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("Replying to \(message.outgoing ? "yourself" : message.senderUsername): \(message.preview)")
            Spacer(minLength: 0)
            SignButton("Cancel Reply", .x, across: 18, room: 36) { replyingTo = nil }.foregroundStyle(.dim)
        }
        .frame(minHeight: 36)
    }

    /// Who the @name being typed could be.
    private var meant: [Person] {
        guard let start = draft.mention else { return [] }
        return Array(people.filter { $0.username.hasPrefix(start) && $0.username != start }.prefix(5))
    }

    private var mentions: some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(meant, id: \.userId) { person in
                Button { draft.finishMention(person.username) } label: {
                    HStack(spacing: 10) {
                        Avatar(name: person.username, size: 28, picture: model.picture(person.userId))
                        Text(person.username).font(.look(15.5, .semibold)).foregroundStyle(Hues.of(person.username).line)
                        Spacer(minLength: 0)
                    }
                    .padding(.horizontal, 10)
                    .frame(minHeight: 44)
                    .contentShape(.rect)
                }
                .buttonStyle(.dims)
                .accessibilityLabel("Mention \(person.username)")
            }
        }
        .background(.higher, in: .rect(cornerRadius: 14))
        .transition(.opacity)
    }

    private var entry: some View {
        HStack(alignment: .bottom, spacing: 0) {
            HStack(alignment: .bottom, spacing: 0) {
                Menu {
                    if CameraView.available { Button("Take Photo or Video", sign: .camera) { takingPhoto = true } }
                    Button("Photo or Video", sign: .image) { choosingPhoto = true }
                    Button("File", sign: .folder) { choosingFile = true }
                } label: {
                    Image(sign: .plus).across(22).foregroundStyle(.dim).frame(width: 40, height: 38).contentShape(.rect)
                }
                .accessibilityLabel("Send a File")
                box
                if CameraView.available, draft.empty {
                    SignButton("Take Photo or Video", .camera, across: 21, room: 38) { takingPhoto = true }.foregroundStyle(.dim)
                }
            }
            // Under the recording rather than gone, or the keyboard would go
            // and the microphone move away from the finger.
            .opacity(recorder == nil ? 1 : 0)
            .allowsHitTesting(recorder == nil)
            .accessibilityHidden(recorder != nil)
            .overlay { if let recorder { recording(recorder) } }
            if holding || recorder == nil && draft.blank && !picks.any {
                RecordButton(holding: $holding, slid: $slid, onStart: record) {
                    if let recorder { sendRecording(recorder) }
                } onThrowAway: {
                    throwAway()
                }
            } else {
                Button {
                    if let recorder { sendRecording(recorder) } else { sendText() }
                } label: {
                    Image(sign: .arrowUp)
                        .across(21, .medium)
                        .foregroundStyle(mine.on)
                        .frame(width: 38, height: 38)
                        .background(mine.line, in: .rect(cornerRadius: 10))
                        .contentShape(Rectangle().inset(by: -5))
                }
                .buttonStyle(.dims)
                .accessibilityLabel("Send")
                // Once everything that's meant to go is ready.
                .disabled(recorder == nil && !picks.preparing.isEmpty)
            }
        }
        .padding(5)
        .background(.up, in: .rect(cornerRadius: 14))
        .overlay { RoundedRectangle(cornerRadius: 14).strokeBorder(.highest, lineWidth: draft.writing ? 1.5 : 0) }
        // It starts, and it's sent, locked or thrown away.
        .sensoryFeedback(.impact(weight: .medium), trigger: holding)
        .padding(.trailing, corner)
    }

    /// An iPad's window is made smaller by its bottom right corner, which takes
    /// the finger off a microphone that's there (also in a window as big as
    /// the screen, where `containerCornerOffset` changes nothing).
    private var corner: CGFloat {
        if #available(iOS 26, *), UIDevice.current.userInterfaceIdiom == .pad { 48 } else { 0 }
    }

    private var box: some View {
        MessageField(draft: draft, onEdit: edited, onUp: onEditLast, onReturn: returned, onEscape: callOff) { picks.add(made: $0) }
            .overlay(alignment: .leading) {
                if draft.empty {
                    Text(to.map { "Message \($0)" } ?? "Message")
                        .font(.look(16))
                        .foregroundStyle(.dim)
                        .lineLimit(1)
                        .padding(.horizontal, 4)
                        .allowsHitTesting(false)
                        .accessibilityHidden(true)
                }
            }
            .frame(minHeight: 38)
    }

    /// What's picked to send: tap one to see it, or take it out.
    private var pickedRow: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                ForEach(picks.ready) { item in
                    Button { looking = item } label: { thumbnail(item) }
                        .buttonStyle(.plain)
                        .accessibilityLabel(item.file.name)
                        .accessibilityIdentifier("picked")
                        .overlay(alignment: .topTrailing) { takeOut("Remove \(item.file.name)") { picks.remove(item) } }
                }
                ForEach(picks.preparing) { item in
                    Group { if item.part > 0 { ProgressView(value: item.part).padding(10) } else { ProgressView() } }
                        .frame(width: 72, height: 72)
                        .background(.up, in: .rect(cornerRadius: 11))
                        .accessibilityLabel("Getting it ready")
                        .overlay(alignment: .topTrailing) { takeOut("Stop") { picks.stop(item) } }
                }
            }
            .padding(.vertical, 2)
        }
    }

    private func takeOut(_ label: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(sign: .x)
                .across(15, .semibold)
                .foregroundStyle(.white)
                .frame(width: 22, height: 22)
                .background(.black.opacity(0.65), in: .circle)
                .contentShape(Rectangle().inset(by: -7))
        }
        .buttonStyle(.dims)
        .accessibilityLabel(label)
        .padding(4)
    }

    private func thumbnail(_ item: Picks.Ready) -> some View {
        Group {
            if let preview = item.preview {
                Image(uiImage: preview).resizable().scaledToFill()
                    .overlay {
                        if item.file.mime.hasPrefix("video/") {
                            Image(sign: .play).across(24).foregroundStyle(.white).shadow(radius: 2)
                        }
                    }
            } else {
                VStack(spacing: 3) {
                    Image(sign: .fileText).across(20).foregroundStyle(mine.line)
                    Text(item.file.name).font(.fixed(11)).foregroundStyle(.dim).lineLimit(2).multilineTextAlignment(.center)
                }
                .padding(4)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(.up)
            }
        }
        .frame(width: 72, height: 72)
        .clipShape(.rect(cornerRadius: 11))
    }

    private func recording(_ recorder: VoiceRecorder) -> some View {
        HStack(spacing: 10) {
            if holding {
                RecordingDot().frame(width: 40)
            } else {
                SignButton("Throw Away the Recording", .trash2, across: 20, room: 40, action: throwAway).foregroundStyle(.bad)
            }
            TimelineView(.periodic(from: recorder.startedAt, by: 0.5)) { context in
                let time = clock(max(0, context.date.timeIntervalSince(recorder.startedAt)))
                Text(time)
                    .font(.look(14, like: .subheadline))
                    .monospacedDigit()
                    .foregroundStyle(.dim)
                    .accessibilityLabel("Recording \(time)")
            }
            if holding {
                HStack(spacing: 4) {
                    Image(sign: .chevronLeft).across(16)
                    Text("Slide to Cancel").font(.look(14, like: .subheadline))
                }
                .foregroundStyle(.dim)
                .lineLimit(1)
                .frame(maxWidth: .infinity)
                .offset(x: CGFloat(-60 * slid))
                .opacity(1 - slid)
                .padding(.trailing, 20)
            } else {
                Levels(recorder: recorder)
            }
        }
    }

    private func edited() {
        if !draft.empty { (error, picks.error) = (nil, nil) }
        keepDraft()
        let typing = !draft.empty
        Task { try? await client.setTyping(conversationId: id, typing: typing) }
    }

    private func keepDraft() { Drafts.keep(draft.text, answering: replyingTo?.id ?? answered, in: id) }

    private func findAnswered() async {
        guard let message = answered else { return }
        let (client, id) = (client, id)
        let found = try? await offMain { try client.message(conversationId: id, messageId: message) }
        if replyingTo == nil, let found, found.body != .deleted { replyingTo = found }
        // Once the change above has been seen: only choosing Reply brings up the keyboard.
        try? await Task.sleep(for: .milliseconds(50))
        answered = nil
        keepDraft()
    }

    /// What Escape is for just now.
    private var callOff: (() -> Void)? {
        if recorder != nil { return throwAway }
        if replyingTo != nil { return { replyingTo = nil } }
        return nil
    }

    /// On a keyboard: takes the name it suggests, or sends.
    private func returned() {
        if let recorder { return sendRecording(recorder) }
        if let person = meant.first { return draft.finishMention(person.username) }
        if !draft.blank || !picks.ready.isEmpty, picks.preparing.isEmpty { sendText() }
    }

    private func sendText() {
        let text = draft.take().trimmingCharacters(in: .whitespacesAndNewlines)
        defer {
            keepDraft()
            Drafts.save()
        }
        if !picks.ready.isEmpty {
            // What's written goes with them, as their caption.
            let files = picks.take()
            return send(files, caption: text, answering: answeredNow())
        }
        guard !text.isEmpty else { return }
        let reply = answeredNow()
        Task {
            do { _ = try await client.sendReply(conversationId: id, text: text, replyTo: reply) } catch {
                // It's in the chat as "Not sent", to try again there.
                self.error = error.text
            }
        }
    }

    /// The message that what's being sent answers; the next one doesn't.
    private func answeredNow() -> String? {
        defer { replyingTo = nil }
        return replyingTo?.id
    }

    /// Send files in the order they were picked, shown together; the caption
    /// goes with the last, right under them all.
    private func send(_ files: [Outgoing], caption: String, answering reply: String?) {
        Task {
            do {
                try await client.sendFiles(
                    conversationId: id,
                    files: files.map(\.toSend),
                    caption: caption.isEmpty ? nil : caption,
                    replyTo: reply
                )
            } catch {
                self.error = error.text
            }
        }
    }

    /// False if it doesn't record.
    private func record() async -> Bool {
        guard recorder == nil else { return false }
        guard model.calls.active == nil else {
            error = "You can record once your call is over."
            return false
        }
        error = nil
        // Asked only if it must be: nothing comes between a finger and the recording it holds.
        if AVAudioApplication.shared.recordPermission != .granted {
            guard await AVAudioApplication.requestRecordPermission() else {
                error = "Tether needs the microphone to record. You can allow it in Settings."
                return false
            }
        }
        do { recorder = try VoiceRecorder() } catch { self.error = "Couldn't record: \(error.text)" }
        return recorder != nil
    }

    private func throwAway() {
        recorder?.cancel()
        recorder = nil
    }

    private func sendRecording(_ recorder: VoiceRecorder) {
        self.recorder = nil
        Task {
            do {
                guard let (sound, length) = try recorder.finish() else {
                    error = "Too short to send."
                    return
                }
                let reply = answeredNow()
                keepDraft()
                _ = try await client.sendVoice(conversationId: id, bytes: sound, mime: "audio/ogg", durationMs: length, replyTo: reply)
            } catch {
                self.error = error.text
            }
        }
    }
}

/// One picked thing, big, before it's sent.
private struct PickedView: View {
    let item: Picks.Ready
    let onDone: () -> Void
    /// A video plays, as it will once sent.
    @State private var player: AVPlayer?

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Text(item.file.name).lineLimit(1)
                Spacer()
                Button("Done", action: onDone).buttonStyle(.quiet(small: true))
            }
            .font(.look(16, .semibold))
            .padding()
            Group {
                if let player {
                    VideoPlayer(player: player)
                } else if let preview = item.preview {
                    Image(uiImage: preview)
                        .resizable()
                        .scaledToFit()
                        .overlay {
                            if item.file.mime.hasPrefix("video/") {
                                PlaySign()
                            }
                        }
                        .accessibilityLabel(item.file.name)
                } else {
                    Label(item.file.name, sign: .fileText).padding()
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .background(.black)
        .onAppear {
            guard item.file.mime.hasPrefix("video/"), player == nil else { return }
            let player = AVPlayer(url: item.file.url)
            self.player = player
            VoicePlayer.stopCurrent()
            VoicePlayer.useSpeaker()
            player.play()
        }
        .onDisappear {
            guard let player else { return }
            player.pause()
            self.player = nil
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
                .lineSpacing(3.5)
                .padding(.vertical, 9)
                .modifier(Field(ground: .up, focused: focused))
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
            HStack(spacing: 8) {
                Button("Cancel", action: onCancel).buttonStyle(.quiet(small: true))
                Button("Save") { onSave(text) }.buttonStyle(.tinted(small: true))
            }
        }
        .padding(.vertical, 4)
        .onAppear {
            text = original
            focused = true
        }
    }
}
