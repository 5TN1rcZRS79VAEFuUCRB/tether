import Foundation

/// Places and directions, to calculate with.
typealias Spot = SIMD2<Double>

extension SIMD2 where Scalar == Double {
    var long: Double { (x * x + y * y).squareRoot() }
    var point: CGPoint { CGPoint(x: x, y: y) }

    init(_ point: CGPoint) { self.init(Double(point.x), Double(point.y)) }
}

/// One line, and everybody is on it, one after the other. It sags between the pictures and trembles when somebody
/// talks, and when somebody is pulled at, it takes the neighbours along. This is how it moves; the views with the
/// pictures say where everybody belongs. (Android's one is look/Line.kt, the computers' one desktop/src/look/line.rs.)
final class Line {
    /// Where somebody belongs.
    struct Seat: Equatable {
        /// The middle.
        var at: Spot
        var width: Double
        /// None: it's round.
        var height: Double?
        /// The sides where the line comes in and where it goes on, as directions.
        var into = Spot(-1, 0)
        var out = Spot(1, 0)
        /// Their name is over their picture there, and not under it.
        var named = Side.below

        enum Side {
            case above, below
            fileprivate var above: Double { self == .above ? 1 : 0 }
        }

        var high: Double { height ?? width }

        /// The line comes from above and goes on below.
        var upright: Seat {
            var seat = self
            (seat.into, seat.out) = (Spot(0, -1), Spot(0, 1))
            return seat
        }
    }

    /// Who's on the line.
    struct Tied: Equatable {
        let id: String
        var hue: Hue?
        /// Not there yet: with dots.
        var away = false
    }

    /// Where the line comes from, or goes on to.
    struct End: Equatable {
        let at: Spot
        var hue: Hue?
    }

    /// Somebody, and where they are at the moment.
    final class Knot {
        fileprivate(set) var who: Tied
        /// Who was here until a moment ago, or what they looked like, and how much of that is over, from 0 to 1.
        fileprivate(set) var was: Tied?
        fileprivate(set) var turned = 1.0
        fileprivate(set) var seat: Seat
        /// Their middle.
        fileprivate(set) var at: Spot
        fileprivate var speed = Spot.zero
        fileprivate var force = Spot.zero
        /// They come from somewhere else: until they're there, the line doesn't pull at anybody beside them.
        fileprivate var comes = false
        /// They've left, and shrink away.
        fileprivate(set) var goes = false
        /// For that long the piece that runs without them from now on takes them along, if they were between two others.
        fileprivate var on: Link?
        /// How far along it they are, and how far beside it.
        fileprivate var along = 0.0
        private var beside = Pulled<Spot>()
        /// What they look like, as that changes on the way from one seat to another. Where they are is no part of it.
        fileprivate var looks = Springs()
        /// From 0, while their name is under their picture, to 1: it's over it.
        fileprivate(set) var above: Double
        /// How loud they are, from 0 to 1, and what that's going towards.
        fileprivate(set) var loud = 0.0
        fileprivate(set) var louder = 0.0
        /// From 0, when they've just come, to 1; and back again, once they've left.
        fileprivate(set) var grown: Double
        fileprivate(set) var held: Spot?
        /// So not all sway alike.
        fileprivate let seed: Double
        /// Not a person but where the line comes from or goes on to.
        let end: Bool

        fileprivate init(_ who: Tied, _ seat: Seat, seed: Double = 0, grown: Double = 1, end: Bool = false) {
            (self.who, self.seat, self.seed, self.grown, self.end) = (who, seat, seed, grown, end)
            (at, above) = (seat.at, seat.named.above)
        }

        /// 1 when they're as large as they should be.
        var scale: Double {
            let grown = min(max(grown, 0), 1)
            return (1 - pow(1 - grown, 3)) * (1 + loud * (0.006 + 0.024 * round))
        }

        /// Where they are just now, and what they look like there.
        var pose: Pose {
            var pose = looks.now
            pose.place.origin = CGPoint(x: at.x - pose.place.width / 2, y: at.y - pose.place.height / 2)
            pose.scale = scale
            return pose
        }

        /// Where they belong, and what they should look like there.
        var home: Pose {
            var pose = looks.home
            pose.place.origin = CGPoint(x: seat.at.x - pose.place.width / 2, y: seat.at.y - pose.place.height / 2)
            return pose
        }

        /// From 0, a picture with corners, to 1: round.
        var round: Double { looks.now.round }

        /// They're there, as large as they should be, and stay.
        fileprivate var stays: Bool { end || !goes && grown >= 1 }

        /// How much of them is there, and not only hanging on dots.
        var here: Double {
            let (now, then) = (who.away ? 0.0 : 1, (was ?? who).away ? 0.0 : 1)
            return then + (now - then) * turned
        }

        /// It's them from now on, or they look like that: `atOnce`, or little by little.
        fileprivate func turns(_ who: Tied, atOnce: Bool) {
            if who != self.who { (was, turned, self.who) = (atOnce ? nil : self.who, atOnce ? 1 : 0, who) }
            if goes { comes = true }
            (goes, on) = (false, nil)
        }

        /// There, with a face that large and a ring that thick.
        fileprivate func belongs(_ seat: Seat, face: Double, ring: Double) {
            self.seat = seat
            looks.home = Pose(
                place: CGRect(x: 0, y: 0, width: seat.width, height: seat.high), face: face, ring: ring, round: seat.height == nil ? 1 : 0,
                corners: SIMD4(repeating: Line.corner(seat.high))
            )
        }

        /// That's where they go from now on, from where they are.
        fileprivate func goes(to at: Spot) {
            if (at - seat.at).long > 0.5 { comes = true }
            seat.at = at
        }

        /// They come out of the line, there.
        fileprivate func comes(from at: Spot) { (self.at, comes) = (at, true) }

        /// They let go.
        fileprivate func leaves() { (goes, held, louder) = (true, nil, 0) }

        /// And that piece takes them along, which runs like this now.
        fileprivate func rides(_ link: Link, _ way: Course) {
            (on, along) = (link, way.nearest(at))
            (beside.at, beside.speed) = (at - way.at(along), .zero)
        }

        /// It runs like that, `passed` seconds later.
        fileprivate func goes(with way: Course, _ passed: Double) {
            _ = beside.step(passed)
            at = way.at(along) + beside.at
        }

        /// They are where they belong, at once.
        fileprivate func settle() {
            (at, speed, comes) = (seat.at, .zero, false)
            looks.settle()
            (was, turned, above) = (nil, 1, seat.named.above)
        }

        /// They go on from where they were shown till now.
        fileprivate func begins(_ pose: Pose) {
            (at, speed, comes) = (Spot(pose.place.midX, pose.place.midY), .zero, true)
            (grown, held) = (1, nil)
            var pose = pose
            pose.place.origin = .zero
            looks.begins(pose)
        }

        /// They're there, or somebody holds them.
        fileprivate func hasCome() { comes = false }

        /// `passed` seconds later. Whether they still change.
        fileprivate func turn(_ passed: Double) -> Bool {
            let changes = was != nil
            turned = min(turned + passed * 4.5, 1)
            if turned == 1 { was = nil }
            grown = Line.grown(grown, passed, goes: goes)
            let (side, most) = (seat.named.above, passed / 0.15)
            let crosses = above != side
            above += min(max(side - above, -most), most)
            return looks.step(passed) || changes || crosses || grown < 1
        }
    }

    /// A piece of the line between two of them.
    final class Link {
        let first: Knot
        let second: Knot
        /// How far its middle is from the straight way.
        fileprivate(set) var off = Spot.zero
        fileprivate var speed = Spot.zero
        /// How long it is without being pulled.
        fileprivate var rest = 0.0
        fileprivate var middle: Spot?
        /// It goes around, from one row to the next.
        fileprivate var turn = false
        /// How much of it is there, from 0 to 1: it grows towards who has just come at one of its ends, and goes with who
        /// leaves there.
        fileprivate(set) var grown: Double
        /// As long as it isn't all there, it's seen from its end on, and not from where it begins.
        private var back: Bool
        /// It's only a part of this one for now: somebody at one of its ends, or at both, has left.
        fileprivate var on: Link?
        /// How far it still is from how it should be: the angles at which it leaves and comes, and the two points that it
        /// bends towards. So it goes on from how it was seen when somebody comes, leaves, or gets another seat.
        private var slips = Pulled<SIMD8<Double>>()

        fileprivate init(_ first: Knot, _ second: Knot) {
            (self.first, self.second) = (first, second)
            grown = min(first.grown, second.grown)
            back = first.grown < second.grown && !second.end
        }

        /// From where to where it's to be seen.
        var there: (from: Double, until: Double) {
            let grown = min(max(grown, 0), 1)
            return back ? (1 - grown, 1) : (0, grown)
        }

        /// That much of it was to be seen until now.
        fileprivate func shows(_ seen: Seen) { (grown, back) = (seen.until - seen.from, seen.from > 0) }

        fileprivate var leaves: Double { slips.at[0] }
        fileprivate var comes: Double { slips.at[1] }
        fileprivate var one: Spot { Spot(slips.at[2], slips.at[3]) }
        fileprivate var two: Spot { Spot(slips.at[4], slips.at[5]) }

        fileprivate func slips(leaves: Double = 0, comes: Double = 0, one: Spot = .zero, two: Spot = .zero) {
            slips.at += SIMD8(leaves, comes, one.x, one.y, two.x, two.y, 0, 0)
        }

        /// Nothing of that is left that anybody could see.
        fileprivate var settled: Bool { all(slips.at * slips.at .< 0.25) }

        /// It's as it should be.
        fileprivate func still() {
            speed = .zero
            slips.settle()
        }

        /// `passed` seconds later. Whether it still changes.
        fileprivate func goOn(_ passed: Double) -> Bool {
            if grown == 1 { back = first.goes }
            grown = Line.grown(grown, passed, goes: on == nil && (first.goes || second.goes))
            return slips.step(passed) || grown < 1
        }

        /// How far its middle hangs beside the straight way.
        func hang(_ from: Spot, _ to: Spot) -> Spot {
            let way = to - from
            let far = max(way.long, 1)
            let sag = max(0.375 * far * (rest - far), 0).squareRoot()
            return turn ? Spot(0, min(sag * 0.2, 10)) : Spot(sag * 0.3 * abs(way.y) / far, sag * abs(way.x) / far)
        }

        /// It hangs there.
        fileprivate func hangs(_ off: Spot, _ middle: Spot?) { (self.off, self.middle) = (off, middle) }

        /// Its ends are there now, and it's slow to follow them, unless it's pulled that hard.
        fileprivate func swings(_ from: Spot, _ to: Spot, pulled: Double, _ passed: Double) {
            let (wanted, middle) = (hang(from, to), (from + to) / 2)
            if let before = self.middle { off -= (middle - before).clamped(to: 30) * 0.5 }
            self.middle = middle
            speed += ((wanted - off) * (90 + pulled * 9) - speed * 4.6) * passed
            off += speed * passed
        }

        fileprivate var swinging: Bool { speed.both > 1 }

        fileprivate func shift(_ way: Spot) { middle = middle.map { $0 + way } }
    }

    /// How a piece was seen to run, and from where to where.
    fileprivate struct Seen {
        let way: Course
        let from, until: Double

        func part(_ begin: Double, _ end: Double) -> Seen {
            func there(_ at: Double) -> Double { min(max((at - begin) / (end - begin), 0), 1) }
            return Seen(way: way.part(begin, end), from: there(from), until: there(until))
        }

        func then(_ next: Seen) -> Seen { Seen(way: way.then(next.way), from: 0, until: 1) }
        var back: Seen { Seen(way: way.back, from: 1 - until, until: 1 - from) }
    }

    /// What was to be seen of the line before something changed, and how those ran that hung past somebody who had left.
    private struct Before {
        let knots: [Knot]
        let links: [Seen]
        let ropes: [ObjectIdentifier: Course]

        func has(_ knot: Knot) -> Bool { knots.contains { $0 === knot } }

        /// From one to another, past everybody who was between them.
        func between(_ a: Knot, _ b: Knot) -> Seen? {
            guard let one = knots.firstIndex(where: { $0 === a }), let other = knots.firstIndex(where: { $0 === b }), one != other else { return nil }
            let all = links[min(one, other)..<max(one, other)]
            guard let first = all.first else { return nil }
            let whole = all.dropFirst().reduce(first) { $0.then($1) }
            return one < other ? whole : whole.back
        }
    }

    private(set) var knots: [Knot] = []
    private(set) var links: [Link] = []
    /// Those that hang by themselves. Instead of the pieces beside somebody who has left it's what will be there without them.
    private var ropes: [Link] = []
    /// How thick it is, and how much longer than the straight way.
    let thick: Double
    private let slack: Double
    /// How far the middle of a piece may hang down, however long it is.
    private let deepest: Double
    /// Between somebody's picture and the ring round it.
    private let room: Double
    /// Whoever leaves shrinks away. Otherwise they're gone at once.
    private let goodbye: Bool
    private var time = 0.0
    /// It's nowhere beyond these sides.
    private var sides = 0.0...0.0
    /// The line itself, and the names, wait until those who come from somewhere else are nearly there.
    private var rest = Later()
    var come: Double { rest.come }
    /// Nothing moves: whoever talks only shines.
    private var calm = false

    init(thick: Double, slack: Double, deepest: Double = .infinity, room: Double = 2, goodbye: Bool = false) {
        (self.thick, self.slack, self.deepest, self.room, self.goodbye) = (thick, slack, deepest, room, goodbye)
    }

    /// How large the picture of somebody is whose seat is that wide.
    func face(_ wide: Double) -> Double { max(wide - 2 * (thick + room), 1) }

    /// How round the corners of a moving picture are, by how high it is.
    static func corner(_ high: Double) -> Double { min(high * 0.17, 16) }

    /// Everybody who should be on it, in their order, where they belong, and where the line comes from and goes on to.
    /// With `calm` all of it is there at once. So is everybody with `atOnce`, if they don't still have to grow.
    /// Otherwise they go on `from` where they were shown till now, if they were.
    func set(
        sides: ClosedRange<Double>, people: [(Tied, Seat)], start: End? = nil, end: End? = nil, calm: Bool = false, atOnce: Bool = false,
        from: [String: Pose] = [:]
    ) {
        let before = calm || atOnce || come == 0 ? nil : seen()
        let first = knots.allSatisfy(\.end) && from.isEmpty
        (self.sides, self.calm) = (sides, calm)
        let known = Dictionary(knots.map { ($0.who.id, $0) }) { one, _ in one }
        func edge(_ id: String, _ end: End) -> Knot {
            let seat = Seat(at: end.at, width: 0)
            let knot = known[id] ?? Knot(Tied(id: id), seat, end: true)
            knot.turns(Tied(id: id, hue: end.hue), atOnce: true)
            (knot.seat, knot.at) = (seat, end.at)
            return knot
        }
        // Who isn't there any more, by who's before them and stays.
        let stay = Set(people.map(\.0.id))
        var left: [String?: [Knot]] = [:]
        var last: String?
        if goodbye, before != nil {
            for knot in knots where !knot.end {
                if stay.contains(knot.who.id) { last = knot.who.id } else { left[last, default: []].append(knot) }
            }
        }
        last = nil
        func leave(_ who: String?) -> [Knot] {
            let knots = left.removeValue(forKey: who) ?? []
            for knot in knots { knot.leaves() }
            return knots
        }
        var now = start.map { [edge(Self.start, $0)] } ?? []
        for (at, (who, seat)) in people.enumerated() {
            var old = known[who.id]
            if old != nil {
                now += leave(last)
                last = who.id
            } else if left[last]?.isEmpty == false {
                // Whoever is new has the place of somebody who has just left it.
                old = left[last]?.removeFirst()
            }
            old?.turns(who, atOnce: before == nil)
            if before != nil { old?.goes(to: seat.at) }
            // One after the other, the first time.
            let knot = old ?? Knot(who, seat, seed: Double(at) * 3.7 + 1, grown: first ? -0.16 * Double(at) : 0)
            let round = seat.height == nil
            let face = round ? face(seat.width) : faceIn(.small, CGSize(width: seat.width, height: seat.high))
            knot.belongs(seat, face: face, ring: round ? thick : min(thick, 4))
            if old == nil || atOnce { knot.settle() }
            if !atOnce, let pose = from[who.id] { knot.begins(pose) }
            now.append(knot)
        }
        now += leave(last)
        if let end { now.append(edge(Self.end, end)) }
        tie(now, before)
        if calm { settle() } else if !atOnce, !from.isEmpty { rest.again() }
    }

    /// What's to be seen of all of it just now.
    private func seen() -> Before {
        Before(
            knots: knots, links: links.map { Seen(way: course($0), from: $0.there.from, until: $0.there.until) },
            ropes: Dictionary(ropes.filter { rope in !links.contains { $0 === rope } }.map { (ObjectIdentifier($0), course($0)) }) { one, _ in one }
        )
    }

    /// From each of them to the next. What was there of it `before` goes on from how it was seen.
    private func tie(_ all: [Knot], _ before: Before?) {
        let (hung, old) = (ropes, ropes + links)
        func has(_ some: [Link], _ link: Link) -> Bool { some.contains { $0 === link } }
        func between(_ a: Knot, _ b: Knot) -> Link {
            let link = old.first { $0.first === a && $0.second === b } ?? Link(a, b)
            measure(link)
            return link
        }
        knots = all
        links = zip(all, all.dropFirst()).map(between)
        ropes = links
        for link in links { link.on = nil }
        guard let before else { return }
        var seen = [Seen?](repeating: nil, count: links.count)
        for (a, b) in around({ !before.has($0) }) {
            guard let whole = before.between(all[a], all[b]) else { continue }
            let count = Double(b - a)
            for at in a..<b { seen[at] = b - a == 1 ? whole : whole.part(Double(at - a) / count, Double(at - a + 1) / count) }
            // Whoever is new comes out of it.
            for at in (a + 1)..<max(b, a + 1) { all[at].comes(from: whole.way.at(Double(at - a) / count)) }
        }
        for (link, was) in zip(links, seen) {
            guard let was else { continue }
            if !has(old, link) { link.shows(was) }
            begins(link, was.way, new: !has(hung, link))
        }
        for (a, b) in around(\.goes) where b - a > 1 {
            let ways = (a..<b).compactMap { seen[$0]?.way }
            guard ways.count == b - a else { continue }
            let rope = between(all[a], all[b])
            begins(rope, before.ropes[ObjectIdentifier(rope)] ?? ways.dropFirst().reduce(ways[0]) { $0.then($1) }, new: !has(hung, rope))
            ropes.append(rope)
            let way = course(rope)
            for at in (a + 1)..<b where all[at].on !== rope { all[at].rides(rope, way) }
            for at in a..<b {
                links[at].on = rope
                begins(links[at], ways[at - a], new: false)
            }
        }
        ropes.removeAll { $0.on != nil }
    }

    /// Each one that isn't `inside` and the next such one, by where they are on the line.
    private func around(_ inside: (Knot) -> Bool) -> [(Int, Int)] {
        let others = knots.indices.filter { !inside(knots[$0]) }
        return Array(zip(others, others.dropFirst()))
    }

    /// How long a piece is when nobody pulls at it.
    private func measure(_ link: Link) {
        link.turn = !link.first.end && !link.second.end && (link.first.seat.out * link.second.seat.into).sum() > 0
        let far = max((to(link, home: true) - from(link, home: true)).long, 1)
        // `hang`, the other way round.
        let most = 1 + deepest * deepest / (0.375 * far * far)
        link.rest = far * (link.turn ? 1.25 : min(slack, most))
    }

    /// That's how it has been `seen` until now: it goes on from there, also if it hangs by itself only from now on.
    private func begins(_ link: Link, _ seen: Course, new: Bool) {
        var way = course(link)
        link.slips(leaves: shortest(seen.leaves - way.leaves), comes: shortest(seen.comes - way.comes))
        if new {
            let (from, to) = (from(link), to(link))
            link.hangs(link.hang(from, to), (from + to) / 2)
        }
        way = course(link)
        link.slips(one: seen.one - way.one, two: seen.two - way.two)
    }

    /// Places are counted from somewhere else now.
    func shift(_ way: Spot) {
        for knot in knots {
            knot.at += way
            knot.seat.at += way
            knot.held = knot.held.map { $0 + way }
        }
        for rope in ropes { rope.shift(way) }
    }

    /// Nobody is on it any more.
    func clear() { (knots, links, ropes) = ([], [], []) }

    /// Where everybody is, and what they look like there.
    func poses() -> [String: Pose] {
        Dictionary(knots.filter { !$0.end }.map { ($0.who.id, $0.pose.drawn) }) { one, _ in one }
    }

    static let start = "\u{1}"
    static let end = "\u{2}"

    /// Everything is where it belongs, at once.
    func settle() {
        rest.atOnce()
        if knots.contains(where: \.goes) { tie(knots.filter { !$0.goes }, nil) }
        for knot in knots {
            knot.settle()
            (knot.loud, knot.grown, knot.held) = (0, 1, nil)
        }
        for link in links {
            link.still()
            link.grown = 1
            link.hangs(link.hang(from(link), to(link)), nil)
        }
    }

    /// Where somebody is on it, also when somebody else has just got their place.
    func knot(_ id: String) -> Knot? { knots.first { $0.who.id == id } ?? knots.first { $0.was?.id == id } }

    /// How much there's to see of them, if somebody else has just got their place, or they've got somebody's.
    func seen(_ id: String) -> Double {
        guard let knot = knot(id) else { return 0 }
        return knot.who.id != id ? 1 - knot.turned : (knot.was?.id ?? id) != id ? knot.turned : 1
    }

    /// Whoever's there, and stays.
    private func there(_ id: String) -> Knot? { knots.first { $0.who.id == id && !$0.goes } }

    /// How loud somebody looks.
    func loud(_ knot: Knot) -> Double { calm ? knot.louder : knot.loud }

    /// Whoever's there.
    func under(_ spot: Spot) -> String? {
        knots.first { knot in
            guard !knot.end, !knot.goes else { return false }
            let (off, pose) = (spot - knot.at, knot.pose.drawn)
            if pose.round > 0.5 { return off.long < pose.place.width / 2 }
            return abs(off.x) < pose.place.width / 2 && abs(off.y) < pose.place.height / 2
        }?.who.id
    }

    func setLoud(_ id: String, _ loud: Double) { there(id)?.louder = min(max(loud, 0), 1) }

    /// Hold somebody there, or let go.
    func hold(_ id: String, at spot: Spot?) { there(id)?.held = spot }

    /// Give the line a push where somebody is.
    func pluck(_ id: String, power: Double) {
        knot(id)?.speed.y += power * 0.6
        for link in links where link.first.who.id == id || link.second.who.id == id { link.speed.y += power }
    }

    /// `passed` seconds later; `sway` from 0 to 1 is how much they move by themselves. Returns whether anything
    /// still moves.
    @discardableResult
    func step(_ passed: Double, sway: Double) -> Bool {
        let passed = min(max(passed, 0), 0.03)
        time += passed
        var busy = rest.step(passed) || sway > 0
        for knot in knots { knot.force = .zero }
        for rope in ropes {
            let pull = pull(rope) * 170
            rope.first.force += pull
            rope.second.force -= pull
        }
        for knot in knots where !knot.end {
            if knot.turn(passed) { busy = true }
            if knot.on != nil { continue }
            var (to, stiff, damp) = (knot.seat.at, 70.0, 10.0)
            if let held = knot.held {
                (to, stiff, damp) = (held, 420, 34)
                knot.hasCome()
            } else {
                to.x += sway * sin(time * 0.55 + knot.seed) * 3
                to.y += sway * sin(time * 0.8 + knot.seed * 1.7) * 4 - knot.loud * 3
            }
            // On the way from somewhere else they move as the pictures do.
            if knot.comes { (stiff, damp) = (Springs.pull, 2 * Springs.pull.squareRoot() * Springs.brake) }
            knot.force += (to - knot.at) * stiff - knot.speed * damp
            knot.speed += knot.force * passed
            knot.at += knot.speed * passed
            let (far, fast) = ((knot.at - to).both, knot.speed.both)
            if far < 1, fast < 10 { knot.hasCome() }
            // It's there with the voice, and goes a little after it.
            knot.loud += (knot.louder - knot.loud) * min(passed * (knot.louder > knot.loud ? 40 : 9), 1)
            busy = busy || knot.held != nil || knot.comes || knot.loud > 0.02 || far > 0.15 || fast > 0.6
        }
        for link in links where link.on != nil { if link.goOn(passed) { busy = true } }
        for rope in ropes {
            if rope.goOn(passed) { busy = true }
            let (from, to) = (from(rope), to(rope))
            if come == 0 {
                // As long as there's nothing to see of it, it hangs as if they had always been there.
                rope.still()
                rope.hangs(rope.hang(from, to), (from + to) / 2)
            } else {
                rope.swings(from, to, pulled: pull(rope).long, passed)
            }
            busy = busy || rope.swinging
        }
        for knot in knots { if let rope = knot.on { knot.goes(with: course(rope), passed) } }
        if knots.contains(where: over) { tie(knots.filter { !over($0) }, seen()) }
        return busy
    }

    /// How much is there of somebody, or of a piece of the line, `passed` seconds later.
    fileprivate static func grown(_ grown: Double, _ passed: Double, goes: Bool) -> Double {
        goes ? max(grown - passed * 4, 0) : min(grown + passed * 3.4, 1)
    }

    /// There's nothing left to see of somebody who has left, nor of them having been there.
    private func over(_ knot: Knot) -> Bool {
        knot.goes && knot.grown <= 0
            && links.allSatisfy { $0.first !== knot && $0.second !== knot || ($0.on != nil ? $0.settled : $0.grown <= 0) }
    }

    /// How much longer a piece is than it should be, and where to: it pulls at both. That it's still tied to other sides of
    /// them doesn't count.
    private func pull(_ link: Link) -> Spot {
        let (a, b) = (link.first, link.second)
        if a.comes || b.comes { return .zero }
        let way = tip(b, angle(link, b, a, b.seat.into, false)) - tip(a, angle(link, a, b, a.seat.out, false))
        let far = max(way.long, 1)
        return way / far * max(far - link.rest, 0)
    }

    // MARK: How it runs

    /// The angle at which a piece leaves who it begins at; at `home`, where they belong.
    func leaves(_ link: Link, home: Bool = false) -> Double {
        angle(link, link.first, link.second, link.first.seat.out, home) + (home ? 0 : link.leaves)
    }

    /// And at which it comes to the next one.
    func comes(_ link: Link, home: Bool = false) -> Double {
        angle(link, link.second, link.first, link.second.seat.into, home) + (home ? 0 : link.comes)
    }

    private func angle(_ link: Link, _ knot: Knot, _ other: Knot, _ side: Spot, _ home: Bool) -> Double {
        let round = home ? knot.seat.height == nil ? 1 : 0 : knot.round
        if round == 0 || link.turn { return side.degrees }
        // Of something round, the point that's nearest.
        let way = home ? other.seat.at - knot.seat.at : other.at - knot.at
        return side.degrees + shortest(way.degrees - side.degrees) * round
    }

    /// Where a piece begins, at the edge of what it's tied to.
    func from(_ link: Link, home: Bool = false) -> Spot { tip(link.first, leaves(link, home: home), home: home) }

    /// Where it ends.
    func to(_ link: Link, home: Bool = false) -> Spot { tip(link.second, comes(link, home: home), home: home) }

    private func tip(_ knot: Knot, _ angle: Double, home: Bool = false) -> Spot {
        let middle = home ? knot.seat.at : knot.at
        if knot.end { return middle }
        let pose = home ? knot.looks.home : knot.looks.now
        let size = Spot(pose.place.width, pose.place.height) * (home ? 1 : knot.scale)
        let way = Spot.towards(angle)
        let edge = way * size / (2 * max(abs(way.x), abs(way.y)))
        return middle + edge + (way * (min(size.x, size.y) / 2) - edge) * pose.round
    }

    /// How it runs just now.
    func course(_ link: Link) -> Course {
        if let all = link.on { return course(link, of: all) }
        let (from, to) = (from(link), to(link))
        let (one, two) = bends(link, from, to)
        return Course(from: from, one: one + link.one, two: two + link.two, to: to, leaves: leaves(link), comes: comes(link))
    }

    /// The same if it's only a part of another one: of that, what's between the edges of both.
    private func course(_ link: Link, of all: Link) -> Course {
        let (a, b, way) = (link.first, link.second, course(all))
        func half(_ knot: Knot) -> Double {
            let place = knot.pose.drawn.place
            return min(place.width, place.height) / 2
        }
        let begin = a.on == nil ? 0 : way.edge(a.at, half(a), from: a.along, to: 1)
        let end = b.on == nil ? 1 : way.edge(b.at, half(b), from: b.along, to: 0)
        let part = way.part(min(begin, end), max(begin, end))
        let leaves = (a.on == nil ? part.leaves : (part.from - a.at).degrees) + link.leaves
        let comes = (b.on == nil ? part.comes : (part.to - b.at).degrees) + link.comes
        return Course(from: tip(a, leaves), one: part.one + link.one, two: part.two + link.two, to: tip(b, comes), leaves: leaves, comes: comes)
    }

    /// The two points a piece bends towards.
    private func bends(_ link: Link, _ from: Spot, _ to: Spot) -> (Spot, Spot) {
        let (a, b) = (link.first.seat, link.second.seat)
        guard link.turn else {
            let off = link.off * 4 / 3
            return (from + (to - from) / 3 + off, from + (to - from) * 2 / 3 + off)
        }
        var room = Double.greatestFiniteMagnitude
        if a.out.x > 0 { room = sides.upperBound - max(from.x, to.x) }
        if a.out.x < 0 { room = min(from.x, to.x) - sides.lowerBound }
        let round = min(max(min((to - from).long * 0.7, (room - 12) * 1.33), 16), 190)
        func within(_ x: Double) -> Double {
            let (least, most) = (sides.lowerBound + 6, sides.upperBound - 6)
            return min(max(x, least - round * 0.3), max(most + round * 0.3, least))
        }
        // Around the one that's wider, too.
        var outer = (from.x, to.x)
        if a.out.x > 0 { outer = (max(from.x, to.x) + round, max(from.x, to.x) + round) }
        if a.out.x < 0 { outer = (min(from.x, to.x) - round, min(from.x, to.x) - round) }
        return (
            Spot(within(outer.0 + link.off.x), from.y + a.out.y * round + link.off.y),
            Spot(within(outer.1 + link.off.x), to.y + b.into.y * round + link.off.y)
        )
    }

    /// One of the points along a piece that runs like that, `part` of the way, with the waves of whoever talks at its ends.
    func point(_ link: Link, _ course: Course, _ part: Double) -> Spot {
        let spot = course.at(part)
        let (a, b) = (link.first, link.second)
        if a.loud < 0.02 && b.loud < 0.02 { return spot }
        let (way, far) = (course.way(part), (course.to - course.from).long)
        return spot + Spot(-way.y, way.x) / max(way.long, 0.001) * (wave(a, part, far) + wave(b, 1 - part, far))
    }

    private func wave(_ knot: Knot, _ part: Double, _ far: Double) -> Double {
        let along = part * far
        let fade = min(part * 7, 1) * pow(max(1 - part, 0), 0.8)
        let slow = sin(along * 0.085 - time * 23 + knot.seed) * 6
        let fast = sin(along * 0.16 - time * 37 + knot.seed * 2) * 3
        return knot.loud * fade * (slow + fast) * min(max(far / 150, 0.25), 1)
    }

    /// Points along what there's to see of a piece.
    func points(_ at: Int, count: Int) -> [Spot] {
        let (link, course, there) = (links[at], course(links[at]), links[at].there)
        return (0...count).map { point(link, course, there.from + (there.until - there.from) * Double($0) / Double(count)) }
    }

    /// What a piece is a part of while somebody at one of its ends has just come or leaves: of what runs without them, from
    /// there to there.
    func part(_ link: Link) -> (all: Link, begin: Double, end: Double)? {
        let (a, b) = (link.first, link.second)
        if let rope = link.on { return (rope, a.on == nil ? 0 : a.along, b.on == nil ? 1 : b.along) }
        if link.grown < 1 || a.stays && b.stays { return nil }
        guard let at = links.firstIndex(where: { $0 === link }), let first = links[...at].lastIndex(where: { $0.first.stays }),
              let last = links[at...].firstIndex(where: { $0.second.stays })
        else { return nil }
        let many = Double(last - first + 1)
        let all = Link(links[first].first, links[last].second)
        measure(all)
        return (all, Double(at - first) / many, Double(at - first + 1) / many)
    }
}

private extension SIMD2 where Scalar == Double {
    func clamped(to most: Double) -> Self { clamped(lowerBound: Self(-most, -most), upperBound: Self(most, most)) }

    /// How far it is across and down.
    var both: Double { abs(x) + abs(y) }
}
