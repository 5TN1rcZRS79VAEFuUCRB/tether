import SwiftUI
import UIKit

// EXPERIMENT (branch list-try, never to be merged): looks at every picture where the rows really are.

/// Marks a part of the screen, so that it can be found there.
struct Probe: UIViewRepresentable {
    let id: String

    func makeUIView(context: Context) -> Spot { Spot() }
    func updateUIView(_ spot: Spot, context: Context) { spot.id = id }

    final class Spot: UIView {
        var id = ""

        init() {
            super.init(frame: .zero)
            isUserInteractionEnabled = false
            isAccessibilityElement = false
            Eyes.shared.spots.add(self)
        }

        required init?(coder: NSCoder) { fatalError("not from a file") }
    }
}

@MainActor
final class Eyes: NSObject {
    static let shared = Eyes()
    let spots = NSHashTable<Probe.Spot>.weakObjects()
    /// The oldest message's id: there's nothing over that.
    var oldest: String?
    /// Whether there should be rows everywhere now.
    var expects = false
    /// New ones come in at the end, so nothing goes down.
    var onlyUp = false

    private var link: CADisplayLink?
    private var last: CFTimeInterval = 0
    private(set) var frames = 0
    private var stalls = (short: 0, long: 0, longest: 0.0)
    private var holes = (frames: 0, times: 0, now: 0.0, longest: 0.0, highest: CGFloat(0))
    private var holeSince: CFTimeInterval?
    private var examples: [String: Int] = [:]
    private var backwards = (frames: 0, highest: CGFloat(0))
    private var overlaps = (frames: 0, highest: CGFloat(0))
    private var before: [String: CGFloat] = [:]
    /// Where rows are to stay, and how far they went from there.
    private var held: [String: CGFloat]?
    private var strayed: CGFloat = 0
    /// How far the end went from the window's lower edge.
    private var atEnd = false
    private var slipped: CGFloat = 0

    struct Seen {
        /// The rows that show, and where they begin and end on the screen.
        var rows: [(id: String, top: CGFloat, end: CGFloat)] = []
        var end: CGFloat?
        var top: CGFloat = 0
        var bottom: CGFloat = 0
    }

    func open() {
        guard link == nil else { return }
        link = CADisplayLink(target: self, selector: #selector(look))
        link?.add(to: .main, forMode: .common)
    }

    /// As it was on the screen just now, movements and all.
    private func rect(_ view: UIView) -> CGRect? {
        var rect = view.bounds
        var here: UIView? = view
        while let now = here, !(now is UIWindow) {
            guard let layer = now.layer.presentation() else { return nil }
            rect = rect.offsetBy(dx: layer.frame.minX - layer.bounds.minX, dy: layer.frame.minY - layer.bounds.minY)
            here = now.superview
        }
        return here == nil ? nil : rect
    }

    func see() -> Seen {
        var seen = Seen()
        var all: [(String, CGRect)] = []
        for spot in spots.allObjects where spot.window != nil {
            guard let rect = rect(spot) else { continue }
            switch spot.id {
            case "head": seen.top = max(seen.top, rect.maxY)
            case "bar": seen.bottom = rect.minY
            case "end": if seen.end == nil || rect.maxY > seen.end! { seen.end = rect.maxY }
            default: all.append((spot.id, rect))
            }
        }
        seen.rows = all.filter { $0.1.maxY > seen.top + 0.5 && $0.1.minY < seen.bottom - 0.5 }
            .map { ($0.0, $0.1.minY, $0.1.maxY) }.sorted { $0.top < $1.top }
        return seen
    }

    /// Where nothing is though something should be: how high that is.
    private func hole(_ seen: Seen) -> CGFloat {
        guard let first = seen.rows.first else { return seen.bottom - seen.top }
        var hole: CGFloat = 0
        if first.id != oldest { hole = max(hole, first.top - seen.top) }
        var end = first.end
        for row in seen.rows.dropFirst() {
            hole = max(hole, row.top - end)
            end = max(end, row.end)
        }
        return max(hole, seen.bottom - max(end, seen.end ?? end))
    }

    @objc private func look(_ link: CADisplayLink) {
        let now = CACurrentMediaTime()
        let took = now - last
        frames += 1
        if last > 0, frames > 30 {
            if took > 0.05 { stalls.short += 1 }
            if took > 0.1 { stalls.long += 1 }
            stalls.longest = max(stalls.longest, took)
        }
        last = now

        let seen = see()
        guard seen.bottom > seen.top else { return }
        let hole = expects ? hole(seen) : 0
        if hole > 2 {
            holes.frames += 1
            holes.highest = max(holes.highest, hole)
            if holeSince == nil {
                holeSince = now
                holes.times += 1
                examples["hole of \(Int(hole)) while it \(Try.doing.withLock { $0 })", default: 0] += 1
            }
        } else if let since = holeSince {
            holes.longest = max(holes.longest, now - since)
            holeSince = nil
        }
        if expects {
            let over = zip(seen.rows, seen.rows.dropFirst()).map { $0.end - $1.top }.max() ?? 0
            if over > 2 { overlaps = (overlaps.frames + 1, max(overlaps.highest, over)) }
        }
        let places = Dictionary(seen.rows.map { ($0.id, $0.top) }) { $1 }
        if onlyUp {
            for (id, top) in places {
                guard let was = before[id], top - was > 2 else { continue }
                backwards.frames += 1
                if top - was > backwards.highest {
                    backwards.highest = top - was
                    if backwards.highest > 8 { examples["down by \(Int(top - was)) while it \(Try.doing.withLock { $0 })", default: 0] += 1 }
                }
                break
            }
        }
        before = places
        if let held { for (id, top) in places { if let was = held[id] { strayed = max(strayed, abs(top - was)) } } }
        if atEnd, let end = seen.end { slipped = max(slipped, abs(end - seen.bottom)) }
    }

    /// From now on nothing that shows is to move.
    func hold() {
        held = Dictionary(see().rows.map { ($0.id, $0.top) }) { $1 }
        strayed = 0
    }

    /// Nil if something that shows has grown by itself meanwhile.
    func letGo() -> CGFloat? {
        defer { (held, excused) = (nil, false) }
        return excused ? nil : strayed
    }

    private var excused = false
    func excuse(_ id: String) { if let held, held[id] != nil { excused = true } }

    /// From now on its end is to stay at the window's lower edge.
    func holdEnd() { (atEnd, slipped) = (true, 0) }
    func letGoEnd() -> CGFloat {
        atEnd = false
        return slipped
    }

    /// How much is missing at the end: over 0, that's hidden. Nil if the end isn't there at all.
    func short() -> CGFloat? {
        let seen = see()
        return seen.end.map { $0 - seen.bottom }
    }

    func sum() -> String {
        let hole = String(format: "holes %d (%d pictures, highest %.0f, longest %.2f s)", holes.times, holes.frames, holes.highest, holes.longest)
        let back = String(format: "backwards %d (most %.0f)", backwards.frames, backwards.highest)
        let late = String(format: "stalls %d over 50 ms, %d over 100, longest %.0f ms, of %d pictures", stalls.short, stalls.long, stalls.longest * 1000, frames)
        let over = String(format: "overlaps %d pictures (highest %.0f)", overlaps.frames, overlaps.highest)
        return "\(hole); \(over); \(back); \(late)"
    }

    func says() { for (example, times) in examples.sorted(by: { $0.value > $1.value }).prefix(12) { Try.say("  \(times)x \(example)") } }
}

/// How far something was off, each time.
@MainActor
struct Tally {
    let name: String
    private var all: [CGFloat?] = []
    private var worst: [String] = []

    init(_ name: String) { self.name = name }

    mutating func add(_ off: CGFloat?, _ what: @autoclosure () -> String = "") {
        all.append(off)
        if off == nil || abs(off!) > 1.5, worst.count < 14 { worst.append("\(off.map { String(format: "%.1f", $0) } ?? "not there")\(what())") }
    }

    func say() {
        let there = all.compactMap { $0 }
        let off = there.filter { abs($0) > 1.5 }
        Try.say(String(format: "%@: %d times, off %d, not there %d, most %.1f and %.1f", name, all.count, off.count, all.count - there.count, there.min() ?? 0, there.max() ?? 0))
        if !worst.isEmpty { Try.say("  \(name): \(worst.joined(separator: " | "))") }
    }
}
