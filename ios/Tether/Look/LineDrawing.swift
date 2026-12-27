import SwiftUI

extension Path {
    init(_ strokes: [Hitch.Stroke]) {
        self.init()
        for stroke in strokes {
            switch stroke {
            case .move(let to): move(to: to.point)
            case .line(let to): addLine(to: to.point)
            case .curve(let one, let two, let to): addCurve(to: to.point, control1: one.point, control2: two.point)
            case .close: closeSubpath()
            }
        }
    }
}

/// The knot, ready to be drawn, for each thickness of a line there is.
@MainActor
private struct DrawnKnot {
    let pieces: [Path]
    let half: Double
    let gap: Double
    private static var known: [Double: DrawnKnot] = [:]

    static func of(_ thick: Double) -> DrawnKnot {
        if let drawn = known[thick] { return drawn }
        let hitch = Hitch(post: thick, line: thick)
        let drawn = DrawnKnot(pieces: hitch.pieces.map { Path($0) }, half: hitch.half, gap: hitch.gap)
        known[thick] = drawn
        return drawn
    }
}

@MainActor
extension Line {
    /// The pieces of the line, and the knots round what they're tied to, on that ground.
    func draw(_ context: GraphicsContext, ground: Color) {
        for at in links.indices { drawPiece(context, at) }
        let knot = DrawnKnot.of(thick)
        for at in links.indices {
            for who in [at, at + 1] { drawKnot(context, link: at, who: who, knot, ground) }
        }
    }

    /// The ring round somebody, or the frame of a moving picture, and a shine while they talk.
    func drawRing(_ context: GraphicsContext, _ id: String, _ hue: Hue, shine: Double) {
        guard let place = place(id) else { return }
        let half = Spot(place.width, place.height) / 2 * place.scale
        /// That far outside its edge.
        func edge(_ out: Double) -> Path {
            let area = CGRect(
                x: place.at.x - half.x - out, y: place.at.y - half.y - out, width: 2 * (half.x + out), height: 2 * (half.y + out)
            )
            return place.round ? Path(ellipseIn: area) : Path(roundedRect: area, cornerRadius: max(Self.corner(place.height) + out, 0))
        }
        let shine = place.loud * shine
        if place.loud > 0.01 {
            context.stroke(edge(shine / 2), with: .color(hue.line.opacity(0.28)), lineWidth: shine)
        }
        let thick = (place.round ? thick : min(thick, 4)) * place.scale
        guard min(half.x, half.y) * 2 > thick else { return }
        if place.away {
            let dots = StrokeStyle(lineWidth: thick * 0.8, lineCap: .round, dash: [0.1, thick * 2.2])
            context.stroke(edge(-thick / 2), with: .color(hue.line.opacity(0.6)), style: dots)
        } else {
            context.stroke(edge(-thick / 2), with: .color(hue.line), lineWidth: thick)
        }
    }

    /// How round the corners of a moving picture are, by how high it is.
    static func corner(_ high: Double) -> Double { min(high * 0.17, 16) }

    private func colour(_ at: Int, or other: Int) -> Color {
        (knots[at].who.hue ?? knots[other].who.hue)?.line ?? .ink
    }

    private func drawPiece(_ context: GraphicsContext, _ at: Int) {
        let (a, b) = (knots[at], knots[at + 1])
        // It grows towards whoever has just come.
        let there = min(max(b.end ? a.grown : b.grown + 0.1, 0), 1)
        let (from, to) = tips(at)
        var path = Path()
        path.move(to: from.point)
        let loud = max(a.loud, b.loud) > 0.02
        if loud || there < 1 {
            let count = loud ? Int(min(max((to - from).long / 3, 48), 170)) : 36
            let until = Int((Double(count) * there).rounded())
            guard until > 0 else { return }
            for spot in points(at, count: count)[1...until] { path.addLine(to: spot.point) }
        } else {
            let (one, two) = bends(at, from, to)
            path.addCurve(to: to.point, control1: one.point, control2: two.point)
        }
        let away = a.who.away || b.who.away
        let stops = [
            Gradient.Stop(color: colour(at, or: at + 1), location: 0.12),
            Gradient.Stop(color: colour(at + 1, or: at), location: 0.88),
        ]
        var context = context
        if away { context.opacity = 0.5 }
        context.stroke(
            path, with: .linearGradient(Gradient(stops: stops), startPoint: from.point, endPoint: to.point),
            style: StrokeStyle(lineWidth: thick, lineCap: .round, lineJoin: .round, dash: away ? [0.1, thick * 2.6] : [])
        )
    }

    /// Where a piece meets somebody, it's tied to the ring round them.
    private func drawKnot(_ context: GraphicsContext, link: Int, who: Int, _ drawn: DrawnKnot, _ ground: Color) {
        let knot = knots[who]
        guard !knot.end, !knot.who.away, knot.grown >= 0.75, let hue = knot.who.hue else { return }
        let (from, to) = tips(link)
        let (at, side) = link == who ? (from, knot.seat.out) : (to, knot.seat.into)
        let off = knot.seat.height == nil ? at - knot.at : side
        let angle = atan2(off.y, off.x)
        let scale = min((knot.grown - 0.75) * 4, 1)
        var context = context
        context.translateBy(x: at.x - cos(angle) * thick / 2, y: at.y - sin(angle) * thick / 2)
        context.rotate(by: .radians(angle))
        context.scaleBy(x: scale, y: scale)
        let wide = thick + 1.2
        context.fill(
            Path(CGRect(x: -wide / 2, y: -drawn.half, width: wide, height: drawn.half * 2)), with: .color(ground)
        )
        for piece in drawn.pieces {
            context.stroke(piece, with: .color(ground), lineWidth: drawn.gap * 2)
            context.fill(piece, with: .color(hue.line))
        }
    }
}

/// Lets a line move for as long as something on it does.
@MainActor
final class Motion {
    let line: Line
    /// How much everybody sways by themselves, and for how long after somebody looked at them. All the time would be
    /// nice to look at, but would keep the phone busy.
    private let sways: Double
    private let lasts: Double
    private var alone = 0.0
    private var last: Date?

    init(_ line: Line, sways: Double, lasts: Double) { (self.line, self.sways, self.lasts) = (line, sways, lasts) }

    func wake() { (alone, last) = (0, nil) }

    /// Somebody still has something to do with it.
    func stay() { alone = 0 }

    /// Goes on until then. Whether anything still moves.
    func step(to now: Date) -> Bool {
        let passed = last.map { min(max(now.timeIntervalSince($0), 0), 0.1) } ?? 1 / 60
        last = now
        alone += passed
        // The last seconds of it, less and less.
        let left = min(max((lasts - alone) / 5, 0), 1)
        // In small steps, also where the screen is slower.
        let steps = max(Int((passed / 0.02).rounded(.up)), 1)
        var busy = false
        for _ in 0..<steps { busy = line.step(passed / Double(steps), sway: sways * left * left * (3 - 2 * left)) }
        return busy
    }
}
