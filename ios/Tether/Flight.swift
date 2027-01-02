import SwiftUI

/// Where the pictures in a chat are on the screen: one that's opened grows out of its place there, and goes back into it.
@MainActor
@Observable
final class Origins {
    static let shared = Origins()
    /// The one that's shown large. Its place is empty meanwhile.
    var away: String?
    @ObservationIgnored fileprivate var marks: Set<Mark> = []

    /// In the window.
    struct Origin: Equatable {
        /// All of its place, and as much of that as shows.
        var all: CGRect
        var seen: CGRect
        var corner: CGFloat

        /// The ones of its corners that show: where something covers it, it ends straight.
        var corners: CACornerMask {
            let (left, right) = (seen.minX - all.minX < 1, all.maxX - seen.maxX < 1)
            let (top, bottom) = (seen.minY - all.minY < 1, all.maxY - seen.maxY < 1)
            var corners: CACornerMask = []
            if top, left { corners.insert(.layerMinXMinYCorner) }
            if top, right { corners.insert(.layerMaxXMinYCorner) }
            if bottom, left { corners.insert(.layerMinXMaxYCorner) }
            if bottom, right { corners.insert(.layerMaxXMaxYCorner) }
            return corners
        }
    }

    /// Nil if nothing of it shows, or so little that nobody would see where it comes from.
    func find(_ id: String) -> Origin? {
        marks.filter { $0.id == id }.compactMap(\.origin).max { $0.seen.width * $0.seen.height < $1.seen.width * $1.seen.height }
    }

    /// Lies behind a picture and knows where it is.
    fileprivate final class Mark: UIView {
        var id = ""
        var corner: CGFloat = 0

        override func didMoveToWindow() {
            super.didMoveToWindow()
            if window == nil { Origins.shared.marks.remove(self) } else { Origins.shared.marks.insert(self) }
        }

        var origin: Origin? {
            guard let window else { return nil }
            let all = convert(bounds, to: nil)
            var seen = all.intersection(window.bounds)
            var around = superview
            while let view = around {
                if view.clipsToBounds { seen = seen.intersection(view.convert(view.bounds, to: nil)) }
                around = view.superview
            }
            guard !seen.isNull, seen.width * seen.height > all.width * all.height / 4 else { return nil }
            return Origin(all: all, seen: seen, corner: corner)
        }
    }
}

private struct OriginMark: UIViewRepresentable {
    let id: String
    let corner: CGFloat

    func makeUIView(context: Context) -> Origins.Mark {
        let mark = Origins.Mark()
        mark.isUserInteractionEnabled = false
        return mark
    }

    func updateUIView(_ mark: Origins.Mark, context: Context) { (mark.id, mark.corner) = (id, corner) }
}

private struct Homed: ViewModifier {
    let id: String
    let corner: CGFloat

    func body(content: Content) -> some View {
        content.opacity(Origins.shared.away == id ? 0 : 1).background { OriginMark(id: id, corner: corner) }
    }
}

extension View {
    /// This is where that picture is in a chat, with corners this round.
    func origin(of id: String, corner: CGFloat) -> some View { modifier(Homed(id: id, corner: corner)) }
}

/// What's shown on the whole screen, as it is at this moment.
struct Lifted {
    let image: UIImage
    /// Where all of the picture is, in the window.
    let frame: CGRect
}

/// Takes a picture from its place in a chat to the whole screen, and back. UIKit moves it, so nothing the app does
/// meanwhile holds it up.
@MainActor
final class Flight {
    /// Behind it all.
    private(set) lazy var ground: UIView = {
        let ground = UIView()
        ground.backgroundColor = .black
        ground.alpha = 0
        return ground
    }()
    /// Over it all.
    private(set) lazy var air: Air = {
        let air = Air()
        air.isUserInteractionEnabled = false
        air.addSubview(frame)
        return air
    }()
    /// Cuts off what doesn't show of the picture.
    private lazy var frame: UIView = {
        let frame = UIView()
        frame.isHidden = true
        frame.clipsToBounds = true
        frame.layer.cornerCurve = .continuous
        frame.addSubview(picture)
        return frame
    }()
    private lazy var picture: UIImageView = {
        let picture = UIImageView()
        // Else it would flicker on its way to being small.
        picture.layer.minificationFilter = .trilinear
        return picture
    }()
    private var count = 0

    final class Air: UIView {
        /// Once it's on the screen, as large as that.
        var onSized: (() -> Void)?

        override func layoutSubviews() {
            super.layoutSubviews()
            guard window != nil, bounds.width > 0, bounds.height > 0 else { return }
            onSized?()
            onSized = nil
        }
    }

    /// As large as it can be with all of it in there.
    nonisolated static func fit(_ size: CGSize, in room: CGRect) -> CGRect { laid(size, room, min) }

    /// As small as it can be without leaving anything of that empty.
    nonisolated static func fill(_ size: CGSize, _ room: CGRect) -> CGRect { laid(size, room, max) }

    private nonisolated static func laid(_ size: CGSize, _ room: CGRect, _ which: (CGFloat, CGFloat) -> CGFloat) -> CGRect {
        guard size.width > 0, size.height > 0 else { return room }
        let scale = which(room.width / size.width, room.height / size.height)
        let (width, height) = (size.width * scale, size.height * scale)
        return CGRect(x: room.midX - width / 2, y: room.midY - height / 2, width: width, height: height)
    }

    /// How much of its way it would go in a second, at that speed.
    nonisolated static func pace(_ speed: CGPoint, from: CGRect, to: CGRect) -> CGFloat {
        let (x, y) = (to.midX - from.midX, to.midY - from.midY)
        let far = x * x + y * y
        guard far > 100 else { return 0 }
        return min(max((speed.x * x + speed.y * y) / far, -12), 24)
    }

    private func put(_ all: CGRect, seen: CGRect, corner: CGFloat) {
        frame.frame = seen
        frame.layer.cornerRadius = corner
        picture.frame = all.offsetBy(dx: -seen.minX, dy: -seen.minY)
    }

    private func show(_ image: UIImage) {
        count += 1
        picture.image = image
        frame.alpha = 1
        frame.isHidden = false
    }

    /// From there to the whole screen.
    func arrive(_ image: UIImage, from origin: Origins.Origin, then: @escaping () -> Void) {
        show(image)
        frame.layer.maskedCorners = origin.corners
        put(Self.fill(image.size, air.convert(origin.all, from: nil)), seen: air.convert(origin.seen, from: nil), corner: origin.corner)
        let there = Self.fit(image.size, in: air.bounds)
        UIView.animate(springDuration: 0.38, bounce: 0) {
            self.ground.alpha = 1
            self.put(there, seen: there, corner: 0)
        } completion: { _ in then() }
    }

    /// It's in the pages now, which lie under it. They have a moment to be drawn.
    func arrived() {
        let mine = count
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.06) {
            if self.count == mine { self.frame.isHidden = true }
        }
    }

    func appear() { UIView.animate(withDuration: 0.2) { self.ground.alpha = 1 } }

    /// How dark it is behind something that's been pulled this far down.
    func pulled(_ far: CGFloat) { ground.alpha = 1 - min(max(far, 0) / 400, 0.7) }

    func letGo() { UIView.animate(springDuration: 0.3, bounce: 0) { self.ground.alpha = 1 } }

    /// Back to its place, on from where it is and as fast. Where that doesn't show, it fades. `landed`: it has to be
    /// drawn in its place again.
    func leave(
        _ lifted: Lifted?, to origin: Origins.Origin?, speed: CGPoint, landed: @escaping () -> Void, then: @escaping () -> Void
    ) {
        // What's tapped now isn't meant for what's coming.
        air.isUserInteractionEnabled = true
        guard let lifted else {
            landed()
            UIView.animate(withDuration: 0.2) { self.ground.alpha = 0 } completion: { _ in then() }
            return
        }
        show(lifted.image)
        let here = air.convert(lifted.frame, from: nil)
        put(here, seen: here, corner: 0)
        guard let origin else {
            let on = CGPoint(x: min(max(speed.x / 8, -120), 120), y: min(max(speed.y / 8, -120), 120))
            UIView.animate(withDuration: 0.22, delay: 0, options: .curveEaseOut) {
                self.ground.alpha = 0
                self.frame.alpha = 0
                let there = here.insetBy(dx: here.width * 0.04, dy: here.height * 0.04).offsetBy(dx: on.x, dy: on.y)
                self.put(there, seen: there, corner: 0)
            } completion: { _ in then() }
            return landed()
        }
        frame.layer.maskedCorners = origin.corners
        let (all, seen) = (Self.fill(lifted.image.size, air.convert(origin.all, from: nil)), air.convert(origin.seen, from: nil))
        UIView.animate(springDuration: 0.38, bounce: 0, initialSpringVelocity: Self.pace(speed, from: here, to: seen)) {
            self.ground.alpha = 0
            self.put(all, seen: seen, corner: origin.corner)
        }
        // By then it's there, but for a hair. What lies over it in the chat, like how many there are, comes up as this one goes.
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.4) {
            landed()
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) {
                UIView.animate(withDuration: 0.15, delay: 0, options: .curveEaseOut) { self.frame.alpha = 0 } completion: { _ in then() }
            }
        }
    }
}

struct FlightGround: UIViewRepresentable {
    let flight: Flight

    func makeUIView(context: Context) -> UIView { flight.ground }

    func updateUIView(_: UIView, context: Context) {}
}

struct FlightAir: UIViewRepresentable {
    let flight: Flight
    let onSized: () -> Void

    func makeUIView(context: Context) -> Flight.Air {
        flight.air.onSized = onSized
        return flight.air
    }

    func updateUIView(_: Flight.Air, context: Context) {}
}

/// What this changes is there at once. For a page that's pushed no transaction sees to that: UIKit moves it, whatever it says.
@MainActor
func atOnce(_ change: () -> Void) {
    UIView.setAnimationsEnabled(false)
    withTransaction(.still, change)
    // By the second turn after this one SwiftUI has passed it on.
    DispatchQueue.main.async { DispatchQueue.main.async { UIView.setAnimationsEnabled(true) } }
}

extension Transaction {
    /// Without any motion but its own.
    static var still: Transaction {
        var transaction = Transaction()
        transaction.disablesAnimations = true
        return transaction
    }
}
