import Foundation
import Observation

// What everything on a call's page has in common, so that whoever is shown in another way goes on without a break.
// (Android's one is look/Spot.kt.)

/// Where somebody is on a call's page just now, and what they look like there. When they're shown in another way, on the
/// line or among the pictures, they go on from here.
struct Pose: Equatable {
    var place: CGRect
    /// How large their face is, in the middle of it, and how thick the ring round it is, if there's one.
    var face = 0.0
    var ring = 0.0
    /// From 0, a picture with corners, to 1: round.
    var round = 0.0
    /// How round the corners are that it has, or would have: the upper left one, and on from there to the right.
    var corners = SIMD4<Double>.zero
    /// How high it lies above the others.
    var lift = 0.0
    /// How much of it there's to see, from 0 to 1.
    var there = 1.0
    /// How much larger it's drawn than all that, from its middle.
    var scale = 1.0

    /// As round as its corners are.
    var cut: SIMD4<Double> { corners + (SIMD4(repeating: min(place.width, place.height) / 2) - corners) * round }

    /// It's a large one among the pictures: nothing is left of a small one's ring, shadow or shape.
    var large: Bool { round == 0 && ring == 0 && lift == 0 }

    /// The same without being drawn larger.
    var drawn: Pose {
        let (across, down) = (place.width * (1 - scale) / 2, place.height * (1 - scale) / 2)
        var pose = self
        (pose.place, pose.face, pose.ring, pose.scale) = (place.insetBy(dx: across, dy: down), face * scale, ring * scale, 1)
        return pose
    }

    /// The same, so far from there.
    func moved(_ way: Spot) -> Pose {
        var pose = self
        pose.place = place.offsetBy(dx: way.x, dy: way.y)
        return pose
    }
}

/// Some numbers on their way to what they should be, each as if a spring pulled it there.
struct Pulled<Numbers: SIMD> where Numbers.Scalar == Double {
    var at = Numbers.zero
    var speed = Numbers.zero
    var goal = Numbers.zero

    /// They're what they should be.
    var rests: Bool { at == goal }

    /// So they are, at once.
    mutating func settle() { (at, speed) = (goal, .zero) }

    /// `passed` seconds later. Whether they still move.
    mutating func step(
        _ passed: Double, pull: Numbers = Numbers(repeating: Springs.pull),
        brake: Numbers = Numbers(repeating: 2 * Springs.pull.squareRoot() * Springs.brake)
    ) -> Bool {
        let left = goal - at
        let rests = (left * left) .< 0.0025 .& (speed * speed) .< 1
        speed += (left * pull - speed * brake) * passed
        at += speed * passed
        at.replace(with: goal, where: rests)
        speed.replace(with: 0, where: rests)
        return !all(rests)
    }
}

/// All of a pose on its way to what it should be.
struct Springs {
    /// How strongly they pull, and how much of a brake they have: with 1 they'd never go too far.
    static let pull = 190.0
    static let brake = 0.86

    private var moment = Pulled<SIMD16<Double>>()

    var now: Pose { Pose(moment.at) }
    var place: CGRect { Pose.place(moment.at) }

    /// What it should be.
    var home: Pose {
        get { Pose(moment.goal) }
        set { moment.goal = newValue.numbers }
    }

    /// It's where it should be, in every way.
    var rests: Bool { moment.rests }

    /// So it is, at once.
    mutating func settle() { moment.settle() }

    /// It stays as it is now.
    mutating func stays() { moment.goal = moment.at }

    /// It goes on from there.
    mutating func begins(_ pose: Pose) { (moment.at, moment.speed) = (pose.numbers, .zero) }

    /// It's in that place now, and looks as it did.
    mutating func lies(_ place: CGRect) {
        var pose = now
        pose.place = place
        begins(pose)
    }

    /// Places are counted from somewhere else now: it's all so far from there, and goes on as fast.
    mutating func shift(_ way: Spot) {
        for which in 0..<2 {
            moment.at[which] += way[which]
            moment.goal[which] += way[which]
        }
    }

    /// Its upper left corner goes that fast now.
    mutating func push(_ way: Spot) { (moment.speed[0], moment.speed[1]) = (way.x, way.y) }

    /// `passed` seconds later. A finger has its upper left corner there, if it's `held`, and it doesn't lag behind that.
    /// Whether it still moves.
    mutating func step(_ passed: Double, held: Spot? = nil) -> Bool {
        guard let held else { return moment.step(passed) }
        let home = moment.goal
        (moment.goal[0], moment.goal[1]) = (held.x, held.y)
        defer { moment.goal = home }
        var pull = SIMD16(repeating: Self.pull)
        var brake = SIMD16(repeating: 2 * Self.pull.squareRoot() * Self.brake)
        for which in 0..<4 { (pull[which], brake[which]) = (700, 2 * 700.0.squareRoot()) }
        return moment.step(passed, pull: pull, brake: brake)
    }
}

private extension Pose {
    /// One of them matters about as much as a point does.
    var numbers: SIMD16<Double> {
        SIMD16(
            place.minX, place.minY, place.width, place.height, face, ring, round * 100, lift,
            corners[0], corners[1], corners[2], corners[3], 0, 0, 0, 0
        )
    }

    init(_ numbers: SIMD16<Double>) {
        self.init(
            place: Self.place(numbers), face: max(numbers[4], 1), ring: max(numbers[5], 0), round: min(max(numbers[6] / 100, 0), 1),
            corners: pointwiseMax(SIMD4(numbers[8], numbers[9], numbers[10], numbers[11]), .zero), lift: max(numbers[7], 0)
        )
    }

    static func place(_ numbers: SIMD16<Double>) -> CGRect {
        CGRect(x: numbers[0], y: numbers[1], width: max(numbers[2], 1), height: max(numbers[3], 1))
    }
}

/// What only comes once everybody is nearly where they belong, and goes quickly.
struct Later {
    /// Seconds until it comes, and how long that takes; and to go.
    private static let waits = 0.16
    private static let comes = 0.26
    private static let goes = 0.12
    private var since = waits + comes

    /// How much of it there's to see, from 0 to 1.
    private(set) var come = 1.0
    /// It isn't wanted any more.
    private(set) var ends = false
    /// And there's nothing left to see of it.
    var over: Bool { ends && come == 0 }

    mutating func again() { go(on: 0) }
    mutating func atOnce() { go(on: Self.waits + Self.comes) }
    mutating func end() { ends = true }

    /// `passed` seconds later. Whether there's more to come, or to go.
    mutating func step(_ passed: Double) -> Bool {
        if ends {
            come = max(come - passed / Self.goes, 0)
            return come > 0
        }
        go(on: min(since + passed, Self.waits + Self.comes))
        return since < Self.waits + Self.comes
    }

    private mutating func go(on now: Double) {
        since = now
        come = min(max((since - Self.waits) / Self.comes, 0), 1)
    }
}

/// Something that moves for as long as there's a reason to. Whatever shows a part of it reads one of the numbers, and is
/// drawn again once that's another one.
@MainActor @Observable
class Moves {
    /// Another one whenever somebody is elsewhere, or looks different there.
    private(set) var places = 0
    /// Another one with each picture, also if only the line trembles.
    private(set) var pictures = 0
    /// Something is still on its way.
    private(set) var awake = false
    /// Asked before each picture: everybody is as loud as they talk. Whether anybody does.
    @ObservationIgnored var hears: () -> Bool = { false }
    @ObservationIgnored private var last: Date?
    /// How many seconds it went on by then.
    @ObservationIgnored private var each = 0.0

    /// Somebody is on their way.
    var gliding: Bool { true }

    /// Somebody talks.
    func heard() {}

    /// It's so many seconds later. Whether anything still moves.
    func move(_ passed: Double) -> Bool { false }

    /// Something is new. With `still`, that's all there is to see of it.
    func wake(still: Bool = false) {
        places += 1
        pictures += 1
        if still { awake = false } else if !awake { (awake, last) = (true, nil) }
    }

    /// Goes on until then.
    final func step(to now: Date) {
        guard awake else { return }
        // When a picture takes long, as a lot is new, they go on from where they were seen last, and don't make up for it:
        // the one after it is there as soon as ever.
        let passed = last.map { min(max(now.timeIntervalSince($0), 0), each * 1.25, 0.035) } ?? 1 / 60
        (last, each) = (now, max(passed, 1 / 120))
        if hears() { heard() }
        let glided = gliding
        // In small steps, also where the screen is slower.
        let steps = max(Int((passed / 0.02).rounded(.up)), 1)
        var busy = false
        for _ in 0..<steps { busy = move(passed / Double(steps)) }
        // The last bit of the way as well.
        if gliding || glided { places += 1 }
        pictures += 1
        if !busy { awake = false }
    }
}
