import SwiftUI

/// Tell whoever runs the server about someone.
struct ReportView: View {
    struct Subject: Identifiable {
        let person: Person
        /// The message it's about, if any.
        var message: Message?
        var id: String { message?.id ?? person.userId }
    }

    private static let reasons = [
        "Spam or a scam", "Harassment or threats", "Sexual content I didn't want", "Harming a child", "Something else illegal", "Other",
    ]

    let client: TetherClient
    let subject: Subject
    let onBlocked: () -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var reason = reasons[0]
    @State private var details = ""
    @State private var include = true
    @State private var block = true
    @State private var busy = false
    @State private var error: String?
    @State private var sent = false

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    Picker("Reason", selection: $reason) { ForEach(Self.reasons, id: \.self) { Text($0) } }
                    TextField("Details (Optional)", text: $details, axis: .vertical).lineLimit(2...6)
                }
                Section {
                    if let message = subject.message {
                        Toggle("Include This Message", isOn: $include)
                        if include { Text(message.preview(full: true)).foregroundStyle(.secondary).lineLimit(4) }
                    }
                    if !subject.person.blocked { Toggle("Block \(subject.person.username)", isOn: $block) }
                } footer: {
                    VStack(alignment: .leading, spacing: 8) {
                        Text("""
                        Goes to the people who run this Tether server, with your username. They can't read your \
                        conversations, only what you send here. \(subject.person.username) isn't told.
                        """)
                        ErrorText(error)
                    }
                }
            }
            .disabled(busy)
            .navigationTitle("Report \(subject.person.username)")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() }.disabled(busy) }
                ToolbarItem(placement: .confirmationAction) { Button("Send", action: send).disabled(busy) }
            }
            .alert("Report Sent", isPresented: $sent) {
                Button("OK") {
                    dismiss()
                    if block { onBlocked() }
                }
            }
        }
        .interactiveDismissDisabled(busy)
    }

    private func send() {
        busy = true
        error = nil
        let shown = include ? subject.message.map { [$0.preview(full: true)] } ?? [] : []
        let note = details.trimmingCharacters(in: .whitespacesAndNewlines)
        Task {
            do {
                // Blocked first: that can be repeated, and a report shouldn't be sent twice.
                if block, !subject.person.blocked { try await client.block(userId: subject.person.userId) }
                try await client.report(
                    userId: subject.person.userId, reason: note.isEmpty ? reason : "\(reason): \(note)", messages: shown
                )
                sent = true
            } catch {
                self.error = error.text
            }
            busy = false
        }
    }
}

/// Delete the account, after typing its username.
struct DeleteAccountView: View {
    let client: TetherClient
    @Environment(AppModel.self) private var model
    @State private var typed = ""
    @State private var busy = false
    @State private var error: String?

    var body: some View {
        let username = client.account().username
        Form {
            Section {
                TextField("Your Username", text: $typed)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
            } header: {
                Text("Type \(username) to delete your account").textCase(nil)
            } footer: {
                Text("""
                This can't be undone. Your account, its backup and the files you sent are deleted from the server, all \
                your devices are signed out, and everything in Tether on this \(UIDevice.current.model) is erased. \
                People keep the messages you already sent them.
                """)
            }
            Section {
                Button(busy ? "Deleting…" : "Delete Account", role: .destructive) {
                    busy = true
                    error = nil
                    Task {
                        do { try await model.deleteAccount(username: username) } catch { self.error = error.text }
                        busy = false
                    }
                }
                .disabled(typed.trimmingCharacters(in: .whitespaces).lowercased() != username)
            } footer: {
                ErrorText(error)
            }
        }
        .disabled(busy)
        .navigationTitle("Delete Account")
        .navigationBarTitleDisplayMode(.inline)
        .interactiveDismissDisabled(busy)
    }
}
