import AVFoundation
import Photos
import SwiftUI

/// A picture or video, and the message it came in (none for a link's).
struct Sight: Identifiable {
    let attachment: Attachment
    var message: Message?
    var id: String { (message?.id ?? "") + attachment.fileId }
}

extension EnvironmentValues {
    /// Shows a picture or video on the whole screen, from anywhere in a chat.
    @Entry var look: Looker?
}

/// The same one all along: a closure would count as new each time, and
/// everything that uses it be drawn again.
@MainActor
final class Looker {
    var show: (Sight) -> Void = { _ in }
}

extension Attachment {
    var isVideo: Bool { mime.hasPrefix("video/") }

    /// Shown here, rather than only saved.
    var viewable: Bool { mime.hasPrefix("image/") && size < inlineLimit || isVideo }

    /// What screen readers call it: a picture's own name is seldom one.
    var spoken: String { caption ?? (isVideo ? "Video" : "Photo") }
}

/// What there is to look at in these messages, in their order.
func sights(in messages: [Message]) -> [Sight] {
    messages.compactMap { message in
        guard case .attachment(let attachment) = message.body, attachment.viewable else { return nil }
        return Sight(attachment: attachment, message: message)
    }
}

/// Pictures and videos on the whole screen: swipe sideways for the others,
/// pull one down to leave, and tap to hide everything else.
struct Viewer: View {
    let client: TetherClient
    let sights: [Sight]
    let start: Sight
    /// Send it on to another chat, once this is out of the way.
    var onForward: ((Message) -> Void)?
    let onDone: () -> Void
    /// Which one is showing.
    @State private var showing: String
    @State private var bars = true
    /// How far it's been pulled down, on its way out.
    @State private var pull: CGFloat = 0
    @State private var sharing: SharedFile?
    @State private var lastShared: SharedFile?
    @State private var busy = false
    @State private var said: String?

    init(client: TetherClient, sights: [Sight], start: Sight, onForward: ((Message) -> Void)? = nil, onDone: @escaping () -> Void) {
        self.client = client
        // A link's picture isn't among the chat's own.
        self.sights = sights.contains { $0.id == start.id } ? sights : [start]
        self.start = start
        self.onForward = onForward
        self.onDone = onDone
        _showing = State(initialValue: start.id)
    }

    private var sight: Sight { sights.first { $0.id == showing } ?? start }

    var body: some View {
        let here = sights.firstIndex { $0.id == showing } ?? 0
        ZStack {
            Color.black.opacity(1 - min(0.7, pull / 400)).ignoresSafeArea()
            TabView(selection: $showing) {
                ForEach(Array(sights.enumerated()), id: \.element.id) { index, sight in
                    Group {
                        if sight.attachment.isVideo {
                            VideoPage(
                                client: client, attachment: sight.attachment, current: showing == sight.id, atOnce: sight.id == start.id,
                                bars: $bars, onPull: pulled, onLetGo: letGo
                            )
                        } else {
                            PicturePage(
                                client: client, attachment: sight.attachment, current: showing == sight.id, near: abs(index - here) <= 1,
                                onTap: { bars.toggle() }, onPull: pulled, onLetGo: letGo
                            )
                        }
                    }
                    .tag(sight.id)
                }
            }
            .tabViewStyle(.page(indexDisplayMode: .never))
            .ignoresSafeArea()
            .offset(y: pull)
        }
        .overlay(alignment: .top) { if bars, pull == 0 { top.transition(.opacity) } }
        .overlay(alignment: .bottom) { if bars, pull == 0, let caption = sight.attachment.caption, !sight.attachment.isVideo { words(caption) } }
        .animation(.easeOut(duration: 0.15), value: bars)
        .statusBarHidden(!bars)
        .presentationBackground(.clear)
        .environment(\.colorScheme, .dark)
        .sheet(item: $sharing, onDismiss: { lastShared?.delete() }) { ShareSheet(file: $0) }
        .saying($said)
    }

    /// Behind words on a picture, from the screen's edge on. It's still dark enough where the words end.
    private static let dark: [Gradient.Stop] = [
        .init(color: .black.opacity(0.75), location: 0), .init(color: .black.opacity(0.55), location: 0.6), .init(color: .clear, location: 1),
    ]

    private var top: some View {
        HStack(spacing: 6) {
            SignButton("Done", .x, action: onDone)
            VStack(alignment: .leading, spacing: 1) {
                if let message = sight.message {
                    Text(message.outgoing ? "You" : message.senderUsername).font(.look(16, .bold)).foregroundStyle(.ink)
                    Text(message.date.moment).font(.look(12.5, like: .caption)).foregroundStyle(.dim)
                }
            }
            .lineLimit(1)
            .frame(maxWidth: .infinity, alignment: .leading)
            .accessibilityElement(children: .combine)
            Menu {
                Button("Save to Photos", sign: .download, action: save)
                if let onForward, let message = sight.message {
                    Button("Forward…", sign: .forward) {
                        onDone()
                        Task {
                            try? await Task.sleep(for: .milliseconds(600))
                            onForward(message)
                        }
                    }
                }
            } label: {
                Image(sign: .ellipsis).across(21).frame(width: 42, height: 42).contentShape(.rect)
            }
            .accessibilityLabel("More")
            SignButton("Share", .share, action: share)
        }
        .disabled(busy)
        .foregroundStyle(.ink)
        .padding(.horizontal, 10)
        .padding(.top, 6)
        .padding(.bottom, 24)
        .background(LinearGradient(stops: Self.dark, startPoint: .top, endPoint: .bottom).ignoresSafeArea())
    }

    private func words(_ caption: String) -> some View {
        Text(caption)
            .font(.look(15, like: .body))
            .foregroundStyle(.ink)
            .frame(maxWidth: .infinity, alignment: .leading)
            .lineLimit(6)
            .padding(.horizontal, 20)
            .padding(.top, 32)
            .padding(.bottom, 12)
            .background(LinearGradient(stops: Self.dark, startPoint: .bottom, endPoint: .top).ignoresSafeArea())
            .allowsHitTesting(false)
            .transition(.opacity)
    }

    private func pulled(_ far: CGFloat) { pull = max(0, far) }

    private func letGo(_ far: CGFloat) {
        if far > 100 { onDone() } else { withAnimation(.snappy(duration: 0.25)) { pull = 0 } }
    }

    private func share() {
        work {
            let attachment = sight.attachment
            let file = try SharedFile(try await client.downloadAttachment(attachment: attachment), name: attachment.name)
            lastShared = file
            sharing = file
        }
    }

    private func save() {
        work { said = try await saveToPhotos(client, [sight.attachment]) }
    }

    private func work(_ what: @escaping () async throws -> Void) {
        busy = true
        Task {
            do { try await what() } catch { said = error.text }
            busy = false
        }
    }
}

/// Puts pictures and videos in the iPhone's photos, and says how it went.
func saveToPhotos(_ client: TetherClient, _ attachments: [Attachment]) async throws -> String {
    struct Failure: LocalizedError { let errorDescription: String? }
    let allowed = await PHPhotoLibrary.requestAuthorization(for: .addOnly)
    guard allowed == .authorized || allowed == .limited else {
        throw Failure(errorDescription: "Tether may not add to your photos. You can allow it in Settings.")
    }
    var saved = 0
    for attachment in attachments {
        guard let data = try? await client.downloadAttachment(attachment: attachment) else { continue }
        let kind: PHAssetResourceType = attachment.isVideo ? .video : .photo
        let name = attachment.name
        do {
            try await PHPhotoLibrary.shared().performChanges {
                let options = PHAssetResourceCreationOptions()
                options.originalFilename = name
                PHAssetCreationRequest.forAsset().addResource(with: kind, data: data, options: options)
            }
            saved += 1
        } catch {}
    }
    guard saved > 0 else { throw Failure(errorDescription: "Couldn't save \(attachments.count == 1 ? "it" : "them") to Photos.") }
    if attachments.count == 1 { return "Saved to Photos" }
    return saved == attachments.count ? "Saved all \(saved) to Photos" : "Saved \(saved) of \(attachments.count) to Photos"
}

/// One picture. Starts with the chat's copy, then a sharper one.
private struct PicturePage: View {
    let client: TetherClient
    let attachment: Attachment
    let current: Bool
    /// Showing, or a swipe away. Further off it doesn't keep its sharp copy:
    /// those take tens of megabytes each.
    let near: Bool
    let onTap: () -> Void
    let onPull: (CGFloat) -> Void
    let onLetGo: (CGFloat) -> Void
    @State private var large: UIImage?
    @State private var small: UIImage?
    @State private var moving: Data?
    @State private var failed = false

    var body: some View {
        ZStack {
            if let image = large ?? small ?? Thumbnails.known(attachment) {
                ZoomingPicture(image: image, moving: current ? moving : nil, current: current, onTap: onTap, onPull: onPull, onLetGo: onLetGo)
                    .accessibilityElement()
                    .accessibilityLabel(attachment.spoken)
                    .accessibilityAddTraits(.isImage)
            } else if failed {
                Text("Couldn't load it").font(.look(15, like: .body)).foregroundStyle(.dim)
            } else {
                Fetching(client: client, attachment: attachment)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .task(id: near) {
            guard near else {
                large = nil
                moving = nil
                return
            }
            small = await Thumbnails.load(client, attachment)
            let sharp: UIImage? = await keepTrying {
                let data = try await client.downloadAttachment(attachment: attachment)
                return try await offMain { thumbnail(data, longest: 4096) }
            }
            guard !Task.isCancelled else { return }
            large = sharp
            failed = large == nil && small == nil
            moving = await attachment.moving(client)
        }
    }
}

/// Pinch or double-tap to zoom, drag to look around; at its edge the next
/// one comes.
private struct ZoomingPicture: UIViewRepresentable {
    let image: UIImage
    /// The file, if it's one that moves.
    let moving: Data?
    let current: Bool
    let onTap: () -> Void
    let onPull: (CGFloat) -> Void
    let onLetGo: (CGFloat) -> Void

    func makeUIView(context: Context) -> ZoomingView { ZoomingView() }

    func updateUIView(_ view: ZoomingView, context: Context) {
        view.show(image, moving: moving)
        view.onTap = onTap
        view.pullDown.onPull = onPull
        view.pullDown.onLetGo = onLetGo
        // Swiped away from: back to its whole size.
        if !current, view.zoomScale != 1 { view.zoomScale = 1 }
    }
}

private final class ZoomingView: UIScrollView, UIScrollViewDelegate {
    var onTap: () -> Void = {}
    let pullDown = PullDown()
    private let picture = MovingView()
    /// The picture, still.
    private var shown: UIImage?
    private var laidOut = CGSize.zero

    init() {
        super.init(frame: .zero)
        delegate = self
        maximumZoomScale = 8
        showsVerticalScrollIndicator = false
        showsHorizontalScrollIndicator = false
        contentInsetAdjustmentBehavior = .never
        addSubview(picture)
        let twice = UITapGestureRecognizer(target: self, action: #selector(tappedTwice))
        twice.numberOfTapsRequired = 2
        let once = UITapGestureRecognizer(target: self, action: #selector(tapped))
        once.require(toFail: twice)
        addGestureRecognizer(twice)
        addGestureRecognizer(once)
        pullDown.allowed = { [weak self] in self.map { $0.zoomScale <= 1.01 } ?? false }
        pullDown.watch(self)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    func show(_ image: UIImage, moving: Data?) {
        if (moving == nil) != (picture.data == nil) {
            picture.data = moving
            // Still again.
            if moving == nil { picture.image = image }
        }
        guard shown !== image else { return }
        shown = image
        // The sharper copy takes the place of the first one, zoomed as it is.
        if picture.image == nil { laidOut = .zero }
        if moving == nil || picture.image == nil { picture.image = image }
        setNeedsLayout()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        if bounds.size != laidOut, bounds.width > 0, bounds.height > 0, let size = picture.image?.size, size.width > 0, size.height > 0 {
            laidOut = bounds.size
            zoomScale = 1
            let fit = min(bounds.width / size.width, bounds.height / size.height)
            picture.frame = CGRect(x: 0, y: 0, width: size.width * fit, height: size.height * fit)
            contentSize = picture.frame.size
        }
        centre()
    }

    /// In the middle, while there's room around it.
    private func centre() {
        let across = max(0, (bounds.width - contentSize.width) / 2)
        let down = max(0, (bounds.height - contentSize.height) / 2)
        let wanted = UIEdgeInsets(top: down, left: across, bottom: down, right: across)
        if contentInset != wanted { contentInset = wanted }
    }

    func viewForZooming(in scrollView: UIScrollView) -> UIView? { picture }

    func scrollViewDidZoom(_ scrollView: UIScrollView) { centre() }

    @objc private func tapped() { onTap() }

    @objc private func tappedTwice(_ tap: UITapGestureRecognizer) {
        if zoomScale > 1.01 { return setZoomScale(1, animated: true) }
        // Into where it was tapped.
        let place = tap.location(in: picture)
        let size = CGSize(width: bounds.width / 2.5, height: bounds.height / 2.5)
        zoom(to: CGRect(x: place.x - size.width / 2, y: place.y - size.height / 2, width: size.width, height: size.height), animated: true)
    }
}

/// A drag down, which takes what's shown along and closes it.
private final class PullDown: NSObject, UIGestureRecognizerDelegate {
    var allowed: () -> Bool = { true }
    var onPull: (CGFloat) -> Void = { _ in }
    var onLetGo: (CGFloat) -> Void = { _ in }

    func watch(_ view: UIView) {
        let pan = UIPanGestureRecognizer(target: self, action: #selector(moved))
        pan.maximumNumberOfTouches = 1
        pan.delegate = self
        view.addGestureRecognizer(pan)
    }

    @objc private func moved(_ pan: UIPanGestureRecognizer) {
        // In the window: the view itself moves along.
        let far = pan.translation(in: pan.view?.window).y
        switch pan.state {
        case .began, .changed: onPull(far)
        case .ended: onLetGo(pan.velocity(in: pan.view?.window).y > 900 ? .infinity : far)
        case .cancelled, .failed: onLetGo(0)
        default: break
        }
    }

    func gestureRecognizerShouldBegin(_ recognizer: UIGestureRecognizer) -> Bool {
        guard allowed(), let pan = recognizer as? UIPanGestureRecognizer else { return false }
        let speed = pan.velocity(in: pan.view)
        return speed.y > 0 && speed.y > abs(speed.x) * 1.5
    }
}

/// One video: its first frame until it plays, which the one that was tapped
/// does at once.
private struct VideoPage: View {
    let client: TetherClient
    let attachment: Attachment
    let current: Bool
    let atOnce: Bool
    @Binding var bars: Bool
    let onPull: (CGFloat) -> Void
    let onLetGo: (CGFloat) -> Void
    @State private var player: AVPlayer?
    /// Its decrypted copy, for as long as it's shown.
    @State private var file: SharedFile?
    @State private var poster: UIImage?
    @State private var loading = false
    /// It plays once it's loaded, unless you've gone on to another by then.
    @State private var wanted = false
    @State private var failed = false
    @State private var started = false
    /// Where the slider is while it's dragged.
    @State private var dragging: Double?

    var body: some View {
        ZStack {
            if !started, let poster = poster ?? Thumbnails.known(attachment) { Image(uiImage: poster).resizable().scaledToFit() }
            PlayerView(player: player, onTap: { bars.toggle() }, onPull: onPull, onLetGo: onLetGo)
            TimelineView(.periodic(from: .now, by: 0.25)) { _ in controls }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .task(id: attachment.fileId) { poster = await Thumbnails.load(client, attachment) }
        .onAppear { if atOnce, current, player == nil { play() } }
        .onChange(of: current) {
            guard !current else { return }
            wanted = false
            player?.pause()
        }
        .onDisappear(perform: close)
        .onReceive(NotificationCenter.default.publisher(for: AVPlayerItem.didPlayToEndTimeNotification)) { note in
            guard let item = player?.currentItem, note.object as? AVPlayerItem === item else { return }
            // Ready to be watched again.
            player?.pause()
            player?.seek(to: .zero)
            bars = true
        }
    }

    private var playing: Bool { (player?.rate ?? 0) > 0 }

    private var length: Double {
        let known = player?.currentItem?.duration.seconds ?? .nan
        return known.isFinite && known > 0 ? known : Double(attachment.durationMs ?? 0) / 1000
    }

    @ViewBuilder
    private var controls: some View {
        let playing = playing
        if bars || !started {
            VStack {
                Spacer()
                Button {
                    if playing { player?.pause() } else { play() }
                } label: {
                    Image(sign: playing ? .pause : .play)
                        .across(30)
                        .foregroundStyle(loading ? .clear : .ink)
                        .frame(width: 72, height: 72)
                        .background(.black.opacity(0.55), in: .circle)
                        .contentShape(.circle)
                }
                .buttonStyle(.dims)
                .accessibilityLabel(playing ? "Pause" : "Play")
                .overlay { if loading { Fetching(client: client, attachment: attachment).tint(.ink) } }
                .disabled(loading)
                if failed {
                    Text("Couldn't play it")
                        .font(.look(14.5, .medium, like: .subheadline))
                        .padding(.horizontal, 12)
                        .padding(.vertical, 8)
                        .background(.black.opacity(0.55), in: .rect(cornerRadius: 11))
                }
                Spacer()
                if started { place }
            }
            .foregroundStyle(.ink)
        }
    }

    /// Where it's at, and a slider to go elsewhere.
    private var place: some View {
        let length = length
        let at = min(dragging ?? player?.currentTime().seconds ?? 0, max(length, 0))
        return HStack(spacing: 12) {
            Text(clock(at))
            Slider(value: Binding { at } set: { dragging = $0 }, in: 0...max(length, 0.1)) { editing in
                guard !editing, let to = dragging else { return }
                player?.seek(to: CMTime(seconds: to, preferredTimescale: 600), toleranceBefore: .zero, toleranceAfter: .zero)
                dragging = nil
            }
            .tint(.ink)
            .accessibilityLabel("Where it's at")
            Text(clock(length))
        }
        .font(.look(12.5, .medium, like: .caption).monospacedDigit())
        .padding(.horizontal, 20)
        .padding(.bottom, 44)
    }

    private func play() {
        failed = false
        if let player {
            begin(player)
            return
        }
        wanted = true
        guard !loading else { return }
        loading = true
        Task {
            do {
                let copy = try await Videos.file(client, attachment)
                guard wanted else {
                    copy.delete()
                    loading = false
                    return
                }
                file = copy
                let made = AVPlayer(url: copy.url)
                player = made
                begin(made)
            } catch {
                failed = true
            }
            loading = false
        }
    }

    private func begin(_ player: AVPlayer) {
        started = true
        VoicePlayer.stopCurrent()
        VoicePlayer.useSpeaker()
        player.play()
        // Out of its way.
        Task {
            try? await Task.sleep(for: .seconds(2))
            if playing, dragging == nil, !UIAccessibility.isVoiceOverRunning { bars = false }
        }
    }

    private func close() {
        wanted = false
        player?.pause()
        if player != nil { VoicePlayer.doneWithSpeaker() }
        player = nil
        started = false
        file?.delete()
        file = nil
    }
}

/// Only the video: what's over it is drawn by the page it's on.
private struct PlayerView: UIViewRepresentable {
    let player: AVPlayer?
    let onTap: () -> Void
    let onPull: (CGFloat) -> Void
    let onLetGo: (CGFloat) -> Void

    final class Surface: UIView {
        override class var layerClass: AnyClass { AVPlayerLayer.self }
        var onTap: () -> Void = {}
        let pullDown = PullDown()

        func start() {
            addGestureRecognizer(UITapGestureRecognizer(target: self, action: #selector(tapped)))
            pullDown.watch(self)
        }

        @objc private func tapped() { onTap() }
    }

    func makeUIView(context: Context) -> Surface {
        let view = Surface()
        view.start()
        return view
    }

    func updateUIView(_ view: Surface, context: Context) {
        (view.layer as? AVPlayerLayer)?.player = player
        view.onTap = onTap
        view.pullDown.onPull = onPull
        view.pullDown.onLetGo = onLetGo
    }
}
