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
/// pictures say where everybody belongs. (The computers' one is desktop/src/look/line.rs.)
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
    struct Knot {
        fileprivate(set) var who: Tied
        fileprivate(set) var seat: Seat
        /// Their middle.
        fileprivate(set) var at: Spot
        fileprivate var speed = Spot.zero
        /// They come from somewhere else: until they're there, the line doesn't pull at anybody beside them.
        fileprivate var comes = false
        /// What they look like, as that changes on the way from one seat to another. Where they are is no part of it.
        fileprivate var looks = Springs()
        /// How loud they are, from 0 to 1, and what that's going towards.
        fileprivate(set) var loud = 0.0
        fileprivate(set) var louder = 0.0
        /// From 0, when they've just come, to 1.
        fileprivate(set) var grown = 1.0
        fileprivate(set) var held: Spot?
        /// So not all sway alike.
        fileprivate var seed = 0.0
        /// Not a person but where the line comes from or goes on to.
        fileprivate(set) var end = false

        fileprivate init(_ who: Tied, _ seat: Seat) { (self.who, self.seat, at) = (who, seat, seat.at) }

        /// 1 when they're as large as they should be.
        var scale: Double {
            let grown = min(max(grown, 0), 1)
            return (1 - pow(1 - grown, 3)) * (1 + loud * (seat.height == nil ? 0.03 : 0.006))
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

        /// There, with a face that large and a ring that thick.
        fileprivate mutating func belongs(_ seat: Seat, face: Double, ring: Double) {
            self.seat = seat
            looks.home = Pose(
                place: CGRect(x: 0, y: 0, width: seat.width, height: seat.high), face: face, ring: ring, round: seat.height == nil ? 1 : 0,
                corners: SIMD4(repeating: Line.corner(seat.high))
            )
        }

        /// They are where they belong, at once.
        fileprivate mutating func settle() {
            (at, speed, comes) = (seat.at, .zero, false)
            looks.settle()
        }

        /// They go on from where they were shown till now.
        fileprivate mutating func begins(_ pose: Pose) {
            (at, speed, comes) = (Spot(pose.place.midX, pose.place.midY), .zero, true)
            (grown, held) = (1, nil)
            var pose = pose
            pose.place.origin = .zero
            looks.begins(pose)
        }
    }

    /// A piece of the line between two of them.
    struct Link {
        /// How far its middle is from the straight way.
        var off = Spot.zero
        var speed = Spot.zero
        /// How long it is without being pulled.
        var rest = 0.0
        var middle: Spot?
        /// It goes around, from one row to the next.
        var turn = false
        let first: String
        let second: String

        /// How far its middle hangs beside the straight way.
        func hang(_ from: Spot, _ to: Spot) -> Spot {
            let way = to - from
            let far = max(way.long, 1)
            let sag = max(0.375 * far * (rest - far), 0).squareRoot()
            return turn ? Spot(0, min(sag * 0.2, 10)) : Spot(sag * 0.3 * abs(way.y) / far, sag * abs(way.x) / far)
        }
    }

    private(set) var knots: [Knot] = []
    private(set) var links: [Link] = []
    /// How thick it is, and how much longer than the straight way.
    let thick: Double
    private let slack: Double
    /// How far the middle of a piece may hang down, however long it is.
    private let deepest: Double
    /// Between somebody's picture and the ring round it.
    private let room: Double
    private var time = 0.0
    /// It's nowhere beyond these sides.
    private var sides = 0.0...0.0
    /// The line itself, and the names, wait until those who come from somewhere else are nearly there.
    private var rest = Later()
    var come: Double { rest.come }
    /// Nothing moves: whoever talks only shines.
    private var calm = false

    init(thick: Double, slack: Double, deepest: Double = .infinity, room: Double = 2) {
        (self.thick, self.slack, self.deepest, self.room) = (thick, slack, deepest, room)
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
        (self.sides, self.calm) = (sides, calm)
        var before = Dictionary(knots.filter { !$0.end }.map { ($0.who.id, $0) }) { one, _ in one }
        let first = before.isEmpty && from.isEmpty
        func edge(_ id: String, _ end: End) -> Knot {
            var knot = Knot(Tied(id: id, hue: end.hue), Seat(at: end.at, width: 0))
            knot.end = true
            return knot
        }
        var now = start.map { [edge(Self.start, $0)] } ?? []
        for (at, (who, seat)) in people.enumerated() {
            let known = before.removeValue(forKey: who.id)
            var knot = known ?? Knot(who, seat)
            knot.who = who
            let size = CGSize(width: seat.width, height: seat.high)
            knot.belongs(
                seat, face: seat.height == nil ? face(seat.width) : faceIn(.small, size), ring: seat.height == nil ? thick : min(thick, 4)
            )
            if known == nil {
                // One after the other, the first time.
                (knot.grown, knot.seed) = (first ? -0.16 * Double(at) : 0, Double(at) * 3.7 + 1)
            }
            if known == nil || atOnce { knot.settle() }
            if !atOnce, let pose = from[who.id] { knot.begins(pose) }
            now.append(knot)
        }
        if let end { now.append(edge(Self.end, end)) }
        knots = now
        var old = links
        links = zip(knots, knots.dropFirst()).map { a, b in
            let known = old.firstIndex { $0.first == a.who.id && $0.second == b.who.id }.map { old.remove(at: $0) }
            var link = known ?? Link(first: a.who.id, second: b.who.id)
            link.turn = !a.end && !b.end && (a.seat.out * b.seat.into).sum() > 0
            return link
        }
        for at in links.indices {
            let (from, to) = tips(at, home: true)
            let far = max((to - from).long, 1)
            // `hang`, the other way round.
            let most = 1 + deepest * deepest / (0.375 * far * far)
            links[at].rest = far * (links[at].turn ? 1.25 : min(slack, most))
            if atOnce { links[at].middle = nil }
        }
        if calm { settle() } else if !atOnce, !from.isEmpty { rest.again() }
    }

    /// Places are counted from somewhere else now.
    func shift(_ way: Spot) {
        for at in knots.indices {
            knots[at].at += way
            knots[at].seat.at += way
            knots[at].held = knots[at].held.map { $0 + way }
        }
        for at in links.indices { links[at].middle = links[at].middle.map { $0 + way } }
    }

    /// Nobody is on it any more.
    func clear() { (knots, links) = ([], []) }

    /// Where everybody is, and what they look like there.
    func poses() -> [String: Pose] {
        Dictionary(knots.filter { !$0.end }.map { ($0.who.id, $0.pose.drawn) }) { one, _ in one }
    }

    static let start = "\u{1}"
    static let end = "\u{2}"

    /// Everything is where it belongs, at once.
    func settle() {
        rest.atOnce()
        for at in knots.indices {
            knots[at].settle()
            (knots[at].loud, knots[at].grown, knots[at].held) = (0, 1, nil)
        }
        for at in links.indices {
            let (from, to) = tips(at)
            links[at].off = links[at].hang(from, to)
            links[at].speed = .zero
            links[at].middle = nil
        }
    }

    func knot(_ id: String) -> Knot? { knots.first { $0.who.id == id } }

    /// How loud somebody looks.
    func loud(_ knot: Knot) -> Double { calm ? knot.louder : knot.loud }

    /// Whoever's there.
    func under(_ spot: Spot) -> String? {
        knots.first { knot in
            guard !knot.end else { return false }
            let (off, pose) = (spot - knot.at, knot.pose.drawn)
            if pose.round > 0.5 { return off.long < pose.place.width / 2 }
            return abs(off.x) < pose.place.width / 2 && abs(off.y) < pose.place.height / 2
        }?.who.id
    }

    func setLoud(_ id: String, _ loud: Double) {
        if let at = knots.firstIndex(where: { $0.who.id == id }) { knots[at].louder = min(max(loud, 0), 1) }
    }

    /// Hold somebody there, or let go.
    func hold(_ id: String, at spot: Spot?) {
        if let at = knots.firstIndex(where: { $0.who.id == id }) { knots[at].held = spot }
    }

    /// Give the line a push where somebody is.
    func pluck(_ id: String, power: Double) {
        if let at = knots.firstIndex(where: { $0.who.id == id }) { knots[at].speed.y += power * 0.6 }
        for at in links.indices where links[at].first == id || links[at].second == id { links[at].speed.y += power }
    }

    /// `passed` seconds later; `sway` from 0 to 1 is how much they move by themselves. Returns whether anything
    /// still moves.
    @discardableResult
    func step(_ passed: Double, sway: Double) -> Bool {
        let passed = min(max(passed, 0), 0.03)
        time += passed
        var busy = rest.step(passed) || sway > 0
        // How far each piece is pulled, and where to.
        let pulls: [(pull: Double, way: Spot)] = links.indices.map { at in
            let (from, to) = tips(at)
            let far = max((to - from).long, 1)
            let free = knots[at].comes || knots[at + 1].comes
            return (free ? 0 : max(far - links[at].rest, 0), (to - from) / far)
        }
        for at in knots.indices where !knots[at].end {
            // The link before this one ends here, the one after begins here.
            var force = Spot.zero
            if at > 0 { force -= pulls[at - 1].way * pulls[at - 1].pull * 170 }
            if at < pulls.count { force += pulls[at].way * pulls[at].pull * 170 }
            var knot = knots[at]
            var (to, stiff, damp) = (knot.seat.at, 70.0, 10.0)
            // On the way from somewhere else they move as the pictures do.
            if knot.comes { (stiff, damp) = (Springs.pull, 2 * Springs.pull.squareRoot() * Springs.brake) }
            if let held = knot.held {
                (to, stiff, damp) = (held, 420, 34)
                knot.comes = false
            } else {
                to.x += sway * sin(time * 0.55 + knot.seed) * 3
                to.y += sway * sin(time * 0.8 + knot.seed * 1.7) * 4 - knot.loud * 3
            }
            force += (to - knot.at) * stiff - knot.speed * damp
            knot.speed += force * passed
            knot.at += knot.speed * passed
            let (far, fast) = ((knot.at - to).both, knot.speed.both)
            if far < 1, fast < 10 { knot.comes = false }
            // It's there with the voice, and goes a little after it.
            knot.loud += (knot.louder - knot.loud) * min(passed * (knot.louder > knot.loud ? 40 : 9), 1)
            knot.grown = min(knot.grown + passed * 3.4, 1)
            let changes = knot.looks.step(passed)
            busy = busy || changes || knot.held != nil || knot.comes || knot.grown < 1 || knot.loud > 0.02 || far > 0.15 || fast > 0.6
            knots[at] = knot
        }
        for at in links.indices {
            let (from, to) = tips(at)
            var link = links[at]
            let wanted = link.hang(from, to)
            let middle = (from + to) / 2
            // It's slow to follow when its ends move.
            if let before = link.middle { link.off -= (middle - before).clamped(to: 30) * 0.5 }
            link.middle = middle
            link.speed += ((wanted - link.off) * (90 + pulls[at].pull * 9) - link.speed * 4.6) * passed
            link.off += link.speed * passed
            // As long as there's nothing to see of it, it hangs as if they had always been there.
            if come == 0 { (link.off, link.speed) = (wanted, .zero) }
            busy = busy || link.speed.both > 1
            links[at] = link
        }
        return busy
    }

    /// Where a piece begins and ends, at the edges of what it's tied to; at `home`, where those belong.
    func tips(_ at: Int, home: Bool = false) -> (from: Spot, to: Spot) {
        let (a, b) = (knots[at], knots[at + 1])
        let (from, to) = (home ? a.seat.at : a.at, home ? b.seat.at : b.at)
        func tip(_ knot: Knot, _ middle: Spot, _ side: Spot, _ way: Spot) -> Spot {
            guard !knot.end else { return middle }
            let pose = home ? knot.looks.home : knot.looks.now
            let size = Spot(pose.place.width, pose.place.height) * (home ? 1 : knot.scale)
            let edge = side * size / 2
            guard pose.round > 0, !links[at].turn else { return middle + edge }
            // Of something round, the point that's nearest.
            let near = way / max(way.long, 1) * (min(size.x, size.y) / 2)
            return middle + edge + (near - edge) * pose.round
        }
        return (tip(a, from, a.seat.out, to - from), tip(b, to, b.seat.into, from - to))
    }

    /// The two points a piece bends towards.
    func bends(_ at: Int, _ from: Spot, _ to: Spot) -> (Spot, Spot) {
        let link = links[at]
        let (a, b) = (knots[at].seat, knots[at + 1].seat)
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

    /// Points along a piece, with the waves of whoever talks at its ends.
    func points(_ at: Int, count: Int) -> [Spot] {
        let (from, to) = tips(at)
        let (one, two) = bends(at, from, to)
        let far = (to - from).long
        let (a, b) = (knots[at], knots[at + 1])
        let high = min(max(far / 150, 0.25), 1)
        func wave(_ knot: Knot, _ part: Double) -> Double {
            let along = part * far
            let fade = min(part * 7, 1) * pow(max(1 - part, 0), 0.8)
            let slow = sin(along * 0.085 - time * 23 + knot.seed) * 6
            let fast = sin(along * 0.16 - time * 37 + knot.seed * 2) * 3
            return knot.loud * fade * (slow + fast) * high
        }
        return (0...count).map { step in
            let u = Double(step) / Double(count)
            let v = 1 - u
            // In parts, which are quicker to compile.
            let (p, q, r, s) = (from * (v * v * v), one * (3 * v * v * u), two * (3 * v * u * u), to * (u * u * u))
            let spot = p + q + r + s
            if a.loud < 0.02 && b.loud < 0.02 { return spot }
            let (x, y, z) = ((one - from) * (3 * v * v), (two - one) * (6 * v * u), (to - two) * (3 * u * u))
            let way = x + y + z
            return spot + Spot(-way.y, way.x) / max(way.long, 0.001) * (wave(a, u) + wave(b, v))
        }
    }
}

private extension SIMD2 where Scalar == Double {
    func clamped(to most: Double) -> Self { clamped(lowerBound: Self(-most, -most), upperBound: Self(most, most)) }

    /// How far it is across and down.
    var both: Double { abs(x) + abs(y) }
}
