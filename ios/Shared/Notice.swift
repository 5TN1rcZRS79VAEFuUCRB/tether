import ImageIO
import Intents
import UIKit
import UserNotifications

/// Notifications as the core wants them: the same from the app as from its
/// notification extension. What's worth one and what it says is up to the
/// core; this adds the pictures and the buttons.
enum Notice {
    /// Kinds with buttons (see `Notifications`): messages, missed calls, and calls to join.
    static let chat = "chat", missed = "missed", started = "started"

    /// Photos larger than this aren't fetched just for a notification: iOS
    /// gives the extension little memory.
    private static let photoLimit: UInt64 = 6_000_000

    /// Its own name, to change or remove it later.
    static func identifier(_ conversation: String, _ id: String) -> String { "\(conversation)/\(id)" }

    /// The chat a notification is about.
    static func conversation(_ content: UNNotificationContent) -> String? { content.userInfo["conversation"] as? String }

    /// It's gone once there's nothing unread in the chat. Not for reactions
    /// and what you wrote, which don't count, nor when you were rung for a
    /// call that you may have read about long before.
    static func isUnread(_ content: UNNotificationContent) -> Bool {
        content.userInfo["reaction"] == nil && content.userInfo["unsent"] == nil && content.userInfo["rang"] == nil
    }

    /// Somebody called, or started a call for whoever wants to join.
    static func isCall(_ content: UNNotificationContent) -> Bool { content.userInfo["video"] != nil }
    static func isStarted(_ content: UNNotificationContent) -> Bool { content.userInfo["started"] != nil }

    /// The same as `identifier`, also for those that came as a push, which
    /// iOS gave names of its own.
    static func identifier(_ content: UNNotificationContent) -> String? {
        guard let conversation = conversation(content), let id = content.userInfo["id"] as? String else { return nil }
        return identifier(conversation, id)
    }

    /// `free`: not in a call, so that another can be joined.
    static func content(
        _ announcement: Announcement, _ client: TetherClient, sound: Bool, photo: UNNotificationAttachment? = nil, free: Bool = true
    ) -> UNNotificationContent {
        let hidden = announcement.senderUserId.isEmpty
        let begun = announcement.kind.started && !hidden
        let conversation = try? client.conversation(conversationId: announcement.conversationId)
        let content = UNMutableNotificationContent()
        // Who started a call is in its words, so over them it says where.
        content.title = begun ? announcement.title : announcement.senderUsername
        content.subtitle = announcement.group && !begun ? announcement.title : ""
        content.body = announcement.text
        content.sound = sound ? .default : nil
        // Together per chat, unless that would say how many are from whom.
        content.threadIdentifier = hidden ? "tether" : announcement.conversationId
        content.badge = (try? client.unreadTotal()).map { NSNumber(value: $0) }
        var info: [String: Any] = ["conversation": announcement.conversationId, "id": announcement.id]
        if let photo { content.attachments = [photo] }
        switch announcement.kind {
        case .missedCall(let video):
            info["video"] = video
            if announcement.group { info["rang"] = true }
            if !announcement.group, !hidden {
                content.categoryIdentifier = missed
            } else if !hidden, free, conversation?.ongoingCall != nil {
                // It's still going on without you.
                content.categoryIdentifier = started
            }
        case .callStarted(let video):
            info["video"] = video
            info["started"] = true
            if !hidden, free { content.categoryIdentifier = started }
        case .reaction: info["reaction"] = true
        case .notSent: info["unsent"] = true
        default: if announcement.canReply { content.categoryIdentifier = chat }
        }
        content.userInfo = info
        if hidden { return content }

        // A communication notification: shown with the sender's picture.
        let picture = Pictures.of(client, announcement.senderUserId, announcement.senderUsername)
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
        if announcement.group, let picture = Pictures.of(client, announcement.conversationId, announcement.title).pngData() {
            intent.setImage(INImage(imageData: picture), forParameterNamed: \.speakableGroupName)
        }
        let interaction = INInteraction(intent: intent, response: nil)
        interaction.direction = .incoming
        interaction.donate(completion: nil)
        // iOS puts the sender's name over it, whatever the title was.
        let shown = !begun ? intent : INSendMessageIntent(
            recipients: [me], outgoingMessageType: .outgoingMessageText, content: announcement.text, speakableGroupName: nil,
            conversationIdentifier: announcement.conversationId, serviceName: nil,
            sender: person(announcement.senderUserId, announcement.title, picture), attachments: nil
        )
        return (try? content.updating(from: shown)) ?? content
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
    @discardableResult
    static func within<T: Sendable>(seconds: Double, _ work: @escaping @Sendable () async -> T?) async -> T? {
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

/// Pictures for notifications, the same as in the app: the one of someone or
/// of a group, or the name's initials on the colours that go with it.
enum Pictures {
    static func of(_ client: TetherClient, _ id: String, _ name: String) -> UIImage {
        let whole = CGRect(x: 0, y: 0, width: 192, height: 192)
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        format.opaque = true
        return UIGraphicsImageRenderer(size: whole.size, format: format).image { renderer in
            UIColor.white.setFill()
            renderer.fill(whole)
            if let own = (try? client.picture(id: id)).flatMap({ UIImage(data: $0) }), own.size.width > 0, own.size.height > 0 {
                // Filled, cropped to the middle.
                let scale = max(whole.width / own.size.width, whole.height / own.size.height)
                let size = CGSize(width: own.size.width * scale, height: own.size.height * scale)
                own.draw(in: CGRect(x: whole.midX - size.width / 2, y: whole.midY - size.height / 2, width: size.width, height: size.height))
            } else {
                let hue = hue(name, client)
                let colours = [hue.upper.cg, hue.lower.cg] as CFArray
                if let ground = CGGradient(colorsSpace: nil, colors: colours, locations: nil) {
                    renderer.cgContext.drawLinearGradient(
                        ground, start: .zero, end: CGPoint(x: whole.maxX, y: whole.maxY), options: []
                    )
                }
                write(faceOf(name: name).initials, hue.written.ui, in: whole)
            }
        }
    }

    private static func hue(_ name: String, _ client: TetherClient) -> Hue {
        let (people, groups) = ((try? client.conversations()) ?? []).names
        let known = try? client.hues(people: people, groups: groups)
        return Hue(Int(known?.of[name] ?? hueOf(name: name)))
    }

    private static func write(_ initials: String, _ colour: UIColor, in whole: CGRect) {
        let letters = initials as NSString
        let attributes: [NSAttributedString.Key: Any] = [
            .font: UIFont.systemFont(ofSize: whole.height * 0.42, weight: .semibold), .foregroundColor: colour,
        ]
        let size = letters.size(withAttributes: attributes)
        letters.draw(at: CGPoint(x: whole.midX - size.width / 2, y: whole.midY - size.height / 2), withAttributes: attributes)
    }
}

extension AnnouncementKind {
    /// Somebody started a call in a group, for whoever wants to join.
    var started: Bool { if case .callStarted = self { true } else { false } }
}

extension [Conversation] {
    /// Everybody in them, and the groups, by id.
    var names: (people: [String: String], groups: [String: String]) {
        var (people, groups): ([String: String], [String: String]) = ([:], [:])
        for chat in self {
            for person in chat.members { people[person.userId] = person.username }
            if chat.kind == .group { groups[chat.id] = chat.title }
        }
        return (people, groups)
    }
}

extension Tone {
    var ui: UIColor {
        let (red, green, blue) = parts
        return UIColor(red: red, green: green, blue: blue, alpha: 1)
    }

    var cg: CGColor {
        let (red, green, blue) = parts
        return CGColor(srgbRed: red, green: green, blue: blue, alpha: 1)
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
