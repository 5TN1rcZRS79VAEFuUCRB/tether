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
        let to = high + tie.below
        let long = to - from
        let side = tie.right ? 1.0 : -1.0
        let away = side * aside
        func spot(_ aside: Double, _ y: Double) -> Spot { Spot(x + aside, y) }
        let whole: Curve
        switch (tie.first, tie.last) {
        case (true, true):
            let bend = side * min(long * 0.055, 6.5) * 1.33
            // At the lower end it's upright: from there it goes straight on to you.
            whole = Curve(
                a: spot(0, from), b: spot(tie.ends ? bend * 1.5 : bend, from + long * 0.3),
                c: spot(tie.ends ? 0 : bend, to - long * 0.3), d: spot(0, to)
            )
        // Out beside the first message, straight on beside those between, and back beside the last.
        case (true, false):
            whole = Curve(a: spot(0, from), b: spot(away * 0.8, from + long * 0.35), c: spot(away, to - long * 0.4), d: spot(away, to))
        case (false, false):
            whole = Curve(a: spot(away, from), b: spot(away, from + long / 3), c: spot(away, to - long / 3), d: spot(away, to))
        case (false, true):
            whole = Curve(
                a: spot(away, from), b: spot(away, from + long * 0.4),
                c: spot(tie.ends ? 0 : away * 0.8, to - long * 0.35), d: spot(0, to)
            )
        }
        return whole.under(start)
    }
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
