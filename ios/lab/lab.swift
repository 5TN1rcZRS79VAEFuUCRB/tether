import os
import SwiftUI
import UIKit

// EXPERIMENT (branch list-try, never to be merged): does the chat's list freeze, and which way of scrolling doesn't?
// The scrolling itself is the app's own, cut out of Chat.swift by make.py into pieces.swift.

/// What's tried:
/// A: as the app has it. M: the chat's end below the list, as it was before. B: without gliding.
/// C: as A, and a thread of its own makes the list anew when the app hangs. D: a plain stack. E: upside down.
/// G: UIKit's scroll view glides by itself.
enum Try {
    static let environment = ProcessInfo.processInfo.environment
    static let way = environment["WAY"] ?? "A"
    static let seconds = Double(environment["SECONDS"] ?? "60") ?? 60
    static let room = way != "D"
    nonisolated(unsafe) static var poke: (() -> Void)?
    static let counts = OSAllocatedUnfairLock(initialState: [String: Int]())
    static let doing = OSAllocatedUnfairLock(initialState: "starts")
    static let began = Date()

    static func count(_ what: String) { counts.withLock { $0[what, default: 0] += 1 } }
    static func does(_ what: String) { doing.withLock { $0 = what } }

    static func say(_ text: String) {
        print(String(format: "%@ %6.1f ", way, Date().timeIntervalSince(began)) + text)
        fflush(stdout)
    }

    @MainActor
    static func toEnd(_ animated: Bool, _ go: () -> Void) {
        count(animated ? "glides" : "jumps")
        if way == "G", animated {
            // Once what's new has its place.
            DispatchQueue.main.async {
                guard let view = scroll else { return go() }
                let end = view.contentSize.height + view.adjustedContentInset.bottom - view.bounds.height
                view.setContentOffset(CGPoint(x: 0, y: max(end, -view.adjustedContentInset.top)), animated: true)
            }
            return
        }
        withAnimation(animated && way != "B" ? .snappy(duration: 0.25) : nil, go)
    }

    /// UIKit's view under the list.
    @MainActor static weak var scroll: UIScrollView?

    /// Notices when the app's own thread no longer gets round to anything.
    static func watch() {
        let beats = OSAllocatedUnfairLock(initialState: 0)
        let timer = DispatchSource.makeTimerSource(queue: .main)
        timer.schedule(deadline: .now(), repeating: .milliseconds(100))
        timer.setEventHandler { beats.withLock { $0 += 1 } }
        timer.resume()
        let thread = Thread {
            _ = timer
            var before = -1, since = Date(), poked = 0, before2: [String: Int] = [:]
            while true {
                Thread.sleep(forTimeInterval: 0.25)
                let now = beats.withLock { $0 }
                if now != before {
                    if poked > 0 { say("FREE again after \(poked) pokes and \(String(format: "%.1f", Date().timeIntervalSince(since))) s") }
                    (before, since, poked) = (now, Date(), 0)
                    before2 = counts.withLock { $0 }
                    continue
                }
                let stuck = Date().timeIntervalSince(since)
                if way == "C", stuck > 1.5 + Double(poked), poked < 3 {
                    poked += 1
                    say("poke \(poked) while it \(doing.withLock { $0 })")
                    poke?()
                    say("poked")
                }
                if stuck > (way == "C" ? 8 : 5) {
                    let now = counts.withLock { $0 }
                    let since = now.map { "\($0.key) \($0.value - (before2[$0.key] ?? 0))" }.sorted().joined(separator: ", ")
                    say("FROZEN while it \(doing.withLock { $0 }); since then: \(since)")
                    // Long enough for a look at what it's doing.
                    Thread.sleep(forTimeInterval: environment["LOOK"] == nil ? 0.2 : 12)
                    exit(7)
                }
            }
        }
        thread.qualityOfService = .userInitiated
        thread.start()
    }
}

struct Message: Identifiable, Equatable {
    enum Kind: Equatable { case text(String), picture(CGFloat, CGFloat), call, notice }
    let id: String
    var outgoing = false
    var kind: Kind
    var heading = false
    var day: String?
    var reactions = 0
    var seen = false
}

/// As the tests' friend sends them: pictures of all shapes between short and long texts.
@MainActor
func made(_ count: Int) -> [Message] {
    let shapes: [(CGFloat, CGFloat)] = [(300, 900), (900, 300), (600, 600), (80, 700), (1000, 420)]
    var out: [Message] = []
    while out.count < count {
        let n = out.count
        var one = Message(id: UUID().uuidString, kind: .text("line \(n)"))
        switch Int.random(in: 0..<20) {
        case 0..<7: let shape = shapes.randomElement()!; one.kind = .picture(shape.0, shape.1)
        case 7..<14: break
        case 14..<17: one.kind = .text(String(repeating: "a long message that takes up several lines ", count: .random(in: 3...12)))
        case 17: one.kind = .call
        case 18: one.kind = .notice
        default: one.kind = .text("short")
        }
        one.outgoing = Int.random(in: 0..<6) == 0
        one.heading = n == 0 || out[n - 1].outgoing != one.outgoing || Int.random(in: 0..<8) == 0
        if n % 40 == 0 { one.day = "Sunday, December 27" }
        if Int.random(in: 0..<10) == 0 { one.reactions = .random(in: 1...9) }
        out.append(one)
    }
    return out
}

@main
struct LabApp: App {
    init() {
        Try.say("starts on \(UIDevice.current.systemName) \(UIDevice.current.systemVersion)")
        Try.watch()
    }

    var body: some Scene {
        WindowGroup { Lab().preferredColorScheme(.dark) }
    }
}

struct Lab: View {
    @State private var driver = Driver()

    var body: some View {
        VStack(spacing: 0) {
            // Always another chat, as when one opens it.
            Chat(driver: driver).id(driver.chat)
            // The keyboard.
            Color.gray.frame(height: driver.keyboard)
        }
        .background(Color(white: 0.09))
        .task { await driver.run() }
    }
}

@MainActor @Observable
final class Driver {
    var chat = 0
    var messages: [Message] = []
    var keyboard: CGFloat = 0
    var leftOff: String?
    var goneDown = 0
    /// Told by the chat.
    @ObservationIgnored var opened = false
    @ObservationIgnored var go: ((String) -> Void)?

    private func wait(_ range: ClosedRange<Int>) async { try? await Task.sleep(for: .milliseconds(Int.random(in: range))) }

    func run() async {
        let start = Date()
        var round = 0, came = 0, sent = 0, downs = 0
        while Date().timeIntervalSince(start) < Try.seconds {
            round += 1
            opened = false
            let first = made(.random(in: 3...70))
            // Every second time from where you left off.
            leftOff = round % 2 == 0 && first.count > 30 ? first[first.count - .random(in: 12...28)].id : nil
            messages = first
            Try.does("opens chat \(round) with \(first.count), left off \(leftOff != nil)")
            chat += 1
            for _ in 0..<40 where !opened { await wait(100...100) }
            await wait(200...600)
            withAnimation(.easeOut(duration: 0.25)) { keyboard = Bool.random() ? 380 : 0 }
            await wait(300...500)
            if leftOff == nil || Bool.random() {
                // They come in, often one while the one before still glides.
                let quick = Bool.random()
                for n in 0..<Int.random(in: 10...30) {
                    came += 1
                    Try.does("takes in message \(n) of round \(round), quick \(quick)")
                    messages += made(.random(in: 1...(quick ? 3 : 1)))
                    await wait(quick ? 10...150 : 100...500)
                }
            }
            for n in 0..<Int.random(in: 4...8) {
                // Sent, or the button tapped, from further up.
                Try.does("goes up, \(n) of round \(round)")
                if n > 0 || leftOff == nil { go?(messages[.random(in: 0..<max(1, messages.count - 5))].id) }
                await wait(150...700)
                if Bool.random() {
                    sent += 1
                    Try.does("sends from further up, \(n) of round \(round)")
                    var mine = made(1)[0]
                    mine.outgoing = true
                    messages.append(mine)
                } else {
                    downs += 1
                    Try.does("goes down, \(n) of round \(round)")
                    goneDown += 1
                }
                await wait(150...900)
                if Int.random(in: 0..<4) == 0 {
                    Try.does("moves the keyboard, \(n) of round \(round)")
                    withAnimation(.easeOut(duration: 0.25)) { keyboard = keyboard == 0 ? 380 : 0 }
                    await wait(50...400)
                }
            }
        }
        Try.say("DONE: \(round) chats, \(came) came in, \(sent) sent from above, \(downs) times down; \(Try.counts.withLock { $0 }.sorted { $0.key < $1.key }.map { "\($0.key) \($0.value)" }.joined(separator: ", "))")
        exit(0)
    }
}

struct Chat: View {
    let driver: Driver
    @State private var following = true
    @State private var away = false
    @State private var atEnd = true
    @State private var opening = true
    @State private var place = Place()
    @State private var list = 0
    @State private var hair: CGFloat = 0
    private var messages: [Message] { driver.messages }

    var body: some View {
        if Try.way == "E" { UpsideDown(driver: driver) } else { upright }
    }

    private var upright: some View {
        ScrollViewReader { scroll in
            let _ = prepare(scroll)
            ScrollView {
                switch Try.way {
                case "D":
                    VStack(alignment: .leading, spacing: 0) {
                        rows
                        ChatEnd().id(FollowNewest.end)
                    }
                    .padding(.top, 12)
                    .id(list)
                case "M":
                    VStack(spacing: 0) {
                        LazyVStack(alignment: .leading, spacing: hair) { rows }.padding(.top, 12).id(list)
                        ChatEnd().id(FollowNewest.end)
                    }
                default:
                    LazyVStack(alignment: .leading, spacing: hair) {
                        rows
                        ChatEnd().id(FollowNewest.end)
                    }
                    .padding(.top, 12)
                    .id(list)
                    .background { if Try.way == "G" { Finder() } }
                }
            }
            .defaultScrollAnchor(.bottom)
            .modifier(FollowNewest(
                newest: messages.last, leftOff: driver.leftOff, goneDown: driver.goneDown, scroll: scroll, place: place,
                following: $following, away: $away, atEnd: $atEnd, opening: $opening, hair: $hair
            ))
            .task { for await _ in place.losses() { await findRows(scroll) } }
        }
        .safeAreaInset(edge: .top, spacing: 0) { Color(white: 0.12).frame(height: 62).background { Color(white: 0.12).ignoresSafeArea() } }
        .safeAreaInset(edge: .bottom, spacing: 0) { Color(white: 0.12).frame(height: 62) }
        .onChange(of: opening) { if !opening { driver.opened = true } }
    }

    private var rows: some View {
        let oldest = messages.first?.id
        return ForEach(messages) { message in
            Row(message: message, oldest: message.id == oldest).modifier(Counted(row: message.id, place: place))
        }
    }

    private func prepare(_ scroll: ScrollViewProxy) {
        place.newest = messages.last?.id
        place.oldest = messages.first?.id
        driver.go = { row in
            // As from a quote, without the glide.
            place.leave()
            following = false
            scroll.scrollTo(row, anchor: .center)
        }
        Try.poke = { [list = $list] in list.wrappedValue += 1 }
    }

    private func findRows(_ scroll: ScrollViewProxy) async {
        var tries = 0, fine = 0
        while tries < 5, fine < 5 {
            try? await Task.sleep(for: .milliseconds(200))
            guard !Task.isCancelled else { return }
            guard place.blank, let newest = place.newest else { fine += 1; continue }
            (tries, fine) = (tries + 1, 0)
            Try.count("blank")
            let row = following ? newest : place.left ?? place.goingTo ?? newest
            if tries == 2 { scroll.scrollTo(row, anchor: .top) }
            if tries == 3 { list += 1 }
            if tries > 1 { try? await Task.sleep(for: .milliseconds(50)) }
            scroll.scrollTo(row, anchor: following ? .bottom : .center)
        }
    }
}

struct Finder: UIViewRepresentable {
    func makeUIView(context: Context) -> Looker { Looker() }
    func updateUIView(_ view: Looker, context: Context) {}

    final class Looker: UIView {
        override func didMoveToWindow() {
            super.didMoveToWindow()
            var up = superview
            while let view = up {
                if let found = view as? UIScrollView { Try.scroll = found; Try.count("found"); return }
                up = view.superview
            }
        }
    }
}

/// The same rows with the newest at the start of the list, and all of it upside down.
struct UpsideDown: View {
    let driver: Driver

    var body: some View {
        ScrollViewReader { scroll in
            let _ = { driver.go = { row in scroll.scrollTo(row, anchor: .center) } }()
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    ChatEnd().id("end")
                    ForEach(driver.messages.reversed()) { message in
                        Row(message: message, oldest: message.id == driver.messages.first?.id).scaleEffect(x: 1, y: -1)
                    }
                }
            }
            .scaleEffect(x: 1, y: -1)
            .onChange(of: driver.messages.last?.id) { Try.toEnd(true) { scroll.scrollTo("end", anchor: .top) } }
            .onChange(of: driver.goneDown) { Try.toEnd(true) { scroll.scrollTo("end", anchor: .top) } }
        }
        .safeAreaInset(edge: .top, spacing: 0) { Color(white: 0.12).frame(height: 62) }
        .safeAreaInset(edge: .bottom, spacing: 0) { Color(white: 0.12).frame(height: 62) }
        .task { try? await Task.sleep(for: .milliseconds(300)); driver.opened = true }
    }
}

struct ChatEnd: View {
    var body: some View {
        Color.clear
            .frame(height: 26)
            .overlay(alignment: .topLeading) { Beyond().offset(y: 26) }
            .animation(.easeOut(duration: 0.2), value: 0)
    }
}

struct Beyond: View {
    var body: some View {
        Rectangle().fill(.orange).frame(width: 2.6, height: 3000).padding(.leading, 26.7).allowsHitTesting(false).accessibilityHidden(true)
    }
}

struct Piece: View {
    var body: some View {
        GeometryReader { geometry in
            Path { path in
                path.move(to: CGPoint(x: 28, y: 0))
                path.addCurve(
                    to: CGPoint(x: 28, y: geometry.size.height),
                    control1: CGPoint(x: 23, y: geometry.size.height / 3), control2: CGPoint(x: 33, y: geometry.size.height * 2 / 3)
                )
            }
            .stroke(.orange, lineWidth: 2.6)
        }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}

/// Built as a message's row in the app.
struct Row: View {
    let message: Message
    let oldest: Bool
    @State private var slow = false
    @State private var timed = false
    @State private var pulled: CGFloat = 0

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let day = message.day {
                HStack(alignment: .top, spacing: 0) {
                    Circle().fill(.orange).frame(width: 9, height: 9).frame(width: 56)
                    Text(day).font(.footnote).frame(minHeight: 20)
                    Spacer(minLength: 0)
                }
                .padding(.top, 18)
                .overlay { Piece() }
                .accessibilityElement(children: .combine)
            }
            switch message.kind {
            case .call: happened(call: true)
            case .notice: happened(call: false)
            default: said
            }
        }
        .overlay(alignment: .topLeading) { if oldest { Beyond().offset(y: -3000) } }
    }

    private func happened(call: Bool) -> some View {
        HStack(alignment: .top, spacing: 0) {
            Circle().fill(.orange).frame(width: call ? 30 : 9, height: call ? 30 : 9).frame(width: 56, height: 30).padding(.top, 5)
            Group {
                if call {
                    HStack(spacing: 10) {
                        ViewThatFits(in: .horizontal) {
                            called(time: true)
                            called(time: false)
                        }
                        Button("Call Back") {}.buttonStyle(.bordered)
                    }
                } else {
                    Text("somebody added somebody else").font(.subheadline)
                }
            }
            .frame(minHeight: 40)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.trailing, 14)
        .background(Color(white: 0.09))
        .contentShape(.rect)
        .overlay { Piece() }
        .padding(.top, 10)
        .contextMenu { Button("Something") {} }
    }

    private func called(time: Bool) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 7) {
            Text("bob").font(.subheadline.weight(.semibold))
            Text("Missed call").font(.subheadline)
            if time { Text(Try.began, style: .time).font(.caption) }
        }
        .lineLimit(1)
    }

    private var said: some View {
        HStack(alignment: .top, spacing: 0) {
            Group {
                if message.heading { Circle().fill(.teal).frame(width: 36, height: 36).padding(.top, 3) } else { Color.clear.frame(height: 1) }
            }
            .frame(width: 56)
            VStack(alignment: .leading, spacing: 2) {
                if message.heading {
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        Text(message.outgoing ? "alice" : "bob").font(.subheadline.weight(.bold))
                        Text(Try.began, style: .time).font(.caption)
                    }
                    .lineLimit(1)
                }
                content
                if message.reactions > 0 {
                    Wrapped(spacing: 5) {
                        ForEach(0..<message.reactions, id: \.self) { n in
                            Button {} label: { Text("👍 \(n)").font(.caption).padding(.horizontal, 9).frame(minHeight: 28).background(.gray, in: .rect(cornerRadius: 9)) }
                                .buttonStyle(.plain)
                        }
                    }
                    .padding(.top, 4)
                    .padding(.bottom, 3)
                }
                if timed || slow { Text("Sending…").font(.caption).transition(.opacity) }
            }
            .frame(maxWidth: 680, alignment: .leading)
            .background { RoundedRectangle(cornerRadius: 9).fill(.teal).padding(.horizontal, -7).padding(.vertical, -3).opacity(0) }
            .offset(x: -pulled)
            Spacer(minLength: 0)
        }
        .padding(.trailing, 14)
        .padding(.vertical, 2)
        .background { Color(white: 0.09).padding(.top, message.heading ? 3 : 0) }
        .contentShape(.rect)
        .onTapGesture { if !message.heading { withAnimation(.snappy(duration: 0.2)) { timed.toggle() } } }
        .contextMenu { Button("Something") {} }
        .overlay { Piece() }
        .task(id: message.outgoing) {
            slow = false
            guard message.outgoing, (try? await Task.sleep(for: .seconds(1.5))) != nil else { return }
            withAnimation { slow = true }
        }
        .padding(.top, message.heading ? 14 : 0)
    }

    @ViewBuilder
    private var content: some View {
        switch message.kind {
        case .text(let text):
            VStack(alignment: .leading, spacing: 5) {
                ForEach([text], id: \.self) { Text(AttributedString($0)) }
            }
            .font(.system(size: 16))
            .lineSpacing(3)
            .fixedSize(horizontal: false, vertical: true)
        case .picture(let width, let height): Picture(id: message.id, width: width, height: height)
        default: EmptyView()
        }
    }
}

struct Picture: View {
    let id: String
    let width: CGFloat
    let height: CGFloat
    @State private var loaded = false
    @MainActor static var known: Set<String> = []

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            if loaded || Self.known.contains(id) {
                Image(systemName: "photo").resizable().sized(width, height).clipShape(.rect(cornerRadius: 13)).padding(.top, 4).padding(.bottom, 3)
            } else {
                Rectangle().fill(.gray).sized(width, height).overlay { ProgressView() }.clipShape(.rect(cornerRadius: 13)).padding(.top, 4).padding(.bottom, 3)
            }
        }
        .task(id: id) {
            guard !Self.known.contains(id) else { return }
            try? await Task.sleep(for: .milliseconds(Int.random(in: 20...600)))
            guard !Task.isCancelled else { return }
            Self.known.insert(id)
            loaded = true
        }
    }
}

extension View {
    func sized(_ width: CGFloat, _ height: CGFloat) -> some View {
        let scale = min(1, 280 / width, 320 / height)
        return aspectRatio(width / height, contentMode: .fit).frame(maxWidth: width * scale, alignment: .leading)
    }
}
