import AVFoundation
import AVKit
import LiveKit
import SwiftUI

/// The call itself: everybody on one line that ends with you, or the screen somebody shares with the line under it.
struct CallView: View {
    let call: Call
    @Environment(AppModel.self) private var model
    @Environment(\.accessibilityVoiceOverEnabled) private var voiceOver
    @Environment(\.verticalSizeClass) private var high
    @State private var controls = true
    /// The shared screen or camera on the whole display, if any.
    @State private var fullID: String?
    /// Where the full-screen exit is, on the display.
    @State private var exitFrame = CGRect.null
    /// With both cameras on, and theirs on the whole display: you large, them in the corner.
    @State private var swapped = false
    /// The corner of the small picture.
    @State private var corner = Corner()
    @State private var exitHeight: CGFloat = 0
    @State private var buttonsHeight: CGFloat = 0
    /// With a headset or a car there's more to choose from than the speaker or
    /// not: the sign of what the sound comes out of then.
    @State private var output: Sign?

    /// The largest text that fits in the buttons and on the pictures.
    static let fits = DynamicTypeSize.xxxLarge

    private var full: Tile? { fullID.flatMap { id in call.tiles.first { $0.id == id } } }
    private var fullScreen: Bool { full != nil }

    private var calls: Calls { model.calls }
    private var iPad: Bool { UIDevice.current.userInterfaceIdiom == .pad }
    private var hue: Hue { Hues.of(call.title) }

    private var others: [Tile] { call.tiles.filter { !$0.local } }
    private var me: Tile? { call.tiles.first { $0.local && !$0.screen } }

    /// With a picture on the whole display, the buttons get out of the way after a
    /// moment; not for someone who has them read out.
    private var hideable: Bool { fullScreen && !voiceOver }

    /// Using a button, or bringing them back, starts the moment over.
    private struct Moment: Equatable {
        let hideable, controls, microphone, camera, speaker, deafened: Bool
    }

    private var moment: Moment {
        Moment(
            hideable: hideable, controls: controls, microphone: call.microphone, camera: call.camera, speaker: call.speaker,
            deafened: call.deafened
        )
    }

    var body: some View {
        ZStack {
            (fullScreen ? Color.black : .ground).ignoresSafeArea()
            if let full {
                fullDisplay(full)
            } else {
                VStack(spacing: 0) {
                    head
                    notes
                    if let screen = others.first(where: \.screen) {
                        // It gets the room.
                        sharedScreen(screen)
                        // On a phone that's on its side there's none left for anything else.
                        if high != .compact { CallLine(call: call, strip: true, onFull: setFullScreen).frame(height: 122) }
                    } else {
                        CallLine(call: call, onFull: setFullScreen)
                    }
                    buttons(captions: high != .compact)
                }
            }
        }
        .overlay(alignment: .bottomLeading) { if fullScreen, !controls, !call.microphone { mutedMark } }
        .statusBarHidden(fullScreen)
        .persistentSystemOverlays(fullScreen ? .hidden : .automatic)
        // Whoever was on the whole display left, or stopped sharing.
        .onChange(of: fullID != nil && full == nil) { _, gone in if gone { setFullScreen(nil) } }
        .task(id: moment) {
            guard hideable, controls, (try? await Task.sleep(for: .seconds(3))) != nil else { return }
            withAnimation { controls = false }
        }
        .onAppear {
            // Typing when the call came up, or on the way back from the chat.
            UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
            output = Self.findOutput()
        }
        .onReceive(NotificationCenter.default.publisher(for: AVAudioSession.routeChangeNotification).receive(on: DispatchQueue.main)) { _ in
            output = Self.findOutput()
        }
        // Watching someone doesn't count as using the iPhone.
        .onChange(of: call.tiles.contains { !$0.local && $0.video != nil }, initial: true) { _, watching in
            Awake.stay(watching, for: ObjectIdentifier(call))
        }
        .onDisappear {
            Awake.stay(false, for: ObjectIdentifier(call))
            if fullScreen { setFullScreen(nil) }
        }
    }

    // MARK: Around the line

    private var head: some View {
        HStack(spacing: 2) {
            SignButton("Back to Chat", .arrowLeft) { call.hidden = true }.foregroundStyle(.dim)
            VStack(alignment: .leading, spacing: 0) {
                Text(call.title).font(.look(16.5, .bold)).lineLimit(1)
                HStack(spacing: 5) {
                    Image(sign: .lockKeyhole, says: "End-to-end encrypted").across(13)
                    let people = call.tiles.filter { !$0.screen }.count
                    if let since = call.since { Text(since, style: .timer).monospacedDigit().fixedSize() } else { Text("Encrypted") }
                    if people > 2 { Text("· \(people) people") }
                }
                .font(.look(13, like: .footnote))
                .foregroundStyle(.dim)
            }
            .padding(.leading, 4)
            Spacer(minLength: 8)
            if call.camera {
                headButton("Switch Camera", .switchCamera, calls.switchCamera)
            }
            headButton("Message \(call.title)", .messageSquare) {
                model.openRequest = call.conversationId
                call.hidden = true
            }
        }
        .foregroundStyle(.ink)
        .padding(.leading, 6)
        .padding(.trailing, 10)
        .frame(minHeight: 60)
        // The rest of the room is for the pictures.
        .dynamicTypeSize(...DynamicTypeSize.accessibility1)
    }

    private func headButton(_ title: String, _ sign: Sign, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(sign: sign).across(21).frame(width: 44, height: 40).background(.up, in: .rect(cornerRadius: 11)).padding(.vertical, 4)
                .contentShape(.rect)
        }
        .buttonStyle(.dims)
        .accessibilityLabel(title)
    }

    /// What's worth knowing right now, and isn't said beside anybody's name.
    @ViewBuilder
    private var notes: some View {
        VStack(spacing: 6) {
            if let status = call.status {
                if !others.isEmpty { note(status, .warned) }
            } else if call.tooSlow {
                note("Your connection is too slow for video right now", .warned)
            } else if me?.trouble != nil {
                note("Your connection is weak", .warned)
            }
            if call.deafened { note("You can't hear anyone", .bad) }
        }
        .padding(.horizontal, 12)
        .dynamicTypeSize(...DynamicTypeSize.accessibility1)
    }

    private func note(_ text: String, _ colour: Color) -> some View {
        Text(text)
            .font(.look(13.5, .semibold, like: .subheadline))
            .multilineTextAlignment(.center)
            .foregroundStyle(colour)
            .padding(.horizontal, 14)
            .padding(.vertical, 7)
            .background(.up, in: .rect(cornerRadius: 11))
    }

    // MARK: A shared screen

    private func sharedScreen(_ screen: Tile) -> some View {
        let owner = call.tiles.first { $0.identity == screen.identity && !$0.screen }
        let name = owner?.name ?? screen.name
        return VStack(spacing: 9) {
            zoomable(screen)
                .aspectRatio(screen.size ?? CGSize(width: 16, height: 9), contentMode: .fit)
                .clipShape(.rect(cornerRadius: 14))
                .overlay(alignment: .bottomTrailing) { if high == .compact { fullScreenButton(screen).padding(8) } }
            if high != .compact {
                HStack(spacing: 6) {
                    HStack(spacing: 9) {
                        Avatar(name: name, size: 24, picture: model.picture(screen.userId))
                        Text("\(name) is sharing").font(.look(14, .semibold, like: .subheadline)).foregroundStyle(.ink).lineLimit(1)
                    }
                    Spacer(minLength: 8)
                    VolumeButton(tile: screen, name: "\(name)'s screen", hue: Hues.of(name))
                    fullScreenButton(screen)
                }
                .padding(.horizontal, 4)
            }
        }
        .padding(.horizontal, 8)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .dynamicTypeSize(...Self.fits)
    }

    /// Puts a shared screen on the whole display.
    private func fullScreenButton(_ tile: Tile) -> some View {
        Button { setFullScreen(tile) } label: {
            Image(sign: .maximize2).across(18).modifier(Chip()).padding(5).contentShape(.rect)
        }
        .buttonStyle(.dims)
        .accessibilityLabel("Full Screen")
    }

    /// A shared screen or camera that can be zoomed into; in full screen a
    /// tap shows or hides the buttons.
    private func zoomable(_ tile: Tile) -> some View {
        Zoomable { place, _ in
            guard fullScreen else { return }
            // It gets what lands beside the exit.
            if exitFrame.insetBy(dx: -24, dy: -24).contains(place) {
                setFullScreen(nil)
            } else {
                withAnimation { controls.toggle() }
            }
        } onSwipeDown: {
            if fullScreen { setFullScreen(nil) }
        } content: {
            // The video would keep the touches to itself.
            TileView(tile: tile).allowsHitTesting(false)
        }
    }

    // MARK: On the whole display

    private func fullDisplay(_ tile: Tile) -> some View {
        // Just the two of you: you're there as well.
        let two = others.count == 1 && !tile.screen && !tile.local
        let small = two ? me.flatMap { $0.shows ? $0 : nil } : nil
        return ZStack {
            // The picture fills the display; its buttons keep clear of the edges.
            zoomable(swapped ? small ?? tile : tile).ignoresSafeArea()
            if let small {
                Floating(corner: $corner, top: controls ? exitHeight : 0, bottom: controls ? buttonsHeight : 0, label: "Swap Pictures") {
                    TileView(tile: swapped ? tile : small, fit: false, edge: Hues.of(swapped ? tile.name : model.client?.account().username ?? ""))
                } onTap: {
                    swapped.toggle()
                }
            }
            fullScreenButtons(tile)
        }
    }

    /// The way out is always there; it only gets out of the way a little.
    private func fullScreenButtons(_ tile: Tile) -> some View {
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                if controls { VolumeButton(tile: tile, name: tile.name, hue: Hues.of(tile.name)) }
                if controls, !tile.screen {
                    Text(tile.name)
                        .font(.look(14, .semibold, like: .subheadline))
                        .foregroundStyle(Hues.of(tile.name).name)
                        .padding(.horizontal, 12)
                        .frame(minHeight: 34)
                        .background(.side.opacity(0.82), in: .rect(cornerRadius: 10))
                }
                Spacer()
                Button { setFullScreen(nil) } label: {
                    // The same size either way: a tap as it fades still lands.
                    HStack(spacing: 8) {
                        Image(sign: .minimize2).across(18)
                        Text("Exit Full Screen").font(.look(14.5, .semibold, like: .subheadline))
                    }
                    .padding(.horizontal, 14)
                    .frame(minWidth: 48, minHeight: 46)
                    .background(.side.opacity(0.82), in: .rect(cornerRadius: 12))
                    .foregroundStyle(.ink)
                    .contentShape(.rect)
                }
                .accessibilityLabel("Exit Full Screen")
                .opacity(controls ? 1 : 0.5)
                // Half transparent, it leaves its taps to the picture without this.
                .contentShape(.rect)
                .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { exitFrame = $0 }
            }
            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { exitHeight = $0 }
            Spacer(minLength: 0)
            if controls {
                buttons(captions: false).onGeometryChange(for: CGFloat.self) { $0.size.height } action: { buttonsHeight = $0 }
            }
        }
        .dynamicTypeSize(...DynamicTypeSize.accessibility1)
        .padding(.horizontal, 16)
        .padding(.top, 12)
    }

    /// With the buttons out of the way, nothing else says so.
    private var mutedMark: some View {
        Image(sign: .micOff)
            .across(18)
            .modifier(Chip())
            .padding(16)
            .allowsHitTesting(false)
            .accessibilityElement()
            .accessibilityAddTraits(.isImage)
            .accessibilityLabel("You're muted")
            .transition(.opacity)
    }

    // MARK: Buttons

    private func buttons(captions: Bool) -> some View {
        HStack(alignment: .top, spacing: 0) {
            button(call.microphone ? "Mute" : "Unmute", call.microphone ? .mic : .micOff, on: !call.microphone, captions, calls.toggleMicrophone)
                // The system's own choice of Standard, Voice Isolation or Wide Spectrum.
                .contextMenu {
                    Button("Microphone Mode…", sign: .audioLines) { AVCaptureDevice.showSystemUserInterface(.microphoneModes) }
                }
            button(
                call.deafened ? "Undeafen" : "Deafen", call.deafened ? .headphoneOff : .headphones, on: call.deafened, captions,
                calls.toggleDeafened
            )
            button(
                call.camera ? "Turn Camera Off" : "Turn Camera On", call.camera ? .video : .videoOff, on: call.camera, captions,
                caption: "Camera", calls.toggleCamera
            )
            if let output {
                button("Audio", output, captions) {}
                    .accessibilityHidden(true)
                    .overlay { OutputPicker().accessibilityLabel("Audio Output") }
            } else if !iPad {
                // An iPad has no earpiece.
                button(
                    call.speaker ? "Use Earpiece" : "Use Speaker", call.speaker ? .volume2 : .volume1, on: call.speaker, captions,
                    caption: "Speaker", calls.toggleSpeaker
                )
            }
            button("Leave", .phoneOff, leave: true, captions, calls.hangUp)
        }
        .frame(maxWidth: 420)
        .padding(.horizontal, 8)
        .padding(.top, 6)
        .padding(.bottom, captions ? 14 : 10)
    }

    private static func findOutput() -> Sign? {
        let session = AVAudioSession.sharedInstance()
        let now = session.currentRoute.outputs.map(\.portType)
        let there = now + (session.availableInputs ?? []).map(\.portType)
        let wireless: [AVAudioSession.Port] = [.bluetoothHFP, .bluetoothA2DP, .bluetoothLE]
        let others = wireless + [.headphones, .headsetMic, .usbAudio, .carAudio]
        guard there.contains(where: { others.contains($0) }) else { return nil }
        if now.contains(.builtInSpeaker) { return .volume2 }
        if now.contains(.builtInReceiver) { return .smartphone }
        if now.contains(.carAudio) { return .car }
        return now.contains { wireless.contains($0) } ? .bluetooth : .headphones
    }

    /// `on` when it isn't as usual.
    private func button(
        _ label: String, _ sign: Sign, on: Bool = false, leave: Bool = false, _ captions: Bool, caption: String? = nil,
        _ action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            VStack(spacing: 5) {
                Image(sign: sign)
                    .across(22)
                    .foregroundStyle(on ? .ground : leave ? .white : .ink)
                    .frame(width: 54, height: 46)
                    .background(on ? .ink : leave ? .leave : .higher, in: .rect(cornerRadius: 13))
                if captions {
                    Text(caption ?? label).font(.look(12.5, like: .caption)).lineLimit(1).minimumScaleFactor(0.7).foregroundStyle(.dim)
                }
            }
            .frame(maxWidth: .infinity)
            .contentShape(.rect)
            .dynamicTypeSize(...Self.fits)
        }
        .buttonStyle(.dims)
        .accessibilityLabel(label)
        // With larger text, holding a finger on it shows it large.
        .accessibilityShowsLargeContentViewer { Label(label, sign: sign) }
    }

    /// Puts `tile` (or with `nil`, nothing) on the whole display, turning
    /// the iPhone to suit the picture even with rotation locked.
    private func setFullScreen(_ tile: Tile?) {
        fullID = tile?.id
        call.small.large = tile?.id
        controls = true
        swapped = false
        // An iPad shows it well either way up.
        if iPad { return }
        let wide = tile?.size.map { $0.width >= $0.height } ?? (tile?.screen ?? false)
        let scene = UIApplication.shared.connectedScenes.first as? UIWindowScene
        scene?.requestGeometryUpdate(.iOS(interfaceOrientations: tile != nil && wide ? .landscape : .portrait)) { _ in }
    }
}

/// Opens the iPhone's own list of what the sound can come out of, from
/// whatever it lies on: it can't be opened any other way.
private struct OutputPicker: UIViewRepresentable {
    func makeUIView(context: Context) -> AVRoutePickerView {
        let view = AVRoutePickerView()
        view.tintColor = .clear
        view.activeTintColor = .clear
        view.prioritizesVideoDevices = false
        return view
    }

    func updateUIView(_: AVRoutePickerView, context: Context) {}
}

/// Over the app while a call goes on behind it.
struct CallBar: View {
    let call: Call
    @Environment(AppModel.self) private var model

    var body: some View {
        let hue = Hues.of(call.title)
        HStack(spacing: 0) {
            Button { call.hidden = false } label: {
                HStack(spacing: 10) {
                    Ringed(name: call.title, size: 32, picture: model.picture(call.pictureId), thick: 2, gap: 1.5)
                    VStack(alignment: .leading, spacing: 0) {
                        Text(call.title).font(.look(14, .bold, like: .subheadline)).foregroundStyle(.ink)
                        Group {
                            if let status = call.status {
                                Text(status)
                            } else if let since = call.since {
                                Text(since, style: .timer).monospacedDigit()
                            } else {
                                Text("On a call")
                            }
                        }
                        .font(.look(12.5, like: .caption))
                        .foregroundStyle(hue.line)
                    }
                    .lineLimit(1)
                    Spacer(minLength: 0)
                }
                .frame(maxHeight: .infinity)
                .contentShape(.rect)
            }
            .buttonStyle(.dims)
            .accessibilityLabel("Return to Call")
            SignButton(call.microphone ? "Mute" : "Unmute", call.microphone ? .mic : .micOff, action: model.calls.toggleMicrophone)
                .foregroundStyle(.ink)
            SignButton("Leave", .phoneOff, action: model.calls.hangUp).foregroundStyle(.bad)
        }
        .padding(.leading, 10)
        .padding(.trailing, 5)
        .frame(height: 48)
        .background(hue.middle, in: .rect(cornerRadius: 13))
        .padding(.horizontal, 10)
        .padding(.top, 2)
        .padding(.bottom, 7)
        .background(.side)
        .dynamicTypeSize(...DynamicTypeSize.xxLarge)
    }
}

/// Where the small picture sits.
private struct Corner {
    var right = true
    var low = false
}

/// A small tile over the rest, which can be dragged to any corner.
private struct Floating<Content: View>: View {
    @Binding var corner: Corner
    /// Kept clear for the title and the buttons.
    let top: CGFloat
    let bottom: CGFloat
    let label: String
    /// Suits a person, unless it's told another.
    var size: CGSize?
    @ViewBuilder let content: Content
    let onTap: () -> Void
    @State private var drag = CGSize.zero

    var body: some View {
        GeometryReader { area in
            let wide = area.size.width > area.size.height
            let size = size ?? (wide ? CGSize(width: 160, height: 108) : CGSize(width: 108, height: 156))
            let x = corner.right ? area.size.width - size.width : 0
            let y = corner.low ? area.size.height - size.height - bottom : top
            content
                // The video would keep the touches to itself.
                .allowsHitTesting(false)
                .frame(width: size.width, height: size.height)
                .shadow(color: .black.opacity(0.4), radius: 9, y: 3)
                .contentShape(.rect)
                .onTapGesture(perform: onTap)
                .gesture(
                    DragGesture(coordinateSpace: .global)
                        .onChanged { drag = $0.translation }
                        .onEnded { value in
                            withAnimation(.spring(duration: 0.35)) {
                                corner.right = x + value.translation.width > (area.size.width - size.width) / 2
                                corner.low = y + value.translation.height > (area.size.height - size.height) / 2
                                drag = .zero
                            }
                        }
                )
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(label)
                .accessibilityAddTraits(.isButton)
                .offset(x: x + drag.width, y: y + drag.height)
                .animation(.spring(duration: 0.35), value: top)
                .animation(.spring(duration: 0.35), value: bottom)
        }
        .padding(12)
    }
}

/// What someone shows in the call, small, while you're in your chats: drag it
/// to any corner, tap it to go back to the call.
struct WatchedView: View {
    let call: Call
    @State private var corner = Corner()
    /// Kept clear for the bars over and under a chat.
    private static let top: CGFloat = 118, bottom: CGFloat = 66

    /// A shared screen, or else someone's camera.
    private var tile: Tile? {
        call.tiles.first { !$0.local && $0.screen } ?? call.tiles.first { !$0.local && $0.shows }
    }

    var body: some View {
        if let tile {
            let owner = call.tiles.first { $0.identity == tile.identity && !$0.screen }
            Floating(
                corner: $corner, top: Self.top, bottom: Self.bottom,
                label: tile.screen ? "Watching \(tile.name)" : "Watching \(tile.name)'s camera", size: size(tile)
            ) {
                TileView(tile: tile, edge: Hues.of(owner?.name ?? tile.name))
            } onTap: {
                call.hidden = false
            }
            // Watching someone doesn't count as using the iPhone.
            .onAppear { Awake.stay(true, for: ObjectIdentifier(WatchedView.self)) }
            .onDisappear { Awake.stay(false, for: ObjectIdentifier(WatchedView.self)) }
        }
    }

    /// The picture's own shape, about half as wide as an iPhone.
    private func size(_ tile: Tile) -> CGSize {
        let most: CGFloat = UIDevice.current.userInterfaceIdiom == .pad ? 320 : 192
        guard let size = tile.size else { return CGSize(width: most, height: most * 9 / 16) }
        let scale = most / max(size.width, size.height)
        return CGSize(width: size.width * scale, height: size.height * scale)
    }
}

/// A shared screen or somebody's camera, by itself.
private struct TileView: View {
    let tile: Tile
    /// All of it, or as large as fills the room.
    var fit = true
    /// A frame in that colour, for a small one over something else.
    var edge: Hue?
    @Environment(AppModel.self) private var model

    var body: some View {
        ZStack {
            edge == nil ? Color.black : .up
            #if DEBUG
            if let still = tile.still { Image(uiImage: still).resizable().aspectRatio(contentMode: fit ? .fit : .fill) }
            #endif
            if let video = tile.video, !tile.undecryptable {
                SwiftUIVideoView(video, layoutMode: fit ? .fit : .fill, mirrorMode: tile.local && !tile.screen ? .auto : .off)
                    .shows(video, fit: fit)
            } else if !tile.shows {
                VStack(spacing: 10) {
                    Avatar(name: tile.name, size: edge == nil ? 72 : 40, picture: model.picture(tile.userId))
                    if tile.undecryptable { Text("Can't decrypt").font(.look(13, .semibold, like: .footnote)).foregroundStyle(.bad) }
                }
            }
        }
        .clipShape(.rect(cornerRadius: edge == nil ? 0 : 14))
        .overlay {
            if let edge { RoundedRectangle(cornerRadius: 14).strokeBorder(edge.line, lineWidth: 2.5).allowsHitTesting(false) }
        }
    }
}

/// How loud someone's voice, or their shared screen's sound, plays.
private struct VolumeButton: View {
    let tile: Tile
    let name: String
    let hue: Hue
    @Environment(AppModel.self) private var model
    @State private var open = false

    var body: some View {
        if tile.sound {
            let volume = model.calls.volume(tile)
            Button { open = true } label: {
                Image(sign: volume == 0 ? .volumeX : volume <= 1 ? .volume1 : .volume2)
                    .across(18)
                    .modifier(Chip())
                    .padding(.vertical, 5)
                    .contentShape(.rect)
            }
            .buttonStyle(.dims)
            .accessibilityLabel("\(tile.screen ? "Stream Volume" : "Volume") for \(tile.name)")
            .popover(isPresented: $open) { VolumeCard(tile: tile, name: name, hue: hue) }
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
                .environment(\.enlarged, zoom)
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
