import Foundation

/// One thing by itself on a call's page, the shared screen: it goes to where it belongs from where it was shown until now,
/// and a finger can take it along. People are on a line or on a stage instead. (Android's one is look/Solo.kt.)
@MainActor
final class Solo: Moves {
    private var springs = Springs()
    /// It's somewhere already.
    private var placed = false
    /// From 0, when it has just come, to 1.
    private var there = 0.0
    /// What's beside it waits until it's nearly where it belongs.
    private var rest = Later()
    /// A finger has it, and has pulled it that far.
    private(set) var held = false
    private(set) var pulled = Spot.zero
    private var calm = false

    /// Where it is, and what it looks like there; and where it belongs.
    var pose: Pose {
        var pose = springs.now
        pose.there = there
        return pose
    }

    var home: Pose { springs.home }

    /// It was to be seen until now.
    var seen: Pose? { placed ? pose : nil }

    /// It's where it belongs.
    var rests: Bool { !held && springs.rests }

    /// How far the middle of its lower edge is from that of this place. What's under it there goes along.
    func below(_ place: CGRect) -> Spot { Spot(springs.place.midX - place.midX, springs.place.maxY - place.maxY) }

    /// How much there's to see of what's beside it.
    var beside: Double { rest.come }

    /// It's shown here from now on, and goes on from where it was, if it was to be seen.
    func comes(from pose: Pose?) {
        (held, pulled, placed) = (false, .zero, pose != nil)
        if let pose {
            springs.begins(pose)
            there = pose.there
        }
        waits()
    }

    /// What's beside it comes after it.
    func waits() { rest.again() }

    /// Places are counted from somewhere else now.
    func shift(_ way: Spot) { springs.shift(way) }

    /// That's where it's to be seen now.
    func lies(_ place: CGRect) { springs.lies(place) }

    /// It goes there, with corners that are so round. It's there `atOnce`, or gets there, unless nothing is to move at all.
    func belongs(_ place: CGRect, corner: Double, still: Bool, atOnce: Bool = false) {
        calm = still
        springs.home = Pose(place: place, corners: SIMD4(repeating: corner))
        let first = still || atOnce
        if first || !placed { springs.settle() }
        if first { (there, held, pulled) = (1, false, .zero) } else if !placed { there = 0 }
        if first { rest.atOnce() }
        placed = true
        wake(still: still)
    }

    /// A finger takes it along. It gets a little smaller further down.
    func pull(_ by: Spot) {
        func small() -> Double { 1 - min(max(pulled.y, 0) / 1000, 0.3) }
        let before = small()
        (held, pulled) = (true, pulled + by)
        let (place, part) = (springs.place, small() / before)
        springs.lies(place.offsetBy(dx: by.x, dy: by.y).insetBy(dx: place.width * (1 - part) / 2, dy: place.height * (1 - part) / 2))
        wake(still: calm)
    }

    /// It goes back, or on to somewhere else, at the finger's speed.
    func letGo(_ speed: Spot) {
        (held, pulled) = (false, .zero)
        if calm { springs.settle() } else { springs.push(speed) }
        wake(still: calm)
    }

    override func move(_ passed: Double) -> Bool {
        let comes = rest.step(passed)
        there = min(there + passed * 4, 1)
        let moves = !held && springs.step(passed)
        return moves || comes || there < 1
    }
}
