import Foundation

/// How a piece of the line runs: from one point to another, bent towards two more. And the angles at which it leaves and
/// comes, in degrees: 0 is to the right of whoever it's tied to, 90 below them. (Android's one is look/Course.kt.)
struct Course {
    let from, one, two, to: Spot
    let leaves, comes: Double

    /// One of the points along it, `part` of the way.
    func at(_ part: Double) -> Spot {
        let rest = 1 - part
        // In parts, which are quicker to compile.
        let (a, b) = (from * (rest * rest * rest), one * (3 * rest * rest * part))
        let (c, d) = (two * (3 * rest * part * part), to * (part * part * part))
        return a + b + c + d
    }

    /// Which way it goes there, and how fast.
    func way(_ part: Double) -> Spot {
        let rest = 1 - part
        let (a, b, c) = ((one - from) * (3 * rest * rest), (two - one) * (6 * rest * part), (to - two) * (3 * part * part))
        return a + b + c
    }

    /// Only what's between those two points of it.
    func part(_ begin: Double, _ end: Double) -> Course {
        let (a, b, third) = (at(begin), at(end), (end - begin) / 3)
        return Course(
            from: a, one: a + way(begin) * third, two: b - way(end) * third, to: b, leaves: begin == 0 ? leaves : way(begin).degrees,
            comes: end == 1 ? comes : way(end).degrees + 180
        )
    }

    /// How far along it there is, where it's nearest to that.
    func nearest(_ there: Spot) -> Double {
        func far(_ part: Double) -> Double { (at(part) - there).long }
        func best(_ parts: [Double]) -> Double { parts.min { far($0) < far($1) } ?? 0 }
        let steps = 24.0
        var found = best(Array(stride(from: 0, through: steps, by: 1)).map { $0 / steps })
        var step = 0.5 / steps
        for _ in 0..<8 {
            found = best([found, max(found - step, 0), min(found + step, 1)])
            step /= 2
        }
        return found
    }

    /// Where it comes out of something round and that large, going on from `inside` it towards `end`.
    func edge(_ middle: Spot, _ round: Double, from inside: Double, to end: Double) -> Double {
        var (within, out) = (inside, end)
        if (at(within) - middle).long >= round { return within }
        for _ in 0..<12 {
            let part = (within + out) / 2
            if (at(part) - middle).long < round { within = part } else { out = part }
        }
        return out
    }

    /// The same, from its end.
    var back: Course { Course(from: to, one: two, two: one, to: from, leaves: comes, comes: leaves) }

    /// This one and the next as a single one, that goes through where they meet.
    func then(_ next: Course) -> Course {
        // What `part` does, the other way round: how far they bend there says where that was.
        let (before, after) = ((to - two).long, (next.one - next.from).long)
        let part = min(max(before / max(before + after, 0.001), 0.1), 0.9)
        func all(_ off: Spot) -> Course {
            Course(
                from: from, one: from + (one - from) / part + off, two: next.to + (next.two - next.to) / (1 - part) + off, to: next.to,
                leaves: leaves, comes: next.comes
            )
        }
        return all(((to + next.from) / 2 - all(.zero).at(part)) / (3 * part * (1 - part)))
    }
}

extension SIMD2 where Scalar == Double {
    /// Which way that is.
    var degrees: Double { atan2(y, x) * 180 / .pi }

    /// One step that way.
    static func towards(_ degrees: Double) -> Self { Self(cos(degrees * .pi / 180), sin(degrees * .pi / 180)) }
}

/// The same turn, the shorter way round.
func shortest(_ degrees: Double) -> Double { degrees - 360 * (degrees / 360).rounded() }
