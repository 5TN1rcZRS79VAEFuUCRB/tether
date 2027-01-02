import SwiftUI

struct OnboardingView: View {
    @Environment(AppModel.self) private var model
    /// Another one than Tether's own.
    @State private var server: FoundServer?

    private var url: String { server?.url ?? model.serverURL }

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
                NavigationLink { SignUpView(server: url, inviteOnly: server?.inviteOnly == true) } label: { Text("Create an Account") }
                    .buttonStyle(.tinted(wide: true))
                NavigationLink { LinkView(server: url) } label: { Text("I Already Have One") }.buttonStyle(.quiet(wide: true))
                NavigationLink { RestoreView(server: url) } label: { Quiet { Text("Restore with Recovery Key") } }.buttonStyle(.dims)
                NavigationLink { AnotherServerView(chosen: $server) } label: {
                    Quiet {
                        if let server {
                            HStack(spacing: 0) {
                                Text("Server: ")
                                Text(server.name).font(.look(15, .semibold, like: .subheadline)).foregroundStyle(.ink).truncationMode(.middle)
                                Image(sign: .pencil).across(15).padding(.leading, 8)
                            }
                            .lineLimit(1)
                            .accessibilityElement(children: .ignore)
                            .accessibilityLabel("Server: \(server.name)")
                            .accessibilityHint("Change")
                        } else {
                            Text("Use Another Server")
                        }
                    }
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

/// Something to do that few people are here for.
private struct Quiet<Words: View>: View {
    @ViewBuilder let words: Words

    var body: some View {
        words
            .font(.look(15, .medium, like: .subheadline))
            .foregroundStyle(.dim)
            .frame(maxWidth: .infinity, minHeight: 44)
            .contentShape(.rect)
    }
}

/// Not everybody is on Tether's own server: here they type the address of
/// theirs.
private struct AnotherServerView: View {
    @Binding var chosen: FoundServer?
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @Environment(\.mine) private var mine
    @State private var address: String
    @State private var found: FoundServer?
    @State private var error: String?
    /// Whoever typed it is done, and waits.
    @State private var going = false
    @FocusState private var focused: Bool

    init(chosen: Binding<FoundServer?>) {
        _chosen = chosen
        _address = State(initialValue: chosen.wrappedValue?.name ?? "")
    }

    private var looking: Bool { found == nil && error == nil && isServerAddress(typed: address) }

    var body: some View {
        Page("Server", .back) {
            Rows {
                VStack(alignment: .leading, spacing: 10) {
                    HStack(spacing: 10) {
                        TextField("The server's address", text: $address, prompt: Text(verbatim: "chat.example.org").foregroundStyle(.dim))
                            .keyboardType(.URL)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                            .submitLabel(.go)
                            .onSubmit { if let found { use(found) } else { going = looking } }
                            .focused($focused)
                            // With a prompt of its own, a screen reader would only hear that.
                            .accessibilityLabel("The server's address")
                        if looking { ProgressView().controlSize(.small) }
                    }
                    .modifier(Field(ground: .up, focused: focused))
                    Group {
                        Group {
                            if let found {
                                KindOf(server: found).foregroundStyle(mine.line).padding(.bottom, 6)
                            } else {
                                if let error { ErrorText(error) }
                                Text("Most people are on Tether's own server. If you or somebody you know runs another one, type its address.")
                            }
                        }
                        .transition(.opacity)
                        Text("You can only talk to people who are on the same server.")
                    }
                    .font(.look(14, like: .footnote))
                    .foregroundStyle(.dim)
                }
                .animation(.snappy(duration: 0.25), value: found)
                .animation(.snappy(duration: 0.25), value: error)
            }
        } foot: {
            VStack(spacing: 10) {
                if chosen != nil { Button("Use Tether's Own Server") { use(nil) }.buttonStyle(.quiet(wide: true)) }
                MainButton(title: "Use This Server", ready: found != nil, busy: going) { use(found) }
            }
        }
        // Ready to type.
        .onAppear { focused = true }
        .task(id: address) {
            (found, error, going) = (nil, nil, false)
            guard isServerAddress(typed: address) else { return }
            // They may still be typing.
            try? await Task.sleep(for: .seconds(0.5))
            guard !Task.isCancelled else { return }
            do {
                let server = try await findServer(typed: address)
                guard !Task.isCancelled else { return }
                found = server
                if going { use(server) }
            } catch {
                guard !Task.isCancelled else { return }
                (self.error, going) = (error.text, false)
            }
        }
    }

    private func use(_ server: FoundServer?) {
        chosen = server?.url == model.serverURL ? nil : server
        dismiss()
    }
}

/// Who may sign up on a server.
private struct KindOf: View {
    let server: FoundServer

    var body: some View {
        VStack(alignment: .leading, spacing: 7) {
            Label(server.inviteOnly ? "This is a private server" : "This is a public server", sign: server.inviteOnly ? .lockKeyhole : .globe)
                .font(.look(15, .medium, like: .subheadline))
            Group {
                if server.inviteOnly {
                    Text("To make an account there, you need an invite code from whoever runs it.")
                } else {
                    Text("Anyone can make an account there.")
                }
            }
            .foregroundStyle(.dim)
        }
        .accessibilityElement(children: .combine)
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
    let server: String
    @Environment(AppModel.self) private var model
    @State private var username = ""
    /// Only for servers that want one.
    @State private var code = ""
    @State private var asked: Bool
    @State private var busy = false
    @State private var error: String?
    /// It was the code that was wrong, or missing.
    @State private var aboutCode = false
    @FocusState private var field: Written?

    private enum Written { case name, code }

    init(server: String, inviteOnly: Bool) {
        self.server = server
        _asked = State(initialValue: inviteOnly)
    }

    /// Long enough to tell that it won't do.
    private var wrong: Bool { username.count >= 3 && !isUsername(username) }
    private var ready: Bool { isUsername(username) && !(asked && code.allSatisfy(\.isWhitespace)) }

    var body: some View {
        Page("Create an Account", .back, busy: busy) {
            Rows {
                VStack(alignment: .leading, spacing: 10) {
                    UsernameField(username: $username)
                        .submitLabel(asked ? .next : .go)
                        .onSubmit { if asked { field = .code } else { submit() } }
                        .focused($field, equals: .name)
                        .modifier(Field(ground: .up, focused: field == .name))
                    Text("People find you by it. \(usernameRule)")
                        .font(.look(14, like: .footnote))
                        .foregroundStyle(wrong ? .warned : .dim)
                    if !aboutCode { ErrorText(error) }
                    if asked { invited.transition(.opacity) }
                }
                .animation(.snappy(duration: 0.25), value: asked)
                .animation(.snappy(duration: 0.25), value: error)
            }
        } foot: {
            VStack(spacing: 14) {
                Text("By creating an account, you agree to the [Terms of Use](https://github.com/5TN1rcZRS79VAEFuUCRB/tether/blob/main/TERMS.md). There's no tolerance for abuse or objectionable content, and you can block and report anyone.")
                    .font(.look(13, like: .footnote))
                    .foregroundStyle(.dim)
                    .tint(.linked)
                    .fixedSize(horizontal: false, vertical: true)
                MainButton(title: "Agree and Create Account", ready: ready, busy: busy, action: submit)
            }
        }
        // Ready to type.
        .onAppear { field = .name }
        .onChange(of: username) { error = nil }
        .onChange(of: code) { error = nil }
    }

    private var invited: some View {
        VStack(alignment: .leading, spacing: 10) {
            TextField("Invite Code", text: $code)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .keyboardType(.asciiCapable)
                .submitLabel(.go)
                .onSubmit(submit)
                .focused($field, equals: .code)
                .modifier(Field(ground: .up, focused: field == .code))
                .onAppear { if aboutCode { field = .code } }
            Text("Your invite code for \(serverName(url: server)). It works once.")
                .font(.look(14, like: .footnote))
                .foregroundStyle(.dim)
            if aboutCode { ErrorText(error) }
        }
        .padding(.top, 8)
    }

    private func submit() {
        guard !busy, ready else { return }
        busy = true
        error = nil
        Task {
            do {
                try await model.signUp(on: server, username: username, inviteCode: asked ? code : nil)
            } catch {
                aboutCode = false
                if case TetherError.InviteNeeded = error { (aboutCode, asked, field) = (true, true, .code) }
                self.error = error.text
            }
            busy = false
        }
    }
}

private struct RestoreView: View {
    let server: String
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
            do { try await model.restore(on: server, username: username, recoveryKey: key) } catch { self.error = error.text }
            busy = false
        }
    }
}

private struct LinkView: View {
    let server: String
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
                let pending = try await model.startLinking(on: server)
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
