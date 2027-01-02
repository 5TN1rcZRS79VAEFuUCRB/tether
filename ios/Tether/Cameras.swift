import Foundation

// What there is to see in a video call, and how it's looked at.

/// Whose camera there's something to see of.
struct Cameras: Equatable {
    /// How high somebody's picture is for its width, by their id. Whoever isn't in here has no camera on. And so for a screen
    /// that's shared, as soon as there should be room for it.
    var shapes: [String: Double] = [:]
    /// The pictures get the display. Otherwise everybody is on one line.
    var pictures = false
    /// It may be different from then on, without anything happening.
    var until: Double?
}

/// Finds that out, and keeps whose camera was on over moments in which there's nothing to see of them. Times are in
/// seconds. (Android's one is in ui/CallPictures.kt.)
struct Eyes {
    /// Somebody's camera, or a screen, and its shape once the first picture has come.
    struct Eye {
        let id: String
        var shape: Double?
        var on: Bool
        /// Without a picture for so long, there's room for it all the same, in the usual shape.
        var waits = 3.0
        var usual = Eyes.upright
    }

    /// Whoever has just come may have a camera on as well: that takes a moment longer.
    static let comes = 2.0
    /// Phones are held like that.
    static let upright = 16 / 9.0

    private var shapes: [String: Double] = [:]
    /// Since when one has been on without a picture.
    private var dark: [String: Double] = [:]
    /// Since when somebody else has been there.
    private var company: Double?
    /// The pictures had the display until now. Not at first: somebody may be there already, on the line.
    private var had = false

    /// With `lost`, the connection is being got back: their videos are gone with the old one, but not they. What somebody
    /// shares changes nothing about how everybody is shown.
    mutating func look(_ others: [Eye], you: Eye, screens: [Eye] = [], lost: Bool, now: Double) -> Cameras {
        company = others.isEmpty ? nil : company ?? now
        let (before, waited) = (shapes, dark)
        dark = [:]
        shapes = [:]
        // Until when a first picture is waited for.
        var coming: [String: Double] = [:]
        for eye in others + [you] + screens {
            let last = before[eye.id]
            if let shape = eye.shape {
                // The same picture in another size can be off by a pixel.
                shapes[eye.id] = last.map { abs(shape / $0 - 1) < 0.02 ? $0 : shape } ?? shape
                continue
            }
            let since = waited[eye.id] ?? now
            if eye.on { dark[eye.id] = since }
            if let last, lost || eye.on {
                shapes[eye.id] = last
            } else if eye.on {
                if now - since >= eye.waits { shapes[eye.id] = eye.usual } else { coming[eye.id] = since + eye.waits }
            }
        }
        // You go on seeing yourself for that long, if you did. Who's on the line stays there until there's something to see.
        let soon = company.map { $0 + Self.comes }.flatMap { had && now < $0 ? $0 : nil }
        let seen = others.contains { shapes[$0.id] != nil }
        let yours = shapes[you.id] != nil
        had = seen || yours && (company == nil || soon != nil || had && others.contains { coming[$0.id] != nil })
        return Cameras(
            shapes: shapes, pictures: had,
            until: [yours && !seen ? soon : nil, coming.values.min()].compactMap { $0 }.min()
        )
    }
}

/// Everybody where they were, and whoever's new after them, however often they and this phone have had to join again.
/// `came` is who has been there, in the order they came.
func inTheirOrder<One>(_ now: [One], _ came: inout [String], _ id: (One) -> String?) -> [One] {
    for one in now { if let id = id(one), !came.contains(id) { came.append(id) } }
    let places = now.map { one in id(one).flatMap { came.firstIndex(of: $0) } ?? came.count }
    return now.indices.sorted { (places[$0], $0) < (places[$1], $1) }.map { now[$0] }
}

/// Tells the second of two taps from one by itself, without letting that one wait.
struct Taps {
    private var last: String?
    private var at = 0.0

    /// In seconds.
    mutating func second(on: String, now: Double) -> Bool {
        let second = last == on && now - at < 0.32
        (last, at) = (second ? nil : on, now)
        return second
    }
}

/// Where a picture lies when it's as large as fills the box; `shape` is how high it is for its width. Less is cut off at
/// the top than at the bottom: that's where faces are.
func covering(_ shape: Double, _ box: CGSize) -> CGRect {
    let wide = max(box.width, box.height / shape)
    let high = max(wide * shape, box.height)
    return CGRect(x: (box.width - wide) / 2, y: (box.height - high) * 0.4, width: wide, height: high)
}

/// Where a picture lies when all of it is seen, as large as there's room for it in the box.
func fitting(_ shape: Double, _ box: CGRect) -> CGRect {
    let wide = min(box.width, box.height / shape)
    return CGRect(x: box.midX - wide / 2, y: box.midY - wide * shape / 2, width: wide, height: wide * shape)
}

/// How far a picture is zoomed into, and how far it's been moved for that.
struct Zoom: Equatable {
    static let most = 8.0
    static let usual = 2.5

    private(set) var scale = 1.0
    private(set) var offset = Spot.zero

    var zoomed: Bool { scale > 1 }

    /// That far, with what's at this point (from the middle) staying there, or moving along. Never past the edges of the
    /// picture, which lies there in the box.
    mutating func to(_ next: Double, at: Spot, picture: CGRect, box: CGSize, pan: Spot = .zero) {
        let goal = min(max(next, 1), Self.most)
        let moved = at + pan - (at - offset) * (goal / scale)
        let picture = picture.offsetBy(dx: -box.width / 2, dy: -box.height / 2)
        // What's beyond the box comes into sight little by little: at first there's nothing to look around in.
        let more = min(goal - 1, 1)
        func within(_ place: Double, _ first: Double, _ last: Double, _ half: Double) -> Double {
            let from = first < -half ? (first + half) * more - half : first
            let to = last > half ? (last - half) * more + half : last
            let (least, most) = (half - to * goal, -half - from * goal)
            // Beside a picture that isn't as large as the box yet there's room on both sides.
            return least < most ? min(max(place, least), most) : (least + most) / 2
        }
        offset = Spot(
            within(moved.x, picture.minX, picture.maxX, box.width / 2), within(moved.y, picture.minY, picture.maxY, box.height / 2)
        )
        scale = goal
    }

    /// With two taps, or back again.
    mutating func twice(at: Spot, picture: CGRect, box: CGSize) { to(zoomed ? 1 : Self.usual, at: at, picture: picture, box: box) }

    /// Where what's there is seen then.
    func of(_ place: CGRect) -> CGRect {
        place.insetBy(dx: place.width * (1 - scale) / 2, dy: place.height * (1 - scale) / 2).offsetBy(dx: offset.x, dy: offset.y)
    }

    /// Where it has to be to be seen there.
    func undone(_ seen: CGRect) -> CGRect {
        let (across, down) = (seen.width * (1 - 1 / scale) / 2, seen.height * (1 - 1 / scale) / 2)
        return seen.offsetBy(dx: -offset.x, dy: -offset.y).insetBy(dx: across, dy: down)
    }
}
