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
        _ = model.sendLater
        Rehearsal.begin()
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

    var body: some View {
        @Bindable var calls = model.calls
        let call = model.calls.active
        ZStack {
            // What somebody shows goes on in a small window over other apps.
            if let call { ShrinksFrom(window: call.small).ignoresSafeArea().accessibilityHidden(true).id(call.uuid) }
            // Above the app, not over it: navigation bars ignore insets and
            // would end up, back button and all, behind the bar.
            VStack(spacing: 0) {
                if let call, call.hidden { CallBar(call: call) }
                content.frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            // While the call covers it, nobody has it read out.
            .accessibilityHidden(call?.hidden == false)
            // Still there to watch, in a corner.
            if let call, call.hidden { WatchedView(call: call).transition(.opacity) }
            // It comes in as one, also what's on it a moment later: everybody's faces.
            if let call, !call.hidden { CallView(call: call).geometryGroup().transition(.move(edge: .bottom)) }
        }
        .animation(.default, value: call?.hidden)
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

    /// Your own colour, once it's known who you are.
    private var mine: Hue { model.client.map { Hues.of($0.account().username) } ?? Hue(1) }

    @ViewBuilder
    private var content: some View {
        if let client = model.client, model.signedOut {
            SignedOutView(username: client.account().username)
        } else if let client = model.client {
            ConversationsView(client: client)
        } else if let problem = model.problem {
            NotOpenedView(problem: problem)
        } else if model.starting {
            ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            OnboardingView()
        }
    }
}
