import SwiftUI

/// Everybody you know on one line, over the chats: a tap opens the one with them.
struct PeopleLine: View {
    struct Mate: Identifiable, Equatable {
        let id: String
        let name: String
        let hue: Hue
        let picture: UIImage?
        let typing: Bool
    }

    /// What it waits for: two things that move at once get in each other's way.
    @MainActor
    @Observable
    final class Around {
        /// The list it's in is being scrolled.
        var scrolls = false
        /// A page lies over it, or is on its way there or back.
        var covered = false
    }

    let mates: [Mate]
    let around: Around
    let onTap: (Mate) -> Void
    @State private var motion = Motion(Line(thick: 3.2, slack: 1.2, deepest: 18), sways: 0.4, lasts: 12)
    @Environment(\.still) private var still
    @ScaledMetric(relativeTo: .footnote) private var letters = 13.0

    private var line: Line { motion.line }
    private var high: Double { 75 + letters * 1.45 }

    var body: some View {
        GeometryReader { geometry in
            let size = Spot(max(geometry.size.width, Double(mates.count) * Seats.apart + 10), high)
            ScrollView(.horizontal, showsIndicators: false) {
                // It's given the number of the picture, as only what's given something new is drawn again.
                Canvas { [picture = motion.pictures] context, _ in draw(context, picture) } symbols: { symbols }
                    .background { Clock(moves: [motion], waits: around.scrolls || around.covered) }
                    .accessibilityHidden(true)
                .overlay(alignment: .topLeading) { buttons }
                .frame(width: size.x, height: size.y)
            }
            .onChange(of: Asked(mates: mates, size: size, still: still), initial: true) { _, asked in seat(asked) }
        }
        .frame(height: high)
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Your People")
    }

    /// What decides where everybody belongs.
    private struct Asked: Equatable {
        let mates: [Mate]
        let size: Spot
        let still: Bool
    }

    private func seat(_ asked: Asked) {
        let seats = Seats.besideEachOther(asked.mates.count)
        let people = zip(asked.mates, seats).map { mate, seat in (Line.Tied(id: mate.id, hue: mate.hue), seat) }
        // It comes from beside the screen and goes on beyond it.
        let ends = [(seats.first, -12.0), (seats.last, asked.size.x + 12)].map { seat, x in
            seat.map { Line.End(at: Spot(x, $0.at.y)) }
        }
        line.set(sides: 0...asked.size.x, people: people, start: ends[0], end: ends[1], calm: asked.still)
        for mate in asked.mates { line.setLoud(mate.id, mate.typing ? 0.5 : 0) }
        motion.wake(still: asked.still)
    }

    private func draw(_ context: GraphicsContext, _: Int) {
        for mate in mates {
            guard let knot = line.knot(mate.id) else { continue }
            var here = context
            here.translateBy(x: knot.at.x, y: knot.at.y)
            if let name = here.resolveSymbol(id: Drawn.name(mate.id)) {
                here.opacity = min(knot.scale, 1)
                here.draw(name, at: CGPoint(x: 0, y: Seats.across / 2 + 5), anchor: .top)
                here.opacity = 1
            }
            here.scaleBy(x: knot.scale, y: knot.scale)
            if let picture = here.resolveSymbol(id: Drawn.picture(mate.id)) { here.draw(picture, at: .zero) }
            line.drawShine(context, knot, mate.hue, most: 7)
            line.drawRing(context, knot, mate.hue)
        }
        line.draw(context, ground: .side)
    }

    private enum Drawn: Hashable { case picture(String), name(String) }

    @ViewBuilder
    private var symbols: some View {
        ForEach(mates) { mate in
            Avatar(name: mate.name, size: line.face(Seats.across), picture: mate.picture).tag(Drawn.picture(mate.id))
            Text(mate.name)
                .font(.look(13, .medium, like: .footnote))
                .foregroundStyle(mate.hue.pale)
                .lineLimit(1)
                .frame(maxWidth: Seats.apart - 6)
                .tag(Drawn.name(mate.id))
        }
    }

    /// Where the pictures are when nothing moves; they never go far.
    private var buttons: some View {
        ForEach(Array(zip(mates, Seats.besideEachOther(mates.count))), id: \.0.id) { mate, seat in
            Button {
                line.pluck(mate.id, power: 260)
                motion.wake(still: still)
                onTap(mate)
            } label: {
                Color.clear.contentShape(.rect)
            }
            .buttonStyle(.plain)
            .frame(width: Seats.apart, height: high)
            .position(x: seat.at.x, y: high / 2)
            .accessibilityLabel(mate.typing ? "\(mate.name), typing" : mate.name)
        }
    }
}

extension View {
    /// Says when what's in there begins to be scrolled, and when it's at rest again. iOS 17 can't tell.
    @ViewBuilder
    func onScroll(_ moves: @escaping (Bool) -> Void) -> some View {
        if #available(iOS 18, *) { onScrollPhaseChange { _, phase in moves(phase != .idle) } } else { self }
    }
}
