import SwiftUI

/// Over the box somebody writes in: who or what they may mean. It's as high as there's room for, and scrolls then, but for its
/// `last` row, which is always there to see. Without room for any of it there's nothing.
struct Meant<Rows: View, Last: View>: View {
    static var row: CGFloat { 44 }
    private let (rows, last): (Rows, Last)

    init(@ViewBuilder rows: () -> Rows, @ViewBuilder last: () -> Last = { EmptyView() }) { (self.rows, self.last) = (rows(), last()) }

    var body: some View {
        ViewThatFits(in: .vertical) {
            VStack(spacing: 0) {
                rows
                last
            }
            VStack(spacing: 0) {
                ScrollView { VStack(spacing: 0) { rows } }.frame(minHeight: Self.row, idealHeight: Self.row)
                last
            }
            Color.clear.frame(height: 0)
        }
        .background(.higher, in: .rect(cornerRadius: 14))
        .clipShape(.rect(cornerRadius: 14))
    }
}

/// One of them.
struct MeantRow<Words: View>: View {
    let onChoose: () -> Void
    @ViewBuilder let words: Words

    var body: some View {
        Button(action: onChoose) {
            HStack(spacing: 10) { words }
                .padding(.horizontal, 10)
                .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                .contentShape(.rect)
        }
        .buttonStyle(.dims)
        // Those that go aren't in the way of those that stay.
        .transition(.identity)
    }
}

/// The emojis that the name being written could be of, yours first, and the way to a new one of that name.
struct Offers: View {
    let those: [OfferedEmoji]
    let onChoose: (OfferedEmoji) -> Void
    let onNew: () -> Void
    @Environment(AppModel.self) private var model
    /// Larger with larger letters, as far as a row has room for it.
    @ScaledMetric(relativeTo: .body) private var large: CGFloat = 28
    private var side: CGFloat { min(large, 40) }

    var body: some View {
        Meant {
            ForEach(those, id: \.text) { one in
                MeantRow { onChoose(one) } words: {
                    if let made = one.custom { Emoji(model.emojis.look(made.id), side) } else {
                        Text(one.text).font(.system(size: side * 0.79)).frame(width: side, height: side).accessibilityHidden(true)
                    }
                    Text(one.name).font(.look(16, .medium)).foregroundStyle(.ink).lineLimit(1)
                        .accessibilityLabel(one.name.replacing("_", with: " "))
                    Spacer(minLength: 0)
                    if one.custom != nil { Text("Yours").font(.look(13, like: .footnote)).foregroundStyle(.dim) }
                }
            }
        } last: {
            Rectangle().fill(.highest).frame(height: 1)
            MeantRow(onChoose: onNew) {
                Image(sign: .plus).across(18).frame(width: side, height: side).background(.highest, in: .rect(cornerRadius: 8))
                Text("New Emoji…").font(.look(16, .medium)).lineLimit(1)
            }
            .foregroundStyle(.dim)
        }
    }
}

/// The same in a row of the chat, over the box its message is changed in. They come out from behind that and go back there.
/// The row gets higher and lower with every bit of it, so that what's written stays where it is.
struct OffersInRow: View {
    let those: [OfferedEmoji]
    /// How high what's under them is.
    let under: CGFloat
    let onChoose: (OfferedEmoji) -> Void
    let onNew: () -> Void
    @Environment(\.inRow) private var row
    /// Those that show, also while they go.
    @State private var shown: [OfferedEmoji] = []
    @State private var high: CGFloat = 0
    /// So much of that is out.
    @State private var out: CGFloat = 0
    /// They come or go, rather than getting more or fewer.
    @State private var slides = true

    var body: some View {
        let edge: Alignment = slides ? .top : .bottom
        return ZStack {
            if !shown.isEmpty {
                Offers(those: shown, onChoose: onChoose, onNew: onNew)
                    .padding(.bottom, 6)
                    .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { now in
                        high = now
                        if !those.isEmpty { move(to: now) }
                    }
                    // All of the row is to be in sight, with a bit of room around it.
                    .frame(height: row.map { max(0, $0.window - under - 16) }, alignment: edge)
            }
        }
        .modifier(Out(high: out, edge: edge))
        .onChange(of: those) {
            slides = shown.isEmpty || those.isEmpty
            if !those.isEmpty { shown = those }
            move(to: those.isEmpty ? 0 : high)
        }
    }

    private func move(to there: CGFloat) {
        guard there != out else { return }
        row?.rises()
        withAnimation(.box) { out = there } completion: { if out == 0 { (shown, high) = ([], 0) } }
    }

    /// Really as high as that at every moment, for what's around it as well. A frame alone counts as what it's going to be.
    private struct Out: ViewModifier, Animatable {
        var high: CGFloat
        let edge: Alignment
        var animatableData: CGFloat {
            get { high }
            set { high = newValue }
        }

        func body(content: Content) -> some View { content.frame(height: max(0, high), alignment: edge).clipped() }
    }
}

extension OfferedEmoji {
    /// Older systems don't have the newest ones.
    var canBeDrawn: Bool { custom != nil || text.isDrawnAsEmoji }
}

extension String {
    /// This system has a picture of it, of all of it together.
    var isDrawnAsEmoji: Bool {
        let line = CTLineCreateWithAttributedString(NSAttributedString(string: self, attributes: [.font: UIFont.systemFont(ofSize: 20)]))
        guard let runs = CTLineGetGlyphRuns(line) as? [CTRun], runs.count == 1, CTRunGetGlyphCount(runs[0]) == 1 else { return false }
        let font = (CTRunGetAttributes(runs[0]) as NSDictionary)[kCTFontAttributeName] as? UIFont
        return font?.fontName.contains("Emoji") == true
    }
}
