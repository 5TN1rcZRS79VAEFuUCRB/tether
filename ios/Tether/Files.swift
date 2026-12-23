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

    init(photo item: PhotosPickerItem) async throws {
        guard let data = try await item.loadTransferable(type: Data.self) else { throw Failure.unreadable }
        let type = item.supportedContentTypes.first ?? .data
        if type.conforms(to: .image), !type.conforms(to: .gif) {
            // iPhone photos are HEIC, which other devices often can't show,
            // and say where they were taken. A fresh JPEG does neither.
            guard let jpeg = UIImage(data: data)?.upright().jpegData(compressionQuality: 0.9) else { throw Failure.unreadable }
            try self.init(data: jpeg, mime: "image/jpeg", name: "Photo.jpg")
        } else {
            let name = type.conforms(to: .movie) ? "Video" : type.conforms(to: .gif) ? "Picture" : "File"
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
        // Two pixels a point, as pictures in the chat are drawn.
        let (width, height) = (pixels.width / 2, pixels.height / 2)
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

struct AttachmentView: View {
    let client: TetherClient
    let attachment: Attachment
    /// Without it, only the picture is shown, not the file's name.
    var onSave: (() -> Void)?
    @State private var loaded: UIImage?
    @State private var failed = false
    @State private var enlarged = false

    static let cache = NSCache<NSString, UIImage>()
    /// At once when it was shown before, so scrolling back doesn't flicker.
    private var image: UIImage? { loaded ?? Self.cache.object(forKey: attachment.fileId as NSString) }

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            if let image, let pixels = attachment.pixels(image) {
                Image(uiImage: image)
                    .resizable()
                    .chatSize(pixels)
                    .clipShape(.rect(cornerRadius: 12))
                    .accessibilityLabel(attachment.caption ?? attachment.name)
                    .accessibilityAddTraits(.isButton)
                    .accessibilityHint("Shows it larger")
                    .onTapGesture { enlarged = true }
                    .fullScreenCover(isPresented: $enlarged) {
                        PictureScreen(client: client, attachment: attachment, small: image) { enlarged = false }
                    }
            } else if attachment.mime.hasPrefix("image/"), attachment.size < inlineLimit, !failed, let pixels = attachment.pixels(nil) {
                Rectangle().fill(.quaternary).chatSize(pixels).clipShape(.rect(cornerRadius: 12)).accessibilityHidden(true)
            } else if attachment.mime.hasPrefix("video/") {
                VideoMessageView(client: client, attachment: attachment)
            } else if attachment.mime.hasPrefix("audio/"), onSave != nil {
                Text(attachment.name).font(.subheadline)
                VoiceMessageView(client: client, attachment: attachment)
            } else if let onSave {
                Button(action: onSave) {
                    HStack(spacing: 12) {
                        Image(systemName: attachment.mime.hasPrefix("image/") ? "photo" : "doc.fill").font(.title2).foregroundStyle(.tint)
                        VStack(alignment: .leading, spacing: 1) {
                            Text(attachment.name).lineLimit(1).truncationMode(.middle)
                            Text(Int64(attachment.size).formatted(.byteCount(style: .file))).font(.caption).foregroundStyle(.secondary)
                        }
                        Image(systemName: "square.and.arrow.down").foregroundStyle(.secondary)
                    }
                    .messageCard()
                }
                .buttonStyle(.plain)
                .accessibilityHint("Saves or shares it")
            }
            if let caption = attachment.caption { Text(caption) }
        }
        .task(id: attachment.fileId) {
            guard attachment.mime.hasPrefix("image/"), attachment.size < inlineLimit else { return }
            let id = attachment.fileId as NSString
            if let known = Self.cache.object(forKey: id) {
                loaded = known
                return
            }
            guard let data = try? await client.downloadAttachment(attachment: attachment),
                  let small = (try? await offMain({ thumbnail(data) })).flatMap({ $0 })
            else {
                // Scrolling past it stops the loading; that's no failure.
                failed = !Task.isCancelled
                return
            }
            Self.cache.setObject(small, forKey: id)
            loaded = small
        }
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

/// A picture on the whole screen: pinch or double-tap to zoom, drag to look
/// around, swipe down to leave. Starts with the chat's copy, then a sharper one.
struct PictureScreen: View {
    let client: TetherClient
    let attachment: Attachment
    let small: UIImage
    let onDone: () -> Void
    @State private var large: UIImage?
    @State private var sharing: SharedFile?
    @State private var lastShared: SharedFile?

    var body: some View {
        ZStack(alignment: .top) {
            Color.black.ignoresSafeArea()
            Zoomable(onTap: { _, _ in }, onSwipeDown: onDone) {
                Image(uiImage: large ?? small).resizable().scaledToFit()
                    .accessibilityLabel(attachment.caption ?? attachment.name)
            }
            .ignoresSafeArea()
            HStack {
                Button("Done", action: onDone).bold()
                Spacer()
                Button("Share", systemImage: "square.and.arrow.up", action: share).labelStyle(.iconOnly)
            }
            .padding()
            .background(.black.opacity(0.4))
        }
        .environment(\.colorScheme, .dark)
        .task {
            guard let data = try? await client.downloadAttachment(attachment: attachment) else { return }
            large = (try? await offMain({ thumbnail(data, longest: 4096) })).flatMap { $0 }
        }
        .sheet(item: $sharing, onDismiss: { lastShared?.delete() }) { ShareSheet(file: $0) }
    }

    private func share() {
        Task {
            guard let data = try? await client.downloadAttachment(attachment: attachment),
                  let file = try? SharedFile(data, name: attachment.name) else { return }
            lastShared = file
            sharing = file
        }
    }
}

/// A picture no bigger than the chat (or the screen, with `longest`) needs,
/// however huge the file says it is.
private func thumbnail(_ data: Data, longest: Int = 1200) -> UIImage? {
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

/// Pictures, videos and files sent together: the pictures as squares in a
/// grid, then the rest, the caption, and one button to save them all.
struct AlbumView: View {
    let client: TetherClient
    let attachments: [Attachment]
    let onSaveAll: () -> Void

    /// Swiped through: pictures and videos. Other files are listed under them.
    private var pictures: [Attachment] { attachments.filter(swiped) }
    private var others: [Attachment] { attachments.filter { !swiped($0) } }

    private func swiped(_ attachment: Attachment) -> Bool {
        (attachment.mime.hasPrefix("image/") && attachment.size < inlineLimit) || attachment.mime.hasPrefix("video/")
    }

    /// The picture showing, swiping through them.
    @State private var page = 0
    /// Shown on the whole screen. From here, not from inside a page: a page
    /// of a swiped view can't always put a screen over the app.
    @State private var enlarged: (Attachment, UIImage)?

    var body: some View {
        let side: CGFloat = 260
        VStack(alignment: .leading, spacing: 4) {
            if !pictures.isEmpty {
                // One at a time: swipe sideways for the next.
                TabView(selection: $page) {
                    ForEach(Array(pictures.enumerated()), id: \.element.fileId) { index, picture in
                        Group {
                            if picture.mime.hasPrefix("video/") {
                                VideoMessageView(client: client, attachment: picture)
                                    .frame(width: side, height: side)
                                    .clipped()
                            } else {
                                AlbumSquare(client: client, attachment: picture, side: side) { enlarged = (picture, $0) }
                            }
                        }
                        .tag(index)
                    }
                }
                .tabViewStyle(.page(indexDisplayMode: pictures.count > 1 ? .always : .never))
                .indexViewStyle(.page(backgroundDisplayMode: .always))
                .frame(width: side, height: side)
                .clipShape(.rect(cornerRadius: 12))
                .fullScreenCover(isPresented: Binding(get: { enlarged != nil }, set: { if !$0 { enlarged = nil } })) {
                    if let enlarged {
                        PictureScreen(client: client, attachment: enlarged.0, small: enlarged.1) { self.enlarged = nil }
                    }
                }
            }
            ForEach(others, id: \.fileId) { other in
                AttachmentView(client: client, attachment: Attachment(
                    blobId: other.blobId, key: other.key, sha256: other.sha256, size: other.size, mime: other.mime,
                    name: other.name, caption: nil, voice: other.voice, durationMs: other.durationMs,
                    width: other.width, height: other.height, album: other.album
                ), onSave: onSaveAll)
            }
            ForEach(Array(attachments.compactMap(\.caption).enumerated()), id: \.offset) { Text($0.element) }
            HStack {
                Text(albumSummary(attachments) + (pictures.count > 1 ? " · \(page + 1) of \(pictures.count)" : ""))
                    .font(.caption2).foregroundStyle(.secondary)
                Button("Save All", systemImage: "square.and.arrow.down", action: onSaveAll)
                    .labelStyle(.titleAndIcon)
                    .font(.caption)
                    .buttonStyle(.borderless)
            }
        }
    }
}

/// "3 photos", "2 photos, 1 video", "4 files".
func albumSummary(_ attachments: [Attachment]) -> String {
    let photos = attachments.filter { $0.mime.hasPrefix("image/") }.count
    let videos = attachments.filter { $0.mime.hasPrefix("video/") }.count
    let files = attachments.count - photos - videos
    func count(_ number: Int, _ one: String, _ many: String) -> String? {
        number == 0 ? nil : number == 1 ? "1 \(one)" : "\(number) \(many)"
    }
    return [count(photos, "photo", "photos"), count(videos, "video", "videos"), count(files, "file", "files")]
        .compactMap { $0 }.joined(separator: ", ")
}

/// One picture of an album, cut to a square; a tap shows it whole.
private struct AlbumSquare: View {
    let client: TetherClient
    let attachment: Attachment
    let side: CGFloat
    let onTap: (UIImage) -> Void
    @State private var loaded: UIImage?

    private var image: UIImage? { loaded ?? AttachmentView.cache.object(forKey: attachment.fileId as NSString) }

    var body: some View {
        Group {
            if let image {
                Image(uiImage: image).resizable().scaledToFill()
            } else {
                Rectangle().fill(.quaternary)
            }
        }
        .frame(width: side, height: side)
        .clipShape(.rect(cornerRadius: 12))
        .contentShape(.rect)
        .accessibilityLabel(attachment.name)
        .accessibilityAddTraits(.isButton)
        .accessibilityHint("Shows it larger")
        .onTapGesture { if let image { onTap(image) } }
        .task(id: attachment.fileId) {
            let id = attachment.fileId as NSString
            if let known = AttachmentView.cache.object(forKey: id) {
                loaded = known
                return
            }
            guard let data = try? await client.downloadAttachment(attachment: attachment),
                  let small = (try? await offMain({ thumbnail(data) })).flatMap({ $0 })
            else { return }
            AttachmentView.cache.setObject(small, forKey: id)
            loaded = small
        }
    }
}

extension Attachment {
    /// Names the file on this device: the same before and after it's
    /// uploaded, unlike its blobId.
    var fileId: String { sha256.base64EncodedString() }
}
