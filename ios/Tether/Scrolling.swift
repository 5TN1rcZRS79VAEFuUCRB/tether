import Foundation

// How a chat's list moves (MessageList.swift shows it). Apart from UIKit, so that all of it can be tried out by itself.

/// Where the rows of a long list are.
///
/// Only those around the window are made, one right under the other, each as high as it really is. The rest counts only
/// for how far the list can be scrolled, and there a guess will do: when a row turns out to be higher than that, the list
/// begins a bit further up, and nothing that shows has to move for it.
struct RowPlaces {
    struct Place: Equatable {
        let id: String
        var top: CGFloat
        var high: CGFloat
        var end: CGFloat { top + high }
    }

    /// What stays where it is while rows come, go or grow.
    enum Hold {
        /// What shows: the first row that begins in the window.
        case window
        /// The end of the last one that's made.
        case end
        /// The end of this one, but if that's under the window.
        case row(String)
    }

    /// Somewhere in the list.
    enum Spot: Equatable {
        case top, end
        /// This row in the middle of the window, or as near to that as the list's ends allow.
        case middle(String)
        /// This row near its top, with the end of what's before it over it.
        case upper(String)
        /// All of this row, no further than that takes.
        case seen(String)

        /// The row it's at, if it isn't one of the list's ends.
        var row: String? {
            switch self {
            case .top, .end: nil
            case .middle(let id), .upper(let id), .seen(let id): id
            }
        }
    }

    /// How high a row is, by its number. It's made for that, if it isn't yet.
    typealias Measure = (Int) -> CGFloat

    private(set) var ids: [String] = []
    private var numbers: [String: Int] = [:]
    /// Those that have a place.
    private(set) var made: [Place] = []
    /// The first one's number.
    private(set) var first = 0
    /// Room over the first of all rows, and under the last.
    var head: CGFloat = 0
    var foot: CGFloat = 0
    /// And what's left free under that, for one that's about to come.
    var free: CGFloat = 0
    /// How high those were that were made once, and what the others are taken for.
    private var highs: [String: CGFloat] = [:]
    private var usual: CGFloat = 60
    /// All that's over the made ones, and under them.
    private var above: CGFloat = 0
    private var below: CGFloat = 0

    var topKnown: Bool { first == 0 }
    var endKnown: Bool { first + made.count == ids.count }
    /// The list's edges. A guess, as long as they aren't known.
    var top: CGFloat { (made.first?.top ?? 0) - above - head }
    var end: CGFloat { (made.last?.end ?? 0) + below + foot + free }

    func number(of id: String) -> Int? { numbers[id] }

    func place(of id: String) -> Place? {
        guard let number = numbers[id], made.indices.contains(number - first) else { return nil }
        return made[number - first]
    }

    /// Between which places the upper edge of a window that's this high can be. A list that's shorter than it lies at
    /// its lower edge.
    func limits(_ window: CGFloat) -> ClosedRange<CGFloat> { min(top, end - window)...(end - window) }

    /// The same, as far as it's known.
    func within(_ from: CGFloat, _ window: CGFloat) -> CGFloat {
        let last = endKnown ? end - window : .infinity
        return max(min(from, last), topKnown ? min(top, last) : -.infinity)
    }

    /// Where the window's upper edge has to be to show this. Only known once that's made.
    func edge(for spot: Spot, _ window: CGFloat) -> CGFloat? {
        switch spot {
        case .top: return topKnown && !made.isEmpty ? within(top, window) : nil
        case .end: return endKnown && !made.isEmpty ? end - window : nil
        case .middle(let id), .seen(let id):
            guard let row = place(of: id) else { return nil }
            // One that takes up all of it, from where it begins.
            let over = row.high > window * 0.8 ? window * 0.1 : (window - row.high) / 2
            return within(row.top - over, window)
        case .upper(let id): return place(of: id).map { within($0.top - window * 0.12, window) }
        }
    }

    private func number(for spot: Spot) -> Int? {
        switch spot {
        case .top: ids.isEmpty ? nil : 0
        case .end: ids.isEmpty ? nil : ids.count - 1
        case .middle(let id), .upper(let id), .seen(let id): numbers[id]
        }
    }

    func has(_ spot: Spot) -> Bool { number(for: spot) != nil }

    /// About how much lies between what's made and this.
    func gap(to spot: Spot) -> CGFloat {
        guard let number = number(for: spot), !made.isEmpty else { return .infinity }
        let next = first + made.count
        if number < first { return ids[number..<first].reduce(0) { $0 + guess($1) } }
        return number < next ? 0 : ids[next...number].reduce(0) { $0 + guess($1) }
    }

    /// It's further down than where what's made begins.
    func isBelow(_ spot: Spot) -> Bool { (number(for: spot) ?? 0) >= first }

    private func guess(_ id: String) -> CGFloat { highs[id] ?? usual }

    private mutating func count() {
        above = ids[..<first].reduce(0) { $0 + guess($1) }
        below = ids[(first + made.count)...].reduce(0) { $0 + guess($1) }
    }

    /// Other rows. Those that were made keep their places, but nothing here is right again until `settle`.
    mutating func take(_ new: [String]) {
        guard new != ids else { return }
        ids = new
        numbers = [:]
        for (number, id) in new.enumerated() { numbers[id] = number }
    }

    /// Begin anew, around this. What comes back is where the window's upper edge is then.
    mutating func begin(at spot: Spot, _ window: CGFloat, _ measure: Measure) -> CGFloat {
        guard let number = number(for: spot) ?? number(for: .end) else {
            (made, first, above, below) = ([], 0, 0, 0)
            return 0
        }
        made = [Place(id: ids[number], top: 0, high: measure(number))]
        first = number
        highs[ids[number]] = made[0].high
        count()
        var from = edge(for: spot, window) ?? end - window
        // That one of the list's ends is near only shows on the way there.
        for _ in 0..<4 {
            fill(from, from + window, measure)
            let better = edge(for: spot, window) ?? within(from, window)
            if abs(better - from) < 0.01 { break }
            from = better
        }
        if made.count > 2 {
            usual = (made.reduce(0) { $0 + $1.high } / CGFloat(made.count)).rounded()
            count()
        }
        return from
    }

    /// Make what's missing between these two places. Before each one it asks whether to go on.
    mutating func fill(_ from: CGFloat, _ to: CGFloat, while wanted: () -> Bool = { true }, _ measure: Measure) {
        guard !made.isEmpty else { return }
        while made[made.count - 1].end < to, !endKnown, wanted() {
            let number = first + made.count
            let high = measure(number)
            made.append(Place(id: ids[number], top: made[made.count - 1].end, high: high))
            below = endKnown ? 0 : below - guess(ids[number])
            highs[ids[number]] = high
        }
        while made[0].top > from, !topKnown, wanted() {
            let high = measure(first - 1)
            first -= 1
            made.insert(Place(id: ids[first], top: made[0].top - high, high: high), at: 0)
            above = topKnown ? 0 : above - guess(ids[first])
            highs[ids[first]] = high
        }
    }

    /// Make all that's between here and there.
    mutating func reach(_ spot: Spot, _ measure: Measure) {
        guard let number = number(for: spot), !made.isEmpty else { return }
        while first > number { fill(made[0].top - 1, -.infinity, measure) }
        while first + made.count <= number { fill(.infinity, made[made.count - 1].end + 1, measure) }
    }

    /// Let go of those that are further up than this, and further down.
    mutating func forget(above from: CGFloat, below to: CGFloat) {
        while made.count > 1, made[0].end < from {
            above += made.removeFirst().high
            first += 1
        }
        while made.count > 1, made[made.count - 1].top > to { below += made.removeLast().high }
    }

    /// Put them where they belong now: there are others, or some are higher or lower than before. The window is from
    /// here to there. When none of those that were made is left, nothing is any more.
    mutating func settle(_ hold: Hold, _ from: CGFloat, _ to: CGFloat, _ measure: Measure) {
        let before = made.filter { numbers[$0.id] != nil }
        let ends: Place? = switch hold {
        case .end: before.last
        case .row(let id): before.first { $0.id == id && $0.end <= to }
        case .window: nil
        }
        // None of them begins in it when one takes up all of it.
        let stays = ends ?? before.first { $0.top >= from - 0.5 && $0.top < to } ?? before.last { $0.top < from } ?? before.first
        guard let stays, let number = numbers[stays.id] else {
            (made, first) = ([], 0)
            return count()
        }
        let had = Set(before.map(\.id))
        let high = measure(number)
        let place = if ends != nil {
            stays.end - high
        } else if stays.top < from - 0.5 {
            // None begins in it, so this one is what shows. When it gets a lot lower, it's not to be somewhere over the window.
            max(stays.top, min(stays.end, to) - high)
        } else {
            stays.top
        }
        var rows = [Place(id: stays.id, top: place, high: high)]
        var next = number + 1
        while next < ids.count, had.contains(ids[next]) || rows[rows.count - 1].end < to {
            rows.append(Place(id: ids[next], top: rows[rows.count - 1].end, high: measure(next)))
            next += 1
        }
        var over: [Place] = []
        var top = rows[0].top
        first = number
        while first > 0, had.contains(ids[first - 1]) || top > from {
            first -= 1
            let high = measure(first)
            top -= high
            over.append(Place(id: ids[first], top: top, high: high))
        }
        made = over.reversed() + rows
        for row in made { highs[row.id] = row.high }
        count()
    }

    mutating func move(by far: CGFloat) { for number in made.indices { made[number].top += far } }
}

/// A movement that comes to rest where it's going, also when that moves on meanwhile.
struct Glide {
    /// How strongly it's drawn there: with 22, nine tenths of the way take about a sixth of a second.
    static let pull: CGFloat = 22
    private(set) var speed: CGFloat = 0

    mutating func step(from here: CGFloat, to there: CGFloat, after seconds: CGFloat) -> CGFloat {
        let far = here - there
        let push = speed + Self.pull * far
        let fade = exp(-Self.pull * seconds)
        speed = (speed - Self.pull * push * seconds) * fade
        return there + (far + push * seconds) * fade
    }
}

/// What the list shows: its end while messages come, unless you've scrolled away from there. Then nothing moves but by
/// your finger, whatever comes, goes or grows.
struct Scrolling {
    typealias Spot = RowPlaces.Spot
    typealias Measure = RowPlaces.Measure
    /// This near to its end, the list is taken for being there.
    static let near: CGFloat = 60

    private(set) var rows = RowPlaces()
    /// On its way there.
    private(set) var going: Spot?
    private var glide = Glide()
    /// Where it set out from, if the display does the gliding: that still shows for a moment, though it counts as there.
    private var setOut: CGFloat?
    /// What showed before a jump to somewhere far: it slides out as the rest slides in, as if they lay side by side.
    private(set) var leaving: [RowPlaces.Place] = []
    /// It lies over the rest, not under it.
    private var over = true
    /// The window's upper edge, and how high it is.
    private(set) var top: CGFloat = 0
    private(set) var high: CGFloat = 0
    /// How high it'll be in a moment, if it's just getting higher or lower.
    var soon: CGFloat = 0
    /// A finger moves it, or it still runs on from that.
    private var held = false
    private var coasting = false
    /// A row that stays in view while it's in there: the one that's being changed.
    private(set) var kept: String?
    /// Something comes or goes in there over what's being written, which stays where it is.
    var rises = false
    /// The list was at its end when that began, and no finger has moved it since.
    private var returns = false
    /// Your own message is on its way, or it's here and glides in. Where you write gets lower meanwhile, as that's empty
    /// again. What it gives free is for the new one, so nothing drops there only to be pushed up again at once.
    private enum Own { case none, expected, here }
    private var own = Own.none

    private var resting: Bool { going == nil && !held && !coasting }
    /// How far it is from what shows to the list's end.
    var short: CGFloat { rows.end - top - high }
    var atEnd: Bool { rows.made.isEmpty || rows.endKnown && short < Self.near }
    /// The end stays in view, whatever comes.
    var following: Bool { resting && atEnd || going == .end }
    /// There's hardly any way to go to its end but for what's about to come. (Your own words fly there then: from further up,
    /// the chat would run past under them.)
    var ends: Bool { following && rows.endKnown && short < 30 }
    /// Well up from its end, and not on the way there.
    var away: Bool { !rows.made.isEmpty && going != .end && short > high / 2 }
    /// Soon there's nothing more over what shows.
    var nearTop: Bool { !rows.made.isEmpty && leaving.isEmpty && rows.topKnown && rows.made[0].top > top - 1.5 * high }

    /// Between which places the window's upper edge can be, as long as it glides also where it's coming from.
    var limits: ClosedRange<CGFloat> {
        let all = rows.limits(high)
        guard let going else { return all }
        let there = edge(for: going, high) ?? top
        return min(all.lowerBound, top, there)...max(all.upperBound, top, there)
    }

    /// Where the window is to be for that.
    private func edge(for spot: Spot, _ tall: CGFloat) -> CGFloat? {
        // From far away there's no telling what's the shortest way.
        guard case .seen(let id) = spot, leaving.isEmpty, let row = rows.place(of: id) else { return rows.edge(for: spot, tall) }
        // Its lower end is where the buttons are.
        return rows.within(max(min(top, row.top - 8), row.end + 8 - tall), tall)
    }

    /// The window is here now, and this high. Nothing else moves it but `step`, and what's asked for.
    mutating func window(top now: CGFloat, high tall: CGFloat, held: Bool = false, coasting: Bool = false) {
        (self.held, self.coasting) = (held, coasting)
        let more = tall - high
        high = tall
        guard !rows.made.isEmpty else { return top = now }
        if more > 0, !held, own != .none {
            if own == .expected { rows.free += more }
        } else if more != 0, !held {
            // What's at its lower edge stays there, over the keyboard as over where you write.
            top -= more
            if resting {
                top = rows.within(top, high)
                showKept()
            }
        } else if held || coasting || abs(now - top) >= 0.5 {
            // Not from here: a finger, or VoiceOver. Every step of what runs on from a finger counts, however small. Its last
            // ones are, and if they were taken back, it would never come to rest.
            top = now
        }
    }

    /// Room over the first row and under the last.
    mutating func room(head: CGFloat, foot: CGFloat, _ measure: Measure) {
        guard head != rows.head || foot != rows.foot else { return }
        if resting, atEnd, !rows.made.isEmpty { top += foot - rows.foot }
        (rows.head, rows.foot) = (head, foot)
        comeBack(measure)
    }

    /// The window is this high now, and every row may be higher or lower than before, as it's not as wide as it was. So may
    /// be what's over the first one and under the last.
    mutating func turn(high tall: CGFloat, head: CGFloat, foot: CGFloat, _ measure: Measure) {
        if !leaving.isEmpty {
            top = going.flatMap { edge(for: $0, high) } ?? top
            arrive()
        }
        let follows = following
        (own, rows.free, setOut) = (.none, 0, nil)
        // All of them have to be made anew, so only those that show.
        rows.forget(above: top, below: top + high)
        high = tall
        (rows.head, rows.foot) = (head, foot)
        guard !rows.made.isEmpty else { return }
        settle(follows: follows, new: false, measure)
        guard resting else { return }
        top = follows ? rows.edge(for: .end, high) ?? top : rows.within(top, high)
        showKept()
    }

    /// The rows there are now. `mine`: the newest one is your own, which takes you to it from wherever you are.
    mutating func take(_ ids: [String], mine: Bool = false, opensAt: Spot = .end, _ measure: Measure) {
        guard !ids.isEmpty else {
            let (head, foot) = (rows.head, rows.foot)
            rows = RowPlaces()
            (rows.head, rows.foot) = (head, foot)
            own = .none
            return arrive()
        }
        guard !rows.made.isEmpty else {
            rows.take(ids)
            return open(at: opensAt, measure)
        }
        let newest = ids[ids.count - 1]
        let arrived = newest != rows.ids.last && rows.number(of: newest) == nil
        let follows = following
        if going == .top, let first = rows.ids.first, first != ids[0] {
            // There are older ones now: not all the way through those as well.
            going = .upper(first)
        }
        rows.take(ids)
        if arrived, mine, own == .expected { (own, rows.free) = (.here, 0) }
        settle(follows: follows, new: arrived && (follows || mine), measure)
    }

    /// Your own message is on its way to where it'll show.
    mutating func expect() { if following { own = .expected } }

    /// It's long here, or it takes too long.
    mutating func expectNoMore(_ measure: Measure) {
        (own, rows.free) = (.none, 0)
        comeBack(measure)
    }

    /// Some are higher or lower than before.
    mutating func settle(_ measure: Measure) { settle(follows: following, new: false, measure) }

    private mutating func settle(follows: Bool, new: Bool, _ measure: Measure) {
        let room = rows.free > 0 && going == nil
        if !leaving.isEmpty, let begins = rows.made.first, let ends = rows.made.last {
            rows.settle(over ? .window : .end, begins.top, ends.end, measure)
            makeRoom()
        } else {
            let hold: RowPlaces.Hold = if follows, going == nil, !new, !room { .end } else if rises, let kept { .row(kept) } else { .window }
            rows.settle(hold, top, top + high, measure)
        }
        guard !rows.made.isEmpty else { return open(at: .end, measure) }
        if let going, !rows.has(going) { arrive() }
        // What grows at the end takes up the room that's free there. When that's not enough, it's what was expected.
        let left = rows.free - short
        if room { (own, rows.free) = left < 0 ? (.here, 0) : (own, left) }
        if new || room && left < 0 { go(to: .end, measure) } else { comeBack(measure) }
        if resting { showKept() }
    }

    /// The list has become shorter than what shows: back to its end, or its beginning.
    private mutating func comeBack(_ measure: Measure) {
        guard resting, !rows.made.isEmpty else { return }
        let all = rows.limits(high)
        let fits = all.lowerBound == all.upperBound
        if rows.endKnown, top > all.upperBound + 0.5 || rows.topKnown && fits && top < all.lowerBound - 0.5 {
            go(to: .end, measure)
        } else if rows.topKnown, top < all.lowerBound - 0.5 {
            go(to: .top, measure)
        }
    }

    private mutating func open(at spot: Spot, _ measure: Measure) {
        (own, rows.free) = (.none, 0)
        top = rows.begin(at: spot, high, measure)
        arrive()
    }

    /// Set out for somewhere. False if there's no such row.
    @discardableResult
    mutating func go(to spot: Spot, _ measure: Measure) -> Bool {
        guard rows.has(spot), !rows.made.isEmpty else { return false }
        if rows.gap(to: spot) <= 1.5 * high || !jump(to: spot, measure) {
            rows.reach(spot, measure)
            // And what's around it, once it's there.
            for _ in 0..<3 { if let there = edge(for: spot, high) { rows.fill(there, there + high, measure) } }
            makeRoom()
        }
        going = spot
        return true
    }

    /// What's far away is put right beside what shows, and only that bit is glided over. False if it isn't that far.
    private mutating func jump(to spot: Spot, _ measure: Measure) -> Bool {
        let down = rows.isBelow(spot)
        var other = rows
        let from = other.begin(at: spot, high, measure)
        // The window may get higher meanwhile, when there's less where you write. So there's more than what shows.
        other.fill(from - high / 2, from + high, measure)
        let fresh = Set(other.made.map(\.id))
        let shown = (leaving + rows.made).filter { $0.end > top && $0.top < top + high }
        if let back = shown.first(where: { fresh.contains($0.id) }), let there = other.place(of: back.id) {
            guard !leaving.isEmpty, rows.place(of: back.id) == nil else { return false }
            // Back to where it's just coming from.
            other.move(by: back.top - there.top)
            (rows, leaving) = (other, [])
            return true
        }
        if let upper = shown.map(\.top).min(), let lower = shown.map(\.end).max() {
            leaving = (leaving + rows.made).filter { row in
                !fresh.contains(row.id) && row.top < top + high && (down || row.end > top)
            }
            other.move(by: down ? lower - other.made[0].top : upper - other.made[other.made.count - 1].end)
        } else {
            // There was nothing to see, so there's nothing to glide over.
            other.move(by: top - from)
        }
        (rows, over) = (other, down)
        // It doesn't run on the other way first: there's nothing more there.
        if glide.speed > 0 ? !down : down { glide = Glide() }
        return true
    }

    /// What slides out stays right beside the rest, and not under it.
    private mutating func makeRoom() {
        leaving.removeAll { rows.place(of: $0.id) != nil }
        guard let first = rows.made.first, let last = rows.made.last,
            let upper = leaving.map(\.top).min(), let lower = leaving.map(\.end).max()
        else { return }
        let far = over ? first.top - lower : last.end - upper
        for number in leaving.indices { leaving[number].top += far }
    }

    /// How high it is once your own message is where it'll be: that goes straight there while there's still room to come.
    private var tall: CGFloat { own == .here ? max(high, soon) : high }

    /// To the end at once: the display does the gliding then, whatever the app is busy with. True if there's any left to do.
    /// It's still on its way, as long as it isn't asked for a `step`.
    mutating func land() -> Bool {
        guard !held, going == .end, let there = edge(for: .end, tall), abs(there - top) > 0.3 else { return false }
        if setOut == nil { setOut = top }
        (top, glide) = (there, Glide())
        return true
    }

    /// A bit further on its way. Not under a finger.
    mutating func step(after seconds: CGFloat) {
        guard !held, let spot = going else { return }
        let tall = tall
        guard let there = edge(for: spot, tall) else { return arrive() }
        // A phone too busy to draw doesn't leave part of the way out.
        top = glide.step(from: top, to: there, after: min(seconds, 1 / 30))
        guard abs(top - there) < 0.3, abs(glide.speed) < 30, tall == high else { return }
        top = there
        arrive()
    }

    private mutating func arrive() {
        (going, glide, setOut, leaving) = (nil, Glide(), nil, [])
        if own == .here { own = .none }
    }

    /// A finger begins to scroll.
    mutating func grabbed() {
        arrive()
        (held, returns) = (true, false)
    }

    /// And it's done with that, and nothing runs on.
    mutating func rested() { (held, coasting) = (false, false) }

    /// The row that's being changed stays in view, over the keyboard too.
    mutating func keep(_ id: String?, _ measure: Measure) {
        guard id != kept else { return }
        if kept == nil { returns = following }
        kept = id
        if let id {
            // From far away it first gets to where it's going.
            if leaving.isEmpty { go(to: .seen(id), measure) }
        } else if returns, short > 0.5 { go(to: .end, measure) }
    }

    private mutating func showKept() {
        guard let kept, let row = rows.place(of: kept), row.end > top - high, row.top < top + 2 * high,
            let there = edge(for: .seen(kept), high)
        else { return }
        // One more line in its box eases in by itself, and this goes along with each step of that.
        if abs(there - top) < 16 { top = there } else { going = .seen(kept) }
    }

    /// The keyboard comes, and with it everything moves. So does the row that's to be seen then, and not by itself.
    mutating func hurry() {
        // What's higher than that is about to get a box that's lower.
        guard case .seen(let id) = going, leaving.isEmpty, let row = rows.place(of: id), row.high < high,
            let there = edge(for: .seen(id), high)
        else { return }
        top = there
        arrive()
    }

    /// Make what shows, and as long as there's time for it what's next to that. True once all of that is there.
    mutating func fill(spare: () -> Bool, _ measure: Measure) -> Bool {
        guard !rows.made.isEmpty else { return true }
        if !leaving.isEmpty {
            let there = going.flatMap { edge(for: $0, high) } ?? top
            // Away from what slides out.
            rows.fill(over ? there : min(top, there), (over ? max(top, there) : there) + high, measure)
            makeRoom()
        }
        guard leaving.isEmpty else { return true }
        let from = setOut ?? top
        rows.fill(min(top, from), max(top, from) + high, measure)
        // How far the list goes may only be known now, first its one end and then the other.
        while resting, rows.within(top, high) != top {
            top = rows.within(top, high)
            rows.fill(top, top + high, measure)
        }
        rows.fill(top - high, top + 2 * high, while: spare, measure)
        let there = going.flatMap { edge(for: $0, high) } ?? top
        rows.forget(above: min(top, there, from) - 2 * high, below: max(top, there, from) + 3 * high)
        return (rows.topKnown || rows.made[0].top <= top - high)
            && (rows.endKnown || rows.made[rows.made.count - 1].end >= top + 2 * high)
    }

    /// While nothing moves: count from the list's top again. What shows doesn't change by that.
    mutating func straighten() {
        guard resting, !rows.made.isEmpty else { return }
        let far = -rows.limits(high).lowerBound.rounded()
        rows.move(by: far)
        top += far
    }
}
