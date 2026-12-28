import AVKit
import LiveKit
import SwiftUI

/// Whom to show where there's only room for one.
@MainActor
struct Watching {
    private var last: Tile?

    /// Whoever has the whole display; or else a shared screen; or else, of
    /// those with a camera, the one who talks. While nobody talks it stays as it
    /// is, also when their camera goes off and nobody else has one on, or when
    /// they drop out for a moment.
    mutating func choose(_ tiles: [Tile], large: String?) -> Tile? {
        let others = tiles.filter { !$0.local }
        let seen = others.filter(\.shows)
        let id = last?.id
        var next = seen.first { $0.id == large } ?? seen.first(where: \.screen)
        if next == nil { next = seen.first { $0.id == id && $0.speaking } ?? seen.first(where: \.speaking) }
        if next == nil { next = seen.first { $0.id == id } ?? seen.first }
        if next == nil { next = others.first { $0.id == id } ?? others.first { !$0.screen } }
        if next == nil {
            next = last
            next?.video = nil
            #if DEBUG
            next?.still = nil
            #endif
        }
        last = next
        return next
    }
}

/// When you leave Tether during a call, what somebody shows there goes on in a
/// small window over whatever comes next.
@MainActor
final class SmallWindow: NSObject {
    /// Lies under the whole app. The small window comes from `place` in it,
    /// where the picture was, and goes back there.
    let under = UIView()
    private let place = UIView()
    /// Only while there's something to watch: iOS opens the window whenever
    /// Tether is left with one of these around.
    private var controller: AVPictureInPictureController?
    private lazy var picture = WindowPicture()
    private var watching = Watching()
    private var tiles: [Tile] = []
    private var tile: Tile?
    private var suspended: NSKeyValueObservation?
    private var observers: [NSObjectProtocol] = []
    private var closing: Task<Void, Never>? {
        didSet { oldValue?.cancel() }
    }

    /// Tether closes it, rather than somebody who tapped it.
    private var ours = false

    /// It's there.
    private(set) var open = false
    /// Who has the whole display in the call, by their tile.
    var large: String? {
        didSet { if large != oldValue { show(tiles) } }
    }

    private var told = ""

    /// Somebody's own picture.
    var face: (String) -> UIImage? = { _ in nil }
    /// Somebody tapped the window: back to the call.
    var onBack: () -> Void = {}

    override init() {
        super.init()
        under.isUserInteractionEnabled = false
        under.addSubview(place)
        place.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        let center = NotificationCenter.default
        observers = [
            center.addObserver(forName: UIApplication.willResignActiveNotification, object: nil, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated { self?.leaving() }
            },
            // The picture is back in Tether. If they came by tapping the
            // window, iOS closes it by itself.
            center.addObserver(forName: UIApplication.didBecomeActiveNotification, object: nil, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated { self?.stop(after: .milliseconds(400)) }
            },
        ]
    }

    deinit {
        observers.forEach(NotificationCenter.default.removeObserver)
    }

    /// Everybody in the call, as they are now.
    func show(_ tiles: [Tile]) {
        self.tiles = tiles
        guard let next = watching.choose(tiles, large: large) else { return }
        tile = next
        if next.shows, controller == nil { prepare() }
        guard controller != nil else { return }
        let owner = tiles.first { $0.identity == next.identity && !$0.screen }
        picture.show(next, name: owner?.name ?? next.name, face: face(next.userId))
        if !next.shows, !open { controller = nil }
    }

    /// The call is over.
    func close() {
        tiles = []
        tile = nil
        let way = ProcessInfo.processInfo.environment["TETHER_TEST_CLOSES"] ?? "stop"
        NSLog("SMALLWIN close by \(way), open \(open) app \(UIApplication.shared.applicationState.rawValue)")
        guard open else { return controller = nil }
        switch way {
        case "source": controller?.contentSource = nil
        case "gone":
            suspended = nil
            controller = nil
        case "both":
            controller?.contentSource = nil
            suspended = nil
            controller = nil
        default: stop()
        }
    }

    private func prepare() {
        // Not on an iPhone that's only simulated.
        NSLog("SMALLWIN supported \(AVPictureInPictureController.isPictureInPictureSupported())")
        guard AVPictureInPictureController.isPictureInPictureSupported() else { return }
        place.frame = under.bounds
        let controller = AVPictureInPictureController(
            contentSource: .init(activeVideoCallSourceView: place, contentViewController: picture)
        )
        controller.canStartPictureInPictureAutomaticallyFromInline = true
        controller.delegate = self
        // Behind the lock screen, for one.
        suspended = controller.observe(\.isPictureInPictureSuspended) { [weak self] controller, _ in
            let suspended = controller.isPictureInPictureSuspended
            Task { @MainActor in self?.picture.suspended = suspended }
        }
        self.controller = controller
        Task { [weak self] in
            for _ in 1...100_000 {
                guard let self, self.controller === controller else { return }
                let now = "possible \(controller.isPictureInPicturePossible) active \(controller.isPictureInPictureActive) suspended \(controller.isPictureInPictureSuspended) app \(UIApplication.shared.applicationState.rawValue) place \(self.place.frame)"
                if now != told { told = now; NSLog("SMALLWIN now \(now)") }
                try? await Task.sleep(for: .milliseconds(20))
            }
        }
    }

    private func leaving() {
        NSLog("SMALLWIN leaving open \(open) closing \(closing != nil) app \(UIApplication.shared.applicationState.rawValue)")
        // Away again before it was closed.
        if tile != nil {
            closing = nil
            ours = false
        }
        findPicture()
    }

    /// Where the picture is in Tether.
    private func findPicture() {
        place.frame = under.bounds
        guard let video = tile?.video, let window = under.window else { return }
        func find(_ view: UIView) -> VideoView? {
            if let view = view as? VideoView, view.track === video { return view }
            for view in view.subviews.reversed() where !view.isHidden { if let found = find(view) { return found } }
            return nil
        }
        if let found = find(window) { place.frame = under.convert(found.bounds, from: found) }
    }

    /// While Tether isn't in front, or still on its way there, iOS doesn't
    /// listen, and doesn't say so either: it's told until the window is gone.
    private func stop(after wait: Duration = .zero) {
        NSLog("SMALLWIN stop open \(open) closing \(closing != nil) app \(UIApplication.shared.applicationState.rawValue)")
        guard open, closing == nil else { return }
        closing = Task { [weak self] in
            try? await Task.sleep(for: wait)
            for time in 1...100 where !Task.isCancelled {
                self?.ours = true
                NSLog("SMALLWIN stopping \(time) app \(UIApplication.shared.applicationState.rawValue) active \(self?.controller?.isPictureInPictureActive as Any)")
                self?.controller?.stopPictureInPicture()
                try? await Task.sleep(for: .milliseconds(50))
            }
            guard let self, !Task.isCancelled else { return }
            // Without a controller there's no window either.
            NSLog("SMALLWIN gave up")
            self.controller = nil
            self.opened(false)
            self.show(self.tiles)
        }
    }

    fileprivate func opened(_ open: Bool) {
        NSLog("SMALLWIN open \(open) app \(UIApplication.shared.applicationState.rawValue)")
        self.open = open
        ours = false
        picture.seen = open
        if open { return }
        closing = nil
        // There may be nothing to watch any more.
        if tile?.shows != true { controller = nil }
    }
}

extension SmallWindow: AVPictureInPictureControllerDelegate {
    func pictureInPictureControllerWillStartPictureInPicture(_: AVPictureInPictureController) { opened(true) }

    func pictureInPictureControllerDidStopPictureInPicture(_: AVPictureInPictureController) { opened(false) }

    func pictureInPictureController(_: AVPictureInPictureController, failedToStartPictureInPictureWithError error: any Error) {
        NSLog("SMALLWIN failed \(error)")
        opened(false)
    }

    func pictureInPictureControllerDidStartPictureInPicture(_: AVPictureInPictureController) { NSLog("SMALLWIN did start") }

    func pictureInPictureControllerWillStopPictureInPicture(_: AVPictureInPictureController) { NSLog("SMALLWIN will stop") }

    func pictureInPictureController(
        _: AVPictureInPictureController, restoreUserInterfaceForPictureInPictureStopWithCompletionHandler done: @escaping (Bool) -> Void
    ) {
        NSLog("SMALLWIN back, ours \(ours) closing \(closing != nil) app \(UIApplication.shared.applicationState.rawValue)")
        if !ours { onBack() }
        done(true)
    }
}

/// What's in the small window: somebody's picture, or their face while there's none.
private final class WindowPicture: AVPictureInPictureVideoCallViewController {
    private let video = VideoView()
    private let person = UIHostingController(rootView: Person())
    #if DEBUG
    private let still = UIImageView()
    #endif
    private var tile: Tile?

    /// Somebody can see it.
    var seen = false {
        didSet { if seen != oldValue { update() } }
    }

    /// The window is there, but out of sight.
    var suspended = false {
        didSet { if suspended != oldValue { update() } }
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        person.safeAreaRegions = []
        addChild(person)
        view.addSubview(person.view)
        person.didMove(toParent: self)
        // The only way to draw while Tether isn't in front.
        video.renderMode = .sampleBuffer
        video.layoutMode = .fit
        video.mirrorMode = .off
        view.addSubview(video)
        #if DEBUG
        still.contentMode = .scaleAspectFit
        view.addSubview(still)
        #endif
        update()
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        for part in view.subviews { part.frame = view.bounds }
        NSLog("SMALLWIN size \(view.bounds.size) scale \(traitCollection.displayScale) preferred \(preferredContentSize)")
        ask()
    }

    func show(_ tile: Tile, name: String, face: UIImage?) {
        self.tile = tile
        person.rootView = Person(name: name, face: face)
        // Its shape: how large it is, iOS and the person decide. Without a
        // picture it stays as it was.
        var size = tile.size ?? .zero
        if size.width <= 0 || size.height <= 0 { size = preferredContentSize }
        if size.width <= 0 || size.height <= 0 { size = CGSize(width: 16, height: 9) }
        if preferredContentSize != size { preferredContentSize = size }
        update()
    }

    private var track: (any VideoTrack)? { tile?.undecryptable == false ? tile?.video : nil }

    private func update() {
        guard isViewLoaded else { return }
        video.track = seen ? track : nil
        video.isHidden = track == nil
        #if DEBUG
        still.image = tile?.still
        #endif
        ask()
    }

    /// Only as much of it as there's room for.
    private func ask() {
        let scale = traitCollection.displayScale
        Shown.inSmallWindow(
            seen && !suspended ? track : nil, CGSize(width: view.bounds.width * scale, height: view.bounds.height * scale)
        )
    }

    private struct Person: View {
        var name = ""
        var face: UIImage?

        var body: some View {
            GeometryReader { area in
                Avatar(name: name, size: min(area.size.width, area.size.height) * 0.55, picture: face)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            .background(.side)
        }
    }
}

/// Under the app: where the small window comes from.
struct ShrinksFrom: UIViewRepresentable {
    let window: SmallWindow
    @Environment(AppModel.self) private var model

    func makeUIView(context: Context) -> UIView {
        window.face = { [weak model] in model?.picture($0) }
        return window.under
    }

    func updateUIView(_: UIView, context: Context) {}
}
