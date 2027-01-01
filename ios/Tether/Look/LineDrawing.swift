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

/// What a line this thick is tied with round something that's as wide: a knot, ready to be drawn.
@MainActor
struct Cord {
    let thick: Double
    private let pieces: [Path]
    private let half: Double
    private let gap: Double
    private static var known: [Double: Cord] = [:]

    static func of(_ thick: Double) -> Cord {
        if let drawn = known[thick] { return drawn }
        let hitch = Hitch(post: thick, line: thick)
        let drawn = Cord(thick: thick, pieces: hitch.pieces.map { Path($0) }, half: hitch.half, gap: hitch.gap)
        known[thick] = drawn
        return drawn
    }

    /// The knot, there on that ground. The line leaves it that way: at 0 to the right, round something that stands upright.
    func tie(_ context: GraphicsContext, at: Spot, angle: Double, colour: Color, ground: Color, grown: Double = 1) {
        var context = context
        context.translateBy(x: at.x, y: at.y)
        context.rotate(by: .radians(angle))
        context.scaleBy(x: grown, y: grown)
        let wide = thick + 1.2
        context.fill(Path(CGRect(x: -wide / 2, y: -half, width: wide, height: half * 2)), with: .color(ground))
        for piece in pieces {
            context.stroke(piece, with: .color(ground), lineWidth: gap * 2)
            context.fill(piece, with: .color(colour))
        }
    }
}

@MainActor
extension Line {
    /// The pieces of the line, and the knots round what they're tied to, on that ground.
    func draw(_ context: GraphicsContext, ground: Color) {
        for at in links.indices { drawPiece(context, at) }
        for at in links.indices {
            for who in [at, at + 1] { drawKnot(context, link: at, who: who, ground) }
        }
    }

    /// The ring round somebody, or the frame of a moving picture, in both their colours, and a shine while they talk.
    func drawRing(_ context: GraphicsContext, _ id: String, _ hue: Hue, shine: Double) {
        guard let place = place(id) else { return }
        let half = Spot(place.width, place.height) / 2 * place.scale
        let tilt = Hue.tilt(Spot(place.width, place.height))
        let colours = GraphicsContext.Shading.linearGradient(
            hue.both, startPoint: (place.at - tilt).point, endPoint: (place.at + tilt).point
        )
        /// That far outside its edge.
        func edge(_ out: Double) -> Path {
            let area = CGRect(
                x: place.at.x - half.x - out, y: place.at.y - half.y - out, width: 2 * (half.x + out), height: 2 * (half.y + out)
            )
            return place.round ? Path(ellipseIn: area) : Path(roundedRect: area, cornerRadius: max(Self.corner(place.height) + out, 0))
        }
        let shine = place.loud * shine
        var faint = context
        if place.loud > 0.01 {
            faint.opacity = context.opacity * 0.28
            faint.stroke(edge(shine / 2), with: colours, lineWidth: shine)
        }
        let thick = (place.round ? thick : min(thick, 4)) * place.scale
        guard min(half.x, half.y) * 2 > thick else { return }
        if place.away {
            let dots = StrokeStyle(lineWidth: thick * 0.8, lineCap: .round, dash: [0.1, thick * 2.2])
            faint.opacity = context.opacity * 0.6
            faint.stroke(edge(-thick / 2), with: colours, style: dots)
        } else {
            context.stroke(edge(-thick / 2), with: colours, lineWidth: thick)
        }
    }

    /// How round the corners of a moving picture are, by how high it is.
    static func corner(_ high: Double) -> Double { min(high * 0.17, 16) }

    /// From the colour of the ring that a piece is tied to where it begins to that where it ends.
    private func colours(_ at: Int) -> Gradient {
        let (a, b) = (knots[at], knots[at + 1])
        // Where they belong, so that nothing flickers while they sway.
        let (from, to) = tips(at, home: true)
        let (leaves, comes) = (Hue.spot(from - a.seat.at), Hue.spot(to - b.seat.at))
        switch (a.who.hue, b.who.hue) {
        case (let one?, let other?):
            // Between two that are alike it'd look like a single colour: it goes through the other one of whoever it comes to.
            guard one.at(leaves).apart(other.at(comes)) < 50 else { return Way.from(one, leaves, to: other, comes).gradient }
            let (there, on) = (Way.from(one, leaves, to: other, 1 - comes), Way.from(other, 1 - comes, to: other, comes))
            return Gradient(colors: (there.gradient.stops + on.gradient.stops.dropFirst()).map(\.color))
        case (let one?, nil): return Gradient(colors: [one.at(leaves).color])
        case (nil, let other?): return Gradient(colors: [other.at(comes).color])
        case (nil, nil): return Gradient(colors: [.ink])
        }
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
        var context = context
        if away { context.opacity = 0.5 }
        context.stroke(
            path, with: .linearGradient(colours(at), startPoint: from.point, endPoint: to.point),
            style: StrokeStyle(lineWidth: thick, lineCap: .round, lineJoin: .round, dash: away ? [0.1, thick * 2.6] : [])
        )
    }

    /// Where a piece meets somebody, it's tied to the ring round them.
    private func drawKnot(_ context: GraphicsContext, link: Int, who: Int, _ ground: Color) {
        let knot = knots[who]
        guard !knot.end, !knot.who.away, knot.grown >= 0.75, let hue = knot.who.hue else { return }
        let (from, to) = tips(link)
        let (at, side) = link == who ? (from, knot.seat.out) : (to, knot.seat.into)
        let off = knot.seat.height == nil ? at - knot.at : side
        let angle = atan2(off.y, off.x)
        Cord.of(thick).tie(
            context, at: at - Spot(cos(angle), sin(angle)) * (thick / 2), angle: angle, colour: hue.at(Hue.spot(off)).color, ground: ground,
            grown: min((knot.grown - 0.75) * 4, 1)
        )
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
