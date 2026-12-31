import AVFoundation
import CoreTransferable
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

/// Something picked to send: a copy of its own, as a few videos are more than
/// an app may hold in memory. It's there until it's sent or taken out.
struct Outgoing {
    let url: URL
    let mime: String
    var name: String { url.lastPathComponent }

    struct Failure: LocalizedError {
        let errorDescription: String?
        static let tooBig = Failure(errorDescription: "That file is too big to send (100 MB at most).")
        static let unreadable = Failure(errorDescription: "Couldn't read that file.")
    }

    /// What the server takes (the proto crate's MAX_BLOB_SIZE), less room for encryption.
    static let most = 100 * 1024 * 1024 - 1024
    private static let folder = FileManager.default.temporaryDirectory.appending(path: "picked")

    /// Throw away what was never sent.
    static func clear() { try? FileManager.default.removeItem(at: folder) }

    /// A place for a copy, in a folder of its own so it keeps its name.
    static func place(_ name: String) throws -> URL {
        let own = folder.appending(path: UUID().uuidString)
        try FileManager.default.createDirectory(at: own, withIntermediateDirectories: true)
        return own.appending(path: name)
    }

    private init(url: URL, mime: String) {
        self.url = url
        self.mime = mime
    }

    private init(_ data: Data, mime: String, name: String) throws {
        guard data.count <= Self.most else { throw Failure.tooBig }
        url = try Self.place(name)
        self.mime = mime
        try data.write(to: url)
    }

    /// One just taken.
    init(photo: UIImage) throws {
        guard let jpeg = photo.upright().jpegData(compressionQuality: 0.9) else { throw Failure.unreadable }
        try self.init(jpeg, mime: "image/jpeg", name: "Photo.jpg")
    }

    /// A text that's too long for a message, as logs are.
    init(text: String) throws {
        try self.init(Data(text.utf8), mime: "text/plain", name: "Pasted text.txt")
    }

    /// One that was copied.
    init(gif data: Data) throws {
        try self.init(data, mime: "image/gif", name: "Picture.gif")
    }

    /// One picked from Photos. `progress` hears how much of a video that has
    /// to be made smaller is done, of 1.
    static func photo(_ item: PhotosPickerItem, progress: @escaping (Double) -> Void) async throws -> Outgoing {
        let type = item.supportedContentTypes.first ?? .data
        if type.conforms(to: .movie) {
            guard let movie = try await item.loadTransferable(type: Movie.self) else { throw Failure.unreadable }
            let video = Outgoing(url: movie.url, mime: UTType(filenameExtension: movie.url.pathExtension)?.preferredMIMEType ?? "video/mp4")
            guard try FileManager.default.size(of: movie.url) > most else { return video }
            defer { video.delete() }
            return try await smaller(movie.url, name: video.name, progress)
        }
        guard let data = try await item.loadTransferable(type: Data.self) else { throw Failure.unreadable }
        if type.conforms(to: .image), !moves(data), !(type.conforms(to: .png) && seeThrough(data)) {
            // iPhone photos are HEIC, which other devices often can't show,
            // and say where they were taken. A fresh JPEG does neither.
            guard let photo = UIImage(data: data) else { throw Failure.unreadable }
            return try Outgoing(photo: photo)
        }
        return try Outgoing(
            data,
            mime: type.preferredMIMEType ?? "application/octet-stream",
            name: "\(type.conforms(to: .image) ? "Picture" : "File").\(type.preferredFilenameExtension ?? "bin")"
        )
    }

    /// `name`: if not its own.
    static func file(_ from: URL, name: String? = nil, progress: @escaping (Double) -> Void) async throws -> Outgoing {
        let name = name ?? from.lastPathComponent
        let scoped = from.startAccessingSecurityScopedResource()
        defer { if scoped { from.stopAccessingSecurityScopedResource() } }
        let about = try from.resourceValues(forKeys: [.fileSizeKey, .isDirectoryKey])
        guard about.isDirectory != true else { throw Failure.unreadable }
        let type = UTType(filenameExtension: from.pathExtension)
        if about.fileSize ?? 0 > most {
            guard type?.conforms(to: .movie) == true else { throw Failure.tooBig }
            return try await smaller(from, name: name, progress)
        }
        let copy = Outgoing(url: try place(name), mime: type?.preferredMIMEType ?? "application/octet-stream")
        try FileManager.default.copyItem(at: from, to: copy.url)
        return copy
    }

    private static func smaller(_ video: URL, name: String, _ progress: @escaping (Double) -> Void) async throws -> Outgoing {
        let made = Outgoing(url: try place((name as NSString).deletingPathExtension + ".mp4"), mime: "video/mp4")
        do {
            try await Film.shrink(video, into: made.url, progress: progress)
            return made
        } catch {
            made.delete()
            if error is Failure || error is CancellationError { throw error }
            throw Failure(errorDescription: "Couldn't make that video small enough to send.")
        }
    }

    /// The core deletes the copy once it has read it.
    var toSend: NewFile { NewFile(name: name, mime: mime, content: .copy(path: url.path(percentEncoded: false))) }

    var isHere: Bool { FileManager.default.fileExists(atPath: url.path(percentEncoded: false)) }

    func delete() { try? FileManager.default.removeItem(at: url.deletingLastPathComponent()) }
}

/// A video from Photos, which hands it over only for a moment.
private struct Movie: Transferable {
    let url: URL

    static var transferRepresentation: some TransferRepresentation {
        FileRepresentation(importedContentType: .movie) { received in
            let url = try Outgoing.place("Video.\(received.file.pathExtension.lowercased())")
            try FileManager.default.copyItem(at: received.file, to: url)
            return Movie(url: url)
        }
    }
}

/// Whether parts of a picture may be see-through, which a JPEG can't be.
private func seeThrough(_ data: Data) -> Bool {
    guard let kind = UIImage(data: data)?.cgImage?.alphaInfo else { return false }
    return ![.none, .noneSkipFirst, .noneSkipLast].contains(kind)
}

/// What's picked to send in one chat, above its box. It stays there when the
/// chat is left meanwhile.
@MainActor @Observable
final class Picks {
    struct Ready: Identifiable {
        let id = UUID()
        let file: Outgoing
        /// A small picture of a picture, or a video's first frame.
        let preview: UIImage?
        /// Where it shows.
        let at = Whereabouts()
    }

    /// Still being read, or made small enough.
    @MainActor @Observable
    final class Preparing: Identifiable {
        nonisolated let id = UUID()
        /// How much of it is done, of 1.
        fileprivate(set) var part = 0.0
        @ObservationIgnored fileprivate var task: Task<Void, Never>?
    }

    private(set) var ready: [Ready] = []
    private(set) var preparing: [Preparing] = []
    var error: String?
    var any: Bool { !ready.isEmpty || !preparing.isEmpty }
    /// None are left as they're on their way to the chat.
    private(set) var gone = false
    @ObservationIgnored private unowned let model: AppModel
    @ObservationIgnored private var last: Task<Void, Never>?

    init(model: AppModel) { self.model = model }

    func add(photos: [PhotosPickerItem]) {
        for item in photos { add { try await Outgoing.photo(item, progress: $0) } }
    }

    func add(files: [URL]) {
        for url in files { add { try await Outgoing.file(url, progress: $0) } }
    }

    /// A video just taken. The camera's own copy goes once there's another.
    func add(taken video: URL) {
        add {
            let file = try await Outgoing.file(video, name: "Video.\(video.pathExtension.lowercased())", progress: $0)
            try? FileManager.default.removeItem(at: video)
            return file
        }
    }

    /// Just taken, or pasted.
    func add(made: [@Sendable () throws -> Outgoing]) {
        for make in made { add { _ in try await offMain(make) } }
    }

    func remove(_ item: Ready) {
        withAnimation(.box) { ready.removeAll { $0.id == item.id } }
        item.file.delete()
    }

    func stop(_ item: Preparing) {
        item.task?.cancel()
        withAnimation(.box) { preparing.removeAll { $0.id == item.id } }
        stayAwake()
    }

    /// They're on their way now. It's eased as what's written goes with them: a change that isn't would take where you
    /// write along with it.
    func take() -> [Ready] {
        defer { withAnimation(.box) { (gone, ready, error) = (true, [], nil) } }
        return ready
    }

    /// They couldn't go, so they're here again, unless some of them have gone.
    func giveBack(_ those: [Ready]) -> Bool {
        guard those.allSatisfy(\.file.isHere) else { return false }
        withAnimation(.box) { (gone, ready) = (false, those + ready) }
        return true
    }

    func clear() {
        preparing.forEach { stop($0) }
        ready.forEach { remove($0) }
    }

    private func add(_ get: @escaping (@escaping (Double) -> Void) async throws -> Outgoing) {
        let item = Preparing()
        withAnimation(.box) { (gone, error) = (false, nil); preparing.append(item) }
        stayAwake()
        // One after another, so they stay in the order they were picked.
        let before = last
        let task = Task {
            await before?.value
            do {
                let file = try await onScreen { try await get { part in Task { @MainActor in item.part = part } } }
                let shown = await preview(file)
                if Task.isCancelled { file.delete() } else {
                    withAnimation(.box) { ready.append(Ready(file: file, preview: shown)) }
                }
            } catch {
                if !Task.isCancelled { self.error = error.text }
            }
            stop(item)
        }
        item.task = task
        last = task
    }

    /// iOS stops making a video smaller when Tether is left: it's done from
    /// the start again when you're back.
    private func onScreen(_ work: () async throws -> Outgoing) async throws -> Outgoing {
        while true {
            try Task.checkCancellation()
            let left = model.timesLeft
            do { return try await work() } catch {
                guard model.timesLeft != left || !model.active else { throw error }
                while !model.active { try await Task.sleep(for: .milliseconds(300)) }
            }
        }
    }

    /// A locked iPhone would stop it too.
    private func stayAwake() { Awake.stay(!preparing.isEmpty, for: ObjectIdentifier(self)) }
}

/// Something that's been picked, over where you write.
struct PickedTile: View {
    let item: Picks.Ready
    static let side: CGFloat = 72
    @Environment(\.mine) private var mine

    var body: some View {
        Group {
            if let preview = item.preview {
                Image(uiImage: preview).resizable().scaledToFill()
                    .overlay { if item.file.mime.hasPrefix("video/") { PickedSign() } }
            } else {
                VStack(spacing: 3) {
                    Image(sign: .fileText).across(20).foregroundStyle(mine.line)
                    Text(item.file.name).font(.fixed(11)).foregroundStyle(.dim).lineLimit(2).multilineTextAlignment(.center)
                }
                .padding(4)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(.up)
            }
        }
        .frame(width: Self.side, height: Self.side)
        .clipShape(.rect(cornerRadius: Hops.Spot.corner))
        // What's cut off of a wide one would take the taps on those beside it.
        .contentShape([.interaction, .accessibility], .rect)
    }
}

/// That it's a video.
struct PickedSign: View {
    var body: some View { Image(sign: .play).across(24).foregroundStyle(.white).shadow(radius: 2) }
}

/// The screen stays on while something here needs it to.
@MainActor
enum Awake {
    private static var reasons: Set<ObjectIdentifier> = []

    static func stay(_ on: Bool, for reason: ObjectIdentifier) {
        if on { reasons.insert(reason) } else { reasons.remove(reason) }
        UIApplication.shared.isIdleTimerDisabled = !reasons.isEmpty
    }
}

private func preview(_ file: Outgoing) async -> UIImage? {
    if file.mime.hasPrefix("image/") {
        return try? await offMain { try thumbnail(Data(contentsOf: file.url), longest: 1600) }
    }
    guard file.mime.hasPrefix("video/") else { return nil }
    return await firstFrame(file.url, longest: 1600)
}

/// A video's first frame, upright.
func firstFrame(_ video: URL, longest: CGFloat) async -> UIImage? {
    let generator = AVAssetImageGenerator(asset: AVURLAsset(url: video))
    generator.appliesPreferredTrackTransform = true
    generator.maximumSize = CGSize(width: longest, height: longest)
    return (try? await generator.image(at: .zero).image).map { UIImage(cgImage: $0, scale: 2, orientation: .up) }
}
