import LiveKit
import SwiftUI

/// Somebody in a call, as they're on its page.
struct CallMate: Identifiable, Equatable {
    let id: String
    let name: String
    /// For their letter picture: yours isn't "You".
    let called: String
    let hue: Hue
    let picture: UIImage?
    /// None: they aren't there yet.
    var tile: Tile?
    /// Without their colours, as they're missing. A group isn't.
    var pale = false
    /// It's ringing at the other end, and that pulls at the line.
    var rings = false
    var you = false
    var muted = false
    /// Hearing nobody. Known only of you.
    var deafened = false
    var sharing = false
    /// What's going on with them, if there's something to say.
    var said: String?
    /// The server says so, now and then. The line hears it for itself.
    var talks = false

    var away: Bool { tile == nil && !you }

    /// What there's to see of them.
    static func == (a: CallMate, b: CallMate) -> Bool {
        a.id == b.id && a.name == b.name && a.called == b.called && a.hue == b.hue && a.picture === b.picture && a.tile == b.tile
            && a.pale == b.pale && a.rings == b.rings && a.you == b.you && a.muted == b.muted && a.deafened == b.deafened
            && a.sharing == b.sharing && a.said == b.said
    }

    /// For a screen reader.
    var state: String {
        [
            said, muted && !away ? "Muted" : nil, deafened ? "Deafened" : nil, sharing ? "Sharing their screen" : nil,
            talks ? "Talking" : nil,
        ].compactMap { $0 }.joined(separator: ", ")
    }

    /// Everybody in the call, and you at the end.
    @MainActor
    static func all(in call: Call, _ model: AppModel, mine: Hue) -> [CallMate] {
        let people = call.tiles.filter { !$0.screen }
        let sharing = Set(call.tiles.filter(\.screen).map(\.identity))
        var ids: Set<String> = []
        var found = people.filter { !$0.local }.map { tile in
            // The same as before they were there. Somebody can be in it with two devices.
            let id = ids.insert(tile.userId).inserted ? tile.userId : tile.identity
            return CallMate(
                id: id, name: tile.name, called: tile.name, hue: Hues.of(tile.name), picture: model.picture(tile.userId), tile: tile,
                muted: tile.muted, sharing: sharing.contains(tile.identity), said: tile.undecryptable ? "Can't decrypt" : tile.trouble,
                talks: tile.speaking
            )
        }
        if found.isEmpty {
            found = [CallMate(
                id: call.pictureId ?? call.conversationId, name: call.title, called: call.title, hue: Hues.of(call.title),
                picture: model.picture(call.pictureId), pale: call.dm, rings: call.others.map(\.rings) ?? true, said: call.status
            )]
        }
        let account = model.client?.account()
        let own = people.first(where: \.local)
        found.append(CallMate(
            id: yours, name: "You", called: account?.username ?? "You", hue: mine, picture: model.picture(account?.userId), tile: own,
            you: true, muted: !call.microphone, deafened: call.deafened, talks: call.microphone && own?.speaking == true
        ))
        return found
    }
}

@MainActor
extension Tile {
    /// There's something to see of it, or will be in a moment.
    var shows: Bool {
        #if DEBUG
        if still != nil { return true }
        #endif
        return video != nil && !undecryptable
    }

    /// How high the picture is for its width, once that's known.
    var shape: Double? { undecryptable ? nil : size.map { $0.height / $0.width } }
}

/// What a call's page keeps while something else is there: the chat, or only the small window.
@MainActor @Observable
final class CallPage {
    /// Everybody's pictures; everybody on one line; and that line under a shared screen.
    @ObservationIgnored let pictures = StageMotion()
    @ObservationIgnored let line = Motion(Line(thick: 5, slack: 1.09), sways: 0.7, lasts: 12)
    @ObservationIgnored let strip = Motion(Line(thick: 3.2, slack: 1.09), sways: 0.7, lasts: 12)
    /// The corner you're in, and whoever has no camera on beside you.
    var right = true
    var low = true
    /// Whose picture is large, by their tile.
    var large: String?
    /// How many things are open over it: the buttons stay for as long.
    var open = 0
}

/// Whose voice moves whom on a call's page.
@MainActor
final class Voices {
    /// The call's name for them, by the page's.
    private var names: [String: String] = [:]
    /// Who shines, and when they were last heard: only if nothing may move.
    private var heard: [String: Date] = [:]

    /// These are there now. Whoever isn't heard is quiet at once.
    func follow(_ mates: [CallMate], still: Bool, _ show: (String, Double) -> Void) {
        names = Dictionary(mates.compactMap { mate in mate.tile.map { (mate.id, $0.identity) } }) { one, _ in one }
        heard = still ? heard.filter { names[$0.key] != nil } : [:]
        for mate in mates where mate.tile == nil || still && heard[mate.id] == nil { show(mate.id, 0) }
    }

    /// Everybody as loud as they talk. Whether anybody does.
    @discardableResult
    func hear(_ call: Call, _ show: (String, Double) -> Void) -> Bool {
        var some = false
        for (id, identity) in names {
            let loud = call.loudness(identity)
            show(id, loud)
            some = some || loud > 0.02
        }
        return some
    }

    /// Whoever talks has a shine around them, that stays between two words. Whether that's different now.
    func shine(_ call: Call, _ show: (String, Double) -> Void) -> Bool {
        let now = Date.now
        var other = false
        for (id, identity) in names {
            if call.loudness(identity) > 0.15 {
                if heard.updateValue(now, forKey: id) != nil { continue }
                show(id, 0.6)
            } else if let last = heard[id], now.timeIntervalSince(last) > 0.6 {
                heard[id] = nil
                show(id, 0)
            } else { continue }
            other = true
        }
        return other
    }

    /// What a page listens to, and when.
    struct Hearing: Equatable {
        let call: ObjectIdentifier
        let still, hidden: Bool
    }
}

/// Everybody in a call, on one line that ends with you. Whoever isn't there yet hangs on dots. Nobody but you has a
/// camera on: with others' pictures a call looks different (CallPictures).
struct CallLine: View {
    let call: Call
    let motion: Motion
    let mates: [CallMate]
    /// How high your own picture is for its width, if it moves.
    var mine: Double?
    /// In one row, under a shared screen.
    var strip = false
    /// Film with the other camera.
    let onTurn: () -> Void
    @Environment(\.still) private var still
    @Environment(\.scenePhase) private var phase
    @State private var awake = true
    /// Goes up to draw it once more although it rests.
    @State private var drawn = 0
    /// How loud somebody is can be set for them.
    @State private var chosen: String?
    /// Who's being pulled at, and where a finger holds them.
    @State private var held: (id: String, off: Spot)?
    @State private var voices = Voices()

    private var line: Line { motion.line }
    /// The ring round a picture, and the room between them.
    private var ring: Double { strip ? 5.2 : 9 }

    var body: some View {
        GeometryReader { geometry in
            let size = Spot(geometry.size.width, geometry.size.height)
            let seats = strip ? Seats.strip(mates.count, mine: mine, size: size) : Seats.inCall(mates.count, mine: mine, size: size)
            TimelineView(.animation(minimumInterval: 1 / 60, paused: !awake)) { timeline in
                let _ = step(to: timeline.date)
                // They're told the time, as only what's given something new is drawn again.
                ZStack(alignment: .topLeading) {
                    ForEach(mates) { person($0, timeline.date) }
                    lines(seats, size, timeline.date)
                }
            }
            .overlay(alignment: .topLeading) { cards(seats) }
            .coordinateSpace(.named("line"))
            .onChange(of: Asked(mates: mates, seats: seats, still: still), initial: true) { before, asked in
                seat(asked, size, new: before.mates)
            }
        }
        .task(id: Voices.Hearing(call: ObjectIdentifier(call), still: still, hidden: phase == .background)) {
            // While the line moves, it asks before each picture.
            while phase != .background, (try? await Task.sleep(for: .milliseconds(30))) != nil {
                if still {
                    if voices.shine(call, line.setLoud) { drawn += 1 }
                } else if !awake, voices.hear(call, line.setLoud) { wake() }
            }
        }
        .task(id: mates.first(where: \.rings)?.id) {
            while let rung = mates.first(where: \.rings), (try? await Task.sleep(for: .seconds(1.5))) != nil {
                pluck(rung, 210)
            }
        }
    }

    /// The line itself, the rings and the names, over the pictures.
    private func lines(_ seats: [Line.Seat], _ size: Spot, _ now: Date) -> some View {
        Canvas { [drawn] context, size in draw(context, size, now, drawn) } symbols: {
            ForEach(Array(zip(mates, seats)), id: \.0.id) { mate, seat in
                NameTag(mate: mate, small: strip, most: room(seat, size)).tag(mate.id)
            }
        }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }

    /// How wide a name can be there.
    private func room(_ seat: Line.Seat, _ size: Spot) -> Double {
        strip ? Seats.nameInStrip(seat.at.x, mates.count, size.x) : mates.count == 2 ? 260 : seat.width * 1.45
    }

    /// What decides where everybody belongs.
    private struct Asked: Equatable {
        let mates: [CallMate]
        let seats: [Line.Seat]
        let still: Bool
    }

    private func seat(_ asked: Asked, _ size: Spot, new before: [CallMate]) {
        let people = zip(asked.mates, asked.seats).map { (Line.Tied(id: $0.id, hue: $0.hue, away: $0.away), $1) }
        line.set(size: size, people: people, calm: asked.still)
        // Somebody has just come.
        for mate in asked.mates where !mate.away && !mate.you {
            if before.first(where: { $0.id == mate.id })?.away != false, !before.isEmpty { line.pluck(mate.id, power: 330) }
        }
        voices.follow(asked.mates, still: asked.still, line.setLoud)
        wake()
    }

    // MARK: Moving

    private func wake() {
        motion.wake()
        awake = !still
        if still { drawn += 1 }
    }

    private func step(to now: Date) {
        guard awake else { return }
        if voices.hear(call, line.setLoud) { motion.stay() }
        if !motion.step(to: now) { Task { awake = false } }
    }

    private func pluck(_ mate: CallMate, _ power: Double) {
        line.pluck(mate.id, power: power)
        wake()
    }

    /// Whoever's pulled at comes along, and takes the others with them.
    private func pull(_ mate: CallMate) -> some Gesture {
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

    /// Your camera, instead of your picture.
    private func films(_ mate: CallMate) -> Bool { mate.you && mine != nil }

    @ViewBuilder
    private func person(_ mate: CallMate, _: Date) -> some View {
        if let place = line.place(mate.id) {
            let size = CGSize(width: place.width, height: place.height)
            MatePicture(mate: mate, films: films(mate), size: size, ring: ring)
                .equatable()
                .frame(width: size.width, height: size.height)
                .contentShape(.rect)
                .onTapGesture { tap(mate) }
                .onLongPressGesture { if mate.tile?.sound == true { chosen = mate.id } }
                .gesture(pull(mate))
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(mate.name)
                .accessibilityValue(mate.state)
                .accessibilityAddTraits(mate.away || mate.you ? [] : .isButton)
                .accessibilityAction { tap(mate) }
                .accessibilityActions { if mate.tile?.sound == true { Button("Volume") { chosen = mate.id } } }
                .overlay {
                    if films(mate), !strip { YourSigns(mate: mate, onTurn: onTurn) }
                }
                .scaleEffect(place.scale)
                .position(place.at.point)
        }
    }

    private func tap(_ mate: CallMate) {
        pluck(mate, 330)
        if mate.tile?.sound == true { chosen = mate.id }
    }

    private func draw(_ context: GraphicsContext, _ size: CGSize, _: Date, _: Int) {
        for mate in mates { line.drawRing(context, mate.id, mate.hue, shine: strip ? 6 : 9) }
        line.draw(context, ground: .ground)
        let crowded = strip && Seats.crowded(mates.count, size.width)
        for (at, mate) in mates.enumerated() where strip || !films(mate) {
            guard let place = line.place(mate.id), let name = context.resolveSymbol(id: mate.id) else { continue }
            var here = context
            here.translateBy(x: place.at.x, y: place.at.y)
            here.opacity = min(place.scale, 1)
            let down = place.height / 2 * place.scale
            if crowded ? at % 2 == 0 : !strip && place.upright && at == 0 {
                // The line goes on under it, or the names beside it are there.
                here.draw(name, at: CGPoint(x: 0, y: -down - (strip ? 5 : 9)), anchor: .bottom)
            } else {
                here.draw(name, at: CGPoint(x: 0, y: down + (strip ? 5 : 9)), anchor: .top)
            }
        }
    }

    /// What opens where somebody is when nothing moves.
    private func cards(_ seats: [Line.Seat]) -> some View {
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

/// Somebody's picture, or what your camera sees.
private struct MatePicture: View, Equatable {
    let mate: CallMate
    let films: Bool
    let size: CGSize
    let ring: Double

    var body: some View {
        if films {
            ZStack {
                mate.hue.low
                if mate.tile?.shows == true { moving } else {
                    Avatar(name: mate.called, size: min(size.width, size.height) * 0.6, picture: mate.picture)
                }
            }
            .frame(width: size.width, height: size.height)
            .clipShape(.rect(cornerRadius: Line.corner(size.height)))
        } else {
            Avatar(name: mate.called, size: max(size.width - 2 * ring, 1), picture: mate.picture)
                .saturation(mate.pale ? 0.15 : 1)
                .opacity(mate.pale ? 0.5 : 1)
        }
    }

    @ViewBuilder
    private var moving: some View {
        #if DEBUG
        if let still = mate.tile?.still { Image(uiImage: still).resizable().scaledToFill() }
        #endif
        if let video = mate.tile?.video {
            SwiftUIVideoView(video, layoutMode: .fill, mirrorMode: .auto).shows(video, fit: false)
        }
    }
}

/// A sign on a picture.
struct Chip: ViewModifier {
    func body(content: Content) -> some View { content.foregroundStyle(.ink).frame(width: 34, height: 34).onPicture() }
}

/// Beside somebody's picture.
private struct NameTag: View {
    let mate: CallMate
    let small: Bool
    /// How wide it can be.
    let most: Double

    var body: some View {
        AtMost(width: most) {
            VStack(spacing: 1) {
                HStack(spacing: 6) {
                    Text(mate.name).lineLimit(1)
                    if mate.sharing { Image(sign: .monitorUp).across(15) }
                    if mate.deafened { Image(sign: .headphoneOff).across(15) } else if mate.muted, !mate.away { Image(sign: .micOff).across(15) }
                }
                .font(.look(small ? 13.5 : 15, .semibold, like: .subheadline))
                .foregroundStyle(mate.hue.name)
                if let said = mate.said {
                    Text(said)
                        .font(.look(13, like: .footnote))
                        .foregroundStyle(mate.away ? .dim : mate.tile?.undecryptable == true ? .bad : .warned)
                        .multilineTextAlignment(.center)
                }
            }
            // Any larger, and it covers who it's about.
            .dynamicTypeSize(...CallView.fits)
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
    /// Of the call it was opened in.
    @State private var page: CallPage?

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
        .onAppear {
            page = model.calls.active?.page
            page?.open += 1
        }
        .onDisappear { page?.open -= 1 }
    }
}
