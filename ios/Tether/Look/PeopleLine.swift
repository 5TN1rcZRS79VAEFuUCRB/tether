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
    @State private var awake = true
    @Environment(\.still) private var still
    @ScaledMetric(relativeTo: .footnote) private var letters = 13.0

    private var line: Line { motion.line }
    private var high: Double { 75 + letters * 1.45 }

    var body: some View {
        GeometryReader { geometry in
            let size = Spot(max(geometry.size.width, Double(mates.count) * Seats.apart + 10), high)
            ScrollView(.horizontal, showsIndicators: false) {
                TimelineView(.animation(minimumInterval: 1 / 60, paused: !awake || around.scrolls || around.covered)) { timeline in
                    let _ = step(to: timeline.date)
                    // It's told the time, as only what's given something new is drawn again.
                    Canvas { context, _ in draw(context, timeline.date) } symbols: { symbols }
                }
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
        line.set(size: asked.size, people: people, start: ends[0], end: ends[1], calm: asked.still)
        for mate in asked.mates { line.setLoud(mate.id, mate.typing ? 0.5 : 0) }
        wake()
    }

    private func wake() {
        motion.wake()
        awake = !still
    }

    private func step(to now: Date) {
        guard awake, !motion.step(to: now) else { return }
        Task { awake = false }
    }

    private func draw(_ context: GraphicsContext, _: Date) {
        for mate in mates {
            guard let place = line.place(mate.id) else { continue }
            var here = context
            here.translateBy(x: place.at.x, y: place.at.y)
            if let name = here.resolveSymbol(id: Drawn.name(mate.id)) {
                here.opacity = min(place.scale, 1)
                here.draw(name, at: CGPoint(x: 0, y: place.width / 2 + 5), anchor: .top)
                here.opacity = 1
            }
            here.scaleBy(x: place.scale, y: place.scale)
            if let picture = here.resolveSymbol(id: Drawn.picture(mate.id)) { here.draw(picture, at: .zero) }
            line.drawRing(context, mate.id, mate.hue, shine: 7)
        }
        line.draw(context, ground: .side)
    }

    private enum Drawn: Hashable { case picture(String), name(String) }

    @ViewBuilder
    private var symbols: some View {
        ForEach(mates) { mate in
            Avatar(name: mate.name, size: Seats.across - 2 * line.thick - 4, picture: mate.picture).tag(Drawn.picture(mate.id))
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
                wake()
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
