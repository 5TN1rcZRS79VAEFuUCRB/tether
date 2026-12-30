import SwiftUI
import XCTest

@testable import Tether

/// What days are called, and that it's noticed when there's another.
@MainActor
final class TimesTests: XCTestCase {
    override func tearDown() async throws { Today.shared.look(at: .now) }

    func testDaysAreCountedByMidnights() {
        Today.shared.look(at: day(27, 9))
        XCTAssertEqual(Today.shared.since(day(27, 0, 1)), 0)
        XCTAssertEqual(Today.shared.since(day(27, 23, 59)), 0)
        XCTAssertEqual(Today.shared.since(day(26, 23, 59)), 1)
        XCTAssertEqual(Today.shared.since(day(26, 0, 1)), 1)
        XCTAssertEqual(Today.shared.since(day(20, 23)), 7)
        XCTAssertEqual(Today.shared.since(day(28, 0, 1)), -1)
    }

    /// In Cuba they're changed at midnight, on Lord Howe Island by half an hour.
    func testClocksAreChanged() {
        defer { NSTimeZone.default = NSTimeZone.system }
        for zone in ["America/Havana", "America/Chicago", "Australia/Lord_Howe"] {
            NSTimeZone.default = TimeZone(identifier: zone)!
            for start in [day(1, 0), day(1, 23)] {
                for ahead in 0..<370 {
                    Today.shared.look(at: Calendar.current.date(byAdding: .day, value: ahead, to: day(1, 9))!)
                    XCTAssertEqual(Today.shared.since(start), ahead, zone)
                }
            }
        }
    }

    func testWhatDaysAreCalled() {
        Today.shared.look(at: day(27, 9))
        let (morning, yesterday, tuesday, sunday) = (day(27, 8), day(26, 22), day(22, 8), day(20, 8))
        XCTAssertEqual(morning.brief, morning.formatted(date: .omitted, time: .shortened))
        XCTAssertEqual(yesterday.brief, "Yesterday")
        XCTAssertEqual(tuesday.brief, tuesday.formatted(.dateTime.weekday(.abbreviated)))
        XCTAssertEqual(sunday.brief, sunday.formatted(.dateTime.month(.abbreviated).day()))
        XCTAssertEqual([morning, yesterday].map(\.dayName), ["Today", "Yesterday"])
        XCTAssertEqual(sunday.dayName, sunday.formatted(.dateTime.weekday(.wide).month(.wide).day()))
        XCTAssertEqual([morning, yesterday].map(\.lastUsed), ["Last used today", "Last used yesterday"])
        XCTAssertEqual(tuesday.lastUsed, "Last used \(tuesday.brief)")
        XCTAssertEqual(yesterday.moment, "Yesterday, \(yesterday.clock)")
        // A year on.
        let after = Calendar.current.date(byAdding: .year, value: 1, to: day(27, 9))!
        Today.shared.look(at: after)
        XCTAssertEqual(sunday.brief, sunday.formatted(date: .numeric, time: .omitted))
        XCTAssertEqual(sunday.dayName, sunday.formatted(.dateTime.weekday(.wide).month(.wide).day().year()))
        XCTAssertEqual(sunday.monthName, sunday.formatted(.dateTime.month(.wide).year()))
    }

    func testWhatsStillToCome() {
        Today.shared.look(at: day(20, 9))
        XCTAssertEqual(day(20, 21).ahead, day(20, 21).clock)
        XCTAssertEqual(day(21, 9).ahead, "tomorrow, \(day(21, 9).clock)")
        XCTAssertEqual(day(24, 9).ahead, "\(day(24, 9).formatted(.dateTime.weekday(.abbreviated))), \(day(24, 9).clock)")
        // A week on it's the same day of the week again.
        XCTAssertEqual(day(27, 9).ahead, "\(day(27, 9).formatted(.dateTime.month(.abbreviated).day())), \(day(27, 9).clock)")
    }

    func testHowLongACallHasLasted() {
        let (minute, hour) = (60.0, 3600.0)
        let lasted: [(seconds: Double, brief: String, said: String)] = [
            (0, "now", "just now"), (59, "now", "just now"), (minute, "1 min", "for 1 minute"), (4.5 * minute, "4 min", "for 4 minutes"),
            (59 * minute, "59 min", "for 59 minutes"), (hour, "1 h", "for 1 hour"), (hour + minute, "1 h 1 min", "for 1 hour 1 minute"),
            (25.5 * hour, "25 h 30 min", "for 25 hours 30 minutes"),
            // Whoever started it may have a clock that's ahead of this one.
            (-20, "now", "just now"),
            // What ticks once a minute may do so a moment early.
            (4 * minute - 0.01, "4 min", "for 4 minutes"),
        ]
        for one in lasted {
            XCTAssertEqual(Lasting(one.seconds).brief, one.brief, "\(one.seconds) s")
            XCTAssertEqual(Lasting(one.seconds).said, one.said, "\(one.seconds) s")
        }
    }

    /// Whatever shows a name of a day is drawn anew once there's another.
    func testAnotherDayIsNoticed() {
        let then = day(26, 22)
        let names: [(String, () -> String)] = [
            ("brief", { then.brief }), ("dayName", { then.dayName }), ("lastUsed", { then.lastUsed }), ("moment", { then.moment }),
            ("ahead", { then.ahead }),
        ]
        for (name, says) in names {
            Today.shared.look(at: day(26, 23, 59))
            let told = expectation(description: name)
            let before = withObservationTracking(says) { told.fulfill() }
            Today.shared.look(at: day(27, 0, 0))
            wait(for: [told], timeout: 1)
            if name != "ahead" { XCTAssertNotEqual(says(), before, name) }
        }
    }

    /// iOS says so at midnight, and once an app that slept through it is awake.
    func testAsksAgainWhenTold() {
        let today = Today.shared.began
        Today.shared.look(at: day(1, 9))
        XCTAssertNotEqual(Today.shared.began, today)
        let told = expectation(description: "another day")
        withObservationTracking { _ = Today.shared.began } onChange: { told.fulfill() }
        NotificationCenter.default.post(name: UIApplication.significantTimeChangeNotification, object: nil)
        wait(for: [told], timeout: 1)
        XCTAssertEqual(Today.shared.began, Calendar.current.startOfDay(for: .now))
    }

    /// In December 2026.
    private func day(_ day: Int, _ hour: Int, _ minute: Int = 0) -> Date {
        Calendar.current.date(from: DateComponents(year: 2026, month: 12, day: day, hour: hour, minute: minute))!
    }
}
