import ImageIO
import Intents
import UIKit
import UserNotifications

/// Notifications as the core wants them: the same from the app as from its
/// notification extension. What's worth one and what it says is up to the
/// core; this adds the pictures and the buttons.
enum Notice {
    /// Kinds with buttons (see `Notifications`): messages, and missed calls.
    static let chat = "chat", missed = "missed"

    /// Photos larger than this aren't fetched just for a notification: iOS
    /// gives the extension little memory.
    private static let photoLimit: UInt64 = 6_000_000

    /// Its own name, to change or remove it later.
    static func identifier(_ conversation: String, _ id: String) -> String { "\(conversation)/\(id)" }

    /// The chat a notification is about.
    static func conversation(_ content: UNNotificationContent) -> String? { content.userInfo["conversation"] as? String }

    /// It's gone once there's nothing unread in the chat. Not for reactions
    /// and what you wrote, which don't count.
    static func isUnread(_ content: UNNotificationContent) -> Bool {
        content.userInfo["reaction"] == nil && content.userInfo["unsent"] == nil
    }

    /// The same as `identifier`, also for those that came as a push, which
    /// iOS gave names of its own.
    static func identifier(_ content: UNNotificationContent) -> String? {
        guard let conversation = conversation(content), let id = content.userInfo["id"] as? String else { return nil }
        return identifier(conversation, id)
    }

    static func content(
        _ announcement: Announcement, _ client: TetherClient, sound: Bool, photo: UNNotificationAttachment? = nil
    ) -> UNNotificationContent {
        let hidden = announcement.senderUserId.isEmpty
        let content = UNMutableNotificationContent()
        content.title = announcement.senderUsername
        content.subtitle = announcement.group ? announcement.title : ""
        content.body = announcement.text
        content.sound = sound ? .default : nil
        // Together per chat, unless that would say how many are from whom.
        content.threadIdentifier = hidden ? "tether" : announcement.conversationId
        content.badge = (try? client.unreadTotal()).map { NSNumber(value: $0) }
        var info: [String: Any] = ["conversation": announcement.conversationId, "id": announcement.id]
        if let photo { content.attachments = [photo] }
        if case .missedCall(let video) = announcement.kind {
            info["video"] = video
            if !announcement.group, !hidden { content.categoryIdentifier = missed }
        } else if announcement.kind == .reaction {
            info["reaction"] = true
        } else if announcement.kind == .notSent {
            info["unsent"] = true
        } else if announcement.canReply {
            content.categoryIdentifier = chat
        }
        content.userInfo = info
        if hidden { return content }

        // A communication notification: shown with the sender's picture.
        let conversation = try? client.conversation(conversationId: announcement.conversationId)
        let picture = Pictures.person(client, announcement.senderUserId, announcement.senderUsername)
        let sender = person(announcement.senderUserId, announcement.senderUsername, picture)
        let others = (conversation?.members ?? []).filter { $0.userId != announcement.senderUserId }
        let me = INPerson(
            personHandle: INPersonHandle(value: "me", type: .unknown), nameComponents: nil, displayName: nil,
            image: nil, contactIdentifier: nil, customIdentifier: nil, isMe: true
        )
        let intent = INSendMessageIntent(
            recipients: announcement.group ? others.map { person($0.userId, $0.username, nil) } + [me] : [me],
            outgoingMessageType: .outgoingMessageText,
            content: announcement.text,
            speakableGroupName: announcement.group ? INSpeakableString(spokenPhrase: announcement.title) : nil,
            conversationIdentifier: announcement.conversationId,
            serviceName: nil,
            sender: sender,
            attachments: nil
        )
        if announcement.group, let conversation, let picture = Pictures.group(client, conversation).pngData() {
            intent.setImage(INImage(imageData: picture), forParameterNamed: \.speakableGroupName)
        }
        let interaction = INInteraction(intent: intent, response: nil)
        interaction.direction = .incoming
        interaction.donate(completion: nil)
        return (try? content.updating(from: intent)) ?? content
    }

    /// The photo of a message, to show in its notification, if it's here
    /// within a few seconds.
    static func photo(_ announcement: Announcement, _ client: TetherClient) async -> UNNotificationAttachment? {
        guard let picture = announcement.picture, picture.size <= photoLimit else { return nil }
        let file = await within(seconds: 6) { () -> URL? in
            guard let bytes = try? await client.downloadAttachment(attachment: picture), let small = small(bytes) else { return nil }
            let file = FileManager.default.temporaryDirectory.appending(path: "\(UUID().uuidString).jpg")
            let written: Void? = try? small.write(to: file, options: .completeFileProtectionUntilFirstUserAuthentication)
            return written == nil ? nil : file
        }
        guard let file else { return nil }
        // iOS takes the file along into its own storage.
        let attachment = try? UNNotificationAttachment(identifier: announcement.id, url: file)
        if attachment == nil { try? FileManager.default.removeItem(at: file) }
        return attachment
    }

    /// Upright, no larger than notifications show it, and without ever
    /// unpacking all of a big one.
    private static func small(_ bytes: Data) -> Data? {
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: 1024,
            kCGImageSourceShouldCacheImmediately: false,
        ]
        guard let source = CGImageSourceCreateWithData(bytes as CFData, [kCGImageSourceShouldCache: false] as CFDictionary),
              let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary) else { return nil }
        return UIImage(cgImage: image).jpegData(compressionQuality: 0.8)
    }

    /// What `work` gives, or nil once the time is up. (The core's calls
    /// can't be stopped halfway, so this leaves a late one behind.)
    private static func within<T: Sendable>(seconds: Double, _ work: @escaping @Sendable () async -> T?) async -> T? {
        let (results, first) = AsyncStream.makeStream(of: T?.self)
        Task { first.yield(await work()) }
        Task {
            try? await Task.sleep(for: .seconds(seconds))
            first.yield(nil)
        }
        for await result in results { return result }
        return nil
    }

    private static func person(_ id: String, _ name: String, _ picture: UIImage?) -> INPerson {
        INPerson(
            personHandle: INPersonHandle(value: id, type: .unknown), nameComponents: nil, displayName: name,
            image: picture?.pngData().map(INImage.init(imageData:)), contactIdentifier: nil, customIdentifier: id
        )
    }
}

/// Pictures for notifications, drawn like the app's: someone's own, else
/// their initial; a group's own, else two members side by side.
enum Pictures {
    private static let size: CGFloat = 192
    private static let palette: [UIColor] = [.systemBlue, .systemRed, .systemGreen, .systemOrange, .systemPurple, .systemPink, .systemTeal]

    static func person(_ client: TetherClient, _ id: String, _ name: String) -> UIImage {
        draw { rect in tile(client, id, name, in: rect, of: rect) }
    }

    static func group(_ client: TetherClient, _ conversation: Conversation) -> UIImage {
        if let own = stored(client, conversation.id) { return own }
        let members = Array(conversation.members.prefix(2))
        return draw { rect in
            guard members.count == 2 else {
                tile(client, members.first?.userId ?? conversation.id, conversation.title, in: rect, of: rect)
                return
            }
            let half = CGSize(width: rect.width / 2, height: rect.height)
            for (index, member) in members.enumerated() {
                let part = CGRect(origin: CGPoint(x: CGFloat(index) * half.width, y: 0), size: half)
                tile(client, member.userId, member.username, in: part, of: rect)
            }
        }
    }

    private static func draw(_ body: (CGRect) -> Void) -> UIImage {
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        return UIGraphicsImageRenderer(size: CGSize(width: size, height: size), format: format).image { _ in
            body(CGRect(x: 0, y: 0, width: size, height: size))
        }
    }

    private static func stored(_ client: TetherClient, _ id: String) -> UIImage? {
        (try? client.picture(id: id)).flatMap { UIImage(data: $0) }
    }

    /// Someone's picture or initial, filling `part` of the whole picture.
    private static func tile(_ client: TetherClient, _ id: String, _ name: String, in part: CGRect, of whole: CGRect) {
        guard let context = UIGraphicsGetCurrentContext() else { return }
        context.saveGState()
        defer { context.restoreGState() }
        context.clip(to: part)
        if let picture = stored(client, id), picture.size.width > 0, picture.size.height > 0 {
            // Filled, cropped to the middle.
            let scale = max(part.width / picture.size.width, part.height / picture.size.height)
            let drawn = CGSize(width: picture.size.width * scale, height: picture.size.height * scale)
            picture.draw(in: CGRect(x: part.midX - drawn.width / 2, y: part.midY - drawn.height / 2, width: drawn.width, height: drawn.height))
            return
        }
        let hash = name.unicodeScalars.reduce(0) { ($0 * 31 + Int($1.value)) % 9973 }
        palette[hash % palette.count].setFill()
        context.fill(part)
        let letter = (name.first?.uppercased() ?? "?") as NSString
        let attributes: [NSAttributedString.Key: Any] = [
            .font: UIFont.systemFont(ofSize: whole.height * 0.45 * (part.width < whole.width ? 0.8 : 1), weight: .semibold),
            .foregroundColor: UIColor.white,
        ]
        let measured = letter.size(withAttributes: attributes)
        letter.draw(at: CGPoint(x: part.midX - measured.width / 2, y: part.midY - measured.height / 2), withAttributes: attributes)
    }
}

extension UNUserNotificationCenter {
    /// Take away those of deleted messages and of reactions taken back.
    func remove(_ gone: [GoneAnnouncement]) async {
        let names = Set(gone.map { Notice.identifier($0.conversationId, $0.id) })
        if names.isEmpty { return }
        await remove(where: { Notice.identifier($0).map(names.contains) ?? false })
    }

    func remove(where matching: @Sendable (UNNotificationContent) -> Bool) async {
        let old = await deliveredNotifications().filter { matching($0.request.content) }
        if !old.isEmpty { removeDeliveredNotifications(withIdentifiers: old.map(\.request.identifier)) }
    }

    /// A message was edited: say what it says now, if its notification is
    /// still there, without a sound or lighting up the screen.
    func change(_ announcement: Announcement, _ client: TetherClient) async {
        let name = Notice.identifier(announcement.conversationId, announcement.id)
        guard await deliveredNotifications().contains(where: { Notice.identifier($0.request.content) == name }) else { return }
        let photo = await Notice.photo(announcement, client)
        guard let content = Notice.content(announcement, client, sound: false, photo: photo).mutableCopy()
            as? UNMutableNotificationContent else { return }
        content.interruptionLevel = .passive
        await remove(where: { Notice.identifier($0) == name })
        try? await add(UNNotificationRequest(identifier: name, content: content, trigger: nil))
    }
}
