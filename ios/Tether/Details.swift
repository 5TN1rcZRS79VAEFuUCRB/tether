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

    private var group: Bool { conversation.kind == .group }
    private var active: Bool { conversation.state == .active }
    private var person: Person? { group ? nil : conversation.members.first }

    var body: some View {
        NavigationStack {
            List {
                Section {
                    VStack(spacing: 12) {
                        Avatar(name: conversation.title, size: 96, picture: model.picture(conversation.pictureId))
                        Text(conversation.title).font(.title2.weight(.semibold)).multilineTextAlignment(.center)
                        if let error { ErrorText(error).font(.footnote) }
                    }
                    .frame(maxWidth: .infinity)
                    .listRowBackground(Color.clear)
                }
                Section {
                    if conversation.muted {
                        Button("Unmute", systemImage: "bell") { mute(false) }
                    } else {
                        Menu { MuteChoices { mute(true, until: $0) } } label: { Label("Mute", systemImage: "bell.slash") }
                    }
                } footer: {
                    if let note = conversation.mutedNote { Text("\(note). Calls still ring.") }
                }
                if group { people }
                if group, active { changes }
                Section {
                    NavigationLink {
                        SafetyNumbersView(client: client, people: conversation.members, onChanged: onChanged)
                    } label: {
                        Label(group ? "Safety Numbers" : "Safety Number", systemImage: "checkmark.shield")
                    }
                }
                endings
            }
            .disabled(busy)
            .navigationTitle("Details")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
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

    private var people: some View {
        Section("People") {
            let me = client.account()
            PersonLabel(name: "You", initial: me.username, picture: model.picture(me.userId))
            ForEach(conversation.members, id: \.userId) { member in
                Button { message(member) } label: {
                    PersonLabel(
                        name: member.username, initial: member.username, picture: model.picture(member.userId),
                        detail: member.verified ? "Safety number verified" : nil
                    )
                }
                .buttonStyle(.plain)
                .accessibilityHint("Opens your chat")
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
                    .confirmationDialog("Leave \(conversation.title)?", isPresented: $leaving, titleVisibility: .visible) {
                        Button("Leave", role: .destructive) {
                            act(then: gone) { try await client.leave(conversationId: conversation.id) }
                        }
                    } message: {
                        Text("You won't get its messages any more. Someone in it can add you back.")
                    }
            }
        }
        if let person {
            Section {
                if person.blocked {
                    Button("Unblock", systemImage: "hand.raised.slash") { act { try await client.unblock(userId: person.userId) } }
                } else {
                    Button("Block", systemImage: "hand.raised", role: .destructive) { blocking = true }
                        .confirmationDialog("Block \(person.username)?", isPresented: $blocking, titleVisibility: .visible) {
                            Button("Block", role: .destructive) { act(then: gone) { try await client.block(userId: person.userId) } }
                        } message: {
                            Text("They can't message or call you, and they aren't told.")
                        }
                }
                Button("Report…", systemImage: "exclamationmark.bubble", role: .destructive) {
                    dismiss()
                    onReport(person)
                }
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

struct PersonLabel: View {
    let name: String
    let initial: String
    let picture: UIImage?
    var detail: String?

    var body: some View {
        HStack(spacing: 12) {
            Avatar(name: initial, size: 36, picture: picture)
            VStack(alignment: .leading) {
                Text(name)
                if let detail { Text(detail).font(.caption).foregroundStyle(.secondary) }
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

/// People to tick, and a box for usernames that aren't among them; for a new
/// group, its name too.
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
    @State private var others = ""
    @State private var busy = false
    @State private var error: String?

    private var chosen: [String] {
        let typed = others.lowercased().split { $0.isWhitespace || $0 == "," }.map { String($0.drop { $0 == "@" }) }
        return ticked.union(typed.filter { !$0.isEmpty }).sorted()
    }

    private var groupName: String { name.trimmingCharacters(in: .whitespacesAndNewlines) }

    var body: some View {
        NavigationStack {
            Form {
                if named { Section { TextField("Group Name", text: $name) } }
                if !known.isEmpty {
                    Section("People") {
                        ForEach(known, id: \.userId) { person in
                            let on = ticked.contains(person.username)
                            Button {
                                if on { ticked.remove(person.username) } else { ticked.insert(person.username) }
                            } label: {
                                HStack {
                                    PersonLabel(name: person.username, initial: person.username, picture: model.picture(person.userId))
                                    Image(systemName: on ? "checkmark.circle.fill" : "circle")
                                        .font(.title3)
                                        .foregroundStyle(on ? AnyShapeStyle(.tint) : AnyShapeStyle(.tertiary))
                                }
                            }
                            .buttonStyle(.plain)
                            .accessibilityAddTraits(on ? .isSelected : [])
                        }
                    }
                }
                Section {
                    TextField(known.isEmpty ? "Usernames" : "Other Usernames", text: $others)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                } footer: {
                    VStack(alignment: .leading, spacing: 8) {
                        Text("Separated by spaces.")
                        ErrorText(error)
                    }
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
                        Button(action, action: submit).disabled(chosen.isEmpty || (named && groupName.isEmpty))
                    }
                }
            }
        }
        .interactiveDismissDisabled(busy)
        .task {
            known = await peopleYouKnow(client, without: without)
        }
    }

    private func submit() {
        busy = true
        error = nil
        Task {
            do {
                try await onDone(groupName, chosen)
                dismiss()
            } catch {
                self.error = error.text
            }
            busy = false
        }
    }
}
