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

    /// Everybody in a call in which nobody has a camera on, or only you: then `mine` is how high your picture is for its
    /// width. The last one is you. (Where others have theirs on, the core says where everybody is.)
    static func inCall(_ count: Int, mine: Double? = nil, size: Spot) -> [Line.Seat] {
        var seats = mine.flatMap { count > 0 ? withYou(count, $0, size) : nil } ?? round(count, size)
        // The line goes on under them.
        if let first = seats.first, first.out.y > 0 { seats[0].named = .above }
        return seats
    }

    private static func withYou(_ count: Int, _ mine: Double, _ size: Spot) -> [Line.Seat] {
        let beside = size.y < 420 && size.x > size.y * 1.4
        // In the corner, and as large as it is there beside others' pictures.
        let shape = within(mine, 2 / 3, 1.5)
        let scale = within((beside ? size.y * 1.3 : size.x) / 390, 0.8, 1.5)
        let usual = (count == 2 ? 104 : 86) * scale * (1.5 / shape).squareRoot()
        let width = min(usual, size.y * (beside ? 0.8 : 0.4) / shape)
        let high = width * shape
        let you = Line.Seat(at: Spot(size.x - 14 - width / 2, size.y - 10 - high / 2), width: width, height: high)
        if beside { return round(count - 1, Spot(size.x - width - 40, size.y)) + [you] }
        let others = round(count - 1, Spot(size.x, size.y - high - 24))
        return (count == 2 ? others.map(\.upright) : others) + [you.upright]
    }

    private static func round(_ count: Int, _ size: Spot) -> [Line.Seat] {
        let (wide, high) = (size.x, size.y)
        let small = wide < 560
        guard count > 0 else { return [] }
        if count == 1 { return [Line.Seat(at: Spot(wide / 2, high * 0.46), width: min(small ? 150 : 196, high * 0.4))] }
        if count == 2, small {
            let across = min(150, high * 0.27)
            return [0.3, 0.74].map { Line.Seat(at: Spot(wide / 2, high * $0), width: across).upright }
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
            seat.width = max(across, 24)
            // Room for their names under them.
            seat.at.y = max(seat.at.y - 16, seat.width / 2)
            return seat
        }
    }

    /// The same in one row under a shared screen.
    static func strip(_ count: Int, mine: Double? = nil, size: Spot) -> [Line.Seat] {
        let gap = gapInStrip(count, size.x)
        let across = min(66, size.y * 0.4, gap * 0.78)
        // Names are under them, or on both sides.
        let crowded = crowded(count, size.x)
        let high = size.y * (crowded ? 0.5 : 0.4)
        return (0..<count).map { at in
            let off = (Double(at) - Double(count - 1) / 2) * gap
            var seat = Line.Seat(at: Spot(size.x / 2 + off, high + (at % 2 == 0 ? -4 : 5)), width: across)
            if crowded, at % 2 == 0 { seat.named = .above }
            if at == count - 1, let mine {
                let shape = within(mine, 0.75, 1.34)
                seat.width = min(min(size.y * 0.6, 86) / shape, gap * 0.8)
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
