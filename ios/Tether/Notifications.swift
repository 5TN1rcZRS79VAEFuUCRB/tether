import UIKit
import UserNotifications

/// What shows outside the app. The server's push only says "New message";
/// when iOS lets Tether run, it fetches the real one and shows that instead.
@MainActor
final class Notifications: NSObject, UNUserNotificationCenterDelegate {
    private unowned let model: AppModel
    private let center = UNUserNotificationCenter.current()
    /// The push made a sound already.
    var sounded = false

    init(model: AppModel) {
        self.model = model
        super.init()
        center.delegate = self
    }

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

    func message(_ message: Message, in conversation: Conversation) {
        show(
            id: message.id,
            title: message.senderUsername,
            subtitle: conversation.kind == .group ? conversation.title : "",
            body: message.preview,
            conversation: conversation.id
        )
    }

    func missedCall(_ text: String, _ conversation: String) {
        show(id: UUID().uuidString, title: text, subtitle: "", body: "", conversation: conversation)
    }

    private func show(id: String, title: String, subtitle: String, body: String, conversation: String) {
        let content = UNMutableNotificationContent()
        content.title = title
        content.subtitle = subtitle
        content.body = body
        content.threadIdentifier = conversation
        content.userInfo = ["conversation": conversation]
        content.sound = sounded ? nil : .default
        center.add(UNNotificationRequest(identifier: id, content: content, trigger: nil))
    }

    /// Opened, so its notifications are old news.
    func clear(_ conversation: String) {
        remove { $0 == conversation }
    }

    /// Read on another device: its notifications here are old news.
    func clearRead(_ isRead: @escaping @MainActor (String) -> Bool) {
        Task {
            let old = await center.deliveredNotifications()
                .filter { ($0.request.content.userInfo["conversation"] as? String).map(isRead) ?? false }
                .map(\.request.identifier)
            center.removeDeliveredNotifications(withIdentifiers: old)
        }
    }

    func clearAll() {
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
        DispatchQueue.main.async {
            MainActor.assumeIsolated { if let conversation { self.model.openRequest = conversation } }
            completion()
        }
    }
}
