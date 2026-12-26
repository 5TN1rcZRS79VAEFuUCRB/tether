import Foundation

/// The knot from the icon, a clove hitch, as it's tied round whatever the line meets: at 0 0, where the line comes
/// from the right and what it's tied round stands upright. (design/icons has the same in the icon.)
struct Hitch {
    enum Stroke: Equatable {
        case move(Spot)
        case line(Spot)
        case curve(Spot, Spot, Spot)
        case close
    }

    /// In the order they're drawn in, each over the ones before.
    let pieces: [[Stroke]]
    /// How much of what it's tied round it hides, up and down.
    let half: Double
    /// How wide the gaps are between the pieces.
    let gap: Double

    /// Tied round something `post` wide with a line that's `line` wide.
    init(post: Double, line: Double) {
        gap = line * 0.3
        // How slanted the piece on top is, how round its bends and the ends are.
        let (slant, bend, corner) = (line * 0.46, line * 0.62, line * 0.3)
        let half = line / 2
        let (turn, beside) = (line + gap, half + gap)
        let long = hypot(slant, turn)
        let (sine, cosine) = (slant / long, turn / long)
        let round = bend + beside
        let out = post / 2 + line * 0.55
        let straight = bend / tan(acos(-sine) / 2)
        let middle = Spot(slant + straight, -turn + bend)
        // Round something thin there's less room for the corners next to the bends.
        let inner = min(corner, max(out - middle.x, 0))
        // Where the gap beside the upper bend becomes straight.
        let from = middle - Spot(cosine, sine) * round
        func cut(_ y: Double) -> Double {
            y >= from.y
                ? -slant / turn * y - beside * hypot(1, slant / turn)
                : middle.x - (round * round - (y - middle.y) * (y - middle.y)).squareRoot()
        }
        // A turn that comes from the left and ends at the piece on top; or the same upside down, on the other side.
        func side(_ sign: Double) -> [Stroke] {
            let (top, bottom, left) = (-turn - half, -turn + half, -out)
            var pen = Pen(at: Spot(left + corner, top) * sign)
            pen.line(Spot(cut(top), top) * sign)
            let end = Spot(cut(bottom), bottom) * sign
            if top < from.y, bottom > from.y {
                pen.arc(from * sign, round, turns: false)
                pen.line(end)
            } else if top < from.y {
                pen.arc(end, round, turns: false)
            } else {
                pen.line(end)
            }
            pen.line(Spot(left + corner, bottom) * sign)
            pen.arc(Spot(left, bottom - corner) * sign, corner, turns: true)
            pen.line(Spot(left, top + corner) * sign)
            pen.arc(Spot(left + corner, top) * sign, corner, turns: true)
            return pen.closed
        }
        func off(_ spot: Spot, _ by: Double) -> Spot { spot + Spot(cosine, sine) * by }
        let upper = Spot(slant - sine * straight, -turn + cosine * straight)
        let lower = -upper
        let (a, z) = (-half, half)
        var over = Pen(at: Spot(out - corner, -turn + a))
        over.line(Spot(middle.x, -turn + a))
        over.arc(off(upper, a), bend - a, turns: false)
        over.line(off(lower, a))
        over.arc(Spot(-middle.x, turn + a), bend + a, turns: true)
        over.line(Spot(-out + inner, turn + a))
        over.arc(Spot(-out, turn + a + inner), inner, turns: false)
        over.line(Spot(-out, turn + z - corner))
        over.arc(Spot(-out + corner, turn + z), corner, turns: false)
        over.line(Spot(-middle.x, turn + z))
        over.arc(off(lower, z), bend + z, turns: false)
        over.line(off(upper, z))
        over.arc(Spot(middle.x, -turn + z), bend - z, turns: true)
        over.line(Spot(out - inner, -turn + z))
        over.arc(Spot(out, -turn + z - inner), inner, turns: false)
        over.line(Spot(out, -turn + a + corner))
        over.arc(Spot(out - corner, -turn + a), corner, turns: false)
        pieces = [side(-1), side(1), over.closed]
        self.half = 1.5 * line + 2 * gap
    }
}

/// Draws straight lines and parts of circles, the shorter way round.
private struct Pen {
    private var strokes: [Hitch.Stroke]
    private var at: Spot

    init(at: Spot) { (self.at, strokes) = (at, [.move(at)]) }

    var closed: [Hitch.Stroke] { strokes + [.close] }

    mutating func line(_ to: Spot) {
        strokes.append(.line(to))
        at = to
    }

    /// `turns` the way a clock does.
    mutating func arc(_ to: Spot, _ radius: Double, turns: Bool) {
        let way = to - at
        let half = way.long / 2
        guard half > 1e-9 else { return }
        let radius = max(radius, half)
        let up = (radius * radius - half * half).squareRoot() / (2 * half) * (turns ? 1 : -1)
        let middle = (at + to) / 2 + Spot(-way.y, way.x) * up
        let start = atan2(at.y - middle.y, at.x - middle.x)
        var angle = atan2(to.y - middle.y, to.x - middle.x) - start
        if turns, angle < 0 { angle += 2 * .pi }
        if !turns, angle > 0 { angle -= 2 * .pi }
        let count = max(1, Int((abs(angle) / (.pi / 2) - 1e-6).rounded(.up)))
        let step = angle / Double(count)
        let reach = 4 / 3 * tan(step / 4) * radius
        for part in 0..<count {
            let (a, b) = (start + step * Double(part), start + step * Double(part + 1))
            let (p, q) = (middle + Spot(cos(a), sin(a)) * radius, middle + Spot(cos(b), sin(b)) * radius)
            strokes.append(.curve(p + Spot(-sin(a), cos(a)) * reach, q - Spot(-sin(b), cos(b)) * reach, q))
        }
        at = to
    }
}
