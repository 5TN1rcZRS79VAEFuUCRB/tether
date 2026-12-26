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
        Rows {
            if off {
                Bunch {
                    RowWords("Notifications are off", .bellOff, detail: "Messages and missed calls don't show until you open Tether.")
                        .modifier(RowGround())
                    Button("Turn On in Settings", action: openSettings).buttonStyle(.row(.main))
                }
            }
            Bunch("Show") {
                Choice(title: "Name and Message", value: .everything, chosen: $settings.content)
                Choice(title: "Name Only", detail: "Who it's from, but not what it says", value: .sender, chosen: $settings.content)
                Choice(title: "Neither", detail: "Only that there's a new message", value: .nothing, chosen: $settings.content)
            }
            Bunch("Also Tell Me About") {
                Toggle(isOn: $settings.reactions) { RowWords("Reactions", detail: "When someone reacts to a message of yours") }
                Toggle(isOn: $settings.mentions) {
                    RowWords("Mentions in Muted Groups", detail: "When someone replies to you or writes your @name")
                }
            } note: {
                ErrorText(error)
            }
            .toggleStyle(.row)
            if !off {
                Bunch {
                    Button("Sounds, Banners and Badges", action: openSettings).buttonStyle(.row(goes: true))
                } note: {
                    Text("In the settings of your \(UIDevice.current.model).")
                }
            }
        }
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
