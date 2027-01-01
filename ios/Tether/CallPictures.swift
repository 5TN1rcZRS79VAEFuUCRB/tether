import LiveKit
import SwiftUI

// A video call: whoever has a camera on fills the display, together with the others.

/// Everybody's pictures over the whole display. The core says where they belong, the stage takes them there, and the line
/// runs between them. (Android's page is ui/CallPictures.kt.)
struct CallPictures: View {
    /// How much of the display something else needs, at its edges and over the pictures there.
    struct Around: Equatable {
        /// What has to stay clear: of a notch, for one.
        var clear = EdgeInsets()
        /// How far down the head goes, how high the notes under it are, and how far up the buttons go.
        var head = 0.0
        var notes = 0.0
        var foot = 0.0
    }

    let call: Call
    let cameras: Cameras
    let mates: [CallMate]
    /// What somebody shares.
    let screen: Tile?
    let around: Around
    /// Only the notes are there.
    let quiet: Bool
    /// Somewhere on the pictures, once.
    let onTap: () -> Void
    /// What's shared gets the whole display.
    let onFull: (Tile) -> Void
    /// Film with the other camera.
    let onTurn: () -> Void
    @Environment(\.still) private var still
    @Environment(\.scenePhase) private var phase
    @State private var kept = Kept()
    @State private var zooming = Zooming()

    private var page: CallPage { call.page }
    private var motion: StageMotion { page.pictures }
    private var stage: Stage { motion.stage }

    /// What goes on in it by itself.
    @MainActor
    private final class Kept {
        let voices = Voices()
        var taps = Taps()
        /// Since when the page has been there.
        let since = Date.now
        /// Where your picture was when a finger took it.
        var from: Spot?
    }

    private static let shared = "/shared"

    var body: some View {
        GeometryReader { area in
            let now = Now(self, area.size)
            ZStack(alignment: .topLeading) {
                Color.ground
                pictures(now)
                between(now)
                Fingers { tap($0, at: $1, now) } holds: { held($0) != nil } onHold: { hold($0) } onPull: { pull($0, now) } onPinch: {
                    pinch($0, at: $1, now)
                }
                .zIndex(6.5)
                over(now).zIndex(7)
            }
            .onChange(of: now, initial: true) { set($1) }
            .onChange(of: now.alone) { zooming.zoom = Zoom() }
        }
        .task(id: Voices.Hearing(call: ObjectIdentifier(call), still: still, hidden: phase == .background)) {
            // While something moves, it asks before each picture.
            while phase != .background, (try? await Task.sleep(for: .milliseconds(30))) != nil {
                if still {
                    if kept.voices.shine(call, stage.setLoud) { motion.wake(still: true) }
                } else if !motion.awake, kept.voices.hear(call, stage.setLoud) { motion.wake() }
            }
        }
    }

    // MARK: Who's where

    /// Who there is to see, and where each belongs.
    private struct Now: Equatable {
        let size: CGSize
        /// The others, and you at the end.
        let mates: [CallMate]
        let shapes: [String: Double]
        /// What's shared, and by which of them.
        let screen: Tile?
        let sharer: Int?
        let places: CallPanes
        /// How much of the display is taken at its upper edge and at its lower one.
        let above: Double
        let below: Double
        let still: Bool
        /// There's nothing to see of anybody else yet: you see yourself.
        let waits: Bool

        @MainActor
        init(_ page: CallPictures, _ size: CGSize) {
            (self.size, still) = (size, page.still)
            shapes = page.cameras.shapes
            func shape(_ mate: CallMate) -> Double? { page.cameras.shapes[mate.eye] }
            let you = page.mates.last
            let others = page.mates.dropLast()
            waits = others.allSatisfy { shape($0) == nil }
            mates = waits ? [you].compactMap { $0 } : page.mates
            sharer = waits ? nil : others.firstIndex { $0.tile != nil && $0.tile?.identity == page.screen?.identity }
            screen = sharer == nil ? nil : page.screen
            let (around, quiet) = (page.around, page.quiet)
            above = (quiet ? around.clear.top + 4 : around.head + 6) + around.notes
            below = quiet ? max(around.clear.bottom - 8, 12) : around.foot + 6
            let shown = mates.dropLast()
            places = callPanes(
                people: CallPeople(
                    others: shown.map(shape), you: you.flatMap(shape),
                    large: shown.firstIndex { $0.tile != nil && $0.tile?.id == page.page.large }.map(UInt32.init),
                    sharer: sharer.map(UInt32.init), screen: screen?.shape ?? 9 / 16, right: page.page.right, low: page.page.low
                ),
                display: CallDisplay(
                    width: size.width, height: size.height, top: around.clear.top, left: around.clear.leading, right: around.clear.trailing,
                    head: above, foot: below
                )
            )
        }

        /// With only one thing to look at there's nothing to choose from.
        var choice: Bool { mates.dropLast().filter { shapes[$0.eye] != nil }.count + (screen == nil ? 0 : 1) > 1 }

        /// Whoever has the display to themselves can be looked at more closely.
        var alone: String? { waits ? mates.last?.id : places.beyond.map { mates[Int($0)].id } }

        var who: [(id: String, hue: Hue)] {
            mates.map { ($0.id, $0.hue) } + [sharer].compactMap { $0 }.map { (CallPictures.shared, mates[$0].hue) }
        }

        func mate(_ id: String) -> CallMate? { mates.first { $0.id == id } }
    }

    private func set(_ now: Now) {
        // How high the head and the buttons are is only known once they've been there.
        let new = Date.now.timeIntervalSince(kept.since) < 0.15
        stage.set(
            size: Spot(now.size.width, now.size.height), who: now.who, places: now.places, low: now.size.height - now.below + 2,
            still: now.still, atOnce: new
        )
        kept.voices.follow(now.mates, still: now.still, stage.setLoud)
        motion.hears = { [weak call, voices = kept.voices, stage] in if let call { voices.hear(call, stage.setLoud) } }
        motion.wake(still: now.still)
    }

    // MARK: What there's to see

    /// How far each is in front of the others. The line runs between the first two and the rest.
    private func depth(_ kind: PaneKind, yours: Bool = false) -> Double {
        switch kind {
        case .whole: 0
        case .filling: 1
        case .small, .round: yours ? 5 : 4
        }
    }

    @ViewBuilder
    private func pictures(_ now: Now) -> some View {
        ForEach(Array(zip(now.mates, now.places.people)), id: \.0.id) { mate, pane in
            MatesPicture(
                motion: motion, mate: mate, kind: pane.kind, shape: now.shapes[mate.eye], zooming: now.alone == mate.id ? zooming : nil,
                read: Read(
                    name: mate.name, state: mate.state, does: does(mate, pane.kind, now), act: { act(mate, pane.kind, now) },
                    volume: sounds(mate.id).isEmpty ? nil : { ask(mate.id) }
                )
            )
            .allowsHitTesting(false)
            .zIndex(depth(pane.kind, yours: mate.you))
        }
        if let screen = now.screen, let sharer = now.sharer, let pane = now.places.screen {
            let small = pane.kind == .small
            SharedPicture(
                motion: motion, id: Self.shared, tile: screen, small: small, hue: now.mates[sharer].hue,
                read: Read(name: screen.name, does: small ? "Shows everybody" : "Shows it on the whole display", act: {
                    if small { page.large = nil } else { onFull(screen) }
                }, volume: sounds(Self.shared).isEmpty ? nil : { ask(Self.shared) })
            )
            .allowsHitTesting(false)
            .zIndex(depth(pane.kind))
        }
    }

    /// The line, and what's dark behind the words and the buttons.
    @ViewBuilder
    private func between(_ now: Now) -> some View {
        StageLine(motion: motion) { $0.drawBetween($1, $2, ground: .ground) }.zIndex(2)
        Shades(above: around.head + around.notes, below: around.foot, shown: !quiet).zIndex(3)
        StageLine(motion: motion) { stage, context, _ in stage.drawShine(context) }.zIndex(3.5)
        StageLine(motion: motion) { stage, context, _ in stage.drawSmall(context, ground: .ground) }.zIndex(6)
        StageClock(motion: motion)
    }

    /// Words and signs on the pictures.
    private func over(_ now: Now) -> some View {
        ZStack(alignment: .topLeading) {
            ForEach(Array(zip(now.mates, now.places.people)), id: \.0.id) { mate, pane in
                if !mate.you || !now.waits {
                    MatesName(
                        motion: motion, mate: mate, place: NamePlace(
                            kind: pane.kind, place: .zero, wide: pane.width, display: now.size, left: around.clear.leading,
                            right: around.clear.trailing, head: now.above, low: 0, cornered: page.right && !page.low
                        ), named: !(call.dm && !now.choice), quiet: quiet, page: page, sounds: pane.kind == .whole ? sounds(mate.id) : [],
                        onLarge: now.choice && !mate.you ? { large(mate, pane.kind) } : nil
                    )
                }
                if pane.kind == .filling, !mate.you {
                    OnTheirPicture(
                        motion: motion, id: mate.id, page: page, sounds: sounds(mate.id), quiet: quiet, above: now.above,
                        left: around.clear.leading
                    )
                }
                if mate.you {
                    OnYourPicture(
                        motion: motion, mate: mate, kind: pane.kind, turns: !quiet && now.shapes[mate.eye] != nil, above: now.above,
                        below: now.below, onTurn: onTurn
                    )
                }
            }
            if let screen = now.screen, now.places.screen?.kind == .filling { screenButtons(screen, now) }
            if now.waits, let mate = mates.first, !mate.you {
                Waiting(mate: mate).frame(maxWidth: .infinity).padding(.top, now.above).allowsHitTesting(false)
            }
        }
    }

    /// Not under the call's buttons, however far down the screen goes.
    private func screenButtons(_ screen: Tile, _ now: Now) -> some View {
        AtStage(motion: motion, id: Self.shared) { pane in
            // Both have some room round them already.
            HStack(spacing: 3) {
                VolumeButton(page: page, tiles: call.tiles.sounds(from: screen))
                FullScreenButton { onFull(screen) }
            }
            .padding(.trailing, now.size.width - pane.place.maxX + 3)
            .padding(.bottom, max(now.size.height - pane.place.maxY, now.below) + 3)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomTrailing)
        }
        .dynamicTypeSize(...CallView.fits)
        .opacity(quiet ? 0 : 1)
        .allowsHitTesting(!quiet)
        .accessibilityHidden(quiet)
        .animation(.easeInOut(duration: 0.2), value: quiet)
    }

    // MARK: Touches

    /// One tap changes what's over the pictures. The second one takes that back.
    private func tapped(_ on: String, at time: Double, twice: () -> Void) {
        let second = kept.taps.second(on: on, now: time)
        onTap()
        if second { twice() }
    }

    private func tap(_ spot: Spot, at time: Double, _ now: Now) {
        guard let pane = stage.under(spot) else { return onTap() }
        if let screen = now.screen, pane.id == Self.shared {
            if pane.kind == .small { page.large = nil } else { tapped(pane.id, at: time) { onFull(screen) } }
            return
        }
        guard let mate = now.mate(pane.id), !mate.you else {
            let turn = turning(pane.kind, pane.place, above: now.above, below: now.below)
            if !quiet, now.shapes[CallMate.yours] != nil, turn?.contains(spot.point) == true { onTurn() } else { onTap() }
            return
        }
        switch pane.kind {
        case .small:
            large(mate, .small)
        case .round:
            if sounds(mate.id).isEmpty { onTap() } else { ask(mate.id) }
        case .filling, .whole:
            tapped(pane.id, at: time) {
                if now.choice { return large(mate, pane.kind) }
                guard let shape = now.shapes[mate.eye] else { return }
                withAnimation(still ? nil : .spring(response: 0.36, dampingFraction: 0.86)) {
                    zooming.zoom.twice(at: spot - pane.middle, shape: shape, box: pane.place.size)
                }
            }
        }
    }

    /// What can be turned up or down of whoever is there, or shares that screen.
    private func sounds(_ id: String) -> [Tile] {
        (id == Self.shared ? screen : mates.first { $0.id == id }?.tile).map { call.tiles.sounds(from: $0) } ?? []
    }

    /// The picture that's there, if how loud it is can be set.
    private func held(_ spot: Spot) -> Stage.Pane? { stage.under(spot).flatMap { sounds($0.id).isEmpty ? nil : $0 } }

    private func hold(_ spot: Spot) {
        guard let pane = held(spot) else { return }
        // On a large picture, where it's held.
        let there = pane.kind == .filling || pane.kind == .whole
        ask(pane.id, there ? CGRect(x: spot.x - 10, y: spot.y - 10, width: 20, height: 20) : nil)
    }

    private func ask(_ id: String, _ spot: CGRect? = nil) {
        guard let first = sounds(id).first, let pane = stage.pane(id) else { return }
        page.ask(first, beside: spot ?? pane.home)
    }

    /// Somebody gets the display, or everybody is there again.
    private func large(_ mate: CallMate, _ kind: PaneKind) { page.large = kind == .whole ? nil : mate.tile?.id }

    /// While you're small, you can be put into another corner; and whoever is alone can be looked at from close up.
    private func pull(_ pull: Fingers.Pull, _ now: Now) {
        if pull.step == .begins {
            let pane = stage.under(pull.at - pull.way)
            kept.from = nil
            if let pane, pane.id == CallMate.yours, pane.kind == .small || pane.kind == .round { kept.from = Spot(pane.place.origin) }
        }
        guard let from = kept.from else {
            guard let (pane, shape) = alone(now), zooming.zoom.zoomed || pull.fingers > 1 else { return }
            zooming.zoom.to(zooming.zoom.scale, at: .zero, shape: shape, box: pane.place.size, pan: pull.more)
            return
        }
        guard let pane = stage.pane(CallMate.yours) else { return }
        guard pull.step == .ends else {
            stage.hold(pane.id, at: from + pull.way)
            return motion.wake(still: still)
        }
        // Where it would be a moment later.
        let middle = pane.middle + pull.speed * 0.12
        stage.release(pane.id, speed: pull.speed)
        (page.right, page.low) = (middle.x > now.size.width / 2, middle.y > now.size.height / 2)
        kept.from = nil
        motion.wake(still: still)
    }

    private func pinch(_ more: Double, at spot: Spot, _ now: Now) {
        guard let (pane, shape) = alone(now), kept.from == nil else { return }
        zooming.zoom.to(zooming.zoom.scale * more, at: spot - pane.middle, shape: shape, box: pane.place.size)
    }

    private func alone(_ now: Now) -> (pane: Stage.Pane, shape: Double)? {
        guard let mate = now.alone.flatMap(now.mate), let pane = stage.pane(mate.id), let shape = now.shapes[mate.eye] else { return nil }
        return (pane, shape)
    }

    // MARK: For a screen reader

    /// Whoever has it read out has the buttons there all the time: a tap on somebody makes them large, if there's a choice.
    private func does(_ mate: CallMate, _ kind: PaneKind, _ now: Now) -> String? {
        if mate.you { return nil }
        if kind == .small || kind != .round && now.choice { return kind == .whole ? "Shows everybody" : "Shows them large" }
        return sounds(mate.id).isEmpty ? nil : "Changes the volume"
    }

    private func act(_ mate: CallMate, _ kind: PaneKind, _ now: Now) {
        if kind == .small || kind != .round && now.choice { large(mate, kind) } else { ask(mate.id) }
    }
}

extension CallMate {
    /// Your own id among everybody's.
    static let yours = "you"

    /// Whose camera it is (`Cameras`).
    var eye: String { you ? Self.yours : tile?.id ?? id }
}

extension Stage.Pane {
    /// Just now.
    var middle: Spot { Spot(place.midX, place.midY) }
}

/// How far into the picture of whoever is alone somebody has zoomed. Only that one is drawn anew when it changes.
@MainActor @Observable
private final class Zooming {
    var zoom = Zoom()
}

/// What a screen reader says about a picture, and what a tap on it does, if it does anything.
private struct Read: ViewModifier {
    let name: String
    var state = ""
    let does: String?
    let act: () -> Void
    /// Sets how loud they are.
    var volume: (() -> Void)?

    func body(content: Content) -> some View {
        // A camera sees more than there's room for. The reader's frame is only round what's seen of that.
        content.accessibilityHidden(true).overlay {
            if let does {
                words.accessibilityHint(does).accessibilityAddTraits(.isButton).accessibilityAction { act() }
            } else {
                words
            }
        }
    }

    private var words: some View {
        Color.clear
            .accessibilityElement()
            .accessibilityLabel(name)
            .accessibilityValue(state)
            .accessibilityActions { if let volume { Button("Volume", action: volume) } }
            .accessibilityIdentifier("picture of \(name)")
    }
}

// MARK: - On the stage

/// Something that goes along with somebody's picture.
private struct AtStage<Content: View>: View {
    let motion: StageMotion
    let id: String
    @ViewBuilder let content: (Stage.Pane) -> Content

    var body: some View {
        let places = motion.places
        if let pane = motion.stage.pane(id) { content(pane).animation(nil, value: places) }
    }
}

/// A picture, wherever the stage has it just now. `content` is told how large it is there, and where it belongs.
private struct Following<Content: View>: View {
    let motion: StageMotion
    let id: String
    let read: Read
    @ViewBuilder let content: (_ now: CGSize, _ home: CGSize) -> Content
    @Environment(\.displayScale) private var scale

    var body: some View {
        AtStage(motion: motion, id: id) { pane in
            let place = whole(pane.place)
            content(place.size, whole(pane.home).size)
                .frame(width: place.width, height: place.height)
                // Before it's moved: a screen reader looks for it where it's drawn.
                .modifier(read)
                .opacity(pane.there)
                .offset(x: place.minX, y: place.minY)
        }
    }

    /// In whole pixels from one edge to the other, so that nothing is missing at the side of the display.
    private func whole(_ place: CGRect) -> CGRect {
        func pixel(_ at: CGFloat) -> CGFloat { (at * scale).rounded() / scale }
        let (left, top) = (pixel(place.minX), pixel(place.minY))
        return CGRect(x: left, y: top, width: max(pixel(place.maxX) - left, 1 / scale), height: max(pixel(place.maxY) - top, 1 / scale))
    }
}

/// The line, or a part of it.
private struct StageLine: View {
    let motion: StageMotion
    let draw: @MainActor (Stage, GraphicsContext, CGSize) -> Void

    var body: some View {
        // It's drawn again when that's another number.
        let line = motion.line
        Canvas { [stage = motion.stage] context, size in if line >= 0 { draw(stage, context, size) } }
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }
}

/// Lets time pass on the stage for as long as something moves there.
private struct StageClock: View {
    let motion: StageMotion

    var body: some View {
        TimelineView(.animation(minimumInterval: 1 / 60, paused: !motion.awake)) { time in
            Color.clear.onChange(of: time.date, initial: true) { motion.step(to: $1) }
        }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}

/// Dark behind what's over the pictures, so it can be read whatever is under it.
private struct Shades: View {
    let above: Double
    let below: Double
    let shown: Bool
    private static let dark = Color(red: 14 / 255, green: 15 / 255, blue: 18 / 255)

    var body: some View {
        VStack(spacing: 0) {
            shade([(0, 0.78), (0.55, 0.48), (1, 0)]).frame(height: above + 30)
            Spacer(minLength: 0)
            shade([(0, 0), (0.45, 0.6), (1, 0.86)]).frame(height: below + 56)
        }
        .opacity(shown ? 1 : 0)
        .animation(.easeInOut(duration: 0.3), value: shown)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }

    private func shade(_ stops: [(at: Double, there: Double)]) -> LinearGradient {
        LinearGradient(stops: stops.map { .init(color: Self.dark.opacity($0.there), location: $0.at) }, startPoint: .top, endPoint: .bottom)
    }
}

// MARK: - The pictures

/// What somebody's camera sees; or their face, round.
private struct MatesPicture: View {
    let motion: StageMotion
    let mate: CallMate
    let kind: PaneKind
    let shape: Double?
    let zooming: Zooming?
    let read: Read

    var body: some View {
        Following(motion: motion, id: mate.id, read: read) { now, home in
            if kind == .round {
                // There's a ring round it, and room between them.
                Avatar(name: mate.called, size: max(now.width - 9, 1), picture: mate.picture)
                    .frame(width: now.width, height: now.height)
                    .background(.ground, in: .circle)
                    .overlay { Circle().strokeBorder(mate.hue.ring, lineWidth: 2.5) }
                    .background { Circle().fill(.black).shadow(color: .black.opacity(0.4), radius: 8, y: 3) }
            } else {
                Filmed(mate: mate, shape: shape ?? Eyes.upright, now: now, home: home, zooming: zooming)
                    // Another camera, or the same one after it was off: from the beginning.
                    .id(mate.tile?.video.map { ObjectIdentifier($0) })
                    .modifier(Framed(small: kind == .small, corner: mate.you ? 16 : 13, ground: mate.hue.low, ring: mate.hue.ring))
            }
        }
    }
}

/// As large as its picture, or small, with an edge in somebody's colours and round corners. (Those of a large one the line
/// draws, where they aren't at the edge of the display.)
private struct Framed: ViewModifier {
    let small: Bool
    let corner: CGFloat
    let ground: Color
    let ring: LinearGradient

    func body(content: Content) -> some View {
        let edge = RoundedRectangle(cornerRadius: small ? corner : 0)
        content
            .background(ground)
            .clipShape(edge)
            .overlay { if small { edge.strokeBorder(ring, lineWidth: 2.5) } }
            .background { if small { edge.fill(.black).shadow(color: .black.opacity(0.4), radius: 8, y: 3) } }
    }
}

/// Somebody's camera, with their face until its first picture is there.
private struct Filmed: View {
    let mate: CallMate
    let shape: Double
    let now: CGSize
    let home: CGSize
    let zooming: Zooming?
    @State private var begun: Begun
    /// You know who you are, and mostly your camera is there in a moment.
    @State private var late = false

    init(mate: CallMate, shape: Double, now: CGSize, home: CGSize, zooming: Zooming?) {
        (self.mate, self.shape, self.now, self.home, self.zooming) = (mate, shape, now, home, zooming)
        // There may be a picture from when it was last on the display.
        _begun = State(initialValue: Begun(mate.tile?.hasPicture == true))
    }

    var body: some View {
        let zoom = zooming?.zoom ?? Zoom()
        ZStack {
            Covering(shape: shape, now: now, home: home) { size in
                if let tile = mate.tile, tile.shows { Moving(tile: tile, size: size, enlarged: zoom.scale, begun: begun).equatable() }
            }
            .scaleEffect(zoom.scale)
            .offset(x: zoom.offset.x, y: zoom.offset.y)
            if !begun.yes {
                ZStack {
                    mate.hue.low
                    if !mate.you || late {
                        Avatar(name: mate.called, size: max(min(min(now.width, now.height) * 0.42, 120), 1), picture: mate.picture)
                    }
                }
            }
        }
        .frame(width: now.width, height: now.height)
        .task(id: mate.you) {
            guard mate.you, (try? await Task.sleep(for: .seconds(1.5))) != nil else { return }
            late = true
        }
    }
}

/// What somebody shares, among everybody's pictures; or small, beside somebody large.
private struct SharedPicture: View {
    let motion: StageMotion
    let id: String
    let tile: Tile
    let small: Bool
    let hue: Hue
    let read: Read

    var body: some View {
        Following(motion: motion, id: id, read: read) { now, home in
            Covering(shape: tile.shape ?? 9 / 16, now: now, home: home) { size in
                if tile.shows { Moving(tile: tile, size: size, enlarged: 1, begun: nil).equatable() }
            }
            .modifier(Framed(small: small, corner: 13, ground: .black, ring: hue.ring))
        }
    }
}

/// As large as fills what there's room for. It's laid out for where that belongs, and only drawn larger or smaller on the
/// way there.
private struct Covering<Content: View>: View {
    let shape: Double
    let now: CGSize
    let home: CGSize
    @ViewBuilder let content: (CGSize) -> Content

    var body: some View {
        let laid = covering(shape, home)
        let place = covering(shape, now)
        content(laid.size)
            .frame(width: laid.width, height: laid.height)
            .scaleEffect(x: place.width / laid.width, y: place.height / laid.height, anchor: .topLeading)
            .offset(x: place.minX, y: place.minY)
            .frame(width: now.width, height: now.height, alignment: .topLeading)
    }
}

/// Whether a video's first picture is there.
@MainActor @Observable
private final class Begun: Equatable {
    var yes: Bool

    init(_ yes: Bool) { self.yes = yes }

    nonisolated static func == (a: Begun, b: Begun) -> Bool { a === b }
}

/// The video itself. LiveKit's view is told anew each time this is looked at, so that's only when something about it is
/// different.
private struct Moving: View, Equatable {
    let tile: Tile
    let size: CGSize
    /// How much of that is zoomed in on.
    let enlarged: Double
    let begun: Begun?

    var body: some View {
        ZStack {
            #if DEBUG
            if let still = tile.still { Image(uiImage: still).resizable() }
            #endif
            if let video = tile.video {
                SwiftUIVideoView(
                    video, layoutMode: .fill, mirrorMode: tile.local && !tile.screen ? .auto : .off,
                    isRendering: Binding { false } set: { [begun] in if $0 { begun?.yes = true } }
                )
                .shows(video, fit: false)
                .environment(\.enlarged, enlarged)
            }
        }
        .frame(width: size.width, height: size.height)
    }
}

extension Tile {
    /// There's one already, without waiting for it.
    @MainActor
    fileprivate var hasPicture: Bool {
        #if DEBUG
        if still != nil { return true }
        #endif
        return video?.videoFrame != nil
    }
}

// MARK: - Over the pictures

extension View {
    /// Something on a picture: dark, so it can be read whatever is under it.
    func onPicture(_ round: CGFloat = 10) -> some View { background(.side.opacity(0.82), in: .rect(cornerRadius: round)) }
}

/// Nobody hears you, or you hear nobody.
private struct SilentSign: View {
    let mate: CallMate
    var round = false

    var body: some View {
        Image(sign: mate.deafened ? .headphoneOff : .micOff).across(round ? 14 : 15).foregroundStyle(.ink).frame(width: 24, height: 24)
            .onPicture(round ? 12 : 8)
            .accessibilityHidden(true)
    }
}

/// The way to the other camera, in the middle of what a thumb needs.
private struct TurnSign: View {
    var body: some View {
        Image(sign: .switchCamera).across(17).foregroundStyle(.ink).frame(width: 32, height: 32).onPicture().frame(width: 46, height: 46)
            .contentShape(.rect)
    }
}

/// On your own picture, while nobody else is seen: the way to the other camera, and that nobody hears you.
struct YourSigns: View {
    let mate: CallMate
    let onTurn: () -> Void

    var body: some View {
        ZStack {
            if mate.muted || mate.deafened {
                SilentSign(mate: mate).padding(6).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            }
            Button(action: onTurn) { TurnSign() }
                .buttonStyle(.dims)
                .accessibilityLabel("Switch Camera")
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomTrailing)
        }
    }
}

/// The same among everybody's pictures. A finger that takes yours may begin on them: they're only drawn here.
private struct OnYourPicture: View {
    let motion: StageMotion
    let mate: CallMate
    let kind: PaneKind
    /// There's another camera to turn to.
    let turns: Bool
    let above: Double
    let below: Double
    let onTurn: () -> Void

    var body: some View {
        AtStage(motion: motion, id: mate.id) { pane in
            let place = pane.place
            ZStack(alignment: .topLeading) {
                // A face isn't covered by it. Among others, it's said beside your name.
                if mate.muted || mate.deafened, kind == .small || kind == .round {
                    SilentSign(mate: mate, round: kind == .round)
                        .position(x: place.minX + (kind == .round ? 7 : 18), y: kind == .round ? place.maxY - 9 : place.minY + 18)
                }
                if turns, let turn = turning(kind, place, above: above, below: below) {
                    TurnSign()
                        .accessibilityElement(children: .ignore)
                        .accessibilityLabel("Switch Camera")
                        .accessibilityAddTraits(.isButton)
                        .accessibilityAction { onTurn() }
                        .position(x: turn.midX, y: turn.midY)
                        .transition(.opacity)
                }
            }
            .opacity(pane.there)
        }
        .animation(.easeInOut(duration: 0.2), value: turns)
        .allowsHitTesting(false)
    }
}

/// How loud they are, where your own picture has the way to your other camera. A finger that stays on them does the same, but nobody
/// knows.
private struct OnTheirPicture: View {
    let motion: StageMotion
    let id: String
    let page: CallPage
    let sounds: [Tile]
    let quiet: Bool
    let above: Double
    let left: Double

    var body: some View {
        AtStage(motion: motion, id: id) { pane in
            let place = loudness(pane.place, above: above, left: left, small: motion.small)
            VolumeButton(page: page, tiles: sounds, side: 32, out: EdgeInsets(top: 7, leading: 7, bottom: 7, trailing: 7))
                .position(x: place.midX, y: place.midY)
                .opacity(pane.there)
        }
        .opacity(quiet ? 0 : 1)
        .allowsHitTesting(!quiet)
        .animation(.easeInOut(duration: 0.2), value: quiet)
        .accessibilityHidden(true)
    }
}

private extension StageMotion {
    /// Where those are who lie over the others.
    var small: [CGRect] { stage.panes.filter { $0.kind == .small || $0.kind == .round }.map(\.home) }
}

private extension AnyTransition {
    /// On its way out it takes no more taps: they're for what's under it, which brings it back.
    static var fades: AnyTransition { .modifier(active: Fading(gone: true), identity: Fading(gone: false)) }

    struct Fading: ViewModifier {
        let gone: Bool

        func body(content: Content) -> some View { content.opacity(gone ? 0 : 1).allowsHitTesting(!gone) }
    }
}

/// Somebody's name on their picture, or under it when it's a small round one; and what else there is to say about them.
private struct MatesName: View {
    let motion: StageMotion
    let mate: CallMate
    /// But for where the picture is just now.
    let place: NamePlace
    /// Whose picture it is doesn't go without saying.
    let named: Bool
    let quiet: Bool
    let page: CallPage
    /// What of them can be turned up or down, if that's beside their name.
    let sounds: [Tile]
    /// Make them large, or show everybody again.
    let onLarge: (() -> Void)?

    private var sign: Sign? { mate.deafened ? .headphoneOff : mate.muted ? .micOff : nil }
    private var names: Bool { named && !quiet }
    private var shown: Bool { names || sign != nil || mate.said != nil }
    private var loud: Bool { !sounds.isEmpty && !quiet }

    var body: some View {
        if let most = place.most {
            AtStage(motion: motion, id: mate.id) { pane in
                // It's easier to hit than it looks.
                let out = place.tiny || onLarge == nil && sounds.isEmpty ? 0 : 8.0
                PutName(place: here(pane), most: most, out: out) {
                    if shown || loud {
                        HStack(spacing: 0) {
                            if shown { chip(EdgeInsets(top: out, leading: out, bottom: out, trailing: loud ? 3 : out)) }
                            if loud {
                                let round = EdgeInsets(top: out, leading: shown ? 3 : out, bottom: out, trailing: out)
                                VolumeButton(page: page, tiles: sounds, side: 32, out: round).transition(.fades)
                            }
                        }
                        .transition(.fades)
                    }
                }
                .opacity(pane.there)
            }
            .animation(.easeInOut(duration: 0.25), value: quiet)
            .animation(.easeInOut(duration: 0.25), value: shown)
            .animation(.easeInOut(duration: 0.25), value: loud)
            .accessibilityHidden(true)
        }
    }

    private func here(_ pane: Stage.Pane) -> NamePlace {
        NamePlace(
            kind: place.kind, place: pane.place, wide: place.wide, display: place.display, left: place.left, right: place.right,
            head: place.head, low: motion.stage.low, cornered: place.cornered, small: motion.small
        )
    }

    private func chip(_ out: EdgeInsets) -> some View {
        Button { onLarge?() } label: {
            words.padding(.horizontal, place.tiny ? 5 : 10).frame(minHeight: place.tiny ? 21 : 32).onPicture(place.tiny ? 7 : 10).padding(out)
                .contentShape(.rect)
        }
        .buttonStyle(.dims)
        .allowsHitTesting(onLarge != nil && !quiet)
    }

    private var words: some View {
        let tiny = place.tiny
        let across = tiny ? 12.0 : 15
        let broken = mate.tile?.undecryptable == true
        return HStack(spacing: tiny ? 4 : 6) {
            if names { Text(mate.name).foregroundStyle(mate.hue.pale) }
            if names, mate.sharing, !tiny { Image(sign: .monitorUp).across(across) }
            if let sign { Image(sign: sign).across(across) }
            if let said = mate.said {
                Group {
                    Image(sign: broken ? .circleAlert : .triangleAlert).across(across)
                    if !tiny { Text(said) }
                }
                .foregroundStyle(broken ? .bad : .warned)
            }
            if names, onLarge != nil, !tiny {
                Image(sign: place.kind == .whole ? .minimize2 : .maximize2).across(across).foregroundStyle(.ink.opacity(0.8))
            }
        }
        .lineLimit(1)
        .font(.look(tiny ? 12 : 13.5, .semibold, like: tiny ? .caption : .subheadline))
        .foregroundStyle(mate.hue.after)
        // Any larger, and it covers who it's about.
        .dynamicTypeSize(...CallView.fits)
    }
}

/// Puts somebody's name where it belongs, by how large it is; `out` is what's round it for a finger.
private struct PutName: Layout {
    let place: NamePlace
    let most: Double
    let out: Double

    func sizeThatFits(proposal: ProposedViewSize, subviews _: Subviews, cache _: inout ()) -> CGSize { proposal.replacingUnspecifiedDimensions() }

    func placeSubviews(in bounds: CGRect, proposal _: ProposedViewSize, subviews: Subviews, cache _: inout ()) {
        let room = ProposedViewSize(width: most + 2 * out, height: nil)
        for view in subviews {
            let size = view.sizeThatFits(room)
            let at = place.at(CGSize(width: size.width - 2 * out, height: size.height - 2 * out))
            view.place(at: CGPoint(x: bounds.minX + at.x - out, y: bounds.minY + at.y - out), proposal: room)
        }
    }
}

/// Whom you're calling, while you see yourself.
private struct Waiting: View {
    let mate: CallMate
    @Environment(\.still) private var still
    /// How often somebody has pulled at the line.
    @State private var pulled = 0

    var body: some View {
        VStack(spacing: 4) {
            Avatar(name: mate.called, size: 86, picture: mate.picture)
                .padding(6.5)
                .background(.ground, in: .circle)
                .overlay { Circle().strokeBorder(mate.hue.ring, lineWidth: 3.5) }
                .keyframeAnimator(initialValue: 0.0, trigger: pulled) { $0.offset(y: $1) } keyframes: { _ in
                    CubicKeyframe(5, duration: 0.12)
                    CubicKeyframe(-4, duration: 0.12)
                    CubicKeyframe(2, duration: 0.12)
                    CubicKeyframe(-1, duration: 0.12)
                    CubicKeyframe(0, duration: 0.195)
                }
                .padding(.bottom, 8)
            Text(mate.name).font(.look(25, .bold, like: .title2)).multilineTextAlignment(.center).lineLimit(2)
            if let said = mate.said { Text(said).font(.look(16, like: .callout)).multilineTextAlignment(.center) }
        }
        .foregroundStyle(.ink)
        .padding(.horizontal, 28)
        .dynamicTypeSize(...DynamicTypeSize.accessibility1)
        .accessibilityElement(children: .combine)
        .task(id: mate.rings && !still) {
            guard mate.rings, !still else { return }
            while (try? await Task.sleep(for: .seconds(1.5))) != nil { pulled += 1 }
        }
    }
}

// MARK: - Fingers

/// Every touch on the pictures. One view takes them all: what's under a finger moves away from it, and the videos would
/// keep theirs to themselves.
private struct Fingers: UIViewRepresentable {
    struct Pull {
        enum Step { case begins, goesOn, ends }
        let step: Step
        /// Where it is, how far it's come, how far since the last time, and how fast it goes, in points a second.
        let at, way, more, speed: Spot
        let fingers: Int
    }

    /// Where, and when the finger came down, in seconds: there may only be time for it later.
    let onTap: (Spot, Double) -> Void
    /// Whether there's anything to be held.
    let holds: (Spot) -> Bool
    let onHold: (Spot) -> Void
    let onPull: (Pull) -> Void
    /// That much larger since the last time, with what's there between the fingers.
    let onPinch: (Double, Spot) -> Void

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeUIView(context: Context) -> UIView {
        let view = Tapped()
        view.isMultipleTouchEnabled = true
        view.isAccessibilityElement = false
        view.accessibilityElementsHidden = true
        let by = context.coordinator
        view.onTap = { [unowned by] in by.fingers.onTap($0, $1) }
        let hold = UILongPressGestureRecognizer(target: by, action: #selector(Coordinator.held))
        let pull = UIPanGestureRecognizer(target: by, action: #selector(Coordinator.pulled))
        pull.maximumNumberOfTouches = 2
        let pinch = UIPinchGestureRecognizer(target: by, action: #selector(Coordinator.pinched))
        for touch in [hold, pull, pinch] as [UIGestureRecognizer] {
            touch.delegate = by
            view.addGestureRecognizer(touch)
        }
        return view
    }

    func updateUIView(_: UIView, context: Context) { context.coordinator.fingers = self }

    /// Finds the taps itself. A recogniser isn't ready yet for the second of two in a row if the iPhone is busy just then.
    final class Tapped: UIView {
        fileprivate var onTap: ((Spot, Double) -> Void)?
        private var down: Double?

        override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
            super.touchesBegan(touches, with: event)
            // Two fingers mean something else.
            down = event?.touches(for: self)?.count == 1 ? touches.first?.timestamp : nil
        }

        override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
            super.touchesEnded(touches, with: event)
            // And so does a finger that stays.
            guard let down, let touch = touches.first, touch.timestamp - down < 0.5 else { return }
            onTap?(Spot(touch.location(in: self)), down)
        }

        /// It pulls, holds or zooms.
        override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
            super.touchesCancelled(touches, with: event)
            down = nil
        }
    }

    @MainActor
    final class Coordinator: NSObject, UIGestureRecognizerDelegate {
        fileprivate var fingers: Fingers

        fileprivate init(_ fingers: Fingers) { self.fingers = fingers }

        @objc fileprivate func held(_ touch: UILongPressGestureRecognizer) {
            if touch.state == .began { fingers.onHold(Spot(touch.location(in: touch.view))) }
        }

        private var way = Spot.zero

        @objc fileprivate func pulled(_ touch: UIPanGestureRecognizer) {
            let step: Pull.Step
            switch touch.state {
            case .began: (step, way) = (.begins, .zero)
            case .changed: step = .goesOn
            case .ended, .cancelled, .failed: step = .ends
            default: return
            }
            let more = Spot(touch.translation(in: touch.view))
            touch.setTranslation(.zero, in: touch.view)
            way += more
            fingers.onPull(Pull(
                step: step, at: Spot(touch.location(in: touch.view)), way: way, more: more,
                speed: touch.state == .ended ? Spot(touch.velocity(in: touch.view)) : .zero, fingers: touch.numberOfTouches
            ))
        }

        @objc fileprivate func pinched(_ touch: UIPinchGestureRecognizer) {
            // With one finger gone there's no middle any more.
            guard touch.state == .changed, touch.numberOfTouches > 1 else { return }
            fingers.onPinch(touch.scale, Spot(touch.location(in: touch.view)))
            touch.scale = 1
        }

        /// A finger may also rest on something for a while before it pulls.
        func gestureRecognizerShouldBegin(_ one: UIGestureRecognizer) -> Bool {
            !(one is UILongPressGestureRecognizer) || fingers.holds(Spot(one.location(in: one.view)))
        }

        /// Two fingers zoom and look around at the same time.
        func gestureRecognizer(_ one: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool {
            one is UIPanGestureRecognizer && other is UIPinchGestureRecognizer || one is UIPinchGestureRecognizer && other is UIPanGestureRecognizer
        }
    }
}
