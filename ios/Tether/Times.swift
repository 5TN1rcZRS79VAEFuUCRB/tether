import Foundation
import SwiftUI

extension Date {
    /// For the list of chats, as short as it can be: the time, Yesterday, Mon, Dec 3 or the date.
    var brief: String {
        let calendar = Calendar.current
        if calendar.isDateInToday(self) || self > .now { return formatted(date: .omitted, time: .shortened) }
        if calendar.isDateInYesterday(self) { return "Yesterday" }
        let days = calendar.dateComponents([.day], from: calendar.startOfDay(for: self), to: calendar.startOfDay(for: .now)).day ?? 0
        if days < 7 { return formatted(.dateTime.weekday(.abbreviated)) }
        if calendar.isDate(self, equalTo: .now, toGranularity: .year) { return formatted(.dateTime.month(.abbreviated).day()) }
        return formatted(date: .numeric, time: .omitted)
    }

    /// For the line between days in a chat.
    var dayName: String {
        let calendar = Calendar.current
        if calendar.isDateInToday(self) || self > .now { return "Today" }
        if calendar.isDateInYesterday(self) { return "Yesterday" }
        let day = Date.FormatStyle.dateTime.weekday(.wide).month(.wide).day()
        return formatted(calendar.isDate(self, equalTo: .now, toGranularity: .year) ? day : day.year())
    }

    /// For the list of devices.
    var lastUsed: String {
        let calendar = Calendar.current
        if calendar.isDateInToday(self) || self > .now { return "Last used today" }
        return calendar.isDateInYesterday(self) ? "Last used yesterday" : "Last used \(brief)"
    }

    /// The day and the time, short: "Today, 12:07 PM", "Dec 3 at 12:07 PM".
    var moment: String {
        let calendar = Calendar.current
        if calendar.isDateInToday(self) || calendar.isDateInYesterday(self) {
            return "\(dayName), \(formatted(date: .omitted, time: .shortened))"
        }
        let day = Date.FormatStyle.dateTime.month(.abbreviated).day().hour().minute()
        return formatted(calendar.isDate(self, equalTo: .now, toGranularity: .year) ? day : day.year())
    }

    /// "December", or "December 2025".
    var monthName: String {
        let thisYear = Calendar.current.isDate(self, equalTo: .now, toGranularity: .year)
        return thisYear ? formatted(.dateTime.month(.wide)) : formatted(.dateTime.month(.wide).year())
    }
}

/// The day over its first message, and the line over what's new.
struct ChatDivider: View {
    let day: String?
    let new: Bool

    var body: some View {
        HStack(spacing: 12) {
            line
            Text([day, new ? "New" : nil].compactMap { $0 }.joined(separator: " · "))
                .font(.caption.weight(.medium))
                .fixedSize()
            line
        }
        .foregroundStyle(new ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
        .padding(.horizontal, 16)
        .padding(.top, 16)
        .padding(.bottom, 4)
        .accessibilityElement(children: .combine)
    }

    private var line: some View {
        Rectangle().frame(height: 1).opacity(new ? 0.6 : 0.25)
    }
}
