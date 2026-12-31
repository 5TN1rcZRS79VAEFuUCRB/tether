import SwiftUI
import UIKit

extension Path {
    init(_ curve: Curve) {
        self.init()
        move(to: curve.a.point)
        addCurve(to: curve.d.point, control1: curve.b.point, control2: curve.c.point)
    }
}

/// A row's piece of the line through the chat.
struct StrandPiece: View {
    let tie: Tie
    /// Whose it is here, and there.
    let hue: Hue
    let next: Hue
    /// The middle of what the row has on the line, and where that ends.
    var from = 0.0
    var start = 0.0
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
            let line = StrandCurve(bend: fresh && !bent ? bend.straight : bend, from: from, start: start, high: high)
            if !tie.last || next == hue {
                line.stroke(hue.line, style: style)
            } else {
                let stops = [
                    Gradient.Stop(color: hue.line, location: Strand.even), Gradient.Stop(color: next.line, location: 1 - Strand.even),
                ]
                line.stroke(
                    LinearGradient(stops: stops, startPoint: .top, endPoint: .bottom)
                        .in(CGRect(x: 0, y: from, width: Strand.words, height: high + tie.below - from)),
                    style: style
                )
            }
            // From the newest message it goes straight on to you, whatever comes, goes or moves in between.
            if tie.ends { StrandBeyond(hue: next).offset(y: high + tie.below).transition(.identity) }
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
struct StrandBeyond: View {
    /// Higher than any screen.
    static let long = 3000.0
    let hue: Hue
    @Environment(\.strung) private var strung

    var body: some View {
        Rectangle().fill(hue.line)
            .frame(width: Strand.thick, height: Self.long)
            .padding(.leading, Strand.x - Strand.thick / 2)
            .opacity(strung ? 1 : 0)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }
}

/// What the line is like at some height.
struct LineAt: Equatable {
    var aside = 0.0
    /// Whose it is, and how much of its colour is that of what's next already, from 0 to 1.
    let hue: Hue
    let next: Hue
    var turned = 0.0

    var colour: CGColor {
        let (one, other) = (hue.itself.parts, next.itself.parts)
        func between(_ one: Double, _ other: Double) -> Double { one + (other - one) * turned }
        return CGColor(
            srgbRed: between(one.red, other.red), green: between(one.green, other.green), blue: between(one.blue, other.blue), alpha: 1
        )
    }
}

/// Your line beside where you write, down to your picture. It goes on from the chat's wherever that's cut off. While that's
/// scrolled this is another one at every picture, so the list tells it by itself, and nothing else has to be looked at anew.
struct StrandEnd: UIViewRepresentable {
    let place: ListPlace
    let mine: Hue

    func makeUIView(context: Context) -> StrandEndView { StrandEndView(mine) }

    func updateUIView(_ line: StrandEndView, context: Context) {
        line.mine = mine
        place.take(line)
    }
}

final class StrandEndView: UIView {
    var mine: Hue { didSet { if mine != oldValue { draw() } } }
    private(set) var from: LineAt?
    private let line = CAShapeLayer()

    override class var layerClass: AnyClass { CAGradientLayer.self }
    private var colours: CAGradientLayer? { layer as? CAGradientLayer }

    init(_ mine: Hue) {
        self.mine = mine
        super.init(frame: .zero)
        isUserInteractionEnabled = false
        line.fillColor = nil
        line.strokeColor = CGColor(gray: 0, alpha: 1)
        line.lineWidth = Strand.thick
        layer.mask = line
        colours?.locations = [0, 0.85]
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
        let mine = LineAt(hue: mine, next: mine).colour
        colours?.colors = [from?.colour ?? mine, mine]
    }

    /// That's what the chat's is like where it's cut off.
    func goOn(from: LineAt?, eased: Bool) {
        guard from != self.from else { return }
        let before = [(line, "path"), (layer, "colors")].map { ($0, $1, ($0.presentation() ?? $0).value(forKey: $1)) }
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

/// The line where there's going to be a picture on it.
struct StrandBehind: View {
    let hue: Hue
    @Environment(\.strung) private var strung

    var body: some View {
        Rectangle().fill(hue.line)
            .frame(width: Strand.thick, height: Strand.face + 2)
            .opacity(strung ? 1 : 0)
            .accessibilityHidden(true)
    }
}

/// The line wound round itself: a new day.
struct Wound: View {
    let hue: Hue
    @Environment(\.strung) private var strung

    var body: some View {
        ZStack {
            // Between the turns there's nothing.
            Rectangle().fill(.ground).frame(width: 5, height: 19)
            Path { path in
                for y in [4.5, 10, 15.5] {
                    path.move(to: CGPoint(x: 5.6, y: y + 0.8))
                    path.addLine(to: CGPoint(x: 12.4, y: y - 0.8))
                }
            }
            .stroke(hue.line, style: StrokeStyle(lineWidth: 4.3, lineCap: .round))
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
    /// Of whoever's message is under it.
    let hue: Hue
    /// How far the middle of what's next on the line is under this.
    var below = Strand.faceAt
    @Environment(\.mine) private var mine

    var body: some View {
        HStack(alignment: .top, spacing: 0) {
            Wound(hue: new ? mine : hue).frame(width: Strand.x * 2)
            Text([day?.dayName, new ? "New" : nil].compactMap { $0 }.joined(separator: " · "))
                .font(.look(13, .semibold, like: .footnote))
                .foregroundStyle(new ? mine.line : .dim)
                .frame(minHeight: 20)
            Spacer(minLength: 0)
        }
        .padding(.top, Strand.dayAt - 10)
        .overlay {
            StrandPiece(
                tie: Tie(below: below), hue: new ? mine : hue, next: hue, from: Strand.dayAt, start: Strand.dayAt + 10.5
            )
        }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isHeader)
    }
}
