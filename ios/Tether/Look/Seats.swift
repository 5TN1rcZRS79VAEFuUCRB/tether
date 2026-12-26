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

    /// Everybody in a call; `cameras` says whose picture moves. The last one is you.
    static func inCall(_ cameras: [Bool], size: Spot) -> [Line.Seat] {
        let (wide, high) = (size.x, size.y)
        let count = cameras.count
        let small = wide < 560
        guard count > 0 else { return [] }
        if count == 1 {
            let most = min(small ? 150 : 196, high * 0.4)
            guard cameras[0] else { return [Line.Seat(at: Spot(wide / 2, high * 0.46), width: most)] }
            let across = min(wide * 0.93, (high - 20) / 1.2)
            return [Line.Seat(at: Spot(wide / 2, high / 2), width: across, height: across * 1.2)]
        }
        if count == 2, cameras.contains(true) { return two(cameras, wide, high, small: small) }
        if cameras.contains(true) { return tiles(cameras, wide, high, small: small) }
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
        let rows = Rows(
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
    static func strip(_ count: Int, size: Spot) -> [Line.Seat] {
        let across = min(66, size.y * 0.4)
        let gap = min(160, (size.x - 16) / Double(max(count, 1)))
        return (0..<count).map { at in
            let off = (Double(at) - Double(count - 1) / 2) * gap
            return Line.Seat(at: Spot(size.x / 2 + off, size.y * 0.4 + (at % 2 == 0 ? -4 : 5)), width: across)
        }
    }

    /// The other one is large, and you're small under them; or beside them, on a phone that's on its side.
    private static func two(_ cameras: [Bool], _ wide: Double, _ high: Double, small: Bool) -> [Line.Seat] {
        if high < 420, wide > high * 1.4 {
            let tall = high - 20
            let mine = min(wide * 0.24, 200)
            let across = min(tall / 0.5625, wide - mine - 72)
            let left = (wide - across - mine - 44) / 2
            let round = min(tall * 0.6, 150)
            return [
                cameras[0]
                    ? Line.Seat(at: Spot(left + across / 2, high / 2), width: across, height: min(tall, across * 0.5625))
                    : Line.Seat(at: Spot(left + across / 2, high / 2 - 10), width: round),
                cameras[1]
                    ? Line.Seat(at: Spot(wide - left - mine / 2, high / 2), width: mine, height: mine * 0.5625)
                    : Line.Seat(at: Spot(wide - left - mine / 2, high / 2 - 10), width: min(round, 84)),
            ]
        }
        let mine = small ? 168.0 : 228.0
        let mineHigh = cameras[1] ? mine * 0.5625 : 84
        let room = max(high - (cameras[1] ? mineHigh : mineHigh + 26) - (small ? 60 : 66), 80)
        let most = wide * (small ? 0.93 : 0.92)
        let tall = small ? min(1.2, room / most) : 0.5625
        let across = min(most, room / tall)
        let first = cameras[0]
            ? Line.Seat(at: Spot(wide / 2, 10 + room / 2), width: across, height: across * tall)
            : Line.Seat(at: Spot(wide / 2, 44 + (room - 34) / 2), width: max(min(170, room - 44), 40))
        let second = cameras[1]
            ? Line.Seat(at: Spot(wide / 2, high - 10 - mineHigh / 2), width: mine, height: mineHigh)
            : Line.Seat(at: Spot(wide / 2, high - 36 - mineHigh / 2), width: mineHigh)
        return [first.upright, second.upright]
    }

    /// Cameras get pictures of the same size, as large as there's room for.
    private static func tiles(_ cameras: [Bool], _ wide: Double, _ high: Double, small: Bool) -> [Line.Seat] {
        let count = cameras.count
        let shape = small ? 0.86 : 0.5625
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
        let (_, seats) = Rows(per: best.per, cell: across + beside).seats(count, wide, (tall + under) * rows)
        let top = (high - (tall + under) * rows) / 2
        return zip(seats, cameras).map { seat, camera in
            var seat = seat
            seat.at.y += top
            seat.width = camera ? across : min(tall * 0.6, across * 0.6, 170)
            seat.height = camera ? tall : nil
            return seat
        }
    }
}

/// Seats on a line that goes to and fro: the first row to the right, the next one back.
struct Rows {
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
