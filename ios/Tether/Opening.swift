import SwiftUI

/// What a chat opens with. It's read before the chat's page comes in, so that everything is there from the first moment on:
/// read only then, a chat came in empty and filled up on the way.
struct Opening: Sendable {
    let conversation: Conversation
    /// The newest ones, back to where it opens.
    let messages: [Message]
    /// How many were asked for. With fewer than that, there's nothing before them.
    let asked: UInt32
    /// The first one that hadn't been read: there's a line over it.
    let newFrom: String?
    let rows: [ShownMessage]
    let opensAt: Scrolling.Spot
    /// What the draft that's there answers.
    private(set) var answered: Message?

    /// A few screens of them. The rest comes once the page is there.
    static let few: UInt32 = 40
    /// At most this many are loaded to show where you left off.
    static let mostUnread: UInt32 = 2000

    /// `wanted`: the message it's opened for, if it's for one.
    static func read(
        _ client: TetherClient, _ id: String, wanted: String?, answered: String? = nil, least: UInt32 = few
    ) throws -> Opening {
        let left = try client.firstUnread(conversationId: id)
        let depth = try left.flatMap { try client.depth(conversationId: id, messageId: $0) }
        let far = try wanted.flatMap { try client.depth(conversationId: id, messageId: $0) }
        let conversation = try client.conversation(conversationId: id)
        let asked = howMany(least, unread: depth ?? 0, wanted: far ?? 0)
        let messages = try client.messages(conversationId: conversation.id, before: nil, limit: asked)
        var opening = Opening(conversation, messages, asked: asked, newFrom: left, wanted: wanted)
        if let answered, let found = try client.message(conversationId: id, messageId: answered), found.body != .deleted {
            opening.answered = found
        }
        return opening
    }

    init(_ conversation: Conversation, _ messages: [Message], asked: UInt32, newFrom: String?, wanted: String? = nil) {
        (self.conversation, self.messages, self.asked, self.newFrom) = (conversation, messages, asked, newFrom)
        rows = shownMessages(messages, newFrom: newFrom, all: messages.count < Int(asked)).bending(like: [])
        if let wanted, messages.contains(where: { $0.id == wanted }) {
            opensAt = .middle(rowShowing(wanted, in: messages, newFrom: newFrom))
        } else {
            opensAt = rows.first(where: \.new).map { .upper($0.id) } ?? .end
        }
    }

    /// From where you left off, unless that's very far, and with the one that's wanted.
    static func howMany(_ least: UInt32, unread: UInt32, wanted: UInt32) -> UInt32 {
        var many = least
        if unread >= many, unread <= mostUnread { many = unread + 50 }
        if wanted >= many { many = wanted + 50 }
        return many
    }

    /// What shows at once, or nearly.
    private var near: [Message] {
        let at = opensAt.row.flatMap { row in rows.firstIndex { $0.id == row } }
        let near = at.map { rows[max(0, $0 - 3) ..< min(rows.count, $0 + 7)] } ?? rows.suffix(9)
        return near.flatMap { $0.album ?? [$0.message] }
    }

    /// The pictures of that,
    var pictures: [Attachment] {
        near.compactMap {
            guard case .attachment(let attachment) = $0.body, attachment.viewable else { return nil }
            return attachment
        }
    }

    /// and the emojis that somebody made: how large they are there, by their ids. (With letters of that size.)
    func emojis(letters: CGFloat) -> [String: CGFloat] {
        var sides: [String: CGFloat] = [:]
        func wants(_ those: [CustomEmoji], _ letters: CGFloat) {
            for emoji in those { sides[emoji.id] = max(sides[emoji.id] ?? 0, EmojiLook.large * letters) }
        }
        for message in near {
            switch message.body {
            case .text(let text, _, let emojis): wants(emojis, !emojis.isEmpty && fewEmoji(text: text, emojis: emojis) ? Words.emoji : letters)
            case .attachment(let attachment): wants(attachment.emojis, letters)
            default: break
            }
            // They're a bit smaller than that.
            wants(message.reactions.compactMap(\.custom), letters)
        }
        return sides
    }
}

/// Reads what a chat opens with, and keeps it until its page takes it.
@MainActor
final class Openings {
    /// It opens after this many seconds at the latest, whatever isn't there yet.
    static let longest = 0.15
    private var ready: (id: String, opening: Opening)?

    func read(_ client: TetherClient, _ emojis: Emojis, _ id: String, wanted: String?) async {
        let began = ContinuousClock.now
        ready = nil
        let answered = Drafts.answered(in: id)
        let opening = await Notice.within(seconds: Self.longest) {
            try? await offMain { try Opening.read(client, id, wanted: wanted, answered: answered) }
        }
        guard let opening else { return }
        ready = (id, opening)
        let left = Self.longest - (ContinuousClock.now - began) / .seconds(1)
        let pictures = opening.pictures.filter { Thumbnails.known($0) == nil }
        let made = opening.emojis(letters: UIFontMetrics(forTextStyle: .body).scaledValue(for: 16))
        guard left > 0, !(pictures.isEmpty && made.isEmpty) else { return }
        await Notice.within(seconds: left) {
            async let read: Void = emojis.look(up: made)
            await Thumbnails.fetch(client, pictures)
            await read
        }
    }

    func of(_ id: String) -> Opening? { ready?.id == id ? ready?.opening : nil }
}
