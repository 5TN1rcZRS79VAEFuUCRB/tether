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
    @Environment(\.still) private var still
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
    /// Where something was being written when that began.
    @State private var wrote: GrowingTextView?
    /// What's written in its box.
    @State private var changed: Writing?
    /// What it's to say. Its box goes once it does: before, its old words would come up for a moment.
    @State private var saving: (id: String, text: String)?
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
    /// When somebody came here, or came back, until something unread has been found.
    @State private var cameBack: Date? = .now
    /// Where the chat opens: at the row with that line, say.
    @State private var opensAt: Scrolling.Spot = .end
    /// How many messages to show: more load as you scroll up to the oldest.
    @State private var limit = Opening.few
    /// How many were asked for when those that are here came.
    @State private var asked = Opening.few
    @State private var place = ListPlace()
    /// Your own that have only just been sent: it takes a moment until they're among those that are loaded.
    @State private var coming: [Message] = []
    /// Those whose words are still on their way there from where you've written them.
    @State private var flying: Set<String> = []
    /// The one that came last, while this was open.
    @State private var fresh: Fresh?
    private static let page: UInt32 = 300

    /// `opening`: what it opens with, unless that took too long to read.
    init(
        client: TetherClient, id: String, goTo: Binding<String?>, beside: Bool, opening: Opening?, onClose: @escaping () -> Void
    ) {
        (self.client, self.id, self.beside, self.onClose) = (client, id, beside, onClose)
        _goTo = goTo
        guard let opening else { return }
        _conversation = State(initialValue: opening.conversation)
        _messages = State(initialValue: opening.messages)
        _rows = State(initialValue: opening.rows)
        _newFrom = State(initialValue: opening.newFrom)
        _opensAt = State(initialValue: opening.opensAt)
        _limit = State(initialValue: opening.asked)
        _asked = State(initialValue: opening.asked)
    }

    var body: some View {
        let _ = prepare()
        whole
            // In another time zone, other messages are the first of their day.
            .onChange(of: Today.shared.began) { refresh() }
            .task(id: goTo) {
                guard let wanted = goTo else { return }
                await show(wanted)
                // Also when the chat was left before it got there: the next one isn't to look for it.
                if goTo == wanted { goTo = nil }
            }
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
                Viewer(client: client, sights: sights(in: messages), start: sight, onForward: { forwarding = Forwarded(ids: [$0.id]) }) {
                    withTransaction(.still) { viewing = nil }
                }
            }
            .sheet(item: $forwarding) { ForwardView(client: client, from: id, messages: $0.ids) { said = $0 } }
            .sheet(item: $reporting) { subject in
                ReportView(client: client, subject: subject) {
                    if conversation?.kind == .dm { onClose() }
                }
            }
            .task {
                await reload()
                // The rest once the page has come in, so that nothing gets in its way.
                guard (try? await Task.sleep(for: .milliseconds(700))) != nil else { return }
                if limit < Self.page {
                    limit = Self.page
                    refresh()
                }
                // Pictures and videos further up are here before you scroll to them.
                try? await client.fetchMedia(conversationId: id)
            }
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
            // It became part of another with the same person.
            .onChange(of: id) {
                model.notifications.clear(id)
                VoicePlayer.shared.following = (id, nextVoice)
                refresh()
            }
            .onChange(of: model.reading) {
                guard model.reading else { return }
                // Here again, from another app or from a call over it.
                model.notifications.clear(id)
                cameBack = .now
                refresh()
            }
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

    /// The page, without what comes over it.
    private var whole: some View {
        VStack(spacing: 0) {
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
            // What's said for a moment comes out from under it.
            .zIndex(1)
            list
                .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { place.willBe($0) }
                .overlay(alignment: .bottomTrailing) { DownButton(messages: messages, place: place, changing: editing != nil) }
                .overlay { if messages.isEmpty, conversation?.state == .active { hello } }
                .saying($said)
            // Down to the end of the screen, under the keyboard too.
            bottomBar.background { Color.ground.ignoresSafeArea() }
        }
        .overlay { HopsAir(hops: place.hops).allowsHitTesting(false).accessibilityHidden(true) }
        .background { Color.ground.ignoresSafeArea() }
        .opening(opened)
    }

    /// The messages. What there is to see in them is read here, and handed to those rows it's for.
    private var list: some View {
        let (rows, lit, changing, flying, fresh, typing, mine) = (rows, highlighted, editing?.id, flying, fresh, typing, mine)
        let (group, canAnswer) = (conversation?.kind == .group, conversation?.state == .active)
        let people = people
        let newestMine = messages.last { $0.outgoing }?.id
        let more = messages.count - coming.count >= Int(asked)
        func part(_ what: Part.What) -> Part { Part(what: what, group: group, canAnswer: canAnswer, people: people, mine: mine) }
        return MessageList(
            place: place, ids: rows.map(\.id), opensAt: opensAt, mine: messages.last?.outgoing == true, kept: changing,
            older: more ? loadOlder : nil,
            input: { spot in
                switch spot {
                case .top: return part(.top(more: more))
                case .end: return part(.end(typing: rows.isEmpty ? [] : typing, line: !rows.isEmpty, taken: fresh?.typed != nil))
                case .row(let number):
                    let shown = rows[number]
                    return part(.message(
                        shown, oldest: number == 0, showSeen: shown.latest.id == newestMine,
                        highlighted: shown.id == lit, editing: shown.id == changing, flying: flying.contains(shown.id),
                        fresh: shown.id == fresh?.id ? fresh : nil
                    ))
                }
            },
            row: drawn
        )
    }

    /// Everything that can be another in a part of the list.
    private struct Part: Equatable {
        enum What: Equatable {
            /// Over the oldest message that's here.
            case top(more: Bool)
            case message(ShownMessage, oldest: Bool, showSeen: Bool, highlighted: Bool, editing: Bool, flying: Bool, fresh: Fresh?)
            /// Under the newest one.
            case end(typing: [String], line: Bool, taken: Bool)
        }

        let what: What
        let group: Bool
        let canAnswer: Bool
        let people: [String]
        let mine: Hue
    }

    /// Made once for each of them, so nothing that can change is asked for here but by what's handed in.
    private func drawn(_ part: Part) -> some View {
        Group {
            switch part.what {
            case .top(let more):
                VStack(spacing: 0) { if more { ProgressView().frame(maxWidth: .infinity).padding(8) } }.padding(.top, 12)
            case .message(let shown, let oldest, let showSeen, let highlighted, let editing, let flying, let fresh):
                VStack(alignment: .leading, spacing: 0) {
                    if shown.marked {
                        ChatDivider(day: shown.day, new: shown.new, hue: shown.hue(part.mine), below: shown.beadUnderMark)
                    }
                    MessageRow(
                        client: client, shown: shown, group: part.group, showSeen: showSeen, canAnswer: part.canAnswer,
                        highlighted: highlighted, editing: editing, flies: flying ? place.hops : nil, fresh: fresh, actions: actions
                    )
                }
                .overlay(alignment: .topLeading) {
                    if oldest { StrandBeyond(hue: shown.hue(part.mine)).offset(y: shown.beadBegins - StrandBeyond.long) }
                }
            case .end(let typing, let line, let taken): ChatEnd(typing: typing, line: line, taken: taken)
            }
        }
        .environment(\.look, looker)
        .environment(\.people, part.people)
        .environment(opened)
        .modifier(AsAround(mine: part.mine))
        .environment(model)
    }

    /// The same as around the whole app.
    private struct AsAround: ViewModifier {
        let mine: Hue

        func body(content: Content) -> some View {
            content.foregroundStyle(.ink).font(.look(16)).environment(\.mine, mine).modifier(AsChosen()).tint(mine.line)
        }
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

    /// The call here that others are in and you aren't: wherever you've scrolled to, it can be joined. A group's is joined
    /// with the microphone only, whatever it began as.
    private var going: (callId: String, video: Bool)? {
        guard let conversation, let callId = conversation.call?.callId, callId != model.calls.active?.callId else { return nil }
        let filmed = messages.contains { if case .call(callId, true, _, _, _) = $0.body { true } else { false } }
        return (callId, filmed && conversation.kind == .dm)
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
            Composer(
                client: client, id: id, to: conversation?.title,
                people: conversation?.kind == .group ? conversation?.members ?? [] : [], begun: !messages.isEmpty,
                replyingTo: $replyingTo, error: $error, onSend: place.expect, onSay: say, onLost: lost
            ) {
                if let last = messages.last(where: \.editable) {
                    replyingTo = nil
                    change(last)
                }
            }
                .disabled(conversation == nil)
        }
    }

    /// What messages call when they're tapped or held. They aren't handed
    /// closures of their own: those would count as new each time, and every
    /// message on screen be drawn again.
    private func prepare() {
        looker.show = { sight in withTransaction(.still) { viewing = sight } }
        actions.quote = { quoted in Task { await show(quoted) } }
        actions.react = { react($0, $1) }
        actions.changes = { changed = $0 }
        actions.save = { save($0, $1) }
        actions.cancel = { change(nil) }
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
            if editing != nil { change(nil) }
            replyingTo = message
        case .edit:
            replyingTo = nil
            guard message.isHigh else { return change(message) }
            // First the menu puts it back in its place, all of it. If that were a lot lower by then, it would fly past it.
            Task {
                try? await Task.sleep(for: .milliseconds(350))
                if let message = messages.first(where: { $0.id == message.id }), message.editable { change(message) }
            }
        case .join, .callBack:
            if let conversation, case .call(let callId, let video, _, _, _) = message.body {
                let joins = action == .join
                model.calls.start(conversation, callId: joins ? callId : nil, video: video && !(joins && conversation.kind == .group))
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
    private func show(_ wanted: String) async {
        // Asked for while the chat is still opening.
        for _ in 0..<100 where conversation == nil { try? await Task.sleep(for: .milliseconds(50)) }
        if !messages.contains(where: { $0.id == wanted }) {
            let (client, id) = (client, id)
            guard let depth = (try? await offMain { try client.depth(conversationId: id, messageId: wanted) }).flatMap({ $0 }) else {
                error = "That message isn't on this \(UIDevice.current.model) any more."
                return
            }
            limit = max(limit, depth + 50)
            await reload()
            // Unless more were asked for meanwhile: then they come with those.
            for _ in 0..<100 where !messages.contains(where: { $0.id == wanted }) { try? await Task.sleep(for: .milliseconds(50)) }
        }
        guard !Task.isCancelled else { return }
        let row = rowShowing(wanted, in: messages, newFrom: newFrom)
        place.show(row)
        withAnimation { highlighted = row }
        Task {
            try? await Task.sleep(for: .seconds(1.8))
            if highlighted == row { withAnimation { highlighted = nil } }
        }
    }

    /// Change that message, or no more.
    private func change(_ message: Message?) {
        // As it was, and as it'll be.
        let high = [message, editing, messages.first { $0.id == editing?.id }].contains { $0?.isHigh == true }
        if message != nil {
            if editing == nil { wrote = UIResponder.first as? GrowingTextView }
        } else {
            // First of all this: once its box has gone, the keyboard is gone too, without sliding out.
            if let wrote { wrote.becomeFirstResponder() } else { UIResponder.first?.resignFirstResponder() }
            wrote = nil
            changed?.vanish()
            changed = nil
        }
        saving = nil
        // A very high one gets its box, and gets rid of it, at once: all its lines would only rush past.
        withAnimation(high ? nil : .snappy(duration: 0.25)) { editing = message }
    }

    /// Your own message is there at once, and its words fly there from where you've written them. It has yet to be stored,
    /// by the id that's returned.
    private func say(_ text: String, answering answered: Message?, from start: Hops.Start, answer: Hops.Start?) -> String {
        let account = client.account()
        let message = Message(saying: text, in: id, by: account, after: messages.last, answering: answered)
        let flies = !still && !message.isHigh && place.ends
        if flies {
            let hops = place.hops
            hops.start(message.id) { flying.remove(message.id) }
            hops.add(.words, of: message.id, from: start, Words(text).environment(\.people, people).modifier(AsAround(mine: mine)))
            if let quote = message.reply {
                let quote = QuoteView(client: client, quote: quote) {}.modifier(AsAround(mine: mine)).environment(model)
                hops.add(.answered, of: message.id, from: answer ?? start, quote)
            }
        } else if !still {
            place.hops.fade(start)
        }
        place.expect()
        let (messages, coming) = (messages + [message], coming + [message])
        let rows = shownMessages(messages, newFrom: nil, all: messages.count - coming.count < Int(asked)).bending(like: rows)
        // One change: if any of it came without easing in, nothing would.
        withAnimation(.snappy(duration: 0.25)) {
            if flies { flying.insert(message.id) }
            (self.messages, self.coming, self.rows) = (messages, coming, rows)
            (newFrom, fresh) = (nil, Fresh(id: message.id))
        }
        return message.id
    }

    /// It couldn't be sent. If it's been stored all the same, it's in the chat as that.
    private func lost(_ id: String) {
        coming.removeAll { $0.id == id }
        refresh()
    }

    /// Everybody in this chat.
    private var people: [String] { (conversation?.members.map(\.username) ?? []) + [client.account().username] }

    private func save(_ message: Message, _ text: String) {
        let text = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty, text != message.preview(full: true) else { return change(nil) }
        saving = (message.id, text)
        Task {
            do { try await client.editMessage(conversationId: id, messageId: message.id, text: text) } catch {
                // It stays in its box.
                saving = nil
                self.error = error.text
            }
        }
        Task {
            // It usually takes a twentieth of a second.
            try? await Task.sleep(for: .milliseconds(500))
            if saving?.id == message.id { change(nil) }
        }
    }

    private func delete(_ messages: [Message]) {
        if messages.contains(where: { $0.id == replyingTo?.id }) { replyingTo = nil }
        if messages.contains(where: { $0.id == editing?.id }) { change(nil) }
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
        case .typing(let conversation) where conversation == id: readTyping()
        case .conversationsChanged: refresh()
        default: break
        }
    }

    /// Who's typing now. When somebody isn't any more, that's mostly because what they've written is here: it takes the place
    /// of the line that said so, unless it's long in coming.
    private func readTyping() {
        Task {
            let (client, id) = (client, id)
            func read() async -> [String] { (try? await offMain { client.typing(conversationId: id) }) ?? [] }
            var now = await read()
            if now.count < typing.count {
                try? await Task.sleep(for: .milliseconds(100))
                now = await read()
            } else if now != typing {
                fresh?.typed = nil
            }
            typing = now
        }
    }

    /// The top of what's loaded is near: the messages before it.
    private func loadOlder() {
        limit += Self.page
        refresh()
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
        let (client, id) = (client, model.partOf[id] ?? id)
        if conversation == nil {
            // It wasn't there in time.
            let (wanted, least) = (goTo, limit)
            if let opening = try? await offMain({ try Opening.read(client, id, wanted: wanted, least: least) }), conversation == nil {
                (conversation, messages, rows, newFrom) = (opening.conversation, opening.messages, opening.rows, opening.newFrom)
                (opensAt, asked) = (opening.opensAt, opening.asked)
                limit = max(limit, asked)
            }
        }
        // Only what's on screen counts as read.
        let reading = model.reading
        let most = limit
        let since = reading ? cameBack : nil
        let loaded = try? await offMain {
            let conversation = try client.conversation(conversationId: id)
            let id = conversation.id
            let messages = try client.messages(conversationId: id, before: nil, limit: most)
            let new = since == nil ? nil : try client.firstUnread(conversationId: id).flatMap { try client.message(conversationId: id, messageId: $0) }
            if reading { try client.markRead(conversationId: id) }
            return (conversation, messages, new, client.typing(conversationId: id))
        }
        // It's part of another by now, which goes on here.
        if let now = loaded?.0.id, now != id { model.goOn(in: now, from: id) }
        if reading { model.notifications.count() }
        // What was sent before somebody came back is new, also when it only
        // gets here after them.
        if let since, let new = loaded?.2 {
            cameBack = nil
            if Double(new.receivedAt) / 1000 < since.timeIntervalSince1970 { newFrom = new.id }
        }
        // More were asked for meanwhile: those are on their way.
        if let loaded, most == self.limit {
            let there = Set(loaded.1.map(\.id))
            let coming = coming.filter { !there.contains($0.id) }
            let all = loaded.1 + coming
            let arrived = !messages.isEmpty && all.last?.id != messages.last?.id
            let newFrom = arrived && all.last?.outgoing == true ? nil : newFrom
            let rows = shownMessages(all, newFrom: newFrom, all: loaded.1.count < Int(most)).bending(like: self.rows)
            if conversation != loaded.0 || messages != all || self.rows != rows || asked != most || self.coming.count != coming.count {
                // What's under messages eases in, as does what a new one changes. Older ones are just there. All of it's one
                // change: if any of it came without easing in, nothing would.
                withAnimation(arrived || all.count == messages.count ? .snappy(duration: 0.25) : nil) {
                    if arrived, let last = rows.last, !self.rows.contains(where: { $0.id == last.id }) {
                        fresh = Fresh(id: last.id, typed: typing == [last.message.senderUsername] && !last.marked ? typing[0] : nil)
                    }
                    (conversation, messages, asked, self.coming) = (loaded.0, all, most, coming)
                    (self.rows, self.newFrom, typing) = (rows, newFrom, loaded.3)
                }
                if let saving, messages.contains(where: { $0.id == saving.id && $0.preview(full: true) == saving.text }) { change(nil) }
            }
        }
        // Nothing waits for that: on a bad connection it takes a while.
        if reading { Task { try? await client.sendReadReceipt(conversationId: id) } }
    }
}

/// Back to the newest message: well up from it, or when something came that
/// doesn't show, however little is missing. With how many came meanwhile.
private struct DownButton: View {
    let messages: [Message]
    let place: ListPlace
    /// A message is being changed: this would lie over the button that saves that.
    let changing: Bool
    /// The newest one that showed.
    @State private var seen: String?
    @Environment(\.mine) private var mine

    private var missed: Int {
        guard let last = messages.lastIndex(where: { $0.id == seen }) else { return 0 }
        return messages[(last + 1)...].filter { !$0.outgoing }.count
    }

    var body: some View {
        let missed = missed
        let shows = place.atEnd
        let wanted = !changing && (place.away || !shows && missed > 0)
        ZStack {
            // Something that's always there, for what follows to hold on to.
            Color.clear.frame(width: 0, height: 0)
            if wanted {
                Button { place.goToEnd() } label: {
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
    /// Your own, as it'll be there once it's stored.
    init(saying text: String, in conversation: String, by account: Account, after last: Message?, answering answered: Message?) {
        let now = Int64(Date.now.timeIntervalSince1970 * 1000)
        let quote = answered.map { answered in
            var picture: Attachment?
            if case .attachment(let file) = answered.body, file.mime.hasPrefix("image/") { picture = file }
            return Quote(
                messageId: answered.id, senderUsername: answered.outgoing ? "You" : answered.senderUsername,
                preview: answered.preview, picture: picture
            )
        }
        self.init(
            id: UUID().uuidString.replacingOccurrences(of: "-", with: "").lowercased(), conversationId: conversation,
            senderUserId: account.userId, senderUsername: account.username, outgoing: true,
            sentAt: now, receivedAt: max(now, (last?.receivedAt ?? 0) + 1), body: .text(text: text, replyTo: answered?.id),
            preview: text, status: .sending, edited: false, reactions: [], seenBy: 0, readers: [], reply: quote, link: nil,
            uploaded: nil
        )
    }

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

    /// Higher than the display, more or less: a line has room for about 45 letters.
    var isHigh: Bool {
        guard case .text(let text, _) = body else { return false }
        return text.split(separator: "\n", omittingEmptySubsequences: false).reduce(0) { $0 + 1 + $1.utf8.count / 45 } > 30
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
    let day: Date?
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
            day: day ? message.date : nil, new: new, heading: !message.happened && (new || !message.continues(previous))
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
    func bending(like before: [ShownMessage]) -> [ShownMessage] {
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
    var changes: (Writing) -> Void = { _ in }
    var save: (Message, String) -> Void = { _, _ in }
    var cancel: () -> Void = {}
}

/// The message that came last, while its chat was open.
struct Fresh: Equatable {
    let id: String
    /// Until then it said here that this one's typing: that turns into it.
    var typed: String?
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
    /// Its words are still on their way here.
    var flies: Hops?
    /// It has only just come.
    var fresh: Fresh?
    let actions: RowActions
    @Environment(AppModel.self) private var model
    /// Sending usually takes a moment; only say so when it takes longer.
    @State private var slow = false
    /// Tapped: says when it was sent.
    @State private var timed = false
    /// How far it's been dragged aside, to answer it.
    @State private var pulled: CGFloat = 0
    /// It's all there. Before that it fades in.
    @State private var came = false
    @Environment(\.mine) private var mine

    private var message: Message { shown.message }
    private var comes: Bool { fresh != nil && !came }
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
        row.onAppear { if fresh != nil { withAnimation(.smooth(duration: 0.35)) { came = true } } }
    }

    @ViewBuilder
    private var row: some View {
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
        .opacity(comes ? 0 : 1)
        .padding(.trailing, 14)
        .background(alignment: .topLeading) { ground(over: Strand.signAt - 10) }
        .contentShape(.rect)
        .overlay { strand(from: Strand.signAt - 10, half: happenedHalf) }
        .padding(.top, 10)
    }

    /// Held, a row is lifted off the chat, and isn't seen through where its words are. The line beside them stays where it
    /// is: it ends just over the picture or sign that the row has on it, but isn't covered below that.
    private func ground(over sign: Double) -> some View {
        ZStack(alignment: .topLeading) {
            UnevenRoundedRectangle(topLeadingRadius: 12, bottomLeadingRadius: 12)
                .fill(.ground)
                .padding(.leading, Strand.beside)
                // Those who have seen it are on the line, or beside it.
                .padding(.bottom, seen.isEmpty ? 0 : 20)
            Color.ground.frame(width: Strand.beside, height: sign)
        }
    }

    /// Half of how high the sign is.
    private var happenedHalf: Double { if case .notice = message.body { 4.5 } else { Strand.sign / 2 } }

    /// This row's piece of the line, from what it has on it.
    private func strand(from: Double, half: Double) -> some View {
        let next: Hue = switch shown.tie.next {
        case .you: mine
        case .somebody(let name): Hues.of(name)
        }
        return StrandPiece(
            tie: shown.tie, hue: hue, next: next, from: from, start: half > 0 ? from + half + 1 : from, fresh: fresh != nil
        )
    }

    private var said: some View {
        HStack(alignment: .top, spacing: 0) {
            Group {
                if heading {
                    let small = comes && fresh?.typed != nil
                    Avatar(name: name, size: Strand.face, picture: model.picture(message.senderUserId))
                        // It was here already, on the line under the newest message.
                        .scaleEffect(small ? ChatEnd.face / Strand.face : 1)
                        .offset(y: small ? Strand.end / 2 - Strand.faceAt : 0)
                        .opacity(comes && !small ? 0 : 1)
                        // The line doesn't have a hole in it meanwhile.
                        .background { StrandBehind(hue: hue).opacity(comes ? 1 : 0).animation(.linear(duration: 0.1).delay(0.3), value: came) }
                        .padding(.top, 3)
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
                if let quote = message.reply {
                    QuoteView(client: client, quote: quote) { actions.quote(quote.messageId) }
                        .opacity(flies == nil ? 1 : 0)
                        .background { if let flies { HopsEnd(hops: flies, what: .answered, id: message.id) } }
                }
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
            .opacity(comes ? 0 : 1)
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
        .background(alignment: .topLeading) { ground(over: heading ? Strand.faceAt - 14 - 3 : 0).padding(.top, heading ? 3 : 0) }
        .contentShape(.rect)
        // The first of a run says when already.
        .onTapGesture { if !heading { withAnimation(.snappy(duration: 0.2)) { timed.toggle() } } }
        .contextMenu { menu }
        // The menu that's closing follows what it was for. When that's suddenly a lot lower, it's not to fly there.
        .id(editing && message.isHigh)
        .modifier(PullToReply(pulled: $pulled, enabled: answerable && !editing) { onAction(.reply) })
        .overlay { strand(from: heading ? Strand.faceAt - 14 : 0, half: heading ? Strand.face / 2 : 0) }
        .overlay(alignment: .topLeading) {
            if message.reply != nil, !heading { QuoteHook(hue: hue, right: shown.tie.right, fresh: fresh != nil) }
        }
        .overlay(alignment: .bottomLeading) {
            if !seen.isEmpty { seenFaces.transition(.opacity.animation(.easeOut(duration: 0.15))) }
        }
        .task(id: sending) {
            slow = false
            guard sending, (try? await Task.sleep(for: .seconds(1.5))) != nil else { return }
            withAnimation { slow = true }
        }
        .padding(.top, heading ? 14 : 0)
        .overlay(alignment: .topLeading) {
            if let typed = fresh?.typed {
                TypingLine(names: [typed], faced: !heading)
                    .frame(height: Strand.end)
                    .opacity(comes ? 1 : 0)
                    .animation(.easeOut(duration: 0.12), value: came)
            }
        }
    }

    @ViewBuilder
    private var content: some View {
        switch message.body {
        case .text(let text, _) where editing:
            EditBox(original: text, onAppear: actions.changes, onSave: { actions.save(message, $0) }, onCancel: { actions.cancel() })
                .transition(AroundWords())
        case .text(let text, _):
            Words(text)
                .opacity(flies == nil ? 1 : 0)
                .background { if let flies { HopsEnd(hops: flies, what: .words, id: message.id) } }
                .transition(AroundWords.outOfIt)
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
        var notes = timed && !heading ? [message.date.clock] : []
        if message.edited { notes.append("Edited") }
        switch message.status {
        case .failed: notes.append("Not sent")
        // One that's been waiting says so from the start: nothing moves a moment after its chat has opened.
        case _ where sending: if slow || Date.now.timeIntervalSince(message.date) > 1.5 { notes.append(progress) }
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

/// What a message says.
private struct Words: View {
    /// How large a few emoji are, if there's nothing else.
    static let emoji: CGFloat = 40
    let text: String

    init(_ text: String) { self.text = text }

    var body: some View { if text.isFewEmoji { Text(text).font(.system(size: Self.emoji)) } else { FormattedText(text) } }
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
        .accessibilityLabel((known ? "In reply to \(quote.senderUsername): " : "In reply to: ") + (Sign.of(quote.preview)?.rest ?? quote.preview))
        .accessibilityHint("Shows the message")
    }
}

/// From the line to what a message answers, where there's no picture beside it.
private struct QuoteHook: View {
    let hue: Hue
    /// The side the line is on here.
    let right: Bool
    /// The message has only just come: this grows out of the line, as that bends.
    let fresh: Bool
    @State private var bent = false
    @State private var grown = false

    var body: some View {
        let aside = right ? Strand.aside : -Strand.aside
        Hook(x: Strand.x + (fresh && !bent ? 0 : aside))
            .trim(from: 0, to: fresh && !grown ? 0 : 1)
            .stroke(hue.line, style: StrokeStyle(lineWidth: 2.2, lineCap: .round))
            .opacity(0.85)
            .onAppear {
                guard fresh else { return }
                withAnimation(Pace.along.animation) { bent = true }
                withAnimation(.easeOut(duration: 0.3).delay(0.1)) { grown = true }
            }
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }

    private struct Hook: Shape {
        /// Where the line is.
        var x: Double

        var animatableData: Double {
            get { x }
            set { x = newValue }
        }

        func path(in rect: CGRect) -> Path {
            Path { path in
                path.move(to: CGPoint(x: x, y: -5))
                path.addLine(to: CGPoint(x: x, y: 2))
                path.addQuadCurve(to: CGPoint(x: x + 11, y: 13), control: CGPoint(x: x, y: 13))
                path.addLine(to: CGPoint(x: Strand.words - 6, y: 13))
            }
        }
    }
}

/// Under the newest message: the line goes on to where you write. Whoever is writing just now is on it.
private struct ChatEnd: View {
    /// How large their picture is.
    static let face = 20.0
    let typing: [String]
    /// There are messages, so there's a line.
    let line: Bool
    /// What was being written is here now, and has taken its place.
    let taken: Bool
    @Environment(\.mine) private var mine

    var body: some View {
        Color.clear
            .frame(height: Strand.end)
            .overlay(alignment: .topLeading) { if line { StrandBeyond(hue: mine).offset(y: Strand.end) } }
            .overlay(alignment: .leading) { if !typing.isEmpty { TypingLine(names: typing).transition(.opacity) } }
            .animation(taken ? nil : .easeOut(duration: 0.2), value: typing)
    }
}

private struct TypingLine: View {
    let names: [String]
    /// The first one's picture is there, too.
    var faced = true
    @Environment(AppModel.self) private var model

    var body: some View {
        HStack(spacing: 0) {
            Avatar(name: names[0], size: ChatEnd.face, picture: model.picture(named: names[0]))
                .background { Circle().fill(.ground).padding(-2) }
                .opacity(faced ? 1 : 0)
                .frame(width: Strand.words)
            Text(names.count > 1 ? "\(names.joined(separator: " and ")) are typing" : "\(names[0]) is typing")
                .font(.look(13, like: .footnote))
                .foregroundStyle(.dim)
                .lineLimit(1)
        }
        .allowsHitTesting(false)
        // Under the name it says so too.
        .accessibilityHidden(true)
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
    /// Something's about to go: where it's written gets lower.
    let onSend: () -> Void
    /// This is said, in answer to that, and here's where both set out from. It's in the chat from then on, by the id that's
    /// returned.
    let onSay: (String, Message?, Hops.Start, Hops.Start?) -> String
    /// Only it couldn't be sent.
    let onLost: (String) -> Void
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
    /// What shows over the box.
    @State private var over = Over()
    /// Where what's being answered is, and what has been: that isn't to be seen here any more while it gets to the chat.
    @State private var answerAt = Whereabouts()
    @State private var gone: String?

    /// There may be something over the box.
    private struct Over: Equatable {
        /// What's being answered.
        var answered: Message?
        var error: String?
        var picked = false
        /// Who the @name being typed could be.
        var meant: [Person] = []
    }

    /// What's to show there. That follows at once but eases in and out, whatever it is that has changed.
    private var wanted: Over {
        let writes = recorder == nil
        return Over(answered: replyingTo, error: picks.error ?? error, picked: writes && picks.any, meant: writes ? meant : [])
    }

    var body: some View {
        writing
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

    /// With what you were writing, which is still there when you come back.
    private var writing: some View {
        bar
            .onChange(of: wanted, initial: true) { was, now in withAnimation(was == now ? nil : .box) { over = now } }
            .onChange(of: replyingTo?.id) {
                keepDraft()
                guard replyingTo != nil else { return }
                gone = nil
                if answered == nil { draft.focus() }
            }
            .onAppear(perform: goOnWriting)
            .onChange(of: id, goOnWriting)
            .task(id: answered) { await findAnswered() }
            .onDisappear {
                recorder?.cancel()
                keepDraft()
                Drafts.save()
                if !draft.empty { Task { try? await client.setTyping(conversationId: id, typing: false) } }
            }
    }

    private var bar: some View {
        let account = client.account()
        return VStack(alignment: .leading, spacing: 0) {
            above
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
        .background(alignment: .topLeading) { if begun { end } }
        .geometryGroup()
    }

    /// It comes out from behind the box, and goes back there.
    private var above: some View {
        let gap: CGFloat = over == Over() ? 0 : 6
        return VStack(alignment: .leading, spacing: 6) {
            if let message = over.answered { answering(message) }
            if let error = over.error { ErrorText(error).font(.look(13, like: .caption)) }
            if over.picked { pickedRow }
            if !over.meant.isEmpty { mentions }
        }
        .padding(.leading, Strand.words)
        .padding(.bottom, gap)
        .frame(maxWidth: .infinity, alignment: .leading)
        .clipped()
        .geometryGroup()
    }

    /// The line, down to your picture.
    private var end: some View {
        Rectangle().fill(mine.line)
            .frame(width: Strand.thick)
            .padding(.leading, Strand.x - Strand.thick / 2)
            .padding(.bottom, 13 + Self.you / 2)
    }

    /// How large your picture is beside the box, and where the box begins.
    private static let you = 38.0
    private static let box = 53.0 - Strand.x + you / 2

    private func answering(_ message: Message) -> some View {
        let hue = message.outgoing ? mine : Hues.of(message.senderUsername)
        return HStack(spacing: 8) {
            Image(sign: .reply).across(16).foregroundStyle(hue.line).accessibilityHidden(true).background { Located(at: answerAt) }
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
            .accessibilityLabel("Replying to \(message.outgoing ? "yourself" : message.senderUsername): \(Sign.of(message.preview)?.rest ?? message.preview)")
            Spacer(minLength: 0)
            SignButton("Cancel Reply", .x, across: 18, room: 36) { replyingTo = nil }.foregroundStyle(.dim)
        }
        .opacity(message.id == gone ? 0 : 1)
        .frame(minHeight: 36)
    }

    /// Who the @name being typed could be.
    private var meant: [Person] {
        guard let start = draft.mention else { return [] }
        return Array(people.filter { $0.username.hasPrefix(start) && $0.username != start }.prefix(5))
    }

    private var mentions: some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(over.meant, id: \.userId) { person in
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
                // Those that go aren't in the way of those that stay.
                .transition(.identity)
            }
        }
        .background(.higher, in: .rect(cornerRadius: 14))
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
                let filming = CameraView.available && draft.empty
                box
                    .padding(.trailing, filming ? 38 : 0)
                    .overlay(alignment: .bottomTrailing) {
                        ZStack {
                            if filming {
                                SignButton("Take Photo or Video", .camera, across: 21, room: 38) { takingPhoto = true }
                                    .foregroundStyle(.dim)
                            }
                        }
                        .frame(width: 38, height: 38)
                        .geometryGroup()
                    }
            }
            // Under the recording rather than gone, or the keyboard would go
            // and the microphone move away from the finger.
            .opacity(recorder == nil ? 1 : 0)
            .allowsHitTesting(recorder == nil)
            .accessibilityHidden(recorder != nil)
            .overlay { if let recorder { recording(recorder) } }
            // Each comes where the other one was, and stands still there while the box gets higher or lower.
            ZStack {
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
            .geometryGroup()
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
        MessageField(draft: draft, turn: draft.turn, onEdit: edited, onUp: onEditLast, onReturn: returned, onEscape: callOff) {
            picks.add(made: $0)
        }
        // At the lower end, which stays where it is when a longer text has gone.
        .overlay(alignment: .bottomLeading) {
            if draft.empty {
                Text(to.map { "Message \($0)" } ?? "Message")
                    .font(.look(16))
                    .foregroundStyle(.dim)
                    .lineLimit(1)
                    .padding(.horizontal, 4)
                    .padding(.vertical, 9)
                    .allowsHitTesting(false)
                    .accessibilityHidden(true)
                    // Not still fading over what's written there, nor in the way of what sets out from there.
                    .transition(.asymmetric(
                        insertion: draft.gone ? .opacity.animation(.easeOut(duration: 0.2).delay(0.15)) : .identity, removal: .identity
                    ))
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
        if !draft.empty, over.error != nil { (error, picks.error) = (nil, nil) }
        keepDraft()
        let typing = !draft.empty
        Task { try? await client.setTyping(conversationId: id, typing: typing) }
    }

    private func goOnWriting() {
        guard draft.empty else { return }
        if !Drafts[id].isEmpty { draft.put(Drafts[id]) }
        if replyingTo == nil { answered = Drafts.answered(in: id) }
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
        let text = draft.finish().trimmingCharacters(in: .whitespacesAndNewlines)
        let start = draft.start(plain: isPlain(text), large: text.isFewEmoji ? .systemFont(ofSize: Words.emoji) : nil)
        _ = draft.take()
        defer {
            keepDraft()
            Drafts.save()
        }
        if !picks.ready.isEmpty {
            onSend()
            // What's written goes with them, as their caption.
            let files = picks.take()
            return send(files, caption: text, answering: answeredNow()?.id)
        }
        guard !text.isEmpty else { return }
        let answer = answerAt.frame.map { Hops.Start(at: CGPoint(x: $0.minX, y: $0.midY), middle: true, fades: true) }
        let reply = answeredNow()
        withAnimation(.easeOut(duration: 0.1)) { gone = reply?.id }
        // So long that it goes as a file.
        let sent = text.utf8.count > 60_000 ? nil : onSay(text, reply, start, answer)
        Task {
            do { _ = try await client.sendReply(conversationId: id, text: text, replyTo: reply?.id, id: sent) } catch {
                // It's in the chat as "Not sent", to try again there.
                self.error = error.text
                if let sent { onLost(sent) }
            }
        }
    }

    /// Whether it looks the same in the chat as where it's written.
    private func isPlain(_ text: String) -> Bool {
        let blocks = formatText(text: text, people: people.map(\.username))
        guard blocks.count == 1, case .paragraph(let spans) = blocks[0], spans.count == 1, let span = spans.first else { return false }
        return !span.bold && !span.italic && !span.strike && !span.code && !span.mention && span.link == nil
    }

    /// The message that what's being sent answers; the next one doesn't.
    private func answeredNow() -> Message? {
        defer { replyingTo = nil }
        return replyingTo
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
                guard let (sound, length, moments) = try recorder.finish() else {
                    error = "Too short to send."
                    return
                }
                onSend()
                let reply = answeredNow()?.id
                keepDraft()
                _ = try await client.sendVoice(
                    conversationId: id, bytes: sound, mime: "audio/ogg", durationMs: length, moments: moments, replyTo: reply
                )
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

/// The box that a message is changed in comes and goes around its words: they glide between their place in the chat and
/// that in the box, and are only there once at any time.
private struct AroundWords: Transition {
    /// How much further in and down they are in the box.
    static let inset: CGFloat = 14
    /// For those in the chat.
    static let outOfIt = AnyTransition.asymmetric(insertion: .offset(x: inset, y: inset), removal: .identity)

    func body(content: Content, phase: TransitionPhase) -> some View {
        // On its way out nothing in it is drawn anew: its words were made invisible before.
        content.environment(\.comes, phase == .willAppear).opacity(phase == .didDisappear ? 0 : 1)
    }
}

extension EnvironmentValues {
    /// Whether that box is only about to be there.
    @Entry var comes = false
}

/// Changing a message where it is. On a keyboard, Return saves,
/// Shift+Return starts a new line and Escape puts it back.
private struct EditBox: View {
    let onAppear: (Writing) -> Void
    let onSave: (String) -> Void
    let onCancel: () -> Void
    @State private var draft: Writing
    @Environment(\.comes) private var comes

    init(original: String, onAppear: @escaping (Writing) -> Void, onSave: @escaping (String) -> Void, onCancel: @escaping () -> Void) {
        self.onAppear = onAppear
        self.onSave = onSave
        self.onCancel = onCancel
        _draft = State(initialValue: Writing(changing: original))
    }

    var body: some View {
        VStack(alignment: .trailing, spacing: 6) {
            MessageField(draft: draft, turn: draft.turn, onEdit: {}, onReturn: save, onEscape: onCancel)
                .offset(comes ? CGSize(width: -AroundWords.inset, height: -AroundWords.inset) : .zero)
                // It has that much beside the text itself.
                .padding(.horizontal, -4)
                .modifier(Field(ground: .up, focused: draft.writing, shown: !comes))
            HStack(spacing: 8) {
                Button("Cancel", action: onCancel).buttonStyle(.quiet(small: true))
                Button("Save", action: save).buttonStyle(.tinted(small: true))
            }
            .opacity(comes ? 0 : 1)
        }
        .padding(.vertical, 4)
        .onAppear {
            onAppear(draft)
            draft.focus()
        }
    }

    private func save() { onSave(draft.finish()) }
}
