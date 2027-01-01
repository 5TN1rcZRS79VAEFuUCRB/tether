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
        guard come > 0 else { return }
        var context = context
        context.opacity = come
        let ways = links.map(course)
        for (link, way) in zip(links, ways) { drawPiece(context, link, way) }
        for (link, way) in zip(links, ways) {
            // A piece that grows, or goes, takes the knots at both its ends along.
            let there = min(max(link.grown * 4, 0), 1)
            drawKnot(context, link.first, way.from, way.leaves, ground, there)
            drawKnot(context, link.second, way.to, way.comes, ground, there)
        }
    }

    /// The ring round somebody, or the frame of a moving picture, in both their colours.
    func drawRing(_ context: GraphicsContext, _ knot: Knot, _ hue: Hue) {
        let pose = knot.pose.drawn
        guard min(pose.place.width, pose.place.height) > pose.ring else { return }
        context.stroke(edge(pose, -pose.ring / 2), with: colours(pose, hue), lineWidth: pose.ring)
    }

    /// A shine round them while they talk, `most` wide.
    func drawShine(_ context: GraphicsContext, _ knot: Knot, _ hue: Hue, most: Double) {
        let loud = loud(knot)
        guard loud > 0.01 else { return }
        let pose = knot.pose.drawn
        var context = context
        context.opacity = 0.28
        context.stroke(edge(pose, loud * most / 2), with: colours(pose, hue), lineWidth: loud * most)
    }

    private func colours(_ pose: Pose, _ hue: Hue) -> GraphicsContext.Shading {
        let (middle, tilt) = (Spot(pose.place.midX, pose.place.midY), Hue.tilt(Spot(pose.place.width, pose.place.height)))
        return .linearGradient(hue.both, startPoint: (middle - tilt).point, endPoint: (middle + tilt).point)
    }

    /// Round somebody, that far outside their edge.
    private func edge(_ pose: Pose, _ out: Double) -> Path {
        let area = pose.place.insetBy(dx: -out, dy: -out)
        return pose.round == 1 ? Path(ellipseIn: area) : Path(roundedRect: area, cornerRadius: max(pose.cut[0] + out, 0))
    }

    /// What a piece looks like: those colours on the way from there to there, or on dots.
    private struct Coat {
        let colours: Gradient
        let from, to: Spot
        let dots: Bool
    }

    /// Between those two. They go from the colour of the ring that it's tied to where it begins to that where it ends.
    private func coat(_ link: Link, _ a: Tied, _ b: Tied, _ from: Spot, _ to: Spot) -> Coat {
        // Where they belong, so that nothing flickers while they sway.
        let (leaves, comes) = (Hue.spot(.towards(leaves(link, home: true))), Hue.spot(.towards(comes(link, home: true))))
        let colours: Gradient = switch (a.hue, b.hue) {
        case (let one?, let other?) where one.at(leaves).apart(other.at(comes)) >= 50: Way.from(one, leaves, to: other, comes).gradient
        // Between two that are alike it'd look like a single colour: it goes through the other one of whoever it comes to.
        case (let one?, let other?): Gradient(colors: [Way.from(one, leaves, to: other, 1 - comes), Way.from(other, 1 - comes, to: other, comes)]
                .enumerated().flatMap { at, way in way.gradient.stops.dropFirst(at) }.map(\.color))
        case (let one?, nil): Gradient(colors: [one.at(leaves).color])
        case (nil, let other?): Gradient(colors: [other.at(comes).color])
        case (nil, nil): Gradient(colors: [.ink])
        }
        return Coat(colours: colours, from: from, to: to, dots: a.away || b.away)
    }

    private func drawPiece(_ context: GraphicsContext, _ link: Link, _ way: Course) {
        let (a, b, there) = (link.first, link.second, link.there)
        let part = there.until - there.from
        guard part > 0 else { return }
        var path = Path()
        let loud = max(a.loud, b.loud) > 0.02
        if loud || part < 1 {
            let count = loud ? Int(min(max((way.to - way.from).long * part / 3, 48), 170)) : 36
            path.addLines((0...count).map { point(link, way, there.from + part * Double($0) / Double(count)).point })
        } else {
            path.move(to: way.from.point)
            path.addCurve(to: way.to.point, control1: way.one.point, control2: way.two.point)
        }
        func draw(_ coat: Coat, _ seen: Double) {
            var context = context
            context.opacity *= seen * (coat.dots ? 0.5 : 1)
            context.stroke(
                path, with: .linearGradient(coat.colours, startPoint: coat.from.point, endPoint: coat.to.point),
                style: StrokeStyle(lineWidth: thick, lineCap: .round, lineJoin: .round, dash: coat.dots ? [0.1, thick * 2.6] : [])
            )
        }
        // One look over the other, as far as it has come.
        var coats: [(Coat, seen: Double)] = []
        let turned = min(a.turned, b.turned)
        if turned < 1 { coats.append((coat(link, a.was ?? a.who, b.was ?? b.who, way.from, way.to), 1)) }
        coats.append((coat(link, a.who, b.who, way.from, way.to), coats.isEmpty ? 1 : turned))
        if let (rope, begin, end) = self.part(link) {
            let all = (way.to - way.from) / max(end - begin, 0.01)
            let begins = way.from - all * begin
            coats.append((coat(rope, rope.first.who, rope.second.who, begins, begins + all), 1 - min(a.grown, b.grown)))
        }
        for (at, (coat, seen)) in coats.enumerated() {
            // Dots don't cover what's under them.
            let over = at + 1 < coats.count && coats[at + 1].0.dots ? coats[at + 1].seen : 0
            draw(coat, seen * (1 - over))
        }
    }

    /// Where a piece meets somebody, it's tied to the ring round them.
    private func drawKnot(_ context: GraphicsContext, _ knot: Knot, _ at: Spot, _ degrees: Double, _ ground: Color, _ there: Double) {
        guard !knot.end, knot.here > 0, knot.grown >= 0.75, there > 0, let hue = knot.who.hue else { return }
        let way = Spot.towards(degrees)
        var context = context
        context.opacity *= knot.here
        Cord.of(thick).tie(
            context, at: at - way * (thick / 2), angle: degrees * .pi / 180, colour: hue.at(Hue.spot(way)).color, ground: ground,
            grown: min((knot.grown - 0.75) * 4, 1) * there
        )
    }
}

/// Lets a line move for as long as something on it does.
@MainActor
final class Motion: Moves {
    let line: Line
    /// How much everybody sways by themselves, and for how long after somebody looked at them. All the time would be
    /// nice to look at, but would keep the phone busy.
    private let sways: Double
    private let lasts: Double
    private var alone = 0.0

    init(_ line: Line, sways: Double, lasts: Double) { (self.line, self.sways, self.lasts) = (line, sways, lasts) }

    override func wake(still: Bool = false) {
        alone = 0
        super.wake(still: still)
    }

    override func heard() { alone = 0 }

    override func move(_ passed: Double) -> Bool {
        alone += passed
        // The last seconds of it, less and less.
        let left = min(max((lasts - alone) / 5, 0), 1)
        return line.step(passed, sway: sways * left * left * (3 - 2 * left))
    }
}

/// Moves something on with each picture there is, for as long as it has to move, and may.
struct Clock: View {
    let moves: [Moves]
    var waits = false

    var body: some View {
        TimelineView(.animation(minimumInterval: 1 / 60, paused: waits || !moves.contains(where: \.awake))) { time in
            Color.clear.onChange(of: time.date, initial: true) { _, now in
                // Not in the moment in which the system begins to turn the display: it would move the videos that far twice.
                if UIView.inheritedAnimationDuration == 0 { for one in moves { one.step(to: now) } }
            }
        }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}
