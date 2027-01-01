import SwiftUI

// A video call: whoever has a camera on fills the display, together with the others. This is what's beside their pictures
// and on them; the pictures themselves are there in every way (Everybody.swift). (Android's page is ui/CallPictures.kt.)

extension Everybody {
    private var motion: StageMotion { page.pictures }

    /// The line, what's dark behind the words and the buttons, and those words.
    @ViewBuilder
    func aroundPictures(_ now: Now) -> some View {
        Group {
            line(now) { $0.drawBetween($1, ground: .ground) }.zIndex(2)
            Shades(display: page.display, above: around.head + around.notes, below: around.foot, shown: !quiet).zIndex(3)
            line(now) { if page.way == .pictures { $0.drawShine($1) } }.zIndex(3.5)
            line(now) { $0.drawSmall($1, ground: .ground) }.zIndex(6)
            over(now).modifier(Centred(display: page.display, size: now.size)).zIndex(7)
        }
        .transition(.leaves)
    }

    /// The line, or a part of it.
    private func line(_ now: Now, _ draw: @escaping @MainActor (Stage, GraphicsContext) -> Void) -> some View {
        StageLine(motion: motion, display: page.display, size: now.size, draw: draw).modifier(Centred(display: page.display, size: now.size))
    }

    /// Words and signs on the pictures. They come after everybody has.
    private func over(_ now: Now) -> some View {
        ZStack(alignment: .topLeading) {
            ForEach(now.everybody + left) { one in
                // Each kind has places of its own for them.
                if let pane = one.pane { on(one, pane).id(pane.kind).transition(.words) }
            }
            if let screen = now.screen, now.places?.screen?.kind == .filling { screenButtons(screen, now).transition(.words) }
            if let mate = now.called {
                // In a group it's the group first, and then whoever comes.
                Waiting(mate: mate).padding(.top, now.calledAt.maxY + 12).allowsHitTesting(false).id(mate.id).transition(.fades)
            }
        }
        .modifier(AfterThem(motion: motion))
    }

    private func on(_ one: One, _ pane: CallPane) -> some View {
        let (mate, now) = (one.mate, one.now)
        let sounds = one.leaves ? [mate.tile].compactMap { $0 } : sounds(mate.id)
        return ZStack(alignment: .topLeading) {
            if !mate.you || !now.waits {
                MatesName(
                    motion: motion, mate: mate, place: NamePlace(
                        kind: pane.kind, place: .zero, wide: pane.width, display: now.size, left: around.clear.leading,
                        right: around.clear.trailing, head: now.above, low: 0, cornered: page.right && !page.low
                    ), named: !(call.dm && !now.choice), quiet: quiet, page: page, sounds: pane.kind == .whole ? sounds : [],
                    onLarge: now.choice && !mate.you ? { large(mate, pane.kind) } : nil
                )
            }
            if pane.kind == .filling, !mate.you {
                OnTheirPicture(motion: motion, id: mate.id, page: page, sounds: sounds, quiet: quiet, above: now.above, left: around.clear.leading)
            }
            if mate.you {
                AtStage(motion: motion, id: mate.id) { here in
                    OnYourPicture(
                        mate: mate, place: here.place, kind: pane.kind, turns: !quiet && now.shapes[mate.eye] != nil, above: now.above,
                        below: now.below, onTurn: onTurn
                    )
                    .opacity(here.there)
                }
            }
        }
        .allowsHitTesting(!one.leaves)
    }

    /// Not under the call's buttons, however far down the screen goes.
    private func screenButtons(_ screen: Tile, _ now: Now) -> some View {
        AtStage(motion: motion, id: CallPage.shared) { pane in
            // Both have some room round them already.
            HStack(spacing: 3) {
                VolumeButton(page: page, tiles: call.tiles.sounds(from: screen))
                FullScreenButton { onFull(screen) }
            }
            .padding(.trailing, now.size.width - pane.place.maxX + 3)
            .padding(.bottom, max(now.size.height - pane.place.maxY, now.below) + 3)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomTrailing)
            .opacity(pane.there)
        }
        .dynamicTypeSize(...CallView.fits)
        .opacity(quiet ? 0 : 1)
        .allowsHitTesting(!quiet)
        .leftOut(while: quiet)
        .animation(.easeInOut(duration: 0.2), value: quiet)
    }
}

// MARK: - On the stage

/// Something that goes along with somebody's picture.
private struct AtStage<Content: View>: View {
    let motion: StageMotion
    let id: String
    @ViewBuilder let content: (Stage.Pane) -> Content

    var body: some View {
        let places = motion.places
        if let pane = motion.stage.pane(id) { content(pane).animation(nil, value: places) }
    }
}

/// On the pictures or beside them: when those have just come from elsewhere, it comes after them.
private struct AfterThem: ViewModifier {
    let motion: StageMotion

    func body(content: Content) -> some View {
        let places = motion.places
        content.opacity(places >= 0 ? motion.stage.beside : 1)
    }
}

private struct StageLine: View {
    let motion: StageMotion
    let display: Display
    let size: CGSize
    let draw: @MainActor (Stage, GraphicsContext) -> Void

    var body: some View {
        // It's drawn again when that's another number.
        let picture = motion.pictures
        Drawing(display: display, size: size) { [stage = motion.stage] in if picture >= 0 { draw(stage, $0) } }
    }
}

/// Dark behind what's over the pictures, so it can be read whatever is under it.
private struct Shades: View {
    let display: Display
    let above: Double
    let below: Double
    let shown: Bool
    private static let dark = Color(red: 14 / 255, green: 15 / 255, blue: 18 / 255)

    var body: some View {
        let places = display.places
        VStack(spacing: 0) {
            shade([(0, 0.78), (0.55, 0.48), (1, 0)]).frame(height: above + 30)
            Spacer(minLength: 0)
            shade([(0, 0), (0.45, 0.6), (1, 0.86)]).frame(height: below + 56)
        }
        // At the edges of the display, also while that turns.
        .frame(width: display.seen.width, height: display.seen.height)
        .animation(nil, value: places)
        .opacity(shown ? 1 : 0)
        .animation(.easeInOut(duration: 0.3), value: shown)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }

    private func shade(_ stops: [(at: Double, there: Double)]) -> LinearGradient {
        LinearGradient(stops: stops.map { .init(color: Self.dark.opacity($0.there), location: $0.at) }, startPoint: .top, endPoint: .bottom)
    }
}

// MARK: - Over the pictures

extension View {
    /// Something on a picture: dark, so it can be read whatever is under it.
    func onPicture(_ round: CGFloat = 10) -> some View { background(.side.opacity(0.82), in: .rect(cornerRadius: round)) }
}

/// Nobody hears you, or you hear nobody.
private struct SilentSign: View {
    let mate: CallMate
    var round = false

    var body: some View {
        Image(sign: mate.deafened ? .headphoneOff : .micOff).across(round ? 14 : 15).foregroundStyle(.ink).frame(width: 24, height: 24)
            .onPicture(round ? 12 : 8)
            .accessibilityHidden(true)
    }
}

/// The way to the other camera, in the middle of what a thumb needs.
private struct TurnSign: View {
    var body: some View {
        Image(sign: .switchCamera).across(17).foregroundStyle(.ink).frame(width: 32, height: 32).onPicture().frame(width: 46, height: 46)
            .contentShape(.rect)
    }
}

/// That nobody hears you, and the way to your other camera, on your own picture. A finger that takes that may begin on them:
/// they're only drawn here.
struct OnYourPicture: View {
    let mate: CallMate
    /// Where it is just now.
    let place: CGRect
    let kind: PaneKind
    /// There's another camera to turn to.
    let turns: Bool
    var above = 0.0
    var below = 0.0
    let onTurn: () -> Void

    var body: some View {
        ZStack(alignment: .topLeading) {
            // A face isn't covered by it. Among others, it's said beside your name.
            if mate.muted || mate.deafened, kind == .small || kind == .round {
                SilentSign(mate: mate, round: kind == .round)
                    .position(x: place.minX + (kind == .round ? 7 : 18), y: kind == .round ? place.maxY - 9 : place.minY + 18)
            }
            if turns, let turn = turning(kind, place, above: above, below: below) {
                TurnSign()
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel("Switch Camera")
                    .accessibilityAddTraits(.isButton)
                    .accessibilityAction { onTurn() }
                    .position(x: turn.midX, y: turn.midY)
                    .transition(.opacity)
            }
        }
        .animation(.easeInOut(duration: 0.2), value: turns)
        .animation(.easeInOut(duration: 0.2), value: below)
        .allowsHitTesting(false)
    }
}

/// How loud they are, where your own picture has the way to your other camera. A finger that stays on them does the same, but nobody
/// knows.
private struct OnTheirPicture: View {
    let motion: StageMotion
    let id: String
    let page: CallPage
    let sounds: [Tile]
    let quiet: Bool
    let above: Double
    let left: Double

    var body: some View {
        AtStage(motion: motion, id: id) { pane in
            let place = loudness(pane.place, above: above, left: left, small: motion.small)
            VolumeButton(page: page, tiles: sounds, side: 32, out: EdgeInsets(top: 7, leading: 7, bottom: 7, trailing: 7))
                .position(x: place.midX, y: place.midY)
                .opacity(pane.there)
        }
        .opacity(quiet ? 0 : 1)
        .allowsHitTesting(!quiet)
        .animation(.easeInOut(duration: 0.2), value: quiet)
        .accessibilityHidden(true)
    }
}

private extension StageMotion {
    /// Where those are who lie over the others.
    var small: [CGRect] { stage.panes.filter { $0.kind == .small || $0.kind == .round }.map(\.home) }
}

private extension AnyTransition {
    /// On its way out it takes no more taps: they're for what's under it, which brings it back.
    static var lets: AnyTransition { .modifier(active: Fading(gone: true), identity: Fading(gone: false)) }

    /// What's on somebody's picture comes once that's nearly there, and goes quickly.
    static var words: AnyTransition {
        .asymmetric(insertion: lets.animation(.easeOut(duration: 0.25).delay(0.16)), removal: lets.animation(.easeOut(duration: 0.15)))
    }

    struct Fading: ViewModifier {
        let gone: Bool

        func body(content: Content) -> some View { content.opacity(gone ? 0 : 1).allowsHitTesting(!gone) }
    }
}

/// Somebody's name on their picture, or under it when it's a small round one; and what else there is to say about them.
private struct MatesName: View {
    let motion: StageMotion
    let mate: CallMate
    /// But for where the picture is just now.
    let place: NamePlace
    /// Whose picture it is doesn't go without saying.
    let named: Bool
    let quiet: Bool
    let page: CallPage
    /// What of them can be turned up or down, if that's beside their name.
    let sounds: [Tile]
    /// Make them large, or show everybody again.
    let onLarge: (() -> Void)?

    private var sign: Sign? { mate.deafened ? .headphoneOff : mate.muted ? .micOff : nil }
    private var names: Bool { named && !quiet }
    private var shown: Bool { names || sign != nil || mate.said != nil }
    private var loud: Bool { !sounds.isEmpty && !quiet }

    var body: some View {
        if let most = place.most {
            AtStage(motion: motion, id: mate.id) { pane in
                // It's easier to hit than it looks.
                let out = place.tiny || onLarge == nil && sounds.isEmpty ? 0 : 8.0
                PutName(place: here(pane), most: most, out: out) {
                    if shown || loud {
                        HStack(spacing: 0) {
                            if shown { chip(EdgeInsets(top: out, leading: out, bottom: out, trailing: loud ? 3 : out)) }
                            if loud {
                                let round = EdgeInsets(top: out, leading: shown ? 3 : out, bottom: out, trailing: out)
                                VolumeButton(page: page, tiles: sounds, side: 32, out: round).transition(.lets)
                            }
                        }
                        .transition(.lets)
                    }
                }
                .opacity(pane.there)
            }
            .animation(.easeInOut(duration: 0.25), value: quiet)
            .animation(.easeInOut(duration: 0.25), value: shown)
            .animation(.easeInOut(duration: 0.25), value: loud)
            .accessibilityHidden(true)
        }
    }

    private func here(_ pane: Stage.Pane) -> NamePlace {
        NamePlace(
            kind: place.kind, place: pane.place, wide: place.wide, display: place.display, left: place.left, right: place.right,
            head: place.head, low: motion.stage.low, cornered: place.cornered, small: motion.small
        )
    }

    private func chip(_ out: EdgeInsets) -> some View {
        Button { onLarge?() } label: {
            words.padding(.horizontal, place.tiny ? 5 : 10).frame(minHeight: place.tiny ? 21 : 32).onPicture(place.tiny ? 7 : 10).padding(out)
                .contentShape(.rect)
        }
        .buttonStyle(.dims)
        .allowsHitTesting(onLarge != nil && !quiet)
    }

    private var words: some View {
        let tiny = place.tiny
        let across = tiny ? 12.0 : 15
        let broken = mate.tile?.undecryptable == true
        return HStack(spacing: tiny ? 4 : 6) {
            if names { Text(mate.name).foregroundStyle(mate.hue.pale) }
            if names, mate.sharing, !tiny { Image(sign: .monitorUp).across(across) }
            if let sign { Image(sign: sign).across(across) }
            if let said = mate.said {
                Group {
                    Image(sign: broken ? .circleAlert : .triangleAlert).across(across)
                    if !tiny { Text(said) }
                }
                .foregroundStyle(broken ? .bad : .warned)
            }
            if names, onLarge != nil, !tiny {
                Image(sign: place.kind == .whole ? .minimize2 : .maximize2).across(across).foregroundStyle(.ink.opacity(0.8))
            }
        }
        .lineLimit(1)
        .font(.look(tiny ? 12 : 13.5, .semibold, like: tiny ? .caption : .subheadline))
        .foregroundStyle(mate.hue.after)
        // Any larger, and it covers who it's about.
        .dynamicTypeSize(...CallView.fits)
    }
}

/// Puts somebody's name where it belongs, by how large it is; `out` is what's round it for a finger.
private struct PutName: Layout {
    let place: NamePlace
    let most: Double
    let out: Double

    func sizeThatFits(proposal: ProposedViewSize, subviews _: Subviews, cache _: inout ()) -> CGSize { proposal.replacingUnspecifiedDimensions() }

    func placeSubviews(in bounds: CGRect, proposal _: ProposedViewSize, subviews: Subviews, cache _: inout ()) {
        let room = ProposedViewSize(width: most + 2 * out, height: nil)
        for view in subviews {
            let size = view.sizeThatFits(room)
            let at = place.at(CGSize(width: size.width - 2 * out, height: size.height - 2 * out))
            view.place(at: CGPoint(x: bounds.minX + at.x - out, y: bounds.minY + at.y - out), proposal: room)
        }
    }
}

/// Whom you're calling, while you see yourself: under their face.
private struct Waiting: View {
    let mate: CallMate

    var body: some View {
        VStack(spacing: 4) {
            Text(mate.name).font(.look(25, .bold, like: .title2)).multilineTextAlignment(.center).lineLimit(2)
            if let said = mate.said { Text(said).font(.look(16, like: .callout)).multilineTextAlignment(.center).transition(.fades) }
        }
        .foregroundStyle(.ink)
        .padding(.horizontal, 28)
        .frame(maxWidth: .infinity)
        .dynamicTypeSize(...DynamicTypeSize.accessibility1)
        .accessibilityElement(children: .combine)
    }
}
