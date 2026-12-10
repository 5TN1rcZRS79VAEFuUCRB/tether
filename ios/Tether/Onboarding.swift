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

    var body: some View {
        Form {
            Section {
                UsernameField(username: $username).submitLabel(.go).onSubmit(submit)
            } footer: {
                Text("Others find you by this. Letters, numbers, . _ -")
            }
            Section {
                Button(busy ? "Creating…" : "Agree and Create Account", action: submit).disabled(username.isEmpty)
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
    }

    private func submit() {
        guard !busy, !username.isEmpty else { return }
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
    @State private var busy = false
    @State private var error: String?

    var body: some View {
        Form {
            Section {
                UsernameField(username: $username)
                SecureField("Recovery Key", text: $key)
                    .textInputAutocapitalization(.characters)
                    .autocorrectionDisabled()
                    .submitLabel(.go)
                    .onSubmit(submit)
            } footer: {
                Text("""
                Use this if you've lost every device with Tether on it. Your conversations come back, and the people \
                in them add this \(UIDevice.current.model) back as they come online. Any other device still signed in to your account is \
                signed out.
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

    var body: some View {
        Form {
            Section {
                if let code {
                    Text(code).font(.title.monospaced()).frame(maxWidth: .infinity).textSelection(.enabled).accessibilityIdentifier("link-code")
                    Button("Copy") { UIPasteboard.general.string = code }
                    ShareLink("Send to My Computer", item: code)
                } else if error == nil {
                    ProgressView().frame(maxWidth: .infinity)
                }
            } header: {
                Text("On a device that's already signed in, choose Link a Device and enter this code.").textCase(nil)
            } footer: {
                if let error { ErrorText(error) } else if code != nil { Text("Waiting for the other device…") }
            }
        }
        .navigationTitle("Link This \(UIDevice.current.model)")
        .navigationBarTitleDisplayMode(.inline)
        .task {
            do {
                let pending = try await model.startLinking()
                code = pending.code()
                try await model.finishLinking(pending)
            } catch {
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
