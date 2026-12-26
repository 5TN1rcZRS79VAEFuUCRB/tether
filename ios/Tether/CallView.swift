import AVFoundation
import AVKit
import LiveKit
import SwiftUI
import UIKit.UIGestureRecognizerSubclass

private let callGray = Color(red: 0.23, green: 0.24, blue: 0.28)
private let speakingGreen = Color(red: 0.2, green: 0.82, blue: 0.48)
/// Nobody hears you, or you hear nobody: not to be missed.
private let offRed = Color(red: 0.96, green: 0.38, blue: 0.32)

struct CallView: View {
    let call: Call
    @Environment(AppModel.self) private var model
    @Environment(\.accessibilityVoiceOverEnabled) private var voiceOver
    @State private var controls = true
    /// The shared screen or camera on the whole display, if any.
    @State private var fullID: String?
    /// Where the full-screen exit is, on the display.
    @State private var exitFrame = CGRect.null
    /// In a call of two with both cameras on: you large, them in the corner.
    @State private var swapped = false
    /// The corner of the small picture.
    @State private var corner = Corner()
    @State private var headerHeight: CGFloat = 0
    @State private var buttonsHeight: CGFloat = 0
    /// With a headset or a car there's more to choose from than the speaker or
    /// not: the icon of what the sound comes out of then.
    @State private var output: String?

    /// The largest text that fits in the round buttons and on the pictures.
    fileprivate static let fits = DynamicTypeSize.xxxLarge

    private var full: Tile? { fullID.flatMap { id in call.tiles.first { $0.id == id } } }
    private var fullScreen: Bool { full != nil }

    private var calls: Calls { model.calls }
    private var iPad: Bool { UIDevice.current.userInterfaceIdiom == .pad }

    private var others: [Tile] { call.tiles.filter { !$0.local } }
    private var me: Tile? { call.tiles.first { $0.local && !$0.screen } }
    /// The other person, when it's just the two of you and no shared screen.
    private var duo: Tile? { others.count == 1 && !others[0].screen ? others[0] : nil }
    private var duoVideo: Bool { duo?.video != nil }

    /// With a picture to look at, the buttons get out of the way after a
    /// moment; not for someone who has them read out.
    private var hideable: Bool { (fullScreen || duoVideo) && !voiceOver }
    private var shown: Bool { controls || !hideable }

    /// Using a button, or bringing them back, starts the moment over.
    private struct Moment: Equatable {
        let hideable, fullScreen, controls, microphone, camera, speaker, deafened: Bool
    }

    private var moment: Moment {
        Moment(
            hideable: hideable, fullScreen: fullScreen, controls: controls, microphone: call.microphone,
            camera: call.camera, speaker: call.speaker, deafened: call.deafened
        )
    }

    var body: some View {
        ZStack {
            background.ignoresSafeArea()
            if let full {
                // The picture fills the display; its buttons keep clear of the edges.
                zoomable(full).ignoresSafeArea().overlay { fullScreenButtons(full) }
            } else if others.isEmpty || duo != nil {
                few
            } else {
                VStack(spacing: 8) {
                    header
                    if let screen = others.first(where: \.screen) {
                        // Someone's sharing their screen: it gets the room.
                        sharedScreen(screen)
                        others(than: screen)
                    } else {
                        grid
                    }
                    buttons(captions: true)
                }
                .padding(.horizontal, 8)
            }
        }
        .overlay(alignment: .bottomLeading) { if !shown, !call.microphone { mutedMark } }
        .environment(\.colorScheme, .dark)
        // The iPhone's own clock and battery are light on it, too.
        .preferredColorScheme(.dark)
        .statusBarHidden(fullScreen)
        .persistentSystemOverlays(fullScreen ? .hidden : .automatic)
        // Whoever was on the whole display left, or stopped sharing.
        .onChange(of: fullID != nil && full == nil) { _, gone in if gone { setFullScreen(nil) } }
        .task(id: moment) {
            guard hideable, controls, (try? await Task.sleep(for: .seconds(fullScreen ? 3 : 5))) != nil else { return }
            TouchLog.note("FADE")
            if TouchLog.way == 8 { controls = false } else { withAnimation { controls = false } }
        }
        // Typing when the call came up, or on the way back from the chat.
        .onAppear {
            UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
            TouchLog.start()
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

    @ViewBuilder
    private var background: some View {
        if fullScreen || duoVideo {
            Color.black
        } else {
            LinearGradient(
                colors: [Color(red: 0.11, green: 0.17, blue: 0.27), Color(red: 0.06, green: 0.07, blue: 0.08)],
                startPoint: .top, endPoint: .center
            )
        }
    }

    /// With the buttons out of the way, nothing else says so.
    private var mutedMark: some View {
        Image(systemName: "mic.slash.fill")
            .font(.footnote)
            .foregroundStyle(.black)
            .frame(width: 34, height: 34)
            .background(offRed, in: .circle)
            .padding(16)
            .allowsHitTesting(false)
            .accessibilityLabel("You're muted")
            .transition(.opacity)
    }

    // MARK: Just the two of you, or nobody else yet

    private var few: some View {
        ZStack {
            large
            if let small = swapped && duoVideo && me?.video != nil ? duo : me, small.video != nil {
                Floating(
                    corner: $corner, top: shown ? headerHeight : 0, bottom: shown ? buttonsHeight : 0,
                    label: duoVideo ? "Swap Pictures" : small.name
                ) {
                    TileView(tile: small, small: true)
                } onTap: {
                    if duoVideo { swapped.toggle() }
                }
            }
            if shown {
                VStack(spacing: 0) {
                    header
                        .padding(.horizontal, 8)
                        .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { headerHeight = $0 }
                        .padding(.bottom, duoVideo ? 32 : 0)
                        .background { if duoVideo { shade(from: .top, to: .bottom) } }
                    Spacer(minLength: 0)
                    VStack(spacing: 4) {
                        if let duo {
                            HStack {
                                VolumeButton(tile: duo).padding(8)
                                Spacer()
                                if duoVideo { fullScreenButton(duo) }
                            }
                        }
                        buttons(captions: true)
                    }
                    .padding(.horizontal, 8)
                    .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { buttonsHeight = $0 }
                    .padding(.top, duoVideo ? 32 : 0)
                    .background { if duoVideo { shade(from: .bottom, to: .top) } }
                }
                .transition(.opacity)
            }
        }
    }

    /// Behind white text over a picture, which may be white too.
    private func shade(from start: UnitPoint, to end: UnitPoint) -> some View {
        LinearGradient(
            stops: [
                .init(color: .black.opacity(0.7), location: 0), .init(color: .black.opacity(0.55), location: 0.7),
                .init(color: .clear, location: 1),
            ],
            startPoint: start, endPoint: end
        )
        .ignoresSafeArea()
        .allowsHitTesting(false)
    }

    @ViewBuilder
    private var large: some View {
        if let duo {
            let tile = swapped && duoVideo && me?.video != nil ? me ?? duo : duo
            if tile.video != nil {
                // The video would keep the touches to itself.
                TileView(tile: tile, fit: true, bare: true)
                    .allowsHitTesting(false)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .contentShape(.rect)
                    .onTapGesture { withAnimation { controls.toggle() } }
                    .ignoresSafeArea()
            } else {
                VStack(spacing: 20) {
                    Avatar(name: duo.name, size: 144, picture: model.picture(duo.userId))
                        .padding(8)
                        .overlay { Circle().strokeBorder(speakingGreen, lineWidth: 4).opacity(duo.speaking ? 1 : 0) }
                        .animation(.easeOut(duration: 0.2), value: duo.speaking)
                    Text(duo.name).font(.title.weight(.semibold)).lineLimit(1).minimumScaleFactor(0.5)
                }
                .foregroundStyle(.white)
                .padding(.horizontal, 32)
            }
        } else {
            VStack(spacing: 8) {
                Pulsing { Avatar(name: call.title, size: 128, picture: model.picture(call.pictureId)) }
                    .padding(.bottom, 32)
                Text(call.title).font(.title.weight(.semibold)).multilineTextAlignment(.center)
                Text(call.status ?? " ").foregroundStyle(.white.opacity(0.7)).multilineTextAlignment(.center)
            }
            .foregroundStyle(.white)
            .padding(.horizontal, 32)
        }
    }

    // MARK: Around the pictures

    private var header: some View {
        VStack(spacing: 6) {
            ZStack {
                VStack(spacing: 2) {
                    Text(call.title).font(.headline).lineLimit(1)
                    HStack(spacing: 4) {
                        Image(systemName: "lock.fill").font(.caption2).accessibilityLabel("End-to-end encrypted")
                        let people = call.tiles.filter { !$0.screen }.count
                        if let since = call.since {
                            Text(since, style: .timer).monospacedDigit().fixedSize()
                            if people > 2 { Text("·") }
                        }
                        if people > 2 { Text("\(people) people") } else if call.since == nil { Text("Encrypted") }
                    }
                    .font(.subheadline)
                    .foregroundStyle(.white.opacity(0.75))
                }
                .padding(.horizontal, 56)
                HStack {
                    // Only what's in the label takes taps, so the room around the icon is too.
                    Button { call.hidden = true } label: {
                        Image(systemName: "chevron.down").font(.title2).dynamicTypeSize(...Self.fits).frame(width: 44, height: 44).contentShape(.rect)
                    }
                    .accessibilityLabel("Back to Chat")
                    Spacer()
                    if call.camera {
                        Button(action: calls.switchCamera) {
                            Image(systemName: "arrow.triangle.2.circlepath.camera").font(.title3).dynamicTypeSize(...Self.fits).frame(width: 44, height: 44).contentShape(.rect)
                        }
                        .accessibilityLabel("Switch Camera")
                    }
                }
            }
            // What's worth knowing right now.
            if let status = call.status, !others.isEmpty { note(status, .yellow) }
            if let duo {
                if duo.undecryptable { note("Can't decrypt \(duo.name)", offRed) }
                if let trouble = duo.trouble { note("\(duo.name): \(trouble)", .yellow) }
                if duo.muted { note("\(duo.name) is muted", .white) }
            }
            if call.deafened { note("You can't hear anyone", offRed) }
        }
        .foregroundStyle(.white)
        .padding(.top, 4)
        // The rest of the room is for the pictures.
        .dynamicTypeSize(...DynamicTypeSize.accessibility1)
    }

    private func note(_ text: String, _ color: Color) -> some View {
        Text(text)
            .font(.subheadline.weight(.medium))
            .foregroundStyle(color)
            .padding(.horizontal, 14)
            .padding(.vertical, 8)
            .background(callGray.opacity(0.95), in: .capsule)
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
            TouchLog.note("PICTURE got it, full screen \(fullScreen)")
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
            TileView(tile: tile, fit: true, label: controls || !fullScreen || TouchLog.way >= 11).allowsHitTesting(false)
        }
    }

    /// Puts a shared screen, or someone's camera, on the whole display.
    private func fullScreenButton(_ tile: Tile, small: Bool = false) -> some View {
        Button { setFullScreen(tile) } label: {
            Image(systemName: "arrow.up.left.and.arrow.down.right")
                .font(small ? .footnote : .body)
                .dynamicTypeSize(...Self.fits)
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
        let way = TouchLog.way
        let keeps = way == 7 || way == 11
        return VStack {
            HStack {
                if keeps {
                    VolumeButton(tile: tile).opacity(controls ? 1 : 0).allowsHitTesting(controls).accessibilityHidden(!controls)
                } else if controls { VolumeButton(tile: tile) }
                Spacer()
                Button {
                    TouchLog.note("BUTTON got it")
                    setFullScreen(nil)
                } label: {
                    // The same size either way: a tap as it fades still lands.
                    HStack {
                        Image(systemName: "arrow.down.right.and.arrow.up.left")
                        Text("Exit Full Screen")
                    }
                    .padding(.horizontal, 14)
                    .frame(minWidth: 48, minHeight: 48)
                    .background(.black.opacity(way == 6 && !controls ? 0.3 : 0.6), in: .capsule)
                    .foregroundStyle(.white.opacity(way == 6 && !controls ? 0.5 : 1))
                    .opacity(way == 4 && !controls ? 0.5 : 1)
                    .contentShape(.rect)
                }
                .accessibilityLabel("Exit Full Screen")
                .modifier(Way(way: way, controls: controls))
                .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { exitFrame = $0 }
            }
            Spacer()
            if keeps {
                buttons(captions: false).opacity(controls ? 1 : 0).allowsHitTesting(controls).accessibilityHidden(!controls)
            } else if controls { buttons(captions: false) }
        }
        .dynamicTypeSize(...DynamicTypeSize.accessibility1)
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

    /// Everyone the same size, in as many columns as make them largest; a
    /// short last row fills up.
    private var grid: some View {
        GeometryReader { area in
            let count = max(1, call.tiles.count)
            let columns = (1...count).max { side(area.size, $0, count) < side(area.size, $1, count) } ?? 1
            VStack(spacing: 8) {
                ForEach(Array(stride(from: 0, to: call.tiles.count, by: columns)), id: \.self) { start in
                    HStack(spacing: 8) {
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
        }
    }

    /// The shorter side of a tile, with this many columns.
    private func side(_ size: CGSize, _ columns: Int, _ count: Int) -> CGFloat {
        min(size.width / CGFloat(columns), size.height / CGFloat((count + columns - 1) / columns))
    }

    private func buttons(captions: Bool) -> some View {
        HStack(alignment: .top) {
            button(
                call.microphone ? "Mute" : "Unmute", call.microphone ? "mic.fill" : "mic.slash.fill",
                fill: call.microphone ? nil : offRed, caption: captions ? (call.microphone ? "Mute" : "Unmute") : nil, calls.toggleMicrophone
            )
            // The system's own choice of Standard, Voice Isolation or Wide Spectrum.
            .contextMenu {
                Button("Microphone Mode…", systemImage: "waveform") {
                    AVCaptureDevice.showSystemUserInterface(.microphoneModes)
                }
            }
            button(
                call.deafened ? "Undeafen" : "Deafen", "headphones",
                fill: call.deafened ? offRed : nil, slashed: call.deafened,
                caption: captions ? (call.deafened ? "Undeafen" : "Deafen") : nil, calls.toggleDeafened
            )
            button(
                call.camera ? "Turn Camera Off" : "Turn Camera On", call.camera ? "video.fill" : "video.slash.fill",
                fill: call.camera ? .white : nil, caption: captions ? "Camera" : nil, calls.toggleCamera
            )
            if let output {
                button("Audio", output, fill: nil, caption: captions ? "Audio" : nil) {}
                    .accessibilityHidden(true)
                    .overlay { OutputPicker().accessibilityLabel("Audio Output") }
            } else if !iPad {
                // An iPad has no earpiece.
                button(
                    call.speaker ? "Use Earpiece" : "Use Speaker", call.speaker ? "speaker.wave.3.fill" : "speaker.fill",
                    fill: call.speaker ? .white : nil, caption: captions ? "Speaker" : nil, calls.toggleSpeaker
                )
            }
            button("Hang Up", "phone.down.fill", fill: .red, caption: captions ? "Hang Up" : nil, calls.hangUp)
        }
        .frame(maxWidth: 480)
        .padding(.vertical, 12)
        .onAppear { output = Self.findOutput() }
        .onReceive(NotificationCenter.default.publisher(for: AVAudioSession.routeChangeNotification).receive(on: DispatchQueue.main)) { _ in
            output = Self.findOutput()
        }
    }

    private static func findOutput() -> String? {
        let session = AVAudioSession.sharedInstance()
        let now = session.currentRoute.outputs.map(\.portType)
        let there = now + (session.availableInputs ?? []).map(\.portType)
        let others: [AVAudioSession.Port] = [.bluetoothHFP, .bluetoothA2DP, .bluetoothLE, .headphones, .headsetMic, .usbAudio, .carAudio]
        guard there.contains(where: { others.contains($0) }) else { return nil }
        if now.contains(.builtInSpeaker) { return "speaker.wave.3.fill" }
        if now.contains(.builtInReceiver) { return "iphone" }
        return now.contains(.carAudio) ? "car.fill" : "earbuds"
    }

    /// `fill` when it stands out; `slashed` crosses the icon out, for symbols
    /// with no crossed-out form.
    private func button(
        _ label: String, _ icon: String, fill: Color?, slashed: Bool = false, caption: String?, _ action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            VStack(spacing: 6) {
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
                    .frame(width: 58, height: 58)
                    .foregroundStyle(fill == nil || fill == .red ? .white : .black)
                    .background(fill ?? callGray, in: .circle)
                if let caption {
                    Text(caption).font(.caption).lineLimit(1).minimumScaleFactor(0.7).foregroundStyle(.white.opacity(0.85))
                }
            }
            .contentShape(.rect)
            .dynamicTypeSize(...Self.fits)
        }
        .accessibilityLabel(label)
        // With larger text, holding a finger on it shows it large.
        .accessibilityShowsLargeContentViewer { Label(label, systemImage: icon) }
        .frame(maxWidth: .infinity)
    }

    /// Puts `tile` (or with `nil`, nothing) on the whole display, turning
    /// the iPhone to suit the picture even with rotation locked.
    private func setFullScreen(_ tile: Tile?) {
        if tile != nil { TouchLog.way = (TouchLog.way + 1) % 13 }
        TouchLog.note(tile == nil ? "LEAVES" : "ENTERS way \(TouchLog.way)")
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

/// The bar over the app while a call goes on behind it.
struct CallBar: View {
    static let green = Color(red: 0.12, green: 0.48, blue: 0.28)
    let call: Call
    @Environment(AppModel.self) private var model

    var body: some View {
        HStack(spacing: 4) {
            Button { call.hidden = false } label: {
                HStack(spacing: 10) {
                    Image(systemName: "phone.fill")
                    VStack(alignment: .leading, spacing: 1) {
                        Text(call.title).fontWeight(.semibold).lineLimit(1)
                        Group {
                            if let status = call.status {
                                Text(status)
                            } else if let since = call.since {
                                Text(since, style: .timer).monospacedDigit()
                            } else {
                                Text("On a call")
                            }
                        }
                        .font(.caption)
                        .lineLimit(1)
                    }
                    Spacer(minLength: 0)
                }
                .frame(maxHeight: .infinity)
                .contentShape(.rect)
            }
            .accessibilityLabel("Return to Call")
            Button(action: model.calls.toggleMicrophone) {
                Image(systemName: call.microphone ? "mic.fill" : "mic.slash.fill").frame(width: 44, height: 44).contentShape(.rect)
            }
            .accessibilityLabel(call.microphone ? "Mute" : "Unmute")
            Button(action: model.calls.hangUp) {
                Image(systemName: "phone.down.fill")
                    .frame(width: 38, height: 38)
                    .background(.red, in: .circle)
                    .frame(width: 44, height: 44)
                    .contentShape(.rect)
            }
            .accessibilityLabel("Hang Up")
        }
        .buttonStyle(.plain)
        .font(.subheadline)
        .padding(.leading)
        .padding(.trailing, 8)
        .frame(height: 52)
        .background(Self.green)
        .foregroundStyle(.white)
    }
}

/// Rings going out from what's inside: it's ringing.
private struct Pulsing<Content: View>: View {
    @ViewBuilder let content: Content
    @Environment(\.accessibilityReduceMotion) private var still
    @State private var out = false

    var body: some View {
        content.background {
            if !still {
                ForEach(0..<2, id: \.self) { ring in
                    Circle()
                        .fill(speakingGreen)
                        .scaleEffect(out ? 1.55 : 1)
                        .opacity(out ? 0 : 0.35)
                        .animation(.linear(duration: 2).repeatForever(autoreverses: false).delay(Double(ring)), value: out)
                }
            }
        }
        .onAppear { out = true }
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
                .shadow(radius: 8)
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
    private static let top: CGFloat = 108, bottom: CGFloat = 64

    /// A shared screen, or else someone's camera.
    private var tile: Tile? {
        call.tiles.first { !$0.local && $0.screen } ?? call.tiles.first { !$0.local && $0.video != nil }
    }

    var body: some View {
        if let tile {
            Floating(
                corner: $corner, top: Self.top, bottom: Self.bottom,
                label: tile.screen ? "Watching \(tile.name)" : "Watching \(tile.name)'s camera", size: size(tile)
            ) {
                TileView(tile: tile, fit: true, small: true, label: false)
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
        guard let pixels = tile.video?.dimensions, pixels.width > 0, pixels.height > 0 else {
            return CGSize(width: most, height: most * 9 / 16)
        }
        let scale = most / CGFloat(max(pixels.width, pixels.height))
        return CGSize(width: CGFloat(pixels.width) * scale, height: CGFloat(pixels.height) * scale)
    }
}

private struct TileView: View {
    let tile: Tile
    var fit = false
    var small = false
    var label = true
    /// Only the picture, edge to edge; what else there is to say is said elsewhere.
    var bare = false
    @Environment(AppModel.self) private var model

    var body: some View {
        ZStack {
            // The little one stands out from the one it sits on.
            Color(white: bare ? 0 : small ? 0.28 : 0.15)
            if let video = tile.video, !tile.undecryptable {
                SwiftUIVideoView(video, layoutMode: fit ? .fit : .fill, mirrorMode: tile.local && !tile.screen ? .auto : .off)
            } else {
                Avatar(name: tile.name, size: small ? 40 : 72, picture: model.picture(tile.userId))
            }
        }
        .overlay(alignment: .bottomLeading) {
            if label, !bare {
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
                // Any larger, and it covers who it's about.
                .dynamicTypeSize(...CallView.fits)
            }
        }
        .overlay(alignment: .top) {
            if tile.undecryptable, !bare {
                Text("Can't decrypt").font(.caption).padding(6).background(.red, in: .rect(cornerRadius: 6)).padding(8)
                    .dynamicTypeSize(...CallView.fits)
            }
        }
        .clipShape(.rect(cornerRadius: bare ? 0 : 16))
        .overlay {
            if !bare {
                RoundedRectangle(cornerRadius: 16)
                    .strokeBorder(speakingGreen, lineWidth: 3)
                    .opacity(tile.speaking ? 1 : 0)
                    .animation(.easeOut(duration: 0.2), value: tile.speaking)
                    .allowsHitTesting(false)
            }
        }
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
                    .dynamicTypeSize(...CallView.fits)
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

/// Ways for the way out to fade.
private struct Way: ViewModifier {
    let way: Int
    let controls: Bool

    func body(content: Content) -> some View {
        switch way {
        case 1, 4, 6, 11: content
        case 2: content.opacity(controls ? 1 : 0.9)
        case 3: content.opacity(controls ? 1 : 0.6)
        case 5: content.opacity(controls ? 1 : 0.5).contentShape(.rect)
        case 9: content.buttonStyle(.plain).opacity(controls ? 1 : 0.5)
        case 10: content.opacity(controls ? 1 : 0.5).compositingGroup()
        default: content.opacity(controls ? 1 : 0.5)
        }
    }
}

/// What fingers do and what comes of it, for the experiment.
final class TouchLog: UIGestureRecognizer {
    nonisolated(unsafe) static var way = -1
    @MainActor private static var there = false

    @MainActor static func start() {
        guard !there, let window = (UIApplication.shared.connectedScenes.first as? UIWindowScene)?.windows.first else { return }
        there = true
        let log = TouchLog()
        log.cancelsTouchesInView = false
        log.delaysTouchesEnded = false
        window.addGestureRecognizer(log)
    }

    static func note(_ what: String) { NSLog("TOUCHES %.3f %@", CACurrentMediaTime(), what) }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) { tell("down", touches) }
    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent) { tell("up", touches) }
    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent) { tell("cancelled", touches) }

    private func tell(_ what: String, _ touches: Set<UITouch>) {
        guard let touch = touches.first else { return }
        let place = touch.location(in: nil)
        Self.note("\(what) at \(Int(place.x)) \(Int(place.y)), on \(touch.view.map { String(describing: type(of: $0)).prefix(60) } ?? "nothing")")
    }
}
