import LiveKit
import SwiftUI

/// Somebody in a call, as they're on the line.
private struct Mate: Identifiable, Equatable {
    let id: String
    let name: String
    /// For their letter picture: yours isn't "You".
    let called: String
    let hue: Hue
    let picture: UIImage?
    /// None: they aren't there yet.
    var tile: Tile?
    var you = false
    /// Hearing nobody. Known only of you.
    var deafened = false
    var sharing = false
    /// What's going on with them, if there's something to say.
    var said: String?
    /// The server says so, now and then. The line hears it for itself.
    var talks = false

    var away: Bool { tile == nil && !you }
    var muted: Bool { tile?.muted == true }
    /// There's a picture that moves, and how high it is for its width.
    @MainActor var shape: Double? { tile?.shape }

    /// What there's to see of them.
    static func == (a: Mate, b: Mate) -> Bool {
        a.id == b.id && a.name == b.name && a.called == b.called && a.hue == b.hue && a.picture === b.picture
            && a.tile == b.tile && a.you == b.you && a.deafened == b.deafened && a.sharing == b.sharing && a.said == b.said
    }
}

@MainActor
extension Tile {
    /// There's something to see.
    var shows: Bool { shape != nil }

    /// How high the moving picture is for its width, if there is one that can be seen.
    fileprivate var shape: Double? {
        #if DEBUG
        if let still { return still.size.height / still.size.width }
        #endif
        guard video != nil, !undecryptable else { return nil }
        // Until it's known: phones are held upright, and computers have wide cameras.
        guard let size else { return local && UIDevice.current.userInterfaceIdiom == .phone ? 16 / 9 : 9 / 16 }
        return size.height / size.width
    }
}

/// Everybody in a call, on one line that ends with you. Whoever isn't there yet hangs on dots.
struct CallLine: View {
    let call: Call
    /// In one row, under a shared screen.
    var strip = false
    /// Show that one on the whole display.
    let onFull: (Tile) -> Void
    @Environment(AppModel.self) private var model
    @Environment(\.mine) private var mine
    @Environment(\.still) private var still
    @Environment(\.scenePhase) private var phase
    @State private var motion = Motion(Line(thick: 5, slack: 1.09), sways: 0.7, lasts: 12)
    @State private var awake = true
    /// Goes up to draw it once more although it rests.
    @State private var drawn = 0
    /// How loud somebody is can be set for them.
    @State private var chosen: String?
    /// Who's being pulled at, and where a finger holds them.
    @State private var held: (id: String, off: Spot)?
    /// Whose voice shakes whom: the call's name for them, by the line's.
    @State private var voices: [String: String] = [:]
    /// Who shines, and when they were last heard: only if nothing may shake.
    @State private var heard: [String: Date] = [:]

    private var line: Line { motion.line }
    /// The ring round a picture, and the room between them.
    private var ring: Double { strip ? 5.2 : 9 }

    var body: some View {
        let mates = mates
        GeometryReader { geometry in
            let size = Spot(geometry.size.width, geometry.size.height)
            let seats = seats(mates, size)
            TimelineView(.animation(minimumInterval: 1 / 60, paused: !awake)) { timeline in
                let _ = step(to: timeline.date)
                ZStack(alignment: .topLeading) {
                    ForEach(mates) { person($0) }
                    lines(mates, seats, size, timeline.date)
                }
            }
            .overlay(alignment: .topLeading) { cards(mates, seats) }
            .coordinateSpace(.named("line"))
            .onChange(of: Asked(mates: mates, seats: seats, still: still), initial: true) { before, asked in
                seat(asked, size, new: before.mates)
            }
        }
        .task(id: Hearing(call: ObjectIdentifier(call), still: still, hidden: phase == .background)) {
            // While the line moves, it asks before each picture.
            while phase != .background, (try? await Task.sleep(for: .milliseconds(30))) != nil {
                if still { shine() } else if !awake, hear() { wake() }
            }
        }
        .task(id: mates.contains(where: \.away)) {
            // It's ringing at the other end.
            while let away = self.mates.first(where: \.away), (try? await Task.sleep(for: .seconds(1.5))) != nil {
                pluck(away, 210)
            }
        }
    }

    private func seats(_ mates: [Mate], _ size: Spot) -> [Line.Seat] {
        let shapes = mates.map(\.shape)
        return strip ? Seats.strip(shapes, size: size) : Seats.inCall(shapes, size: size)
    }

    /// The line itself, the rings and the names, over the pictures.
    private func lines(_ mates: [Mate], _ seats: [Line.Seat], _ size: Spot, _ now: Date) -> some View {
        Canvas { [drawn] context, size in draw(context, size, mates, now, drawn) } symbols: {
            ForEach(Array(zip(mates, seats)), id: \.0.id) { mate, seat in
                NameTag(mate: mate, inside: !strip && mate.shape != nil, small: strip, most: room(mate, seat, mates.count, size)).tag(mate.id)
            }
        }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }

    /// How wide a name can be there.
    private func room(_ mate: Mate, _ seat: Line.Seat, _ count: Int, _ size: Spot) -> Double {
        if strip { return Seats.nameInStrip(seat.at.x, count, size.x) }
        if mate.shape != nil { return max(seat.width - 2 * Self.edge(seat.width) - (seat.width >= Self.roomy && !mate.you ? 40 : 0), 40) }
        return count == 2 ? 260 : seat.width * 1.45
    }

    /// A moving picture this wide has room for a name and a button. In a
    /// smaller one, both would cover who's in it: a tap shows it large all
    /// the same.
    private static let roomy = 170.0

    /// How far from the edges of a picture they are.
    private static func edge(_ width: Double) -> Double { width >= roomy ? 10 : 6 }

    // MARK: Who's there

    private var mates: [Mate] {
        let people = call.tiles.filter { !$0.screen }
        let sharing = Set(call.tiles.filter(\.screen).map(\.identity))
        var ids: Set<String> = []
        var found = people.filter { !$0.local }.map { tile in
            // The same as before they were there. Somebody can be in it with two devices.
            let id = ids.insert(tile.userId).inserted ? tile.userId : tile.identity
            return Mate(
                id: id, name: tile.name, called: tile.name, hue: Hues.of(tile.name), picture: model.picture(tile.userId), tile: tile,
                sharing: sharing.contains(tile.identity), said: tile.undecryptable ? "Can't decrypt" : tile.trouble,
                talks: tile.speaking
            )
        }
        if found.isEmpty {
            found = [Mate(
                id: call.pictureId ?? call.conversationId, name: call.title, called: call.title, hue: Hues.of(call.title),
                picture: model.picture(call.pictureId), said: call.status
            )]
        }
        let account = model.client?.account()
        let own = people.first(where: \.local)
        found.append(Mate(
            id: "you", name: "You", called: account?.username ?? "You", hue: mine, picture: model.picture(account?.userId),
            tile: own, you: true, deafened: call.deafened, talks: call.microphone && own?.speaking == true
        ))
        return found
    }

    /// What decides where everybody belongs.
    private struct Asked: Equatable {
        let mates: [Mate]
        let seats: [Line.Seat]
        let still: Bool
    }

    private func seat(_ asked: Asked, _ size: Spot, new before: [Mate]) {
        line.thick = strip ? 3.2 : 5
        let people = zip(asked.mates, asked.seats).map { (Line.Tied(id: $0.id, hue: $0.hue, away: $0.away), $1) }
        line.set(size: size, people: people, calm: asked.still)
        // Somebody has just come.
        for mate in asked.mates where !mate.away && !mate.you {
            if before.first(where: { $0.id == mate.id })?.away != false, !before.isEmpty { line.pluck(mate.id, power: 330) }
        }
        voices = Dictionary(asked.mates.compactMap { mate in mate.tile.map { (mate.id, $0.identity) } }) { one, _ in one }
        heard = asked.still ? heard.filter { voices[$0.key] != nil } : [:]
        for mate in asked.mates where mate.tile == nil || asked.still && heard[mate.id] == nil { line.setLoud(mate.id, 0) }
        wake()
    }

    // MARK: Voices

    /// What the line listens to, and when.
    private struct Hearing: Equatable {
        let call: ObjectIdentifier
        let still, hidden: Bool
    }

    /// Let everybody shake as loud as they talk. Whether anybody does.
    private func hear() -> Bool {
        var some = false
        for (id, identity) in voices {
            let loud = call.loudness(identity)
            line.setLoud(id, loud)
            some = some || loud > 0.02
        }
        return some
    }

    /// Whoever talks has a shine around them, that stays between two words.
    private func shine() {
        let now = Date.now
        for (id, identity) in voices {
            if call.loudness(identity) > 0.15 {
                if heard.updateValue(now, forKey: id) != nil { continue }
                line.setLoud(id, 0.6)
            } else if let last = heard[id], now.timeIntervalSince(last) > 0.6 {
                heard[id] = nil
                line.setLoud(id, 0)
            } else { continue }
            drawn += 1
        }
    }

    // MARK: Moving

    private func wake() {
        motion.wake()
        awake = !still
        if still { drawn += 1 }
    }

    private func step(to now: Date) {
        guard awake else { return }
        if hear() { motion.stay() }
        if !motion.step(to: now) { Task { awake = false } }
    }

    private func pluck(_ mate: Mate, _ power: Double) {
        line.pluck(mate.id, power: power)
        wake()
    }

    /// Whoever's pulled at comes along, and takes the others with them.
    private func pull(_ mate: Mate) -> some Gesture {
        DragGesture(minimumDistance: 8, coordinateSpace: .named("line"))
            .onChanged { drag in
                guard !still, let place = line.place(mate.id) else { return }
                if held?.id != mate.id { held = (mate.id, place.at - Spot(drag.startLocation)) }
                line.hold(mate.id, at: Spot(drag.location) + (held?.off ?? .zero))
                wake()
            }
            .onEnded { _ in
                held = nil
                line.hold(mate.id, at: nil)
                wake()
            }
    }

    // MARK: What there's to see

    @ViewBuilder
    private func person(_ mate: Mate) -> some View {
        if let place = line.place(mate.id) {
            let size = CGSize(width: place.width, height: place.height)
            let large = !strip && mate.shape != nil && !mate.you && place.width >= Self.roomy
            MatePicture(mate: mate, size: size, ring: ring)
                .equatable()
                .frame(width: size.width, height: size.height)
                .contentShape(.rect)
                .onTapGesture { tap(mate) }
                .onLongPressGesture { if mate.tile?.sound == true { chosen = mate.id } }
                .gesture(pull(mate))
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(mate.shape != nil && !mate.you ? "Full Screen for \(mate.name)" : mate.name)
                .accessibilityValue(state(mate))
                .accessibilityAddTraits(mate.away || mate.you ? [] : .isButton)
                .accessibilityAction { tap(mate) }
                .accessibilityActions { if mate.tile?.sound == true { Button("Volume") { chosen = mate.id } } }
                .overlay(alignment: .bottomTrailing) {
                    if large { Image(sign: .maximize2).across(16).modifier(Chip()).padding(10).allowsHitTesting(false).accessibilityHidden(true) }
                }
                .scaleEffect(place.scale)
                .position(place.at.point)
        }
    }

    private func tap(_ mate: Mate) {
        pluck(mate, 330)
        guard let tile = mate.tile, !mate.you else { return }
        if mate.shape != nil { onFull(tile) } else if tile.sound { chosen = mate.id }
    }

    private func state(_ mate: Mate) -> String {
        [
            mate.said, mate.muted ? "Muted" : nil, mate.deafened ? "Deafened" : nil,
            mate.sharing ? "Sharing their screen" : nil, mate.talks ? "Talking" : nil,
        ].compactMap { $0 }.joined(separator: ", ")
    }

    private func draw(_ context: GraphicsContext, _ size: CGSize, _ mates: [Mate], _: Date, _: Int) {
        for mate in mates { line.drawRing(context, mate.id, mate.hue, shine: strip ? 6 : 9) }
        line.draw(context, ground: .ground)
        let crowded = strip && Seats.crowded(mates.count, size.width)
        for (at, mate) in mates.enumerated() {
            guard let place = line.place(mate.id), let name = context.resolveSymbol(id: mate.id) else { continue }
            var here = context
            here.translateBy(x: place.at.x, y: place.at.y)
            here.opacity = min(place.scale, 1)
            let (across, down) = (place.width / 2 * place.scale, place.height / 2 * place.scale)
            if !strip, !place.round {
                let edge = Self.edge(place.width)
                here.draw(name, at: CGPoint(x: edge - across, y: down - edge), anchor: .bottomLeading)
            } else if crowded ? at % 2 == 0 : !strip && place.upright && at == 0 {
                // The line goes on under it, or the names beside it are there.
                here.draw(name, at: CGPoint(x: 0, y: -down - (strip ? 5 : 9)), anchor: .bottom)
            } else {
                here.draw(name, at: CGPoint(x: 0, y: down + (strip ? 5 : 9)), anchor: .top)
            }
        }
    }

    /// What opens where somebody is when nothing moves.
    private func cards(_ mates: [Mate], _ seats: [Line.Seat]) -> some View {
        ForEach(Array(zip(mates, seats)), id: \.0.id) { mate, seat in
            Color.clear
                .allowsHitTesting(false)
                .accessibilityHidden(true)
                .frame(width: seat.width, height: seat.high)
                .popover(isPresented: Binding { chosen == mate.id } set: { if !$0 { chosen = nil } }) {
                    if let tile = mate.tile { VolumeCard(tile: tile, name: mate.name, hue: mate.hue) }
                }
                .position(seat.at.point)
        }
    }
}

/// Somebody's picture, or what their camera sees.
private struct MatePicture: View, Equatable {
    let mate: Mate
    let size: CGSize
    let ring: Double

    var body: some View {
        if mate.shape != nil {
            moving
                .frame(width: size.width, height: size.height)
                .background(.side)
                .clipShape(.rect(cornerRadius: Line.corner(size.height)))
        } else {
            Avatar(name: mate.called, size: max(size.width - 2 * ring, 1), picture: mate.picture)
                .saturation(mate.away ? 0.15 : 1)
                .opacity(mate.away ? 0.5 : 1)
        }
    }

    @ViewBuilder
    private var moving: some View {
        #if DEBUG
        if let still = mate.tile?.still { Image(uiImage: still).resizable().scaledToFill() }
        #endif
        if let video = mate.tile?.video {
            SwiftUIVideoView(video, layoutMode: .fill, mirrorMode: mate.you ? .auto : .off).shows(video, fit: false)
        }
    }
}

/// Something on a picture: dark, so it can be read whatever is under it.
struct Chip: ViewModifier {
    func body(content: Content) -> some View {
        content.foregroundStyle(.ink).frame(width: 34, height: 34).background(.side.opacity(0.82), in: .rect(cornerRadius: 10))
    }
}

/// Under somebody's picture, or in the corner of a moving one.
private struct NameTag: View {
    let mate: Mate
    let inside: Bool
    let small: Bool
    /// How wide it can be.
    let most: Double

    var body: some View {
        let words = VStack(spacing: 1) {
            HStack(spacing: 6) {
                Text(mate.name).foregroundStyle(mate.hue.name).lineLimit(1)
                if mate.sharing { Image(sign: .monitorUp).across(15) }
                if mate.deafened { Image(sign: .headphoneOff).across(15) } else if mate.muted { Image(sign: .micOff).across(15) }
            }
            .font(.look(inside || small ? 13.5 : 15, .semibold, like: .subheadline))
            if let said = mate.said {
                Text(said)
                    .font(.look(13, like: .footnote))
                    .foregroundStyle(mate.away ? .dim : mate.tile?.undecryptable == true ? .bad : .warned)
                    .multilineTextAlignment(.center)
            }
        }
        .foregroundStyle(mate.hue.name)
        // Any larger, and it covers who it's about.
        .dynamicTypeSize(...CallView.fits)
        AtMost(width: most) {
            if inside {
                words.padding(.horizontal, 10).padding(.vertical, 5).background(.side.opacity(0.82), in: .rect(cornerRadius: 9))
            } else {
                words
            }
        }
    }
}

/// As wide as what's in it, but no wider than this. A frame with a `maxWidth`
/// isn't enough where any width would do, as in a drawing.
struct AtMost: Layout {
    let width: Double

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache _: inout ()) -> CGSize {
        subviews.first?.sizeThatFits(within(proposal)) ?? .zero
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache _: inout ()) {
        subviews.first?.place(at: bounds.origin, proposal: within(proposal))
    }

    private func within(_ proposal: ProposedViewSize) -> ProposedViewSize {
        ProposedViewSize(width: min(proposal.width ?? width, width), height: proposal.height)
    }
}

/// How loud somebody's voice, or their shared screen's sound, plays.
struct VolumeCard: View {
    let tile: Tile
    let name: String
    let hue: Hue
    @Environment(AppModel.self) private var model

    var body: some View {
        let volume = model.calls.volume(tile)
        VStack(spacing: 10) {
            HStack {
                Text(name).foregroundStyle(hue.line).lineLimit(1)
                Spacer(minLength: 12)
                Text("\(Int((volume * 100).rounded()))%").monospacedDigit().foregroundStyle(.dim)
            }
            .font(.look(15.5, .semibold))
            HStack(spacing: 12) {
                Image(sign: volume == 0 ? .volumeX : volume <= 1 ? .volume1 : .volume2).across(20).foregroundStyle(.dim)
                Slider(value: Binding { volume } set: { model.calls.setVolume(tile, $0) }, in: 0...2, step: 0.05)
                    .tint(hue.line)
                    .accessibilityLabel(tile.screen ? "Stream Volume" : "Volume")
            }
            if volume != 1 {
                Button("Reset") { model.calls.setVolume(tile, 1) }.buttonStyle(.quiet(small: true, wide: true))
            }
        }
        .padding(16)
        .frame(width: 268)
        .foregroundStyle(.ink)
        .presentationBackground(.up)
        .presentationCompactAdaptation(.popover)
    }
}
