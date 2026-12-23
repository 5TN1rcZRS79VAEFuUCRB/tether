import AVKit
import SwiftUI
import UniformTypeIdentifiers

/// A video in the chat: its first frame, and a tap plays it.
struct VideoMessageView: View {
    let client: TetherClient
    let attachment: Attachment
    @Environment(AppModel.self) private var model
    @State private var loaded: UIImage?
    @State private var loading = false
    @State private var failed = false
    @State private var playing: SharedFile?

    private static let posters = NSCache<NSString, UIImage>()
    private var poster: UIImage? { loaded ?? Self.posters.object(forKey: attachment.fileId as NSString) }
    /// Videos already fetched, still only in memory.
    private static let videos = {
        let cache = NSCache<NSString, NSData>()
        cache.totalCostLimit = 60_000_000
        return cache
    }()

    var body: some View {
        Button(action: play) {
            ZStack {
                if let poster, let pixels = attachment.pixels(poster) {
                    Image(uiImage: poster).resizable().chatSize(pixels)
                } else if let pixels = attachment.pixels(nil) {
                    Color(white: 0.15).chatSize(pixels)
                } else {
                    Color(white: 0.15).frame(width: 240, height: 135)
                }
                Group {
                    if loading { ProgressView().tint(.white) } else { Image(systemName: "play.fill").font(.title2) }
                }
                .frame(width: 54, height: 54)
                .background(.black.opacity(0.6), in: .circle)
                .foregroundStyle(.white)
            }
            .clipShape(.rect(cornerRadius: 12))
        }
        .buttonStyle(.plain)
        .disabled(loading)
        .accessibilityLabel("Play Video")
        .task(id: attachment.fileId) { await loadPoster() }
        .fullScreenCover(item: $playing) { file in
            VideoScreen(url: file.url) { playing = nil }.onDisappear { file.delete() }
        }
        // It would cover the call.
        .onChange(of: model.calls.active?.uuid) { playing = nil }
        if failed { Text("Couldn't play it").font(.caption).foregroundStyle(.secondary) }
    }

    private func fetch() async throws -> Data {
        let id = attachment.fileId as NSString
        if let known = Self.videos.object(forKey: id) { return known as Data }
        let data = try await client.downloadAttachment(attachment: attachment)
        Self.videos.setObject(data as NSData, forKey: id, cost: data.count)
        return data
    }

    /// AVFoundation picks its reader by the file's ending.
    private var fileName: String {
        let ending = UTType(mimeType: attachment.mime)?.preferredFilenameExtension ?? "mp4"
        return "video.\(ending)"
    }

    private func loadPoster() async {
        let id = attachment.fileId as NSString
        if let known = Self.posters.object(forKey: id) {
            loaded = known
            return
        }
        guard attachment.size < inlineLimit, let data = try? await fetch(), let file = try? SharedFile(data, name: fileName) else { return }
        defer { file.delete() }
        let generator = AVAssetImageGenerator(asset: AVURLAsset(url: file.url))
        generator.appliesPreferredTrackTransform = true
        generator.maximumSize = CGSize(width: 1200, height: 1200)
        guard let frame = try? await generator.image(at: .zero).image else { return }
        let image = UIImage(cgImage: frame, scale: 2, orientation: .up)
        Self.posters.setObject(image, forKey: id)
        loaded = image
    }

    private func play() {
        loading = true
        failed = false
        Task {
            do { playing = try SharedFile(try await fetch(), name: fileName) } catch { failed = true }
            loading = false
        }
    }
}

/// A video on the whole screen, with Done always in reach.
private struct VideoScreen: View {
    let url: URL
    let onDone: () -> Void
    @State private var player: AVPlayer

    init(url: URL, onDone: @escaping () -> Void) {
        self.url = url
        self.onDone = onDone
        _player = State(initialValue: AVPlayer(url: url))
    }

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Button("Done", action: onDone).bold().padding()
                Spacer()
            }
            VideoPlayer(player: player)
        }
        .background(.black)
        .environment(\.colorScheme, .dark)
        .onAppear {
            VoicePlayer.stopCurrent()
            VoicePlayer.useSpeaker()
            player.play()
        }
        .onDisappear {
            player.pause()
            VoicePlayer.doneWithSpeaker()
        }
    }
}

/// A message's text, formatted (see `formatText`), with its links tappable.
struct FormattedText: View {
    let blocks: [TextBlock]

    init(_ text: String) { blocks = formatText(text: text) }

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            ForEach(Array(blocks.enumerated()), id: \.offset) { _, block in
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
            if let media = link.media, media.size < inlineLimit { AttachmentView(client: client, attachment: media) }
        }
        .padding(link.title == nil ? 0 : 10)
        .background(link.title == nil ? AnyShapeStyle(.clear) : AnyShapeStyle(.quaternary), in: .rect(cornerRadius: 12))
        .frame(maxWidth: 320, alignment: .leading)
        .padding(.vertical, 4)
    }
}
