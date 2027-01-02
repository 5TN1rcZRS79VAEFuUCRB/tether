import SwiftUI

// MARK: Signs

extension Image {
    /// Says nothing by itself: the words beside it do.
    init(sign: Sign) { self.init(decorative: "sign/\(sign.rawValue)") }

    /// Alone, with what a screen reader calls it.
    init(sign: Sign, says: String) { self.init("sign/\(sign.rawValue)", label: Text(says)) }

    /// Beside a title. That's not decorative: in a menu it would take the whole entry away from a screen reader.
    fileprivate init(beside sign: Sign) { self.init("sign/\(sign.rawValue)", label: Text(verbatim: "")) }

    /// That large, whatever the words around it are.
    func across(_ size: CGFloat, _ weight: Font.Weight = .regular) -> some View {
        // In letters of 17 points a sign is 20 across.
        font(.system(size: size * 0.85, weight: weight)).contentTransition(.opacity).frame(width: size, height: size)
    }
}

extension View {
    /// A screen reader leaves it out for as long as that's so. With `accessibilityHidden(false)` it would also read out
    /// whatever in there is always left out.
    @ViewBuilder
    func leftOut(while hidden: Bool) -> some View {
        if #available(iOS 18, *) { accessibilityHidden(true, isEnabled: hidden) } else { accessibilityHidden(hidden) }
    }
}

extension Sign {
    /// For what the core's words about a message begin with, and the rest of them: the system's own emoji can be loud.
    static func of(_ words: String) -> (sign: Sign, rest: String)? {
        guard let gap = words.firstIndex(of: " ") else { return nil }
        let rest = String(words[words.index(after: gap)...])
        let sign: Sign? = switch words[..<gap] {
        // Said for each: after a list, it would be about the last one only.
        case "📞" where rest.hasPrefix("Missed"), "📹" where rest.hasPrefix("Missed"): .phoneMissed
        case "📞": .phone
        case "📹", "🎥": .video
        case "🎤": .mic
        case "📷": .camera
        case "🎞️": .image
        case "🎵": .music
        case "📎": .fileText
        default: nil
        }
        return sign.map { ($0, rest) }
    }
}

extension Text {
    /// The core's words about a message, with a sign for their emoji.
    init(about words: String) {
        self = if let (sign, rest) = Sign.of(words) { Text(Image(sign: sign)) + Text(verbatim: " " + rest) } else { Text(verbatim: words) }
    }
}

extension Label where Title == Text, Icon == Image {
    init(_ title: LocalizedStringKey, sign: Sign) { self.init { Text(title) } icon: { Image(beside: sign) } }

    @_disfavoredOverload
    init(_ title: some StringProtocol, sign: Sign) { self.init { Text(title) } icon: { Image(beside: sign) } }
}

extension Button where Label == SwiftUI.Label<Text, Image> {
    init(_ title: LocalizedStringKey, sign: Sign, role: ButtonRole? = nil, action: @escaping () -> Void) {
        self.init(role: role, action: action) { SwiftUI.Label(title, sign: sign) }
    }

    @_disfavoredOverload
    init(_ title: some StringProtocol, sign: Sign, role: ButtonRole? = nil, action: @escaping () -> Void) {
        self.init(role: role, action: action) { SwiftUI.Label(title, sign: sign) }
    }
}

extension Menu where Label == SwiftUI.Label<Text, Image> {
    init(_ title: LocalizedStringKey, sign: Sign, @ViewBuilder content: () -> Content) {
        self.init(content: content) { SwiftUI.Label(title, sign: sign) }
    }
}

/// Only a sign to tap, with room around it for a finger.
struct SignButton: View {
    let title: LocalizedStringKey
    let sign: Sign
    var across: CGFloat = 21
    var room: CGFloat = 42
    let action: () -> Void

    init(_ title: LocalizedStringKey, _ sign: Sign, across: CGFloat = 21, room: CGFloat = 42, action: @escaping () -> Void) {
        (self.title, self.sign, self.across, self.room, self.action) = (title, sign, across, room, action)
    }

    var body: some View {
        Button(action: action) {
            Image(sign: sign).across(across).frame(width: room, height: room).contentShape(.rect)
        }
        .buttonStyle(.dims)
        .accessibilityLabel(title)
    }
}

// MARK: Buttons

/// Shows that it's pressed by getting darker, and nothing else.
struct Dims: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View { Face(configuration: configuration) }

    private struct Face: View {
        let configuration: ButtonStyleConfiguration
        @Environment(\.isEnabled) private var enabled

        var body: some View { configuration.label.opacity(!enabled ? 0.4 : configuration.isPressed ? 0.55 : 1) }
    }
}

/// Words on a ground of their own.
struct Filled: ButtonStyle {
    enum Ground {
        /// In somebody's colour, or else yours: what the page is about.
        case tinted(Hue?)
        /// Everything else.
        case quiet
        case red
    }

    let ground: Ground
    var small = false
    /// As wide as there's room.
    var wide = false

    func makeBody(configuration: Configuration) -> some View { Face(style: self, configuration: configuration) }

    private struct Face: View {
        let style: Filled
        let configuration: ButtonStyleConfiguration
        @Environment(\.isEnabled) private var enabled
        @Environment(\.mine) private var mine

        private var colours: (ground: Color, words: Color) {
            switch style.ground {
            case .tinted(let hue): ((hue ?? mine).line, (hue ?? mine).on)
            case .quiet: (.higher, configuration.role == .destructive ? .bad : .ink)
            case .red: (.leave, .white)
            }
        }

        var body: some View {
            configuration.label
                .font(.look(style.small ? 14 : 15.5, .semibold, like: .subheadline))
                .multilineTextAlignment(.center)
                .foregroundStyle(colours.words)
                .padding(.horizontal, style.small ? 14 : 18)
                .padding(.vertical, 5)
                .frame(maxWidth: style.wide ? .infinity : nil, minHeight: style.small ? 34 : 44)
                .background(colours.ground, in: .rect(cornerRadius: style.small ? 9 : 12))
                .contentShape(.rect(cornerRadius: style.small ? 9 : 12))
                .opacity(!enabled ? 0.45 : configuration.isPressed ? 0.7 : 1)
        }
    }
}

extension ButtonStyle where Self == Dims {
    static var dims: Dims { Dims() }
}

extension ButtonStyle where Self == Filled {
    static func tinted(_ hue: Hue? = nil, small: Bool = false, wide: Bool = false) -> Filled {
        Filled(ground: .tinted(hue), small: small, wide: wide)
    }

    static func quiet(small: Bool = false, wide: Bool = false) -> Filled { Filled(ground: .quiet, small: small, wide: wide) }
    static func red(small: Bool = false, wide: Bool = false) -> Filled { Filled(ground: .red, small: small, wide: wide) }
}

// MARK: Pictures

/// Their picture, or their initials on the colours that go with the name.
struct Avatar: View {
    let name: String
    let size: CGFloat
    let picture: UIImage?

    var body: some View {
        let hue = Hues.of(name)
        Group {
            if let picture {
                // It may be see-through, and there's a line behind it.
                hue.high.overlay { Image(uiImage: picture).resizable().scaledToFill() }
            } else {
                hue.face.overlay {
                    Text(faceOf(name: name).initials)
                        .font(.fixed(size * 0.42, .semibold))
                        .foregroundStyle(hue.letters)
                        .fixedSize()
                }
            }
        }
        .frame(width: size, height: size)
        .clipShape(.circle)
        .accessibilityHidden(true)
    }
}

/// With a ring in their colours around it. `size` is the whole.
struct Ringed: View {
    let name: String
    let size: CGFloat
    let picture: UIImage?
    var thick: CGFloat = 2.5
    var gap: CGFloat = 2

    var body: some View {
        Avatar(name: name, size: size - 2 * (thick + gap), picture: picture)
            .frame(width: size, height: size)
            .overlay { Circle().strokeBorder(Hues.of(name).ring, lineWidth: thick) }
    }
}

/// How many, on somebody's colour.
struct Count: View {
    let text: String
    /// None: it's there, but doesn't call out.
    let hue: Hue?

    var body: some View {
        Text(text)
            .font(.look(12, .bold, like: .caption))
            .monospacedDigit()
            .foregroundStyle(hue?.on ?? .ink)
            .padding(.horizontal, 6)
            .frame(minWidth: 19, minHeight: 19)
            .background(hue?.line ?? .highest, in: .capsule)
            .fixedSize()
    }
}

// MARK: Fields

/// Something to write in, on a ground of its own.
struct Field: ViewModifier {
    var ground: Color = .higher
    var focused = false
    /// The box itself, around what's in it.
    var shown = true

    func body(content: Content) -> some View {
        content
            .textFieldStyle(.plain)
            .padding(.horizontal, 14)
            .frame(minHeight: 44)
            .background { RoundedRectangle(cornerRadius: 11).fill(ground).opacity(shown ? 1 : 0) }
            .overlay { RoundedRectangle(cornerRadius: 11).strokeBorder(.highest, lineWidth: focused ? 1.5 : 0).opacity(shown ? 1 : 0) }
    }
}

struct SearchField: View {
    let prompt: LocalizedStringKey
    @Binding var text: String
    @FocusState.Binding var focused: Bool
    var ground: Color = .up

    var body: some View {
        HStack(spacing: 0) {
            Image(sign: .search).across(19).foregroundStyle(.dim).padding(.leading, 12).padding(.trailing, 10)
            TextField(prompt, text: $text, prompt: Text(prompt).foregroundStyle(.dim))
                .textFieldStyle(.plain)
                .font(.look(16))
                .focused($focused)
                .submitLabel(.search)
                .frame(maxHeight: .infinity)
                .accessibilityAddTraits(.isSearchField)
                .padding(.trailing, text.isEmpty ? 12 : 0)
            if !text.isEmpty {
                SignButton("Clear", .x, across: 18, room: 40) { text = "" }.foregroundStyle(.dim).transition(.fades)
            }
        }
        .frame(minHeight: 42)
        .fixedSize(horizontal: false, vertical: true)
        .background(ground, in: .rect(cornerRadius: 11))
        .overlay {
            RoundedRectangle(cornerRadius: 11).strokeBorder(.highest, lineWidth: 1.5).opacity(focused ? 1 : 0)
                .animation(.turns, value: focused)
        }
        .contentShape(.rect)
        .onTapGesture { focused = true }
    }
}

/// Nothing to show: says why, and what to do about it.
struct Nothing<Actions: View>: View {
    let title: LocalizedStringKey
    let sign: Sign
    let text: LocalizedStringKey?
    @ViewBuilder let actions: Actions

    init(_ title: LocalizedStringKey, _ sign: Sign, _ text: LocalizedStringKey? = nil, @ViewBuilder actions: () -> Actions = { EmptyView() }) {
        (self.title, self.sign, self.text, self.actions) = (title, sign, text, actions())
    }

    var body: some View {
        VStack(spacing: 6) {
            Image(sign: sign).across(34).foregroundStyle(.faint).padding(.bottom, 6).accessibilityHidden(true)
            Text(title).font(.look(19, .title, like: .title3))
            if let text { Text(text).font(.look(15, like: .subheadline)).foregroundStyle(.dim) }
            actions.padding(.top, 12)
        }
        .multilineTextAlignment(.center)
        .padding(28)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .accessibilityElement(children: .contain)
    }
}
