import LiveKit
import SwiftUI

struct CallView: View {
    let call: Call
    @Environment(AppModel.self) private var model
    @State private var controls = true
    /// The shared screen or camera on the whole display, if any.
    @State private var fullID: String?
    /// Where the full-screen exit is, on the display.
    @State private var exitFrame = CGRect.null

    private var full: Tile? { fullID.flatMap { id in call.tiles.first { $0.id == id } } }
    private var fullScreen: Bool { full != nil }

    private var calls: Calls { model.calls }
    private var iPad: Bool { UIDevice.current.userInterfaceIdiom == .pad }

    var body: some View {
        let screen = call.tiles.first { $0.screen && !$0.local }
        ZStack {
            Color.black.ignoresSafeArea()
            if let full {
                // The picture fills the display; its buttons keep clear of the edges.
                zoomable(full).ignoresSafeArea().overlay { fullScreenButtons(full) }
            } else {
                VStack(spacing: 8) {
                    header
                    if let screen {
                        // Someone's sharing their screen: it gets the room.
                        sharedScreen(screen)
                        others(than: screen)
                    } else {
                        people
                    }
                    buttons
                }
                .padding(8)
            }
        }
        .environment(\.colorScheme, .dark)
        .statusBarHidden(fullScreen)
        .persistentSystemOverlays(fullScreen ? .hidden : .automatic)
        // Whoever was on the whole display left, or stopped sharing.
        .onChange(of: fullID != nil && full == nil) { _, gone in if gone { setFullScreen(nil) } }
        // In full screen the buttons get out of the way after a moment.
        .task(id: fullScreen && controls) {
            guard fullScreen, controls, (try? await Task.sleep(for: .seconds(3))) != nil else { return }
            withAnimation { controls = false }
        }
        // Typing when the call came up, or on the way back from the chat.
        .onAppear {
            UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
        }
        // Watching someone doesn't count as using the iPhone.
        .onChange(of: call.tiles.contains { !$0.local && $0.video != nil }, initial: true) { _, watching in
            UIApplication.shared.isIdleTimerDisabled = watching
        }
        .onDisappear {
            UIApplication.shared.isIdleTimerDisabled = false
            if fullScreen { setFullScreen(nil) }
        }
    }

    private var header: some View {
        ZStack {
            VStack {
                Text(call.title).font(.headline).lineLimit(1)
                if let status = call.status { Text(status).font(.subheadline).foregroundStyle(.secondary) }
            }
            .padding(.horizontal, 56)
            HStack {
                // Only what's in the label takes taps, so the room around the icon is too.
                Button { call.hidden = true } label: {
                    Image(systemName: "chevron.down").font(.title2).frame(width: 44, height: 44).contentShape(.rect)
                }
                .accessibilityLabel("Back to Chat")
                Spacer()
            }
        }
        .foregroundStyle(.white)
    }

    private func sharedScreen(_ screen: Tile) -> some View {
        zoomable(screen)
            .overlay(alignment: .topTrailing) { fullScreenButton(screen) }
            .overlay(alignment: .topLeading) { VolumeButton(tile: screen).padding(8) }
    }

    /// A shared screen or camera that can be zoomed into; in full screen a
    /// tap shows or hides the buttons.
    private func zoomable(_ tile: Tile) -> some View {
        Zoomable { place, _ in
            guard fullScreen else { return }
            // The picture can get a tap meant for the exit; it sits lower under
            // the notch on an upright picture than on a sideways one.
            if exitFrame.insetBy(dx: -24, dy: -24).contains(place) {
                setFullScreen(nil)
            } else {
                withAnimation { controls.toggle() }
            }
        } onSwipeDown: {
            if fullScreen { setFullScreen(nil) }
        } content: {
            // The video would keep the touches to itself.
            TileView(tile: tile, fit: true, label: controls || !fullScreen).allowsHitTesting(false)
        }
    }

    /// Puts a shared screen, or someone's camera, on the whole display.
    private func fullScreenButton(_ tile: Tile, small: Bool = false) -> some View {
        Button { setFullScreen(tile) } label: {
            Image(systemName: "arrow.up.left.and.arrow.down.right")
                .font(small ? .footnote : .body)
                .frame(width: small ? 30 : 38, height: small ? 30 : 38)
                .background(.black.opacity(0.55), in: .circle)
                .foregroundStyle(.white)
                .padding(small ? 4 : 8)
                .contentShape(.rect)
        }
        .accessibilityLabel(tile.screen ? "Full Screen" : "Full Screen for \(tile.name)")
    }

    /// The way out is always there; it only gets out of the way a little.
    private func fullScreenButtons(_ tile: Tile) -> some View {
        VStack {
            HStack {
                if controls { VolumeButton(tile: tile) }
                Spacer()
                Button { setFullScreen(nil) } label: {
                    // The same size either way: a tap as it fades still lands.
                    HStack {
                        Image(systemName: "arrow.down.right.and.arrow.up.left")
                        Text("Exit Full Screen")
                    }
                    .padding(.horizontal, 14)
                    .frame(minWidth: 48, minHeight: 48)
                    .background(.black.opacity(0.6), in: .capsule)
                    .foregroundStyle(.white)
                    .contentShape(.rect)
                }
                .accessibilityLabel("Exit Full Screen")
                .opacity(controls ? 1 : 0.5)
                .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { exitFrame = $0 }
            }
            Spacer()
        }
        .padding(16)
    }

    private func others(than screen: Tile) -> some View {
        ScrollView(.horizontal) {
            HStack {
                ForEach(call.tiles.filter { $0.id != screen.id }) { tile in
                    TileView(tile: tile)
                        .overlay(alignment: .topLeading) { VolumeButton(tile: tile).padding(4) }
                        // Someone's camera can have the whole display too.
                        .overlay(alignment: .topTrailing) { if !tile.local { fullScreenButton(tile, small: true) } }
                        .frame(width: 150)
                }
            }
        }
        .frame(height: 110)
    }

    @ViewBuilder
    private var people: some View {
        let others = call.tiles.filter { !$0.local }
        let me = call.tiles.first { $0.local }
        if let me, others.count == 1 {
            // Just the two of you: them on the whole screen, you in the corner.
            TileView(tile: others[0], fit: true)
                .overlay(alignment: .topLeading) { VolumeButton(tile: others[0]).padding(8) }
                .overlay(alignment: .bottomTrailing) {
                    if others[0].video != nil { fullScreenButton(others[0]) }
                }
                .overlay(alignment: .topTrailing) {
                    TileView(tile: me, small: true).frame(width: 100, height: 150).padding(12)
                }
        } else {
            let columns = max(1, Int(Double(call.tiles.count).squareRoot().rounded(.up)))
            Grid {
                ForEach(Array(stride(from: 0, to: call.tiles.count, by: columns)), id: \.self) { start in
                    GridRow {
                        ForEach(call.tiles[start..<min(start + columns, call.tiles.count)]) { tile in
                            TileView(tile: tile)
                                .overlay(alignment: .topLeading) { VolumeButton(tile: tile).padding(8) }
                                .overlay(alignment: .topTrailing) {
                                    if !tile.local, tile.video != nil { fullScreenButton(tile, small: true) }
                                }
                        }
                    }
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    private var buttons: some View {
        HStack {
            button(call.microphone ? "Mute" : "Unmute", call.microphone ? "mic.fill" : "mic.slash.fill", on: call.microphone, calls.toggleMicrophone)
            button(call.deafened ? "Undeafen" : "Deafen", "headphones", on: !call.deafened, slashed: call.deafened, calls.toggleDeafened)
            button(call.camera ? "Turn Camera Off" : "Turn Camera On", call.camera ? "video.fill" : "video.slash.fill", on: call.camera, calls.toggleCamera)
            if call.camera { button("Switch Camera", "arrow.triangle.2.circlepath.camera.fill", on: false, calls.switchCamera) }
            // An iPad has no earpiece.
            if !iPad { button(call.speaker ? "Use Earpiece" : "Use Speaker", call.speaker ? "speaker.wave.3.fill" : "speaker.fill", on: call.speaker, calls.toggleSpeaker) }
            button("Hang Up", "phone.down.fill", on: true, color: .red, calls.hangUp)
        }
        .frame(maxWidth: 480)
        .padding(.vertical, 12)
    }

    private var crowded: Bool { call.camera && !iPad }

    /// `slashed` crosses the icon out, for symbols with no crossed-out form.
    private func button(_ label: String, _ icon: String, on: Bool, color: Color? = nil, slashed: Bool = false, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: icon)
                .font(.title2)
                .overlay {
                    // A gap cut either side of the line, as the system's slashed symbols have.
                    if slashed { Capsule().frame(width: 6, height: 32).rotationEffect(.degrees(-45)).blendMode(.destinationOut) }
                }
                .compositingGroup()
                .overlay {
                    if slashed { Capsule().frame(width: 2.2, height: 30).rotationEffect(.degrees(-45)) }
                }
                // Six buttons don't fit the smaller iPhones at full size.
                .frame(width: crowded ? 50 : 58, height: crowded ? 50 : 58)
                .background(color ?? (on ? .white : .white.opacity(0.2)), in: .circle)
                .foregroundStyle(color != nil || !on ? .white : .black)
        }
        .accessibilityLabel(label)
        .frame(maxWidth: .infinity)
    }

    /// Puts `tile` (or with `nil`, nothing) on the whole display, turning
    /// the iPhone to suit the picture even with rotation locked.
    private func setFullScreen(_ tile: Tile?) {
        fullID = tile?.id
        controls = true
        // An iPad shows it well either way up.
        if iPad { return }
        let size = tile?.video?.dimensions
        let wide = size.map { $0.width >= $0.height } ?? (tile?.screen ?? false)
        let scene = UIApplication.shared.connectedScenes.first as? UIWindowScene
        scene?.requestGeometryUpdate(.iOS(interfaceOrientations: tile != nil && wide ? .landscape : .portrait)) { _ in }
    }
}

/// The bar over the app while a call goes on behind it.
struct CallBar: View {
    let call: Call

    var body: some View {
        Button { call.hidden = false } label: {
            HStack {
                Image(systemName: "phone.fill")
                Text("On a call with \(call.title)").lineLimit(1)
                Spacer()
                Text("Return").bold()
            }
            .font(.subheadline)
            .padding(.horizontal)
            .padding(.vertical, 10)
            .background(Color(red: 0.1, green: 0.45, blue: 0.2))
            .foregroundStyle(.white)
        }
        .accessibilityLabel("Return to Call")
    }
}

private struct TileView: View {
    let tile: Tile
    var fit = false
    var small = false
    var label = true
    @Environment(AppModel.self) private var model

    var body: some View {
        ZStack {
            // The little one stands out from the one it sits on.
            Color(white: small ? 0.28 : 0.15)
            if let video = tile.video, !tile.undecryptable {
                SwiftUIVideoView(video, layoutMode: fit ? .fit : .fill, mirrorMode: tile.local && !tile.screen ? .auto : .off)
            } else {
                Avatar(name: tile.name, size: small ? 40 : 72, picture: model.picture(tile.userId))
            }
        }
        .overlay(alignment: .bottomLeading) {
            if label {
                HStack(spacing: 4) {
                    if tile.muted, !tile.screen { Image(systemName: "mic.slash.fill").accessibilityLabel("Muted") }
                    Text(tile.name).lineLimit(1)
                    if let trouble = tile.trouble, !small { Text(trouble).foregroundStyle(.yellow).lineLimit(1) }
                }
                .font(.caption)
                .padding(.horizontal, 6)
                .padding(.vertical, 3)
                .background(.black.opacity(0.5), in: .rect(cornerRadius: 6))
                .foregroundStyle(.white)
                .padding(8)
            }
        }
        .overlay(alignment: .top) {
            if tile.undecryptable {
                Text("Can't decrypt").font(.caption).padding(6).background(.red, in: .rect(cornerRadius: 6)).padding(8)
            }
        }
        .clipShape(.rect(cornerRadius: 12))
    }
}

/// How loud someone's voice, or their shared screen's sound, plays.
private struct VolumeButton: View {
    let tile: Tile
    @Environment(AppModel.self) private var model
    @State private var open = false

    var body: some View {
        if tile.sound {
            let volume = model.calls.volume(tile)
            let title = tile.screen ? "Stream Volume" : "Volume"
            Button { open = true } label: {
                Image(systemName: volume == 0 ? "speaker.slash.fill" : volume <= 1 ? "speaker.wave.1.fill" : "speaker.wave.3.fill")
                    .font(.footnote)
                    .frame(width: 34, height: 34)
                    .background(.black.opacity(0.55), in: .circle)
                    .foregroundStyle(.white)
            }
            .accessibilityLabel("\(title) for \(tile.name)")
            .popover(isPresented: $open) {
                VStack {
                    Text("\(title): \(Int((volume * 100).rounded()))%").monospacedDigit()
                    Slider(value: Binding { volume } set: { model.calls.setVolume(tile, $0) }, in: 0...2, step: 0.05)
                    Button("Reset") { model.calls.setVolume(tile, 1) }
                }
                .padding()
                .frame(width: 260)
                .presentationCompactAdaptation(.popover)
            }
        }
    }
}

/// Pinch or double-tap to zoom, drag to look around, tap for the buttons,
/// swipe down (when not zoomed in) to leave.
struct Zoomable<Content: View>: View {
    /// With where on the display, and the size of the area.
    let onTap: (CGPoint, CGSize) -> Void
    let onSwipeDown: () -> Void
    @ViewBuilder let content: Content
    @State private var scale = 1.0
    @State private var offset = CGSize.zero
    @GestureState private var pinch = 1.0
    @GestureState private var drag = CGSize.zero

    var body: some View {
        GeometryReader { area in
            let zoom = min(max(scale * pinch, 1), 8)
            content
                .frame(width: area.size.width, height: area.size.height)
                .scaleEffect(zoom)
                .offset(within(area.size, zoom, drag))
                .contentShape(.rect)
                .gesture(
                    MagnifyGesture().updating($pinch) { value, pinch, _ in pinch = value.magnification }
                        .onEnded { value in
                            scale = min(max(scale * value.magnification, 1), 8)
                            offset = within(area.size, scale, .zero)
                        }
                        .simultaneously(with: DragGesture().updating($drag) { value, drag, _ in drag = value.translation }
                            .onEnded {
                                let (across, down) = ($0.translation.width, $0.translation.height)
                                if scale == 1, down > 80, down > abs(across) * 2 { return onSwipeDown() }
                                offset = within(area.size, scale, $0.translation)
                            })
                )
                .onTapGesture(count: 2) {
                    withAnimation {
                        scale = scale > 1 ? 1 : 2.5
                        offset = .zero
                    }
                }
                .onTapGesture(coordinateSpace: .global) { onTap($0, area.size) }
        }
        .clipped()
    }

    /// Kept within the picture's edges.
    private func within(_ size: CGSize, _ zoom: Double, _ drag: CGSize) -> CGSize {
        let (x, y) = (size.width * (zoom - 1) / 2, size.height * (zoom - 1) / 2)
        return CGSize(
            width: min(max(offset.width + drag.width, -x), x),
            height: min(max(offset.height + drag.height, -y), y)
        )
    }
}
