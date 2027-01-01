import SwiftUI
import UIKit

extension Path {
    init(_ curve: Curve) {
        self.init()
        move(to: curve.a.point)
        addCurve(to: curve.d.point, control1: curve.b.point, control2: curve.c.point)
    }
}

/// The colours a piece of the line goes through, and how far along it each of them is, as a `Reach` counts that.
struct Turns: Equatable {
    private let all: [Turn]

    private struct Turn: Equatable {
        let at: Double
        let tone: Tone
    }

    /// Some colours in a row, and how long they take.
    private struct Leg {
        var tones: [Tone]
        var long = 1.0

        init(_ hue: Hue, back: Bool = false) { tones = [0, 0.5, 1].map { hue.at(back ? 1 - $0 : $0) } }

        /// Between two that are alike there's little to see, so it's short.
        init(from: Hue, _ leaves: Double, to: Hue, _ comes: Double) {
            tones = Way.from(from, leaves, to: to, comes).tones
            long = min(from.at(leaves).apart(to.at(comes)) / 46, 1)
        }

        var back: Leg {
            var back = self
            back.tones.reverse()
            return back
        }
    }

    /// Beside what somebody says, from one of their colours to the other, and there and back if they go on. Then through both
    /// of whoever is next, or to your second one if that's you, where you write.
    static func beside(_ tie: Tie, _ hue: Hue, _ next: Hue) -> Turns {
        let own = Leg(hue, back: tie.back)
        let behind = tie.first ? hue : nil
        guard tie.last else { return through(behind, [own], nil) }
        let on = Leg(from: hue, tie.back ? 0 : 1, to: next, tie.ends ? 1 : 0)
        return tie.ends ? through(behind, [own, on], nil) : through(behind, [own, on, Leg(next)], next)
    }

    /// From a day's mark, or a sign of somebody's, to what's next of theirs: from another one's colours to both of theirs, or
    /// back.
    static func between(_ other: Hue, _ hue: Hue, back: Bool = false) -> Turns {
        let legs = [Leg(other), Leg(from: other, 1, to: hue, 0), Leg(hue)]
        return through(hue, back ? legs.reversed().map(\.back) : legs, hue)
    }

    /// One after the other. What's on the line at either end is somebody's: behind that it's between both of their colours.
    private static func through(_ behind: Hue?, _ legs: [Leg], _ beneath: Hue?) -> Turns {
        var all = [Turn]()
        if let behind { all.append(Turn(at: -1, tone: behind.at(0.5))) }
        let long = legs.map(\.long).reduce(0, +)
        var gone = 0.0
        for leg in legs {
            for (at, tone) in leg.tones.enumerated() {
                all.append(Turn(at: (gone + leg.long * Double(at) / Double(leg.tones.count - 1)) / long, tone: tone))
            }
            gone += leg.long
        }
        if let beneath { all.append(Turn(at: 2, tone: beneath.at(0.5))) }
        return Turns(all: all)
    }

    /// All the way along there.
    func gradient(_ reach: Reach) -> Gradient {
        Gradient(stops: all.map { Gradient.Stop(color: $0.tone.color, location: reach.part($0.at)) })
    }

    /// To and fro above a chat's first message, down to what that has on the line.
    var above: LinearGradient {
        let (once, times) = (all.filter { 0...1 ~= $0.at }, Int((Strand.beyond / Strand.above).rounded()))
        let stops = (0..<times).flatMap { time in
            let back = (times - time).isMultiple(of: 2)
            return (back ? once.reversed() : once).map {
                Gradient.Stop(color: $0.tone.color, location: (Double(time) + (back ? 1 - $0.at : $0.at)) / Double(times))
            }
        }
        return LinearGradient(stops: stops, startPoint: .top, endPoint: .bottom)
    }

    /// That far along.
    func at(_ along: Double) -> CGColor {
        let after = all.firstIndex { $0.at >= along } ?? all.count
        guard after > 0, after < all.count else { return (after == 0 ? all.first : all.last)?.tone.cg ?? CGColor(gray: 0, alpha: 0) }
        let (one, other) = (all[after - 1], all[after])
        let turned = (along - one.at) / (other.at - one.at)
        let (from, to) = (one.tone.parts, other.tone.parts)
        func between(_ from: Double, _ to: Double) -> Double { from + (to - from) * turned }
        return CGColor(srgbRed: between(from.red, to.red), green: between(from.green, to.green), blue: between(from.blue, to.blue), alpha: 1)
    }
}

/// A row's piece of the line through the chat.
struct StrandPiece: View {
    let tie: Tie
    let turns: Turns
    /// The middle of what the row has on the line, and half of how high that is.
    var from = 0.0
    var half = 0.0
    /// It has only just come. It's still straight then, as the line is along which it comes up.
    var fresh = false
    @State private var bent = false
    @Environment(\.strung) private var strung

    var body: some View {
        let bend = Bend(tie)
        let style = StrokeStyle(lineWidth: Strand.thick, lineCap: .round)
        // This knows at once how high the row is going to be.
        GeometryReader { geometry in
            let high = geometry.size.height
            let reach = Strand.reach(tie, from: from, half: half, high: high)
            let line = StrandCurve(bend: fresh && !bent ? bend.straight : bend, from: from, start: half > 0 ? from + half + 1 : from, high: high)
            line.stroke(
                LinearGradient(gradient: turns.gradient(reach), startPoint: .top, endPoint: .bottom)
                    .in(CGRect(x: 0, y: reach.from, width: Strand.words, height: reach.to - reach.from)),
                style: style
            )
            // From the newest message it goes straight on to you, whatever comes, goes or moves in between.
            if tie.ends { StrandBeyond(Color(cgColor: turns.at(1))).offset(y: high + tie.below).transition(.identity) }
        }
        .opacity(strung ? 1 : 0)
        // As the one over it does, which it goes on from.
        .onAppear { if fresh { withAnimation(Pace.along.animation) { bent = true } } }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}

extension Bend: VectorArithmetic {
    mutating func scale(by times: Double) { self = Bend(parts: parts * times) }

    var magnitudeSquared: Double { (parts * parts).sum() }
}

/// A shape, as those know how high they are while that changes: the line stays whole while its row gets lower.
struct StrandCurve: Shape {
    var bend: Bend
    let from: Double
    let start: Double
    /// How high the row is going to be.
    let high: Double

    var animatableData: Bend {
        get { bend }
        set { bend = newValue }
    }

    /// While the row gets higher, what's under it is a little ahead: UIKit moves that, which sets out sooner. So the line goes
    /// on until there, beneath the one that goes on from it.
    func path(in rect: CGRect) -> Path {
        let piece = bend.piece(from: from, start: start, high: rect.height)
        var path = Path(piece)
        // Not far, as that one bends away soon.
        let ahead = min(high - rect.height, 12)
        if ahead > 0 { path.addLine(to: CGPoint(x: piece.d.x, y: piece.d.y + ahead)) }
        return path
    }
}

/// The line goes straight on, far beyond where a list ends: above its first message, and below its newest one.
struct StrandBeyond<Style: ShapeStyle>: View {
    private let style: Style
    @Environment(\.strung) private var strung

    /// That's what it's like there.
    init(_ style: Style) { self.style = style }

    var body: some View {
        Rectangle().fill(style)
            .frame(width: Strand.thick, height: Strand.beyond)
            .padding(.leading, Strand.x - Strand.thick / 2)
            .opacity(strung ? 1 : 0)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }
}

/// What the line is like at some height.
struct LineAt: Equatable {
    var aside = 0.0
    let colour: CGColor
}

extension LineAt {
    /// So far under the upper edge of something this high, as `StrandPiece` draws it there.
    init(_ y: Double, tie: Tie, turns: Turns, from: Double, half: Double, high: Double) {
        aside = Strand.aside(y, tie, from: from, high: high)
        colour = turns.at(Strand.reach(tie, from: from, half: half, high: high).along(y))
    }
}

/// Your line beside where you write, down to your picture. It goes on from the chat's wherever that's cut off. While that's
/// scrolled this is another one at every picture, so the list tells it by itself, and nothing else has to be looked at anew.
struct StrandEnd: UIViewRepresentable {
    let place: ListPlace
    let mine: Hue
    /// Half of how high your picture is: it ends in the middle of that.
    let half: Double

    func makeUIView(context: Context) -> StrandEndView { StrandEndView(mine, half: half) }

    func updateUIView(_ line: StrandEndView, context: Context) {
        line.mine = mine
        place.take(line)
    }
}

final class StrandEndView: UIView {
    var mine: Hue { didSet { if mine != oldValue { draw() } } }
    private let half: Double
    private(set) var from: LineAt?
    private let line = CAShapeLayer()

    override class var layerClass: AnyClass { CAGradientLayer.self }
    private var colours: CAGradientLayer? { layer as? CAGradientLayer }

    init(_ mine: Hue, half: Double) {
        (self.mine, self.half) = (mine, half)
        super.init(frame: .zero)
        isUserInteractionEnabled = false
        line.fillColor = nil
        line.strokeColor = CGColor(gray: 0, alpha: 1)
        line.lineWidth = Strand.thick
        layer.mask = line
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not from a file") }

    override func layoutSubviews() {
        super.layoutSubviews()
        draw()
    }

    private func draw() {
        let (x, end) = (Strand.x + (from?.aside ?? 0), bounds.height)
        let path = CGMutablePath()
        path.move(to: CGPoint(x: x, y: 0))
        path.addCurve(to: CGPoint(x: Strand.x, y: end), control1: CGPoint(x: x, y: end / 2), control2: CGPoint(x: Strand.x, y: end / 2))
        line.path = path
        // To your second colour, the sooner the more alike they are, and on to the first, which it has where your picture begins.
        let (first, second) = (mine.first.cg, mine.second.cg)
        let above = from?.colour ?? second
        let seen = max(end - half, 1) / max(end, 1)
        colours?.colors = [above, second, first]
        colours?.locations = [0, 0.45 * min(above.off(second) / 0.3, 1) * seen, seen].map { NSNumber(value: $0) }
    }

    /// That's what the chat's is like where it's cut off.
    func goOn(from: LineAt?, eased: Bool) {
        guard from != self.from else { return }
        let before = [(line, "path"), (layer, "colors"), (layer, "locations")].map { ($0, $1, ($0.presentation() ?? $0).value(forKey: $1)) }
        self.from = from
        draw()
        for (layer, key, was) in before {
            layer.removeAnimation(forKey: key)
            guard eased, window != nil else { continue }
            let way = CABasicAnimation(keyPath: key)
            way.fromValue = was
            way.duration = 0.25
            way.timingFunction = CAMediaTimingFunction(name: .easeOut)
            layer.add(way, forKey: key)
        }
    }
}

extension CGColor {
    /// How much they differ.
    fileprivate func off(_ other: CGColor) -> Double {
        zip(components ?? [], other.components ?? []).map { Double(abs($0 - $1)) }.reduce(0, +)
    }
}

/// The line where there's going to be a picture on it: it comes in the second colour, and leaves in the first.
struct StrandBehind: View {
    let hue: Hue
    @Environment(\.strung) private var strung

    var body: some View {
        Rectangle().fill(LinearGradient(gradient: hue.both, startPoint: .bottom, endPoint: .top))
            .frame(width: Strand.thick, height: Strand.face + 2)
            .opacity(strung ? 1 : 0)
            .accessibilityHidden(true)
    }
}

/// The line wound round itself, each time in the next of these colours: a new day.
struct Wound: View {
    let colours: [Color]
    @Environment(\.strung) private var strung

    var body: some View {
        ZStack {
            // Between the turns there's nothing.
            Rectangle().fill(.ground).frame(width: 5, height: 19)
            ForEach(colours.indices, id: \.self) { at in
                let y = 4.5 + 5.5 * Double(at)
                Path { path in
                    path.move(to: CGPoint(x: 5.6, y: y + 0.8))
                    path.addLine(to: CGPoint(x: 12.4, y: y - 0.8))
                }
                .stroke(colours[at], style: StrokeStyle(lineWidth: 4.3, lineCap: .round))
            }
        }
        .frame(width: 18, height: 20)
        .opacity(strung ? 1 : 0)
        .accessibilityHidden(true)
    }
}

/// The day over its first message, and where what you haven't read begins.
struct ChatDivider: View {
    let day: Date?
    let new: Bool
    /// Of whoever's message is under it, and of somebody else in the chat.
    let hue: Hue
    let other: Hue
    /// How the line goes on from it.
    let tie: Tie
    @Environment(\.mine) private var mine

    /// From what the line comes in to what it leaves in, but what's new is marked in your own.
    private var round: [Color] {
        if new { return [1, 0.5, 0].map { mine.at($0).color } }
        let way = Way.from(hue, 1, to: other, 0).tones
        return [0, way.count / 2, way.count - 1].map { way[$0].color }
    }

    var body: some View {
        HStack(alignment: .top, spacing: 0) {
            Wound(colours: round).frame(width: Strand.x * 2)
            Text([day?.dayName, new ? "New" : nil].compactMap { $0 }.joined(separator: " · "))
                .font(.look(13, .semibold, like: .footnote))
                .foregroundStyle(new ? mine.line : .dim)
                .frame(minHeight: 20)
            Spacer(minLength: 0)
        }
        .padding(.top, Strand.dayAt - 10)
        .overlay { StrandPiece(tie: tie, turns: .between(other, hue), from: Strand.dayAt, half: Strand.dayHalf) }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isHeader)
    }
}
