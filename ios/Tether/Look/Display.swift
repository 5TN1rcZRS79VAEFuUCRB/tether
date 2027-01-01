import UIKit

/// The display under a page, as it's seen just now. When it's turned, the system lets it get from one shape to the other,
/// but everything is laid out for the new one at once, from its upper left corner. What lies on it stays where it is from
/// the middle instead, and goes on from there.
@MainActor
final class Display: Moves {
    /// Something on the page. The system turns the window it's in.
    weak var view: UIView?
    /// How large it'll be, and how large it is.
    private(set) var size = CGSize.zero
    private(set) var seen = CGSize.zero
    /// How much further than the page it goes at each side, while it turns.
    private(set) var edge = Spot.zero
    /// Until when that should be over.
    private var left = 0.0

    /// How far a page that's laid out for so much room has to be moved, so that it's in the middle.
    func off(_ page: CGSize) -> Spot { Spot(seen.width - page.width, seen.height - page.height) / 2 }

    /// It has another size from now on, or gets there when it `turns`.
    func set(_ size: CGSize, turns: Bool) {
        self.size = size
        left = turns ? 1 : 0
        look()
        edge = pointwiseMax(off(size), .zero)
        wake()
    }

    private func look() {
        seen = size
        guard left > 0, let window = view?.window, let now = window.layer.presentation()?.bounds.size else { return }
        let (wider, higher) = (now.width - window.bounds.width, now.height - window.bounds.height)
        if abs(wider) + abs(higher) > 0.5 { seen = CGSize(width: size.width + wider, height: size.height + higher) }
    }

    override func move(_ passed: Double) -> Bool {
        left -= passed
        look()
        if seen == size { edge = .zero }
        return seen != size
    }
}
