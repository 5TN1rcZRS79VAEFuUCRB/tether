import SwiftUI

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
        let line = StrandCurve(bend: fresh && !bent ? bend.straight : bend, from: from, start: start)
        let style = StrokeStyle(lineWidth: Strand.thick, lineCap: .round)
        Group {
            if !tie.last || next == hue {
                line.stroke(hue.line, style: style)
            } else {
                GeometryReader { geometry in
                    let stops = [Gradient.Stop(color: hue.line, location: 0.15), Gradient.Stop(color: next.line, location: 0.85)]
                    line.stroke(
                        LinearGradient(stops: stops, startPoint: .top, endPoint: .bottom)
                            .in(CGRect(x: 0, y: from, width: Strand.words, height: geometry.size.height + tie.below - from)),
                        style: style
                    )
                }
            }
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
private struct StrandCurve: Shape {
    var bend: Bend
    let from: Double
    let start: Double

    var animatableData: Bend {
        get { bend }
        set { bend = newValue }
    }

    func path(in rect: CGRect) -> Path { Path(bend.piece(from: from, start: start, high: rect.height)) }
}

/// The line goes straight on, far beyond where a list ends: above its first message, and below while it's pulled up.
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
