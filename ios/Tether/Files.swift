import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

/// Something picked to send.
struct Outgoing {
    let data: Data
    let mime: String
    let name: String

    struct Failure: LocalizedError {
        let errorDescription: String?
        static let tooBig = Failure(errorDescription: "That file is too big to send (100 MB at most).")
        static let unreadable = Failure(errorDescription: "Couldn't read that file.")
    }

    /// What the server takes (the proto crate's MAX_BLOB_SIZE), less room for encryption.
    private static let limit = 100 * 1024 * 1024 - 1024

    private init(data: Data, mime: String, name: String) throws {
        guard data.count <= Self.limit else { throw Failure.tooBig }
        self.data = data
        self.mime = mime
        self.name = name
    }

    /// One just taken.
    init(photo: UIImage) throws {
        guard let jpeg = photo.upright().jpegData(compressionQuality: 0.9) else { throw Failure.unreadable }
        try self.init(data: jpeg, mime: "image/jpeg", name: "Photo.jpg")
    }

    /// One that was copied.
    init(gif data: Data) throws {
        try self.init(data: data, mime: "image/gif", name: "Picture.gif")
    }

    init(photo item: PhotosPickerItem) async throws {
        guard let data = try await item.loadTransferable(type: Data.self) else { throw Failure.unreadable }
        let type = item.supportedContentTypes.first ?? .data
        if type.conforms(to: .image), !moves(data), !(type.conforms(to: .png) && seeThrough(data)) {
            // iPhone photos are HEIC, which other devices often can't show,
            // and say where they were taken. A fresh JPEG does neither.
            guard let jpeg = UIImage(data: data)?.upright().jpegData(compressionQuality: 0.9) else { throw Failure.unreadable }
            try self.init(data: jpeg, mime: "image/jpeg", name: "Photo.jpg")
        } else {
            let name = type.conforms(to: .movie) ? "Video" : type.conforms(to: .image) ? "Picture" : "File"
            try self.init(
                data: data,
                mime: type.preferredMIMEType ?? "application/octet-stream",
                name: "\(name).\(type.preferredFilenameExtension ?? "bin")"
            )
        }
    }

    init(file url: URL) throws {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        if let size = try url.resourceValues(forKeys: [.fileSizeKey]).fileSize, size > Self.limit { throw Failure.tooBig }
        let type = UTType(filenameExtension: url.pathExtension)
        try self.init(
            data: Data(contentsOf: url),
            mime: type?.preferredMIMEType ?? "application/octet-stream",
            name: url.lastPathComponent
        )
    }
}

/// Whether parts of a picture may be see-through, which a JPEG can't be.
private func seeThrough(_ data: Data) -> Bool {
    guard let kind = UIImage(data: data)?.cgImage?.alphaInfo else { return false }
    return ![.none, .noneSkipFirst, .noneSkipLast].contains(kind)
}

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
            if let percent, percent > 0 { Text("\(percent)%").font(.caption2.monospacedDigit()).fixedSize() }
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

    /// Nil if it can't be had, or is too big to fetch without being asked to.
    static func load(_ client: TetherClient, _ attachment: Attachment) async -> UIImage? {
        if let known = known(attachment) { return known }
        guard attachment.size < inlineLimit else { return nil }
        let image: UIImage? = await keepTrying {
            if attachment.isVideo { return try await Videos.firstFrame(client, attachment) }
            let data = try await client.downloadAttachment(attachment: attachment)
            return try await offMain { thumbnail(data) }
        }
        if let image { cache.setObject(image, forKey: attachment.fileId as NSString) }
        return image
    }
}

struct AttachmentView: View {
    let client: TetherClient
    let sight: Sight
    /// Without it, only the picture is shown, not the file's name.
    var named = false
    @Environment(\.look) private var look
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
                    .clipShape(.rect(cornerRadius: 12))
                    .accessibilityLabel(attachment.spoken)
                    .accessibilityIdentifier(attachment.name)
                    .accessibilityAddTraits(.isButton)
                    .accessibilityHint("Shows it larger")
                    .onTapGesture { look?.show(sight) }
            } else if picture, !failed, let pixels = attachment.pixels(nil) {
                Rectangle()
                    .fill(.quaternary)
                    .chatSize(pixels)
                    .overlay { Fetching(client: client, attachment: attachment, quiet: true) }
                    .clipShape(.rect(cornerRadius: 12))
                    .accessibilityHidden(true)
            } else if attachment.isVideo {
                VideoMessageView(client: client, sight: sight)
            } else if attachment.mime.hasPrefix("audio/"), named {
                Text(attachment.name).font(.subheadline)
                VoiceMessageView(client: client, attachment: attachment)
            } else if named {
                Button { opened?.open(client, attachment) } label: {
                    HStack(spacing: 12) {
                        Group {
                            if opened?.loading == attachment.fileId { Fetching(client: client, attachment: attachment) } else {
                                Image(systemName: attachment.mime.hasPrefix("image/") ? "photo" : "doc.fill").font(.title2).foregroundStyle(.tint)
                            }
                        }
                        .frame(width: 28)
                        VStack(alignment: .leading, spacing: 1) {
                            Text(attachment.name).lineLimit(1).truncationMode(.middle)
                            Text(Int64(attachment.size).formatted(.byteCount(style: .file))).font(.caption).foregroundStyle(.secondary)
                        }
                    }
                    .messageCard()
                }
                .buttonStyle(.plain)
                .accessibilityHint("Opens it")
            }
            if let caption = attachment.caption { FormattedText(caption) }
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

/// A picture or video filling a small square.
struct SmallPicture: View {
    let client: TetherClient
    let attachment: Attachment
    @State private var loaded: UIImage?

    var body: some View {
        Rectangle()
            .fill(.quaternary)
            .aspectRatio(1, contentMode: .fit)
            .overlay {
                if let image = loaded ?? Thumbnails.known(attachment) { Image(uiImage: image).resizable().scaledToFill() }
            }
            .overlay {
                if attachment.isVideo {
                    Image(systemName: "play.fill")
                        .foregroundStyle(.white)
                        .frame(width: 32, height: 32)
                        .background(.black.opacity(0.6), in: .circle)
                }
            }
            .clipShape(.rect(cornerRadius: 6))
            .contentShape(.rect)
            .accessibilityElement()
            .accessibilityLabel(attachment.spoken)
            .task(id: attachment.fileId) { loaded = await Thumbnails.load(client, attachment) }
    }
}

extension View {
    /// What's in a message that isn't text: a call, a file, a recording.
    func messageCard() -> some View {
        padding(.horizontal, 14)
            .padding(.vertical, 10)
            .background(.quaternary.opacity(0.6), in: .rect(cornerRadius: 14))
            .padding(.vertical, 2)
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
        VStack(alignment: .leading, spacing: 4) {
            if !pictures.isEmpty {
                // One at a time: swipe sideways for the next.
                TabView(selection: $page) {
                    ForEach(Array(pictures.enumerated()), id: \.element.id) { index, sight in
                        Group {
                            if sight.attachment.isVideo {
                                VideoMessageView(client: client, sight: sight).frame(width: side, height: side).clipped()
                            } else {
                                AlbumSquare(client: client, attachment: sight.attachment, side: side) { look?.show(sight) }
                            }
                        }
                        .tag(index)
                    }
                }
                .tabViewStyle(.page(indexDisplayMode: pictures.count > 1 ? .always : .never))
                .indexViewStyle(.page(backgroundDisplayMode: .always))
                .frame(width: side, height: side)
                .clipShape(.rect(cornerRadius: 12))
                .overlay(alignment: .topTrailing) {
                    if pictures.count > 1 {
                        Text("\(page + 1)/\(pictures.count)")
                            .font(.caption2.weight(.medium).monospacedDigit())
                            .foregroundStyle(.white)
                            .padding(.horizontal, 8)
                            .padding(.vertical, 3)
                            .background(.black.opacity(0.6), in: .capsule)
                            .padding(8)
                            .allowsHitTesting(false)
                            .accessibilityLabel("\(page + 1) of \(pictures.count)")
                    }
                }
            }
            ForEach(all.filter { !$0.attachment.viewable }) { other in
                AttachmentView(client: client, sight: Sight(attachment: other.attachment.withoutCaption, message: other.message), named: true)
            }
            ForEach(Array(all.compactMap(\.attachment.caption).enumerated()), id: \.offset) { FormattedText($0.element) }
        }
    }
}

/// One picture of an album, cut to a square; a tap shows it whole.
private struct AlbumSquare: View {
    let client: TetherClient
    let attachment: Attachment
    let side: CGFloat
    let onTap: () -> Void
    @State private var loaded: UIImage?
    @State private var moving: Data?

    var body: some View {
        Group {
            if let image = loaded ?? Thumbnails.known(attachment) {
                Image(uiImage: image).resizable().scaledToFill()
                    .overlay { if let moving { MovingPicture(data: moving).id(attachment.fileId).allowsHitTesting(false).accessibilityHidden(true) } }
            } else {
                Rectangle().fill(.quaternary).overlay { Fetching(client: client, attachment: attachment, quiet: true) }
            }
        }
        .frame(width: side, height: side)
        .clipShape(.rect(cornerRadius: 12))
        .contentShape(.rect)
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
}
