import LiveKit
import SwiftUI
import XCTest

@testable import Tether

/// A call's page: everybody, and what's shared, goes on from where it was when they're shown in another way.
@MainActor
final class CallPageTests: XCTestCase {
    private let display = Spot(400, 800)
    private let hue = Hue(3)
    /// A shared screen over the line, and by itself on the whole display.
    private let over = CGRect(x: 8, y: 300, width: 384, height: 216)
    private let whole = CGRect(x: 0, y: 294, width: 400, height: 212)

    private func pane(_ kind: PaneKind, _ x: Double, _ y: Double, _ width: Double, _ height: Double) -> CallPane {
        CallPane(kind: kind, x: x, y: y, width: width, height: height)
    }

    /// Bob, you, and what Bob shares.
    private func showPictures(_ page: CallPage, from: [String: Pose] = [:], still: Bool = true) {
        page.pictures.stage.set(
            size: display, who: [("bob", hue), (CallMate.yours, hue), (CallPage.shared, hue)],
            places: CallPanes(
                people: [pane(.filling, 0, 260, 400, 260), pane(.small, 300, 540, 90, 135)], screen: pane(.filling, 0, 40, 400, 212), pieces: [],
                knots: [], strung: [], beyond: nil
            ),
            still: still, from: from
        )
    }

    private func showLine(_ page: CallPage, _ line: Line, from: [String: Pose] = [:], calm: Bool = true) {
        line.set(
            sides: 0...400,
            people: [("bob", 100.0), (CallMate.yours, 300)].map { (Line.Tied(id: $0), Line.Seat(at: Spot($1, 600), width: 50)) }, calm: calm,
            from: from
        )
    }

    // MARK: From one way to another

    /// Whoever is shown in another way goes on from where they were, and so does a shared screen.
    func testASharedScreenGoesAlongWithEverybody() {
        let page = CallPage()
        XCTAssert(page.over(.pictures).isEmpty, "the page wasn't there")
        showPictures(page)
        let from = page.over(.strip)
        XCTAssertEqual(Set(from.keys), ["bob", CallMate.yours, CallPage.shared])
        XCTAssertEqual(from[CallPage.shared]?.place, CGRect(x: 0, y: 40, width: 400, height: 212))
        showLine(page, page.strip.line, from: from, calm: false)
        page.screen.belongs(over, corner: 14, still: false)
        XCTAssertEqual(page.pose("bob")!.now.place, CGRect(x: 0, y: 260, width: 400, height: 260), "nobody is there yet")
        XCTAssertEqual(page.pose(CallPage.shared)!.now.place.minY, 40)
        XCTAssert(page.over(.strip).isEmpty, "nothing is new")
        XCTAssertEqual(page.screen.pose.place.minY, 40, "nor does it begin again")
        XCTAssert(page.pictures.stage.panes.isEmpty == false, "only when they're shown there again they begin anew")

        // And back, from wherever it is by then.
        page.screen.belongs(over, corner: 14, still: true)
        let back = page.over(.pictures)
        XCTAssertEqual(back[CallPage.shared]?.place, over)
        XCTAssert(page.pictures.stage.panes.isEmpty)
        showPictures(page, from: back, still: false)
        XCTAssertEqual(page.pose(CallPage.shared)!.now.place, over)
        XCTAssertEqual(page.pose(CallPage.shared)!.home.place, CGRect(x: 0, y: 40, width: 400, height: 212))
    }

    /// There it's alone: nobody else has a place they could go on from.
    func testASharedScreenGoesOntoTheWholeDisplayAndBack() {
        let page = CallPage()
        _ = page.over(.pictures)
        showPictures(page)
        let among = CGRect(x: 0, y: 40, width: 400, height: 212)
        XCTAssertEqual(page.over(.full)[CallPage.shared]?.place, among)
        page.screen.belongs(whole, corner: 0, still: false)
        XCTAssertEqual(page.pose(CallPage.shared)!.now.place, among, "it isn't there yet")
        // Everybody else stays where they were, and can't be seen.
        XCTAssertEqual(page.pose("bob")!.now.place, CGRect(x: 0, y: 260, width: 400, height: 260))
        XCTAssertFalse(page.pose("bob")!.seen)
        XCTAssertNil(page.people)
        page.screen.belongs(whole, corner: 0, still: true)
        let back = page.over(.pictures)
        XCTAssertEqual(Array(back.keys), [CallPage.shared])
        XCTAssertEqual(back[CallPage.shared]?.place, whole)
        showPictures(page, from: back, still: false)
        XCTAssert(page.pose("bob")!.seen)
        XCTAssertEqual(page.pose("bob")!.now.there, 0, "they come again, where they belong")
        XCTAssertEqual(page.pose("bob")!.now.place, CGRect(x: 0, y: 260, width: 400, height: 260))
    }

    /// By itself in both, it only goes somewhere else from now on, as fast as it just was.
    func testFromTheLineToTheWholeDisplayItJustGoesOn() {
        let page = CallPage()
        _ = page.over(.strip)
        showLine(page, page.strip.line)
        page.screen.belongs(over, corner: 14, still: false, atOnce: true)
        _ = page.over(.full)
        page.screen.belongs(whole.offsetBy(dx: 0, dy: -200), corner: 0, still: false)
        XCTAssertEqual(page.screen.pose.place, over)
        for _ in 0..<6 { _ = page.screen.move(1 / 60) }
        let there = page.screen.pose.place.minY
        XCTAssertLessThan(there, 290)
        XCTAssertEqual(page.screen.beside, 1, "what was under it goes along, and fades")
        // Back again at once: it turns round, and doesn't stop first.
        XCTAssertEqual(page.over(.strip)[CallPage.shared]?.place.minY, there)
        page.screen.belongs(over, corner: 14, still: false)
        XCTAssertEqual(page.screen.pose.place.minY, there)
        XCTAssertEqual(page.screen.beside, 0, "what's under it waits until it's there")
        _ = page.screen.move(1 / 60)
        XCTAssertLessThan(page.screen.pose.place.minY, there - 1)
    }

    /// It goes back from where it's seen, in whichever way.
    func testLookedAtFromCloseUpItGoesBackFromThere() {
        for next in [CallWay.pictures, .strip] {
            let page = CallPage()
            _ = page.over(.strip)
            _ = page.over(.full)
            page.screen.belongs(whole, corner: 0, still: true)
            page.zoom(CallPage.shared) { $0.to(2, at: .zero, picture: whole, box: CGSize(width: 400, height: 800), pan: Spot(-60, 0)) }
            let seen = whole.insetBy(dx: -200, dy: -106).offsetBy(dx: -60, dy: 0)
            XCTAssertEqual(page.over(next)[CallPage.shared]?.place, seen)
            XCTAssertFalse(page.zoom(of: CallPage.shared).zoomed, "it's that large by itself now")
            if next == .pictures { continue }
            page.screen.belongs(over, corner: 14, still: false)
            XCTAssertEqual(page.screen.pose.place, seen)
        }
    }

    func testAPageThatWasClosedBeginsAnew() {
        let page = CallPage()
        _ = page.over(.pictures)
        showPictures(page)
        _ = page.over(.strip)
        page.gone()
        XCTAssertNil(page.way)
        XCTAssertNil(page.pose("bob"))
        XCTAssert(page.over(.strip).isEmpty)
        page.screen.belongs(over, corner: 14, still: false)
        XCTAssertEqual(page.screen.pose.place, over)
    }

    /// Turned, everybody is as far from the middle of the display as before, in whichever way they're shown, or were the last
    /// time.
    func testTurnedEverybodyIsAsFarFromTheMiddle() {
        let (upright, across) = (CGSize(width: 400, height: 800), CGSize(width: 800, height: 400))
        let page = CallPage()
        func off(_ id: String, _ size: CGSize) -> Spot {
            let place = page.pose(id)!.now.place
            return Spot(place.midX - size.width / 2, place.midY - size.height / 2)
        }
        func assertStays(_ ids: [String], line: UInt = #line) {
            for (one, other) in [(upright, across), (across, upright)] {
                let before = ids.map { off($0, one) }
                page.lies(on: other, turns: false)
                XCTAssertEqual(ids.map { off($0, other) }, before, line: line)
                XCTAssertEqual(page.display.seen, other)
            }
        }
        page.lies(on: upright, turns: false)
        _ = page.over(.pictures)
        showPictures(page)
        assertStays(["bob", CallMate.yours, CallPage.shared])
        _ = page.over(.strip)
        showLine(page, page.strip.line)
        page.screen.belongs(over, corner: 14, still: true)
        assertStays(["bob", CallMate.yours, CallPage.shared])
        _ = page.over(.full)
        assertStays(["bob", CallMate.yours, CallPage.shared])
        _ = page.over(.line)
        showLine(page, page.line.line)
        assertStays(["bob", CallMate.yours])
        // It's said again with everything that's new.
        let places = page.display.places
        page.lies(on: upright, turns: false)
        XCTAssertEqual(page.display.places, places)
    }

    /// A page that was laid out for another size is moved so that it's in the middle.
    func testAPageIsInTheMiddle() {
        let display = Display()
        display.set(CGSize(width: 400, height: 800), turns: false)
        XCTAssertEqual(display.off(CGSize(width: 400, height: 800)), .zero)
        display.set(CGSize(width: 800, height: 400), turns: false)
        XCTAssertEqual(display.off(CGSize(width: 800, height: 400)), .zero)
        XCTAssertEqual(display.off(CGSize(width: 400, height: 800)), Spot(200, -200))
        XCTAssertEqual(display.edge, .zero)
        XCTAssertFalse(display.move(1 / 60), "it's that large already")
    }

    /// On its side a phone has no room for the line under a shared screen. Upright again, they're there again.
    func testWithoutRoomForThemNobodyIsOnTheLine() {
        let page = CallPage()
        _ = page.over(.strip)
        showLine(page, page.strip.line)
        XCTAssert(page.pose("bob")!.seen)
        page.rest()
        XCTAssertEqual(page.pose("bob")?.seen, false)
        XCTAssertEqual(page.pose("bob")?.now.place, CGRect(x: 75, y: 575, width: 50, height: 50), "they fade where they were")
        showLine(page, page.strip.line)
        XCTAssert(page.pose("bob")!.seen)
    }

    /// Small ones are over large ones, and you're over everybody. On the line whoever comes from a large picture is under
    /// the others until they're there.
    func testWhoIsInFront() {
        let page = CallPage()
        _ = page.over(.pictures)
        showPictures(page)
        XCTAssertLessThan(page.depth("bob"), page.depth(CallMate.yours))
        XCTAssertEqual(page.depth(CallPage.shared), page.depth("bob"))
        showLine(page, page.strip.line, from: page.over(.strip))
        XCTAssertLessThan(page.depth("bob"), page.depth(CallMate.yours))
        XCTAssertLessThan(page.depth(CallPage.shared), page.depth("bob"))
    }

    /// Whoever leaves is behind the others, and among the pictures that's for the stage to say.
    func testWhoLeavesIsBehindTheOthers() {
        let page = CallPage()
        _ = page.over(.pictures)
        showPictures(page)
        XCTAssertEqual(page.depth("bob", leaves: true), page.depth("bob"), "they're still there")
        page.pictures.stage.set(
            size: display, who: [(CallMate.yours, hue)],
            places: CallPanes(people: [pane(.whole, 0, 0, 400, 800)], screen: nil, pieces: [], knots: [], strung: [], beyond: nil), still: false
        )
        XCTAssertLessThan(page.depth("bob", leaves: true), 0)
        XCTAssertLessThan(page.depth(CallPage.shared, leaves: true), 0)
        showLine(page, page.strip.line, from: page.over(.strip))
        XCTAssertLessThan(page.depth(CallMate.yours, leaves: true), page.depth("bob"))
        XCTAssertLessThan(page.depth(CallPage.shared, leaves: true), page.depth("bob", leaves: true))
    }

    /// Somebody comes: whoever was there makes room from under them.
    func testWhoMakesRoomIsBehindWhoGetsIt() {
        let page = CallPage()
        func show(_ ids: [String], _ panes: [CallPane]) {
            page.pictures.stage.set(
                size: display, who: ids.map { ($0, hue) },
                places: CallPanes(people: panes, screen: nil, pieces: [], knots: [], strung: [], beyond: nil), still: false
            )
        }
        _ = page.over(.pictures)
        show(["bob", CallMate.yours], [pane(.whole, 0, 0, 400, 800), pane(.small, 300, 540, 90, 135)])
        XCTAssertEqual(page.depth("bob"), 0)
        let halves = [pane(.filling, 0, 0, 400, 396), pane(.filling, 0, 404, 400, 396)]
        show(["bob", "kim", CallMate.yours], halves + [pane(.small, 300, 540, 90, 135)])
        XCTAssertLessThan(page.depth("bob"), page.depth("kim"))
        XCTAssertGreaterThan(page.depth(CallMate.yours), page.depth("kim"))
        for _ in 0..<90 { _ = page.pictures.move(1 / 60) }
        XCTAssertEqual(page.depth("bob"), page.depth("kim"))
    }

    /// The first one of a group comes into sight over its picture, and that stays until then.
    func testWhoGetsAPlaceComesIntoSightThere() {
        let page = CallPage()
        func show(_ id: String) {
            page.line.line.set(
                sides: 0...400, people: [(id, 100.0), (CallMate.yours, 300)].map { (Line.Tied(id: $0), Line.Seat(at: Spot($1, 600), width: 50)) }
            )
        }
        _ = page.over(.line)
        show("friends")
        page.line.line.settle()
        show("bob")
        let place = CGRect(x: 75, y: 575, width: 50, height: 50)
        XCTAssertEqual(page.pose("bob")!.now.place, place)
        XCTAssertEqual(page.pose("friends")!.now.place, place)
        XCTAssertEqual(["bob", "friends"].map { page.pose($0)!.now.there }, [0, 1])
        for _ in 0..<6 { _ = page.line.move(1 / 60) }
        XCTAssert((0.2...0.8).contains(page.pose("bob")!.now.there))
        XCTAssertEqual(page.pose("friends")!.now.there, 1)
        for _ in 0..<12 { _ = page.line.move(1 / 60) }
        XCTAssertEqual(page.pose("bob")!.now.there, 1)
        XCTAssertNil(page.pose("friends"))
    }

    /// Once they've left there, it doesn't matter where they were when they were shown in another way.
    func testNobodyIsBackWhereTheyWereBefore() {
        for left in [false, true] {
            let page = CallPage()
            _ = page.over(.pictures)
            showPictures(page)
            showLine(page, page.line.line, from: page.over(.line))
            XCTAssert(page.pose("bob")!.seen)
            if left { page.leaves("bob") }
            page.line.line.clear()
            XCTAssertEqual(page.pose("bob")?.now.place, left ? nil : CGRect(x: 0, y: 260, width: 400, height: 260))
            XCTAssertNotEqual(page.pose("bob")?.seen, true)
        }
    }

    /// What they take along isn't to be seen there any more, while the rest still is for a moment.
    func testTheOldWayIsDrawnOnceMore() {
        let page = CallPage()
        _ = page.over(.line)
        page.line.wake()
        let before = page.line.pictures
        _ = page.over(.pictures)
        XCTAssertNotEqual(page.line.pictures, before)
        XCTAssertFalse(page.line.awake, "nothing moves there any more")
    }

    /// The line draws the corners of large pictures, and there is one between those only.
    func testCornersAreDrawnOnlyAmongThePictures() {
        let page = CallPage()
        XCTAssertFalse(page.painted("bob"))
        _ = page.over(.pictures)
        showPictures(page)
        XCTAssertEqual(["bob", CallMate.yours, CallPage.shared, "kim"].map(page.painted), [true, false, true, false])
        showLine(page, page.strip.line, from: page.over(.strip))
        XCTAssertFalse(page.painted("bob"))
        XCTAssertFalse(page.painted(CallPage.shared))
    }

    /// It rings: that pulls at whoever it's about, in whichever way they're shown.
    func testRingingPullsAtThem() {
        let page = CallPage()
        page.pull(at: "bob")
        _ = page.over(.line)
        showLine(page, page.line.line, calm: false)
        page.line.line.settle()
        page.pull(at: "bob")
        XCTAssert(page.line.awake)
        _ = page.line.move(1 / 60)
        XCTAssertGreaterThan(page.pose("bob")!.now.place.midY, 600)
        _ = page.over(.pictures)
        showPictures(page)
        page.pull(at: "bob")
        XCTAssert(page.pictures.awake)
        _ = page.pictures.move(0.06)
        XCTAssertGreaterThan(page.pose("bob")!.now.place.minY, 262)
    }

    /// Only one of them is looked at from close up.
    func testOnlyOneIsLookedAtFromCloseUp() {
        let page = CallPage()
        func twice(_ id: String) {
            page.zoom(id) { $0.twice(at: .zero, picture: CGRect(x: 0, y: 0, width: 400, height: 800), box: CGSize(width: 400, height: 800)) }
        }
        twice("bob")
        let bobs = page.zoom(of: "bob")
        XCTAssertEqual(bobs.scale, Zoom.usual)
        XCTAssertFalse(page.zoom(of: "kim").zoomed)
        let all = CGRect(x: 0, y: 0, width: 400, height: 800)
        page.zoom(.init(id: "bob", picture: all, box: all), still: false)
        XCTAssertEqual(page.zoom(of: "bob"), bobs, "it's still about them")
        twice("kim")
        XCTAssert(page.zoom(of: "kim").zoomed && !page.zoom(of: "bob").zoomed)
        page.zoom(nil, still: false)
        XCTAssertFalse(page.zoom(of: "kim").zoomed)
    }

    /// Somebody comes while somebody else is looked at from close up: that picture gets smaller from where it's seen.
    func testWhoeverIsLookedAtFromCloseUpGoesOnFromThere() {
        for still in [false, true] {
            let page = CallPage()
            _ = page.over(.pictures)
            showPictures(page)
            let place = CGRect(x: 0, y: 260, width: 400, height: 260)
            page.zoom("bob") { $0.to(2, at: Spot(30, 20), picture: CGRect(x: 0, y: 0, width: 400, height: 260), box: CGSize(width: 400, height: 260)) }
            let seen = page.zoom(of: "bob").of(place)
            XCTAssertEqual(seen.width, 800)
            page.zoom(.init(id: "kim", picture: place, box: place), still: still)
            XCTAssertFalse(page.zoom(of: "bob").zoomed)
            XCTAssertEqual(page.pose("bob")!.now.place, still ? place : seen)
            XCTAssertEqual(page.pose("bob")!.home.place, place, "that's where they belong all the same")
        }
    }

    /// Turned, the picture still fills the display from edge to edge, and it goes there from where it was seen.
    func testTurnedItIsStillLookedAtFromCloseUp() {
        for on in [CGSize(width: 800, height: 400), CGSize(width: 400, height: 800)] {
            let before = CGSize(width: on.height, height: on.width)
            func home(_ size: CGSize) -> CGRect { fitting(9 / 16, CGRect(origin: .zero, size: size)) }
            func near(_ size: CGSize) -> CallPage.Near { .init(id: CallPage.shared, picture: home(size), box: CGRect(origin: .zero, size: size)) }
            let page = CallPage()
            page.lies(on: before, turns: false)
            _ = page.over(.full)
            page.screen.belongs(home(before), corner: 0, still: true)
            // Up to a corner.
            page.zoom(CallPage.shared) { $0.to(3, at: .zero, picture: home(before), box: before, pan: Spot(-5000, -5000)) }
            let seen = page.zoom(of: CallPage.shared).of(page.screen.pose.place)
            XCTAssertEqual(seen.maxX, before.width, accuracy: 0.01)
            page.lies(on: on, turns: false)
            page.zoom(near(on), still: false)
            page.screen.belongs(home(on), corner: 0, still: false)
            let zoom = page.zoom(of: CallPage.shared)
            XCTAssertEqual(zoom.scale, 3)
            let way = Spot(on.width - before.width, on.height - before.height) / 2
            let now = zoom.of(page.screen.pose.place)
            XCTAssertEqual(now.minX, seen.minX + way.x, accuracy: 0.01, "nobody sees that")
            XCTAssertEqual(now.minY, seen.minY + way.y, accuracy: 0.01)
            XCTAssertEqual(now.width, seen.width, accuracy: 0.01)
            XCTAssertEqual(now.height, seen.height, accuracy: 0.01)
            let goal = zoom.of(page.screen.home.place)
            XCTAssertLessThanOrEqual(goal.minX, 0.01, "nothing is to be seen beside it")
            XCTAssertGreaterThanOrEqual(goal.maxX, on.width - 0.01)
            // Upright it isn't as high as the display.
            XCTAssertEqual(goal.midY, on.height / 2, accuracy: 0.01)
        }
    }

    // MARK: Where everybody is

    private func person(_ name: String) -> Person {
        Person(userId: "id-\(name)", username: name, verified: false, keyChanged: false, contact: true, blocked: false)
    }

    private func conversation(_ names: String...) -> Conversation {
        Conversation(
            id: "chat", kind: names.count > 1 ? .group : .dm, title: names.count > 1 ? "friends" : names[0], state: .active,
            members: names.map(person), unread: 0, markedUnread: false, lastActivity: 0, lastMessage: nil, lastSender: nil, lastUnsent: false,
            warning: nil, pinned: false, muted: false, mutedUntil: nil, mentioned: false, ongoingCall: nil
        )
    }

    private static let model = AppModel()

    private func everybody(_ call: Call, full: Bool = false, quiet: Bool = false) -> Everybody {
        Everybody(
            call: call, mates: CallMate.all(in: call, Self.model, mine: Hue(4)), screen: call.tiles.first(where: \.screen), full: full,
            around: .init(clear: EdgeInsets(top: 47, leading: 0, bottom: 34, trailing: 0), head: 107, notes: 20, foot: 121), quiet: quiet,
            onTap: { _ in }, onFull: { _ in }, onTurn: {}
        )
    }

    /// What's shared is over the line, with words in between, and nothing of it is under the head or the buttons.
    func testAScreenIsOverEverybodyOnTheLine() {
        let size = CGSize(width: 390, height: 844)
        let now = Everybody.Now(everybody(.pretended("share ---", conversation("bob", "kim"), video: false)), size)
        XCTAssertEqual(now.way, .strip)
        let home = now.home!
        XCTAssertEqual(home.midX, 195, accuracy: 0.01)
        XCTAssertEqual(home.width, 374, accuracy: 0.01, "it has all of the width")
        XCTAssertGreaterThanOrEqual(home.minY, 127)
        XCTAssertEqual(now.seats.count, 3)
        XCTAssertLessThanOrEqual(home.maxY + Everybody.Now.row, now.room.minY + 0.01)
        XCTAssertEqual(now.room.maxY, 844 - 121, accuracy: 0.01)
        for seat in now.seats { XCTAssert(now.room.contains(seat.at.point), "\(seat)") }
        XCTAssertEqual(now.sharer, 0)
        XCTAssertEqual(now.near?.id, CallPage.shared)
    }

    /// Before its first picture nobody knows how much room a screen needs, so everybody stays as they are.
    func testAScreenWithoutAPictureChangesNothing() {
        let size = CGSize(width: 390, height: 844)
        let line = Everybody.Now(everybody(.pretended("soon --", conversation("bob"), video: false)), size)
        XCTAssertEqual(line.way, .line)
        XCTAssertNotNil(line.shared, "it's there already")
        XCTAssertNil(line.screen)
        XCTAssertNil(line.sharer)
        let call = Call.pretended("soon u-", conversation("bob"), video: false)
        let pictures = Everybody.Now(everybody(call), size)
        XCTAssertEqual(pictures.way, .pictures)
        XCTAssertNil(pictures.places?.screen)
        XCTAssertEqual(pictures.near?.id, "id-bob")
        XCTAssertFalse(pictures.choice)
        call.pretend("share u-", [person("bob")])
        let later = Everybody.Now(everybody(call), size)
        XCTAssertNotNil(later.places?.screen)
        XCTAssertEqual(later.sharer, 0)
        XCTAssert(later.choice)
        // Somebody has it on the whole display, and it's another one from now on.
        XCTAssertEqual(Everybody.Now(everybody(.pretended("soon --", conversation("bob"), video: false), full: true), size).way, .full)
    }

    func testByItselfItIsInTheMiddleOfTheDisplay() {
        let now = Everybody.Now(everybody(.pretended("share --", conversation("bob"), video: false), full: true), CGSize(width: 390, height: 844))
        XCTAssertEqual(now.way, .full)
        XCTAssertEqual(now.home!.width, 390, accuracy: 0.01)
        XCTAssertEqual(now.home!.midY, 422, accuracy: 0.01)
        XCTAssert(now.seats.isEmpty && now.places == nil)
    }

    /// Everybody is between the head and the buttons.
    func testTheLineIsBetweenTheHeadAndTheButtons() {
        let now = Everybody.Now(everybody(.pretended("talk --", conversation("bob"), video: false)), CGSize(width: 390, height: 844))
        XCTAssertEqual(now.way, .line)
        XCTAssertEqual(now.room, CGRect(x: 0, y: 127, width: 390, height: 844 - 121 - 127))
        XCTAssertEqual(now.seats.count, 2)
        for seat in now.seats { XCTAssert(now.room.contains(seat.at.point)) }
        XCTAssertNil(now.home)
        XCTAssertNil(now.near)
    }

    /// You see yourself, and whom you're calling in a small picture over it; and then them, with you in the corner.
    func testWhileItRingsYouSeeYourself() {
        let call = Call.pretended("ring u", conversation("bob"), video: true)
        let size = CGSize(width: 390, height: 844)
        let now = Everybody.Now(everybody(call), size)
        XCTAssertEqual(now.way, .pictures)
        XCTAssert(now.waits)
        XCTAssertEqual(now.seen.map(\.id), [CallMate.yours])
        XCTAssertEqual(now.called?.name, "bob")
        XCTAssertEqual(now.calledAt.midX, 195, accuracy: 0.01)
        XCTAssertEqual(now.near?.id, CallMate.yours)
        call.pretend("talk uu", [person("bob")])
        let later = Everybody.Now(everybody(call), size)
        XCTAssertFalse(later.waits)
        XCTAssertNil(later.called)
        XCTAssertEqual(later.seen.map(\.name), ["bob", "You"])
        XCTAssertEqual(later.near?.id, "id-bob")
        XCTAssertFalse(later.choice, "there's only them")
    }

    private func mates(_ call: Call) -> [CallMate] { CallMate.all(in: call, Self.model, mine: Hue(4)) }

    /// You're on the dots then, not they. Once you're in it, everybody is who they were.
    func testWhoeverIsInItIsThereWhileYouJoin() {
        let call = Call.pretended("join ---", conversation("mira", "theo"), video: false)
        let before = mates(call)
        XCTAssertEqual(before.map(\.id), ["id-mira", "id-theo", CallMate.yours])
        XCTAssertEqual(before.map(\.away), [false, false, true])
        XCTAssertEqual(before.map(\.said), [nil, nil, "Joining…"])
        XCTAssertFalse(before.contains { $0.pale || $0.rings })
        call.pretend("talk ---", [person("mira"), person("theo")])
        let now = mates(call)
        XCTAssertEqual(now.map(\.id), before.map(\.id))
        XCTAssertEqual(now.map(\.away), [false, false, false])
        XCTAssertEqual(now.map(\.said), [nil, nil, nil])
    }

    func testWithNobodyThereItsWhomYouWaitFor() {
        let waited = mates(.pretended("ring -", conversation("mira"), video: false))
        XCTAssertEqual(waited.map(\.away), [true, false])
        XCTAssertEqual(waited.map(\.said), ["Ringing…", nil])
        XCTAssert(waited[0].pale && waited[0].rings)
        // Nobody knows who's in that one. That you're still on your way there is said beside you.
        let unknown = mates(.pretended("join --- -mira,-theo", conversation("mira", "theo"), video: false))
        XCTAssertEqual(unknown.map(\.name), ["friends", "You"])
        XCTAssertEqual(unknown.map(\.away), [true, true])
        XCTAssertEqual(unknown.map(\.said), [nil, "Joining…"])
        XCTAssertFalse(unknown[0].pale || unknown[0].rings)
    }

    /// Whoever answers with their camera on sees everybody on the line, themselves as well, until there's another picture.
    func testAVideoCallBeginsOnTheLineToo() {
        let call = Call.pretended("join -u", conversation("bob"), video: true)
        let size = CGSize(width: 390, height: 844)
        let now = Everybody.Now(everybody(call), size)
        XCTAssertEqual(now.way, .line)
        XCTAssertFalse(now.waits)
        XCTAssertNotNil(now.shapes[CallMate.yours], "there's room for yours")
        call.pretend("talk uu", [person("bob")])
        XCTAssertEqual(Everybody.Now(everybody(call), size).way, .pictures)
    }

    // MARK: On the display

    /// Somebody else comes, and there's more than one to look at.
    func testNobodyIsLookedAtFromCloseUpOnceSomebodyComes() async throws {
        let call = Call.pretended("talk u-", conversation("bob"), video: false)
        let window = try window(call, Shown())
        defer { window.isHidden = true }
        try await Task.sleep(for: .seconds(0.3))
        call.page.zoom("id-bob") { $0.to(2, at: .zero, picture: window.bounds, box: window.bounds.size) }
        call.pretend("talk w-", [person("bob")])
        try await Task.sleep(for: .seconds(0.2))
        XCTAssert(call.page.zoom(of: "id-bob").zoomed, "it's still only them")
        call.pretend("talk uu-", [person("bob"), person("kim")])
        try await Task.sleep(for: .seconds(0.2))
        XCTAssertEqual(call.page.pictures.stage.panes.map(\.id), ["id-bob", "id-kim", CallMate.yours])
        XCTAssertFalse(call.page.zoom(of: "id-bob").zoomed)
    }

    /// Looks at each picture on the display.
    private final class Ticks: NSObject {
        let look: () -> Void
        init(_ look: @escaping () -> Void) { self.look = look }
        @objc func tick() { look() }
    }

    @MainActor @Observable
    fileprivate final class Shown {
        var full = false
    }

    private struct Page: View {
        let shown: Shown
        let everybody: (Bool) -> Everybody
        var body: some View { everybody(shown.full) }
    }

    private func window(_ call: Call, _ shown: Shown, still: Bool = false) throws -> UIWindow {
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.first as? UIWindowScene)
        let window = UIWindow(windowScene: scene)
        window.rootViewController = UIHostingController(
            rootView: Page(shown: shown) { self.everybody(call, full: $0) }.ignoresSafeArea().environment(Self.model).environment(\.still, still)
        )
        window.makeKeyAndVisible()
        return window
    }

    /// Where every video is seen just now.
    private func videos(_ window: UIWindow) -> [ObjectIdentifier: CGRect] {
        var places: [ObjectIdentifier: CGRect] = [:]
        func look(_ view: UIView) {
            if view is VideoView, let layer = view.layer.presentation(), let display = window.layer.presentation() {
                places[ObjectIdentifier(view)] = layer.convert(layer.bounds, to: display)
            }
            view.subviews.forEach(look)
        }
        look(window)
        return places
    }

    /// Whichever way they're shown, it's the same view all along, and it's never far from where it was in the last picture:
    /// a new one of LiveKit's views has nothing to show at first.
    func testNobodyJumpsOnTheDisplay() async throws {
        let call = Call.pretended("Share --", conversation("bob"), video: false)
        let shown = Shown()
        let window = try window(call, shown)
        defer { window.isHidden = true }

        var films: [ObjectIdentifier: [CGRect]] = [:]
        var (looked, still) = (Date.now, 0.0)
        let ticks = Ticks {
            (still, looked) = (max(still, Date.now.timeIntervalSince(looked)), .now)
            for (view, place) in self.videos(window) { films[view, default: []].append(place) }
        }
        let link = CADisplayLink(target: ticks, selector: #selector(Ticks.tick))
        link.add(to: .main, forMode: .common)
        defer { link.invalidate() }

        /// Where it went. A busy Mac stands still now and then, above all when something's drawn for the first time, and for
        /// longer than all of this takes: then it's looked at once more.
        func assertGlides(_ what: String, line: UInt = #line, _ change: () -> Void, back: () -> Void) async throws {
            for last in [false, false, false, false, true] {
                (films, looked, still) = ([:], .now, 0)
                change()
                try await Task.sleep(for: .seconds(1))
                if last || still < 0.15 { break }
                back()
                try await Task.sleep(for: .seconds(1))
            }
            XCTAssertEqual(films.count, 1, "the shared screen has one view", line: line)
            let places = films.values.first ?? []
            guard let first = places.first, let last = places.last else { return XCTFail("nothing's there", line: line) }
            func far(_ a: CGRect, _ b: CGRect) -> Double { max(abs(a.midX - b.midX), abs(a.midY - b.midY), abs(a.width - b.width)) }
            XCTAssertGreaterThan(far(first, last), 15, "\(what): it's elsewhere now, \(first) \(last)", line: line)
            let most = zip(places, places.dropFirst()).map(far).max() ?? 0
            XCTAssertLessThan(most, far(first, last) * 0.45, "\(what): \(places.map { Int($0.midY) })", line: line)
        }
        let view = { films.keys.first }
        try await Task.sleep(for: .seconds(0.6))
        let first = view()
        XCTAssertNotNil(first)
        try await assertGlides("onto the whole display") { shown.full = true } back: { shown.full = false }
        XCTAssertEqual(view(), first)
        try await assertGlides("over the line again") { shown.full = false } back: { shown.full = true }
        try await assertGlides("among the pictures") {
            call.pretend("Share u-", [person("bob")])
        } back: {
            call.pretend("Share --", [person("bob")])
        }
        XCTAssertEqual(view(), first)
        try await assertGlides("from there onto the whole display") { shown.full = true } back: { shown.full = false }
        try await assertGlides("and back") { shown.full = false } back: { shown.full = true }
        XCTAssertEqual(view(), first)
    }

    /// How much there is to see of each video just now.
    private func clear(_ window: UIWindow) -> [Double] { clear(of: window).map(\.1) }

    private func clear(of window: UIWindow) -> [(ObjectIdentifier, Double)] {
        func look(_ view: UIView, _ alpha: Double) -> [(ObjectIdentifier, Double)] {
            let alpha = alpha * Double(view.layer.presentation()?.opacity ?? view.layer.opacity)
            return view is VideoView ? [(ObjectIdentifier(view), alpha)] : view.subviews.flatMap { look($0, alpha) }
        }
        return look(window, 1)
    }

    /// Both, of each of them.
    private func films(_ window: UIWindow) -> [ObjectIdentifier: (place: CGRect, clear: Double)] {
        let places = videos(window)
        return Dictionary(uniqueKeysWithValues: clear(of: window).compactMap { view, clear in places[view].map { (view, ($0, clear)) } })
    }

    /// When a camera goes off, there's less and less to see of what it saw last, in the view that showed it.
    func testWhatACameraSawLastFadesAway() async throws {
        let call = Call.pretended("talk U-", conversation("bob"), video: false)
        let window = try window(call, Shown())
        defer { window.isHidden = true }
        var seen: [(views: Set<ObjectIdentifier>, clear: [Double])] = []
        let ticks = Ticks { seen.append((Set(self.videos(window).keys), self.clear(window))) }
        let link = CADisplayLink(target: ticks, selector: #selector(Ticks.tick))
        link.add(to: .main, forMode: .common)
        defer { link.invalidate() }

        // A busy Mac stands still now and then, for longer than that takes.
        var parts = 0
        for _ in 0..<5 where parts < 4 {
            try await Task.sleep(for: .seconds(0.5))
            XCTAssertEqual(clear(window), [1])
            let view = Set(videos(window).keys)
            seen = []
            call.pretend("talk --", [person("bob")])
            try await Task.sleep(for: .seconds(0.7))
            XCTAssertEqual(clear(window), [], "it's gone")
            XCTAssert(seen.allSatisfy { $0.views.isSubset(of: view) })
            let all = seen.flatMap(\.clear)
            XCTAssertEqual(all, all.sorted(by: >))
            parts = Set(all.filter { $0 > 0.02 && $0 < 0.98 }).count
            call.pretend("talk U-", [person("bob")])
        }
        XCTAssertGreaterThan(parts, 3)

        // On again at once, it's the camera that's seen.
        try await Task.sleep(for: .seconds(0.5))
        call.pretend("talk --", [person("bob")])
        try await Task.sleep(for: .seconds(0.05))
        call.pretend("talk U-", [person("bob")])
        try await Task.sleep(for: .seconds(0.5))
        XCTAssertEqual(clear(window), [1])
        XCTAssert(call.page.lasts.isEmpty)
    }

    func testWithMovementSwitchedOffItIsGoneAtOnce() async throws {
        let call = Call.pretended("talk U-", conversation("bob"), video: false)
        let window = try window(call, Shown(), still: true)
        defer { window.isHidden = true }
        try await Task.sleep(for: .seconds(0.5))
        XCTAssertEqual(clear(window), [1])
        call.pretend("talk --", [person("bob")])
        try await Task.sleep(for: .seconds(0.1))
        XCTAssertEqual(clear(window), [])
    }

    /// Whoever leaves fades where they are, and so does a shared screen, among the pictures and over the line.
    func testWhoLeavesFadesOnTheDisplay() async throws {
        let (bob, both) = ([person("bob")], [person("bob"), person("kim")])
        for (with, without, there) in [("talk UU-", "talk U-", bob), ("Share U--", "talk U--", both), ("Share ---", "talk ---", both)] {
            let call = Call.pretended(with, conversation("bob", "kim"), video: false)
            let window = try window(call, Shown())
            defer { window.isHidden = true }
            // A busy Mac stands still now and then, for longer than that takes.
            var parts = 0
            for _ in 0..<5 where parts < 3 {
                try await Task.sleep(for: .seconds(0.7))
                let before = videos(window)
                XCTAssertEqual(clear(window), before.map { _ in 1 }, with)
                var seen: [[ObjectIdentifier: (place: CGRect, clear: Double)]] = []
                let ticks = Ticks { seen.append(self.films(window)) }
                let link = CADisplayLink(target: ticks, selector: #selector(Ticks.tick))
                link.add(to: .main, forMode: .common)
                call.pretend(without, there)
                // So long nothing else is kept of them either.
                try await Task.sleep(for: .seconds(1.8))
                link.invalidate()
                let after = videos(window)
                let gone = Set(before.keys).subtracting(after.keys)
                XCTAssertEqual(gone.count, 1, with)
                XCTAssert(Set(after.keys).isSubset(of: before.keys), "\(with): the others keep their view")
                let fades = seen.compactMap { all in gone.first.flatMap { all[$0] } }
                XCTAssertEqual(fades.map(\.clear), fades.map(\.clear).sorted(by: >), with)
                for (place, clear) in fades where clear > 0 {
                    let was = before[gone.first!]!
                    XCTAssertLessThan(max(abs(place.midX - was.midX), abs(place.midY - was.midY)), 4, "\(with): \(place) and not \(was)")
                }
                parts = Set(fades.map(\.clear).filter { $0 > 0.02 && $0 < 0.98 }).count
                call.pretend(with, both)
            }
            XCTAssertGreaterThan(parts, 2, with)
        }
    }

    /// Nobody knows any more where they were when everybody was shown in another way.
    func testWhoHasLeftComesBackAnew() async throws {
        let call = Call.pretended("talk ---", conversation("bob", "kim"), video: false)
        let window = try window(call, Shown())
        defer { window.isHidden = true }
        try await Task.sleep(for: .seconds(0.5))
        XCTAssertEqual(call.page.way, .line)
        call.pretend("talk UU-", [person("bob"), person("kim")])
        try await Task.sleep(for: .seconds(0.7))
        XCTAssertEqual(call.page.way, .pictures)
        call.pretend("talk U-", [person("bob")])
        try await Task.sleep(for: .seconds(1.8))
        XCTAssertNil(call.page.pose("id-kim"))
        XCTAssertNotNil(call.page.pose("id-bob"))
    }

    /// Somebody answers, and gets the display while you get small: neither hides the other, whoever is larger just then.
    func testWhoAnswersIsntHiddenByYou() async throws {
        let call = Call.pretended("ring U", conversation("bob"), video: true)
        let window = try window(call, Shown())
        defer { window.isHidden = true }
        var seen: [[(large: Double, clear: Double)]] = []
        let ticks = Ticks {
            let films = self.films(window)
            seen.append(self.clear(of: window).compactMap { view, clear in films[view].map { (Double($0.place.width * $0.place.height), clear) } })
        }
        let link = CADisplayLink(target: ticks, selector: #selector(Ticks.tick))
        link.add(to: .main, forMode: .common)
        defer { link.invalidate() }
        // A busy Mac stands still now and then, for longer than that takes.
        var both = 0
        for _ in 0..<5 where both < 4 {
            try await Task.sleep(for: .seconds(0.7))
            XCTAssertEqual(videos(window).count, 1)
            seen = []
            call.pretend("talk UU", [person("bob")])
            try await Task.sleep(for: .seconds(1))
            // The last one is in front. While they're nearly as large they change places.
            let overlap = seen.filter { $0.count == 2 && max($0[0].large, $0[1].large) > 1.3 * min($0[0].large, $0[1].large) }
            for films in overlap { XCTAssertLessThan(films[1].large, films[0].large) }
            let size = window.bounds.width * window.bounds.height
            both = overlap.filter { $0[0].large < 0.9 * size }.count
            call.pretend("ring U", [person("bob")])
        }
        XCTAssertGreaterThan(both, 3)
    }

    /// Its view is there before there's room for it, or the first picture would be missed: there may be no other for a second.
    func testAScreenComesWithItsFirstPicture() async throws {
        for (soon, now, way) in [("Soon --", "Share --", CallWay.line), ("Soon U-", "Share U-", .pictures)] {
            let call = Call.pretended(soon, conversation("bob"), video: false)
            let window = try window(call, Shown())
            defer { window.isHidden = true }
            try await Task.sleep(for: .seconds(0.7))
            XCTAssertEqual(call.page.way, way)
            let views = Set(videos(window).keys)
            XCTAssertEqual(clear(window).sorted(), way == .line ? [0] : [0, 1], soon)
            call.pretend(now, [person("bob")])
            try await Task.sleep(for: .seconds(0.7))
            XCTAssertEqual(Set(videos(window).keys), views, soon)
            XCTAssertEqual(clear(window), views.map { _ in 1 }, soon)
        }
        // Until that comes it would be black.
        let call = Call.pretended("Dark --", conversation("bob"), video: false)
        let window = try window(call, Shown())
        defer { window.isHidden = true }
        try await Task.sleep(for: .seconds(0.7))
        XCTAssertEqual(call.page.way, .strip)
        XCTAssertEqual(clear(window), [0])
    }

    // MARK: For a screen reader

    /// What one finds there, from one to the next.
    private func found(_ thing: NSObject) -> [String] {
        if thing.accessibilityElementsHidden || (thing as? UIView).map({ $0.isHidden || $0.alpha < 0.01 }) == true { return [] }
        if thing.isAccessibilityElement { return [thing.accessibilityLabel ?? "?"] }
        let count = thing.accessibilityElementCount()
        let inside = thing.accessibilityElements ?? (count == NSNotFound ? [] : (0..<count).compactMap { thing.accessibilityElement(at: $0) })
        return (inside.isEmpty ? (thing as? UIView)?.subviews ?? [] : inside).compactMap { $0 as? NSObject }.flatMap(found)
    }

    /// Everybody is read out once, and only if there's something to see of them.
    func testWhatAScreenReaderFinds() async throws {
        // An app has nothing to tell until somebody wants to know.
        let library = dlopen("/usr/lib/libAccessibility.dylib", RTLD_NOW)
        let asked = unsafeBitCast(try XCTUnwrap(dlsym(library, "_AXSAutomationEnabled")), to: (@convention(c) () -> Int32).self)
        let ask = unsafeBitCast(try XCTUnwrap(dlsym(library, "_AXSSetAutomationEnabled")), to: (@convention(c) (Int32) -> Void).self)
        let before = asked()
        ask(1)
        defer { ask(before) }
        let call = Call.pretended("Share ---", conversation("bob", "kim"), video: false)
        let shown = Shown()
        let window = try window(call, shown)
        defer { window.isHidden = true }
        func assertFinds(_ names: [String], line: UInt = #line) async throws {
            try await Task.sleep(for: .seconds(0.6))
            // What belongs beside a screen comes once that's there, and a busy Mac takes its time.
            for _ in 0..<50 where found(window).sorted() != names.sorted() { try await Task.sleep(for: .seconds(0.1)) }
            XCTAssertEqual(found(window).sorted(), names.sorted(), line: line)
        }
        let beside = ["Full Screen", "Stream Volume for bob"]
        try await assertFinds(["bob", "kim", "You", "bob's screen", "bob is sharing"] + beside)
        shown.full = true
        try await assertFinds(["bob's screen"])
        shown.full = false
        try await assertFinds(["bob", "kim", "You", "bob's screen", "bob is sharing"] + beside)
        call.pretend("Share u--", [person("bob"), person("kim")])
        try await assertFinds(["bob", "kim", "You", "bob's screen"] + beside)
        call.pretend("talk uu-", [person("bob"), person("kim")])
        try await assertFinds(["bob", "kim", "You"])
    }

    // MARK: Turned

    /// When the display is turned, the system moves the videos by itself as well, and everything is laid out from another
    /// corner at once. But they only go where the page lets them, and don't jump.
    func testNobodyJumpsWhenTheDisplayTurns() async throws {
        try XCTSkipIf(UIDevice.current.userInterfaceIdiom == .pad, "an app can't turn an iPad's windows")
        let call = Call.pretended("Share --", conversation("bob"), video: false)
        let shown = Shown()
        let window = try window(call, shown)
        defer { window.isHidden = true }
        let (page, upright) = (call.page, window.frame.size)
        var (pictures, far, edge, offs, last) = (0, 0.0, Spot.zero, [Spot](), [CGRect]())
        func look() {
            let off = page.display.off(page.display.size)
            let place = page.screen.pose.place.offsetBy(dx: off.x, dy: off.y)
            // It may have been told where to go next, but isn't there yet.
            let told = [place] + last.suffix(1)
            guard let seen = self.videos(window).values.first else { return }
            func past(_ what: KeyPath<CGRect, CGFloat>) -> Double {
                let places = told.map { $0[keyPath: what] }
                return max(places.min()! - seen[keyPath: what], seen[keyPath: what] - places.max()!)
            }
            far = max(far, past(\.midX), past(\.midY), past(\.width))
            last = [place]
            edge = pointwiseMax(edge, page.display.edge)
            pictures += 1
            offs.append(Spot(page.screen.pose.place.midX - page.display.size.width / 2, page.screen.pose.place.midY - page.display.size.height / 2))
        }
        let ticks = Ticks(look)
        let link = CADisplayLink(target: ticks, selector: #selector(Ticks.tick))
        link.add(to: .main, forMode: .common)
        defer { link.invalidate() }
        try await Task.sleep(for: .seconds(0.6))
        let scene = try XCTUnwrap(window.windowScene)
        for (full, on) in [(false, UIInterfaceOrientationMask.landscapeRight), (false, .portrait), (true, .landscapeRight), (false, .portrait)] {
            let size = on == .portrait ? upright : CGSize(width: upright.height, height: upright.width)
            (pictures, far, edge, offs) = (0, 0, .zero, [])
            shown.full = full
            scene.requestGeometryUpdate(.iOS(interfaceOrientations: on)) { XCTFail("\($0)") }
            var turned = false
            for _ in 0..<300 where page.display.size != size || page.display.seen != size {
                turned = turned || page.display.size == size
                try await Task.sleep(for: .milliseconds(10))
            }
            XCTAssert(turned, "it gets there little by little")
            try await Task.sleep(for: .seconds(0.5))
            XCTAssertEqual(page.display.seen, size)
            XCTAssertGreaterThan(pictures, 10)
            XCTAssertLessThan(far, 4, "only as far as it's told")
            // The line is drawn up to where the display still goes meanwhile, not only on the page.
            let more = Spot(upright.width - upright.height, upright.height - upright.width) / 2
            XCTAssertLessThan((edge - pointwiseMax(on == .portrait ? -more : more, .zero)).long, 5, "it may have begun")
            XCTAssertEqual(page.display.edge, .zero)
            // From one picture to the next, seen from the middle.
            let most = zip(offs, offs.dropFirst()).map { ($1 - $0).long }.max() ?? 0
            XCTAssertLessThan(most, 60, "\(offs)")
        }
    }
}
