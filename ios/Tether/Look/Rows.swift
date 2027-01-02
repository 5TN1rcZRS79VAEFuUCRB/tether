import SwiftUI

// What windows and their pages are made of: a head, rows in bunches on a ground of their own, and at the bottom
// what there is to do.

/// What a page is painted with, and what lies on it a shade lighter.
enum Ground {
    /// A window over the rest.
    case window
    /// A page by itself.
    case page

    var under: Color { self == .window ? .up : .side }
    var row: Color { self == .window ? .higher : .up }
    var pressed: Color { self == .window ? .highest : .higher }
}

private struct GroundKey: EnvironmentKey {
    static let defaultValue = Ground.window
}

extension EnvironmentValues {
    var ground: Ground {
        get { self[GroundKey.self] }
        set { self[GroundKey.self] = newValue }
    }

    /// The page is doing something with what was typed or chosen there.
    @Entry var atWork = false
}

extension View {
    /// Comes up over the rest. Around a window's first page, or the stack of them.
    func window(_ ground: Ground = .window, _ heights: Set<PresentationDetent> = [.large]) -> some View {
        environment(\.ground, ground)
            .presentationDetents(heights)
            .presentationBackground(ground.under)
            .presentationCornerRadius(20)
            // On an iPhone that's turned sideways a low one stays low, too: else it fills the display.
            .presentationCompactAdaptation(horizontal: .sheet, vertical: heights.contains(.large) ? .automatic : .none)
    }
}

/// What it's about at the top, with the way out beside it, and what there is to do at the bottom.
struct Page<Content: View, Foot: View>: View {
    enum Way {
        /// Closes the window.
        case done, cancel
        /// To the page before.
        case back
        /// Only by what's in it.
        case none
    }

    private let title: String
    private let way: Way
    private let titled: Bool
    private let busy: Bool
    private let content: Content
    private let foot: Foot
    @Environment(\.dismiss) private var dismiss
    @Environment(\.ground) private var ground

    /// `titled`: what it's called shows. `busy`: at work, so nothing in it can be tapped, nor the window closed.
    init(
        _ title: String, _ way: Way = .done, titled: Bool = true, busy: Bool = false,
        @ViewBuilder content: () -> Content, @ViewBuilder foot: () -> Foot
    ) {
        (self.title, self.way, self.titled, self.busy) = (title, way, titled, busy)
        (self.content, self.foot) = (content(), foot())
    }

    var body: some View {
        let handover = Handover.now.going
        VStack(spacing: 0) {
            HStack(spacing: 4) {
                if way == .back { SignButton("Back", .arrowLeft, action: leave) }
                if titled {
                    Text(title)
                        .font(.look(19, .title, like: .title3))
                        .lineLimit(1)
                        .minimumScaleFactor(0.8)
                        .padding(.leading, way == .back ? 0 : 12)
                        .accessibilityAddTraits(.isHeader)
                }
                Spacer(minLength: 0)
                if way == .done || way == .cancel {
                    SignButton(way == .done ? "Done" : "Cancel", .x, action: leave).foregroundStyle(.dim)
                }
            }
            .frame(minHeight: 42)
            .padding(.leading, 6)
            .padding(.trailing, 8)
            .padding(.top, 12)
            .padding(.bottom, 4)
            .allowsHitTesting(!busy)
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("page \(title)")
            // At work, something lies over it that takes the taps. Turning them off in there would take the keyboard away from a line.
            content.frame(maxWidth: .infinity, maxHeight: .infinity)
                .overlay { Color.clear.contentShape(.rect).allowsHitTesting(busy) }
                .environment(\.atWork, busy)
            // An empty one would get its room, too.
            if Foot.self != EmptyView.self {
                foot
                    .eases()
                    .frame(maxWidth: 620)
                    .padding(.horizontal, 18)
                    .padding(.top, 10)
                    .padding(.bottom, 12)
            }
        }
        .transaction { if handover, $0.animation == nil { $0.animation = .turns } }
        .font(.look(16))
        .foregroundStyle(.ink)
        // Also under the keyboard: that has round corners, and it doesn't always come from below.
        .background { ground.under.ignoresSafeArea() }
        .ownHead()
        .interactiveDismissDisabled(busy)
    }

    private func leave() {
        guard !busy else { return }
        if way == .back { EntryLine.Line.leave() }
        dismiss()
    }
}

extension Page where Foot == EmptyView {
    /// With nothing below.
    init(_ title: String, _ way: Way = .done, titled: Bool = true, busy: Bool = false, @ViewBuilder content: () -> Content) {
        self.init(title, way, titled: titled, busy: busy, content: content) { EmptyView() }
    }
}

/// What a window is for, at its bottom.
struct MainButton: View {
    let title: String
    var ready = true
    var busy = false
    let action: () -> Void
    @Environment(\.mine) private var mine

    var body: some View {
        Button(action: action) {
            Text(title)
                .opacity(busy ? 0 : 1)
                .overlay { if busy { ProgressView().tint(mine.on) } }
        }
        .buttonStyle(.tinted(wide: true))
        .disabled(!ready || busy)
    }
}

/// Bunches of rows, one under the other.
struct Rows<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 24) { content }
                .padding(.horizontal, 18)
                .padding(.top, 8)
                .padding(.bottom, 24)
                // Lines that are too long are hard to read.
                .frame(maxWidth: 620)
                .frame(maxWidth: .infinity)
        }
        .eases()
        .scrollDismissesKeyboard(.interactively)
    }
}

/// Rows that belong together, with what they're about above, and what there's to say about them below.
struct Bunch<Content: View, Note: View>: View {
    private let title: String?
    private let content: Content
    private let note: Note

    init(_ title: String? = nil, @ViewBuilder content: () -> Content, @ViewBuilder note: () -> Note = { EmptyView() }) {
        (self.title, self.content, self.note) = (title, content(), note())
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 9) {
            if let title { Heading(title) }
            // The ground between them is the line.
            VStack(spacing: 1.5) { content }.clipShape(.rect(cornerRadius: 14))
            note
                .font(.look(13.5, like: .footnote))
                .foregroundStyle(.dim)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.horizontal, 2)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

struct Heading: View {
    let title: String

    init(_ title: String) { self.title = title }

    var body: some View {
        Text(title)
            .font(.look(14.5, .bold, like: .subheadline))
            .foregroundStyle(.ink)
            .padding(.horizontal, 2)
            .accessibilityAddTraits(.isHeader)
    }
}

/// What a row says: a sign, what it is, something about that, and what it's set to.
struct RowWords: View {
    let title: String
    let sign: Sign?
    let detail: String?
    let value: String?

    init(_ title: String, _ sign: Sign? = nil, detail: String? = nil, value: String? = nil) {
        (self.title, self.sign, self.detail, self.value) = (title, sign, detail, value)
    }

    var body: some View {
        HStack(spacing: 13) {
            if let sign { Image(sign: sign).across(21).frame(width: 24) }
            VStack(alignment: .leading, spacing: 1) {
                Text(title).font(.look(16))
                if let detail { Text(detail).font(.look(13.5, like: .footnote)).foregroundStyle(.dim) }
            }
            .multilineTextAlignment(.leading)
            if let value {
                Spacer(minLength: 0)
                Text(value).font(.look(15, like: .subheadline)).foregroundStyle(.dim).lineLimit(1).truncationMode(.middle)
            }
        }
    }
}

/// A row's room and ground.
struct RowGround: ViewModifier {
    var pressed = false
    /// Not the usual one.
    var colour: Color?
    @Environment(\.ground) private var ground

    func body(content: Content) -> some View {
        content
            .padding(.horizontal, 14)
            .padding(.vertical, 8)
            .frame(maxWidth: .infinity, minHeight: 50, alignment: .leading)
            .background(colour ?? (pressed ? ground.pressed : ground.row))
    }
}

/// A row to tap.
struct RowButton: ButtonStyle {
    enum Kind { case plain, main, red }

    var kind = Kind.plain
    /// To another page.
    var goes = false

    func makeBody(configuration: Configuration) -> some View { Face(style: self, configuration: configuration) }

    private struct Face: View {
        let style: RowButton
        let configuration: ButtonStyleConfiguration
        @Environment(\.isEnabled) private var enabled
        @Environment(\.mine) private var mine

        private var words: Color {
            switch style.kind {
            case .plain: configuration.role == .destructive ? .bad : .ink
            case .main: mine.line
            case .red: .bad
            }
        }

        private var colour: Color? {
            guard style.kind == .main else { return nil }
            return configuration.isPressed ? mine.high : mine.middle
        }

        var body: some View {
            HStack(spacing: 10) {
                configuration.label
                    .labelStyle(.row)
                    .font(.look(16, style.kind == .main ? .semibold : .plain))
                    .multilineTextAlignment(.leading)
                    .frame(maxWidth: .infinity, alignment: style.kind == .main ? .center : .leading)
                if style.goes { Image(sign: .chevronRight).across(18).foregroundStyle(.faint) }
            }
            .foregroundStyle(words)
            .opacity(enabled ? 1 : 0.45)
            .modifier(RowGround(pressed: configuration.isPressed, colour: colour))
            .contentShape(.rect)
        }
    }
}

extension ButtonStyle where Self == RowButton {
    static var row: RowButton { RowButton() }
    static func row(_ kind: RowButton.Kind = .plain, goes: Bool = false) -> RowButton { RowButton(kind: kind, goes: goes) }
}

/// Its sign where every row has one.
struct RowLabel: LabelStyle {
    func makeBody(configuration: Configuration) -> some View {
        HStack(spacing: 13) {
            configuration.icon.font(.system(size: 21 * 0.85)).frame(width: 24)
            configuration.title
        }
    }
}

extension LabelStyle where Self == RowLabel {
    static var row: RowLabel { RowLabel() }
}

/// A row to switch on and off.
struct RowSwitch: ToggleStyle {
    func makeBody(configuration: Configuration) -> some View {
        Toggle(configuration).toggleStyle(.switch).tint(.good).modifier(RowGround())
    }
}

extension ToggleStyle where Self == RowSwitch {
    static var row: RowSwitch { RowSwitch() }
}

/// One of a few, with a tick at the one that's chosen.
struct Choice<Value: Hashable>: View {
    let title: String
    var detail: String?
    let value: Value
    @Binding var chosen: Value
    @Environment(\.mine) private var mine

    var body: some View {
        let on = chosen == value
        Button { chosen = value } label: {
            HStack(spacing: 12) {
                RowWords(title, detail: detail)
                Spacer(minLength: 0)
                if on { Image(sign: .check).across(20, .bold).foregroundStyle(mine.line) }
            }
        }
        .buttonStyle(.row)
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}

/// A few things side by side, one of which shows.
struct Segments<Value: Hashable>: View {
    let choices: [(value: Value, title: String)]
    @Binding var chosen: Value
    @Environment(\.ground) private var ground

    var body: some View {
        HStack(spacing: 2) {
            ForEach(choices, id: \.value) { choice in
                let on = chosen == choice.value
                Button { chosen = choice.value } label: {
                    Text(choice.title)
                        .font(.look(14.5, .medium, like: .subheadline))
                        .foregroundStyle(on ? .ink : .dim)
                        .lineLimit(1)
                        .minimumScaleFactor(0.8)
                        .frame(maxWidth: .infinity, minHeight: 36)
                        .background(on ? .highest : .clear, in: .rect(cornerRadius: 9))
                        .contentShape(.rect)
                }
                .buttonStyle(.dims)
                .accessibilityAddTraits(on ? .isSelected : [])
            }
        }
        .padding(4)
        .background(ground == .window ? .ground : .up, in: .rect(cornerRadius: 12))
        .animation(.turns, value: chosen)
    }
}

/// People one under the other, their pictures in line with everything else.
struct Folk<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        LazyVStack(spacing: 2) { content }.padding(.horizontal, -8)
    }
}

/// Somebody to tap, on no ground of their own.
struct PersonButton: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View { Face(configuration: configuration) }

    private struct Face: View {
        let configuration: ButtonStyleConfiguration
        @Environment(\.ground) private var ground

        var body: some View {
            configuration.label
                .modifier(PersonRoom())
                .background(configuration.isPressed ? ground.row : .clear, in: .rect(cornerRadius: 12))
        }
    }
}

struct PersonRoom: ViewModifier {
    func body(content: Content) -> some View {
        content
            .padding(.horizontal, 10)
            .padding(.vertical, 6)
            .frame(maxWidth: .infinity, minHeight: 50, alignment: .leading)
            .contentShape(.rect)
    }
}

extension ButtonStyle where Self == PersonButton {
    static var person: PersonButton { PersonButton() }
}

/// Ticked or not, in the colour of whoever it's for.
struct Tick: View {
    let on: Bool
    let hue: Hue

    var body: some View {
        ZStack {
            if on {
                RoundedRectangle(cornerRadius: 7).fill(hue.line)
                Image(sign: .check).across(15, .bold).foregroundStyle(hue.on)
            } else {
                RoundedRectangle(cornerRadius: 7).strokeBorder(.faint, lineWidth: 1.8)
            }
        }
        .frame(width: 22, height: 22)
        .accessibilityHidden(true)
    }
}
