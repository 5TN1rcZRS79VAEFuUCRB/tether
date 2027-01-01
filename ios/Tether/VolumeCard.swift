import SwiftUI

// How loud everybody in a call is.

extension CallPage {
    /// Whose volume is being set, by their tile, and what on the display that's about. With `everybody` else's after that, where they
    /// aren't to be seen.
    struct Asked: Equatable {
        let id: String
        let everybody: Bool
        var beside: CGRect
        /// What was pressed for it, if that's a button.
        var button: ObjectIdentifier?
    }

    func ask(_ first: Tile, everybody: Bool = false, beside: CGRect, button: AnyObject? = nil) {
        withAnimation(.snappy(duration: 0.2)) {
            asked = Asked(id: first.id, everybody: everybody, beside: beside, button: button.map(ObjectIdentifier.init))
        }
    }

    /// The buttons move when the call's others go away, and back again when one of them was pressed just then.
    func moved(_ button: AnyObject, to place: CGRect) {
        guard let asked, asked.button == ObjectIdentifier(button), asked.beside != place else { return }
        withAnimation(.snappy(duration: 0.2)) { self.asked?.beside = place }
    }
}

extension [Tile] {
    /// What can be turned up or down together: this one first, then what else is theirs, as somebody has a voice and a screen they
    /// share. And where nobody else is to be seen, `everybody` after that.
    func sounds(from first: Tile, everybody: Bool = false) -> [Tile] {
        let there = filter { $0.sound && !$0.local }
        let theirs = there.filter { $0.id == first.id } + there.filter { $0.id != first.id && $0.identity == first.identity }
        return everybody ? theirs + there.filter { $0.identity != first.identity } : theirs
    }

    /// None any more, if whoever it was about has left.
    func sounds(_ asked: CallPage.Asked) -> [Tile] {
        first { $0.id == asked.id }.map { sounds(from: $0, everybody: asked.everybody) } ?? []
    }
}

private extension Tile {
    /// What a screen reader calls it.
    var volume: String { "\(screen ? "Stream Volume" : "Volume") for \(owner)" }
}

private func loudSign(_ volume: Double) -> Sign { volume == 0 ? .volumeX : volume <= 1 ? .volume1 : .volume2 }

/// The way to somebody's volume, on their picture or on the screen they share.
struct VolumeButton: View {
    let page: CallPage
    /// If any of it can be heard. The first one is what the button is on.
    let tiles: [Tile]
    var everybody = false
    var side = 34.0
    /// It's easier to hit than it looks.
    var out = EdgeInsets(top: 5, leading: 0, bottom: 5, trailing: 0)
    @Environment(AppModel.self) private var model
    @State private var here = Here()

    /// Where it is, which changes all the time while the pictures move, and nothing is drawn again for it.
    private final class Here { var place = CGRect.zero }

    var body: some View {
        if let first = tiles.first {
            Button { page.ask(first, everybody: everybody, beside: here.place, button: here) } label: {
                Image(sign: loudSign(model.calls.volume(first)))
                    .across(side == 34 ? 18 : 16)
                    .modifier(Chip(side: side))
                    .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { [here, page] in
                        here.place = $0
                        page.moved(here, to: $0)
                    }
                    .padding(out)
                    .contentShape(.rect)
            }
            .buttonStyle(.dims)
            .accessibilityLabel(first.volume)
        }
    }
}

/// How loud somebody's voice plays, and the sound of the screen they share, in one card beside who it's about. A tap anywhere else
/// puts it away.
struct VolumeCard: View {
    let tiles: [Tile]
    let beside: CGRect
    let onDone: () -> Void

    var body: some View {
        ZStack {
            Color.clear
                .contentShape(.rect)
                .ignoresSafeArea()
                .onTapGesture(perform: onDone)
                .accessibilityElement()
                .accessibilityLabel("Close")
                .accessibilityAddTraits(.isButton)
                .accessibilityAction(.default, onDone)
                .accessibilitySortPriority(-1)
            Beside(place: beside) { card }
        }
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.isModal)
        .accessibilityAction(.escape, onDone)
        .onAppear { AccessibilityNotification.ScreenChanged().post() }
    }

    private var card: some View {
        // With many people on a phone that's on its side, there isn't room for all.
        ViewThatFits(in: .vertical) {
            rows
            ScrollView { rows }
        }
        .frame(width: 280)
        .foregroundStyle(.ink)
        .background(.up)
        .clipShape(.rect(cornerRadius: 16))
        .shadow(color: .black.opacity(0.45), radius: 16, y: 5)
    }

    private var rows: some View {
        VStack(spacing: 18) { ForEach(tiles) { VolumeRow(tile: $0) } }.padding(16)
    }

    private struct Beside: Layout {
        let place: CGRect

        func sizeThatFits(proposal: ProposedViewSize, subviews _: Subviews, cache _: inout ()) -> CGSize {
            proposal.replacingUnspecifiedDimensions()
        }

        func placeSubviews(in room: CGRect, proposal _: ProposedViewSize, subviews: Subviews, cache _: inout ()) {
            let place = place.offsetBy(dx: room.minX, dy: room.minY)
            for card in subviews {
                let most = CGSize(width: room.width, height: VolumeCard.most(beside: place, in: room))
                let size = card.sizeThatFits(ProposedViewSize(most))
                card.place(at: VolumeCard.at(beside: place, size, in: room), proposal: ProposedViewSize(size))
            }
        }
    }

    /// Between them, and to the edges of the room there is.
    private static let (gap, edge) = (8.0, 10.0)

    /// How high it can be without covering what it's about, if that leaves enough to see.
    static func most(beside place: CGRect, in room: CGRect) -> Double {
        let free = max(room.maxY - edge - place.maxY - gap, place.minY - gap - room.minY - edge)
        return free < 200 ? room.height - 2 * edge : free
    }

    /// Under it, or over it if there's no room.
    static func at(beside place: CGRect, _ size: CGSize, in room: CGRect) -> CGPoint {
        let (under, over) = (place.maxY + gap, place.minY - gap - size.height)
        let lowest = room.maxY - edge - size.height
        return CGPoint(
            x: max(min(place.midX - size.width / 2, room.maxX - edge - size.width), room.minX + edge),
            y: under <= lowest ? under : over >= room.minY + edge ? over : max(lowest, room.minY + edge)
        )
    }
}

private struct VolumeRow: View {
    let tile: Tile
    @Environment(AppModel.self) private var model

    var body: some View {
        let volume = model.calls.volume(tile), hue = Hues.of(tile.owner)
        let percent = "\(Int((volume * 100).rounded()))%"
        VStack(spacing: 10) {
            HStack(spacing: 10) {
                // Whose screen it is, and that it's one.
                Text(tile.name).foregroundStyle(hue.across).lineLimit(1).truncationMode(.middle).accessibilityHidden(true)
                Spacer(minLength: 0)
                if volume != 1 {
                    Button("Reset") { model.calls.setVolume(tile, 1) }
                        .buttonStyle(.dims)
                        .font(.look(13.5, .semibold))
                        .fixedSize()
                        // Easier to hit than it looks.
                        .padding(12)
                        .contentShape(.rect)
                        .padding(-12)
                }
                Text(percent).monospacedDigit().foregroundStyle(.dim).fixedSize().accessibilityHidden(true)
            }
            .font(.look(15.5, .semibold))
            HStack(spacing: 12) {
                Image(sign: loudSign(volume)).across(20).foregroundStyle(.dim)
                Slider(value: Binding { volume } set: { model.calls.setVolume(tile, $0) }, in: 0...2, step: 0.05)
                    .tint(hue.line)
                    .accessibilityLabel(tile.volume)
                    .accessibilityValue(percent)
                    .accessibilityIdentifier(tile.screen ? "Stream Volume" : "Volume")
            }
        }
    }
}
