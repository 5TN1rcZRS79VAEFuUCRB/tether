import LiveKit
import SwiftUI

/// Everybody in a call, and what somebody shares, on the whole display. However they're shown, each of them is one and the
/// same view, that goes on from where it was: between the line and the pictures, and on to the shared screen that has the
/// display to itself. (Android's is in ui/CallScreen.kt.)
struct Everybody: View {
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
    let mates: [CallMate]
    /// What somebody shares, and whether it has the display to itself.
    let screen: Tile?
    let full: Bool
    let around: Around
    /// Only the notes are there.
    let quiet: Bool
    /// Somewhere on the pictures, once.
    let onTap: (Spot) -> Void
    /// What's shared gets the whole display, or gives it back.
    let onFull: (Tile?) -> Void
    /// Film with the other camera.
    let onTurn: () -> Void
    @Environment(\.still) private var still
    @Environment(\.scenePhase) private var phase
    @Environment(\.verticalSizeClass) private var high
    @State private var kept = Kept()
    /// What's there to see: what should be, since everybody has been told.
    @State private var shown: Now?
    /// Whoever has just left, and how it was when a screen was still shared: for a moment there's something to see of that.
    @State private(set) var left: [One] = []
    @State private var ended: Now?

    var page: CallPage { call.page }

    /// What goes on in it by itself.
    @MainActor
    private final class Kept {
        let voices = Voices()
        var taps = Taps()
        /// What there should be to see, if nobody has been told yet.
        var next: Now?
        /// Since when the page has been there.
        let since = Date.now
        /// What a finger has taken.
        var takes: Takes?
    }

    private enum Takes {
        /// You, with your upper left corner there when it began.
        case you(Spot)
        /// Somebody on the line, with their middle that far from it.
        case mate(String, Spot)
        /// What's looked at from close up, if it is.
        case near
        /// The shared screen, off the display.
        case screen
    }

    var body: some View {
        GeometryReader { area in
            let now = Now(self, area.size)
            ZStack(alignment: .topLeading) {
                // While the display turns, this goes as far as that does, beyond the page.
                ZStack {
                    Color.ground
                    Color.black.opacity(full ? 1 : 0).animation(.easeInOut(duration: 0.25), value: full)
                }
                .padding([.trailing, .bottom], -1000)
                .zIndex(-2)
                if let shown { everything(shown) }
            }
            .onChange(of: now, initial: true) { told($1) }
        }
        .task(id: left.map(\.id) + (ended == nil ? [] : [CallPage.shared])) {
            guard !left.isEmpty || ended != nil, (try? await Task.sleep(for: .seconds(1.5))) != nil else { return }
            (left, ended) = ([], nil)
        }
        .task(id: Voices.Hearing(call: ObjectIdentifier(call), still: still, hidden: phase == .background)) {
            // While something moves, it asks before each picture.
            while phase != .background, (try? await Task.sleep(for: .milliseconds(30))) != nil {
                guard let people = page.people else { continue }
                if still {
                    if kept.voices.shine(call, page.setLoud) { people.wake(still: true) }
                } else if !people.awake, kept.voices.hear(call, page.setLoud) { people.wake() }
            }
        }
        .task(id: mates.first(where: \.rings).map { still ? "" : $0.id }) {
            guard !still, let rung = mates.first(where: \.rings) else { return }
            while (try? await Task.sleep(for: .seconds(1.5))) != nil { page.pull(at: rung.id) }
        }
    }

    // MARK: Who's where

    /// Who there is to see, how, and where each belongs.
    struct Now: Equatable {
        let way: CallWay
        let size: CGSize
        /// The others, and you at the end.
        let mates: [CallMate]
        let shapes: [String: Double]
        /// What somebody shares. There's only room for it once it's known how much it needs: then it's this screen, and that
        /// one of them shares it.
        let shared: Tile?
        let screen: Tile?
        let sharer: Int?
        let still: Bool
        /// There's nothing to see of anybody else yet: you see yourself, and whom you're calling.
        let waits: Bool
        /// How much of the display is taken at its upper edge and at its lower one.
        let above: Double
        let below: Double
        /// Where the pictures are.
        private(set) var places: CallPanes?
        /// Where everybody is on the line, and the room for that.
        private(set) var seats: [Line.Seat] = []
        private(set) var room = CGRect.zero
        /// And what's shared, if that's by itself.
        private(set) var home: CGRect?

        /// How high the line is under a shared screen, and the words between the two.
        private static let strip = 122.0
        static let row = 44.0

        @MainActor
        init(_ page: Everybody, _ size: CGSize) {
            let (around, quiet, cameras) = (page.around, page.quiet, page.call.cameras)
            (self.size, still, mates, shapes) = (size, page.still, page.mates, cameras.shapes)
            func shape(_ mate: CallMate) -> Double? { cameras.shapes[mate.eye] }
            shared = page.screen
            let known = page.screen.flatMap { page.full || cameras.shapes[$0.id] != nil ? $0 : nil }
            way = page.full ? .full : cameras.pictures ? .pictures : known == nil ? .line : .strip
            let others = mates.dropLast()
            waits = way == .pictures && others.allSatisfy { shape($0) == nil }
            sharer = waits ? nil : known.flatMap { screen in others.firstIndex { $0.tile?.identity == screen.identity } }
            screen = way == .pictures && sharer == nil ? nil : known
            above = (quiet ? around.clear.top + 4 : around.head + 6) + around.notes
            below = quiet ? max(around.clear.bottom - 8, 12) : around.foot + 6
            // What's between the head and the buttons, where there are no pictures under them.
            let top = around.head + around.notes
            room = CGRect(
                x: around.clear.leading, y: top, width: max(size.width - around.clear.leading - around.clear.trailing, 1),
                height: max(size.height - around.foot - top, 1)
            )
            let yours = mates.last.flatMap(shape)
            let wide = screen.flatMap { cameras.shapes[$0.id] } ?? 9 / 16
            switch way {
            case .pictures:
                let seen = waits ? [] : others
                places = callPanes(
                    people: CallPeople(
                        others: seen.map(shape), you: yours,
                        large: seen.firstIndex { $0.tile != nil && $0.tile?.id == page.page.large }.map(UInt32.init),
                        sharer: sharer.map(UInt32.init), screen: wide, right: page.page.right, low: page.page.low
                    ),
                    display: CallDisplay(
                        width: size.width, height: size.height, top: around.clear.top, left: around.clear.leading,
                        right: around.clear.trailing, head: above, foot: below
                    )
                )
            case .line:
                seats = Seats.inCall(mates.count, mine: yours, size: Spot(room.width, room.height))
            case .strip:
                // It gets the room. On a phone that's on its side there's none left for anything else.
                let beside = page.high == .compact
                let (under, over) = room.divided(atDistance: beside ? 0 : Self.strip, from: .maxYEdge)
                if !beside { seats = Seats.strip(mates.count, mine: yours, size: Spot(under.width, under.height)) }
                var box = over.insetBy(dx: 8, dy: 0)
                box.size.height = max(box.height - (beside ? 0 : Self.row + 9), 1)
                (room, home) = (under, fitting(wide, box))
            case .full:
                home = fitting(wide, CGRect(origin: .zero, size: size))
            }
            for at in seats.indices { seats[at].at += Spot(room.minX, room.minY) }
        }

        /// Who has a picture among those.
        var seen: [CallMate] { waits ? [mates.last].compactMap { $0 } : mates }

        /// Whom you're calling: in a small round picture over your own.
        var called: CallMate? { waits ? mates.first { !$0.you } : nil }
        var calledAt: CGRect { CGRect(x: (size.width - 99) / 2, y: above, width: 99, height: 99) }

        /// With only one thing to look at there's nothing to choose from.
        var choice: Bool { mates.dropLast().filter { shapes[$0.eye] != nil }.count + (screen == nil ? 0 : 1) > 1 }

        /// Whoever has the display to themselves can be looked at more closely; or that screen.
        var near: CallPage.Near? {
            if let home {
                // On the whole display there's room beside it.
                let all = CGRect(origin: .zero, size: size)
                if way == .full { return CallPage.Near(id: CallPage.shared, picture: home, box: all) }
                return CallPage.Near(id: CallPage.shared, picture: CGRect(origin: .zero, size: home.size), box: home)
            }
            guard let places, let at = waits ? 0 : places.beyond.map(Int.init), let shape = shapes[seen[at].eye] else { return nil }
            let pane = places.people[at]
            let box = CGRect(x: pane.x, y: pane.y, width: pane.width, height: pane.height)
            return CallPage.Near(id: seen[at].id, picture: covering(shape, box.size), box: box)
        }

        func mate(_ id: String) -> CallMate? { mates.first { $0.id == id } }

        var everybody: [One] { mates.map { One(mate: $0, now: self) } }

        /// Where somebody's picture belongs, and where they belong on the line.
        func pane(of id: String) -> CallPane? {
            guard let places, let at = seen.firstIndex(where: { $0.id == id }) else { return nil }
            return places.people[at]
        }

        func seat(of id: String) -> Line.Seat? { zip(mates, seats).first { $0.0.id == id }?.1 }

        /// What there's to see of what their camera sees, and how high that is for its width.
        @MainActor func film(of id: String) -> (Tile, Double)? {
            guard let mate = mate(id), let tile = mate.tile, tile.shows, let shape = shapes[mate.eye] else { return nil }
            return (tile, shape)
        }
    }

    /// One of them, as it is now; or as it was when they left.
    struct One: Identifiable {
        let mate: CallMate
        let now: Now
        var leaves = false

        var id: String { mate.id }
        var pane: CallPane? { now.pane(of: id) }
        var seat: Line.Seat? { now.seat(of: id) }
    }

    /// While the system begins to turn the display, it would also move the videos by itself, from where they were to where
    /// they're told to be by then. So that has to wait until it has begun.
    private func told(_ now: Now) {
        kept.next = now
        guard shown != nil, UIView.inheritedAnimationDuration > 0 else { return next() }
        DispatchQueue.main.async { next(turns: true) }
    }

    private func next(turns: Bool = false) {
        guard let now = kept.next else { return }
        kept.next = nil
        set(now, turns: turns)
    }

    private func set(_ now: Now, turns: Bool) {
        // How high the head and the buttons are is only known once they've been there.
        let new = Date.now.timeIntervalSince(kept.since) < 0.15
        page.lies(on: now.size, turns: turns && !now.still)
        leave(now, atOnce: now.still || new)
        for id in page.lasts.keys where now.film(of: id) != nil || now.mate(id) == nil && !left.contains(where: { $0.id == id }) {
            page.lasts[id] = nil
        }
        for mate in now.mates where now.film(of: mate.id) == nil && !now.still {
            guard let (tile, shape) = shown?.film(of: mate.id), let home = page.pose(mate.id)?.home.place.size else { continue }
            page.lasts[mate.id] = .init(tile: tile, shape: shape, home: home)
        }
        let from = page.over(now.way)
        page.zoom(now.near, still: now.still)
        switch now.way {
        case .pictures:
            guard let places = now.places else { break }
            let (shared, called) = (now.sharer.map { now.mates[$0].hue }, now.called)
            page.pictures.stage.set(
                size: Spot(now.size.width, now.size.height),
                who: now.seen.map { ($0.id, $0.hue) } + [shared].compactMap { $0 }.map { (CallPage.shared, $0) }, places: places,
                called: called.map { .init(id: $0.id, hue: $0.hue, home: Pose(place: now.calledAt, face: 86, ring: 3.5, round: 1)) },
                low: now.size.height - now.below + 2, still: now.still, atOnce: new, from: from
            )
        case .line, .strip:
            let line = now.way == .line ? page.line.line : page.strip.line
            // Nobody is on it where there's no room for it.
            if now.seats.isEmpty { page.rest() }
            line.set(
                sides: now.room.minX...now.room.maxX,
                people: zip(now.mates, now.seats).map { (Line.Tied(id: $0.id, hue: $0.hue, away: $0.away), $1) }, calm: now.still, atOnce: new,
                from: from
            )
            // Tether only comes into sight with the page: then nobody has to grow.
            if new, UIApplication.shared.applicationState != .active { line.settle() }
            // Somebody has just come, or you have.
            for mate in now.mates where !mate.away && shown?.way == now.way {
                if shown?.mate(mate.id)?.away != false { line.pluck(mate.id, power: 330) }
            }
        case .full: break
        }
        if let home = now.home { page.screen.belongs(home, corner: now.way == .strip ? 14 : 0, still: now.still, atOnce: new) }
        kept.voices.follow(now.mates, still: now.still, page.setLoud)
        page.people?.hears = { [weak call, voices = kept.voices] in call.map { voices.hear($0, $0.page.setLoud) } ?? false }
        page.people?.wake(still: now.still)
        shown = now
    }

    /// Who was there until now and isn't any more; and so for a shared screen.
    private func leave(_ now: Now, atOnce: Bool) {
        guard let shown, !atOnce else { return (left, ended) = ([], nil) }
        let new = shown.mates.filter { now.mate($0.id) == nil }.map { One(mate: $0, now: shown, leaves: true) }
        left = left.filter { now.mate($0.id) == nil } + new
        let ends = shown.shared != nil && now.shared == nil
        ended = now.shared != nil ? nil : ends ? shown : ended
        if now.way == shown.way { for id in new.map(\.id) + (ends ? [CallPage.shared] : []) { page.leaves(id) } }
    }

    // MARK: What there's to see

    @ViewBuilder
    private func everything(_ shown: Now) -> some View {
        ForEach(shown.everybody + left) { one in
            Somebody(
                page: page, way: shown.way, mate: one.mate, shape: one.now.shapes[one.mate.eye], last: page.lasts[one.id],
                leaves: one.leaves, read: one.leaves ? nil : read(one.mate, shown)
            )
            .modifier(Centred(display: page.display))
            .allowsHitTesting(false)
        }
        // Over those who are as far in front.
        if let now = shown.shared == nil ? ended : shown, let screen = now.shared {
            SharedScreen(
                page: page, way: shown.way, tile: screen, shape: now.shapes[screen.id], hue: now.sharer.map { now.mates[$0].hue },
                display: shown.size, leaves: shown.shared == nil, read: shown.screen.map { read($0, shown) }
            )
            .modifier(Centred(display: page.display))
            .allowsHitTesting(false)
            .transition(.leaves)
        }
        switch shown.way {
        case .pictures: aroundPictures(shown)
        case .line: lineLayer(page.line, shown)
        case .strip:
            lineLayer(page.strip, shown)
            if let screen = shown.screen, let home = shown.home {
                BesideScreen(call: call, tile: screen, home: home, room: shown.room, alone: shown.seats.isEmpty) { onFull(screen) }
                    .modifier(Centred(display: page.display)).zIndex(7).transition(.leaves)
            }
        case .full: EmptyView()
        }
        Fingers(display: page.display) { tap($0, at: $1, shown) } holds: { held($0, shown) != nil } onHold: { hold($0, shown) } onPull: {
            pull($0, shown)
        } onPinch: { pinch($0, at: $1, shown) }
        .frame(width: shown.size.width, height: shown.size.height)
        .zIndex(6.5)
        Clock(moves: page.moves(shown.way) + [page.display])
    }

    private func lineLayer(_ motion: Motion, _ shown: Now) -> some View {
        LineLayer(page: page, motion: motion, shown: shown, left: left, display: page.display, onTurn: onTurn)
            .modifier(Centred(display: page.display, size: shown.size)).zIndex(6).transition(.leaves)
    }

    // MARK: Touches

    /// One tap changes what's over the pictures. The second one takes that back.
    private func tapped(_ on: String, _ spot: Spot, at time: Double, twice: () -> Void) {
        let second = kept.taps.second(on: on, now: time)
        onTap(spot)
        if second { twice() }
    }

    private func tap(_ spot: Spot, at time: Double, _ shown: Now) {
        switch shown.way {
        case .pictures:
            tapPicture(spot, at: time, shown)
        case .line, .strip:
            if let mate = line(shown)?.under(spot).flatMap(shown.mate) { return tapOnLine(mate, spot, shown) }
            // Once by itself does nothing there.
            if shown.home?.contains(spot.point) == true, kept.taps.second(on: CallPage.shared, now: time) { zoomTwice(spot, shown) }
        case .full:
            tapped(CallPage.shared, spot, at: time) { zoomTwice(spot, shown) }
        }
    }

    private func tapPicture(_ spot: Spot, at time: Double, _ shown: Now) {
        guard let pane = page.pictures.stage.under(spot) else { return onTap(spot) }
        if let screen = shown.screen, pane.id == CallPage.shared {
            if pane.kind == .small { page.large = nil } else { tapped(pane.id, spot, at: time) { onFull(screen) } }
            return
        }
        guard let mate = shown.mate(pane.id), !mate.you else {
            let turn = turning(pane.kind, pane.place, above: shown.above, below: shown.below)
            if !quiet, shown.shapes[CallMate.yours] != nil, turn?.contains(spot.point) == true { onTurn() } else { onTap(spot) }
            return
        }
        switch pane.kind {
        case .small:
            large(mate, .small)
        case .round:
            if sounds(mate.id).isEmpty { onTap(spot) } else { ask(mate.id) }
        case .filling, .whole:
            tapped(pane.id, spot, at: time) { if shown.choice { large(mate, pane.kind) } else { zoomTwice(spot, shown) } }
        }
    }

    private func tapOnLine(_ mate: CallMate, _ spot: Spot, _ shown: Now) {
        if mate.you, shown.way == .line, shown.shapes[mate.eye] != nil, let place = page.pose(mate.id)?.now.place,
           turning(.small, place, above: 0, below: 0)?.contains(spot.point) == true { return onTurn() }
        pluck(mate, shown)
    }

    /// It pulls at the line, and how loud they are can be set for everybody.
    private func pluck(_ mate: CallMate, _ shown: Now) {
        line(shown)?.pluck(mate.id, power: 330)
        page.people?.wake(still: still)
        ask(mate.id)
    }

    private func line(_ shown: Now) -> Line? {
        switch shown.way {
        case .line: page.line.line
        case .strip: page.strip.line
        case .pictures, .full: nil
        }
    }

    /// What can be turned up or down of whoever is there, or shares that screen.
    func sounds(_ id: String) -> [Tile] {
        (id == CallPage.shared ? screen : mates.first { $0.id == id }?.tile).map { call.tiles.sounds(from: $0) } ?? []
    }

    /// Who's there, if how loud they are can be set.
    private func held(_ spot: Spot, _ shown: Now) -> String? {
        let id = shown.way == .pictures ? page.pictures.stage.under(spot)?.id : line(shown)?.under(spot)
        return id.flatMap { sounds($0).isEmpty ? nil : $0 }
    }

    private func hold(_ spot: Spot, _ shown: Now) {
        guard let id = held(spot, shown) else { return }
        // On a large picture, where it's held.
        let kind = shown.way == .pictures ? page.pictures.stage.pane(id)?.kind : nil
        let there = kind == .filling || kind == .whole
        ask(id, there ? CGRect(x: spot.x - 10, y: spot.y - 10, width: 20, height: 20) : nil)
    }

    private func ask(_ id: String, _ spot: CGRect? = nil) {
        guard let first = sounds(id).first, let place = spot ?? page.pose(id)?.home.place else { return }
        page.ask(first, beside: place)
    }

    /// Somebody gets the display, or everybody is there again.
    func large(_ mate: CallMate, _ kind: PaneKind) { page.large = kind == .whole ? nil : mate.tile?.id }

    /// While you're small, you can be put into another corner; whoever is pulled at on the line takes the others along; the
    /// shared screen can be pulled off the display; and whoever is alone can be looked at from close up.
    private func pull(_ pull: Fingers.Pull, _ shown: Now) {
        if pull.step == .begins { kept.takes = takes(pull, shown) }
        let ends = pull.step == .ends
        switch kept.takes {
        case .you(let from):
            let stage = page.pictures.stage
            guard let pane = stage.pane(CallMate.yours) else { break }
            if ends {
                // Where it would be a moment later.
                let middle = pane.middle + pull.speed * 0.12
                stage.release(pane.id, speed: pull.speed)
                (page.right, page.low) = (middle.x > shown.size.width / 2, middle.y > shown.size.height / 2)
            } else {
                stage.hold(pane.id, at: from + pull.way)
            }
            page.pictures.wake(still: still)
        case .mate(let id, let off):
            line(shown)?.hold(id, at: ends ? nil : pull.at + off)
            page.people?.wake()
        case .near:
            guard let near = shown.near, page.zoom(of: near.id).zoomed || pull.fingers > 1 else { break }
            page.zoom(near.id) { $0.to($0.scale, at: .zero, picture: near.picture, box: near.box.size, pan: pull.more) }
        case .screen:
            guard ends else { return page.screen.pull(pull.more) }
            let far = page.screen.pulled.y
            page.screen.letGo(pull.speed)
            if far > 100 || pull.speed.y > 900 { onFull(nil) }
        case nil: break
        }
        if ends { kept.takes = nil }
    }

    private func takes(_ pull: Fingers.Pull, _ shown: Now) -> Takes {
        let from = pull.at - pull.way
        switch shown.way {
        case .pictures:
            guard let pane = page.pictures.stage.under(from), pane.id == CallMate.yours else { return .near }
            return pane.kind == .small || pane.kind == .round ? .you(Spot(pane.place.origin)) : .near
        case .line, .strip:
            guard !still, let line = line(shown), let id = line.under(from), let knot = line.knot(id) else { return .near }
            return .mate(id, knot.at - from)
        case .full:
            let down = pull.way.y > abs(pull.way.x) * 1.5
            return down && pull.fingers == 1 && !page.zoom(of: CallPage.shared).zoomed ? .screen : .near
        }
    }

    private func pinch(_ more: Double, at spot: Spot, _ shown: Now) {
        switch kept.takes {
        case .near?, nil: break
        default: return
        }
        guard let near = shown.near, near.box.contains(spot.point) else { return }
        page.zoom(near.id) { $0.to($0.scale * more, at: spot - near.middle, picture: near.picture, box: near.box.size) }
    }

    private func zoomTwice(_ spot: Spot, _ shown: Now) {
        guard let near = shown.near else { return }
        withAnimation(still ? nil : .spring(response: 0.36, dampingFraction: 0.86)) {
            page.zoom(near.id) { $0.twice(at: spot - near.middle, picture: near.picture, box: near.box.size) }
        }
    }

    // MARK: For a screen reader

    /// Whoever has it read out has the buttons there all the time: a tap on somebody makes them large, if there's a choice.
    private func read(_ mate: CallMate, _ shown: Now) -> Read {
        let kind = shown.way == .pictures ? page.pictures.stage.pane(mate.id)?.kind : nil
        let loud = !sounds(mate.id).isEmpty
        let larger = !mate.you && kind != nil && (kind == .small || kind != .round && shown.choice)
        return Read(
            name: mate.name, state: mate.state, picture: shown.way == .pictures,
            does: larger ? kind == .whole ? "Shows everybody" : "Shows them large" : loud ? "Changes the volume" : nil,
            act: { if larger, let kind { large(mate, kind) } else if kind == nil { pluck(mate, shown) } else { ask(mate.id) } },
            volume: loud ? { ask(mate.id) } : nil
        )
    }

    private func read(_ screen: Tile, _ shown: Now) -> Read {
        let small = shown.way == .pictures && page.pictures.stage.pane(CallPage.shared)?.kind == .small
        return Read(
            name: screen.name, picture: shown.way == .pictures,
            does: shown.way == .full ? nil : small ? "Shows everybody" : "Shows it on the whole display",
            act: { if small { page.large = nil } else { onFull(screen) } },
            volume: shown.way != .pictures || sounds(CallPage.shared).isEmpty ? nil : { ask(CallPage.shared) }
        )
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

extension AnyTransition {
    /// What belongs to one way of showing everybody is there at once in that way, and fades once there's another one.
    static var leaves: AnyTransition { .asymmetric(insertion: .identity, removal: .opacity.animation(.easeOut(duration: 0.15))) }

    /// It comes softly and goes like that: also where one thing takes another one's place.
    static var fades: AnyTransition { .opacity.animation(.easeOut(duration: 0.2)) }
}

/// What a screen reader says about a picture, and what a tap on it does, if it does anything.
struct Read: View {
    let name: String
    var state = ""
    /// It's one among others, not somebody on the line.
    let picture: Bool
    let does: String?
    let act: () -> Void
    /// Sets how loud they are.
    var volume: (() -> Void)?

    var body: some View {
        if let does {
            words.accessibilityHint(does).accessibilityAddTraits(.isButton).accessibilityAction { act() }
        } else {
            words
        }
    }

    private var words: some View {
        Color.clear
            .accessibilityElement()
            .accessibilityLabel(name)
            .accessibilityValue(state)
            .accessibilityActions { if let volume { Button("Volume", action: volume) } }
            .accessibilityIdentifier(picture ? "picture of \(name)" : "")
    }
}

// MARK: - While the display turns

/// Everybody stays where they are from the middle of the display, while the system lets that turn.
struct Centred: ViewModifier {
    let display: Display
    /// What it was drawn for. None: it always goes by how large the display will be.
    var size: CGSize?

    func body(content: Content) -> some View {
        let places = display.places
        let off = display.off(size ?? display.size)
        content.offset(x: off.x, y: off.y).animation(nil, value: places)
    }
}

/// A drawing all over the page. While the display turns it goes on beyond that: somebody may still be there.
struct Drawing<Symbols: View>: View {
    let display: Display
    let size: CGSize
    let draw: @MainActor (GraphicsContext) -> Void
    @ViewBuilder var symbols: () -> Symbols

    var body: some View {
        let edge = display.edge
        Canvas { context, _ in
            context.translateBy(x: edge.x, y: edge.y)
            draw(context)
        } symbols: { symbols() }
        .frame(width: size.width + 2 * edge.x, height: size.height + 2 * edge.y)
        .padding(.horizontal, -edge.x)
        .padding(.vertical, -edge.y)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}

extension Drawing where Symbols == EmptyView {
    init(display: Display, size: CGSize, draw: @escaping @MainActor (GraphicsContext) -> Void) {
        self.init(display: display, size: size, draw: draw) { EmptyView() }
    }
}

// MARK: - One of them

/// The edge of somebody's picture: round, or with corners, each as round as it is.
struct Edge: InsettableShape {
    /// How round its corners are, the upper left one first, and on from there to the right.
    var corners = SIMD4<Double>.zero
    var round = 0.0
    /// That's what's seen instead, and not what's in there.
    var window: CGRect?
    private var inset = 0.0

    init(_ pose: Pose) { (corners, round) = (pose.cut, pose.round) }

    init(window: CGRect? = nil) { self.window = window }

    func path(in room: CGRect) -> Path {
        if let window { return Path(window) }
        let area = room.insetBy(dx: inset, dy: inset)
        if round == 1 { return Path(ellipseIn: area) }
        let cut = pointwiseMax(corners - inset, .zero)
        if cut == SIMD4(repeating: cut[0]) { return Path(roundedRect: area, cornerRadius: cut[0], style: round == 0 ? .continuous : .circular) }
        return Path(
            roundedRect: area, cornerRadii: RectangleCornerRadii(topLeading: cut[0], bottomLeading: cut[3], bottomTrailing: cut[2], topTrailing: cut[1]),
            style: .circular
        )
    }

    func inset(by more: CGFloat) -> Edge {
        var edge = self
        edge.inset += more
        return edge
    }
}

/// Whatever is at a place on the page just now, with its ring and its shadow.
private struct Placed: ViewModifier {
    let pose: Pose
    let hue: Hue
    /// The edge is round, or has corners, but for where the line draws those.
    let edge: Edge
    /// Not there yet: with dots.
    var dots = false
    /// None: there's nothing to do with it any more.
    let read: Read?
    /// It's to be seen in this way.
    let seen: Bool

    func body(content: Content) -> some View {
        content
            .frame(width: pose.place.width, height: pose.place.height)
            .clipShape(edge)
            .overlay { if pose.ring > 0.1, min(pose.place.width, pose.place.height) > pose.ring { ring } }
            .background {
                if pose.lift > 0.1 { edge.fill(.black).shadow(color: .black.opacity(0.4), radius: pose.lift, y: pose.lift * 3 / 8) }
            }
            // A camera sees more than there's room for: the reader's frame is only round what's seen of that. And before it's
            // moved, as a reader looks for it where it's drawn.
            .accessibilityHidden(true)
            .overlay { if seen { read } }
            .scaleEffect(max(pose.scale, 0.001))
            .opacity(pose.there)
            .animation(.easeOut(duration: 0.15)) { $0.opacity(seen ? 1 : 0) }
            .offset(x: pose.place.minX, y: pose.place.minY)
    }

    private var ring: some View {
        ZStack {
            if dots {
                let style = StrokeStyle(lineWidth: pose.ring * 0.8, lineCap: .round, dash: [0.1, pose.ring * 2.2])
                edge.inset(by: pose.ring / 2).stroke(hue.ring, style: style).opacity(0.6).transition(.fades)
            } else {
                edge.strokeBorder(hue.ring, lineWidth: pose.ring).transition(.fades)
            }
        }
    }
}

private extension Pose {
    /// In whole pixels from one edge to the other, so that nothing is missing at the side of the display.
    func whole(_ scale: Double) -> Pose {
        func pixel(_ at: Double) -> Double { (at * scale).rounded() / scale }
        let (left, top) = (pixel(place.minX), pixel(place.minY))
        var pose = self
        pose.place = CGRect(x: left, y: top, width: max(pixel(place.maxX) - left, 1 / scale), height: max(pixel(place.maxY) - top, 1 / scale))
        return pose
    }
}

/// Somebody, wherever they are just now: what their camera sees, or their face.
private struct Somebody: View {
    let page: CallPage
    let way: CallWay
    let mate: CallMate
    /// How high what their camera sees is for its width. None: there's nothing to see of it.
    let shape: Double?
    let last: CallPage.Last?
    let leaves: Bool
    let read: Read?
    @State private var begun: Begun
    /// You know who you are, and mostly your camera is there in a moment.
    @State private var soon: Bool
    /// They haven't been to be seen for a moment: nobody misses what their camera sees.
    @State private var gone = false
    @Environment(\.displayScale) private var scale

    init(page: CallPage, way: CallWay, mate: CallMate, shape: Double?, last: CallPage.Last?, leaves: Bool, read: Read?) {
        (self.page, self.way, self.mate, self.shape, self.last) = (page, way, mate, shape, last)
        (self.leaves, self.read) = (leaves, read)
        // There may be a picture from when it was last on the display.
        let begun = mate.tile?.hasPicture == true
        _begun = State(initialValue: Begun(begun ? mate.tile?.film : nil))
        _soon = State(initialValue: mate.you && shape != nil && !begun)
    }

    var body: some View {
        // It's somewhere else with each of these.
        let places = page.places(way)
        if let (now, home, seen) = page.pose(mate.id) {
            let pose = way == .pictures && now.large ? now.whole(scale) : now
            ZStack {
                mate.hue.low
                if pose.round > 0 { Color.ground.opacity(pose.round) }
                film(pose.place.size, home.place.size, seen).zIndex(last == nil ? 0 : 1)
                face(pose.face, home.face)
            }
            .modifier(Placed(
                pose: pose, hue: mate.hue, edge: page.painted(mate.id) ? Edge() : Edge(pose), dots: mate.away && way != .pictures, read: read,
                seen: seen
            ))
            .animation(nil, value: places)
            .task(id: seen) {
                if seen { gone = false } else if (try? await Task.sleep(for: .seconds(0.5))) != nil { gone = true }
            }
            .task { if soon, (try? await Task.sleep(for: .seconds(1.5))) != nil { soon = false } }
            .task(id: last?.tile.film) { if last != nil, (try? await Task.sleep(for: .seconds(0.3))) != nil { page.lasts[mate.id] = nil } }
            .zIndex(page.depth(mate.id, leaves: leaves))
        }
    }

    /// There from the moment on that the camera is on, so that there's something to see as soon as there's room for it.
    @ViewBuilder
    private func film(_ now: CGSize, _ home: CGSize, _ seen: Bool) -> some View {
        if let tile = last?.tile ?? mate.tile, tile.shows, !gone {
            let (zoom, shape) = (page.zoom(of: mate.id), last?.shape ?? shape)
            Covering(shape: shape ?? Eyes.upright, now: now, home: last?.home ?? home) { size in
                Moving(tile: tile, size: size, enlarged: zoom.scale, told: seen && shape != nil, begun: begun).equatable()
            }
            .scaleEffect(zoom.scale)
            .offset(x: zoom.offset.x, y: zoom.offset.y)
            .opacity(shape == nil ? 0 : 1)
            .animation(.easeOut(duration: 0.2)) { $0.opacity(last == nil ? 1 : 0) }
            // Another camera, or the same one after it was off: from the beginning.
            .id(tile.film)
        }
    }

    /// Until the first picture of their camera is there.
    private func face(_ now: Double, _ home: Double) -> some View {
        let covered = shape != nil && mate.tile?.shows == true && (soon || begun.film == mate.tile?.film)
        // Whom you call is seen in their colours over your own picture.
        let pale = mate.pale && way != .pictures
        return Avatar(name: mate.called, size: home, picture: mate.picture)
            .scaleEffect(now / home)
            .animation(.easeOut(duration: 0.2)) { $0.saturation(pale ? 0.15 : 1).opacity(pale ? 0.5 : 1) }
            .animation(covered ? .easeOut(duration: 0.2) : nil) { $0.opacity(covered ? 0 : 1) }
    }
}

/// What somebody shares: among everybody's pictures, or small beside somebody large; over the line; or by itself. It's there
/// before there's room for it, so that its first picture isn't missed: a screen on which nothing changes sends one a second.
private struct SharedScreen: View {
    let page: CallPage
    let way: CallWay
    let tile: Tile
    /// How high it is for its width.
    let shape: Double?
    /// Whose it is.
    let hue: Hue?
    let display: CGSize
    let leaves: Bool
    let read: Read?
    @State private var begun: Begun
    @Environment(AppModel.self) private var model
    @Environment(\.displayScale) private var scale

    init(page: CallPage, way: CallWay, tile: Tile, shape: Double?, hue: Hue?, display: CGSize, leaves: Bool, read: Read?) {
        (self.page, self.way, self.tile, self.shape) = (page, way, tile, shape)
        (self.hue, self.display, self.leaves, self.read) = (hue, display, leaves, read)
        _begun = State(initialValue: Begun(tile.hasPicture ? tile.film : nil))
    }

    var body: some View {
        let places = page.places(way)
        let shape = shape ?? 9 / 16
        // It's nowhere yet, or not any more: as large as it's probably going to be, and not to be seen.
        let nowhere = Pose(place: CGRect(x: 0, y: 0, width: display.width, height: display.width * shape), there: 0)
        let (now, home, there) = page.pose(CallPage.shared) ?? (nowhere, nowhere, false)
        // Until then it would only be black, and so it is if there should have been a picture by now.
        let seen = there && (begun.film == tile.film || tile.shape == nil)
        let pose = way == .pictures && now.large ? now.whole(scale) : now
        let zoom = page.zoom(of: CallPage.shared)
        ZStack {
            Color.black
            if tile.shows {
                Covering(shape: shape, now: pose.place.size, home: home.place.size) { size in
                    Moving(tile: tile, size: size, enlarged: zoom.scale, told: there, begun: begun).equatable()
                }
                .scaleEffect(zoom.scale)
                .offset(x: zoom.offset.x, y: zoom.offset.y)
                .id(tile.film)
            } else {
                missing(pose.place.size)
            }
        }
        .modifier(Placed(pose: pose, hue: hue ?? Hues.of(tile.owner), edge: edge(pose, zoom), read: read, seen: seen))
        .animation(nil, value: places)
        .zIndex(page.depth(CallPage.shared, leaves: leaves))
    }

    /// Once it has the display to itself, somebody may look at it from so close that it's larger than its place.
    private func edge(_ pose: Pose, _ zoom: Zoom) -> Edge {
        if way == .full, zoom.zoomed || page.screen.rests {
            return Edge(window: CGRect(x: -pose.place.minX, y: -pose.place.minY, width: display.width, height: display.height))
        }
        return page.painted(CallPage.shared) ? Edge() : Edge(pose)
    }

    private func missing(_ size: CGSize) -> some View {
        VStack(spacing: 10) {
            Avatar(name: tile.owner, size: min(faceIn(.small, size), 72), picture: model.picture(tile.userId))
            if tile.undecryptable, size.width > 120 { Text("Can't decrypt").font(.look(13, .semibold, like: .footnote)).foregroundStyle(.bad) }
        }
    }
}

// MARK: - What a camera sees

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

/// Of which video the first picture is there.
@MainActor @Observable
private final class Begun: Equatable {
    var film: ObjectIdentifier?

    init(_ film: ObjectIdentifier?) { self.film = film }

    nonisolated static func == (a: Begun, b: Begun) -> Bool { a === b }
}

/// The video itself. LiveKit's view is told anew each time this is looked at, so that's only when something about it is
/// different.
private struct Moving: View, Equatable {
    let tile: Tile
    let size: CGSize
    /// How much of that is zoomed in on.
    let enlarged: Double
    /// Somebody sees it, and not only the phone, so that it's there in time.
    let told: Bool
    let begun: Begun?

    var body: some View {
        ZStack {
            #if DEBUG
            if let still = tile.still { Image(uiImage: still).resizable().onAppear { begun?.film = ObjectIdentifier(still) } }
            #endif
            if let video = tile.video {
                SwiftUIVideoView(
                    video, layoutMode: .fill, mirrorMode: tile.local && !tile.screen ? .auto : .off,
                    isRendering: Binding { false } set: { [begun] in if $0 { begun?.film = ObjectIdentifier(video) } }
                )
                .shows(video, fit: false, told: told)
                .environment(\.enlarged, enlarged)
            }
        }
        .frame(width: size.width, height: size.height)
    }
}

@MainActor
private extension Tile {
    /// Which video it is.
    var film: ObjectIdentifier? {
        #if DEBUG
        if let still { return ObjectIdentifier(still) }
        #endif
        return video.map { ObjectIdentifier($0) }
    }

    /// There's one already, without waiting for it.
    var hasPicture: Bool {
        #if DEBUG
        if still != nil { return true }
        #endif
        return video?.videoFrame != nil
    }
}

// MARK: - Fingers

/// Every touch on the pictures. One view takes them all: what's under a finger moves away from it, and the videos would
/// keep theirs to themselves.
private struct Fingers: UIViewRepresentable {
    struct Pull {
        enum Step { case begins, goesOn, ends }
        let step: Step
        /// Where it is, how far it's come since it was put down, how far since the last time, and how fast it goes, in
        /// points a second.
        let at, way, more, speed: Spot
        let fingers: Int
    }

    let display: Display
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
        display.view = view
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
        /// Where that was, for as long as there's only one.
        fileprivate private(set) var from: Spot?

        override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
            super.touchesBegan(touches, with: event)
            // Two fingers mean something else.
            let first = event?.touches(for: self)?.count == 1 ? touches.first : nil
            (down, from) = (first?.timestamp, (first?.location(in: self)).map { Spot($0) })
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
            let (at, more) = (Spot(touch.location(in: touch.view)), Spot(touch.translation(in: touch.view)))
            touch.setTranslation(.zero, in: touch.view)
            let step: Pull.Step
            switch touch.state {
            case .began:
                // That may still be none at all by its own count, and it's known by then which way it goes.
                (step, way) = (.begins, (touch.view as? Tapped)?.from.map { at - $0 } ?? more)
            case .changed: (step, way) = (.goesOn, way + more)
            case .ended, .cancelled, .failed: (step, way) = (.ends, way + more)
            default: return
            }
            fingers.onPull(Pull(
                step: step, at: at, way: way, more: more, speed: touch.state == .ended ? Spot(touch.velocity(in: touch.view)) : .zero,
                fingers: touch.numberOfTouches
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
