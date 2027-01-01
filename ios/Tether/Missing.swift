import SwiftUI

// Whoever of a group isn't in its call: they were only told of it, and here they can be rung.

/// Somebody of a group who isn't in its call.
struct Missing: Identifiable, Equatable {
    /// Which user.
    let id: String
    let name: String
    let state: Ringing

    var rings: Bool { state == .now }

    /// What there is to say about them, if anything.
    var news: String? {
        switch state {
        case .no: nil
        case .now: "Ringing…"
        case .turnedDown: "Declined"
        case .noAnswer: "No answer"
        }
    }

    /// The same with their name, for VoiceOver.
    var said: String? {
        switch state {
        case .no: nil
        case .now: "Ringing \(name)…"
        case .turnedDown: "\(name) declined"
        case .noAnswer: "No answer from \(name)"
        }
    }

    /// What VoiceOver calls the button that rings them.
    var says: String {
        guard let said else { return "Ring \(name)" }
        return rings ? said : "\(said). Ring again"
    }

    /// Those of a group's `members` who aren't `there`. Whoever you've blocked isn't yours to ring.
    static func of(_ members: [Person], there: Set<String>, state: (String) -> Ringing) -> [Missing] {
        members.filter { !$0.blocked && !there.contains($0.userId) }.map { Missing(id: $0.userId, name: $0.username, state: state($0.userId)) }
    }
}

/// Whoever of a group isn't in its call, and what comes of ringing them.
@MainActor @Observable
final class Others {
    /// Nobody, for as long as it isn't known who is in the call.
    private(set) var missing: [Missing] = []
    /// How many places on the display show them just now, with what comes of it.
    @ObservationIgnored var shown = 0
    @ObservationIgnored private let absent = Absent()
    /// Rung from this device.
    @ObservationIgnored private var wanted: Set<String> = []
    @ObservationIgnored private var members: [Person]
    @ObservationIgnored private var there: Set<String>?
    @ObservationIgnored private var again: Task<Void, Never>? {
        didSet { oldValue?.cancel() }
    }

    init(_ members: [Person]) { self.members = members }

    /// Whether anybody is being rung.
    var rings: Bool { missing.contains(where: \.rings) }

    /// `false`: they're being rung already.
    func ring(_ id: String, fromHere: Bool) -> Bool {
        guard absent.ring(userId: id) else { return false }
        if fromHere { wanted.insert(id) }
        look()
        return true
    }

    /// It couldn't be done.
    func stop(_ id: String) {
        absent.stop(userId: id)
        look()
    }

    /// They don't want to join now. Whether that has to be said, as nobody can see it.
    func turnedDown(_ id: String) -> Bool {
        absent.turnedDown(userId: id)
        look()
        return absent.of(userId: id) == .turnedDown && wanted.remove(id) != nil && shown == 0
    }

    /// These are in the call by now.
    func look(there: Set<String>) {
        if there == self.there { return }
        self.there = there
        look()
    }

    /// These are in the group by now.
    func look(members: [Person]) {
        if members == self.members { return }
        self.members = members
        look()
    }

    private func look() {
        guard let there else { return }
        there.forEach(absent.stop)
        let now = Missing.of(members, there: there) { absent.of(userId: $0) }
        if missing != now { missing = now }
        // As soon as something is no longer so.
        again = absent.changesIn().map { seconds in
            Task { [weak self] in
                if (try? await Task.sleep(for: .seconds(seconds + 0.02))) != nil { self?.look() }
            }
        }
    }

    /// This device isn't in the call any more.
    func over() {
        again = nil
        there = nil
    }
}

// MARK: What there's to see

/// What comes of it can be seen, for as long as this is on the display.
private struct Seen: ViewModifier {
    let others: Others

    func body(content: Content) -> some View {
        content.onAppear { others.shown += 1 }.onDisappear { others.shown -= 1 }
    }
}

/// All of them in a row, while nobody else is there.
struct MissingRow: View {
    let others: Others
    /// As long as it's there. It goes as it was.
    let missing: [Missing]
    /// Over your own picture, where it needs a ground.
    let over: Bool
    let onRing: (Missing) -> Void

    var body: some View {
        VStack(spacing: 12) {
            Text("Tap someone to ring them").font(.look(14.5, like: .subheadline)).foregroundStyle(.dim)
            ViewThatFits(in: .horizontal) {
                faces
                ScrollView(.horizontal, showsIndicators: false) { faces }
            }
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, over ? 10 : 0)
        .background { if over { Color.clear.onPicture(18) } }
        .padding(.horizontal, over ? 8 : 0)
        .modifier(Seen(others: others))
    }

    private var faces: some View {
        HStack(alignment: .top, spacing: 0) {
            ForEach(missing) { who in MissingFace(who: who, ground: over ? .side : .ground) { onRing(who) } }
        }
        .padding(.horizontal, 8)
    }
}

private struct MissingFace: View {
    let who: Missing
    let ground: Color
    let onRing: () -> Void
    @Environment(AppModel.self) private var model
    @ScaledMetric(relativeTo: .footnote) private var wide = 78.0

    var body: some View {
        let hue = Hues.of(who.name)
        Button(action: onRing) {
            VStack(spacing: 7) {
                Avatar(name: who.name, size: 54, picture: model.picture(who.id))
                    .saturation(who.rings ? 1 : 0.15)
                    .opacity(who.rings ? 1 : 0.5)
                    .frame(width: 2 * Dots.far, height: 2 * Dots.far)
                    .background { if who.rings { Waves(hue: hue) } else { Dots() } }
                    // It lies over the ring, with room around it.
                    .overlay {
                        Image(sign: who.bell).across(15)
                            .foregroundStyle(who.rings ? hue.on : .ink)
                            .frame(width: 26, height: 26)
                            .background(who.rings ? hue.line : .higher, in: .circle)
                            .padding(3)
                            .background(ground, in: .circle)
                            .offset(x: 24, y: 23)
                    }
                Text(who.news ?? who.name)
                    .font(.look(14, who.news == nil ? .medium : .semibold, like: .footnote))
                    .foregroundStyle(who.news == nil ? .dim : hue.line)
                    .lineLimit(1)
                    .padding(.horizontal, 2)
            }
            .padding(.top, 10)
            .frame(width: wide)
            .contentShape(.rect)
        }
        .buttonStyle(.dims)
        .modifier(Told(who: who, action: onRing))
    }
}

/// Whoever isn't there hangs on dots: a whole number of them.
private struct Dots: View {
    /// From the middle of their picture.
    static let far = 32.0

    var body: some View {
        let around = 2 * Double.pi * Self.far
        let each = around / (around / 7.8).rounded()
        Circle().stroke(.faint.opacity(0.6), style: StrokeStyle(lineWidth: 2.6, lineCap: .round, dash: [1.5, each - 1.5]))
    }
}

/// It rings where they are.
private struct Waves: View {
    let hue: Hue
    @State private var since = Date.now
    @Environment(\.still) private var still

    var body: some View {
        TimelineView(.animation(minimumInterval: 1 / 60, paused: still)) { timeline in
            // Nothing waves with movement switched off, but it can be seen all the same.
            let wave = still ? nil : timeline.date.timeIntervalSince(since) / 1.8
            ZStack {
                Circle().stroke(hue.ring, lineWidth: 3)
                ForEach(0 ..< 2) { one in
                    let far = wave.map { ($0 + Double(one) / 2).truncatingRemainder(dividingBy: 1) } ?? Double(one + 1) / 2.4
                    Circle().inset(by: -12 * far).stroke(hue.ring.opacity(0.55 * (1 - far)), lineWidth: 3)
                }
            }
        }
    }
}

/// And in a list, once somebody is.
struct MissingList: View {
    let others: Others
    let onRing: (Missing) -> Void
    @State private var high = 200.0

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                Text("Not in the call").font(.look(19, .title, like: .title3)).foregroundStyle(.ink).padding(.bottom, 6)
                    .accessibilityAddTraits(.isHeader)
                ForEach(others.missing) { who in MissingLine(who: who) { onRing(who) } }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 20)
            .padding(.top, 30)
            .padding(.bottom, 12)
            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { high = $0 }
        }
        .scrollBounceBehavior(.basedOnSize)
        .dynamicTypeSize(...CallView.fits)
        // As high as they are.
        .window(.window, [.height(high)])
        .presentationDragIndicator(.visible)
        .modifier(Seen(others: others))
    }
}

private struct MissingLine: View {
    let who: Missing
    let onRing: () -> Void
    @Environment(AppModel.self) private var model

    var body: some View {
        let hue = Hues.of(who.name)
        HStack(spacing: 13) {
            Avatar(name: who.name, size: 44, picture: model.picture(who.id))
            Text(who.name).font(.look(16.5, .semibold)).foregroundStyle(hue.across).lineLimit(1)
            Spacer(minLength: 0)
            Button(action: onRing) {
                HStack(spacing: 9) {
                    Image(sign: who.bell).across(18)
                    Text(who.news ?? "Ring").font(.look(15, .semibold, like: .subheadline)).fixedSize()
                }
                .foregroundStyle(who.news == nil ? .ink : hue.line)
                .padding(.horizontal, 15)
                .frame(minHeight: 40)
                .background(who.news == nil ? .higher : hue.line.opacity(0.2), in: .rect(cornerRadius: 12))
                .contentShape(.rect)
            }
            .buttonStyle(.dims)
        }
        .frame(minHeight: 60)
        .modifier(Told(who: who, action: onRing))
    }
}

private extension Missing {
    var bell: Sign { rings ? .bellRing : .bell }
}

/// All there is of somebody is one button, which says what has come of it.
private struct Told: ViewModifier {
    let who: Missing
    let action: () -> Void

    func body(content: Content) -> some View {
        content
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(who.says)
            .accessibilityAddTraits(.isButton)
            .accessibilityAction { action() }
            .onChange(of: who.state) { if let said = who.said { AccessibilityNotification.Announcement(said).post() } }
    }
}
