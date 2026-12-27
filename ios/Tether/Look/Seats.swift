import Foundation

/// Where everybody belongs on the line, in the room there is.
enum Seats {
    /// Beside each other, over the list of chats: how far they're apart, and how wide each is.
    static let apart = 78.0
    static let across = 56.0

    static func besideEachOther(_ count: Int) -> [Line.Seat] {
        (0..<count).map { at in
            // A little uneven, so it doesn't look like a table.
            Line.Seat(at: Spot(44 + Double(at) * apart, 42 + [-2, 3, 0, 4][at % 4]), width: across)
        }
    }

    /// Everybody in a call. A number says that somebody's picture moves, and how high it is for its width. The last
    /// one is you.
    static func inCall(_ shapes: [Double?], size: Spot) -> [Line.Seat] {
        let (wide, high) = (size.x, size.y)
        let count = shapes.count
        let small = wide < 560
        guard count > 0 else { return [] }
        let cameras = shapes.contains { $0 != nil }
        if count == 2, cameras { return two(shapes, wide, high, small: small) }
        if cameras { return tiles(shapes, wide, high, small: small) }
        if count == 1 { return [Line.Seat(at: Spot(wide / 2, high * 0.46), width: min(small ? 150 : 196, high * 0.4))] }
        if count == 2, small {
            let across = min(150, high * 0.27)
            return [
                Line.Seat(at: Spot(wide / 2, high * 0.3), width: across).upright,
                Line.Seat(at: Spot(wide / 2, high * 0.74), width: across).upright,
            ]
        }
        var per = small ? (count > 6 ? 3 : 2) : min(count, wide > 1100 ? 5 : 4)
        // A phone on its side has room for one or two rows.
        while !small, per < count, high / Double((count + per - 1) / per) < 110, wide / Double(per + 1) > 90 { per += 1 }
        let rows = ToAndFro(
            per: per, side: small ? 8 : 24, bottom: 10, uneven: count == 2 ? 0 : small ? 8 : 14, cell: count == 2 ? 430 : 300
        )
        let ((cell, row), seats) = rows.seats(count, wide, high)
        let across = min(count == 2 ? 196 : 156, cell * (small ? 0.6 : 0.58), (row - 46) * 0.72)
        return seats.map { seat in
            var seat = seat
            seat.at.y -= 16
            seat.width = max(across, 24)
            return seat
        }
    }

    /// In one row under a shared screen.
    static func strip(_ shapes: [Double?], size: Spot) -> [Line.Seat] {
        let count = shapes.count
        let gap = gapInStrip(count, size.x)
        let across = min(66, size.y * 0.4, gap * 0.78)
        // Names are under them, or on both sides.
        let high = size.y * (crowded(count, size.x) ? 0.5 : 0.4)
        return shapes.enumerated().map { at, shape in
            let off = (Double(at) - Double(count - 1) / 2) * gap
            var seat = Line.Seat(at: Spot(size.x / 2 + off, high + (at % 2 == 0 ? -4 : 5)), width: across)
            if let shape {
                let tall = min(size.y * 0.6, 86)
                let shape = within(shape, 0.75, 1.34)
                seat.width = min(tall / shape, gap * 0.8)
                seat.height = seat.width * shape
            }
            return seat
        }
    }

    /// So many in one row that their names would run into each other: every
    /// second one is over its picture then.
    static func crowded(_ count: Int, _ wide: Double) -> Bool { gapInStrip(count, wide) < 52 }

    /// How wide the name of somebody at `x` can be in that row.
    static func nameInStrip(_ x: Double, _ count: Int, _ wide: Double) -> Double {
        let gap = gapInStrip(count, wide)
        return crowded(count, wide) ? min(2 * gap - 6, 2 * min(x, wide - x) - 6) : gap - 6
    }

    private static func gapInStrip(_ count: Int, _ wide: Double) -> Double { min(160, (wide - 16) / Double(max(count, 1))) }

    private static func within(_ number: Double, _ least: Double, _ most: Double) -> Double { min(max(number, least), most) }

    /// The other one is large, and you're small under them; or beside them, on a phone that's on its side.
    private static func two(_ shapes: [Double?], _ wide: Double, _ high: Double, small: Bool) -> [Line.Seat] {
        // How large yours is, by its shape.
        let mine: Spot? = shapes[1].map { shape in
            let long = small ? 120.0 : 200.0
            return shape > 1 ? Spot(long * 0.75, long) : Spot(long * 1.4, long * 1.4 * within(shape, 0.5625, 1))
        }
        if high < 420, wide > high * 1.4 {
            let tall = high - 20
            let mineWide = min(mine?.x ?? 84, wide * 0.24)
            let shape = shapes[0].map { within($0, 0.5625, 1.34) }
            let round = min(tall * 0.6, 150)
            let across = shape.map { min(tall / $0, wide - mineWide - 72) } ?? round
            let left = max((wide - across - mineWide - 44) / 2, 10)
            return [
                shape.map { Line.Seat(at: Spot(left + across / 2, high / 2), width: across, height: across * $0) }
                    ?? Line.Seat(at: Spot(left + across / 2, high / 2 - 10), width: round),
                mine.map { Line.Seat(at: Spot(wide - left - mineWide / 2, high / 2), width: mineWide, height: min(mineWide * $0.y / $0.x, tall)) }
                    ?? Line.Seat(at: Spot(wide - left - mineWide / 2, high / 2 - 10), width: min(round, 84)),
            ]
        }
        let mineHigh = mine?.y ?? 84
        let room = max(high - (mine == nil ? mineHigh + 26 : mineHigh) - (small ? 60 : 66), 80)
        let most = wide * (small ? 0.93 : 0.92)
        let first: Line.Seat
        if let shape = shapes[0] {
            // As large as there's room, even if a little of it is cut off.
            let tall = min(small ? within(shape, 0.75, 1.5) : within(shape, 0.5625, 1.34), max(room / most, small ? 0.75 : 0.5625))
            let across = min(most, room / tall)
            first = Line.Seat(at: Spot(wide / 2, 10 + room / 2), width: across, height: across * tall)
        } else {
            first = Line.Seat(at: Spot(wide / 2, 44 + (room - 34) / 2), width: max(min(170, room - 44), 40))
        }
        let second = mine.map { Line.Seat(at: Spot(wide / 2, high - 10 - $0.y / 2), width: $0.x, height: $0.y) }
            ?? Line.Seat(at: Spot(wide / 2, high - 36 - mineHigh / 2), width: mineHigh)
        return [first.upright, second.upright]
    }

    /// Cameras get pictures of the same size, as large as there's room for.
    private static func tiles(_ shapes: [Double?], _ wide: Double, _ high: Double, small: Bool) -> [Line.Seat] {
        let count = shapes.count
        let known = shapes.compactMap { $0 }
        let usual = known.reduce(0, +) / Double(max(known.count, 1))
        let shape = small ? within(usual, 0.75, 1.2) : within(usual, 0.5625, 1)
        let (beside, under) = small ? (26.0, 34.0) : (44.0, 40.0)
        var best = (across: 0.0, per: 1)
        for per in 1...count {
            let rows = Double((count + per - 1) / per)
            let across = min(
                (wide - 28 - beside * Double(per - 1)) / Double(per), (high - 24 - under * (rows - 1)) / rows / shape
            )
            if across > best.across + 2 { best = (across, per) }
        }
        let across = max(best.across, 40)
        let tall = across * shape
        let rows = Double((count + best.per - 1) / best.per)
        let (_, seats) = ToAndFro(per: best.per, cell: across + beside).seats(count, wide, (tall + under) * rows)
        let top = (high - (tall + under) * rows) / 2
        return zip(seats, shapes).map { seat, camera in
            var seat = seat
            seat.at.y += top
            seat.width = camera == nil ? min(tall * 0.6, across * 0.6, 170) : across
            seat.height = camera == nil ? nil : tall
            return seat
        }
    }
}

/// Seats on a line that goes to and fro: the first row to the right, the next one back.
struct ToAndFro {
    /// How many in a row.
    var per: Int
    /// Room that stays free at the sides and at the bottom.
    var side = 0.0
    var bottom = 0.0
    /// How far they're off the row, so it doesn't look like a table.
    var uneven = 0.0
    /// The most room for each.
    var cell = Double.greatestFiniteMagnitude

    /// The room for each, and all the seats, `width` still to be said.
    func seats(_ count: Int, _ wide: Double, _ high: Double) -> (room: (Double, Double), seats: [Line.Seat]) {
        let per = max(per, 1)
        let rows = max((count + per - 1) / per, 1)
        let across = min((wide - 2 * side) / Double(per), cell)
        let left = (wide - across * Double(per)) / 2
        let tall = (high - bottom) / Double(rows)
        let seats = (0..<count).map { at in
            let (row, column) = (at / per, at % per)
            let back = row % 2 == 1
            let place = Double(back ? per - 1 - column : column)
            let off = [-1, 0.8, -0.35, 1][at % 4] * uneven
            var seat = Line.Seat(at: Spot(left + across * (place + 0.5), tall * (Double(row) + 0.5) + off), width: 0)
            if per == 1 { return seat.upright }
            if back { (seat.into, seat.out) = (Spot(1, 0), Spot(-1, 0)) }
            return seat
        }
        return ((across, tall), seats)
    }
}
