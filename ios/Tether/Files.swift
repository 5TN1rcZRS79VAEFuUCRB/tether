import SwiftUI
import UniformTypeIdentifiers

extension UIImage {
    /// Drawn the right way up. Photos are saved sideways with a note saying
    /// which way is up, and not every app reads the note.
    func upright() -> UIImage {
        guard imageOrientation != .up else { return self }
        let format = UIGraphicsImageRendererFormat()
        format.scale = scale
        format.opaque = true
        format.preferredRange = .standard
        return UIGraphicsImageRenderer(size: size, format: format).image { _ in draw(in: CGRect(origin: .zero, size: size)) }
    }
}

/// The room a picture or video gets in the chat: the same before it's loaded
/// as after, so nothing moves when it comes.
extension View {
    func chatSize(_ pixels: CGSize) -> some View {
        // Small ones, as most GIFs are, would be tiny in the screen's own pixels.
        let (width, height) = (pixels.width, pixels.height)
        let scale = min(1, 280 / width, 320 / height)
        return aspectRatio(width / height, contentMode: .fit).frame(maxWidth: width * scale, alignment: .leading)
    }
}

extension Attachment {
    /// What the sender said or this device measured, or else what was loaded.
    func pixels(_ loaded: UIImage?) -> CGSize? {
        if let width, let height { return CGSize(width: Double(width), height: Double(height)) }
        return loaded.map { CGSize(width: $0.size.width * $0.scale, height: $0.size.height * $0.scale) }
    }
}

/// Files up to this size are fetched without asking.
let inlineLimit: UInt64 = 20_000_000

/// Get something for as long as it's wanted: when there's no connection, it's
/// tried again after a while. Nil if it can't be had at all.
@MainActor
func keepTrying<T>(_ get: () async throws -> T?) async -> T? {
    var wait = 2.0
    while !Task.isCancelled {
        do { return try await get() } catch TetherError.Network {} catch { return nil }
        try? await Task.sleep(for: .seconds(wait))
        wait = min(wait * 2, 30)
    }
    return nil
}

/// A file is being fetched: how much of it is here, once that takes a moment.
struct Fetching: View {
    let client: TetherClient
    let attachment: Attachment
    /// Shows nothing before that, where a picture will be.
    var quiet = false
    @State private var percent: UInt8?

    var body: some View {
        VStack(spacing: 2) {
            if !quiet || percent != nil { ProgressView() }
            if let percent, percent > 0 { Text("\(percent)%").font(.fixed(11, .medium)).monospacedDigit().fixedSize() }
        }
        .frame(minWidth: 1, minHeight: 1)
        .task(id: attachment.fileId) {
            try? await Task.sleep(for: .milliseconds(600))
            while !Task.isCancelled {
                percent = client.downloaded(attachment: attachment)
                try? await Task.sleep(for: .milliseconds(250))
            }
        }
    }
}

/// Pictures as small as the chat needs them, and videos' first frames, by file.
@MainActor
enum Thumbnails {
    private static let cache = NSCache<NSString, UIImage>()

    /// At once when it was shown before, so scrolling back doesn't flicker.
    static func known(_ attachment: Attachment) -> UIImage? { cache.object(forKey: attachment.fileId as NSString) }

    /// It was seen already, before it was sent.
    static func keep(_ image: UIImage, for attachment: Attachment) { cache.setObject(image, forKey: attachment.fileId as NSString) }

    /// Your own is stored by now, as another file than it was known as until then.
    static func keep(_ made: Attachment, as stored: Attachment) { if let image = known(made) { keep(image, for: stored) } }

    /// Nil if it can't be had, or is too big to fetch without being asked to.
    static func load(_ client: TetherClient, _ attachment: Attachment) async -> UIImage? {
        if let known = known(attachment) { return known }
        guard !attachment.made, attachment.size < inlineLimit || client.isHere(attachment: attachment) else { return nil }
        let image: UIImage? = await keepTrying {
            if attachment.isVideo { return try await Videos.poster(client, attachment) }
            let data = try await client.downloadAttachment(attachment: attachment)
            return try await offMain { thumbnail(data) }
        }
        if let image { cache.setObject(image, forKey: attachment.fileId as NSString) }
        return image
    }

    /// Those of them that needn't come from the server, all at once.
    static func fetch(_ client: TetherClient, _ attachments: [Attachment]) async {
        let here = (try? await offMain { attachments.filter { client.isHere(attachment: $0) } }) ?? []
        await withTaskGroup(of: Void.self) { all in
            for attachment in here { all.addTask { _ = await load(client, attachment) } }
        }
    }
}

struct AttachmentView: View {
    let client: TetherClient
    let sight: Sight
    /// Without it, only the picture is shown, not the file's name.
    var named = false
    @Environment(\.look) private var look
    @Environment(\.speaker) private var hue
    @Environment(OpenedFile.self) private var opened: OpenedFile?
    @State private var loaded: UIImage?
    @State private var moving: Data?
    @State private var failed = false

    private var attachment: Attachment { sight.attachment }
    private var picture: Bool { attachment.mime.hasPrefix("image/") && attachment.viewable }

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            if picture, let image = loaded ?? Thumbnails.known(attachment), let pixels = attachment.pixels(image) {
                Image(uiImage: image)
                    .resizable()
                    .chatSize(pixels)
                    .overlay { if let moving { MovingPicture(data: moving).id(attachment.fileId).allowsHitTesting(false).accessibilityHidden(true) } }
                    .clipShape(.rect(cornerRadius: 13))
                    .origin(of: sight.id, corner: 13)
                    .lands(.pictures)
                    .modifier(Among(words: named))
                    // Else the moving picture over it is there once more.
                    .accessibilityElement()
                    .accessibilityLabel(attachment.spoken)
                    .accessibilityIdentifier(attachment.name)
                    .accessibilityAddTraits(.isButton)
                    .accessibilityHint("Shows it larger")
                    .onTapGesture { look?.show(sight) }
            } else if picture, !failed, let pixels = attachment.pixels(nil) {
                Rectangle()
                    .fill(.up)
                    .chatSize(pixels)
                    .overlay { Fetching(client: client, attachment: attachment, quiet: true) }
                    .clipShape(.rect(cornerRadius: 13))
                    .modifier(Among(words: named))
                    .accessibilityHidden(true)
            } else if attachment.isVideo {
                VideoMessageView(client: client, sight: sight).modifier(Among(words: named))
            } else if attachment.mime.hasPrefix("audio/"), named {
                Text(attachment.name).font(.look(15, .semibold))
                VoiceMessageView(client: client, attachment: attachment)
            } else if named {
                Button { opened?.open(client, attachment) } label: {
                    FileCard(client: client, attachment: attachment, loading: opened?.loading == attachment.fileId)
                        .lands(.file(sight.message?.id ?? ""))
                        .contentShape(.rect)
                }
                .buttonStyle(.dims)
                .modifier(Among(words: true))
                .accessibilityHint("Opens it")
            }
            if let caption = attachment.caption { FormattedText(caption, attachment.emojis).lands(.words) }
        }
        .task(id: attachment.fileId) {
            guard picture else { return }
            loaded = await Thumbnails.load(client, attachment)
            // Scrolling past it stops the loading; that's no failure.
            failed = loaded == nil && !Task.isCancelled
            moving = await attachment.moving(client)
        }
    }
}

/// A file that isn't shown in the chat itself.
struct FileCard: View {
    let client: TetherClient
    let attachment: Attachment
    var loading = false
    @Environment(\.speaker) private var hue

    var body: some View {
        HStack(spacing: 11) {
            Group {
                if loading { Fetching(client: client, attachment: attachment) } else {
                    Image(sign: attachment.mime.hasPrefix("image/") ? .image : .fileText).across(20).foregroundStyle(hue.line)
                }
            }
            .frame(width: 38, height: 38)
            .background(hue.middle, in: .rect(cornerRadius: 9))
            VStack(alignment: .leading, spacing: 1) {
                Text(attachment.name).font(.look(15, .semibold)).lineLimit(1).truncationMode(.middle)
                Text(Int64(attachment.size).formatted(.byteCount(style: .file)))
                    .font(.look(12.5, like: .caption))
                    .foregroundStyle(.dim)
            }
            Spacer(minLength: 0)
        }
        .padding(10)
        .frame(maxWidth: 330)
        .background(.up, in: .rect(cornerRadius: 12))
    }
}

/// A picture or video filling a small square.
struct SmallPicture: View {
    let client: TetherClient
    let attachment: Attachment
    @State private var loaded: UIImage?

    var body: some View {
        Rectangle()
            .fill(.higher)
            .aspectRatio(1, contentMode: .fit)
            .overlay {
                if let image = loaded ?? Thumbnails.known(attachment) { Image(uiImage: image).resizable().scaledToFill() }
            }
            .overlay {
                if attachment.isVideo {
                    // On very small ones, too.
                    GeometryReader { geometry in
                        PlaySign(across: min(34, geometry.size.width * 0.6)).frame(maxWidth: .infinity, maxHeight: .infinity)
                    }
                }
            }
            .clipShape(.rect(cornerRadius: 5))
            .contentShape(.rect)
            .accessibilityElement()
            .accessibilityLabel(attachment.spoken)
            .task(id: attachment.fileId) { loaded = await Thumbnails.load(client, attachment) }
    }
}

/// A picture or a file with words over and under it, in a chat.
private struct Among: ViewModifier {
    let words: Bool

    func body(content: Content) -> some View { content.padding(.top, words ? 4 : 0).padding(.bottom, words ? 3 : 0) }
}

/// On a video: a tap plays it.
struct PlaySign: View {
    var across: CGFloat = 54

    var body: some View {
        Image(sign: .play)
            .across(across * 0.44)
            // It's drawn a little left of its middle.
            .offset(x: across * 0.03)
            .foregroundStyle(.white)
            .frame(width: across, height: across)
            .background(.black.opacity(0.55), in: .circle)
            .accessibilityHidden(true)
    }
}

/// A picture no bigger than the chat (or the screen, with `longest`) needs,
/// however huge the file says it is.
func thumbnail(_ data: Data, longest: Int = 1200) -> UIImage? {
    guard let source = CGImageSourceCreateWithData(data as CFData, nil) else { return nil }
    let options: [CFString: Any] = [
        kCGImageSourceCreateThumbnailFromImageAlways: true,
        kCGImageSourceCreateThumbnailWithTransform: true,
        kCGImageSourceThumbnailMaxPixelSize: longest,
    ]
    return CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary).map { UIImage(cgImage: $0, scale: 2, orientation: .up) }
}

/// A decrypted attachment on its way to wherever the person saves it;
/// deleted once the share sheet closes.
struct SharedFile: Identifiable {
    let id = UUID()
    /// One file, or several shared together (an album).
    let urls: [URL]
    var url: URL { urls[0] }

    init(_ data: Data, name: String) throws {
        try self.init([(data, name)])
    }

    /// One that may be big, a piece at a time.
    init(_ file: OpenFile, name: String) throws {
        try self.init([(Data(), name)])
        let out = try FileHandle(forWritingTo: url)
        defer { try? out.close() }
        while case let part = file.read(at: try out.offset(), most: 1_000_000), !part.isEmpty { try out.write(contentsOf: part) }
    }

    init(_ files: [(Data, String)]) throws {
        let folder = FileManager.default.temporaryDirectory.appending(path: "share-\(id.uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        var urls: [URL] = []
        for (data, name) in files {
            // The sender picks the name: keep it inside the folder.
            let safe = name.replacing("/", with: "_")
            var url = folder.appending(path: safe.isEmpty || safe.hasPrefix(".") ? "file\(safe)" : safe)
            // Two with the same name: number the later one.
            var number = 2
            while urls.contains(url) {
                let base = (safe as NSString).deletingPathExtension, ext = (safe as NSString).pathExtension
                url = folder.appending(path: ext.isEmpty ? "\(base) (\(number))" : "\(base) (\(number)).\(ext)")
                number += 1
            }
            try data.write(to: url, options: .completeFileProtection)
            urls.append(url)
        }
        self.urls = urls
    }

    func delete() {
        try? FileManager.default.removeItem(at: url.deletingLastPathComponent())
    }
}

struct ShareSheet: UIViewControllerRepresentable {
    let file: SharedFile

    func makeUIViewController(context: Context) -> UIActivityViewController {
        UIActivityViewController(activityItems: file.urls, applicationActivities: nil)
    }

    func updateUIViewController(_ controller: UIActivityViewController, context: Context) {}
}

/// Pictures, videos and files sent together: the pictures one at a time,
/// swiped through, then the files and the caption.
struct AlbumView: View {
    let client: TetherClient
    /// In their order.
    let members: [Message]
    @Environment(\.look) private var look

    private var all: [Sight] {
        members.compactMap {
            if case .attachment(let attachment) = $0.body { Sight(attachment: attachment, message: $0) } else { nil }
        }
    }

    /// The picture showing, swiping through them.
    @State private var page = 0

    var body: some View {
        let side: CGFloat = 260
        let all = all
        let pictures = all.filter(\.attachment.viewable)
        let large = pictures.firstIndex { $0.id == Origins.shared.away }
        VStack(alignment: .leading, spacing: 4) {
            if !pictures.isEmpty {
                // One at a time: swipe sideways for the next.
                TabView(selection: $page) {
                    ForEach(Array(pictures.enumerated()), id: \.element.id) { index, sight in
                        Group {
                            if sight.attachment.isVideo {
                                VideoMessageView(client: client, sight: sight).frame(width: side, height: side).clipped()
                            } else {
                                AlbumSquare(client: client, sight: sight, side: side) { look?.show(sight) }
                            }
                        }
                        .tag(index)
                    }
                }
                .tabViewStyle(.page(indexDisplayMode: pictures.count > 1 ? .always : .never))
                .indexViewStyle(.page(backgroundDisplayMode: .always))
                .frame(width: side, height: side)
                .clipShape(.rect(cornerRadius: 13))
                // With the one that's shown large, its dots are gone too.
                .opacity(large == nil ? 1 : 0)
                .animation(large == nil ? .easeOut(duration: 0.1) : nil, value: large == nil)
                .overlay(alignment: .topTrailing) {
                    if pictures.count > 1 {
                        Text("\(page + 1)/\(pictures.count)")
                            .modifier(OnPicture())
                            .allowsHitTesting(false)
                            .accessibilityLabel("\(page + 1) of \(pictures.count)")
                            .opacity(large == nil ? 1 : 0)
                            .animation(.easeOut(duration: 0.15), value: large == nil)
                    }
                }
                // Turned to another one there: that goes back into its place from there.
                .onChange(of: large) { if let large { withTransaction(.still) { page = large } } }
                // All of them together have one place.
                .environment(\.flying, nil)
                .lands(.pictures)
                .modifier(Among(words: true))
            }
            ForEach(all.filter { !$0.attachment.viewable }) { other in
                AttachmentView(client: client, sight: Sight(attachment: other.attachment.withoutCaption, message: other.message), named: true)
            }
            ForEach(all.filter { $0.attachment.caption != nil }) { said in
                FormattedText(said.attachment.caption ?? "", said.attachment.emojis).lands(.words)
            }
        }
    }
}

/// One picture of an album, cut to a square; a tap shows it whole.
private struct AlbumSquare: View {
    let client: TetherClient
    let sight: Sight
    let side: CGFloat
    let onTap: () -> Void
    @State private var loaded: UIImage?
    @State private var moving: Data?

    private var attachment: Attachment { sight.attachment }

    var body: some View {
        Group {
            if let image = loaded ?? Thumbnails.known(attachment) {
                Image(uiImage: image).resizable().scaledToFill()
                    .overlay { if let moving { MovingPicture(data: moving).id(attachment.fileId).allowsHitTesting(false).accessibilityHidden(true) } }
            } else {
                Rectangle().fill(.up).overlay { Fetching(client: client, attachment: attachment, quiet: true) }
            }
        }
        .frame(width: side, height: side)
        .clipShape(.rect(cornerRadius: 13))
        .origin(of: sight.id, corner: 13)
        .contentShape(.rect)
        .accessibilityElement()
        .accessibilityLabel(attachment.spoken)
        .accessibilityIdentifier(attachment.name)
        .accessibilityAddTraits(.isButton)
        .accessibilityHint("Shows it larger")
        .onTapGesture(perform: onTap)
        .task(id: attachment.fileId) {
            loaded = await Thumbnails.load(client, attachment)
            moving = await attachment.moving(client)
        }
    }
}

extension Attachment {
    /// For an album, which shows what's written with it once, under it all.
    var withoutCaption: Attachment {
        var copy = self
        copy.caption = nil
        return copy
    }
}

extension Attachment {
    /// Names the file on this device: the same before and after it's
    /// uploaded, unlike its blobId.
    var fileId: String { sha256.base64EncodedString() }

    /// Your own that has yet to be stored, and is only known by how it looks.
    var made: Bool { key.isEmpty }

    /// One that has only just been picked, for the message with that id.
    init(made picked: Picks.Ready, for id: String, caption: String?, _ emojis: [CustomEmoji], album: Album?) {
        let seen = picked.preview.map { ($0.size.width * $0.scale, $0.size.height * $0.scale) }
        self.init(
            blobId: "", key: Data(), sha256: Data(id.utf8), size: UInt64((try? FileManager.default.size(of: picked.file.url)) ?? 0),
            mime: picked.file.mime, name: picked.file.name, caption: caption, voice: false, durationMs: nil, loudness: Data(),
            width: seen.map { UInt32($0.0) }, height: seen.map { UInt32($0.1) }, album: album, emojis: caption == nil ? [] : emojis
        )
    }
}
