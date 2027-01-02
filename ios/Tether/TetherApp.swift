import SwiftUI

@main
struct TetherApp: App {
    @UIApplicationDelegateAdaptor private var delegate: AppDelegate
    @Environment(\.scenePhase) private var phase

    var body: some Scene {
        WindowGroup {
            RootView()
                .environment(delegate.model)
                .onChange(of: phase, initial: true) { delegate.model.phaseChanged(phase) }
        }
    }
}

/// A push can start Tether with nothing on screen, so the account lives
/// here rather than in a view.
final class AppDelegate: NSObject, UIApplicationDelegate {
    let model = AppModel()

    func application(_ application: UIApplication, didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]?) -> Bool {
        // iOS wants these in place by now: else nobody hears of the push, or of the tap on a notification, that started Tether.
        _ = (model.calls, model.notifications, model.sendLater)
        Rehearsal.begin()
        Turning.watch()
        Task { await model.start() }
        return true
    }

    func application(_ application: UIApplication, didRegisterForRemoteNotificationsWithDeviceToken token: Data) {
        model.pushToken = token.hex
        model.registerPush()
    }

    // Not the async version: it answers iOS from a background thread, and
    // iOS can close the app for that.
    func application(
        _ application: UIApplication, didReceiveRemoteNotification info: [AnyHashable: Any],
        fetchCompletionHandler completion: @escaping (UIBackgroundFetchResult) -> Void
    ) {
        Task { @MainActor in completion(await pushed(info)) }
    }

    private func pushed(_ info: [AnyHashable: Any]) async -> UIBackgroundFetchResult {
        let announced = (info["aps"] as? [String: Any])?["alert"] != nil
        model.notifications.sounded = announced
        let fetched = await model.wake(connect: false)
        // Let what arrived be shown before iOS puts Tether back to sleep.
        try? await Task.sleep(for: .seconds(1))
        await model.notifications.settled()
        model.notifications.sounded = false
        if fetched { model.notifications.clearPushed() }
        return fetched ? .newData : .failed
    }
}

struct RootView: View {
    @Environment(AppModel.self) private var model
    /// Whose bar is over the app. What's under the call's page stays as it is while that comes and goes: the bar is there
    /// before the page has gone, and goes once the page is over it.
    @State private var bar: Call?
    /// How far down that page has to go until nothing of it shows.
    @State private var high = 1000.0
    /// Open up here and not on the list: that goes along with the account, and would take their window away in one picture.
    @State private var settings: Settings?

    var body: some View {
        @Bindable var calls = model.calls
        let call = model.calls.active
        ZStack {
            // What somebody shows goes on in a small window over other apps.
            if let call { ShrinksFrom(window: call.small).ignoresSafeArea().accessibilityHidden(true).id(call.uuid) }
            // Above the app, not over it: navigation bars ignore insets and
            // would end up, back button and all, behind the bar.
            VStack(spacing: 0) {
                if let bar { CallBar(call: bar) }
                ZStack { content }
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .melts(with: [model.client == nil, model.signedOut, model.problem == nil, model.starting])
            }
            // While the call covers it, nobody has it read out.
            .leftOut(while: call?.hidden == false)
            // Still there to watch, in a corner. What's on its way out would lie under the rest without a place of its own.
            if let call, call.hidden { WatchedView(call: call).transition(.opacity).zIndex(1) }
            if let call, !call.hidden { CallView(call: call).transition(.fromBelow(high)).zIndex(2) }
        }
        // Answered somewhere else, it's there already as Tether comes into sight.
        .animation(UIApplication.shared.applicationState == .active ? .default : nil, value: call?.hidden)
        .onChange(of: call?.hidden, initial: true) { changeBar() }
        .onGeometryChange(for: Double.self) { $0.size.height + $0.safeAreaInsets.top + $0.safeAreaInsets.bottom } action: { high = $0 }
        .sheet(item: $settings) { AccountView(client: $0.client) }
        .onChange(of: model.client == nil || model.signedOut) { settings = nil }
        .saying($calls.said)
        .foregroundStyle(.ink)
        .font(.look(16))
        .environment(\.mine, mine)
        .modifier(AsChosen())
        .tint(mine.line)
        .background { Color.side.ignoresSafeArea() }
        .preferredColorScheme(.dark)
        .alert(
            calls.notice ?? "",
            isPresented: Binding { calls.notice != nil } set: { if !$0 { calls.notice = nil } }
        ) {
            Button("OK") {}
        }
    }

    private func changeBar() {
        guard let call = model.calls.active else { return withAnimation { bar = nil } }
        if call.hidden { return withTransaction(.still) { bar = call } }
        guard bar != nil else { return }
        Task {
            try? await Task.sleep(for: .milliseconds(600))
            if model.calls.active?.hidden != true { withTransaction(.still) { bar = nil } }
        }
    }

    /// Your own colour, once it's known who you are.
    private var mine: Hue { model.client.map { Hues.of($0.account().username) } ?? Hue(1) }

    @ViewBuilder
    private var content: some View {
        if let client = model.client, model.signedOut {
            SignedOutView(username: client.account().username)
        } else if let client = model.client {
            ConversationsView(client: client, settings: $settings)
        } else if let problem = model.problem {
            NotOpenedView(problem: problem)
        } else if model.starting {
            Starting()
        } else {
            OnboardingView()
        }
    }
}

/// Whose settings are open.
struct Settings: Identifiable {
    let client: TetherClient
    var id: ObjectIdentifier { ObjectIdentifier(client) }
}

/// Opening the account hardly ever takes so long that there's something to say about it.
private struct Starting: View {
    @State private var long = false

    var body: some View {
        ProgressView()
            .opacity(long ? 1 : 0)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .task {
                guard (try? await Task.sleep(for: .milliseconds(700))) != nil else { return }
                withAnimation { long = true }
            }
    }
}

/// From under the display, and back down there. Everything on it has its place from the beginning, as if it had come
/// already: only what's been drawn moves. Else it would all be laid out anew for each picture on the way, and with other
/// room at its edges each time.
private struct FromBelow: GeometryEffect {
    let high: Double
    var far: Double
    var animatableData: Double {
        get { far }
        set { far = newValue }
    }

    func effectValue(size: CGSize) -> ProjectionTransform { ProjectionTransform(CGAffineTransform(translationX: 0, y: far * high)) }
}

extension AnyTransition {
    fileprivate static func fromBelow(_ high: Double) -> AnyTransition {
        .modifier(active: FromBelow(high: high, far: 1).ignoredByLayout(), identity: FromBelow(high: high, far: 0).ignoredByLayout())
    }
}
