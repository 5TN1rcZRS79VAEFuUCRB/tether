import SwiftUI

/// A voice message: the line, which swings as far as somebody talked loudly. How far it has played, a finger can change.
struct Wave: View {
    /// Where it's at, from 0 to 1.
    let at: Double
    let hue: Hue
    /// How loud it is from its start to its end, if anybody knows.
    let loudness: Data
    /// The finger is there now, and where it was let go.
    let onMove: (Double) -> Void
    let onEnd: (Double) -> Void
    private static let thick = 2.2
    /// How far it swings to each side at most, and how long it is from one turn to the next.
    private static let swing = 10.0
    private static let piece = 5.0

    var body: some View {
        Canvas { context, size in
            let line = Self.swinging(size.width - Self.thick, loudness)
            let style = StrokeStyle(lineWidth: Self.thick, lineCap: .round, lineJoin: .round)
            context.translateBy(x: Self.thick / 2, y: size.height / 2)
            let gone = (size.width - Self.thick) * min(max(at, 0), 1)
            for (from, to, strong) in [(-Self.thick, gone, 1.0), (gone, size.width, 0.42)] where to > from {
                var part = context
                part.clip(to: Path(CGRect(x: from, y: -size.height / 2, width: to - from, height: size.height)))
                part.opacity = strong
                part.stroke(line, with: .linearGradient(hue.both, startPoint: .zero, endPoint: CGPoint(x: size.width, y: 0)), style: style)
            }
        }
        .frame(height: 26)
        .accessibilityHidden(true)
        .overlay { WaveSlider(at: at, onMove: onMove, onEnd: onEnd) }
    }

    /// From (0, 0) to the right.
    private static func swinging(_ wide: Double, _ loudness: Data) -> Path {
        let turns = swings(loudness: loudness, pieces: UInt32(max((wide / piece).rounded(), 2))).map { -swing * Double($0) }
        let long = wide / Double(turns.count - 1)
        return Path { path in
            path.move(to: .zero)
            for at in 1..<turns.count {
                let half = (Double(at) - 0.5) * long
                path.addCurve(
                    to: CGPoint(x: Double(at) * long, y: turns[at]),
                    control1: CGPoint(x: half, y: turns[at - 1]), control2: CGPoint(x: half, y: turns[at])
                )
            }
        }
    }
}

/// A slider that can't be seen, over something that shows where it's at. A finger can land anywhere on it.
private struct WaveSlider: UIViewRepresentable {
    let at: Double
    let onMove: (Double) -> Void
    let onEnd: (Double) -> Void

    func makeUIView(context: Context) -> Clear {
        let slider = Clear()
        slider.accessibilityLabel = "Where it's at"
        slider.setContentHuggingPriority(.defaultLow, for: .horizontal)
        slider.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        return slider
    }

    func updateUIView(_ slider: Clear, context: Context) {
        slider.onMove = onMove
        slider.onEnd = onEnd
        if !slider.isTracking { slider.value = Float(at) }
    }

    final class Clear: UISlider {
        var onMove: (Double) -> Void = { _ in }
        var onEnd: (Double) -> Void = { _ in }

        override init(frame: CGRect) {
            super.init(frame: frame)
            for state in [UIControl.State.normal, .highlighted] {
                setThumbImage(UIImage(), for: state)
                setMinimumTrackImage(UIImage(), for: state)
                setMaximumTrackImage(UIImage(), for: state)
            }
        }

        @available(*, unavailable)
        required init?(coder: NSCoder) { fatalError("not used") }

        private func follow(_ touch: UITouch) {
            value = Float(min(max(touch.location(in: self).x / max(bounds.width, 1), 0), 1))
            onMove(Double(value))
        }

        override func beginTracking(_ touch: UITouch, with event: UIEvent?) -> Bool {
            follow(touch)
            return true
        }

        override func continueTracking(_ touch: UITouch, with event: UIEvent?) -> Bool {
            follow(touch)
            return true
        }

        override func endTracking(_ touch: UITouch?, with event: UIEvent?) {
            super.endTracking(touch, with: event)
            onEnd(Double(value))
        }

        /// Taken away, as for scrolling: it stays where it was let go of.
        override func cancelTracking(with event: UIEvent?) {
            super.cancelTracking(with: event)
            onEnd(Double(value))
        }

        // A swipe up or down with VoiceOver on.
        override func accessibilityIncrement() {
            super.accessibilityIncrement()
            onEnd(Double(value))
        }

        override func accessibilityDecrement() {
            super.accessibilityDecrement()
            onEnd(Double(value))
        }
    }
}

/// A recording goes on.
struct RecordingDot: View {
    @State private var dim = false
    @Environment(\.accessibilityReduceMotion) private var still

    var body: some View {
        Circle()
            .fill(.bad)
            .frame(width: 10, height: 10)
            .opacity(dim ? 0.35 : 1)
            .onAppear { if !still { withAnimation(.easeInOut(duration: 0.7).repeatForever()) { dim = true } } }
            .accessibilityHidden(true)
    }
}

/// How loud the last few seconds were: the line swings with it, the newest at the right. Where something is up it stays up,
/// however many come after it: the line swings in its place, and only how far goes along it.
struct Levels: View {
    /// So many of them show.
    static let most = 40
    let recorder: VoiceRecorder
    @Environment(\.mine) private var mine

    var body: some View {
        TimelineView(.animation(minimumInterval: 1 / 60)) { time in
            // How far they've all gone on to the next one's place.
            let gone = min(max(time.date.timeIntervalSince(recorder.heard) / VoiceRecorder.moment, 0), 1)
            let levels = Array(recorder.levels.reversed())
            Canvas { context, size in
                // Up and down from one to the next, seven apart.
                let (apart, middle) = (7.0, size.height / 2)
                var line = Path()
                line.move(to: CGPoint(x: size.width, y: middle))
                var before = CGPoint(x: size.width, y: middle)
                for at in 0...min(levels.count, Self.most) {
                    let x = size.width - Double(at + 1) * apart
                    guard x > -apart else { break }
                    let (now, was) = (at < levels.count ? levels[at] : 0, at + 1 < levels.count ? levels[at + 1] : 0)
                    let level = at == Self.most ? 0 : was + (now - was) * gone
                    let to = CGPoint(x: x, y: middle + (at % 2 == 0 ? -1 : 1) * level * (middle - 2))
                    let half = (before.x + to.x) / 2
                    line.addCurve(to: to, control1: CGPoint(x: half, y: before.y), control2: CGPoint(x: half, y: to.y))
                    before = to
                }
                line.addLine(to: CGPoint(x: 0, y: middle))
                context.stroke(
                    line, with: .linearGradient(mine.both, startPoint: .zero, endPoint: CGPoint(x: size.width, y: 0)),
                    style: StrokeStyle(lineWidth: 2.2, lineCap: .round, lineJoin: .round)
                )
            }
        }
        .frame(maxWidth: .infinity)
        .frame(height: 28)
        .padding(.trailing, 8)
        .accessibilityHidden(true)
    }
}
