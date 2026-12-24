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

    var body: some View {
        Button { look?.show(sight) } label: {
            ZStack {
                if let poster, let pixels = attachment.pixels(poster) {
                    Image(uiImage: poster).resizable().chatSize(pixels)
                } else if let pixels = attachment.pixels(nil) {
                    Color(white: 0.15).chatSize(pixels)
                } else {
                    Color(white: 0.15).frame(width: 240, height: 135)
                }
                Image(systemName: "play.fill")
                    .font(.title2)
                    .frame(width: 54, height: 54)
                    .background(.black.opacity(0.6), in: .circle)
                    .foregroundStyle(.white)
            }
            .overlay(alignment: .bottom) {
                if poster == nil {
                    Fetching(client: client, attachment: attachment, quiet: true).tint(.white).foregroundStyle(.white).padding(6)
                }
            }
            .overlay(alignment: .bottomTrailing) {
                if let length = attachment.durationMs {
                    Text(clock(Double(length) / 1000))
                        .font(.caption2.monospacedDigit())
                        .foregroundStyle(.white)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(.black.opacity(0.6), in: .capsule)
                        .padding(6)
                }
            }
            .clipShape(.rect(cornerRadius: 12))
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Play Video")
        .task(id: attachment.fileId) { loaded = await Thumbnails.load(client, attachment) }
    }
}

/// Videos already fetched, still only in memory.
@MainActor
enum Videos {
    private static let fetched = {
        let cache = NSCache<NSString, NSData>()
        cache.totalCostLimit = 60_000_000
        return cache
    }()

    /// A decrypted copy to play from, for whoever asked to delete.
    static func file(_ client: TetherClient, _ attachment: Attachment) async throws -> SharedFile {
        // AVFoundation picks its reader by the file's ending.
        let ending = UTType(mimeType: attachment.mime)?.preferredFilenameExtension ?? "mp4"
        return try SharedFile(try await data(client, attachment), name: "video.\(ending)")
    }

    static func firstFrame(_ client: TetherClient, _ attachment: Attachment) async throws -> UIImage? {
        let file = try await file(client, attachment)
        defer { file.delete() }
        let generator = AVAssetImageGenerator(asset: AVURLAsset(url: file.url))
        generator.appliesPreferredTrackTransform = true
        generator.maximumSize = CGSize(width: 1200, height: 1200)
        return (try? await generator.image(at: .zero).image).map { UIImage(cgImage: $0, scale: 2, orientation: .up) }
    }

    private static func data(_ client: TetherClient, _ attachment: Attachment) async throws -> Data {
        let id = attachment.fileId as NSString
        if let known = fetched.object(forKey: id) { return known as Data }
        let data = try await client.downloadAttachment(attachment: attachment)
        fetched.setObject(data as NSData, forKey: id, cost: data.count)
        return data
    }
}

extension EnvironmentValues {
    /// Who's in the chat, whose names stand out where they're mentioned.
    @Entry var people: [String] = []
}

/// A message's text, formatted (see `formatText`), with its links tappable.
struct FormattedText: View {
    let text: String
    @Environment(\.people) private var people

    init(_ text: String) { self.text = text }

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            ForEach(Array(formatText(text: text, people: people).enumerated()), id: \.offset) { _, block in
                switch block {
                case .paragraph(let spans):
                    Text(styled(spans))
                case .code(let text):
                    Text(text)
                        .font(.system(.callout, design: .monospaced))
                        .padding(8)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(.secondary.opacity(0.12), in: .rect(cornerRadius: 6))
                case .quote(let spans):
                    HStack(spacing: 8) {
                        RoundedRectangle(cornerRadius: 1.5).fill(.secondary.opacity(0.5)).frame(width: 3)
                        Text(styled(spans)).foregroundStyle(.secondary)
                    }
                    .fixedSize(horizontal: false, vertical: true)
                case .item(let marker, let indent, let spans):
                    HStack(alignment: .firstTextBaseline, spacing: 6) {
                        Text(marker).foregroundStyle(.secondary).monospacedDigit()
                        Text(styled(spans))
                    }
                    .padding(.leading, CGFloat(indent) * 16)
                }
            }
        }
        // Always its whole height: measured short while the chat is still
        // opening, a long message ran on past the end the chat scrolls to.
        .fixedSize(horizontal: false, vertical: true)
    }

    private func styled(_ spans: [TextSpan]) -> AttributedString {
        spans.reduce(into: AttributedString()) { whole, span in
            var piece = AttributedString(span.text)
            var intent: InlinePresentationIntent = []
            if span.bold { intent.insert(.stronglyEmphasized) }
            if span.italic { intent.insert(.emphasized) }
            if span.strike { intent.insert(.strikethrough) }
            if span.code { intent.insert(.code) }
            if !intent.isEmpty { piece.inlinePresentationIntent = intent }
            if span.mention {
                piece.foregroundColor = Color.accentColor
                piece.inlinePresentationIntent = .stronglyEmphasized
            }
            if let link = span.link, let url = URL(string: link) {
                piece.link = url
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
                    VStack(alignment: .leading, spacing: 2) {
                        Text(site).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                        Text(title).font(.subheadline.bold()).lineLimit(2)
                        if let description = link.description {
                            Text(description).font(.caption).foregroundStyle(.secondary).lineLimit(3)
                        }
                    }
                    .multilineTextAlignment(.leading)
                }
                .buttonStyle(.plain)
            }
            if let media = link.media, media.size < inlineLimit { AttachmentView(client: client, sight: Sight(attachment: media)) }
        }
        .padding(link.title == nil ? 0 : 10)
        .background(link.title == nil ? AnyShapeStyle(.clear) : AnyShapeStyle(.quaternary), in: .rect(cornerRadius: 12))
        .frame(maxWidth: 320, alignment: .leading)
        .padding(.vertical, 4)
    }
}
