import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

/// Your name, picture, devices and recovery key.
struct AccountView: View {
    let client: TetherClient
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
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
        let account = client.account()
        let picture = model.picture(account.userId)
        NavigationStack {
            Form {
                Section {
                    VStack(spacing: 8) {
                        Avatar(name: account.username, size: 112, picture: picture)
                        Text("@\(account.username)").font(.title2.bold())
                    }
                    .frame(maxWidth: .infinity)
                    .listRowBackground(Color.clear)
                }
                Section {
                    NavigationLink("Change Username") {
                        ChangeUsernameView(client: client, current: account.username) { renamed += 1 }
                    }
                    PhotosPicker("Choose Picture", selection: $picked, matching: .images)
                    if picture != nil { Button("Remove Picture", role: .destructive) { apply(nil) } }
                    ShareLink("Invite a Friend", item: client.invitation())
                } footer: {
                    VStack(alignment: .leading, spacing: 8) {
                        Text("Only the people you talk to can see your picture: it's end-to-end encrypted.")
                        ErrorText(error)
                    }
                }
                .disabled(busy)
                Section {
                    NavigationLink { NotificationsView(client: client) } label: { Label("Notifications", systemImage: "bell.badge") }
                    NavigationLink { BlockedView(client: client) } label: { Label("Blocked People", systemImage: "hand.raised") }
                }
                Section("Devices") {
                    ForEach(devices, id: \.id) { device in
                        DeviceRow(client: client, device: device) { Task { await loadDevices() } }
                    }
                    Button("Link a Device", systemImage: "plus") { linking = true }
                }
                RecoverySection(client: client, key: $newKey)
                Section {
                    if !devices.isEmpty { SignOutButton(client: client, alone: devices.count == 1) }
                    NavigationLink("Delete Account") { DeleteAccountView(client: client) }.foregroundStyle(.red)
                }
                Section {
                    Link("Privacy Policy", destination: URL(string: "https://github.com/5TN1rcZRS79VAEFuUCRB/tether/blob/main/PRIVACY.md")!)
                    Link("Terms of Use", destination: URL(string: "https://github.com/5TN1rcZRS79VAEFuUCRB/tether/blob/main/TERMS.md")!)
                    Link("Contact", destination: URL(string: "mailto:tetrahydramine@proton.me")!)
                    LabeledContent("Server", value: account.serverUrl.replacing("https://", with: ""))
                    if let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String {
                        LabeledContent("Version", value: version)
                    }
                }
            }
            .navigationTitle("Account")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } }
            }
        }
        // Out here because the recovery section's buttons come and go, and
        // would take the key along before it's been saved.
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
        Section {
            if on == true {
                Button("Make a New Recovery Key") { replacing = true }
                    .confirmationDialog(
                        "Your current recovery key stops working.", isPresented: $replacing, titleVisibility: .visible
                    ) {
                        Button("Make New Key", action: makeKey)
                    }
                Button("Turn Off", role: .destructive) { turningOff = true }
                    .confirmationDialog(
                        "If you then lose every device with Tether on it, your account and conversations can't be restored.",
                        isPresented: $turningOff, titleVisibility: .visible
                    ) {
                        Button("Turn Off Recovery Key", role: .destructive, action: turnOff)
                    }
            } else {
                Button("Set Up Recovery Key", action: makeKey).disabled(on == nil)
            }
        } header: {
            Text("Recovery Key")
        } footer: {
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
        VStack(spacing: 20) {
            Text("Your Recovery Key").font(.title2.bold())
            Text("""
            Write it down, or keep it in a password manager: it's shown only this once. With it and your username, \
            anyone can take over your account, so keep it private.
            """)
            .multilineTextAlignment(.center)
            Text(lines)
                .font(.title3.monospaced().bold())
                .minimumScaleFactor(0.5)
                .lineLimit(2)
                .textSelection(.enabled)
                .padding()
                .frame(maxWidth: .infinity)
                .background(.quaternary, in: .rect(cornerRadius: 12))
                .accessibilityIdentifier("recovery-key")
            Button(copied ? "Copied" : "Copy") {
                // Not to your other devices' clipboards, and gone in two minutes.
                UIPasteboard.general.setItems(
                    [[UTType.utf8PlainText.identifier: key]],
                    options: [.localOnly: true, .expirationDate: Date.now.addingTimeInterval(120)]
                )
                copied = true
            }
            Button { dismiss() } label: { Text("I've Saved It").frame(maxWidth: .infinity) }
                .buttonStyle(.borderedProminent)
                .controlSize(.large)
        }
        .padding(24)
        .presentationDetents([.large])
        .interactiveDismissDisabled()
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

    var body: some View {
        Form {
            Section {
                TextField("New Username", text: $username)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .submitLabel(.done)
                    .onSubmit(submit)
                    .accessibilityIdentifier("new-username")
            } footer: {
                VStack(alignment: .leading, spacing: 8) {
                    if !tidy(username).isEmpty, !isUsername(tidy(username)) { Text(usernameRule) }
                    Text("Everyone you talk to will see the new one. Your old username stays reserved for you for 30 days, and you can change it once a week.")
                    ErrorText(error)
                }
            }
            Section {
                Button("Change Username", action: submit)
                    .disabled(busy || !isUsername(tidy(username)) || tidy(username) == current)
            }
        }
        .navigationTitle("Change Username")
        .navigationBarTitleDisplayMode(.inline)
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
