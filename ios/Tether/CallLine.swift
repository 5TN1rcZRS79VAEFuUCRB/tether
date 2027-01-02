import SwiftUI

/// Somebody in a call, as they're on its page.
struct CallMate: Identifiable, Equatable {
    let id: String
    let name: String
    /// For their letter picture: yours isn't "You".
    let called: String
    let hue: Hue
    let picture: UIImage?
    /// What there's to see and hear of them, once you're in the call as well.
    var tile: Tile?
    /// Not there yet: on dots.
    var away = false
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

    /// What there's to see of them.
    static func == (a: CallMate, b: CallMate) -> Bool {
        a.id == b.id && a.name == b.name && a.called == b.called && a.hue == b.hue && a.picture === b.picture && a.tile == b.tile
            && a.away == b.away && a.pale == b.pale && a.rings == b.rings && a.you == b.you && a.muted == b.muted && a.deafened == b.deafened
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
        let account = model.client?.account()
        let own = call.tiles.first { $0.local && !$0.screen }
        // It's you who isn't there yet, and not whoever is in it already.
        let joins = call.joins
        return others(in: call, picture: model.picture) + [CallMate(
            id: yours, name: "You", called: account?.username ?? "You", hue: mine, picture: model.picture(account?.userId), tile: own,
            away: joins, you: true, muted: !call.microphone, deafened: call.deafened, said: joins ? call.status : nil,
            talks: call.microphone && own?.speaking == true
        )]
    }

    /// Whoever is in the call, or is known to be before you are. With nobody there it's whom you're waiting for.
    @MainActor
    static func others(in call: Call, picture: (String?) -> UIImage?) -> [CallMate] {
        let sharing = Set(call.tiles.filter(\.screen).map(\.identity))
        var ids: Set<String> = []
        let there = call.tiles.filter { !$0.screen && !$0.local }.map { tile in
            // The same as before they were there. Somebody can be in it with two devices.
            let id = ids.insert(tile.userId).inserted ? tile.userId : tile.identity
            return CallMate(
                id: id, name: tile.name, called: tile.name, hue: Hues.of(tile.name), picture: picture(tile.userId), tile: tile,
                muted: tile.muted, sharing: sharing.contains(tile.identity), said: tile.undecryptable ? "Can't decrypt" : tile.trouble,
                talks: tile.speaking
            )
        }
        if !there.isEmpty { return there }
        if call.joins, !call.company.isEmpty {
            return call.company.map {
                CallMate(id: $0.userId, name: $0.username, called: $0.username, hue: Hues.of($0.username), picture: picture($0.userId))
            }
        }
        return [CallMate(
            id: call.pictureId ?? call.conversationId, name: call.title, called: call.title, hue: Hues.of(call.title),
            picture: picture(call.pictureId), away: true, pale: call.dm, rings: !call.joins && call.others?.rings != false,
            said: call.joins ? nil : call.status
        )]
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

/// Everybody in a call is on one line that ends with you, and whoever isn't there yet hangs on dots. This is that line, and
/// what's beside the pictures on it, over those. Nobody but you has a camera on: with others' pictures a call looks
/// different (CallPictures.swift).
struct LineLayer: View {
    let page: CallPage
    let motion: Motion
    let shown: Everybody.Now
    /// Those who have left, with the room there was for their names.
    let left: [Everybody.One]
    let display: Display
    /// Film with the other camera.
    let onTurn: () -> Void

    private var line: Line { motion.line }
    /// In one row, under a shared screen.
    private var strip: Bool { shown.way == .strip }

    var body: some View {
        // It's given the number of the picture, as only what's given something new is drawn again.
        Drawing(display: display, size: shown.size) { [picture = motion.pictures] in draw($0, picture) } symbols: {
            ForEach(named) { one in
                if let seat = one.seat { NameTag(mate: one.mate, small: strip, most: room(seat, one.now)).tag(one.id) }
            }
        }
        .overlay(alignment: .topLeading) {
            if !strip, let you = shown.mates.last(where: films), let pose = place(you) {
                OnYourPicture(mate: you, place: pose.place, kind: .small, turns: true, onTurn: onTurn).opacity(line.come)
            }
        }
    }

    private func place(_ you: CallMate) -> Pose? {
        let places = motion.places
        return places >= 0 ? line.knot(you.id)?.pose.drawn : nil
    }

    private var everybody: [Everybody.One] { shown.everybody + left.filter { $0.now.way == shown.way } }
    private var named: [Everybody.One] { everybody.filter { strip || !films($0.mate) } }

    /// How wide a name can be there.
    private func room(_ seat: Line.Seat, _ now: Everybody.Now) -> Double {
        let count = now.mates.count
        return strip ? Seats.nameInStrip(seat.at.x - now.room.minX, count, now.room.width) : count == 2 ? 260 : seat.width * 1.45
    }

    /// Your camera, instead of your picture.
    private func films(_ mate: CallMate) -> Bool { mate.you && shown.shapes[mate.eye] != nil }

    private func draw(_ context: GraphicsContext, _: Int) {
        // Once they're shown in another way it goes along with them, while the line is still to be seen for a moment.
        for one in everybody where page.way == shown.way {
            if let knot = line.knot(one.id) { line.drawShine(context, knot, one.mate.hue, most: strip ? 6 : 9) }
        }
        line.draw(context, ground: .ground)
        for one in named {
            guard let knot = line.knot(one.id), let name = context.resolveSymbol(id: one.id) else { continue }
            var here = context
            here.translateBy(x: knot.at.x, y: knot.at.y)
            let there = min(knot.scale, 1) * line.come * line.seen(one.id)
            let out = knot.pose.drawn.place.height / 2 + (strip ? 5 : 9)
            // From one side to the other it doesn't jump.
            for (side, part) in [(-1.0, knot.above), (1, 1 - knot.above)] where part > 0 {
                here.opacity = there * part
                here.draw(name, at: CGPoint(x: 0, y: out * side), anchor: side < 0 ? .bottom : .top)
            }
        }
    }
}

/// Whose screen that is, how loud it is and the way to the whole display: under it, or on it where there's nobody beside it.
struct BesideScreen: View {
    let call: Call
    let tile: Tile
    /// Where the screen belongs, and how wide the room is.
    let home: CGRect
    let room: CGRect
    let alone: Bool
    let onFull: () -> Void
    @Environment(AppModel.self) private var model

    private var page: CallPage { call.page }

    var body: some View {
        // It goes along with that, and comes after it.
        let picture = page.screen.pictures
        let off = page.screen.below(home)
        HStack(spacing: 6) {
            if alone {
                VolumeButton(page: page, tiles: call.tiles.sounds(from: tile, everybody: true), everybody: true)
            } else {
                let name = call.tiles.first { $0.identity == tile.identity && !$0.screen }?.name ?? tile.name
                HStack(spacing: 9) {
                    Avatar(name: name, size: 24, picture: model.picture(tile.userId))
                    Text("\(name) is sharing").font(.look(14, .semibold, like: .subheadline)).foregroundStyle(.ink).lineLimit(1)
                }
                Spacer(minLength: 8)
                VolumeButton(page: page, tiles: call.tiles.sounds(from: tile))
            }
            FullScreenButton(action: onFull)
        }
        .frame(width: alone ? home.width - 16 : room.width - 24, height: Everybody.Now.row, alignment: .trailing)
        .dynamicTypeSize(...CallView.fits)
        .opacity(picture >= 0 ? page.screen.beside : 1)
        .offset(x: (alone ? home.minX + 8 : room.minX + 12) + off.x, y: (alone ? home.maxY - Everybody.Now.row - 8 : home.maxY + 9) + off.y)
    }
}

/// A sign on a picture.
struct Chip: ViewModifier {
    var side = 34.0

    func body(content: Content) -> some View { content.foregroundStyle(.ink).frame(width: side, height: side).onPicture() }
}

/// Beside somebody's picture.
private struct NameTag: View {
    let mate: CallMate
    let small: Bool
    /// How wide it can be.
    let most: Double

    /// What's said about them, and in which colour.
    private struct News: Equatable {
        let said: String
        let colour: Color
    }

    private var news: News? {
        mate.said.map { News(said: $0, colour: mate.away ? .dim : mate.tile?.undecryptable == true ? .bad : .warned) }
    }

    /// Hearing nobody means saying nothing, too.
    private var mute: Sign? { mate.deafened ? .headphoneOff : mate.muted ? .micOff : nil }

    var body: some View {
        AtMost(width: most) {
            VStack(spacing: 0) {
                HStack(spacing: 0) {
                    Text(mate.name).foregroundStyle(mate.hue.pale).lineLimit(1)
                    Beside(mate.sharing ? Sign.monitorUp : nil, .horizontal) { Image(sign: $0).across(15).padding(.leading, 6) }
                    Beside(mute, .horizontal) { Image(sign: $0).across(15).padding(.leading, 6) }
                }
                .font(.look(small ? 13.5 : 15, .semibold, like: .subheadline))
                .foregroundStyle(mate.hue.after)
                Beside(news, .vertical) {
                    Text($0.said)
                        .font(.look(13, like: .footnote))
                        .foregroundStyle($0.colour)
                        .multilineTextAlignment(.center)
                        .padding(.top, 1)
                }
            }
            // Any larger, and it covers who it's about.
            .dynamicTypeSize(...CallView.fits)
        }
    }
}

/// Something that isn't always there. It fades as it was, and what's beside it takes the room little by little.
private struct Beside<Thing: Equatable, Content: View>: View {
    let thing: Thing?
    let axis: Axis
    let content: (Thing) -> Content
    @State private var last: Thing?
    @Environment(\.still) private var still

    init(_ thing: Thing?, _ axis: Axis, @ViewBuilder content: @escaping (Thing) -> Content) {
        (self.thing, self.axis, self.content) = (thing, axis, content)
        _last = State(initialValue: thing)
    }

    var body: some View {
        Unfolded(axis, thing == nil ? 0 : 1) { if let shown = thing ?? last { content(shown) } }
            .opacity(thing == nil ? 0 : 1)
            .animation(still ? nil : .easeOut(duration: 0.2), value: thing == nil)
            .onChange(of: thing) { if let thing { last = thing } }
    }
}

/// With a part of its height, or of its width.
private struct Unfolded: Layout {
    let axis: Axis
    var animatableData: Double

    init(_ axis: Axis, _ part: Double) { (self.axis, animatableData) = (axis, part) }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache _: inout ()) -> CGSize {
        let size = subviews.first?.sizeThatFits(proposal) ?? .zero
        let part = animatableData
        return CGSize(width: size.width * (axis == .horizontal ? part : 1), height: size.height * (axis == .vertical ? part : 1))
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache _: inout ()) {
        subviews.first?.place(at: bounds.origin, proposal: proposal)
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
