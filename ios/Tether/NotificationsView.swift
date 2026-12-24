import SwiftUI
import UserNotifications

/// What notifications show, and what they're about.
struct NotificationsView: View {
    let client: TetherClient
    @Environment(AppModel.self) private var model
    @Environment(\.scenePhase) private var phase
    @Environment(\.openURL) private var openURL
    @State private var settings: NotificationSettings
    /// Turned off for Tether in the iPhone's settings.
    @State private var off = false
    @State private var error: String?

    init(client: TetherClient) {
        self.client = client
        _settings = State(initialValue: client.notificationSettings())
    }

    var body: some View {
        Form {
            if off {
                Section {
                    Button("Turn On in Settings", action: openSettings)
                } header: {
                    Label("Notifications are off", systemImage: "bell.slash").textCase(nil)
                } footer: {
                    Text("Messages and missed calls don't show until you open Tether.")
                }
            }
            Section("Show") {
                Picker("Show", selection: $settings.content) {
                    choice("Name and Message", nil).tag(NotificationContent.everything)
                    choice("Name Only", "Who it's from, but not what it says").tag(NotificationContent.sender)
                    choice("Neither", "Only that there's a new message").tag(NotificationContent.nothing)
                }
                .pickerStyle(.inline)
                .labelsHidden()
            }
            Section {
                Toggle(isOn: $settings.reactions) { choice("Reactions", "When someone reacts to a message of yours") }
                Toggle(isOn: $settings.mentions) {
                    choice("Mentions in Muted Groups", "When someone replies to you or writes your @name")
                }
            } header: {
                Text("Also Tell Me About")
            } footer: {
                ErrorText(error)
            }
            if !off {
                Section { Button("Sounds, Banners and Badges", action: openSettings) } footer: {
                    Text("In the settings of your \(UIDevice.current.model).")
                }
            }
        }
        .navigationTitle("Notifications")
        .navigationBarTitleDisplayMode(.inline)
        .onChange(of: settings) { before, now in
            do {
                try client.setNotificationSettings(settings: now)
                error = nil
                // Those still there may show what they shouldn't any more.
                if before.content != now.content { model.notifications.clearAll() }
            } catch {
                self.error = error.text
            }
        }
        // Also back from the settings.
        .task(id: phase) {
            off = await UNUserNotificationCenter.current().notificationSettings().authorizationStatus == .denied
        }
    }

    private func choice(_ title: String, _ detail: String?) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(title)
            if let detail { Text(detail).font(.footnote).foregroundStyle(.secondary) }
        }
    }

    private func openSettings() {
        if let url = URL(string: UIApplication.openNotificationSettingsURLString) { openURL(url) }
    }
}

/// How long to mute a chat for, in a menu or a dialog.
struct MuteChoices: View {
    /// Until when, if not until it's turned back on.
    let mute: (Int64?) -> Void

    private static let times = [("For 1 Hour", 1), ("For 8 Hours", 8), ("For 1 Week", 7 * 24)]

    var body: some View {
        ForEach(Self.times, id: \.0) { title, hours in
            Button(title) { mute(Int64((Date.now.timeIntervalSince1970 + Double(hours) * 3600) * 1000)) }
        }
        Button("Until You Turn It Back On") { mute(nil) }
    }
}

extension Conversation {
    /// "Muted until 9:30 AM", if it is.
    var mutedNote: String? {
        guard muted else { return nil }
        guard let mutedUntil else { return "Muted" }
        let until = Date(timeIntervalSince1970: Double(mutedUntil) / 1000)
        let time = until.formatted(date: .omitted, time: .shortened)
        return Calendar.current.isDateInToday(until)
            ? "Muted until \(time)" : "Muted until \(until.formatted(.dateTime.weekday(.abbreviated).month(.abbreviated).day())), \(time)"
    }
}
