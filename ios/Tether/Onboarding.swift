import SwiftUI

struct OnboardingView: View {
    @Environment(\.mine) private var mine

    var body: some View {
        NavigationStack {
            VStack(spacing: 10) {
                Spacer()
                Image("drawn-name")
                    .resizable()
                    .scaledToFit()
                    .frame(maxWidth: 250)
                    .accessibilityLabel("Tether")
                    .accessibilityAddTraits(.isHeader)
                    .padding(.bottom, 14)
                Text("Messages and calls only the people in them can read.")
                    .font(.look(17))
                    .multilineTextAlignment(.center)
                    .foregroundStyle(.dim)
                Spacer()
                NavigationLink { SignUpView() } label: { Text("Create an Account") }.buttonStyle(.tinted(wide: true))
                NavigationLink { LinkView() } label: { Text("I Already Have One") }.buttonStyle(.quiet(wide: true))
                NavigationLink { RestoreView() } label: {
                    Text("Restore with Recovery Key")
                        .font(.look(15, .medium, like: .subheadline))
                        .foregroundStyle(.dim)
                        .frame(maxWidth: .infinity, minHeight: 44)
                        .contentShape(.rect)
                }
                .buttonStyle(.dims)
            }
            .padding(.horizontal, 24)
            .padding(.bottom, 12)
            .frame(maxWidth: 480)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(.side)
            .ownHead()
        }
        .environment(\.ground, .page)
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
        Page("Create an Account", .back, busy: busy) {
            Rows {
                VStack(alignment: .leading, spacing: 10) {
                    UsernameField(username: $username)
                        .submitLabel(.go)
                        .onSubmit(submit)
                        .focused($focused)
                        .modifier(Field(ground: .up, focused: focused))
                    Text("People find you by it. \(usernameRule)")
                        .font(.look(14, like: .footnote))
                        .foregroundStyle(wrong ? .warned : .dim)
                    ErrorText(error)
                }
            }
        } foot: {
            VStack(spacing: 14) {
                Text("By creating an account, you agree to the [Terms of Use](https://github.com/5TN1rcZRS79VAEFuUCRB/tether/blob/main/TERMS.md). There's no tolerance for abuse or objectionable content, and you can block and report anyone.")
                    .font(.look(13, like: .footnote))
                    .foregroundStyle(.dim)
                    .tint(.linked)
                    .fixedSize(horizontal: false, vertical: true)
                MainButton(title: "Agree and Create Account", ready: isUsername(username), busy: busy, action: submit)
            }
        }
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
    @FocusState private var field: Written?

    private enum Written { case name, key }

    var body: some View {
        Page("Restore Account", .back, busy: busy) {
            Rows {
                VStack(alignment: .leading, spacing: 10) {
                    UsernameField(username: $username)
                        .focused($field, equals: .name)
                        .modifier(Field(ground: .up, focused: field == .name))
                    HStack(spacing: 0) {
                        Group {
                            if shown { TextField("Recovery Key", text: $key) } else { SecureField("Recovery Key", text: $key) }
                        }
                        .textInputAutocapitalization(.characters)
                        .autocorrectionDisabled()
                        .submitLabel(.go)
                        .onSubmit(submit)
                        .focused($field, equals: .key)
                        SignButton(shown ? "Hide Key" : "Show Key", shown ? .eyeOff : .eye, across: 20) { shown.toggle() }
                            .foregroundStyle(.dim)
                            .padding(.trailing, -12)
                    }
                    .modifier(Field(ground: .up, focused: field == .key))
                    Text("""
                    For when you've lost every device with Tether on it. Your chats come back, and the people in them add \
                    this \(UIDevice.current.model) as they come online. Any other device of yours is signed out.
                    """)
                    .font(.look(14, like: .footnote))
                    .foregroundStyle(.dim)
                    ErrorText(error)
                }
            }
        } foot: {
            MainButton(title: "Restore Account", ready: !username.isEmpty && !key.isEmpty, busy: busy, action: submit)
        }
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
        Page("Link This \(UIDevice.current.model)", .back) {
            Rows {
                Text("On a device that's already signed in, choose Link a Device in Tether's settings and enter this code.")
                VStack(spacing: 16) {
                    if let code {
                        Text(code)
                            .font(.title.monospaced())
                            .minimumScaleFactor(0.6)
                            .lineLimit(1)
                            .textSelection(.enabled)
                            .accessibilityIdentifier("link-code")
                        HStack(spacing: 10) {
                            Button("Copy", sign: .copy) { UIPasteboard.general.string = code }
                            ShareLink(item: code) { Label("Send to My Computer", sign: .share) }
                        }
                        .buttonStyle(.quiet(small: true))
                    } else if error == nil {
                        ProgressView()
                    } else {
                        ErrorText(error).multilineTextAlignment(.center)
                        Button("Get a New Code", sign: .rotateCw) { tries += 1 }.buttonStyle(.quiet())
                    }
                }
                .padding(20)
                .frame(maxWidth: .infinity, minHeight: 130)
                .background(.up, in: .rect(cornerRadius: 14))
                if code != nil {
                    HStack(spacing: 10) {
                        ProgressView().controlSize(.small)
                        Text("Waiting for the other device…")
                    }
                    .font(.look(14.5, like: .subheadline))
                    .foregroundStyle(.dim)
                }
            }
        }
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
        if let text { Text(text).foregroundStyle(.bad) }
    }
}
