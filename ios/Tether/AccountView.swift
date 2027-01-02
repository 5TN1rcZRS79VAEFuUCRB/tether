import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

/// You, your devices, and how Tether looks and tells you about things.
struct AccountView: View {
    private enum Tab: String, CaseIterable {
        case you = "You", devices = "Devices", look = "Look", notifications = "Notifications"

        @MainActor var sign: Sign {
            switch self {
            case .you: .userRound
            case .devices: UIDevice.current.userInterfaceIdiom == .pad ? .tablet : .smartphone
            case .look: .palette
            case .notifications: .bell
            }
        }
    }

    let client: TetherClient
    @Environment(AppModel.self) private var model
    @Environment(\.mine) private var mine
    @State private var tab = Tab.you
    @State private var picked: PhotosPickerItem?
    @State private var busy = false
    @State private var error: String?
    @State private var newKey: NewKey?
    @State private var linking = false
    /// Empty until it's known, and with a server too old to say.
    @State private var devices: [Device] = []
    /// Bumped after a username change, to show the new one.
    @State private var renamed = 0

    var body: some View {
        let _ = renamed
        NavigationStack {
            VStack(spacing: 0) {
                tabs
                Page(tab.rawValue) {
                    switch tab {
                    case .you: Rows { you }
                    case .devices: Rows { yours }
                    case .look: LookSettings()
                    case .notifications: NotificationsView(client: client)
                    }
                }
            }
            .background(.up)
        }
        .window()
        // Out here because the recovery key's buttons come and go, and would
        // take the key along before it's been saved.
        .sheet(isPresented: $linking) { LinkDeviceView(client: client) }
        .task { await loadDevices() }
        // One linked or removed meanwhile changes who's in the chats.
        .onReceive(model.events) { event in
            if case .conversationsChanged = event { Task { await loadDevices() } }
        }
        .sheet(item: $newKey) { RecoveryKeyView(key: $0.id) }
        .onChange(of: newKey == nil) { model.showingKey = newKey != nil }
        .onChange(of: picked) {
            guard let picked else { return }
            self.picked = nil
            Task {
                if let data = try? await picked.loadTransferable(type: Data.self), let square = squarePicture(data) {
                    apply(square)
                } else {
                    error = "Couldn't read that picture."
                }
            }
        }
    }

    private var tabs: some View {
        HStack(spacing: 4) {
            ForEach(Tab.allCases, id: \.self) { each in
                Button { tab = each } label: {
                    VStack(spacing: 3) {
                        Image(sign: each.sign).across(21)
                        Text(each.rawValue).font(.look(12, .medium, like: .caption)).lineLimit(1).minimumScaleFactor(0.7)
                    }
                    .foregroundStyle(tab == each ? .ink : .dim)
                    .frame(maxWidth: .infinity, minHeight: 54)
                    .background(tab == each ? .higher : .clear, in: .rect(cornerRadius: 10))
                    .contentShape(.rect)
                }
                .buttonStyle(.dims)
                .accessibilityAddTraits(tab == each ? .isSelected : [])
            }
        }
        .frame(maxWidth: 620)
        .padding(10)
        .frame(maxWidth: .infinity)
        .background(.side)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("settings")
    }

    @ViewBuilder
    private var you: some View {
        let account = client.account()
        let picture = model.picture(account.userId)
        VStack(spacing: 12) {
            Ringed(name: account.username, size: 118, picture: picture, thick: 4, gap: 3)
                .overlay(alignment: .bottomTrailing) {
                    PhotosPicker(selection: $picked, matching: .images) {
                        Image(sign: .camera)
                            .across(19)
                            .foregroundStyle(mine.on)
                            .frame(width: 38, height: 38)
                            .background(mine.line, in: .circle)
                            .padding(3)
                            .background(.up, in: .circle)
                            .contentShape(.circle)
                    }
                    .buttonStyle(.dims)
                    .accessibilityLabel("Choose Picture")
                    .offset(x: 6, y: 4)
                }
            VStack(spacing: 2) {
                Text("@\(account.username)").font(.look(22, .title, like: .title2)).lineLimit(1).minimumScaleFactor(0.6)
                // Most people are on Tether's own.
                if let server = client.otherServer(usual: model.serverURL) {
                    Text("on \(server)")
                        .font(.look(15, like: .subheadline))
                        .foregroundStyle(.dim)
                        .multilineTextAlignment(.center)
                }
            }
            Text("Only the people you talk to can see your picture: it's end-to-end encrypted.")
                .font(.look(13.5, like: .footnote))
                .foregroundStyle(.dim)
                .multilineTextAlignment(.center)
            if picture != nil {
                Button("Remove Picture", role: .destructive) { apply(nil) }.buttonStyle(.quiet(small: true))
            }
            ErrorText(error).font(.look(14, like: .footnote))
        }
        .frame(maxWidth: .infinity)
        .disabled(busy)
        Bunch {
            NavigationLink {
                ChangeUsernameView(client: client, current: account.username) { renamed += 1 }
            } label: {
                Label("Change Username", sign: .pencil)
            }
            .buttonStyle(.row(goes: true))
            NavigationLink { YourEmojis() } label: { Label("Your Emojis", sign: .sticker) }.buttonStyle(.row(goes: true))
            ShareLink(item: client.invitation(usualServer: model.serverURL)) { Label("Invite a Friend", sign: .userRoundPlus) }.buttonStyle(.row)
            NavigationLink { BlockedView(client: client) } label: { Label("Blocked People", sign: .ban) }.buttonStyle(.row(goes: true))
        }
        RecoverySection(client: client, key: $newKey)
        Bunch("About") {
            Paper("Privacy Policy", "https://github.com/5TN1rcZRS79VAEFuUCRB/tether/blob/main/PRIVACY.md")
            Paper("Terms of Use", "https://github.com/5TN1rcZRS79VAEFuUCRB/tether/blob/main/TERMS.md")
            Paper("Contact", "mailto:tetrahydramine@proton.me")
            NavigationLink { CreditsView() } label: { Text("Credits") }.buttonStyle(.row(goes: true))
            RowWords("Server", value: serverName(url: account.serverUrl))
                .modifier(RowGround())
                .accessibilityElement(children: .combine)
            if let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String {
                RowWords("Version", value: version).modifier(RowGround()).accessibilityElement(children: .combine)
            }
        }
        Bunch {
            NavigationLink { DeleteAccountView(client: client) } label: { Label("Delete Account", sign: .trash2) }
                .buttonStyle(.row(.red, goes: true))
        }
    }

    @ViewBuilder
    private var yours: some View {
        Bunch {
            ForEach(devices, id: \.id) { device in
                DeviceRow(client: client, device: device) { Task { await loadDevices() } }
            }
            Button("Link a Device", sign: .plus) { linking = true }.buttonStyle(.row(.main))
        } note: {
            Text("Your chats and calls are on each of them.")
        }
        if !devices.isEmpty { Bunch { SignOutButton(client: client, alone: devices.count == 1) } }
    }

    private func loadDevices() async {
        if let loaded = try? await client.devices(), loaded != devices { devices = loaded }
    }

    private func apply(_ image: Data?) {
        busy = true
        error = nil
        Task {
            do { try await client.setPicture(image: image, mime: image == nil ? "" : "image/jpeg") } catch {
                self.error = error.text
            }
            busy = false
        }
    }
}

/// The middle square of a picture, upright, 256 pixels across, as a JPEG
/// (drawn afresh, so nothing like its location comes along).
func squarePicture(_ data: Data) -> Data? {
    guard let image = UIImage(data: data), image.size.width > 0, image.size.height > 0 else { return nil }
    let side: CGFloat = 256
    let scale = side / min(image.size.width, image.size.height)
    let size = CGSize(width: image.size.width * scale, height: image.size.height * scale)
    let format = UIGraphicsImageRendererFormat()
    format.scale = 1
    format.opaque = true
    return UIGraphicsImageRenderer(size: CGSize(width: side, height: side), format: format).jpegData(withCompressionQuality: 0.9) { context in
        UIColor.white.setFill()
        context.fill(CGRect(x: 0, y: 0, width: side, height: side))
        image.draw(in: CGRect(origin: CGPoint(x: (side - size.width) / 2, y: (side - size.height) / 2), size: size))
    }
}

private struct NewKey: Identifiable, Equatable {
    let id: String
}

/// The recovery key: set one up, replace it, or turn it off.
private struct RecoverySection: View {
    let client: TetherClient
    @Binding var key: NewKey?
    /// Nil while checking.
    @State private var on: Bool?
    @State private var busy = false
    @State private var error: String?
    @State private var replacing = false
    @State private var turningOff = false

    private var status: String {
        switch on {
        case nil:
            error == nil ? "Checking…" : ""
        case true?:
            "On. With your username and recovery key you can restore your account and conversations on a new device if you lose all of yours."
        case false?:
            "Off. If you lose every device with Tether on it, your account and conversations are gone. A recovery key lets you restore them on a new device."
        }
    }

    var body: some View {
        Bunch("Recovery Key") {
            if on == true {
                Button("Make a New Recovery Key", sign: .keyRound) { replacing = true }
                    .buttonStyle(.row)
                    .confirmationDialog(
                        "Your current recovery key stops working.", isPresented: $replacing, titleVisibility: .visible
                    ) {
                        Button("Make New Key", action: makeKey)
                    }
                Button("Turn Off", sign: .x, role: .destructive) { turningOff = true }
                    .buttonStyle(.row)
                    .confirmationDialog(
                        "If you then lose every device with Tether on it, your account and conversations can't be restored.",
                        isPresented: $turningOff, titleVisibility: .visible
                    ) {
                        Button("Turn Off Recovery Key", role: .destructive, action: turnOff)
                    }
            } else {
                Button("Set Up Recovery Key", sign: .keyRound, action: makeKey).buttonStyle(.row(.main)).disabled(on == nil)
            }
        } note: {
            VStack(alignment: .leading, spacing: 8) {
                if !status.isEmpty { Text(status) }
                ErrorText(error)
            }
        }
        .disabled(busy)
        .task {
            do { on = try await client.recoveryEnabled() } catch {
                self.error = "Couldn't check whether it's on: \(error.text)"
            }
        }
    }

    private func makeKey() {
        run("Couldn't set up a recovery key") {
            key = NewKey(id: try await client.setUpRecovery())
            on = true
        }
    }

    private func turnOff() {
        run("Couldn't turn it off") {
            try await client.turnOffRecovery()
            on = false
        }
    }

    private func run(_ failure: String, _ work: @escaping () async throws -> Void) {
        busy = true
        error = nil
        Task {
            do { try await work() } catch { self.error = "\(failure): \(error.text)" }
            busy = false
        }
    }
}

/// A new recovery key, shown once, until it's been saved.
private struct RecoveryKeyView: View {
    let key: String
    @Environment(\.dismiss) private var dismiss
    @State private var copied = false

    /// Two lines of four groups, rather than wherever it happens to wrap.
    private var lines: String {
        let groups = key.split(separator: "-")
        return [groups.prefix(4), groups.dropFirst(4)].map { $0.joined(separator: "-") }.joined(separator: "\n")
    }

    var body: some View {
        Page("Your Recovery Key", .none) {
            Rows {
                Text("""
                Write it down, or keep it in a password manager: it's shown only this once. With it and your username, \
                anyone can take over your account, so keep it private.
                """)
                .foregroundStyle(.dim)
                Text(lines)
                    .font(.title3.monospaced().bold())
                    .minimumScaleFactor(0.5)
                    .lineLimit(2)
                    .textSelection(.enabled)
                    .padding(18)
                    .frame(maxWidth: .infinity)
                    .background(.ground, in: .rect(cornerRadius: 14))
                    .accessibilityIdentifier("recovery-key")
                Button(copied ? "Copied" : "Copy", sign: copied ? .check : .copy) {
                    // Not to your other devices' clipboards, and gone in two minutes.
                    UIPasteboard.general.setItems(
                        [[UTType.utf8PlainText.identifier: key]],
                        options: [.localOnly: true, .expirationDate: Date.now.addingTimeInterval(120)]
                    )
                    copied = true
                }
                .buttonStyle(.quiet())
            }
        } foot: {
            MainButton(title: "I've Saved It") { dismiss() }
        }
        .window()
        .interactiveDismissDisabled()
    }
}

/// How Tether looks. The size of its words is the phone's.
private struct LookSettings: View {
    @AppStorage(Looks.line) private var line = true
    @AppStorage(Looks.moves) private var moves = true
    @Environment(\.accessibilityReduceMotion) private var calm

    var body: some View {
        Rows {
            Bunch {
                Toggle(isOn: $line) { RowWords("The Line Through Chats", detail: "It joins the pictures of whoever wrote") }
                Toggle(isOn: calm ? .constant(false) : $moves) {
                    RowWords("Movement", detail: "The line swings when somebody talks or pulls at it")
                }
                .disabled(calm)
            } note: {
                VStack(alignment: .leading, spacing: 8) {
                    if calm { Text("Reduce Motion is on in your \(UIDevice.current.model)'s settings, so nothing moves.") }
                    Text("Words are as large as you've set them in your \(UIDevice.current.model)'s settings.")
                }
            }
            .toggleStyle(.row)
        }
    }
}

/// Something to read outside of Tether.
private struct Paper: View {
    let title: String
    let address: String

    init(_ title: String, _ address: String) { (self.title, self.address) = (title, address) }

    var body: some View {
        Link(destination: URL(string: address)!) {
            HStack {
                Text(title)
                Spacer(minLength: 12)
                Image(sign: .externalLink).across(18).foregroundStyle(.faint)
            }
        }
        .buttonStyle(.row)
    }
}

/// Whose work is in here, and on what terms.
private struct CreditsView: View {
    var body: some View {
        Page("Credits", .back) {
            Rows {
                terms("Bricolage Grotesque, the typeface", "OFL")
                terms("Lucide, the small signs", "LICENSE-Lucide")
                terms("Emojibase, the names of the emojis", "LICENSE-Emojibase")
            }
        }
    }

    private func terms(_ title: String, _ file: String) -> some View {
        let words = Bundle.main.url(forResource: file, withExtension: "txt").flatMap { try? String(contentsOf: $0, encoding: .utf8) } ?? ""
        return VStack(alignment: .leading, spacing: 9) {
            Heading(title)
            Text(words.unbroken.trimmingCharacters(in: .whitespacesAndNewlines))
                .font(.look(12.5, like: .caption))
                .foregroundStyle(.dim)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.horizontal, 2)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

extension String {
    /// Without the line breaks that only fit a wide page, and the lines drawn with dashes.
    var unbroken: String {
        var text = ""
        for line in split(separator: "\n", omittingEmptySubsequences: false) where line.isEmpty || !line.allSatisfy({ $0 == "-" }) {
            let before = text.split(separator: "\n", omittingEmptySubsequences: false).last ?? ""
            // A short line ends there on purpose.
            text += (line.isEmpty || before.isEmpty || before.count < 55 ? "\n" : " ") + line
        }
        return text
    }
}

/// A new username: once a week, and the old one stays yours for 30 days.
struct ChangeUsernameView: View {
    let client: TetherClient
    let current: String
    let changed: () -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var username = ""
    @State private var busy = false
    @State private var error: String?
    @FocusState private var focused: Bool

    var body: some View {
        Page("Change Username", .back, busy: busy) {
            Rows {
                VStack(alignment: .leading, spacing: 10) {
                    TextField("New Username", text: $username)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .submitLabel(.done)
                        .onSubmit(submit)
                        .focused($focused)
                        .modifier(Field(focused: focused))
                        .accessibilityIdentifier("new-username")
                    Group {
                        if !tidy(username).isEmpty, !isUsername(tidy(username)) { Text(usernameRule).foregroundStyle(.warned) }
                        Text("Everyone you talk to will see the new one. Your old username stays reserved for you for 30 days, and you can change it once a week.")
                        ErrorText(error)
                    }
                    .font(.look(14, like: .footnote))
                    .foregroundStyle(.dim)
                }
            }
        } foot: {
            MainButton(
                title: "Change Username", ready: isUsername(tidy(username)) && tidy(username) != current, busy: busy, action: submit
            )
        }
        .onAppear { if username.isEmpty { username = current } }
        .onChange(of: username) { error = nil }
    }

    private func submit() {
        let wanted = tidy(username)
        guard !busy, isUsername(wanted), wanted != current else { return }
        busy = true
        error = nil
        Task {
            do {
                try await client.changeUsername(username: wanted)
                changed()
                dismiss()
            } catch {
                self.error = error.text
            }
            busy = false
        }
    }
}
