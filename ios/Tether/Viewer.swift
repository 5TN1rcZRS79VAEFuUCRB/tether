import AVFoundation
import CoreImage
import Photos
import SwiftUI

/// A picture or video, and the message it came in (none for a link's).
struct Sight: Identifiable {
    let attachment: Attachment
    var message: Message?
    /// Its message's: the file is another one once your own has been stored.
    var id: String { message?.id ?? attachment.fileId }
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
        guard case .attachment(let attachment) = message.body, attachment.viewable, !attachment.made else { return nil }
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
    @State private var flight = Flight()
    @State private var grip = Grip()
    @State private var way = Way.coming
    /// The pages are made once it flies, as nothing waits for them then.
    @State private var begun = false
    @State private var pulled = false
    /// It was sent away before it had arrived.
    @State private var next: (() -> Void)?
    @Environment(\.still) private var still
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

    /// On its way here, there, or on its way out.
    private enum Way { case coming, here, going }

    private var sight: Sight { sights.first { $0.id == showing } ?? start }

    var body: some View {
        let shows = bars && begun && !pulled && way != .going
        ZStack {
            FlightGround(flight: flight).ignoresSafeArea()
            if begun { pages.ignoresSafeArea().modifier(TakenAlong(grip: grip)).opacity(way == .here ? 1 : 0) }
            FlightAir(flight: flight, onSized: arrive).ignoresSafeArea().allowsHitTesting(way == .going)
        }
        // Only they fade: a picture on its way back must be gone from the pages at once.
        .overlay {
            VStack(spacing: 0) {
                if shows { top.transition(.opacity) }
                Spacer()
                if shows, let caption = sight.attachment.caption, !sight.attachment.isVideo { words(caption) }
            }
            // On the way here once the chat behind it is dark.
            .animation(.easeOut(duration: 0.15).delay(way == .coming ? 0.1 : 0), value: shows)
        }
        .statusBarHidden(!bars && way != .going)
        .presentationBackground(.clear)
        .onAppear { (grip.onPull, grip.onLetGo) = (pull, letGo) }
        .onChange(of: showing) { Origins.shared.away = showing }
        .onDisappear { Origins.shared.away = nil }
        .environment(\.colorScheme, .dark)
        .sheet(item: $sharing, onDismiss: { lastShared?.delete() }) { ShareSheet(file: $0) }
        .saying($said)
    }

    private var pages: some View {
        let here = sights.firstIndex { $0.id == showing } ?? 0
        return TabView(selection: $showing) {
            ForEach(Array(sights.enumerated()), id: \.element.id) { index, sight in
                let current = showing == sight.id && way != .going
                Group {
                    if sight.attachment.isVideo {
                        VideoPage(
                            client: client, attachment: sight.attachment, current: current, atOnce: sight.id == start.id, bars: $bars, grip: grip
                        )
                    } else {
                        PicturePage(
                            client: client, attachment: sight.attachment, current: current, near: abs(index - here) <= 1,
                            onTap: { bars.toggle() }, grip: grip
                        )
                    }
                }
                .tag(sight.id)
            }
        }
        .tabViewStyle(.page(indexDisplayMode: .never))
    }

    /// Behind words on a picture, from the screen's edge on. It's still dark enough where the words end.
    private static let dark: [Gradient.Stop] = [
        .init(color: .black.opacity(0.75), location: 0), .init(color: .black.opacity(0.55), location: 0.6), .init(color: .clear, location: 1),
    ]

    private var top: some View {
        HStack(spacing: 6) {
            SignButton("Done", .x) { leave() }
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
                        leave {
                            Task {
                                try? await Task.sleep(for: .milliseconds(200))
                                onForward(message)
                            }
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

    // MARK: Coming and going

    /// Out of its place in the chat, if that shows and what's to be seen is here.
    private func arrive() {
        guard !still, let image = Thumbnails.known(start.attachment), let origin = Origins.shared.find(start.id) else {
            flight.appear()
            return DispatchQueue.main.async {
                (Origins.shared.away, begun) = (start.id, true)
                withAnimation(.easeOut(duration: 0.2)) { way = .here }
            }
        }
        flight.arrive(image, from: origin) {
            way = .here
            flight.arrived()
            next?()
        }
        DispatchQueue.main.async { (Origins.shared.away, begun) = (start.id, true) }
    }

    /// Back into its place, which may be another one's by now.
    private func leave(_ speed: CGPoint = .zero, then: @escaping () -> Void = {}) {
        guard way == .here else {
            if way == .coming { next = { leave(then: then) } }
            return
        }
        let lifted = still ? nil : grip.view?.lifted
        withAnimation(lifted == nil ? .easeOut(duration: 0.2) : nil) { way = .going }
        flight.leave(lifted, to: Origins.shared.find(showing), speed: speed) {
            Origins.shared.away = nil
            // It has to be drawn in its place first.
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) {
                onDone()
                then()
            }
        }
    }

    private func pull(_ far: CGSize) {
        guard way == .here else { return }
        grip.far = far
        flight.pulled(far.height)
        if !pulled { pulled = true }
    }

    private func letGo(_ far: CGSize, _ speed: CGPoint) {
        guard way == .here else { return }
        if far.height > 100 || speed.y > 900 { return leave(speed) }
        flight.letGo()
        withAnimation(.spring(duration: 0.3, bounce: 0)) { grip.far = .zero }
        pulled = false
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

/// Knows what it shows, for the way back into the chat.
@MainActor
private protocol Liftable: AnyObject { var lifted: Lifted? { get } }

/// What's showing, and a finger that takes it along.
@MainActor
@Observable
private final class Grip {
    var far = CGSize.zero
    @ObservationIgnored weak var view: (any Liftable)?
    @ObservationIgnored var onPull: (CGSize) -> Void = { _ in }
    @ObservationIgnored var onLetGo: (CGSize, CGPoint) -> Void = { _, _ in }
}

/// Follows the finger, and gets smaller the further it goes down.
private struct TakenAlong: ViewModifier {
    let grip: Grip

    func body(content: Content) -> some View {
        content.scaleEffect(1 - min(max(grip.far.height, 0) / 1000, 0.3)).offset(grip.far)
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
    let grip: Grip
    @State private var large: UIImage?
    @State private var small: UIImage?
    @State private var moving: Data?
    @State private var failed = false

    var body: some View {
        ZStack {
            if let image = large ?? small ?? Thumbnails.known(attachment) {
                ZoomingPicture(image: image, moving: current ? moving : nil, current: current, onTap: onTap, grip: grip)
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
    let grip: Grip

    func makeUIView(context: Context) -> ZoomingView { ZoomingView() }

    func updateUIView(_ view: ZoomingView, context: Context) {
        view.show(image, moving: moving)
        view.onTap = onTap
        view.pullDown.grip = grip
        if current { grip.view = view }
        // Swiped away from: back to its whole size.
        if !current, view.zoomScale != 1 { view.zoomScale = 1 }
    }
}

private final class ZoomingView: UIScrollView, UIScrollViewDelegate, Liftable {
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

    var lifted: Lifted? { picture.image.map { Lifted(image: $0, frame: picture.convert(picture.bounds, to: nil)) } }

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
    weak var grip: Grip?

    func watch(_ view: UIView) {
        let pan = UIPanGestureRecognizer(target: self, action: #selector(moved))
        pan.maximumNumberOfTouches = 1
        pan.delegate = self
        view.addGestureRecognizer(pan)
    }

    @objc private func moved(_ pan: UIPanGestureRecognizer) {
        // In the window: the view itself moves along.
        let to = pan.translation(in: pan.view?.window)
        let far = CGSize(width: to.x, height: to.y)
        switch pan.state {
        case .began, .changed: grip?.onPull(far)
        case .ended: grip?.onLetGo(far, pan.velocity(in: pan.view?.window))
        case .cancelled, .failed: grip?.onLetGo(.zero, .zero)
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
    let grip: Grip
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
            let poster = poster ?? Thumbnails.known(attachment)
            if !started, let poster { Image(uiImage: poster).resizable().scaledToFit() }
            PlayerView(player: player, poster: poster, current: current, onTap: { bars.toggle() }, grip: grip)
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
    /// Its first frame.
    let poster: UIImage?
    let current: Bool
    let onTap: () -> Void
    let grip: Grip

    final class Surface: UIView, Liftable {
        override class var layerClass: AnyClass { AVPlayerLayer.self }
        var onTap: () -> Void = {}
        var poster: UIImage?
        let pullDown = PullDown()
        private var output: AVPlayerItemVideoOutput?
        /// Which way is up in its frames.
        private var up = UIImage.Orientation.up
        private static let drawing = CIContext()

        func start() {
            addGestureRecognizer(UITapGestureRecognizer(target: self, action: #selector(tapped)))
            pullDown.watch(self)
        }

        func show(_ player: AVPlayer?) {
            guard let layer = layer as? AVPlayerLayer, layer.player !== player else { return }
            layer.player = player
            guard let item = player?.currentItem else { return output = nil }
            let output = AVPlayerItemVideoOutput(pixelBufferAttributes: nil)
            item.add(output)
            self.output = output
            _ = Self.drawing
            Task {
                guard let track = try? await item.asset.loadTracks(withMediaType: .video).first,
                      let turned = try? await track.load(.preferredTransform)
                else { return }
                up = switch (turned.a.rounded(), turned.b.rounded()) {
                case (0, 1): .right
                case (-1, 0): .down
                case (0, -1): .left
                default: .up
                }
            }
        }

        var lifted: Lifted? { (frameNow ?? poster).map { Lifted(image: $0, frame: convert(Flight.fit($0.size, in: bounds), to: nil)) } }

        /// The one it's at.
        private var frameNow: UIImage? {
            guard let item = (layer as? AVPlayerLayer)?.player?.currentItem,
                  let pixels = output?.copyPixelBuffer(forItemTime: item.currentTime(), itemTimeForDisplay: nil)
            else { return nil }
            var frame = CIImage(cvPixelBuffer: pixels)
            // No larger than the screen needs it for the moment it flies.
            let scale = min(1600 / max(frame.extent.width, frame.extent.height, 1), 1)
            frame = frame.transformed(by: CGAffineTransform(scaleX: scale, y: scale))
            return Self.drawing.createCGImage(frame, from: frame.extent).map { UIImage(cgImage: $0, scale: 1, orientation: up) }
        }

        @objc private func tapped() { onTap() }
    }

    func makeUIView(context: Context) -> Surface {
        let view = Surface()
        view.start()
        return view
    }

    func updateUIView(_ view: Surface, context: Context) {
        view.show(player)
        view.poster = poster
        view.onTap = onTap
        view.pullDown.grip = grip
        if current { grip.view = view }
    }
}
