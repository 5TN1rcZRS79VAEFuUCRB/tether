import Foundation

/// The line through a chat: from whoever it's with, through everybody who wrote something, down to you. What's said
/// stands beside it. Each row of the list draws its own piece, so only what's on the screen is ever drawn.
enum Strand {
    /// How far from the left it is: the middle of the pictures on it.
    static let x = 28.0
    static let thick = 2.6
    /// From where on there are words.
    static let words = 56.0
    /// The line, and whatever is on it, is left of that.
    static let beside = 46.0
    /// How large the pictures are of those who wrote something, and the signs of what happened.
    static let face = 36.0
    static let sign = 30.0
    /// How far the middle of those is under the upper edge of their row, and that of a new day's mark.
    static let faceAt = 37.0
    static let signAt = 30.0
    static let dayAt = 28.0
    /// How much room there is under the newest message.
    static let end = 26.0
    /// How far it's aside, beside a few messages in a row from the same person.
    static let aside = 5.0

    /// The piece from what a row has on the line, `from` under its upper edge, to what's next, which may be under
    /// its lower one. It's seen from `start` on: before that it's behind a picture.
    static func piece(_ tie: Tie, from: Double, start: Double, high: Double) -> Curve {
        Bend(tie).piece(from: from, start: start, high: high)
    }

    /// For so much of a piece, at either end, its colour stays as it is.
    static let even = 0.15

    /// So far under that row's upper edge: how far aside the line is, and how much of its colour is that of what's next
    /// already, from 0 to 1.
    static func at(_ y: Double, _ tie: Tie, from: Double, high: Double) -> (aside: Double, turned: Double) {
        let part = (y - from) / (high + tie.below - from)
        return (
            piece(tie, from: from, start: y, high: high).a.x - x,
            tie.last ? min(max((part - even) / (1 - 2 * even), 0), 1) : 0
        )
    }
}

/// How a row's piece of the line bends. As numbers, so that it can go over into another little by little.
struct Bend: AdditiveArithmetic {
    /// How far aside its four points are, how much more the two between are if it's long, how far those are from the ends
    /// (as parts of how long it is), and how far under its row it ends.
    private(set) var parts: SIMD16<Double>

    static let zero = Bend(parts: .zero)

    init(parts: SIMD16<Double>) { self.parts = parts }

    private init(_ aside: (Double, Double, Double, Double), long: (Double, Double) = (0, 0), ends: (Double, Double), below: Double) {
        parts = .zero
        (parts[0], parts[1], parts[2], parts[3]) = aside
        (parts[4], parts[5]) = long
        (parts[6], parts[7]) = ends
        parts[8] = below
    }

    init(_ tie: Tie) {
        let side = tie.right ? 1.0 : -1.0
        let away = side * Strand.aside
        switch (tie.first, tie.last) {
        case (true, true):
            // At the lower end it's upright: from there it goes straight on to you.
            self.init((0, 0, 0, 0), long: (tie.ends ? side * 1.5 : side, tie.ends ? 0 : side), ends: (0.3, 0.3), below: tie.below)
        // Out beside the first message, straight on beside those between, and back beside the last.
        case (true, false): self.init((0, away * 0.8, away, away), ends: (0.35, 0.4), below: tie.below)
        case (false, false): self.init((away, away, away, away), ends: (1.0 / 3, 1.0 / 3), below: tie.below)
        case (false, true): self.init((away, away, tie.ends ? 0 : away * 0.8, 0), ends: (0.4, 0.35), below: tie.below)
        }
    }

    /// Not bent yet, but as long.
    var straight: Bend {
        var straight = self
        for number in 0..<6 { straight.parts[number] = 0 }
        return straight
    }

    func piece(from: Double, start: Double, high: Double) -> Curve {
        let to = high + parts[8]
        let long = to - from
        let more = min(long * 0.055, 6.5) * 1.33
        func spot(_ aside: Double, _ y: Double) -> Spot { Spot(Strand.x + aside, y) }
        return Curve(
            a: spot(parts[0], from), b: spot(parts[1] + parts[4] * more, from + long * parts[6]),
            c: spot(parts[2] + parts[5] * more, to - long * parts[7]), d: spot(parts[3], to)
        ).under(start)
    }

    static func + (one: Bend, other: Bend) -> Bend { Bend(parts: one.parts + other.parts) }

    static func - (one: Bend, other: Bend) -> Bend { Bend(parts: one.parts - other.parts) }
}

/// How the line goes on from one row of a chat to the next.
struct Tie: Equatable {
    /// Of a few messages in a row from the same person, this one is the first, and the last.
    var first = true
    var last = true
    /// Which way it bends.
    var right = true
    /// How far what's next is under this row, and whose it is.
    var below = 0.0
    var next = Whose.you
    /// Nothing is: this is the newest message, and the line goes on to where you write.
    var ends = false

    enum Whose: Equatable {
        case you
        case somebody(String)
    }
}

/// A curve downwards.
struct Curve: Equatable {
    var a, b, c, d: Spot

    func at(_ part: Double) -> Spot {
        let rest = 1 - part
        let (first, second) = (a * (rest * rest * rest), b * (3 * rest * rest * part))
        return first + second + c * (3 * rest * part * part) + d * (part * part * part)
    }

    /// Only what's under that height.
    func under(_ y: Double) -> Curve {
        guard y > a.y else { return self }
        var (above, part) = (0.0, 1.0)
        for _ in 0..<24 {
            let middle = (above + part) / 2
            if at(middle).y < y { above = middle } else { part = middle }
        }
        func between(_ one: Spot, _ other: Spot) -> Spot { one + (other - one) * part }
        let (ab, bc, cd) = (between(a, b), between(b, c), between(c, d))
        let (abc, bcd) = (between(ab, bc), between(bc, cd))
        return Curve(a: between(abc, bcd), b: bcd, c: cd, d: d)
    }
}
