import AVFoundation
import SwiftUI
import UIKit

/// What you send goes from where you've written or picked it to its place in the chat, and what it answers goes along. What
/// flies is a copy, over the chat and over where you write; what's in the chat itself only shows once it's there.
///
/// UIKit moves it, in the same animation as the chat, so nothing the app does meanwhile holds it up.
@MainActor
final class Hops {
    /// What sets out: what's said, what that answers, all pictures and videos, and each other file, by its message.
    enum What: Hashable { case words, answered, pictures, file(String) }

    /// Where words set out from. All places are on the screen.
    struct Start {
        /// Their upper left corner, or the middle of their left edge.
        let at: CGPoint
        var middle = false
        /// Where they show, if there's no room there for all of them: that's the end of them then.
        var room: CGRect?
        /// How they look there, and where that is.
        var before: (picture: UIView, at: CGPoint)?
        /// That's how they'll look in the chat, too.
        var same = false
        /// It isn't quite what's there, so it fades in.
        var fades = false
        /// How large they are there, next to how large they'll be.
        var scale: CGFloat = 1
    }

    /// Where something that was picked sets out from.
    struct Spot {
        static let corner: CGFloat = 11
        /// All of it, and the row it's in, which cuts it off.
        let at: CGRect
        let row: CGRect
        var shows: Bool { at.intersects(row) }
    }

    /// One of the pictures or videos.
    struct Picture {
        /// Which of them it is: they lie side by side in the chat, and the first one shows.
        let number: Int
        let image: UIImage
        let video: Bool
        let spot: Spot
    }

    /// Something that flies.
    @MainActor
    private class Piece {
        /// Its place in the chat.
        weak var place: HopsPlace?
        /// It's all in here,
        let frame = UIView()
        /// where these move, too.
        var parts: [UIView] { [] }
        /// This lies over its place in the end, or that far into it.
        var whole: UIView? { frame }
        var inset: CGPoint { .zero }

        /// It shows where its place does just now, to the pixel. Both may still be on their way with the chat.
        final var isThere: Bool {
            guard let now = whole?.layer.presentation(), let there = place?.layer.presentation() else { return true }
            let away = now.convert(there.bounds.origin, from: there)
            return max(abs(away.x + inset.x), abs(away.y + inset.y)) < 0.3
        }

        /// It's where it comes from. What has no place in the chat is only to fade there.
        func setOut(in air: UIView) {}
        /// That's its place now, or will be once the chat has got there.
        func go(to there: CGRect) {}
        /// But for its size it looks as it will there.
        func turn() {}
        func fade() { frame.alpha = 0 }
        func remove() { frame.removeFromSuperview() }
        /// What's in the chat itself shows, from this very picture on.
        func land() { remove() }

        /// It goes on among the chat's rows, from where and how it is just now.
        final func join(_ rows: UIView) {
            guard let now = frame.layer.presentation(), let air = now.superlayer, let there = rows.layer.presentation() else { return }
            let center = air.convert(now.position, to: there)
            let views = [frame] + parts
            let looks = views.map { $0.layer.presentation() ?? $0.layer }
            for view in views { view.layer.removeAllAnimations() }
            frame.accessibilityElementsHidden = true
            frame.isUserInteractionEnabled = false
            rows.addSubview(frame)
            for (view, look) in zip(views, looks) {
                view.bounds = look.bounds
                view.transform = look.affineTransform()
                view.center = view === frame ? center : look.position
                view.alpha = CGFloat(look.opacity)
                view.layer.cornerRadius = look.cornerRadius
            }
        }
    }

    /// Words.
    private final class Said: Piece {
        private let start: Start
        private let make: () -> UIView
        /// The frame cuts off what there's no room for yet.
        private var copy: UIView?
        override var parts: [UIView] { copy.map { [$0] } ?? [] }

        init(_ start: Start, _ make: @escaping () -> UIView) { (self.start, self.make) = (start, make) }

        private func put(_ corner: CGPoint, scale: CGFloat = 1, cut: CGFloat = 0) {
            guard let copy else { return }
            let size = copy.bounds.size
            frame.bounds.size = CGSize(width: size.width, height: size.height - cut)
            frame.transform = CGAffineTransform(scaleX: scale, y: scale)
            frame.center = CGPoint(x: corner.x + size.width * scale / 2, y: corner.y + cut + (size.height - cut) * scale / 2)
            copy.frame.origin = CGPoint(x: 0, y: -cut)
        }

        override func setOut(in air: UIView) {
            if let place {
                let copy = make()
                // With as much room as their longest line takes up, words break where they do there.
                copy.bounds.size = CGSize(width: place.bounds.width.rounded(.up) + 1, height: place.bounds.height)
                self.copy = copy
                var from = air.convert(start.at, from: nil)
                if start.middle { from.y -= copy.bounds.height * start.scale / 2 }
                var cut: CGFloat = 0
                if let room = start.room.map({ air.convert($0, from: nil) }) {
                    from.y = room.maxY - copy.bounds.height
                    cut = min(max(room.minY - from.y, 0), copy.bounds.height)
                }
                frame.clipsToBounds = cut > 0
                frame.addSubview(copy)
                put(from, scale: start.scale, cut: cut)
                air.addSubview(frame)
                if start.same { return }
            }
            guard let before = start.before else { return frame.alpha = start.fades ? 0 : 1 }
            frame.alpha = 0
            before.picture.frame.origin = air.convert(before.at, from: nil)
            air.addSubview(before.picture)
        }

        override func go(to there: CGRect) {
            let was = frame.frame.origin
            put(there.origin)
            start.before?.picture.center.x += there.minX - was.x
            start.before?.picture.center.y += there.minY - was.y
        }

        override func turn() {
            frame.alpha = 1
            start.before?.picture.alpha = 0
        }

        override func fade() {
            super.fade()
            start.before?.picture.alpha = 0
        }

        override func remove() {
            super.remove()
            start.before?.picture.removeFromSuperview()
        }
    }

    /// What was picked. The frame cuts it off at the sides, where its row was to begin with and in the end where its place
    /// is, but not above and below.
    private class Picked: Piece {
        static let far: CGFloat = 4000

        final func open(_ left: CGFloat, _ right: CGFloat, around top: CGFloat) {
            frame.clipsToBounds = true
            frame.frame = CGRect(x: left, y: top - Self.far, width: max(right - left, 0), height: 2 * Self.far)
        }
    }

    /// The first picture grows into its place, and the others are pushed out at the side.
    private final class Beside: Picked {
        private let all: [Picture]
        /// Each with the sign a video has in the chat, and the one it had where it was picked.
        private var views: [(image: UIImageView, signs: [UIView])] = []
        private var lands = false
        /// The page in the chat that the first one is on, and how far into it that one lies.
        private var page = CGRect.zero
        private var into = CGPoint.zero
        override var parts: [UIView] { views.flatMap { [$0.image] + $0.signs } }
        override var whole: UIView? { views.first?.image }
        override var inset: CGPoint { into }

        init(_ all: [Picture]) { self.all = all }

        override func setOut(in air: UIView) {
            guard let first = all.first else { return }
            let row = air.convert(first.spot.row, from: nil)
            let places = all.map { air.convert($0.spot.at, from: nil) }
            open(row.minX, min(row.maxX, places.map(\.maxX).max() ?? row.maxX), around: places[0].minY)
            for (one, at) in zip(all, places) {
                let image = UIImageView(image: one.image)
                image.contentMode = .scaleAspectFill
                image.clipsToBounds = true
                image.layer.cornerCurve = .continuous
                image.layer.cornerRadius = Spot.corner
                // There's a lot more to it than shows here.
                image.layer.minificationFilter = .trilinear
                image.frame = at.offsetBy(dx: -frame.frame.minX, dy: -frame.frame.minY)
                let size = CGSize(width: 54, height: 54)
                let signs = one.video ? [Hops.made(PlaySign(across: 54), size), Hops.made(PickedSign().frame(width: 54, height: 54), size)] : []
                signs.first?.alpha = 0
                signs.forEach(image.addSubview)
                views.append((image, signs))
                frame.insertSubview(image, at: 0)
            }
            centre()
            air.addSubview(frame)
        }

        override func go(to there: CGRect) {
            open(there.minX, there.maxX, around: there.minY)
            page = CGRect(x: 0, y: Self.far, width: there.width, height: there.height)
            for (one, view) in zip(all, views) {
                let its = page.offsetBy(dx: CGFloat(one.number) * there.width, dy: 0)
                let whole = AVMakeRect(aspectRatio: one.image.size, insideRect: its)
                // Among others, pictures are cut to fill their page, but a video isn't. By itself it has the page's shape anyway.
                let fits = one.video && max(its.width - whole.width, its.height - whole.height) > 2
                view.image.frame = fits ? whole : its
                view.image.layer.cornerRadius = 13
                if one.number == 0 { into = fits ? CGPoint(x: whole.minX - its.minX, y: whole.minY - its.minY) : .zero }
            }
            centre()
        }

        private func centre() {
            for view in views {
                for sign in view.signs { sign.center = CGPoint(x: view.image.bounds.midX, y: view.image.bounds.midY) }
            }
        }

        override func turn() {
            for view in views {
                view.signs.first?.alpha = 1
                view.signs.last?.alpha = 0
            }
        }

        /// In the chat there's more on them, such as how many there are. That comes little by little, as these go.
        override func land() {
            guard !lands else { return }
            lands = true
            if into != .zero {
                // Some of that is beside the first one.
                let ground = UIView(frame: page)
                ground.backgroundColor = UIColor(Color.ground)
                frame.insertSubview(ground, at: 0)
            }
            DispatchQueue.main.async {
                UIView.animate(withDuration: 0.15, delay: 0, options: .allowUserInteraction) { self.fade() } completion: { _ in
                    self.remove()
                }
            }
        }
    }

    /// Another file: small where it was picked, it turns into its card.
    private final class Card: Picked {
        private let spot: Spot
        private let make: (small: () -> UIView, card: () -> UIView)
        private let ground = UIView()
        private var small: UIView?
        private var card: UIView?
        override var parts: [UIView] { [ground, small, card].compactMap { $0 } }
        override var whole: UIView? { ground }

        init(_ spot: Spot, small: @escaping () -> UIView, card: @escaping () -> UIView) { (self.spot, make) = (spot, (small, card)) }

        override func setOut(in air: UIView) {
            let (row, at) = (air.convert(spot.row, from: nil), air.convert(spot.at, from: nil))
            open(row.minX, row.maxX, around: at.minY)
            ground.backgroundColor = Tone.up.ui
            ground.clipsToBounds = true
            ground.layer.cornerCurve = .continuous
            ground.layer.cornerRadius = Spot.corner
            ground.frame = at.offsetBy(dx: -frame.frame.minX, dy: -frame.frame.minY)
            let small = make.small()
            small.frame = ground.bounds
            ground.addSubview(small)
            self.small = small
            if let place {
                let card = make.card()
                card.frame = place.bounds
                card.alpha = 0
                ground.addSubview(card)
                self.card = card
            }
            frame.addSubview(ground)
            air.addSubview(frame)
        }

        override func go(to there: CGRect) {
            open(there.minX, there.maxX, around: there.minY)
            ground.frame = CGRect(x: 0, y: Self.far, width: there.width, height: there.height)
            ground.layer.cornerRadius = 12
        }

        override func turn() {
            small?.alpha = 0
            card?.alpha = 1
        }
    }

    @MainActor
    private final class Hop {
        /// It has yet to set out, it's in the air, or a finger has taken it along among the rows.
        enum Way { case waits, flies, rides }

        /// Each lies over the ones before.
        var pieces: [(what: What, piece: Piece)] = []
        let landed: () -> Void
        var way = Way.waits

        init(_ landed: @escaping () -> Void) { self.landed = landed }
    }

    /// How long it takes. (By then all but a hundredth of the way is done.)
    static let long = 0.5
    /// Lies over it all.
    private(set) lazy var air: UIView = {
        let air = UIView()
        air.isUserInteractionEnabled = false
        air.accessibilityElementsHidden = true
        air.addSubview(sky)
        return air
    }()
    /// Where they fly. Over the chat there's something they don't cover.
    private let sky: UIView = {
        let sky = UIView()
        sky.clipsToBounds = true
        return sky
    }()
    /// What the chat's rows are in, within the list.
    weak var rows: UIView?
    private var all: [String: Hop] = [:]

    /// The message with this id is about to go. What `add` is told of is hidden in the chat until `landed`.
    func start(_ id: String, landed: @escaping () -> Void) {
        let hop = Hop(landed)
        all[id] = hop
        // Whatever happens, it shows in the end.
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) { [weak self] in
            if self?.all[id] === hop { self?.land(id) }
        }
    }

    func add(_ what: What, of id: String, from start: Start, _ copy: some View) {
        all[id]?.pieces.append((what, Said(start) { Self.made(copy) }))
    }

    /// Those that are of the message, or were sent together with it.
    func add(_ pictures: [Picture], of id: String) { all[id]?.pieces.append((.pictures, Beside(pictures))) }

    func add(_ what: What, of id: String, from spot: Spot, small: some View, card: some View) {
        all[id]?.pieces.append((what, Card(spot, small: { Self.made(small) }, card: { Self.made(card) })))
    }

    /// A copy for UIKit to move.
    fileprivate static func made(_ copy: some View, _ size: CGSize = .zero) -> UIView {
        let copy = copy.frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading).ignoresSafeArea()
        let view = UIHostingConfiguration { copy }.margins(.all, 0).minSize(width: 0, height: 0).makeContentView()
        view.bounds.size = size
        return view
    }

    /// Its place in the chat is there.
    fileprivate func found(_ place: HopsPlace, for what: What, of id: String) {
        all[id]?.pieces.first { $0.what == what }?.piece.place = place
    }

    /// Those that haven't set out yet.
    var waiting: [String] { all.filter { $0.value.way == .waits }.map(\.key) }

    /// It's in the chat now: its copy is put where it comes from.
    func ready(_ id: String) {
        guard let hop = all[id], hop.way == .waits else { return }
        guard air.window != nil, hop.pieces.allSatisfy({ ($0.piece.place?.bounds.width ?? 0) > 1 }) else { return land(id) }
        hop.way = .flies
        setOut(hop)
        UIView.animate(withDuration: 0.14) { for (_, piece) in hop.pieces { piece.turn() } }
        // It's as good as there by then.
        land(id, after: 1.2 * Self.long)
    }

    private func setOut(_ hop: Hop) {
        UIView.performWithoutAnimation {
            let top = rows?.superview.map { air.convert($0.bounds, from: $0).minY } ?? 0
            sky.frame = CGRect(x: 0, y: top, width: air.bounds.width, height: max(air.bounds.height - top, 0))
            for (_, piece) in hop.pieces {
                piece.setOut(in: sky)
                piece.frame.layoutIfNeeded()
            }
        }
    }

    /// To where their places are now, or will be once the chat has got there. If it glides there, so do they.
    func follow() {
        for (id, hop) in all where hop.way == .flies {
            guard hop.pieces.allSatisfy({ $0.piece.place?.window != nil }) else { land(id); continue }
            for (_, piece) in hop.pieces { if let place = piece.place { piece.go(to: sky.convert(place.bounds, from: place)) } }
        }
    }

    /// It doesn't fly, as the end of the chat doesn't show. It isn't just gone from where it was, though.
    func fade(_ id: String) {
        guard let hop = all.removeValue(forKey: id), air.window != nil else { return }
        setOut(hop)
        fade(hop)
    }

    /// It isn't going to be in the chat after all: it's back where it came from.
    func callOff(_ id: String) {
        if let hop = all.removeValue(forKey: id) { fade(hop) }
    }

    private func fade(_ hop: Hop) {
        UIView.animate(withDuration: 0.12) { for (_, piece) in hop.pieces { piece.fade() } } completion: { _ in
            for (_, piece) in hop.pieces { piece.remove() }
        }
    }

    /// A finger moves the chat now. What's still in the air goes along with its rows, and does the rest of its way there.
    func drop(into rows: UIView) {
        for (id, hop) in all where hop.way != .rides {
            guard hop.way == .flies, hop.pieces.allSatisfy({ $0.piece.place?.window != nil }) else { land(id); continue }
            hop.way = .rides
            for (_, piece) in hop.pieces {
                guard let place = piece.place else { continue }
                UIView.performWithoutAnimation { piece.join(rows) }
                UIView.animate(withDuration: 0.2, delay: 0, options: [.curveEaseOut, .allowUserInteraction]) {
                    piece.go(to: rows.convert(place.bounds, from: place))
                    piece.turn()
                }
            }
            land(id, after: 0.2)
        }
    }

    /// Then, though not before it's there: from further away it'd jump.
    private func land(_ id: String, after seconds: Double) {
        guard let hop = all[id] else { return }
        let way = hop.way
        DispatchQueue.main.asyncAfter(deadline: .now() + seconds) { [weak self] in
            guard let self, all[id] === hop, hop.way == way else { return }
            if hop.pieces.allSatisfy({ $0.piece.isThere }) { land(id) } else { land(id, after: 0.03) }
        }
    }

    /// Those in the chat show now. In that same picture their copies go: both at once would look bold for a moment.
    private func land(_ id: String) {
        guard let hop = all.removeValue(forKey: id) else { return }
        for (what, piece) in hop.pieces {
            guard let place = piece.place, place.window != nil else { piece.remove(); continue }
            // These take a little longer to go, and the chat may move meanwhile.
            if what == .pictures, hop.way == .flies, let rows { UIView.performWithoutAnimation { piece.join(rows) } }
            place.left = { piece.land() }
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.2) { piece.land() }
        }
        hop.landed()
    }
}

/// What they fly in.
struct HopsAir: UIViewRepresentable {
    let hops: Hops

    func makeUIView(context: Context) -> UIView { hops.air }

    func updateUIView(_: UIView, context: Context) {}
}

/// Where a part of a message belongs while it's still on its way.
struct HopsEnd: UIViewRepresentable {
    let hops: Hops
    let what: Hops.What
    let id: String

    func makeUIView(context: Context) -> HopsPlace {
        let place = HopsPlace()
        place.isUserInteractionEnabled = false
        hops.found(place, for: what, of: id)
        return place
    }

    func updateUIView(_: HopsPlace, context: Context) {}
}

/// It's taken away in the very picture in which what belongs there shows.
final class HopsPlace: UIView {
    fileprivate var left: (() -> Void)?

    override func didMoveToWindow() {
        super.didMoveToWindow()
        guard window == nil else { return }
        left?()
        left = nil
    }
}

/// What of a message is still on its way to the chat.
struct Flying: Equatable {
    let hops: Hops
    let id: String
    let what: Set<Hops.What>

    static func == (one: Flying, other: Flying) -> Bool { one.hops === other.hops && one.id == other.id && one.what == other.what }
}

extension EnvironmentValues {
    /// Of the message that's drawn.
    @Entry var flying: Flying?
}

extension View {
    /// This is where that part of a message belongs. It shows once it's here.
    func lands(_ what: Hops.What) -> some View { modifier(Lands(what: what)) }
}

private struct Lands: ViewModifier {
    let what: Hops.What
    @Environment(\.flying) private var flying

    func body(content: Content) -> some View {
        let flying = flying.flatMap { $0.what.contains(what) ? $0 : nil }
        content
            .opacity(flying == nil ? 1 : 0)
            .background { if let flying { HopsEnd(hops: flying.hops, what: what, id: flying.id) } }
    }
}

/// Where something is on the screen just now: whatever has a `Located` behind it.
@MainActor
final class Whereabouts {
    fileprivate weak var view: UIView?

    nonisolated init() {}

    var frame: CGRect? { view.flatMap { $0.window == nil ? nil : $0.convert($0.bounds, to: nil) } }
}

struct Located: UIViewRepresentable {
    let at: Whereabouts

    func makeUIView(context: Context) -> UIView {
        let view = UIView()
        view.isUserInteractionEnabled = false
        return view
    }

    func updateUIView(_ view: UIView, context: Context) { at.view = view }
}
