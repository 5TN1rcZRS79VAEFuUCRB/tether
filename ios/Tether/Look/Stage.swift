import Foundation

/// Where everybody's picture is in a video call just now. The core says where each belongs (its call::panes), and they
/// glide there. The line runs between those that fill the display, and from one small one to the next, up to the edge.
/// (Android's one is look/Stage.kt.)
final class Stage {
    /// Somebody's picture, or a shared screen.
    final class Pane {
        let id: String
        /// What it is where it belongs.
        private(set) var kind = PaneKind.filling
        /// Whose it is, and whether that's you.
        fileprivate(set) var hue: Hue
        private var yours = false
        /// From 0, when it has just come, to 1; and back again, once they've left.
        private(set) var there = 0.0
        private var goes = false
        /// How loud they are, from 0 to 1, and what that's going towards.
        private(set) var loud = 0.0
        fileprivate var louder = 0.0
        /// Where a finger holds its upper left corner.
        fileprivate var held: Spot?
        private var springs = Springs()
        /// How long ago somebody pulled at it.
        fileprivate var since = Double.infinity
        /// So that not all of them tremble alike.
        fileprivate let seed: Double

        fileprivate init(id: String, hue: Hue) {
            (self.id, self.hue) = (id, hue)
            seed = Double(id.count) * 2.3 + Double(id.unicodeScalars.reduce(0) { $0 + Int($1.value) } % 50)
        }

        /// Where it is, and where it belongs.
        var place: CGRect { springs.place }
        var home: CGRect { goal.place }

        /// What it looks like just now, and what it should.
        var pose: Pose {
            var pose = springs.now
            pose.there = there
            pose.place.origin.y += Self.wobble(since)
            return pose
        }

        /// How far whoever was pulled at is off their place after so many seconds: to and fro, and less each time.
        static func wobble(_ since: Double) -> Double {
            let (times, places) = ([0, 0.12, 0.24, 0.36, 0.48, 0.675], [0.0, 5, -4, 2, -1, 0])
            guard let next = times.firstIndex(where: { $0 > since }), next > 0 else { return 0 }
            let part = (since - times[next - 1]) / (times[next] - times[next - 1])
            return places[next - 1] + (places[next] - places[next - 1]) * part * part * (3 - 2 * part)
        }

        var goal: Pose { springs.home }

        /// How much room it takes just now. It's still larger than where it belongs: whoever gets that room comes out over it.
        private var room: Double { place.width * place.height }
        var shrinks: Bool { room > 1.1 * home.width * home.height }

        /// It lies over the large ones, which the line runs between.
        var small: Bool { kind == .round || kind == .small }

        /// How far it's in front of the others. Small ones are in front of large ones, and whoever leaves or makes room is behind
        /// the others like them. But whoever gets small goes behind everybody, until nobody large is smaller than they are.
        fileprivate func depth(_ among: [Pane]) -> Double {
            if !small { return goes ? -1 : shrinks ? -0.5 : kind == .filling ? 1 : 0 }
            if goes { return 3.8 }
            if !shrinks { return yours ? 5 : 4 }
            return among.contains { !$0.small && $0.room < room } ? -0.6 : 3.9
        }

        fileprivate func belongs(_ pane: CallPane, in display: Spot, yours: Bool) {
            (goes, kind, self.yours) = (false, pane.kind, yours)
            let home = CGRect(x: pane.x, y: pane.y, width: pane.width, height: pane.height)
            var pose = Pose(place: home, face: faceIn(kind, home.size))
            if small {
                (pose.ring, pose.lift, pose.round, pose.corners) = (2.5, 8, kind == .round ? 1 : 0, SIMD4(repeating: yours ? 16 : 13))
            } else {
                // Those of a large one are round where they aren't at the edge of the display.
                let (left, right) = (home.minX > 1, home.maxX < display.x - 1)
                let (top, bottom) = (home.minY > 1, home.maxY < display.y - 1)
                let inside = [left && top, right && top, right && bottom, left && bottom]
                for (which, inside) in inside.enumerated() where inside { pose.corners[which] = Self.round }
            }
            springs.home = pose
        }

        /// How round the corners of a large one are.
        static let round = 20.0

        fileprivate func belongs(_ called: Called) { (goes, kind, springs.home) = (false, .round, called.home) }

        /// It's for nobody any more, and goes where it is: also when they had just switched their camera off, and were on
        /// their way from there.
        fileprivate func leaves() {
            if goes { return }
            (goes, held, louder) = (true, nil, 0)
            springs.stays()
        }

        /// It's where it belongs, at once.
        fileprivate func settle(there: Double = 1) {
            held = nil
            springs.settle()
            self.there = there
        }

        /// They go on from where they were shown till now.
        fileprivate func begins(_ pose: Pose) {
            settle()
            springs.begins(pose)
        }

        fileprivate func lies(_ place: CGRect) { springs.lies(place) }

        fileprivate func shift(_ way: Spot) {
            springs.shift(way)
            held = held.map { $0 + way }
        }

        /// Let go, at this speed.
        fileprivate func thrown(_ way: Spot) {
            held = nil
            springs.push(way)
        }

        /// Whether it's still on its way.
        fileprivate func step(_ passed: Double) -> Bool {
            let moves = springs.step(passed, held: held)
            since += passed
            let busy = moves || held != nil || there < 1 || since < 0.7
            there = goes ? max(there - passed * 5, 0) : min(there + passed * 4, 1)
            loud += (louder - loud) * min(passed * (louder > loud ? 40 : 9), 1)
            return busy
        }
    }

    /// Whom you're calling, while you see yourself: the core doesn't know of them yet.
    struct Called {
        let id: String
        let hue: Hue
        let home: Pose
    }

    /// Where one piece of the line ends at another, and is tied round it.
    struct Tied {
        let at: Spot
        /// What it's tied round goes up and down, not across.
        let upright: Bool
        let by: Pane
        /// How much of it there's to see, from 0 to 1.
        fileprivate(set) var there = 1.0
    }

    /// Between two pictures. Its colours are `of` somebody, or go from one's to the other's.
    private struct Piece {
        let from: Spot
        let to: Spot
        let beside: [Pane]
        let of: Pane?
    }

    /// What runs between the pictures that fill the display. It waits until they've made room.
    private struct Net {
        var pieces: [Piece] = []
        var knots: [Tied] = []
        var rest = Later()

        /// It runs just like that one.
        func same(_ pieces: [Piece]) -> Bool {
            pieces.elementsEqual(self.pieces) { $0.from == $1.from && $0.to == $1.to && $0.beside.elementsEqual($1.beside, by: ===) }
        }
    }

    /// What runs from a small one to the `next`, or to the edge of the display that's nearer.
    private struct Tie {
        let pane: Pane
        let next: Pane?
        let right: Bool
        /// Who's at the other end, beyond the edge.
        var beyond: Pane?
        var rest: Later
        /// How far down it meets the edge: where the small one belongs, also while that's somewhere else.
        private var down = Pulled<Spot>()
        var low: Double { down.at.y }

        init(_ pane: Pane, _ next: Pane?, right: Bool, _ rest: Later, beyond: Pane? = nil) {
            (self.pane, self.next, self.right, self.rest, self.beyond) = (pane, next, right, rest, beyond)
            down.goal.y = pane.home.midY
            down.settle()
        }

        mutating func step(_ passed: Double) -> Bool {
            down.goal.y = pane.home.midY
            let moves = down.step(passed)
            return rest.step(passed) || moves
        }

        mutating func shift(_ way: Spot) { down.at.y += way.y }
    }

    /// A piece of the line, as it is just now.
    struct Wire {
        let from: Spot
        let to: Spot
        /// How far its middle hangs beside the straight way.
        var sag = Spot.zero
        /// What it goes through, evenly.
        let colours: [Tone]
        /// How much of it there's to see, from 0 to 1.
        let there: Double
        /// Which way it leaves who it's tied to; at its end, too, unless that's the edge of the display.
        var side = Spot.zero
        var edge = false
        /// Who shakes it: from where it begins, from its end, or all of it from beside.
        fileprivate var begins: Pane?
        fileprivate var ends: Pane?
        fileprivate var beside: Pane?
        fileprivate let time: Double
        /// It isn't just a bow.
        let shakes: Bool

        fileprivate init(
            _ from: Spot, _ to: Spot, sag: Spot = .zero, _ colours: [Tone], there: Double, side: Spot = .zero, edge: Bool = false,
            begins: Pane? = nil, ends: Pane? = nil, beside: Pane? = nil, time: Double, still: Bool
        ) {
            (self.from, self.to, self.sag, self.colours, self.side, self.edge) = (from, to, sag, colours, side, edge)
            (self.there, self.begins, self.ends, self.beside, self.time) = (there, begins, ends, beside, time)
            shakes = !still && [begins, ends, beside].contains { $0.map { $0.loud > 0.02 } == true }
        }

        /// One of the points along it, `part` of the way.
        func point(_ part: Double) -> Spot {
            let spot = from + (to - from) * part + sag * (4 * part * (1 - part))
            guard shakes else { return spot }
            let far = max((to - from).long, 1)
            func wave(_ pane: Pane) -> Double {
                let along = part * far
                let slow = sin(along * 0.085 - time * 23 + pane.seed) * 6
                let fast = sin(along * 0.16 - time * 37 + pane.seed * 2) * 3
                return pane.loud * (slow + fast) * min(max(far / 150, 0.25), 1)
            }
            var off = 0.0
            // It has to stay where it's tied.
            if let begins { off += wave(begins) * min(part * 7, 1) * pow(1 - part, 0.8) }
            if let ends { off += wave(ends) * min((1 - part) * 7, 1) * pow(part, 0.8) }
            if let beside { off += wave(beside) * 0.8 * pow(max(sin(.pi * part), 0), 0.7) }
            let way = (to - from) / far
            return spot + Spot(-way.y, way.x) * off
        }
    }

    /// Everybody who's there, and what's shared.
    private(set) var panes: [Pane] = []
    /// Who has left, and is still to be seen for a moment.
    private(set) var left: [Pane] = []
    /// The last one is how it is now. The others are what's still to be seen of how it was.
    private var nets = [Net()]
    private var ties: [Tie] = []
    private var size = Spot.zero
    private var time = 0.0
    /// Whatever is on the pictures and beside them waits until everybody has come.
    private var rest = Later()
    /// Nothing moves: whoever talks is only seen.
    private var still = false
    /// How far down the names can be: whatever is over the pictures there comes and goes, and they glide out of its way.
    private(set) var low = 0.0
    private var lowest = 0.0
    private var sinks = 0.0

    func pane(_ id: String) -> Pane? { panes.first { $0.id == id } ?? left.first { $0.id == id } }

    /// How far somebody is in front of the others just now.
    func depth(_ pane: Pane) -> Double { pane.depth(panes) }

    /// Whether its corners are drawn with the line, over it, which costs less than cutting them off. Not as long as there may be
    /// something else to see there: somebody who leaves, or whom it still has to make room for.
    func painted(_ pane: Pane) -> Bool {
        pane.kind == .filling && left.isEmpty && pane.pose.large && pane.home.insetBy(dx: -4, dy: -4).contains(pane.place)
    }

    /// Whose picture there is, the one on top.
    func under(_ spot: Spot) -> Pane? {
        func at(_ kinds: [PaneKind]) -> Pane? {
            panes.last { kinds.contains($0.kind) && $0.place.contains(spot.point) }
        }
        return at([.small, .round]) ?? at([.filling]) ?? at([.whole])
    }

    /// Everybody has their place. `who`, with their colours, goes by the core's numbers: the others, then you, then
    /// what's shared, if something is. Those who are new go on `from` where they were shown till now. All of it is there
    /// `atOnce`, or gets there, unless nothing is to move at all.
    func set(
        size: Spot, who: [(id: String, hue: Hue)], places: CallPanes, called: Called? = nil, low lowest: Double = 0, still: Bool,
        atOnce: Bool = false, from: [String: Pose] = [:]
    ) {
        let before = Dictionary((panes + left).map { ($0.id, $0) }) { one, _ in one }
        let first = still || atOnce || panes.isEmpty && from.isEmpty
        (self.size, self.still, self.lowest) = (size, still, lowest)
        if first || panes.isEmpty { (low, sinks) = (lowest, 0) }
        func known(_ id: String, _ hue: Hue, _ belongs: (Pane) -> Void) -> Pane {
            let pane = before[id] ?? Pane(id: id, hue: hue)
            pane.hue = hue
            belongs(pane)
            if first { pane.settle() } else if before[id] == nil {
                if let pose = from[id] { pane.begins(pose) } else { pane.settle(there: 0) }
            }
            return pane
        }
        let you = places.people.count - 1
        let all = zip(who, places.people + [places.screen].compactMap { $0 }).enumerated().map { at, one in
            known(one.0.id, one.0.hue) { $0.belongs(one.1, in: size, yours: at == you) }
        }
        if first { rest.atOnce() } else if panes.isEmpty { rest.again() }
        panes = all + [called].compactMap { $0 }.map { called in known(called.id, called.hue) { $0.belongs(called) } }
        left = first ? [] : before.values.filter { pane in !panes.contains { $0 === pane } }.sorted { $0.id < $1.id }
        for pane in left { pane.leaves() }
        net(places, all, atOnce: first)
        tie(places.strung.map { all[Int($0)] }, places.beyond.map { all[Int($0)] }, atOnce: first)
    }

    /// What ran otherwise until now goes, and how it is from now on comes once everybody has made room for it.
    private func net(_ places: CallPanes, _ all: [Pane], atOnce: Bool) {
        let pieces = places.pieces.map { piece in
            Piece(
                from: Spot(piece.fromX, piece.fromY), to: Spot(piece.toX, piece.toY), beside: piece.beside.map { all[Int($0)] },
                of: piece.of.map { all[Int($0)] }
            )
        }
        var last = nets.removeLast()
        let same = last.same(pieces)
        if !same {
            last.rest.end()
            nets.append(last)
        }
        if atOnce { nets = [] }
        let knots = places.knots.map { Tied(at: Spot($0.x, $0.y), upright: $0.upright, by: all[Int($0.of)]) }
        nets.append(Net(pieces: pieces, knots: knots, rest: same && !atOnce ? last.rest : later(atOnce)))
    }

    /// Small ones that are beside each other as before stay tied. Others are once both are nearly there.
    private func tie(_ strung: [Pane], _ beyond: Pane?, atOnce: Bool) {
        var before = atOnce ? [] : ties
        var now: [Tie] = []
        for (at, pane) in strung.enumerated() {
            let next = at + 1 < strung.count ? strung[at + 1] : nil
            let known = before.firstIndex { !$0.rest.ends && $0.pane === pane && $0.next === next }
            now.append(known.map { before.remove(at: $0) } ?? Tie(pane, next, right: onRight(pane), later(atOnce)))
        }
        if let last = now.indices.last { now[last].beyond = beyond }
        for at in before.indices { before[at].rest.end() }
        ties = before + now
    }

    private func later(_ atOnce: Bool) -> Later {
        var rest = Later()
        if !atOnce { rest.again() }
        return rest
    }

    private func onRight(_ pane: Pane) -> Bool { pane.place.midX > size.x / 2 }

    /// That's where somebody is to be seen now.
    func lies(_ id: String, _ place: CGRect) { pane(id)?.lies(place) }

    /// Places are counted from somewhere else now.
    func shift(_ way: Spot) {
        for pane in panes + left { pane.shift(way) }
        for at in ties.indices { ties[at].shift(way) }
        low += way.y
    }

    /// Nobody is there any more.
    func clear() { (panes, left, nets, ties) = ([], [], [Net()], []) }

    /// Where everybody is, and what they look like there.
    func poses() -> [String: Pose] { Dictionary((panes + left).map { ($0.id, $0.pose) }) { one, _ in one } }

    func setLoud(_ id: String, _ loud: Double) { pane(id)?.louder = min(max(loud, 0), 1) }

    /// It wobbles a little.
    func pull(at id: String) { pane(id)?.since = 0 }

    /// How loud somebody looks.
    func loud(_ pane: Pane) -> Double { still ? pane.louder : pane.loud }

    /// How far the shine goes round somebody round who talks, and how much of it there's to see. It comes and goes as they get
    /// round, and isn't drawn over others who are in front of them.
    func shine(_ pane: Pane) -> (out: Double, there: Double)? {
        let (out, pose) = (loud(pane) * 7, pane.pose)
        return out > 0.14 && pose.round > 0 && depth(pane) >= 0 ? (out, 0.28 * pose.round * pose.there) : nil
    }

    /// A finger holds it, with its upper left corner there.
    func hold(_ id: String, at corner: Spot) { pane(id)?.held = corner }

    /// It goes on to where it belongs from now on, coming from that way.
    func release(_ id: String, speed: Spot) {
        if let pane = pane(id), pane.held != nil { pane.thrown(speed) }
    }

    /// Something is on its way to where it belongs, not only the line trembles.
    private(set) var gliding = false

    /// `passed` seconds later. Returns whether anything still moves.
    @discardableResult
    func step(_ passed: Double) -> Bool {
        time += passed
        var comes = false
        gliding = rest.step(passed)
        for pane in panes + left where pane.step(passed) { gliding = true }
        for at in nets.indices where nets[at].rest.step(passed) { comes = true }
        for at in ties.indices {
            // From the middle of the display on, the other edge is nearer.
            let tie = ties[at]
            if tie.next == nil, !tie.rest.ends, tie.right != onRight(tie.pane) {
                ties[at].rest.end()
                ties.append(Tie(tie.pane, nil, right: !tie.right, later(false), beyond: tie.beyond))
            }
            if ties[at].step(passed) { comes = true }
        }
        left.removeAll { $0.there == 0 }
        nets.removeAll { $0.rest.over }
        ties.removeAll { $0.rest.over }
        if abs(lowest - low) < 0.05, abs(sinks) < 1 {
            (low, sinks) = (lowest, 0)
        } else {
            sinks += ((lowest - low) * 300 - sinks * 2 * 300.0.squareRoot()) * passed
            low += sinks * passed
            gliding = true
        }
        return gliding || comes || panes.contains { $0.loud > 0.02 }
    }

    /// How much there's to see of what runs between the pictures, and of what's on them and beside them.
    var come: Double { nets.last?.rest.come ?? 0 }
    var beside: Double { rest.come }

    /// Where what runs between the pictures is tied.
    var knots: [Tied] {
        nets.flatMap { net in
            net.knots.map { knot in
                var knot = knot
                knot.there = net.rest.come
                return knot
            }
        }
    }

    /// What runs between the pictures that fill the display. It's in the colours of whoever talks beside it.
    func between() -> [Wire] { nets.flatMap { net in net.pieces.compactMap { wire($0, net.rest.come) } } }

    private func wire(_ piece: Piece, _ there: Double) -> Wire? {
        guard var talks = piece.beside.first, let last = piece.beside.last else { return nil }
        for pane in piece.beside where loud(pane) > loud(talks) { talks = pane }
        let theirs = loud(talks) * 1.6
        var colours = Way.from((piece.of ?? piece.beside[0]).hue, 0, to: (piece.of ?? last).hue, 1, lingers: true).tones
        if theirs > 0 {
            let most = Double(colours.count - 1)
            colours = colours.enumerated().map { $1.towards(talks.hue.at(Double($0) / most), theirs) }
        }
        return Wire(piece.from, piece.to, colours, there: there, beside: talks, time: time, still: still)
    }

    /// From each small one to the next, and from the last of them to the edge of the display.
    func small() -> [Wire] {
        ties.map { tie in
            let pane = tie.pane
            guard let next = tie.next else {
                let side = Spot(tie.right ? 1 : -1, 0)
                let (from, to) = (pane.edge(side), Spot(tie.right ? size.x + 3 : -3, tie.low))
                let leaves = Hue.spot(side)
                let way = Way.from(pane.hue, leaves, to: (tie.beyond ?? pane).hue, tie.beyond == nil ? leaves : 1 - leaves, lingers: true)
                // While you hold it, it hangs.
                let sag = Spot(0, min((to - from).long * 0.12, 26))
                return Wire(
                    from, to, sag: sag, way.tones, there: min(pane.there, tie.rest.come), side: side, edge: true, begins: pane, ends: tie.beyond,
                    time: time, still: still
                )
            }
            let side = Self.side(pane, next)
            let way = Way.from(pane.hue, Hue.spot(side), to: next.hue, Hue.spot(-side), lingers: true)
            return Wire(
                pane.edge(side), next.edge(-side), sag: Spot(0, 4), way.tones, there: min(pane.there, next.there, tie.rest.come), side: side,
                begins: pane, ends: next, time: time, still: still
            )
        }
    }

    /// On which side of one the other is: to the right or to the left of it, and while one is over the other, round its edge
    /// up to there.
    private static func side(_ one: Pane, _ other: Pane) -> Spot {
        let way = Spot(other.place.midX - one.place.midX, other.place.midY - one.place.midY)
        let across = min(max(way.x * 2 / (one.place.width + other.place.width), -1), 1)
        return Spot(across, (1 - across * across).squareRoot() * (way.y < 0 ? -1 : 1))
    }
}

private extension Stage.Pane {
    /// Where its edge is on that side, whatever its shape.
    func edge(_ side: Spot) -> Spot {
        let (place, out) = (place, max(abs(side.x), abs(side.y)))
        return Spot(place.midX, place.midY) + side * Spot(place.width, place.height) / (2 * (out + (1 - out) * pose.round))
    }
}

/// How large somebody's face is in a picture of that size. A round one has a ring round it, and room between them.
func faceIn(_ kind: PaneKind, _ picture: CGSize) -> Double {
    max(kind == .round ? picture.width - 9 : min(min(picture.width, picture.height) * 0.42, 120), 1)
}

/// Where somebody's name goes on their picture, as large as it turns out to be; or under it, when that's a small round one.
struct NamePlace {
    let kind: PaneKind
    /// Where their picture is just now, and how wide it is where it belongs.
    let place: CGRect
    let wide: Double
    let display: CGSize
    /// What a notch takes at the sides.
    var left = 0.0
    var right = 0.0
    /// How far down the head goes, and how far down a name can be.
    let head: Double
    let low: Double
    /// You're in the upper right corner.
    var cornered = false
    /// Whoever is small, and isn't to be covered.
    var small: [CGRect] = []

    var tiny: Bool { kind == .round || wide < 100 }
    private var edge: Double { tiny ? 5 : 10 }

    /// How wide it can be. For less than that there's no name at all.
    var most: Double? {
        switch kind {
        case .small: nil
        case .round: wide < 38 ? nil : wide + 17
        case .whole: display.width * 0.6
        case .filling: max(wide - 2 * edge, 1)
        }
    }

    /// Its upper left corner.
    func at(_ name: CGSize) -> CGPoint {
        switch kind {
        case .round:
            return CGPoint(x: place.midX - name.width / 2, y: place.maxY + 4)
        case .whole:
            // Under the head, across from you.
            return CGPoint(x: cornered ? left + 14 : display.width - right - 14 - name.width, y: head)
        case .filling, .small:
            let from = max(place.minX, left) + edge
            var end = min(place.maxY, low) - edge
            let there = small.filter { from + name.width > $0.minX - 8 && from < $0.maxX + 8 && end - name.height < $0.maxY + 25 }
            if let first = there.map(\.minY).min() { end = min(end, first - 8) }
            return CGPoint(x: from, y: max(end - name.height, place.minY + 6))
        }
    }
}

/// Where the way to your other camera is on your own picture, as large as a thumb needs it. There's none on a round one.
func turning(_ kind: PaneKind, _ place: CGRect, above: Double, below: Double) -> CGRect? {
    let side = 46.0
    let at: CGPoint
    switch kind {
    case .small: at = CGPoint(x: place.maxX - side, y: place.maxY - side)
    // Under the head, if it's up there.
    case .filling: at = CGPoint(x: place.maxX - side - 4, y: max(above, place.minY + 6))
    case .whole: at = CGPoint(x: place.maxX - side - 7, y: place.maxY - below - side)
    case .round: return nil
    }
    return CGRect(origin: at, size: CGSize(width: side, height: side))
}

/// Where somebody else's volume is, on a picture beside others: there as well. If somebody `small` lies there, it's on the other side,
/// from `left` on, as the display isn't to be seen before that.
func loudness(_ place: CGRect, above: Double, left: Double, small: [CGRect]) -> CGRect {
    let there = turning(.filling, place, above: above, below: 0) ?? .zero
    let across = CGRect(origin: CGPoint(x: max(place.minX, left) + 4, y: there.minY), size: there.size)
    func free(_ here: CGRect) -> Bool { !small.contains { $0.intersects(here) } }
    return free(there) || !free(across) ? there : across
}

/// Lets the stage move for as long as something on it does.
@MainActor
final class StageMotion: Moves {
    let stage = Stage()
    override var gliding: Bool { stage.gliding }
    override func move(_ passed: Double) -> Bool { stage.step(passed) }
}

extension Tone {
    /// So much of the way to another one.
    func towards(_ other: Tone, _ part: Double) -> Tone {
        if part <= 0 || self == other { return self }
        if part >= 1 { return other }
        let (here, there) = (kind * .pi / 180, other.kind * .pi / 180)
        let a = strong * cos(here) * (1 - part) + other.strong * cos(there) * part
        let b = strong * sin(here) * (1 - part) + other.strong * sin(there) * part
        return Tone(light + (other.light - light) * part, hypot(a, b), atan2(b, a) * 180 / .pi)
    }
}
