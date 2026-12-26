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
            List {
                Section {
                    VStack(spacing: 12) {
                        Avatar(name: conversation.title, size: 96, picture: model.picture(conversation.pictureId))
                        VStack(spacing: 2) {
                            Text(conversation.title).font(.title2.weight(.semibold))
                            if let under { Text(under).font(.subheadline).foregroundStyle(.secondary) }
                        }
                        .multilineTextAlignment(.center)
                        if let error { ErrorText(error).font(.footnote) }
                        quick
                    }
                    .frame(maxWidth: .infinity)
                    .listRowBackground(Color.clear)
                    .listRowInsets(EdgeInsets())
                }
                Section {
                    NavigationLink {
                        SharedView(client: client, conversation: conversation, onShow: show)
                    } label: {
                        VStack(alignment: .leading, spacing: 10) {
                            Label("Photos, Files and Links", systemImage: "photo.on.rectangle")
                            if !photos.isEmpty {
                                HStack(spacing: 4) {
                                    ForEach(photos, id: \.id) { message in
                                        if case .attachment(let attachment) = message.body {
                                            SmallPicture(client: client, attachment: attachment).frame(maxWidth: 72)
                                        }
                                    }
                                }
                                .accessibilityHidden(true)
                            }
                        }
                    }
                    NavigationLink {
                        SafetyNumbersView(client: client, people: conversation.members, onChanged: onChanged)
                    } label: {
                        Label(group ? "Safety Numbers" : "Safety Number", systemImage: "checkmark.shield")
                    }
                } footer: {
                    if let note = conversation.mutedNote { Text("\(note). Calls still ring.") }
                }
                if group { people }
                if group, active { changes }
                endings
            }
            .disabled(busy)
            .navigationTitle("Details")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
            .navigationDestination(isPresented: $searching) {
                SearchChatView(client: client, conversation: conversation, onShow: show)
            }
        }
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
            You can unblock them in Account, under Blocked People.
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

    /// What's wanted most often, a tap away.
    private var quick: some View {
        HStack(spacing: 8) {
            if active {
                Button { model.calls.start(conversation, video: false) } label: { QuickLabel("Call", "phone") }
                Button { model.calls.start(conversation, video: true) } label: { QuickLabel("Video", "video") }
                if conversation.muted {
                    Button { mute(false) } label: { QuickLabel("Unmute", "bell") }
                } else {
                    Menu { MuteChoices { mute(true, until: $0) } } label: { QuickLabel("Mute", "bell.slash") }
                }
            }
            Button { searching = true } label: { QuickLabel("Search", "magnifyingglass") }
        }
        // Each a button of its own, not one row.
        .buttonStyle(.borderless)
        .frame(maxWidth: 420)
        .padding(.top, 4)
    }

    private var people: some View {
        Section("People") {
            let me = client.account()
            PersonLabel(name: "You", initial: me.username, picture: model.picture(me.userId))
            ForEach(conversation.members, id: \.userId) { member in
                Menu {
                    if member.blocked {
                        Button("Unblock", systemImage: "hand.raised.slash") { act { try await client.unblock(userId: member.userId) } }
                    } else {
                        Button("Message", systemImage: "bubble.left") { message(member) }
                    }
                    Divider()
                    if active {
                        Button("Remove from Group", systemImage: "person.badge.minus", role: .destructive) { removing = member }
                    }
                    if !member.blocked {
                        Button("Block", systemImage: "hand.raised", role: .destructive) { blockingMember = member }
                    }
                    Button("Report…", systemImage: "exclamationmark.bubble", role: .destructive) {
                        dismiss()
                        onReport(member)
                    }
                } label: {
                    PersonLabel(
                        name: member.username, initial: member.username, picture: model.picture(member.userId),
                        detail: member.blocked ? "Blocked" : member.verified ? "Safety number verified" : nil
                    )
                }
                .buttonStyle(.plain)
            }
        }
    }

    private var changes: some View {
        Section {
            Button("Add People", systemImage: "person.badge.plus") { adding = true }
            Button("Rename", systemImage: "pencil") {
                name = conversation.title
                renaming = true
            }
            PhotosPicker(selection: $picked, matching: .images) { Label("Change Picture", systemImage: "photo") }
            if model.picture(conversation.id) != nil {
                Button("Remove Picture", systemImage: "trash") {
                    act { try await client.setGroupPicture(conversationId: conversation.id, image: nil, mime: "") }
                }
            }
        }
    }

    @ViewBuilder
    private var endings: some View {
        if group, active {
            Section {
                Button("Leave Group", systemImage: "rectangle.portrait.and.arrow.right", role: .destructive) { leaving = true }
                    .listItemTint(.red)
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
            Section {
                Button("Delete Chat", systemImage: "trash", role: .destructive) { deleting = true }
                    .listItemTint(.red)
                    .deletingChat(conversation, $deleting) {
                        act(then: gone) { try client.forget(conversationId: conversation.id) }
                    }
            }
        }
        if let person {
            Section {
                if person.blocked {
                    Button("Unblock", systemImage: "hand.raised.slash") { act { try await client.unblock(userId: person.userId) } }
                } else {
                    Button("Block", systemImage: "hand.raised", role: .destructive) { blocking = true }
                        .listItemTint(.red)
                        .confirmationDialog("Block \(person.username)?", isPresented: $blocking, titleVisibility: .visible) {
                            Button("Block", role: .destructive) { act(then: gone) { try await client.block(userId: person.userId) } }
                        } message: {
                            Text("They can't message or call you, and they aren't told. You can unblock them in Account, under Blocked People.")
                        }
                }
                Button("Report…", systemImage: "exclamationmark.bubble", role: .destructive) {
                    dismiss()
                    onReport(person)
                }
                .listItemTint(.red)
            }
        }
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

/// A picture over a word, on a tile.
private struct QuickLabel: View {
    let name: String
    let image: String

    init(_ name: String, _ image: String) { (self.name, self.image) = (name, image) }

    var body: some View {
        VStack(spacing: 6) {
            Image(systemName: image).font(.title3).frame(height: 24)
            Text(name).font(.caption)
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 10)
        .background(Color(.secondarySystemGroupedBackground), in: .rect(cornerRadius: 12))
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
        List {
            if !blocked.isEmpty {
                Section {
                    ForEach(blocked, id: \.userId) { person in
                        HStack {
                            PersonLabel(name: person.username, initial: person.username, picture: model.picture(person.userId))
                            Button("Unblock") { unblock(person) }.buttonStyle(.borderless).disabled(busy != nil)
                        }
                    }
                } footer: {
                    if let error { ErrorText(error) } else { Text("They can't message or call you, and they aren't told.") }
                }
            }
        }
        .overlay {
            if loaded, blocked.isEmpty {
                ContentUnavailableView(
                    "Nobody's Blocked", systemImage: "hand.raised",
                    description: Text("People you block can't message or call you, and they aren't told.")
                )
            }
        }
        .navigationTitle("Blocked People")
        .navigationBarTitleDisplayMode(.inline)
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
            Avatar(name: initial, size: 36, picture: picture)
            VStack(alignment: .leading, spacing: 1) {
                Text(name).font(.look(16, .semibold)).foregroundStyle(.ink)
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
        List {
            ForEach(people, id: \.userId) { person in
                Section {
                    Text((try? client.safetyNumber(userId: person.userId)) ?? "Unknown")
                        .font(.body.monospaced())
                        .textSelection(.enabled)
                    Toggle("They're the Same", isOn: Binding { verified.contains(person.userId) } set: { on in
                        guard (try? client.setVerified(userId: person.userId, verified: on)) != nil else { return }
                        if on { verified.insert(person.userId) } else { verified.remove(person.userId) }
                        onChanged()
                    })
                } header: {
                    Text(person.username).textCase(nil)
                } footer: {
                    if person.userId == people.last?.userId {
                        Text("Compare these in person or on a call. If they're the same on both sides, nobody is in between.")
                    }
                }
            }
        }
        .navigationTitle(people.count == 1 ? "Safety Number" : "Safety Numbers")
        .navigationBarTitleDisplayMode(.inline)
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

    private var typed: String { tidy(search) }
    private var groupName: String { name.trimmingCharacters(in: .whitespacesAndNewlines) }

    /// What's typed, if it could be someone who isn't in the list.
    private var stranger: String? {
        isUsername(typed) && !others.contains(typed) && !known.contains { $0.username == typed } ? typed : nil
    }

    var body: some View {
        NavigationStack {
            Form {
                if named { Section { TextField("Group Name", text: $name) } }
                Section {
                    TextField(known.isEmpty ? "Their Username" : "Search or Type a Username", text: $search)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .submitLabel(.done)
                        .onSubmit(add)
                        .onChange(of: search) { error = nil }
                } footer: {
                    ErrorText(error)
                }
                Section("People") {
                    if let stranger {
                        Button(action: add) {
                            HStack {
                                PersonLabel(name: "Add @\(stranger)", initial: stranger, picture: nil)
                                Image(systemName: "plus.circle").font(.title3).foregroundStyle(.tint)
                            }
                        }
                        .buttonStyle(.plain)
                    }
                    ForEach(others.filter(fits), id: \.self) { row($0, picture: nil) }
                    ForEach(known.filter { fits($0.username) }, id: \.userId) { row($0.username, picture: model.picture($0.userId)) }
                }
            }
            .disabled(busy)
            .navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() }.disabled(busy) }
                ToolbarItem(placement: .confirmationAction) {
                    if busy {
                        ProgressView()
                    } else {
                        Button(ticked.count > 1 ? "\(action) (\(ticked.count))" : action, action: submit)
                            .disabled(ticked.isEmpty || (named && groupName.isEmpty))
                    }
                }
            }
        }
        .interactiveDismissDisabled(busy)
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
        .buttonStyle(.plain)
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
                self.error = error.text
            }
            busy = false
        }
    }
}
