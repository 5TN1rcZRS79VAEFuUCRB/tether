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
    @FocusState private var focused: Bool

    var body: some View {
        Page("Report \(subject.person.username)", .cancel, busy: busy) {
            Rows {
                Bunch("What's Wrong") {
                    ForEach(Self.reasons, id: \.self) { Choice(title: $0, value: $0, chosen: $reason) }
                }
                TextField("Details (Optional)", text: $details, axis: .vertical)
                    .lineLimit(2...6)
                    .padding(.vertical, 10)
                    .focused($focused)
                    .modifier(Field(focused: focused))
                Bunch {
                    if let message = subject.message {
                        Toggle(isOn: $include) { RowWords("Include This Message", detail: include ? message.preview(full: true) : nil).lineLimit(4) }
                    }
                    if !subject.person.blocked { Toggle(isOn: $block) { Text("Block \(subject.person.username)") } }
                } note: {
                    VStack(alignment: .leading, spacing: 8) {
                        Text("""
                        Goes to the people who run this Tether server, with your username. They can't read your \
                        conversations, only what you send here. \(subject.person.username) isn't told.
                        """)
                        ErrorText(error)
                    }
                }
                .toggleStyle(.row)
            }
        } foot: {
            MainButton(title: "Send", busy: busy, action: send)
        }
        .window()
        .alert("Report Sent", isPresented: $sent) {
            Button("OK") {
                dismiss()
                if block { onBlocked() }
            }
        }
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
    @FocusState private var focused: Bool

    var body: some View {
        let username = client.account().username
        Page("Delete Account", .back, busy: busy) {
            Rows {
                VStack(alignment: .leading, spacing: 12) {
                    Text("""
                    This can't be undone. Your account, its backup and the files you sent are deleted from the server, all \
                    your devices are signed out, and everything in Tether on this \(UIDevice.current.model) is erased. \
                    People keep the messages you already sent them.
                    """)
                    Text("Type \(username) to delete your account.").foregroundStyle(.dim).padding(.top, 6)
                    TextField("Your Username", text: $typed)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .focused($focused)
                        .modifier(Field(focused: focused))
                    ErrorText(error)
                }
            }
        } foot: {
            Button(busy ? "Deleting…" : "Delete Account", role: .destructive) {
                busy = true
                error = nil
                Task {
                    do { try await model.deleteAccount(username: username) } catch { self.error = error.text }
                    busy = false
                }
            }
            .buttonStyle(.red(wide: true))
            .disabled(busy || typed.trimmingCharacters(in: .whitespaces).lowercased() != username)
        }
    }
}
