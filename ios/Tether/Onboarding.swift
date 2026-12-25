import SwiftUI

struct OnboardingView: View {
    var body: some View {
        NavigationStack {
            VStack(spacing: 12) {
                Spacer()
                Image(systemName: "shield.fill")
                    .font(.system(size: 72))
                    .foregroundStyle(.tint)
                    .accessibilityHidden(true)
                Text("Tether").font(.largeTitle.bold())
                Text("Messages and calls only the people in them can read.")
                    .multilineTextAlignment(.center)
                    .foregroundStyle(.secondary)
                Spacer()
                NavigationLink { SignUpView() } label: { Text("Create an Account").frame(maxWidth: .infinity) }
                    .buttonStyle(.borderedProminent)
                NavigationLink { LinkView() } label: { Text("I Already Have One").frame(maxWidth: .infinity) }
                    .buttonStyle(.bordered)
                NavigationLink("Restore with Recovery Key") { RestoreView() }
                    .padding(.top, 8)
            }
            .controlSize(.large)
            .padding(24)
            .frame(maxWidth: 480)
        }
    }
}

/// What a username may be.
let usernameRule = "3 to 32 letters, numbers, dots or underscores, starting with a letter."

private struct UsernameField: View {
    @Binding var username: String

    var body: some View {
        TextField("Username", text: $username)
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            .onChange(of: username) {
                let tidy = username.lowercased().filter { !$0.isWhitespace }
                if tidy != username { username = tidy }
            }
    }
}

private struct SignUpView: View {
    @Environment(AppModel.self) private var model
    @State private var username = ""
    @State private var busy = false
    @State private var error: String?
    @FocusState private var focused: Bool

    /// Long enough to tell that it won't do.
    private var wrong: Bool { username.count >= 3 && !isUsername(username) }

    var body: some View {
        Form {
            Section {
                UsernameField(username: $username).submitLabel(.go).onSubmit(submit).focused($focused)
            } footer: {
                Text("People find you by it. \(usernameRule)").foregroundStyle(wrong ? AnyShapeStyle(.red) : AnyShapeStyle(.secondary))
            }
            Section {
                Button(busy ? "Creating…" : "Agree and Create Account", action: submit).disabled(!isUsername(username))
            } footer: {
                VStack(alignment: .leading, spacing: 8) {
                    Text("By creating an account, you agree to the [Terms of Use](https://github.com/5TN1rcZRS79VAEFuUCRB/tether/blob/main/TERMS.md). There's no tolerance for abuse or objectionable content, and you can block and report anyone.")
                    ErrorText(error)
                }
            }
        }
        .disabled(busy)
        .navigationTitle("Create an Account")
        .navigationBarTitleDisplayMode(.inline)
        // Ready to type.
        .onAppear { focused = true }
        .onChange(of: username) { error = nil }
    }

    private func submit() {
        guard !busy, isUsername(username) else { return }
        busy = true
        error = nil
        Task {
            do { try await model.signUp(username: username) } catch { self.error = error.text }
            busy = false
        }
    }
}

private struct RestoreView: View {
    @Environment(AppModel.self) private var model
    @State private var username = ""
    @State private var key = ""
    /// Long, and typed off paper: you can look at what you have so far.
    @State private var shown = false
    @State private var busy = false
    @State private var error: String?

    var body: some View {
        Form {
            Section {
                UsernameField(username: $username)
                HStack {
                    Group {
                        if shown { TextField("Recovery Key", text: $key) } else { SecureField("Recovery Key", text: $key) }
                    }
                    .textInputAutocapitalization(.characters)
                    .autocorrectionDisabled()
                    .submitLabel(.go)
                    .onSubmit(submit)
                    Button(shown ? "Hide Key" : "Show Key", systemImage: shown ? "eye.slash" : "eye") { shown.toggle() }
                        .labelStyle(.roomyIcon(10))
                        .buttonStyle(.borderless)
                }
            } footer: {
                Text("""
                For when you've lost every device with Tether on it. Your chats come back, and the people in them add \
                this \(UIDevice.current.model) as they come online. Any other device of yours is signed out.
                """)
            }
            Section {
                Button(busy ? "Restoring…" : "Restore Account", action: submit)
                    .disabled(username.isEmpty || key.isEmpty)
            } footer: {
                ErrorText(error)
            }
        }
        .disabled(busy)
        .navigationTitle("Restore Account")
        .navigationBarTitleDisplayMode(.inline)
    }

    private func submit() {
        guard !busy, !username.isEmpty, !key.isEmpty else { return }
        busy = true
        error = nil
        Task {
            do { try await model.restore(username: username, recoveryKey: key) } catch { self.error = error.text }
            busy = false
        }
    }
}

private struct LinkView: View {
    @Environment(AppModel.self) private var model
    @State private var code: String?
    @State private var error: String?
    /// How many codes were asked for: one that ran out makes way for the next.
    @State private var tries = 0

    var body: some View {
        Form {
            Section {
                if let code {
                    Text(code).font(.title.monospaced()).frame(maxWidth: .infinity).textSelection(.enabled).accessibilityIdentifier("link-code")
                    Button("Copy") { UIPasteboard.general.string = code }
                    ShareLink("Send to My Computer", item: code)
                } else if error == nil {
                    ProgressView().frame(maxWidth: .infinity)
                } else {
                    Button("Get a New Code") { tries += 1 }
                }
            } header: {
                Text("On a device that's already signed in, choose Link a Device in Tether's settings and enter this code.").textCase(nil)
            } footer: {
                if let error { ErrorText(error) } else if code != nil { Text("Waiting for the other device…") }
            }
        }
        .navigationTitle("Link This \(UIDevice.current.model)")
        .navigationBarTitleDisplayMode(.inline)
        .task(id: tries) {
            code = nil
            error = nil
            do {
                let pending = try await model.startLinking()
                code = pending.code()
                try await model.finishLinking(pending)
            } catch {
                guard !Task.isCancelled else { return }
                code = nil
                self.error = error.text
            }
        }
    }
}

struct ErrorText: View {
    let text: String?

    init(_ text: String?) {
        self.text = text
    }

    var body: some View {
        if let text { Text(text).foregroundStyle(.red) }
    }
}
