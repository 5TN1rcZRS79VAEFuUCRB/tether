import Intents
import UIKit
import UserNotifications

/// Runs for each message push (`mutable-content`), even when Tether was
/// swiped away: fetches and decrypts what's waiting, and shows it in place
/// of the push's "New message", with the sender's picture.
final class NotificationService: UNNotificationServiceExtension {
    private var deliver: ((UNNotificationContent) -> Void)?
    private var original: UNNotificationContent?
    private var work: Task<Void, Never>?

    override func didReceive(
        _ request: UNNotificationRequest, withContentHandler contentHandler: @escaping (UNNotificationContent) -> Void
    ) {
        deliver = contentHandler
        original = request.content
        work = Task { [weak self] in
            let content = await Self.fetch()
            self?.finish(content)
        }
    }

    /// iOS is about to stop the extension: show "New message" rather than nothing.
    override func serviceExtensionTimeWillExpire() {
        work?.cancel()
        finish(original ?? UNNotificationContent())
    }

    private func finish(_ content: UNNotificationContent) {
        // Only once, whichever comes first.
        let deliver = deliver
        self.deliver = nil
        deliver?(content)
    }

    /// What to show for this push. Nothing (an empty notification isn't
    /// shown) when the app is live and shows them itself, or when there's
    /// nothing new, such as messages already read on another device.
    private static func fetch() async -> UNNotificationContent {
        let nothing = UNNotificationContent()
        if Shared.LiveMark.held { return nothing }
        let folder = Shared.folder
        guard let key = try? DatabaseKey.get(create: false) else { return nothing }
        let config = ClientConfig(serverUrl: "https://t.3500000.xyz", dataDir: folder.path(percentEncoded: false), dbKey: key)
        guard (try? accountExists(config: config)) == true,
              let client = try? await open(config: config),
              let messages = try? await client.syncForNotifications() else { return nothing }
        let shown = messages.filter { message in
            switch message.body {
            case .text, .attachment: true
            // Calls ring instead.
            default: false
            }
        }.filter { (try? client.conversation(conversationId: $0.conversationId))?.muted != true }
        guard let last = shown.last else { return nothing }
        // All but the newest as notifications of their own, quietly.
        let center = UNUserNotificationCenter.current()
        for message in shown.dropLast() {
            guard let content = content(message, client, sound: false) else { continue }
            try? await center.add(UNNotificationRequest(identifier: message.id, content: content, trigger: nil))
        }
        return content(last, client, sound: true) ?? nothing
    }

    private static func content(_ message: Message, _ client: TetherClient, sound: Bool) -> UNNotificationContent? {
        guard let conversation = try? client.conversation(conversationId: message.conversationId) else { return nil }
        let group = conversation.kind == .group
        let content = UNMutableNotificationContent()
        content.title = message.senderUsername
        content.subtitle = group ? conversation.title : ""
        content.body = message.preview
        content.threadIdentifier = conversation.id
        // The app clears and opens notifications by this, as its own.
        content.userInfo = ["conversation": conversation.id]
        content.sound = sound ? .default : nil
        if conversation.state == .active { content.categoryIdentifier = Shared.chatCategory }

        // A communication notification: shown with the sender's picture.
        let sender = person(message.senderUserId, message.senderUsername, Pictures.person(client, message.senderUserId, message.senderUsername))
        let others = conversation.members.filter { $0.userId != message.senderUserId }
        let me = INPerson(
            personHandle: INPersonHandle(value: "me", type: .unknown), nameComponents: nil, displayName: nil,
            image: nil, contactIdentifier: nil, customIdentifier: nil, isMe: true
        )
        let intent = INSendMessageIntent(
            recipients: group ? others.map { person($0.userId, $0.username, nil) } + [me] : [me],
            outgoingMessageType: .outgoingMessageText,
            content: message.preview,
            speakableGroupName: group ? INSpeakableString(spokenPhrase: conversation.title) : nil,
            conversationIdentifier: conversation.id,
            serviceName: nil,
            sender: sender,
            attachments: nil
        )
        if group, let picture = Pictures.group(client, conversation).pngData() {
            intent.setImage(INImage(imageData: picture), forParameterNamed: \.speakableGroupName)
        }
        let interaction = INInteraction(intent: intent, response: nil)
        interaction.direction = .incoming
        interaction.donate(completion: nil)
        return (try? content.updating(from: intent)) ?? content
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
        (try? client.picture(id: id)).flatMap { $0 }.flatMap(UIImage.init(data:))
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
