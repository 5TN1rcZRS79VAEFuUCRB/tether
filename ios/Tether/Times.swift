import SwiftUI

/// Which day it is. Whatever names a day asks this, so that it's written anew
/// once there's another: in an app left open over midnight, yesterday's
/// messages went on looking like today's.
@MainActor @Observable
final class Today {
    static let shared = Today()

    /// When it began.
    private(set) var began = Calendar.current.startOfDay(for: .now)

    private init() {
        // At midnight, when the clock is set, and in another time zone.
        NotificationCenter.default.addObserver(
            forName: UIApplication.significantTimeChangeNotification, object: nil, queue: .main
        ) { _ in MainActor.assumeIsolated { Today.shared.look(at: .now) } }
    }

    func look(at now: Date) {
        let began = Calendar.current.startOfDay(for: now)
        if began != self.began { self.began = began }
    }

    /// How many midnights ago that was; less than none for what's still to come.
    func since(_ date: Date) -> Int {
        // Rounded: a day on which clocks are changed is an hour shorter or longer.
        Int((began.timeIntervalSince(Calendar.current.startOfDay(for: date)) / 86_400).rounded())
    }

    func sameYear(_ date: Date) -> Bool { Calendar.current.isDate(date, equalTo: began, toGranularity: .year) }
}

@MainActor
extension Date {
    /// "3:45 PM", or "15:45".
    var clock: String { formatted(date: .omitted, time: .shortened) }

    /// For the list of chats, as short as it can be: the time, Yesterday, Mon, Dec 3 or the date.
    var brief: String {
        switch Today.shared.since(self) {
        case ...0: clock
        case 1: "Yesterday"
        case ..<7: formatted(.dateTime.weekday(.abbreviated))
        case _ where Today.shared.sameYear(self): formatted(.dateTime.month(.abbreviated).day())
        default: formatted(date: .numeric, time: .omitted)
        }
    }

    /// For the line between days in a chat.
    var dayName: String {
        let day = Date.FormatStyle.dateTime.weekday(.wide).month(.wide).day()
        return switch Today.shared.since(self) {
        case ...0: "Today"
        case 1: "Yesterday"
        default: formatted(Today.shared.sameYear(self) ? day : day.year())
        }
    }

    /// For the list of devices.
    var lastUsed: String {
        switch Today.shared.since(self) {
        case ...0: "Last used today"
        case 1: "Last used yesterday"
        default: "Last used \(brief)"
        }
    }

    /// The day and the time, short: "Today, 12:07 PM", "Dec 3 at 12:07 PM".
    var moment: String {
        if Today.shared.since(self) < 2 { return "\(dayName), \(clock)" }
        let day = Date.FormatStyle.dateTime.month(.abbreviated).day().hour().minute()
        return formatted(Today.shared.sameYear(self) ? day : day.year())
    }

    /// When something will be over: "9:30 PM", "tomorrow, 9:30 PM", "Mon, 9:30 PM", "Jan 3, 9:30 PM".
    var ahead: String {
        switch -Today.shared.since(self) {
        case ...0: clock
        case 1: "tomorrow, \(clock)"
        case ..<7: "\(formatted(.dateTime.weekday(.abbreviated))), \(clock)"
        default: "\(formatted(.dateTime.month(.abbreviated).day())), \(clock)"
        }
    }

    /// "December", or "December 2025".
    var monthName: String {
        formatted(Today.shared.sameYear(self) ? .dateTime.month(.wide) : .dateTime.month(.wide).year())
    }
}

/// How long something has been going on by now, to the minute.
struct Lasting {
    private let hours, minutes: Int

    init(_ seconds: TimeInterval) {
        // A clock that ticks once a minute may be a little early.
        let all = max(0, Int((seconds + 0.5) / 60))
        (hours, minutes) = (all / 60, all % 60)
    }

    /// For the list of chats: "now", "4 min", "1 h 5 min".
    var brief: String {
        let parts = [hours > 0 ? "\(hours) h" : nil, minutes > 0 ? "\(minutes) min" : nil].compactMap { $0 }
        return parts.isEmpty ? "now" : parts.joined(separator: " ")
    }

    /// For VoiceOver: "just now", "for 4 minutes", "for 1 hour 5 minutes".
    var said: String {
        func count(_ number: Int, _ what: String) -> String? { number == 0 ? nil : number == 1 ? "1 \(what)" : "\(number) \(what)s" }
        let parts = [count(hours, "hour"), count(minutes, "minute")].compactMap { $0 }
        return parts.isEmpty ? "just now" : "for " + parts.joined(separator: " ")
    }
}
