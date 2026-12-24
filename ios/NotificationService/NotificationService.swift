import UserNotifications

/// Runs for each message push (`mutable-content`), even when Tether was
/// swiped away: fetches and decrypts what's waiting, and shows it in place
/// of the push's "New message", with the sender's picture.
final class NotificationService: UNNotificationServiceExtension {
    private var deliver: ((UNNotificationContent) -> Void)?
    /// What to show if time runs out: the push's "New message" at first.
    private var ready: UNNotificationContent?
    private var work: Task<Void, Never>?

    override func didReceive(
        _ request: UNNotificationRequest, withContentHandler contentHandler: @escaping (UNNotificationContent) -> Void
    ) {
        deliver = contentHandler
        ready = request.content
        work = Task { [weak self] in
            let content = await Self.fetch(request.content) { self?.ready = $0 }
            self?.finish(content)
        }
    }

    /// iOS is about to stop the extension.
    override func serviceExtensionTimeWillExpire() {
        work?.cancel()
        finish(ready ?? UNNotificationContent())
    }

    private func finish(_ content: UNNotificationContent) {
        // Only once, whichever comes first.
        let deliver = deliver
        self.deliver = nil
        deliver?(content)
    }

    /// What to show for this push. Nothing (an empty notification isn't
    /// shown) when the app is live and shows them itself, or when there's
    /// nothing new, such as messages already read on another device. As it
    /// came, when the server can't be reached: something did come.
    private static func fetch(
        _ pushed: UNNotificationContent, ready: (UNNotificationContent) -> Void
    ) async -> UNNotificationContent {
        let nothing = UNNotificationContent()
        if Shared.LiveMark.held { return nothing }
        let folder = Shared.folder
        guard let key = try? DatabaseKey.get(create: false) else { return pushed }
        let config = ClientConfig(serverUrl: "https://t.3500000.xyz", dataDir: folder.path(percentEncoded: false), dbKey: key)
        guard (try? accountExists(config: config)) == true else { return nothing }
        guard let client = try? await open(config: config), let news = try? await client.syncForNotifications() else {
            return pushed
        }
        let center = UNUserNotificationCenter.current()
        await center.remove(news.gone)
        for announcement in news.changed {
            await center.change(announcement, client)
        }
        guard let last = news.announced.last else {
            // Read elsewhere or deleted meanwhile, perhaps.
            if let unread = try? client.unreadTotal() { try? await center.setBadgeCount(Int(unread)) }
            return nothing
        }
        // All but the newest as notifications of their own, quietly.
        for announcement in news.announced.dropLast() {
            let content = Notice.content(announcement, client, sound: false, photo: await Notice.photo(announcement, client))
            let name = Notice.identifier(announcement.conversationId, announcement.id)
            try? await center.add(UNNotificationRequest(identifier: name, content: content, trigger: nil))
        }
        ready(Notice.content(last, client, sound: true))
        let photo = await Notice.photo(last, client)
        return Notice.content(last, client, sound: true, photo: photo)
    }
}
