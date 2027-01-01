import Foundation
import Observation
import SwiftUI

/// How everybody in a call is shown: their pictures all over the display; all of them on one line; on one under a shared
/// screen; or not at all, as that has the display to itself.
enum CallWay { case pictures, line, strip, full }

/// What a call's page keeps while something else is there: the chat, or only the small window. Whoever is shown in another
/// way goes on from where they were.
@MainActor @Observable
final class CallPage {
    /// The shared screen's id among everybody's.
    static let shared = "/shared"

    /// Everybody's pictures; everybody on one line; and that line under a shared screen.
    @ObservationIgnored let pictures = StageMotion()
    @ObservationIgnored let line = Motion(Line(thick: 5, slack: 1.09, room: 4, goodbye: true), sways: 0.7, lasts: 12)
    @ObservationIgnored let strip = Motion(Line(thick: 3.2, slack: 1.09, goodbye: true), sways: 0.7, lasts: 12)
    /// The shared screen over that one, or by itself.
    @ObservationIgnored let screen = Solo()
    /// What all of them are on.
    @ObservationIgnored let display = Display()
    /// The corner you're in, and whoever has no camera on beside you.
    var right = true
    var low = true
    /// Whose picture is large, by their tile.
    var large: String?
    /// How many things are open over it: the buttons stay for as long.
    var open = 0
    /// Somebody's volume is being set.
    var asked: Asked?
    /// Who or what is looked at from close up, and how close.
    private(set) var zoomed: String?
    private var near = Zoom()

    /// What a camera saw last, now that it has gone off, and how large that was laid out.
    struct Last {
        let tile: Tile
        let shape: Double
        let home: CGSize
    }

    /// By whose it was: it fades away over their face.
    var lasts: [String: Last] = [:]

    /// How they're shown now. None: the page isn't there.
    @ObservationIgnored private(set) var way: CallWay?
    /// Where everybody was when they were shown in another way the last time.
    @ObservationIgnored private var last: [String: Pose] = [:]

    // MARK: From one way to another

    /// They're shown like that from now on. Where everybody is just now who was shown otherwise, by their id.
    func over(_ way: CallWay) -> [String: Pose] {
        let before = self.way
        guard let before, before != way else {
            self.way = way
            return [:]
        }
        let alone: Set<CallWay> = [.strip, .full]
        zoom(nil, still: false)
        let old = people
        self.way = way
        // That's drawn once more, without what they take along.
        old?.wake(still: true)
        let shared = screen.seen.map { [Self.shared: $0] } ?? [:]
        let poses = switch before {
        case .pictures: pictures.stage.poses()
        case .line: line.line.poses()
        case .strip: strip.line.poses().merging(shared) { one, _ in one }
        case .full: shared
        }
        switch way {
        case .pictures: pictures.stage.clear()
        case .line: line.line.clear()
        case .strip: strip.line.clear()
        case .full: break
        }
        // Between the two in which it's by itself it just goes on.
        if alone.contains(way), !alone.contains(before) { screen.comes(from: poses[Self.shared]) } else if way == .strip { screen.waits() }
        last.merge(poses) { $1 }
        return poses
    }

    /// The display is that large from now on, or gets there when it `turns`. Everybody is as far from its middle as before.
    func lies(on size: CGSize, turns: Bool) {
        let before = display.size
        guard size != before else { return }
        display.set(size, turns: turns)
        let way = Spot(size.width - before.width, size.height - before.height) / 2
        pictures.stage.shift(way)
        line.line.shift(way)
        strip.line.shift(way)
        screen.shift(way)
        last = last.mapValues { $0.moved(way) }
    }

    /// The page is closed.
    func gone() {
        way = nil
        (last, lasts) = ([:], [:])
        (zoomed, near) = (nil, Zoom())
        screen.comes(from: nil)
    }

    /// There's no room for anybody on the line for now.
    func rest() {
        last.merge(strip.line.poses()) { $1 }
        strip.line.clear()
    }

    /// They've left where they are to be seen now, and go there: it doesn't matter any more where they were before that.
    func leaves(_ id: String) { last[id] = nil }

    /// Where somebody is just now and what they look like there, and where they belong; or the shared screen. Whoever
    /// isn't shown in this way isn't `seen`, and would be where they were the last time.
    func pose(_ id: String) -> (now: Pose, home: Pose, seen: Bool)? {
        let there: (now: Pose, home: Pose)? = switch way {
        case .pictures: pictures.stage.pane(id).map { ($0.pose, $0.goal) }
        case .line: pose(id, on: line.line)
        case .strip: id == Self.shared ? (screen.pose, screen.home) : pose(id, on: strip.line)
        case .full: id == Self.shared ? (screen.pose, screen.home) : nil
        case nil: nil
        }
        return there.map { ($0.now, $0.home, true) } ?? last[id].map { ($0, $0, false) }
    }

    private func pose(_ id: String, on line: Line) -> (now: Pose, home: Pose)? {
        guard let knot = line.knot(id) else { return nil }
        var pose = knot.pose
        // Somebody who has just got another one's place comes into sight over them.
        pose.there = knot.who.id == id ? line.seen(id) : 1
        return (pose, knot.home)
    }

    /// The corners of somebody's picture are drawn with the line, over it.
    func painted(_ id: String) -> Bool { way == .pictures && pictures.stage.pane(id).map(pictures.stage.painted) == true }

    /// How far they are in front of the others. Over whoever `leaves`, those spread out.
    func depth(_ id: String, leaves: Bool = false) -> Double {
        if way == .pictures { return pictures.stage.pane(id).map(pictures.stage.depth) ?? 0 }
        if id == Self.shared { return leaves ? 0.3 : 0.5 }
        // Whoever was larger until now lies under the others: they're on their way across.
        return (leaves ? 0.4 : 1) - (last[id].map { $0.place.width * $0.place.height } ?? 0) / 1e7
    }

    // MARK: What moves

    /// What the people are on, if they're to be seen.
    var people: Moves? {
        switch way {
        case .pictures: pictures
        case .line: line
        case .strip: strip
        case .full, nil: nil
        }
    }

    /// Everything that moves in that way.
    func moves(_ way: CallWay) -> [Moves] {
        switch way {
        case .pictures: [pictures]
        case .line: [line]
        case .strip: [strip, screen]
        case .full: [screen]
        }
    }

    /// Another number whenever somebody is elsewhere in that way, or looks different there.
    func places(_ way: CallWay) -> Int { moves(way).reduce(0) { $0 + $1.places } }

    /// It rings for somebody: that pulls at the line, or at their picture.
    func pull(at id: String) {
        switch way {
        case .pictures: pictures.stage.pull(at: id)
        case .line: line.line.pluck(id, power: 210)
        case .strip: strip.line.pluck(id, power: 210)
        case .full, nil: return
        }
        people?.wake()
    }

    func setLoud(_ id: String, _ loud: Double) {
        switch way {
        case .pictures: pictures.stage.setLoud(id, loud)
        case .line: line.line.setLoud(id, loud)
        case .strip: strip.line.setLoud(id, loud)
        case .full, nil: break
        }
    }

    // MARK: From close up

    /// Whoever can be looked at from close up, or what: where the picture is in the box it's seen in.
    struct Near: Equatable {
        let id: String
        let picture, box: CGRect
        var middle: Spot { Spot(box.midX, box.midY) }
    }

    /// How close that one is looked at.
    func zoom(of id: String) -> Zoom { zoomed == id ? near : Zoom() }

    func zoom(_ id: String, _ change: (inout Zoom) -> Void) {
        if zoomed != id { (zoomed, near) = (id, Zoom()) }
        change(&near)
    }

    /// Only that one can be from now on. Whoever it was until now goes on from where they're seen, and so does this one if
    /// there's something else beside the picture now.
    func zoom(_ only: Near?, still: Bool) {
        guard let zoomed else { return }
        var next = Zoom()
        if let only, only.id == zoomed {
            next = near
            next.to(near.scale, at: .zero, picture: only.picture, box: only.box.size)
        }
        if next != near, !still {
            let alone = zoomed == Self.shared && way != .pictures
            if let place = alone ? screen.pose.place : pictures.stage.pane(zoomed)?.place {
                let seen = next.undone(near.of(place))
                if alone { screen.lies(seen) } else { pictures.stage.lies(zoomed, seen) }
            }
        }
        (self.zoomed, near) = (next.zoomed ? zoomed : nil, next)
    }
}
