import SwiftUI
import UIKit

/// The words of your own message go from where you've written them to their place in the chat, and what they answer goes
/// along. What flies is a copy, over the chat and over where you write; those in the chat itself only show once it's there.
///
/// UIKit moves it, in the same animation as the chat, so nothing the app does meanwhile holds it up.
@MainActor
final class Hops {
    /// What sets out: what's said, or what that answers.
    enum What: Hashable { case words, answered }

    /// Where it sets out from. All places are on the screen.
    struct Start {
        /// Its upper left corner, or the middle of its left edge.
        let at: CGPoint
        var middle = false
        /// Where it shows, if there's no room there for all of it: that's the end of it then.
        var room: CGRect?
        /// How it looks there, and where that is.
        var before: (picture: UIView, at: CGPoint)?
        /// That's how it'll look in the chat, too.
        var same = false
        /// It isn't quite what's there, so it fades in.
        var fades = false
        /// How large it is there, next to how large it'll be.
        var scale: CGFloat = 1
    }

    @MainActor
    private final class Piece {
        let start: Start
        let make: () -> UIView
        /// Its place in the chat.
        weak var place: HopsPlace?
        /// What flies, in something that cuts off what there's no room for yet.
        var copy: UIView?
        let frame = UIView()

        init(_ start: Start, _ make: @escaping () -> UIView) { (self.start, self.make) = (start, make) }

        func put(_ corner: CGPoint, scale: CGFloat = 1, cut: CGFloat = 0) {
            guard let copy else { return }
            let size = copy.bounds.size
            frame.bounds.size = CGSize(width: size.width, height: size.height - cut)
            frame.transform = CGAffineTransform(scaleX: scale, y: scale)
            frame.center = CGPoint(x: corner.x + size.width * scale / 2, y: corner.y + cut + (size.height - cut) * scale / 2)
            copy.frame.origin = CGPoint(x: 0, y: -cut)
        }

        /// It goes on among the chat's rows, from where and how it is just now.
        func join(_ rows: UIView) {
            guard let copy, let now = frame.layer.presentation(), let air = now.superlayer, let there = rows.layer.presentation()
            else { return }
            let (center, inside) = (air.convert(now.position, to: there), copy.layer.presentation()?.position ?? copy.center)
            for layer in [frame.layer, copy.layer] { layer.removeAllAnimations() }
            frame.accessibilityElementsHidden = true
            rows.addSubview(frame)
            (frame.bounds, frame.transform, frame.center) = (now.bounds, now.affineTransform(), center)
            (frame.alpha, copy.center) = (CGFloat(now.opacity), inside)
        }

        func remove() {
            frame.removeFromSuperview()
            start.before?.picture.removeFromSuperview()
        }
    }

    @MainActor
    private final class Hop {
        /// It has yet to set out, it's in the air, or a finger has taken it along among the rows.
        enum Way { case waits, flies, rides }

        var pieces: [What: Piece] = [:]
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
        return air
    }()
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
        let copy = copy.frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading).ignoresSafeArea()
        all[id]?.pieces[what] = Piece(start) {
            UIHostingConfiguration { copy }.margins(.all, 0).minSize(width: 0, height: 0).makeContentView()
        }
    }

    /// Its place in the chat is there.
    fileprivate func found(_ place: HopsPlace, for what: What, of id: String) { all[id]?.pieces[what]?.place = place }

    /// Those that haven't set out yet.
    var waiting: [String] { all.filter { $0.value.way == .waits }.map(\.key) }

    /// It's in the chat now: its copy is put where it comes from.
    func ready(_ id: String) {
        guard let hop = all[id], hop.way == .waits else { return }
        guard air.window != nil, hop.pieces.values.allSatisfy({ ($0.place?.bounds.width ?? 0) > 1 }) else { return land(id) }
        hop.way = .flies
        for piece in hop.pieces.values { setOut(piece) }
        // It's as good as there by then.
        land(id, after: 1.2 * Self.long)
    }

    private func setOut(_ piece: Piece) {
        guard let place = piece.place else { return }
        let (start, copy) = (piece.start, piece.make())
        // With as much room as their longest line takes up, words break where they do there.
        copy.bounds.size = CGSize(width: place.bounds.width.rounded(.up) + 1, height: place.bounds.height)
        piece.copy = copy
        var from = air.convert(start.at, from: nil)
        if start.middle { from.y -= copy.bounds.height * start.scale / 2 }
        var cut: CGFloat = 0
        if let room = start.room.map({ air.convert($0, from: nil) }) {
            from.y = room.maxY - copy.bounds.height
            cut = min(max(room.minY - from.y, 0), copy.bounds.height)
        }
        let before = start.same ? nil : start.before
        UIView.performWithoutAnimation {
            piece.frame.clipsToBounds = cut > 0
            piece.frame.addSubview(copy)
            piece.put(from, scale: start.scale, cut: cut)
            air.addSubview(piece.frame)
            piece.frame.layoutIfNeeded()
            if let before {
                before.picture.frame.origin = air.convert(before.at, from: nil)
                air.addSubview(before.picture)
            }
            if before != nil || start.fades { piece.frame.alpha = 0 }
        }
        if before != nil || start.fades {
            UIView.animate(withDuration: 0.14) {
                piece.frame.alpha = 1
                before?.picture.alpha = 0
            }
        }
    }

    /// To where their places are now, or will be once the chat has got there. If it glides there, so do they.
    func follow() {
        for (id, hop) in all where hop.way == .flies {
            for piece in hop.pieces.values {
                guard let place = piece.place, place.window != nil else {
                    land(id)
                    break
                }
                let there = air.convert(CGPoint.zero, from: place)
                let was = piece.frame.frame.origin
                piece.put(there)
                piece.start.before?.picture.center.x += there.x - was.x
                piece.start.before?.picture.center.y += there.y - was.y
            }
        }
    }

    /// What doesn't fly doesn't just vanish from where it was written.
    func fade(_ start: Start) {
        guard let before = start.before, air.window != nil else { return }
        UIView.performWithoutAnimation {
            before.picture.frame.origin = air.convert(before.at, from: nil)
            air.addSubview(before.picture)
        }
        UIView.animate(withDuration: 0.12) { before.picture.alpha = 0 } completion: { _ in before.picture.removeFromSuperview() }
    }

    /// A finger moves the chat now. What's still in the air goes along with its rows, and does the rest of its way there.
    func drop(into rows: UIView) {
        for (id, hop) in all where hop.way != .rides {
            guard hop.way == .flies, hop.pieces.values.allSatisfy({ $0.place?.window != nil }) else { land(id); continue }
            hop.way = .rides
            for piece in hop.pieces.values {
                guard let place = piece.place else { continue }
                UIView.performWithoutAnimation { piece.join(rows) }
                UIView.animate(withDuration: 0.2, delay: 0, options: [.curveEaseOut, .allowUserInteraction]) {
                    piece.put(rows.convert(CGPoint.zero, from: place))
                    piece.frame.alpha = 1
                    piece.start.before?.picture.alpha = 0
                }
            }
            land(id, after: 0.2)
        }
    }

    private func land(_ id: String, after seconds: Double) {
        guard let hop = all[id] else { return }
        let way = hop.way
        DispatchQueue.main.asyncAfter(deadline: .now() + seconds) { [weak self] in
            if self?.all[id] === hop, hop.way == way { self?.land(id) }
        }
    }

    /// Those in the chat show now. In that same picture their copies go: both at once would look bold for a moment.
    private func land(_ id: String) {
        guard let hop = all.removeValue(forKey: id) else { return }
        for piece in hop.pieces.values {
            guard let place = piece.place, place.window != nil else { piece.remove(); continue }
            place.left = { piece.remove() }
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.2) { piece.remove() }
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

/// Where a message's words belong, or what they answer, while they're still on their way.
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

/// Where something is on the screen just now: whatever has a `Located` behind it.
@MainActor
final class Whereabouts {
    fileprivate weak var view: UIView?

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
