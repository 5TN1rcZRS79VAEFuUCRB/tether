import UIKit
import UserNotifications

/// What shows outside the app. Pushes for messages are shown by the
/// notification extension; this shows what arrives while Tether is live,
/// and handles taps and clearing. (Before the extension, the push said
/// "New message" and the app replaced it when iOS let it run.)
@MainActor
final class Notifications: NSObject, UNUserNotificationCenterDelegate {
    private unowned let model: AppModel
    private let center = UNUserNotificationCenter.current()
    /// The push made a sound already.
    var sounded = false
    /// Messages that waited, by conversation, merged into one notification.
    private var late: [String: Int] = [:]

    init(model: AppModel) {
        self.model = model
        super.init()
        center.delegate = self
        // The notification extension's have these too.
        center.setNotificationCategories([
            UNNotificationCategory(
                identifier: Shared.chatCategory,
                actions: [
                    // Not from a locked phone by whoever picks it up.
                    UNTextInputNotificationAction(
                        identifier: Self.reply, title: "Reply", options: .authenticationRequired,
                        icon: UNNotificationActionIcon(systemImageName: "arrowshape.turn.up.left"),
                        textInputButtonTitle: "Send", textInputPlaceholder: "Message"
                    ),
                    UNNotificationAction(
                        identifier: Self.markRead, title: "Mark as Read", options: .authenticationRequired,
                        icon: UNNotificationActionIcon(systemImageName: "checkmark.message")
                    ),
                ],
                intentIdentifiers: []
            ),
        ])
    }

    private nonisolated static let reply = "reply", markRead = "read"

    func ask() {
        #if DEBUG
        // The tests can't answer.
        if ProcessInfo.processInfo.environment["TETHER_SERVER"] != nil { return }
        #endif
        Task {
            _ = try? await center.requestAuthorization(options: [.alert, .sound])
            UIApplication.shared.registerForRemoteNotifications()
        }
    }

    /// `late`: it waited on the server while iOS kept Tether from running,
    /// so its "New message" was shown long ago. Several of those at once
    /// would be a burst: they share one quiet notification per chat.
    func message(_ message: Message, in conversation: Conversation, late isLate: Bool = false) {
        var id = message.id, body = message.preview, quiet = false
        if isLate {
            let count = (late[conversation.id] ?? 0) + 1
            late[conversation.id] = count
            id = "late-\(conversation.id)"
            if count > 1 { body += "\n…and \(count - 1) more" }
            quiet = true
        }
        show(
            id: id,
            title: message.senderUsername,
            subtitle: conversation.kind == .group ? conversation.title : "",
            body: body,
            conversation: conversation.id,
            quiet: quiet,
            answerable: conversation.state == .active
        )
    }

    /// A reply from a notification that didn't go.
    func notSent(_ problem: String, _ conversation: String) {
        show(id: UUID().uuidString, title: "Your reply wasn't sent", subtitle: "", body: problem, conversation: conversation)
    }

    func missedCall(_ text: String, _ conversation: String) {
        show(id: UUID().uuidString, title: text, subtitle: "", body: "", conversation: conversation)
    }

    private func show(id: String, title: String, subtitle: String, body: String, conversation: String, quiet: Bool = false, answerable: Bool = false) {
        let content = UNMutableNotificationContent()
        content.title = title
        content.subtitle = subtitle
        content.body = body
        content.threadIdentifier = conversation
        content.userInfo = ["conversation": conversation]
        content.sound = sounded || quiet ? nil : .default
        if answerable { content.categoryIdentifier = Shared.chatCategory }
        center.add(UNNotificationRequest(identifier: id, content: content, trigger: nil))
    }

    /// Opened, so its notifications are old news.
    func clear(_ conversation: String) {
        late[conversation] = nil
        remove { $0 == conversation }
    }

    /// Read on another device: its notifications here are old news.
    func clearRead(_ isRead: @escaping @MainActor (String) -> Bool) {
        Task {
            let old = await center.deliveredNotifications()
                .filter { ($0.request.content.userInfo["conversation"] as? String).map(isRead) ?? false }
            for notification in old {
                if let id = notification.request.content.userInfo["conversation"] as? String { late[id] = nil }
            }
            center.removeDeliveredNotifications(withIdentifiers: old.map(\.request.identifier))
        }
    }

    func clearAll() {
        late = [:]
        center.removeAllDeliveredNotifications()
    }

    /// The "New message" ones, once the real ones are in.
    func clearPushed() {
        remove { $0 == nil }
    }

    private func remove(_ matching: @escaping @Sendable (String?) -> Bool) {
        Task {
            let old = await center.deliveredNotifications()
                .filter { matching($0.request.content.userInfo["conversation"] as? String) }
                .map(\.request.identifier)
            center.removeDeliveredNotifications(withIdentifiers: old)
        }
    }

    // Not the async versions of these: they answer iOS from a background
    // thread, and it closes the app for that.
    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter, willPresent notification: UNNotification,
        withCompletionHandler completion: @escaping (UNNotificationPresentationOptions) -> Void
    ) {
        // With Tether open, the push has nothing to add.
        let pushed = notification.request.content.userInfo["conversation"] == nil
        DispatchQueue.main.async { completion(pushed ? [] : [.banner, .list, .sound]) }
    }

    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse,
        withCompletionHandler completion: @escaping () -> Void
    ) {
        let conversation = response.notification.request.content.userInfo["conversation"] as? String
        let action = response.actionIdentifier
        let text = (response as? UNTextInputNotificationResponse)?.userText.trimmingCharacters(in: .whitespacesAndNewlines)
        DispatchQueue.main.async {
            MainActor.assumeIsolated {
                guard let conversation else { return completion() }
                switch action {
                case Self.reply, Self.markRead:
                    // iOS keeps Tether running until it hears it's done.
                    Task {
                        if action == Self.markRead {
                            await self.model.read(conversation)
                        } else if let text, !text.isEmpty {
                            await self.model.reply(text, in: conversation)
                        }
                        completion()
                    }
                case UNNotificationDefaultActionIdentifier:
                    self.model.openRequest = conversation
                    completion()
                default:
                    completion()
                }
            }
        }
    }
}
