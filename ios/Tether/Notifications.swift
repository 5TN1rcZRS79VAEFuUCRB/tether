import UIKit
import UserNotifications

/// What shows outside the app. Pushes for messages are shown by the
/// notification extension; this shows what arrives while Tether is live,
/// and handles taps, clearing, and the number on the icon. (Before the
/// extension, the push said "New message" and the app replaced it when iOS
/// let it run.)
@MainActor
final class Notifications: NSObject, UNUserNotificationCenterDelegate {
    private unowned let model: AppModel
    private let center = UNUserNotificationCenter.current()
    /// The push made a sound already.
    var sounded = false
    /// Messages that waited, by conversation, merged into one notification.
    private var late: [String: Int] = [:]
    /// What's being done, one thing after the other: a message's
    /// notification has to be up before it can change or go.
    private var work: Task<Void, Never>?
    private var counting = false

    init(model: AppModel) {
        self.model = model
        super.init()
        center.delegate = self
        // Not from a locked phone by whoever picks it up.
        let write = { (title: String) in
            UNTextInputNotificationAction(
                identifier: Self.reply, title: title, options: .authenticationRequired,
                icon: UNNotificationActionIcon(systemImageName: "arrowshape.turn.up.left"),
                textInputButtonTitle: "Send", textInputPlaceholder: "Message"
            )
        }
        // The notification extension's have these too.
        center.setNotificationCategories([
            UNNotificationCategory(
                identifier: Notice.chat,
                actions: [
                    write("Reply"),
                    UNNotificationAction(
                        identifier: Self.markRead, title: "Mark as Read", options: .authenticationRequired,
                        icon: UNNotificationActionIcon(systemImageName: "checkmark.message")
                    ),
                ],
                intentIdentifiers: []
            ),
            UNNotificationCategory(
                identifier: Notice.missed,
                actions: [
                    UNNotificationAction(
                        identifier: Self.callBack, title: "Call Back", options: .foreground,
                        icon: UNNotificationActionIcon(systemImageName: "phone")
                    ),
                    write("Message"),
                ],
                intentIdentifiers: []
            ),
            UNNotificationCategory(
                identifier: Notice.started,
                actions: [
                    UNNotificationAction(
                        identifier: Self.join, title: "Join", options: .foreground, icon: UNNotificationActionIcon(systemImageName: "phone")
                    ),
                ],
                intentIdentifiers: []
            ),
        ])
    }

    private nonisolated static let reply = "reply", markRead = "read", callBack = "call", join = "join"

    func ask() {
        #if DEBUG
        // The tests can't answer.
        if ProcessInfo.processInfo.environment["TETHER_SERVER"] != nil { return }
        #endif
        Task {
            _ = try? await center.requestAuthorization(options: [.alert, .sound, .badge])
            UIApplication.shared.registerForRemoteNotifications()
        }
    }

    private func then(_ next: @escaping @MainActor () async -> Void) {
        work = Task { [work] in
            await work?.value
            await next()
        }
    }

    /// Once everything so far is up, or gone.
    func settled() async { await work?.value }

    /// Something new, as the core tells it.
    ///
    /// `late`: it waited on the server while iOS kept Tether from running,
    /// so its "New message" was shown long ago. Several of those at once
    /// would be a burst: they share one quiet notification per chat.
    func announce(_ announcement: Announcement, late isLate: Bool = false) {
        guard let client = model.client else { return }
        var announcement = announcement
        var name = Notice.identifier(announcement.conversationId, announcement.id)
        // Nor into a call: the others would hear it. And there's no joining another then.
        let free = model.calls.active == nil
        let sound = !sounded && !isLate && free
        // A call is still going on, or there would be nothing to tell.
        if isLate, !announcement.kind.started {
            let count = (late[announcement.conversationId] ?? 0) + 1
            late[announcement.conversationId] = count
            name = "late-\(announcement.conversationId)"
            if count > 1 { announcement.text += "\n…and \(count - 1) more" }
        }
        then { [center, announcement, name] in
            let photo = await Notice.photo(announcement, client)
            let content = Notice.content(announcement, client, sound: sound, photo: photo, free: free)
            try? await center.add(UNNotificationRequest(identifier: name, content: content, trigger: nil))
        }
    }

    /// A message was edited.
    func change(_ announcement: Announcement) {
        guard let client = model.client else { return }
        then { [center] in await center.change(announcement, client) }
    }

    /// A message was deleted, or a reaction taken back.
    func withdraw(_ conversation: String, _ id: String) {
        let name = Notice.identifier(conversation, id)
        then { [center] in await center.remove { Notice.identifier($0) == name } }
    }

    /// A call that rang here, or couldn't. (Ones that were over before this
    /// iPhone heard of them come from the core.)
    func missedCall(_ conversationId: String, _ callId: String, from: String, _ text: String, video: Bool) {
        guard let client = model.client, let conversation = try? client.conversation(conversationId: conversationId) else { return }
        let hidden = client.notificationSettings().content == .nothing
        let name = hidden ? "Tether" : (try? client.person(userId: from).username) ?? "Someone"
        let group = conversation.kind == .group && !hidden
        announce(Announcement(
            conversationId: conversationId, id: callId, kind: .missedCall(video: video), messageId: "",
            senderUserId: hidden ? "" : from, senderUsername: name, title: group ? conversation.title : name, group: group,
            text: text, picture: nil, canReply: conversation.state == .active && !hidden, mention: false,
            at: Int64(Date.now.timeIntervalSince1970 * 1000)
        ))
    }

    /// A reply from a notification that didn't go.
    func notSent(_ problem: String, _ conversation: String) {
        let content = UNMutableNotificationContent()
        content.title = "Your reply wasn't sent"
        content.body = problem
        content.threadIdentifier = conversation
        content.userInfo = ["conversation": conversation]
        content.sound = .default
        then { [center] in
            try? await center.add(UNNotificationRequest(identifier: UUID().uuidString, content: content, trigger: nil))
        }
    }

    /// Put how many unread messages there are on the icon.
    func count() {
        if counting { return }
        counting = true
        then { [self] in
            counting = false
            guard let client = model.client, let unread = try? await offMain({ try client.unreadTotal() }) else { return }
            try? await center.setBadgeCount(Int(unread))
        }
    }

    /// Opened, so its notifications are old news.
    func clear(_ conversation: String) {
        late[conversation] = nil
        then { [center] in await center.remove { Notice.conversation($0) == conversation } }
        count()
    }

    /// You're in a call there now.
    func clearCalls(_ conversation: String) {
        then { [center] in await center.remove { Notice.conversation($0) == conversation && Notice.isCall($0) } }
    }

    /// A call begins to ring. The notification extension may have heard of it first, and said that it was missed.
    func clearRing(_ conversation: String) {
        then { [center] in
            let old = await center.deliveredNotifications().filter {
                let content = $0.request.content
                return Notice.conversation(content) == conversation && Notice.isCall(content) && !Notice.isStarted(content)
                    && $0.date.timeIntervalSinceNow > -60
            }
            if !old.isEmpty { center.removeDeliveredNotifications(withIdentifiers: old.map(\.request.identifier)) }
        }
    }

    /// Read on another device: its notifications here are old news.
    func clearRead(_ isRead: @escaping @MainActor (String) -> Bool) {
        then { [self] in
            let shown = await center.deliveredNotifications().map(\.request.content)
            let read = Set(shown.filter(Notice.isUnread).compactMap(Notice.conversation)).filter { isRead($0) }
            if read.isEmpty { return }
            for conversation in read { late[conversation] = nil }
            await center.remove { Notice.isUnread($0) && Notice.conversation($0).map(read.contains) ?? false }
        }
        count()
    }

    /// With the account gone, or as they may show what they shouldn't any more.
    func clearAll() {
        late = [:]
        then { [self] in
            center.removeAllDeliveredNotifications()
            if model.client == nil { try? await center.setBadgeCount(0) }
        }
    }

    /// The "New message" ones, once the real ones are in.
    func clearPushed() {
        then { [center] in await center.remove { Notice.conversation($0) == nil } }
    }

    // Not the async versions of these: they answer iOS from a background
    // thread, and it closes the app for that.
    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter, willPresent notification: UNNotification,
        withCompletionHandler completion: @escaping (UNNotificationPresentationOptions) -> Void
    ) {
        // With Tether open, the push has nothing to add.
        let pushed = Notice.conversation(notification.request.content) == nil
        DispatchQueue.main.async { completion(pushed ? [] : [.banner, .list, .sound]) }
    }

    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse,
        withCompletionHandler completion: @escaping () -> Void
    ) {
        let content = response.notification.request.content
        let conversation = Notice.conversation(content)
        let video = content.userInfo["video"] as? Bool ?? false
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
                case Self.callBack:
                    Task {
                        await self.model.call(conversation, video: video)
                        completion()
                    }
                case Self.join:
                    Task {
                        await self.model.join(conversation)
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
