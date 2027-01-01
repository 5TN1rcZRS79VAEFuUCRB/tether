import XCTest

@testable import Tether

extension CGColor {
    /// Nobody sees any difference.
    func looks(like other: Tone) -> Bool {
        let (one, other) = (components ?? [], other.cg.components ?? [])
        return one.count == other.count && zip(one, other).allSatisfy { abs($0 - $1) < 0.002 }
    }
}

extension XCTestCase {
    func assertSame(_ one: CGColor?, _ other: Tone, _ why: String = "", file: StaticString = #filePath, line: UInt = #line) {
        XCTAssertTrue(one?.looks(like: other) ?? false, "\(why) \(String(describing: one)), not \(other)", file: file, line: line)
    }

    func assertSame(_ one: Tone?, _ other: Tone, _ why: String = "", file: StaticString = #filePath, line: UInt = #line) {
        assertSame(one?.cg, other, why, file: file, line: line)
    }
}

/// The line everybody is on: how it moves, where people are on it, its knot and its colours.
final class LookTests: XCTestCase {
    private func onALine(_ count: Int) -> Line {
        let line = Line(thick: 5, slack: 1.1)
        let seats = ToAndFro(per: 3).seats(count, 900, 500).seats
        let people = seats.enumerated().map { at, seat in
            var seat = seat
            seat.width = 100
            return (Line.Tied(id: "\(at)"), seat)
        }
        line.set(sides: 0...900, people: people)
        return line
    }

    @discardableResult
    private func run(_ line: Line, _ seconds: Double) -> Bool {
        var busy = true
        for _ in 0..<Int(seconds * 60) { busy = line.step(1 / 60, sway: 0) }
        return busy
    }

    private func assertNear(_ a: Spot?, _ b: Spot, _ most: Double = 0.5, line: UInt = #line) {
        guard let a else { return XCTFail("nobody's there", line: line) }
        XCTAssertLessThan((a - b).long, most, "\(a) and \(b)", line: line)
    }

    func testComesToRestWhereEverybodyBelongs() {
        let line = onALine(5)
        XCTAssertFalse(run(line, 8), "it never stops")
        for (id, home) in [("0", Spot(150, 125)), ("2", Spot(750, 125)), ("3", Spot(750, 375)), ("4", Spot(450, 375))] {
            assertNear(line.knot(id)?.at, home)
            XCTAssertEqual(line.knot(id)?.scale, 1)
        }
        // It hangs down between two next to each other.
        XCTAssertGreaterThan(line.points(0, count: 2)[1].y, 135)
        XCTAssertEqual(line.under(Spot(160, 140)), "0")
        XCTAssertNil(line.under(Spot(300, 125)))
    }

    /// On an iPad two people can be far apart.
    func testALongPieceDoesntHangDeep() {
        func middle(_ deepest: Double) -> Double {
            let line = Line(thick: 3.2, slack: 1.2, deepest: deepest)
            let seats = [Line.Seat(at: Spot(60, 50), width: 56), Line.Seat(at: Spot(760, 50), width: 56)]
            line.set(sides: 0...820, people: seats.enumerated().map { (Line.Tied(id: "\($0)"), $1) }, calm: true)
            return line.points(0, count: 2)[1].y - 50
        }
        XCTAssertEqual(middle(18), 18, accuracy: 1)
        XCTAssertGreaterThan(middle(.infinity), 100)
    }

    func testWhoeverIsPulledAtTakesTheNextAlongAndComesBack() {
        let line = onALine(3)
        run(line, 8)
        line.hold("2", at: Spot(880, 480))
        run(line, 3)
        XCTAssertGreaterThan(line.knot("2")!.at.y, 380)
        let next = line.knot("1")!.at
        XCTAssert(next.x > 455 && next.y > 255, "\(next)")
        line.hold("2", at: nil)
        XCTAssertFalse(run(line, 8))
        assertNear(line.knot("2")?.at, Spot(750, 250))
    }

    /// The line is there with a voice, and goes a little after it.
    func testTremblesWithAVoiceAtOnce() {
        let line = onALine(3)
        run(line, 8)
        let straight = line.points(0, count: 40)
        line.setLoud("1", 1)
        run(line, 0.05)
        XCTAssertGreaterThan(line.knot("1")!.loud, 0.8)
        XCTAssertGreaterThan(zip(line.points(0, count: 40), straight).map { ($0 - $1).long }.max()!, 3)
        line.setLoud("1", 0)
        run(line, 0.05)
        XCTAssertGreaterThan(line.knot("1")!.loud, 0.4)
        run(line, 0.4)
        XCTAssertLessThan(line.knot("1")!.loud, 0.02)
    }

    /// For whoever doesn't want anything to move, whoever talks only has a shine around them.
    func testNothingTremblesWhenItMayNotMove() {
        let line = Line(thick: 5, slack: 1.1)
        let people = [Line.Seat(at: Spot(100, 100), width: 90), Line.Seat(at: Spot(400, 100), width: 90)].enumerated()
        func set(calm: Bool) { line.set(sides: 0...500, people: people.map { (Line.Tied(id: "\($0)"), $1) }, calm: calm) }
        set(calm: false)
        line.setLoud("0", 1)
        run(line, 1)
        XCTAssertGreaterThan(line.knot("0")!.scale, 1)
        set(calm: true)
        XCTAssertEqual(line.loud(line.knot("0")!), 1)
        XCTAssertEqual(line.knot("0")!.scale, 1)
        let hanging = line.points(0, count: 40)
        line.setLoud("0", 0)
        XCTAssertEqual(line.loud(line.knot("0")!), 0)
        XCTAssertEqual(line.points(0, count: 40), hanging)
    }

    func testGoesAroundWhoeverIsWider() {
        let line = Line(thick: 5, slack: 1.1)
        let above = Line.Seat(at: Spot(600, 100), width: 100)
        let below = Line.Seat(at: Spot(600, 380), width: 320, height: 180, into: Spot(1, 0))
        line.set(sides: 0...800, people: [(Line.Tied(id: "a"), above), (Line.Tied(id: "b"), below)], calm: true)
        for spot in line.points(0, count: 40) where spot.y > 380 - 90 {
            XCTAssertGreaterThanOrEqual(spot.x, 600 + 160 - 0.01, "over the tile at \(spot)")
        }
    }

    func testStaysCalmWhenPicturesAreLate() {
        let line = onALine(6)
        for _ in 0..<600 { line.step(2, sway: 1) }
        for id in 0..<6 {
            let at = line.knot("\(id)")!.at
            XCTAssert((0..<900).contains(at.x) && (0..<500).contains(at.y), "\(at)")
        }
    }

    /// Whoever stays keeps their place on the way to the new one; whoever's new begins small.
    func testPeopleComeAndGo() {
        let line = onALine(3)
        line.settle()
        let seats = ToAndFro(per: 3).seats(3, 900, 700).seats
        line.set(sides: 0...900, people: [("0", 0), ("new", 1), ("2", 2)].map { id, at in
            var seat = seats[at]
            seat.width = 100
            return (Line.Tied(id: id), seat)
        })
        assertNear(line.knot("0")?.at, Spot(150, 250), 0.01)
        XCTAssertEqual(line.knot("new")?.scale, 0)
        XCTAssertNil(line.knot("1"))
        run(line, 8)
        assertNear(line.knot("0")?.at, Spot(150, 350))
        XCTAssertEqual(line.knot("new")?.scale, 1)
    }

    func testRowsGoToAndFro() {
        let ((across, _), seats) = ToAndFro(per: 3).seats(5, 900, 500)
        XCTAssertEqual(across, 300)
        XCTAssertEqual(seats.map(\.at.x), [150, 450, 750, 750, 450])
        XCTAssertEqual(seats[3].into, Spot(1, 0))
    }

    private let screens = [
        Spot(320, 380), Spot(375, 520), Spot(402, 640), Spot(700, 240), Spot(820, 1000), Spot(1180, 640), Spot(375, 300), Spot(900, 330),
    ]

    /// In a call everybody has room, whatever the screen is like, and whether your camera is on or not.
    func testEverybodyHasRoomInACall() {
        for size in screens {
            for count in 1...9 {
                for mine in [nil, 0.5625, 0.75, 1, 1.34, 1.78] {
                    let seats = Seats.inCall(count, mine: mine, size: size)
                    XCTAssertEqual(seats.count, count)
                    check(seats, size, "\(count), \(mine ?? 0) in \(size)")
                    let strip = Spot(size.x, 122)
                    let under = Seats.strip(count, mine: mine, size: strip)
                    check(under, strip, "\(count), \(mine ?? 0) under a screen in \(strip)")
                    // The last one is you.
                    let yours = (0..<count).map { $0 == count - 1 && mine != nil }
                    XCTAssertEqual(seats.map { $0.height != nil }, yours)
                    XCTAssertEqual(under.map { $0.height != nil }, yours)
                }
            }
        }
    }

    /// It's where it would be beside others' pictures.
    func testYourPictureIsInTheCorner() {
        for size in screens {
            for count in 2...6 {
                let you = Seats.inCall(count, mine: 1.78, size: size).last!
                XCTAssertEqual(size.x - (you.at.x + you.width / 2), 14, accuracy: 0.01)
                XCTAssertEqual(size.y - (you.at.y + you.high / 2), 10, accuracy: 0.01)
                XCTAssertEqual(you.high / you.width, 1.5, accuracy: 0.01)
            }
        }
        let two = Seats.inCall(2, mine: 1.78, size: Spot(390, 640))
        XCTAssertEqual(two[1].width, 104, accuracy: 0.01)
        XCTAssertEqual(two[0].out, Spot(0, 1), "the line comes from above")
        XCTAssertEqual(two[1].into, Spot(0, -1))
        XCTAssertEqual(Seats.inCall(3, mine: 1.78, size: Spot(390, 640))[2].width, 86, accuracy: 0.01)
        // Held sideways, you're beside them, and the line comes from there.
        let side = Seats.inCall(2, mine: 0.5625, size: Spot(800, 300))
        XCTAssertLessThan(side[0].at.x + side[0].width / 2, side[1].at.x - side[1].width / 2)
        XCTAssertEqual(side[1].into, Spot(-1, 0))
        // It's neither tiny nor huge, and leaves room for the others.
        XCTAssertEqual(Seats.inCall(2, mine: 1.78, size: Spot(820, 1000))[1].width, 156, accuracy: 0.01)
        XCTAssertEqual(Seats.inCall(2, mine: 1.78, size: Spot(300, 640))[1].width, 83.2, accuracy: 0.01)
        XCTAssertEqual(Seats.inCall(2, mine: 1.78, size: Spot(375, 300))[1].high, 120, accuracy: 0.01)
    }

    /// Everybody's name is under them, and there's room for it.
    func testNamesHaveRoomInACall() {
        for size in screens where size.y > 300 {
            for count in 1...9 {
                let seats = Seats.inCall(count, size: size)
                for seat in seats {
                    let end = seat.at.y + seat.width / 2
                    let next = seats.filter { $0.at.y > end && abs($0.at.x - seat.at.x) < $0.width }.map { $0.at.y - $0.width / 2 }.min()
                    XCTAssertGreaterThan((next ?? size.y) - end, 30, "\(seat.at) of \(count) in \(size)")
                }
            }
        }
        // Pictures and names together are in the middle.
        let row = Seats.inCall(4, size: Spot(700, 240))
        XCTAssertEqual(row.map(\.at.y).reduce(0, +) / 4 + 16, 115, accuracy: 3)
    }

    /// A phone on its side has room for one row or two, and everybody is large enough there.
    func testOnItsSideAPhoneHasRoomForAll() {
        for count in 1...9 {
            for seat in Seats.inCall(count, size: Spot(700, 240)) { XCTAssertGreaterThan(seat.width, 45, "\(count)") }
        }
    }

    /// Under a shared screen their names don't run into each other.
    func testNamesHaveRoomUnderAScreen() {
        for wide in [320.0, 375, 402, 820] {
            for count in 1...12 {
                let seats = Seats.strip(count, size: Spot(wide, 122))
                let names = seats.map { seat in
                    let most = Seats.nameInStrip(seat.at.x, count, wide)
                    return seat.at.x - most / 2...seat.at.x + most / 2
                }
                let sides = Seats.crowded(count, wide) ? 2 : 1
                // Over them as under them, if that's where they are.
                if sides == 2 { for seat in seats { XCTAssertEqual(seat.at.y, 122 - seat.at.y, accuracy: 11) } }
                for (at, name) in names.enumerated() {
                    XCTAssert(name.lowerBound > 0 && name.upperBound < wide, "\(name) of \(count) in \(wide)")
                    XCTAssertGreaterThan(name.upperBound - name.lowerBound, 35, "\(count) in \(wide)")
                    if at >= sides { XCTAssertGreaterThan(name.lowerBound, names[at - sides].upperBound, "\(count) in \(wide)") }
                }
            }
        }
    }

    /// Everybody's name is under them, unless the line goes on there, or there isn't room for all of them side by side.
    func testNamesAreOutOfTheWay() {
        func above(_ seats: [Line.Seat]) -> [Bool] { seats.map { $0.named == .above } }
        XCTAssertEqual(above(Seats.inCall(2, size: Spot(390, 640))), [true, false])
        XCTAssertEqual(above(Seats.inCall(2, mine: 1.78, size: Spot(390, 640))), [true, false])
        XCTAssertEqual(above(Seats.inCall(4, size: Spot(390, 640))), [false, false, false, false])
        XCTAssertEqual(above(Seats.inCall(2, size: Spot(700, 240))), [false, false])
        XCTAssertEqual(above(Seats.inCall(0, size: Spot(390, 640))), [])
        XCTAssertEqual(above(Seats.strip(4, size: Spot(390, 122))), [false, false, false, false])
        let many = Seats.strip(9, mine: 1.78, size: Spot(390, 122))
        XCTAssertEqual(above(many), (0..<9).map { $0 % 2 == 0 })
    }

    private func check(_ seats: [Line.Seat], _ size: Spot, _ what: String) {
        for (at, seat) in seats.enumerated() {
            XCTAssertGreaterThan(min(seat.width, seat.high), 20, what)
            XCTAssert(seat.at.x - seat.width / 2 >= 0 && seat.at.x + seat.width / 2 <= size.x, "\(what): \(at) \(seat.at) \(seat.width)")
            XCTAssert(seat.at.y - seat.high / 2 >= 0 && seat.at.y + seat.high / 2 <= size.y, "\(what): \(at) \(seat.at) \(seat.high)")
            for other in seats[..<at] {
                let off = seat.at - other.at
                let apart = abs(off.x) >= (seat.width + other.width) / 2 || abs(off.y) >= (seat.high + other.high) / 2
                XCTAssert(apart, "\(what): \(at) is over another")
            }
        }
    }

    // MARK: How loud a voice is

    /// One after the other, so many 10 ms of so many decibels, and how loud it's said to be at the end of each.
    private func after(_ parts: [(times: Int, decibels: Double)]) -> [Double] {
        var heard = Heard()
        var now = 1_000.0
        return parts.map { part in
            for _ in 0..<part.times {
                now += 0.01
                heard.sound(pow(10, part.decibels / 20), lasting: 0.01, at: now)
            }
            return heard.loudness(at: now)!
        }
    }

    func testAVoiceIsThereAtOnceAndSoonGone() {
        let loud = after([(200, -70), (1, -30), (1, -16), (3, -70), (30, -70)])
        XCTAssertEqual(loud[0], 0)
        XCTAssert((0.5..<0.6).contains(loud[1]), "\(loud)")
        XCTAssertGreaterThan(loud[2], 0.99)
        XCTAssert((0.7..<0.95).contains(loud[3]), "\(loud): it isn't missed when it's asked for now and then")
        XCTAssertEqual(loud[4], 0)
    }

    func testANoiseThatStaysIsNoVoice() {
        // A fan starts. After three seconds it's known, and a voice still shows.
        let loud = after([(200, -90), (10, -38), (320, -38), (3, -20), (100, -38)])
        XCTAssertGreaterThan(loud[1], 0.2)
        XCTAssertEqual(loud[2], 0)
        XCTAssertGreaterThan(loud[3], 0.6)
        XCTAssertEqual(loud[4], 0)
    }

    func testALongNoteStaysOne() {
        XCTAssertGreaterThan(after([(1, -20), (1_000, -18)])[1], 0.7)
    }

    func testNothingSaysHowLoudItIsOnceNoSoundComes() {
        var heard = Heard()
        XCTAssertNil(heard.loudness(at: 5))
        heard.sound(0.1, lasting: 0.01, at: 5)
        XCTAssertNotNil(heard.loudness(at: 5.4))
        XCTAssertNil(heard.loudness(at: 5.6))
    }

    func testLargePiecesOfASoundFadeAsFastAsSmallOnes() {
        var (small, large) = (Heard(), Heard())
        small.sound(0.1, lasting: 0.01, at: 0)
        large.sound(0.1, lasting: 0.01, at: 0)
        for at in 1...4 { small.sound(1e-5, lasting: 0.01, at: Double(at) / 100) }
        large.sound(1e-5, lasting: 0.04, at: 0.04)
        XCTAssertEqual(small.loudness(at: 0.04)!, large.loudness(at: 0.04)!, accuracy: 1e-9)
        XCTAssertGreaterThan(large.loudness(at: 0.04)!, 0.5)
    }

    func testTheKnotIsTheSameUpsideDown() {
        for (post, thick) in [(5.0, 5.0), (3.2, 3.2), (20.0, 10.0)] {
            let knot = Hitch(post: post, line: thick)
            let (lower, upper, over) = (bounds(knot.pieces[0]), bounds(knot.pieces[1]), bounds(knot.pieces[2]))
            assertNear(lower.high, -upper.low, 0.05)
            assertNear(over.high, -over.low, 0.05)
            // The turns lie above and below the line, as far as it hides.
            XCTAssertEqual(-over.low.y, knot.half - knot.gap, accuracy: 0.05)
        }
    }

    /// Of the points it goes through.
    private func bounds(_ piece: [Hitch.Stroke]) -> (low: Spot, high: Spot) {
        var spots: [Spot] = []
        for stroke in piece {
            switch stroke {
            case .move(let to), .line(let to): spots.append(to)
            case .curve(let one, let two, let to):
                let from = spots.last!
                for part in 1...20 {
                    let (u, v) = (Double(part) / 20, 1 - Double(part) / 20)
                    spots.append(from * (v * v * v) + one * (3 * v * v * u) + two * (3 * v * u * u) + to * (u * u * u))
                }
            case .close: break
            }
        }
        return (
            Spot(spots.map(\.x).min()!, spots.map(\.y).min()!), Spot(spots.map(\.x).max()!, spots.map(\.y).max()!)
        )
    }

    func testColoursAreWhatBrowsersMakeOfThem() {
        func hex(_ tone: Tone) -> String {
            let (red, green, blue) = tone.parts
            return [red, green, blue].map { String(format: "%02x", Int(($0 * 255).rounded())) }.joined()
        }
        XCTAssertEqual(hex(Tone(1, 0, 0)), "ffffff")
        XCTAssertEqual(hex(Tone(0, 0, 0)), "000000")
        // Pure red is oklch(0.62796 0.25768 29.234).
        XCTAssertEqual(hex(Tone(0.62796, 0.25768, 29.234)), "ff0000")
        XCTAssertEqual(hex(Tone(0.207, 0.01, 273)), "16171c")
        XCTAssertEqual(hex(Tone(0.94, 0.024, 84)), "f3eada")
        XCTAssertEqual(Hue(200), Hue(0))
        XCTAssertGreaterThanOrEqual(Hue.all.count, 9)
    }

    /// Everybody has two, which differ, and what's between them is no grey.
    func testEverybodysColoursAreTwo() {
        for hue in Hue.all {
            assertSame(hue.at(0), hue.first)
            assertSame(hue.at(1), hue.second)
            XCTAssertGreaterThan(abs(remainder(hue.second.kind - hue.first.kind, 360)), 30, "\(hue)")
            for part in stride(from: 0.0, through: 1, by: 0.25) {
                XCTAssertGreaterThanOrEqual(hue.at(part).strong, min(hue.first.strong, hue.second.strong) - 0.001, "\(hue)")
            }
        }
        for (one, leaves, other, comes) in [(Hue(0), 0.0, Hue(9), 1.0), (Hue(17), 1, Hue(3), 0), (Hue(5), 0.5, Hue(5), 0.5)] {
            for lingers in [false, true] {
                let way = Way.from(one, leaves, to: other, comes, lingers: lingers)
                assertSame(way.tones.first, one.at(leaves))
                assertSame(way.tones.last, other.at(comes))
            }
        }
    }

    /// Round them, from the left to the right.
    func testAKnotHasTheColourOfTheRingItsTiedTo() {
        func spot(_ angle: Double) -> Double { Hue.spot(Spot(cos(angle * .pi / 180), sin(angle * .pi / 180)) * 30) }
        XCTAssertEqual(spot(0), 0.95, accuracy: 0.001, "to the right it's nearly the second")
        XCTAssertEqual(spot(90), 0.715, accuracy: 0.001, "below it's further than in the middle")
        XCTAssertEqual(spot(180), 0.05, accuracy: 0.001)
        XCTAssertEqual(Hue.spot(.zero), 0.5, "in the middle of them it's neither")
    }

    /// It goes through both of somebody's colours beside what they say, and then through both of whoever is next.
    func testTheLineGoesThroughEverybodysColours() {
        let (one, next) = (Hue(2), Hue(11))
        func goes(_ tie: Tie, _ stops: [(Double, Tone)], line: UInt = #line) {
            let turns = Turns.beside(tie, one, next)
            for (along, tone) in stops { assertSame(turns.at(along), tone, "\(along)", line: line) }
        }
        for back in [false, true] {
            let (from, to) = back ? (one.second, one.first) : (one.first, one.second)
            goes(Tie(last: false, back: back), [(0, from), (0.5, one.at(0.5)), (1, to)])
            // It's soon over from one to the other.
            goes(Tie(back: back), [(0, from), (1 / 2.6, to), (1.6 / 2.6, next.first), (1, next.second)])
            // That's your picture, and the line beside it goes on to your first colour.
            goes(Tie(ends: true, back: back), [(0, from), (1 / 1.6, to), (1, next.second), (2, next.second)])
        }
        // Behind what's on it it's the same for whoever comes there and leaves from there.
        goes(Tie(), [(-1, one.at(0.5)), (2, next.at(0.5))])
        // From one that's almost the same as the next there's little to go.
        let near = Hue.all.min { one.second.apart($0.first) < one.second.apart($1.first) }!
        let long = one.second.apart(near.first) / 46
        XCTAssertLessThan(long, 0.3)
        assertSame(Turns.beside(Tie(), one, near).at((1 + long) / (2 + long)), near.first)
    }

    /// A sign of somebody's, and another one: from one of their colours to the other, and the next time back.
    func testBetweenTheSignsOfOnePersonTheLineGoesThereAndBack() {
        let theirs = Hue(18)
        let (there, back) = (Turns.between(theirs), Turns.between(theirs, back: true))
        for (along, tone) in [(0.0, theirs.first), (0.5, theirs.at(0.5)), (1, theirs.second)] {
            assertSame(there.at(along), tone)
            assertSame(back.at(1 - along), tone)
        }
        for turns in [there, back] { for along in [-1.0, 2] { assertSame(turns.at(along), theirs.at(0.5)) } }
    }

    /// What's behind something at either end doesn't count: what's seen of a piece goes all the way from 0 to 1.
    func testHowFarAlongItsPieceTheLineIs() {
        let reach = Strand.reach(Tie(below: 20, half: 15), from: 10, half: 5, high: 100)
        for (y, along) in [(0, -1), (10, -1), (12.5, -0.5), (15, 0), (60, 0.5), (105, 1), (112.5, 1.5), (120, 2), (200, 2)] {
            XCTAssertEqual(reach.along(y), along, accuracy: 0.001)
            if 10...120 ~= y { XCTAssertEqual(reach.part(along), (y - 10) / 110, accuracy: 0.001) }
        }
        // Between two of a few in a row there's nothing on it.
        let bare = Strand.reach(Tie(first: false, last: false), from: 0, half: 0, high: 40)
        XCTAssertEqual([-5, 0, 10, 40, 45].map(bare.along), [0, 0, 0.25, 1, 1])
        // Two signs that are too close to each other.
        let none = Strand.reach(Tie(below: 30, half: 15), from: 30, half: 15, high: 20)
        XCTAssertEqual([30, 45, 46].map(none.along), [-1, 0, 1])
    }

    /// Where one row's piece of the line through a chat ends, the next one's begins, and goes the same way.
    func testTheLineThroughAChatIsWhole() {
        for right in [true, false] {
            let first = Strand.piece(Tie(first: true, last: false, right: right), from: Strand.faceAt, start: 0, high: 90)
            let middle = Strand.piece(Tie(first: false, last: false, right: right), from: 0, start: 0, high: 40)
            let last = Strand.piece(Tie(first: false, last: true, right: right, below: Strand.faceAt), from: 0, start: 0, high: 60)
            XCTAssertEqual(first.a, Spot(Strand.x, Strand.faceAt))
            for (upper, lower, high) in [(first, middle, 90.0), (middle, last, 40)] {
                assertNear(upper.d - Spot(0, high), lower.a, 0.001)
                // Straight down, both.
                XCTAssertEqual(upper.c.x, upper.d.x)
                XCTAssertEqual(lower.a.x, lower.b.x)
            }
            // To the middle of whoever is next, whose row it isn't.
            assertNear(last.d, Spot(Strand.x, 60 + Strand.faceAt), 0.001)
            XCTAssertEqual(middle.at(0.5).x > Strand.x, right)
        }
    }

    /// A new row's piece is straight at first, and bends then: every point goes straight to its place.
    func testTheLineBendsLittleByLittle() {
        for tie in [Tie(), Tie(right: false), Tie(ends: true), Tie(last: false), Tie(first: false), Tie(first: false, last: false)] {
            let bent = Bend(tie)
            func piece(_ bend: Bend) -> Curve { bend.piece(from: Strand.faceAt, start: 0, high: 120) }
            let (from, to) = (piece(bent.straight), piece(bent))
            for part in stride(from: 0.0, through: 1, by: 0.125) {
                XCTAssertEqual(from.at(part).x, Strand.x, accuracy: 0.001)
                XCTAssertEqual(from.at(part).y, to.at(part).y, accuracy: 0.001, "it only goes sideways")
            }
            let half = piece(bent.straight + Bend(parts: (bent - bent.straight).parts * 0.5))
            for part in stride(from: 0.0, through: 1, by: 0.125) {
                assertNear(half.at(part), (from.at(part) + to.at(part)) * 0.5, 0.001)
            }
            assertNear(Strand.piece(tie, from: Strand.faceAt, start: 0, high: 120).at(0.4), to.at(0.4), 0.001)
        }
    }

    /// Where the line is said to be beside a row is where it's drawn.
    func testTheLineAtAnyHeight() {
        for (first, last) in [(true, true), (true, false), (false, false), (false, true)] {
            for ends in last ? [false, true] : [false] {
                let tie = Tie(first: first, last: last, right: ends, below: Strand.end, ends: ends)
                let from = first ? Strand.faceAt : 0
                let whole = Strand.piece(tie, from: from, start: from, high: 90)
                for part in stride(from: 0.0, through: 1, by: 0.05) {
                    let spot = whole.at(part)
                    XCTAssertEqual(Strand.aside(spot.y, tie, from: from, high: 90), spot.x - Strand.x, accuracy: 0.01)
                }
                // Under all of it, it's as it ends.
                XCTAssertEqual(Strand.aside(400, tie, from: from, high: 90), whole.d.x - Strand.x, accuracy: 0.01)
            }
        }
    }

    /// What's behind a picture isn't drawn, and the rest is where it was.
    func testTheLineBeginsUnderAPicture() {
        let whole = Strand.piece(Tie(), from: Strand.faceAt, start: 0, high: 140)
        let seen = Strand.piece(Tie(), from: Strand.faceAt, start: Strand.faceAt + 18, high: 140)
        XCTAssertEqual(seen.a.y, Strand.faceAt + 18, accuracy: 0.01)
        assertNear(seen.d, whole.d, 0.001)
        for part in stride(from: 0.0, through: 1, by: 0.1) {
            let spot = seen.at(part)
            let nearest = (0...400).map { (whole.at(Double($0) / 400) - spot).long }.min()!
            XCTAssertLessThan(nearest, 0.4)
        }
    }
}
