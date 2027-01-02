import PhotosUI
import SwiftUI

/// Who's in a conversation, and everything to do with it that isn't a message.
struct DetailsView: View {
    let client: TetherClient
    let conversation: Conversation
    /// Something here changed it.
    let onChanged: () -> Void
    /// Leaving, or blocking them, closes the chat too.
    let onGone: () -> Void
    /// A message found from here, to go to.
    let onShow: (String) -> Void
    let onReport: (Person) -> Void
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var busy = false
    @State private var error: String?
    @State private var picked: PhotosPickerItem?
    @State private var renaming = false
    @State private var name = ""
    @State private var adding = false
    @State private var leaving = false
    @State private var blocking = false
    @State private var deleting = false
    @State private var removing: Person?
    /// Someone in the group, about to be blocked.
    @State private var blockingMember: Person?
    @State private var searching = false
    /// The newest photos and videos.
    @State private var photos: [Message] = []

    private var group: Bool { conversation.kind == .group }
    private var active: Bool { conversation.state == .active }
    private var person: Person? { group ? nil : conversation.members.first }

    var body: some View {
        NavigationStack {
            Page("Details", titled: false, busy: busy) {
                Rows {
                    who
                    Bunch {
                        NavigationLink { SharedView(client: client, conversation: conversation, onShow: show) } label: { shared }
                            .buttonStyle(.row)
                        NavigationLink {
                            SafetyNumbersView(client: client, people: conversation.members, onChanged: onChanged)
                        } label: {
                            Label(group ? "Safety Numbers" : "Safety Number", sign: .shieldCheck)
                        }
                        .buttonStyle(.row(goes: true))
                    }
                    if group { people }
                    if group, active { changes }
                    endings
                    safe
                }
            }
            .navigationDestination(isPresented: $searching) {
                SearchChatView(client: client, conversation: conversation, onShow: show)
            }
        }
        .window(.page)
        .task {
            let (client, id) = (client, conversation.id)
            photos = (try? await offMain { try client.shared(conversationId: id, kind: .media, before: nil, limit: 4) }) ?? []
        }
        .onChange(of: picked) {
            guard let item = picked else { return }
            picked = nil
            act {
                guard let data = try await item.loadTransferable(type: Data.self), let square = squarePicture(data) else {
                    error = "Couldn't read that picture."
                    return
                }
                try await client.setGroupPicture(conversationId: conversation.id, image: square, mime: "image/jpeg")
            }
        }
        .confirmationDialog(
            "Remove \(removing?.username ?? "")?", isPresented: Binding { removing != nil } set: { if !$0 { removing = nil } },
            titleVisibility: .visible, presenting: removing
        ) { member in
            Button("Remove", role: .destructive) {
                act { try await client.removeMember(conversationId: conversation.id, userId: member.userId) }
            }
        } message: { _ in
            Text("They won't get this group's messages any more. You can add them back later.")
        }
        .confirmationDialog(
            "Block \(blockingMember?.username ?? "")?", isPresented: Binding { blockingMember != nil } set: { if !$0 { blockingMember = nil } },
            titleVisibility: .visible, presenting: blockingMember
        ) { member in
            Button("Block", role: .destructive) { act { try await client.block(userId: member.userId) } }
        } message: { _ in
            Text("""
            They can't message or call you, and you won't see what they write in groups. They aren't told. \
            You can unblock them in Settings, under Blocked People.
            """)
        }
        .alert("Rename Group", isPresented: $renaming) {
            TextField("Name", text: $name)
            Button("Cancel", role: .cancel) {}
            Button("Rename") {
                let wanted = name.trimmingCharacters(in: .whitespacesAndNewlines)
                if !wanted.isEmpty { act { try await client.renameGroup(conversationId: conversation.id, name: wanted) } }
            }
        }
        .sheet(isPresented: $adding) {
            PeopleSheet(client: client, title: "Add People", action: "Add", without: Set(conversation.members.map(\.userId))) { _, people in
                try await client.addMembers(conversationId: conversation.id, usernames: people)
                onChanged()
            }
        }
    }

    private func mute(_ muted: Bool, until: Int64? = nil) {
        act { try client.setMuted(conversationId: conversation.id, muted: muted, until: until) }
    }

    private func show(_ message: String) {
        dismiss()
        onShow(message)
    }

    /// Under the name.
    private var under: String? {
        if conversation.state == .left { return "You're no longer in it" }
        if group { return "\(conversation.members.count + 1) people" }
        if person?.blocked == true { return "Blocked" }
        return person?.verified == true ? "Safety number verified" : nil
    }

    private var who: some View {
        VStack(spacing: 14) {
            Ringed(name: conversation.title, size: 104, picture: model.picture(conversation.pictureId), thick: 3.5, gap: 3)
            VStack(spacing: 2) {
                Text(conversation.title).font(.look(22, .title, like: .title2))
                if let under { Text(under).font(.look(15, like: .subheadline)).foregroundStyle(.dim) }
            }
            .multilineTextAlignment(.center)
            ErrorText(error).font(.look(14, like: .footnote))
            quick
            if let note = conversation.mutedNote {
                Text("\(note). Calls still ring.").font(.look(13.5, like: .footnote)).foregroundStyle(.dim)
            }
        }
        .frame(maxWidth: .infinity)
    }

    /// What's wanted most often, a tap away.
    private var quick: some View {
        HStack(alignment: .top, spacing: 8) {
            if active {
                Button { model.calls.start(conversation, video: false) } label: {
                    QuickLabel("Call", .phone, hue: Hues.of(conversation.title))
                }
                Button { model.calls.start(conversation, video: true) } label: { QuickLabel("Video", .video) }
                if conversation.muted {
                    Button { mute(false) } label: { QuickLabel("Unmute", .bell) }
                } else {
                    Menu { MuteChoices { mute(true, until: $0) } } label: { QuickLabel("Mute", .bellOff) }
                }
            }
            Button { searching = true } label: { QuickLabel("Search", .search) }
        }
        .buttonStyle(.dims)
        .frame(maxWidth: 420)
        .padding(.top, 4)
    }

    /// The way to everything that was sent, and the newest of it.
    private var shared: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 10) {
                Label("Photos, Files and Links", sign: .images)
                Spacer(minLength: 0)
                Image(sign: .chevronRight).across(18).foregroundStyle(.faint)
            }
            if !photos.isEmpty {
                HStack(spacing: 4) {
                    ForEach(photos, id: \.id) { message in
                        if case .attachment(let attachment) = message.body {
                            SmallPicture(client: client, attachment: attachment).frame(maxWidth: 84).clipShape(.rect(cornerRadius: 9))
                        }
                    }
                }
                .accessibilityHidden(true)
            }
        }
        .padding(.vertical, photos.isEmpty ? 0 : 5)
    }

    private var people: some View {
        VStack(alignment: .leading, spacing: 6) {
            Heading("People")
            Folk {
                let me = client.account()
                PersonLabel(name: "You", initial: me.username, picture: model.picture(me.userId)).modifier(PersonRoom())
                ForEach(conversation.members, id: \.userId) { member in
                    Menu {
                        if member.blocked {
                            Button("Unblock", sign: .ban) { act { try await client.unblock(userId: member.userId) } }
                        } else {
                            Button("Message", sign: .messageSquare) { message(member) }
                        }
                        Divider()
                        if active {
                            Button("Remove from Group", sign: .userRoundMinus, role: .destructive) { removing = member }
                        }
                        if !member.blocked {
                            Button("Block", sign: .ban, role: .destructive) { blockingMember = member }
                        }
                        Button("Report…", sign: .messageSquareWarning, role: .destructive) {
                            dismiss()
                            onReport(member)
                        }
                    } label: {
                        HStack {
                            PersonLabel(
                                name: member.username, initial: member.username, picture: model.picture(member.userId),
                                detail: member.blocked ? "Blocked" : member.verified ? "Safety number verified" : nil
                            )
                            Image(sign: .ellipsis).across(18).foregroundStyle(.faint)
                        }
                        .modifier(PersonRoom())
                    }
                    .buttonStyle(.dims)
                }
            }
        }
    }

    private var changes: some View {
        Bunch {
            Button("Add People", sign: .userRoundPlus) { adding = true }
            Button("Rename", sign: .pencil) {
                name = conversation.title
                renaming = true
            }
            PhotosPicker(selection: $picked, matching: .images) { Label("Change Picture", sign: .image) }
            if model.picture(conversation.id) != nil {
                Button("Remove Picture", sign: .trash2) {
                    act { try await client.setGroupPicture(conversationId: conversation.id, image: nil, mime: "") }
                }
            }
        }
        .buttonStyle(.row)
    }

    @ViewBuilder
    private var endings: some View {
        if group, active {
            Bunch {
                Button("Leave Group", sign: .logOut, role: .destructive) { leaving = true }
                    .buttonStyle(.row)
                    .confirmationDialog("Leave \(conversation.title)?", isPresented: $leaving, titleVisibility: .visible) {
                        Button("Leave", role: .destructive) {
                            act(then: gone) { try await client.leave(conversationId: conversation.id) }
                        }
                    } message: {
                        Text("You won't get its messages any more. Someone in it can add you back.")
                    }
            }
        }
        if conversation.state == .left {
            Bunch {
                Button("Delete Chat", sign: .trash2, role: .destructive) { deleting = true }
                    .buttonStyle(.row)
                    .deletingChat(conversation, $deleting) {
                        act(then: gone) { try client.forget(conversationId: conversation.id) }
                    }
            }
        }
        if let person {
            Bunch {
                if person.blocked {
                    Button("Unblock", sign: .ban) { act { try await client.unblock(userId: person.userId) } }.buttonStyle(.row)
                } else {
                    Button("Block", sign: .ban, role: .destructive) { blocking = true }
                        .buttonStyle(.row)
                        .confirmationDialog("Block \(person.username)?", isPresented: $blocking, titleVisibility: .visible) {
                            Button("Block", role: .destructive) { act(then: gone) { try await client.block(userId: person.userId) } }
                        } message: {
                            Text("They can't message or call you, and they aren't told. You can unblock them in Settings, under Blocked People.")
                        }
                }
                Button("Report…", sign: .messageSquareWarning, role: .destructive) {
                    dismiss()
                    onReport(person)
                }
                .buttonStyle(.row)
            }
        }
    }

    private var safe: some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Image(sign: .lockKeyhole).font(.system(size: 13))
            Text("What you write and say here is locked on your device and opened on theirs. The server in between can't read it.")
        }
        .font(.look(13.5, like: .footnote))
        .foregroundStyle(.dim)
        .padding(.horizontal, 2)
    }

    private func gone() {
        dismiss()
        onGone()
    }

    private func message(_ person: Person) {
        act(then: {}) {
            let id = try await client.startDm(username: person.username)
            dismiss()
            model.openRequest = id
        }
    }

    private func act(then: (() -> Void)? = nil, _ what: @escaping () async throws -> Void) {
        guard !busy else { return }
        busy = true
        error = nil
        Task {
            do {
                try await what()
                (then ?? onChanged)()
            } catch {
                self.error = error.text
            }
            busy = false
        }
    }
}

/// A sign on a tile, with a word under it.
private struct QuickLabel: View {
    let name: String
    let sign: Sign
    let hue: Hue?
    @Environment(\.ground) private var ground

    init(_ name: String, _ sign: Sign, hue: Hue? = nil) { (self.name, self.sign, self.hue) = (name, sign, hue) }

    var body: some View {
        VStack(spacing: 6) {
            Image(sign: sign)
                .across(22)
                .foregroundStyle(hue?.line ?? .ink)
                .frame(maxWidth: .infinity)
                .frame(height: 46)
                .background(hue?.middle ?? ground.row, in: .rect(cornerRadius: 13))
            Text(name).font(.look(12.5, like: .caption)).foregroundStyle(.dim).lineLimit(1)
        }
        .contentShape(.rect)
        .accessibilityElement(children: .combine)
    }
}

/// Everyone you've blocked, to let back in.
struct BlockedView: View {
    let client: TetherClient
    @Environment(AppModel.self) private var model
    @State private var blocked: [Person] = []
    @State private var loaded = false
    @State private var busy: String?
    @State private var error: String?

    var body: some View {
        Page("Blocked People", .back) {
            if loaded, blocked.isEmpty {
                Nothing("Nobody's Blocked", .ban, "People you block can't message or call you, and they aren't told.")
            } else {
                Rows {
                    VStack(alignment: .leading, spacing: 10) {
                        Folk {
                            ForEach(blocked, id: \.userId) { person in
                                HStack {
                                    PersonLabel(name: person.username, initial: person.username, picture: model.picture(person.userId))
                                    Button("Unblock") { unblock(person) }.buttonStyle(.quiet(small: true)).disabled(busy != nil)
                                }
                                .modifier(PersonRoom())
                            }
                        }
                        Group {
                            if let error { ErrorText(error) } else if !blocked.isEmpty { Text("They can't message or call you, and they aren't told.") }
                        }
                        .font(.look(13.5, like: .footnote))
                        .foregroundStyle(.dim)
                    }
                }
            }
        }
        .task { reload() }
    }

    private func reload() {
        withAnimation(loaded ? .default : nil) { blocked = (try? client.blocked()) ?? [] }
        loaded = true
    }

    private func unblock(_ person: Person) {
        busy = person.userId
        error = nil
        Task {
            do {
                try await client.unblock(userId: person.userId)
                reload()
            } catch {
                self.error = error.text
            }
            busy = nil
        }
    }
}

struct PersonLabel: View {
    let name: String
    let initial: String
    let picture: UIImage?
    var detail: String?

    var body: some View {
        HStack(spacing: 12) {
            Avatar(name: initial, size: 38, picture: picture)
            VStack(alignment: .leading, spacing: 1) {
                Text(name).font(.look(16, .medium)).foregroundStyle(.ink)
                if let detail { Text(detail).font(.look(13, like: .footnote)).foregroundStyle(.dim) }
            }
            Spacer(minLength: 0)
        }
        .contentShape(.rect)
    }
}

/// Everyone in your chats, by name.
func peopleYouKnow(_ client: TetherClient, without: Set<String> = []) async -> [Person] {
    let conversations = (try? await offMain { try client.conversations() }) ?? []
    var seen = without
    return conversations.filter { $0.state == .active }.flatMap(\.members)
        .filter { !$0.blocked && seen.insert($0.userId).inserted }
        .sorted { $0.username < $1.username }
}

/// The numbers to compare with someone, to be sure it's them.
private struct SafetyNumbersView: View {
    let client: TetherClient
    let people: [Person]
    let onChanged: () -> Void
    @State private var verified: Set<String> = []

    var body: some View {
        Page(people.count == 1 ? "Safety Number" : "Safety Numbers", .back) {
            Rows {
                Text("Compare these in person or on a call. If they're the same on both sides, nobody is in between.")
                    .font(.look(14.5, like: .subheadline))
                    .foregroundStyle(.dim)
                ForEach(people, id: \.userId) { person in
                    Bunch(person.username) {
                        Text((try? client.safetyNumber(userId: person.userId)) ?? "Unknown")
                            .font(.body.monospaced())
                            .textSelection(.enabled)
                            .padding(.vertical, 6)
                            .modifier(RowGround())
                        Toggle(isOn: Binding { verified.contains(person.userId) } set: { on in
                            guard (try? client.setVerified(userId: person.userId, verified: on)) != nil else { return }
                            if on { verified.insert(person.userId) } else { verified.remove(person.userId) }
                            onChanged()
                        }) { Text("They're the Same") }
                        .toggleStyle(.row)
                    }
                }
            }
        }
        .onAppear { verified = Set(people.filter(\.verified).map(\.userId)) }
    }
}

/// People to tick, anyone else by username, and for a new group its name too.
struct PeopleSheet: View {
    let client: TetherClient
    let title: String
    let action: String
    var named = false
    var without: Set<String> = []
    let onDone: (String, [String]) async throws -> Void
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var name = ""
    @State private var known: [Person] = []
    @State private var ticked: Set<String> = []
    /// Added by username, not among those you know.
    @State private var others: [String] = []
    @State private var search = ""
    @State private var busy = false
    @State private var error: String?
    @State private var field: Written?

    private enum Written { case name, search }

    private var typed: String { tidy(search) }
    private var groupName: String { name.trimmingCharacters(in: .whitespacesAndNewlines) }

    /// What's typed, if it could be someone who isn't in the list.
    private var stranger: String? {
        isUsername(typed) && !others.contains(typed) && !known.contains { $0.username == typed } ? typed : nil
    }

    var body: some View {
        Page(title, .cancel, busy: busy) {
            Rows {
                VStack(alignment: .leading, spacing: 10) {
                    if named {
                        EntryLine(
                            title: "Group Name", text: $name, focused: $field.at(.name), keyboard: .default, capitals: .sentences,
                            words: true, key: .next
                        ) { field = .search }
                        .modifier(Field(focused: field == .name))
                    }
                    EntryLine(
                        title: known.isEmpty ? "Their Username" : "Search or Type a Username", text: $search,
                        focused: $field.at(.search), key: .done
                    ) {
                        if typed.isEmpty { field = nil } else { add() }
                    }
                    .onChange(of: search) { error = nil }
                    .modifier(Field(focused: field == .search))
                    ErrorText(error).font(.look(14, like: .footnote))
                }
                VStack(alignment: .leading, spacing: 6) {
                    Heading("People")
                    Folk {
                        if let stranger {
                            Button(action: add) {
                                HStack {
                                    PersonLabel(name: "Add @\(stranger)", initial: stranger, picture: nil)
                                    Image(sign: .plus).across(22).foregroundStyle(Hues.of(stranger).line)
                                }
                            }
                            .buttonStyle(.person)
                        }
                        ForEach(others.filter(fits), id: \.self) { row($0, picture: nil) }
                        ForEach(known.filter { fits($0.username) }, id: \.userId) { row($0.username, picture: model.picture($0.userId)) }
                    }
                }
            }
        } foot: {
            MainButton(
                title: ticked.count > 1 ? "\(action) (\(ticked.count))" : action, ready: !ticked.isEmpty && !(named && groupName.isEmpty),
                busy: busy, action: submit
            )
        }
        .window()
        .task {
            known = await peopleYouKnow(client, without: without)
        }
    }

    private func fits(_ username: String) -> Bool { typed.isEmpty || username.contains(typed) }

    private func row(_ username: String, picture: UIImage?) -> some View {
        let on = ticked.contains(username)
        return Button {
            if on { ticked.remove(username) } else { ticked.insert(username) }
        } label: {
            TickLabel(name: username, picture: picture, on: on)
        }
        .buttonStyle(.person)
        .accessibilityAddTraits(on ? .isSelected : [])
    }

    /// Who's typed joins the list, ticked.
    private func add() {
        if let stranger {
            others.insert(stranger, at: 0)
            ticked.insert(stranger)
        } else if known.contains(where: { $0.username == typed }) || others.contains(typed) {
            ticked.insert(typed)
        } else {
            return
        }
        search = ""
    }

    private func submit() {
        // Typed, but not added yet: meant all the same.
        add()
        busy = true
        error = nil
        Task {
            do {
                try await onDone(groupName, ticked.sorted())
                dismiss()
            } catch {
                (self.error, busy) = (error.text, false)
            }
        }
    }
}
