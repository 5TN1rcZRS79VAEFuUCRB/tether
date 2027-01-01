import AVFoundation
import AVKit
import LiveKit
import SwiftUI

/// The call itself: everybody on one line that ends with you, with the screen somebody shares over it; or, once a camera
/// is on, their pictures all over the display.
struct CallView: View {
    let call: Call
    @Environment(AppModel.self) private var model
    @Environment(\.accessibilityVoiceOverEnabled) private var voiceOver
    @Environment(\.verticalSizeClass) private var high
    @Environment(\.mine) private var mine
    @State private var controls = true
    /// The shared screen on the whole display, if any.
    @State private var fullID: String?
    /// Where the full-screen exit is, on the display.
    @State private var exitFrame = CGRect.null
    @State private var edges = Edges()
    @State private var heights = Heights()
    /// With a headset or a car there's more to choose from than the speaker or
    /// not: the sign of what the sound comes out of then.
    @State private var output: Sign?
    /// The list of who isn't there is open.
    @State private var belling = false
    @Environment(\.still) private var still

    /// The largest text that fits in the buttons and on the pictures.
    static let fits = DynamicTypeSize.xxxLarge

    private var full: Tile? { fullID.flatMap { id in call.tiles.first { $0.id == id } } }
    private var fullScreen: Bool { full != nil }
    /// Cameras fill the display, and what's over them comes and goes.
    private var pictures: Bool { call.cameras.pictures }
    /// There's nothing to see of anybody else yet.
    private var waits: Bool { pictures && !others.contains { call.cameras.shapes[$0.id] != nil } }

    private var calls: Calls { model.calls }
    private var iPad: Bool { UIDevice.current.userInterfaceIdiom == .pad }

    private var others: [Tile] { call.tiles.filter { !$0.local } }
    private var me: Tile? { call.tiles.first { $0.local && !$0.screen } }
    /// Those of a group who aren't there: in a row as long as nobody is, and then behind the bell at the top.
    private var missing: [Missing] { call.others?.missing ?? [] }

    /// With something to look at, the buttons get out of the way after a moment; not for someone who has them read out,
    /// and not while something else is open.
    private var hides: Bool {
        (fullScreen || pictures && !others.isEmpty) && call.page.open == 0 && call.page.asked == nil && !belling && !voiceOver
    }
    private var quiet: Bool { hides && !controls }

    /// Using a button, or bringing them back, starts the moment over.
    private struct Moment: Equatable {
        let hides, controls, microphone, camera, speaker, deafened, right, low: Bool
        let large: String?
    }

    private var moment: Moment {
        Moment(
            hides: hides, controls: controls, microphone: call.microphone, camera: call.camera, speaker: call.speaker,
            deafened: call.deafened, right: call.page.right, low: call.page.low, large: fullID ?? call.page.large
        )
    }

    /// How high what's over the pictures is, as far as it's known.
    private struct Heights: Equatable {
        var head = 60.0
        var notes = 0.0
        var buttons = 87.0
    }

    /// What has to stay clear at the edges of the display. With the status bar gone, some have less of that at the top:
    /// nothing moves for it.
    @MainActor
    private final class Edges {
        private var whole = CGSize.zero
        private var top = 0.0

        func clear(_ area: GeometryProxy) -> EdgeInsets {
            var edges = area.safeAreaInsets
            let now = CGSize(
                width: (area.size.width + edges.leading + edges.trailing).rounded(),
                height: (area.size.height + edges.top + edges.bottom).rounded()
            )
            (whole, top) = (now, now == whole ? max(top, edges.top) : edges.top)
            edges.top = top
            return edges
        }
    }

    var body: some View {
        let mates = CallMate.all(in: call, model, mine: mine)
        let screen = others.first(where: \.screen)
        GeometryReader { area in
            let clear = edges.clear(area)
            ZStack {
                (fullScreen ? Color.black : .ground).ignoresSafeArea()
                if let full {
                    fullDisplay(full)
                } else {
                    if pictures {
                        CallPictures(
                            call: call, cameras: call.cameras, mates: mates, screen: screen,
                            around: CallPictures.Around(
                                clear: clear, head: clear.top + heights.head, notes: heights.notes, foot: clear.bottom + heights.buttons
                            ),
                            quiet: quiet, onTap: { controls.toggle() }, onFull: setFullScreen, onTurn: calls.switchCamera
                        )
                        .ignoresSafeArea()
                        .transition(.opacity)
                        .accessibilityElement(children: .contain)
                        .accessibilitySortPriority(1)
                    }
                    around(mates, screen, row: others.isEmpty && !missing.isEmpty && high != .compact && area.size.height >= 500)
                }
                if let asked = call.page.asked { volumes(asked, area) }
            }
            .animation(.easeInOut(duration: 0.25), value: pictures)
            // What it's about is somewhere else then.
            .onChange(of: area.size) { call.page.asked = nil }
        }
        // From the chat it may still be there for a moment.
        .ignoresSafeArea(.keyboard)
        .overlay(alignment: .bottomLeading) { if fullScreen, !controls, !call.microphone { mutedMark } }
        .accessibilityElement(children: .contain)
        .sheet(isPresented: $belling) { if let others = call.others { MissingList(others: others, onRing: calls.ring) } }
        // By now everybody is there.
        .onChange(of: missing.isEmpty) { if $1 { belling = false } }
        .statusBarHidden(fullScreen || quiet)
        .persistentSystemOverlays(fullScreen || quiet ? .hidden : .automatic)
        // Whoever was on the whole display left, or stopped sharing.
        .onChange(of: fullID != nil && full == nil) { _, gone in if gone { setFullScreen(nil) } }
        // Whoever was large left, or turned their camera off.
        .onChange(of: call.page.large.map { call.cameras.shapes[$0] == nil } ?? false, initial: true) { _, gone in
            if gone { call.page.large = nil }
        }
        .onChange(of: fullID ?? call.page.large, initial: true) { call.small.large = $1 }
        .onChange(of: call.page.asked.map { call.tiles.sounds($0).isEmpty } ?? false) { if $1 { call.page.asked = nil } }
        .onChange(of: hides) { if !$1 { controls = true } }
        .task(id: moment) {
            guard hides, controls, (try? await Task.sleep(for: .seconds(fullScreen ? 3 : 4.5))) != nil else { return }
            withAnimation(fullScreen ? .default : nil) { controls = false }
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
        .onChange(of: pictures || others.contains { $0.video != nil }, initial: true) { _, watching in
            Awake.stay(watching, for: ObjectIdentifier(call))
        }
        .onDisappear {
            Awake.stay(false, for: ObjectIdentifier(call))
            if fullScreen { setFullScreen(nil) }
            call.page.asked = nil
        }
    }

    /// How loud somebody is comes out of what it's about.
    private func volumes(_ asked: CallPage.Asked, _ area: GeometryProxy) -> some View {
        let room = area.frame(in: .global)
        let beside = asked.beside.offsetBy(dx: -room.minX, dy: -room.minY)
        let from = UnitPoint(x: beside.midX / max(room.width, 1), y: beside.midY / max(room.height, 1))
        return VolumeCard(tiles: call.tiles.sounds(asked), beside: beside) { withAnimation(.snappy(duration: 0.2)) { call.page.asked = nil } }
            .transition(still ? .opacity : .scale(scale: 0.9, anchor: from).combined(with: .opacity))
    }

    // MARK: Around the pictures, or the line

    /// The head and the buttons get out of the way of pictures. What's worth knowing stays.
    private func around(_ mates: [CallMate], _ screen: Tile?, row: Bool) -> some View {
        VStack(spacing: 0) {
            head(bell: !row && !missing.isEmpty)
                .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { heights.head = $0 }
                .accessibilityElement(children: .contain)
                .modifier(Away(quiet, by: -14))
                .accessibilitySortPriority(3)
            notes
                .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { heights.notes = $0 }
                .offset(y: quiet ? 4 - heights.head : 0)
                .accessibilityElement(children: .contain)
                .accessibilitySortPriority(2)
            ZStack {
                if !pictures { everybody(mates, screen).transition(.opacity) }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            VStack(spacing: 18) {
                if row, let others = call.others { MissingRow(others: others, over: pictures, onRing: calls.ring).dynamicTypeSize(...Self.fits) }
                buttons(captions: high != .compact)
            }
            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { heights.buttons = $0 }
            .accessibilityElement(children: .contain)
            .modifier(Away(quiet, by: 18))
        }
        .animation(.easeInOut(duration: 0.3), value: quiet)
    }

    /// Gone, a little to that side.
    private struct Away: ViewModifier {
        let gone: Bool
        let by: CGFloat
        @Environment(\.still) private var still

        init(_ gone: Bool, by: CGFloat) { (self.gone, self.by) = (gone, by) }

        func body(content: Content) -> some View {
            content.offset(y: gone && !still ? by : 0).opacity(gone ? 0 : 1).allowsHitTesting(!gone).accessibilityHidden(gone)
        }
    }

    /// Without anybody else's camera: everybody on the line, or what's shared with the line under it.
    @ViewBuilder
    private func everybody(_ mates: [CallMate], _ screen: Tile?) -> some View {
        let yours = call.cameras.shapes[CallMate.yours]
        if let screen {
            VStack(spacing: 0) {
                // It gets the room.
                sharedScreen(screen)
                // On a phone that's on its side there's none left for anything else.
                if high != .compact {
                    CallLine(call: call, motion: call.page.strip, mates: mates, mine: yours, strip: true, onTurn: calls.switchCamera)
                        .frame(height: 122)
                }
            }
        } else {
            CallLine(call: call, motion: call.page.line, mates: mates, mine: yours, onTurn: calls.switchCamera)
        }
    }

    /// Less important words, over a picture.
    private static let soft = Color(red: 0xE2 / 255, green: 0xDB / 255, blue: 0xCF / 255)
    /// How much of a button there's to see over one.
    private var there: Double { pictures ? 0.85 : 1 }

    private func head(bell: Bool) -> some View {
        HStack(spacing: 2) {
            SignButton("Back to Chat", .arrowLeft) { call.hidden = true }.foregroundStyle(pictures ? .ink : .dim)
            Group {
                // Till then it's under their face.
                if !waits {
                    VStack(alignment: .leading, spacing: 0) {
                        Text(call.title).font(.look(16.5, .bold)).lineLimit(1)
                        HStack(spacing: 5) {
                            Image(sign: .lockKeyhole, says: "End-to-end encrypted").across(13)
                            let people = call.tiles.filter { !$0.screen }.count
                            if let since = call.since {
                                Text(since, style: .timer).monospacedDigit().fixedSize()
                            } else {
                                // The lock says so already.
                                Text(call.dm ? "Encrypted" : "End-to-end encrypted").accessibilityHidden(true)
                            }
                            if people > 2 { Text("· \(people) people") }
                        }
                        .font(.look(13, like: .footnote))
                        .foregroundStyle(pictures ? Self.soft : .dim)
                    }
                    .allowsHitTesting(false)
                }
            }
            .padding(.leading, 4)
            Spacer(minLength: 8)
            // Under a shared screen there's no room for it on your own picture.
            if !pictures, call.camera, others.contains(where: \.screen) {
                headButton("Switch Camera", .switchCamera, calls.switchCamera)
            }
            if bell { headButton("Ring Somebody", .bell, lit: belling ? Hues.of(call.title).middle : nil) { belling = true } }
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

    private func headButton(_ title: String, _ sign: Sign, lit: Color? = nil, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(sign: sign).across(21).frame(width: 44, height: 40).background(lit ?? .up.opacity(there), in: .rect(cornerRadius: 11))
                .padding(.vertical, 4)
                .contentShape(.rect)
        }
        .buttonStyle(.dims)
        .accessibilityLabel(title)
    }

    /// What's worth knowing right now, and isn't said beside anybody's name.
    private var notes: some View {
        VStack(spacing: 6) {
            if let status = call.status {
                if !others.isEmpty { note(status, .warned) }
            } else if call.tooSlow {
                note("Your connection is too slow for video right now", .warned)
            } else if me?.trouble != nil {
                note("Your connection is weak", .warned)
            }
            // Among pictures there's only room for a sign beside them.
            if pictures { ForEach(others.filter { $0.undecryptable && !$0.screen }) { note("Can't decrypt \($0.name)", .bad) } }
            if call.deafened { note("You can't hear anyone", .bad) }
        }
        .frame(maxWidth: .infinity)
        .padding(.horizontal, 12)
        .dynamicTypeSize(...DynamicTypeSize.accessibility1)
        .allowsHitTesting(false)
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
        let button = FullScreenButton { setFullScreen(screen) }
        return VStack(spacing: 9) {
            zoomable(screen)
                .aspectRatio(screen.size ?? CGSize(width: 16, height: 9), contentMode: .fit)
                .clipShape(.rect(cornerRadius: 14))
                .overlay(alignment: .bottomTrailing) {
                    // Nobody is beside it then.
                    if high == .compact {
                        HStack(spacing: 6) {
                            VolumeButton(page: call.page, tiles: call.tiles.sounds(from: screen, everybody: true), everybody: true)
                            button
                        }
                        .padding(8)
                    }
                }
            if high != .compact {
                HStack(spacing: 6) {
                    HStack(spacing: 9) {
                        Avatar(name: name, size: 24, picture: model.picture(screen.userId))
                        Text("\(name) is sharing").font(.look(14, .semibold, like: .subheadline)).foregroundStyle(.ink).lineLimit(1)
                    }
                    Spacer(minLength: 8)
                    VolumeButton(page: call.page, tiles: call.tiles.sounds(from: screen))
                    button
                }
                .padding(.horizontal, 4)
            }
        }
        .padding(.horizontal, 8)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .dynamicTypeSize(...Self.fits)
    }

    /// A shared screen that can be zoomed into; in full screen a tap shows or hides the buttons.
    private func zoomable(_ screen: Tile) -> some View {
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
            TileView(tile: screen).allowsHitTesting(false)
        }
    }

    // MARK: On the whole display

    private func fullDisplay(_ screen: Tile) -> some View {
        ZStack {
            // The picture fills the display; its buttons keep clear of the edges.
            zoomable(screen).ignoresSafeArea()
            fullScreenButtons(screen)
        }
    }

    /// The way out is always there; it only gets out of the way a little.
    private func fullScreenButtons(_ screen: Tile) -> some View {
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                // There's nobody else to be seen here, but everybody is still heard.
                VolumeButton(page: call.page, tiles: call.tiles.sounds(from: screen, everybody: true), everybody: true)
                    .modifier(Away(!controls, by: 0))
                Spacer()
                Button { setFullScreen(nil) } label: {
                    // The same size either way: a tap as it fades still lands.
                    HStack(spacing: 8) {
                        Image(sign: .minimize2).across(18)
                        Text("Exit Full Screen").font(.look(14.5, .semibold, like: .subheadline))
                    }
                    .padding(.horizontal, 14)
                    .frame(minWidth: 48, minHeight: 46)
                    .onPicture(12)
                    .foregroundStyle(.ink)
                    .contentShape(.rect)
                }
                .accessibilityLabel("Exit Full Screen")
                .opacity(controls ? 1 : 0.5)
                // Half transparent, it leaves its taps to the picture without this.
                .contentShape(.rect)
                .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { exitFrame = $0 }
            }
            Spacer(minLength: 0)
            buttons(captions: false).modifier(Away(!controls, by: 0))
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
                    .overlay { OutputPicker(page: call.page).accessibilityLabel("Audio Output") }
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
                    .background(on ? .ink : leave ? .leave : .higher.opacity(there), in: .rect(cornerRadius: 13))
                if captions {
                    Text(caption ?? label).font(.look(12.5, like: .caption)).lineLimit(1).minimumScaleFactor(0.7)
                        .foregroundStyle(pictures ? Self.soft : .dim)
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

    /// Puts a shared screen (or with `nil`, nothing) on the whole display,
    /// turning the iPhone to suit it even with rotation locked.
    private func setFullScreen(_ screen: Tile?) {
        fullID = screen?.id
        controls = true
        // An iPad shows it well either way up.
        if iPad { return }
        let wide = screen.map { ($0.shape ?? 0) <= 1 } ?? false
        let scene = UIApplication.shared.connectedScenes.first as? UIWindowScene
        scene?.requestGeometryUpdate(.iOS(interfaceOrientations: wide ? .landscape : .portrait)) { _ in }
    }
}

/// Puts a shared screen on the whole display.
struct FullScreenButton: View {
    let action: () -> Void

    var body: some View {
        Button(action: action) { Image(sign: .maximize2).across(18).modifier(Chip()).padding(5).contentShape(.rect) }
            .buttonStyle(.dims)
            .accessibilityLabel("Full Screen")
    }
}

/// Opens the iPhone's own list of what the sound can come out of, from
/// whatever it lies on: it can't be opened any other way.
private struct OutputPicker: UIViewRepresentable {
    let page: CallPage

    func makeCoordinator() -> Coordinator { Coordinator(page) }

    func makeUIView(context: Context) -> AVRoutePickerView {
        let view = AVRoutePickerView()
        view.tintColor = .clear
        view.activeTintColor = .clear
        view.prioritizesVideoDevices = false
        view.delegate = context.coordinator
        return view
    }

    func updateUIView(_: AVRoutePickerView, context: Context) {}

    static func dismantleUIView(_: AVRoutePickerView, coordinator: Coordinator) { coordinator.open = false }

    @MainActor
    final class Coordinator: NSObject, AVRoutePickerViewDelegate {
        private let page: CallPage
        var open = false {
            didSet { if open != oldValue { page.open += open ? 1 : -1 } }
        }

        init(_ page: CallPage) { self.page = page }

        func routePickerViewWillBeginPresentingRoutes(_: AVRoutePickerView) { open = true }

        func routePickerViewDidEndPresentingRoutes(_: AVRoutePickerView) { open = false }
    }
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
    /// A frame in those colours, for a small one over something else.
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
            if let edge { RoundedRectangle(cornerRadius: 14).strokeBorder(edge.ring, lineWidth: 2.5).allowsHitTesting(false) }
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
