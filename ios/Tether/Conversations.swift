import SwiftUI

struct ConversationsView: View {
    let client: TetherClient
    @Environment(AppModel.self) private var model
    @State private var conversations: [Conversation] = []
    /// The conversation that's open: beside the list on an iPad, over it on an iPhone.
    @State private var open: String?
    @State private var columns = NavigationSplitViewVisibility.all
    @State private var sheet: Sheet?

    private enum Sheet: String, Identifiable {
        case new, link, account
        var id: String { rawValue }
    }

    var body: some View {
        NavigationSplitView(columnVisibility: $columns) {
            List(conversations, id: \.id, selection: $open) { conversation in
                NavigationLink(value: conversation.id) { ConversationRow(conversation: conversation, isOpen: open == conversation.id) }
            }
            .listStyle(.plain)
            .overlay {
                if conversations.isEmpty {
                    ContentUnavailableView(
                        "No Conversations",
                        systemImage: "bubble.left.and.bubble.right",
                        description: Text("Start one with the New Chat button.")
                    )
                }
            }
            .navigationTitle("Tether")
            .toolbar {
                ToolbarItem(placement: .topBarLeading) {
                    Menu {
                        Button("Link a Device", systemImage: "laptopcomputer.and.iphone") { sheet = .link }
                        Button("Account", systemImage: "person.crop.circle") { sheet = .account }
                    } label: {
                        Label("Menu", systemImage: "ellipsis.circle")
                    }
                }
                ToolbarItem(placement: .topBarTrailing) {
                    Button("New Chat", systemImage: "square.and.pencil") { sheet = .new }
                }
            }
        } detail: {
            if let open {
                // Not in a NavigationStack of its own: on an iPhone that's a
                // stack in the split view's, and it sometimes came up black.
                ChatView(client: client, id: open) { self.open = nil }.id(open)
            } else {
                ContentUnavailableView("Choose a Conversation", systemImage: "bubble.left.and.bubble.right")
            }
        }
        .navigationSplitViewStyle(.balanced)
        .task { await reload() }
        .onReceive(model.events) { _ in Task { await reload() } }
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
            case .new: NewChatView(client: client) { open = $0 }
            case .link: LinkDeviceView(client: client)
            case .account: AccountView(client: client)
            }
        }
    }

    private func reload() async {
        let client = client
        if let loaded = try? await offMain({ try client.conversations() }) { conversations = loaded }
    }
}

private struct ConversationRow: View {
    let conversation: Conversation
    /// Beside the list, on an iPad.
    let isOpen: Bool
    @Environment(AppModel.self) private var model

    private var unread: UInt32 { isOpen && model.active ? 0 : conversation.unread }

    private var subtitle: String {
        switch conversation.state {
        case .request: "Wants to message you"
        case .left: "You left"
        case .active: conversation.lastMessage ?? ""
        }
    }

    var body: some View {
        HStack(spacing: 12) {
            Avatar(name: conversation.title, size: 48, picture: model.picture(conversation.pictureId))
            VStack(alignment: .leading) {
                Text(conversation.title).font(.headline.weight(unread > 0 ? .bold : .medium))
                if !subtitle.isEmpty { Text(subtitle).font(.subheadline).foregroundStyle(.secondary) }
            }
            .lineLimit(1)
            Spacer()
            if unread > 0 {
                Text("\(unread)")
                    .font(.caption.bold())
                    .foregroundStyle(.white)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 3)
                    .background(.tint, in: .capsule)
                    .accessibilityLabel("\(unread) unread")
            }
        }
    }
}

extension Conversation {
    /// Whose picture it shows: the group's own, or the other person's.
    var pictureId: String? { kind == .group ? id : members.first?.userId }
}

/// Their picture, or a coloured circle with an initial (the colour comes from the name).
struct Avatar: View {
    let name: String
    let size: CGFloat
    let picture: UIImage?

    private static let palette: [Color] = [.blue, .red, .green, .orange, .purple, .pink, .teal]

    var body: some View {
        Group {
            if let picture {
                Image(uiImage: picture).resizable().scaledToFill()
            } else {
                let color = Self.palette[name.unicodeScalars.reduce(0) { ($0 * 31 + Int($1.value)) % 9973 } % Self.palette.count]
                color.overlay {
                    Text(name.first?.uppercased() ?? "?")
                        .font(.system(size: size * 0.45, weight: .semibold))
                        .foregroundStyle(.white)
                }
            }
        }
        .frame(width: size, height: size)
        .clipShape(.circle)
        .accessibilityHidden(true)
    }
}

private struct NewChatView: View {
    let client: TetherClient
    let onStarted: (String) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var username = ""
    @State private var busy = false
    @State private var error: String?

    var body: some View {
        EntrySheet(title: "New Chat", action: "Start", ready: !username.isEmpty, busy: busy, submit: submit) {
            Section {
                TextField("Their Username", text: $username)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .submitLabel(.go)
                    .onSubmit(submit)
            } footer: {
                ErrorText(error)
            }
        }
    }

    private func submit() {
        let wanted = username.trimmingCharacters(in: .whitespaces).lowercased()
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

private struct LinkDeviceView: View {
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
                    Text("On the new device, choose to link it to your account, then type the 12-digit code it shows.")
                    ErrorText(error)
                }
            }
        }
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
