import AVFoundation
import SwiftUI
import UniformTypeIdentifiers

/// A video in the chat: its first frame, and a tap plays it on the whole screen.
struct VideoMessageView: View {
    let client: TetherClient
    let sight: Sight
    @Environment(\.look) private var look
    @State private var loaded: UIImage?

    private var attachment: Attachment { sight.attachment }
    private var poster: UIImage? { loaded ?? Thumbnails.known(attachment) }
    /// How long it is. One that waits for a tap says how much there is to fetch.
    private var note: String? {
        if let length = attachment.durationMs { return clock(Double(length) / 1000) }
        return attachment.size >= inlineLimit && poster == nil ? Int64(attachment.size).formatted(.byteCount(style: .file)) : nil
    }

    var body: some View {
        Button { look?.show(sight) } label: {
            ZStack {
                if let poster, let pixels = attachment.pixels(poster) {
                    Image(uiImage: poster).resizable().chatSize(pixels)
                } else if let pixels = attachment.pixels(nil) {
                    Color.up.chatSize(pixels)
                } else {
                    Color.up.frame(width: 240, height: 135)
                }
                PlaySign()
            }
            .overlay(alignment: .bottom) {
                if poster == nil {
                    Fetching(client: client, attachment: attachment, quiet: true).tint(.white).foregroundStyle(.white).padding(6)
                }
            }
            .overlay(alignment: .bottomTrailing) {
                if let note {
                    Text(note).modifier(OnPicture())
                }
            }
            .clipShape(.rect(cornerRadius: 13))
            .origin(of: sight.id, corner: 13)
            .lands(.pictures)
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Play Video")
        .task(id: attachment.fileId) { loaded = await Thumbnails.load(client, attachment) }
    }
}

/// A few words in the corner of a picture.
struct OnPicture: ViewModifier {
    func body(content: Content) -> some View {
        content
            .font(.look(12, .semibold, like: .caption2))
            .monospacedDigit()
            .foregroundStyle(.white)
            .padding(.horizontal, 7)
            .frame(minHeight: 21)
            .background(.black.opacity(0.55), in: .rect(cornerRadius: 7))
            .padding(8)
    }
}

enum Videos {
    /// A decrypted copy to play from, for whoever asked to delete.
    static func file(_ client: TetherClient, _ attachment: Attachment) async throws -> SharedFile {
        // AVFoundation picks its reader by the file's ending.
        let ending = UTType(mimeType: attachment.mime)?.preferredFilenameExtension ?? "mp4"
        let video = try await client.openAttachment(attachment: attachment)
        return try await offMain { try SharedFile(video, name: "video.\(ending)") }
    }

    static func poster(_ client: TetherClient, _ attachment: Attachment) async throws -> UIImage? {
        let file = try await file(client, attachment)
        defer { file.delete() }
        return await firstFrame(file.url, longest: 1200)
    }
}

extension EnvironmentValues {
    /// Who's in the chat, whose names stand out where they're mentioned.
    @Entry var people: [String] = []
}

/// A message's text, formatted (see `formatText`), with its links tappable, and the emojis that somebody made in place of
/// their names.
struct FormattedText: View {
    let text: String
    let emojis: [CustomEmoji]
    @Environment(\.people) private var people
    @Environment(\.mine) private var mine
    @Environment(AppModel.self) private var model: AppModel?
    @ScaledMetric(relativeTo: .body) private var letters = 16.0

    init(_ text: String, _ emojis: [CustomEmoji]) { (self.text, self.emojis) = (text, emojis) }

    var body: some View {
        VStack(alignment: .leading, spacing: 5) {
            ForEach(Array(formatText(text: text, people: people, emojis: emojis).enumerated()), id: \.offset) { _, block in
                switch block {
                case .paragraph(let spans):
                    words(spans)
                case .code(let text):
                    Text(text)
                        .font(.system(.callout, design: .monospaced))
                        .padding(.horizontal, 11)
                        .padding(.vertical, 9)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(.up, in: .rect(cornerRadius: 10))
                case .quote(let spans):
                    HStack(spacing: 10) {
                        RoundedRectangle(cornerRadius: 1.5).fill(.highest).frame(width: 3)
                        words(spans).foregroundStyle(.dim)
                    }
                    .fixedSize(horizontal: false, vertical: true)
                case .item(let marker, let indent, let spans):
                    HStack(alignment: .firstTextBaseline, spacing: 7) {
                        Text(marker).foregroundStyle(.dim).monospacedDigit()
                        words(spans)
                    }
                    .padding(.leading, CGFloat(indent) * 16)
                }
            }
        }
        .font(.look(16))
        .lineSpacing(3)
        .tint(.linked)
        // Always its whole height: measured short while the chat is still
        // opening, a long message ran on past the end the chat scrolls to.
        .fixedSize(horizontal: false, vertical: true)
    }

    @ViewBuilder
    private func words(_ spans: [TextSpan]) -> some View {
        if let model, model.emojis.any(of: spans) {
            WordsWithEmojis(spans: spans, letters: letters, emojis: model.emojis, styled: styled)
        } else {
            Text(styled(spans))
        }
    }

    private func styled(_ spans: [TextSpan]) -> AttributedString {
        spans.reduce(into: AttributedString()) { whole, span in
            var piece = AttributedString(span.text)
            // Tether's own letters don't get heavier or lean by themselves: each kind is a font.
            if span.code {
                piece.font = .system(.callout, design: .monospaced, weight: span.bold ? .bold : .regular)
            } else if span.bold || span.italic || span.mention {
                piece.font = .look(16, span.mention ? .semibold : !span.italic ? .bold : span.bold ? .boldLeaning : .leaning)
            }
            if span.strike { piece.strikethroughStyle = .single }
            if span.mention { piece.foregroundColor = mine.line }
            if let link = span.link, let url = URL(string: link) {
                piece.link = url
                piece.foregroundColor = .linked
                piece.underlineStyle = .single
            }
            whole += piece
        }
    }
}

/// What a link leads to. The sender's device looked; this one doesn't.
struct LinkCard: View {
    let client: TetherClient
    let link: LinkPreview
    @Environment(\.openURL) private var openURL

    /// The address is the message's own; the rest is what the sender said it is.
    private var site: String {
        let host = URL(string: link.url)?.host() ?? ""
        let short = host.hasPrefix("www.") ? String(host.dropFirst(4)) : host
        guard let site = link.site, site.lowercased() != short else { return short }
        return "\(site) · \(short)"
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            if let title = link.title {
                Button { if let url = URL(string: link.url) { openURL(url) } } label: {
                    VStack(alignment: .leading, spacing: 3) {
                        Text(site).font(.look(12.5, like: .caption)).foregroundStyle(.dim).lineLimit(1)
                        Text(title).font(.look(15, .semibold, like: .subheadline)).foregroundStyle(.ink).lineLimit(2)
                        if let description = link.description {
                            Text(description).font(.look(13.5, like: .footnote)).foregroundStyle(.dim).lineLimit(3)
                        }
                    }
                    .multilineTextAlignment(.leading)
                    .contentShape(.rect)
                }
                .buttonStyle(.dims)
            }
            if let media = link.media, media.size < inlineLimit { AttachmentView(client: client, sight: Sight(attachment: media)) }
        }
        .padding(link.title == nil ? 0 : 12)
        .background(link.title == nil ? .clear : .up, in: .rect(cornerRadius: 13))
        .frame(maxWidth: 330, alignment: .leading)
        .padding(.vertical, 4)
    }
}
