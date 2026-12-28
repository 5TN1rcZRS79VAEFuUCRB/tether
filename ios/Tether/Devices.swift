import SwiftUI

/// One of your devices; any but this one can be signed out.
struct DeviceRow: View {
    let client: TetherClient
    let device: Device
    let onRemoved: () -> Void
    @State private var asking = false
    @State private var busy = false
    @State private var error: String?

    private var sign: Sign {
        switch device.platform {
        case "ios": device.name.hasPrefix("iPad") ? .tablet : .smartphone
        case "android": .smartphone
        default: .laptop
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 10) {
                RowWords(
                    device.name, sign,
                    detail: device.current ? "This \(UIDevice.current.model)" : Date(timeIntervalSince1970: Double(device.lastUsed) / 1000).lastUsed
                )
                Spacer(minLength: 0)
                if !device.current {
                    Button("Remove", role: .destructive) { asking = true }
                        .buttonStyle(.quiet(small: true))
                        .disabled(busy)
                        .accessibilityLabel("Remove \(device.name)")
                        .confirmationDialog("Remove \(device.name)?", isPresented: $asking, titleVisibility: .visible) {
                            Button("Remove Device", role: .destructive, action: remove)
                        } message: {
                            Text("It's signed out at once, and no messages or calls reach it any more. If you still have it, you can link it again.")
                        }
                }
            }
            ErrorText(error).font(.look(14, like: .footnote))
        }
        .modifier(RowGround())
    }

    private func remove() {
        busy = true
        error = nil
        Task {
            do {
                try await client.removeDevice(deviceId: device.id)
                onRemoved()
            } catch {
                self.error = error.text
            }
            busy = false
        }
    }
}

/// Only this device leaves the account, unless there would be no way back into it.
struct SignOutButton: View {
    let client: TetherClient
    /// It's the only device.
    let alone: Bool
    @Environment(AppModel.self) private var model
    @State private var asking = false
    @State private var needsKey = false
    @State private var busy = false
    @State private var error: String?

    var body: some View {
        VStack(spacing: 0) {
            Button(busy ? "Signing Out…" : "Sign Out", sign: .logOut, role: .destructive, action: ask).buttonStyle(.row).disabled(busy)
            if let error { ErrorText(error).font(.look(14, like: .footnote)).modifier(RowGround()) }
        }
        .confirmationDialog("Sign out of this \(UIDevice.current.model)?", isPresented: $asking, titleVisibility: .visible) {
            Button("Sign Out", role: .destructive, action: signOut)
        } message: {
            Text(alone
                ? "Everything in Tether on this \(UIDevice.current.model) is erased. It's your only device: only your username and recovery key bring your account and chats back, so make sure you have the key."
                : "Everything in Tether on this \(UIDevice.current.model) is erased. Your account and chats stay on your other devices.")
        }
        .alert("Set Up a Recovery Key First", isPresented: $needsKey) {
            Button("OK") {}
        } message: {
            Text("This is your only device. Without a recovery key, signing out would lose your account and chats for good.")
        }
    }

    private func ask() {
        guard alone else { return asking = true }
        run {
            if try await client.recoveryEnabled() { asking = true } else { needsKey = true }
        }
    }

    private func signOut() {
        run { try await model.signOut() }
    }

    private func run(_ work: @escaping () async throws -> Void) {
        busy = true
        error = nil
        Task {
            do { try await work() } catch { self.error = error.text }
            busy = false
        }
    }
}

/// In place of the chats, which whoever has this device now shouldn't get to read.
struct SignedOutView: View {
    let username: String

    var body: some View {
        Nothing("Signed Out", .logOut, """
        This \(UIDevice.current.model) isn't part of \(username)'s account any more: it was removed on another device, \
        or the account was restored somewhere else or deleted. Messages and calls don't come in here.
        """) {
            EraseButton(style: .tinted())
        }
    }
}

/// The account on this device can't be opened: why, and the ways on.
struct NotOpenedView: View {
    let problem: String
    @Environment(AppModel.self) private var model

    var body: some View {
        Nothing("Couldn't Open Your Account", .triangleAlert, "\(problem)") {
            VStack(spacing: 10) {
                Button("Try Again") { Task { await model.tryAgain() } }.buttonStyle(.tinted())
                EraseButton(style: .quiet())
            }
        }
    }
}

private struct EraseButton: View {
    let style: Filled
    @Environment(AppModel.self) private var model
    @State private var asking = false

    var body: some View {
        Button("Erase and Start Over") { asking = true }
            .buttonStyle(style)
            .confirmationDialog("Erase Tether on this \(UIDevice.current.model)?", isPresented: $asking, titleVisibility: .visible) {
                Button("Erase", role: .destructive) { model.erase() }
            } message: {
                Text("The chats on it are erased. Any on your other devices stay there.")
            }
    }
}
