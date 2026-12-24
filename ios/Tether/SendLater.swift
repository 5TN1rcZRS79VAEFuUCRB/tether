import BackgroundTasks
import UIKit

/// Sends what still has to go when Tether is left: at once, for the half
/// minute or so iOS allows, and what's left then whenever iOS starts Tether
/// for it.
@MainActor
final class SendLater {
    /// iOS runs the one when it thinks Tether is about to be opened, the
    /// other when the iPhone isn't used and has a connection.
    private nonisolated static let refresh = "xyz.t3500000.tether.refresh"
    private nonisolated static let send = "xyz.t3500000.tether.send"

    private unowned let model: AppModel
    private var background = UIBackgroundTaskIdentifier.invalid

    /// iOS wants to hear of these before the app has started.
    init(model: AppModel) {
        self.model = model
        for id in [Self.refresh, Self.send] {
            BGTaskScheduler.shared.register(forTaskWithIdentifier: id, using: .main) { task in
                MainActor.assumeIsolated { self.run(task) }
            }
        }
    }

    /// Tether isn't on screen (any more).
    func left() {
        guard model.client != nil, background == .invalid else { return }
        background = UIApplication.shared.beginBackgroundTask { MainActor.assumeIsolated { self.end() } }
        Task {
            if await model.anythingToSend() {
                ask()
                if await model.finishSending() { cancel() }
            }
            end()
        }
    }

    private func end() {
        guard background != .invalid else { return }
        UIApplication.shared.endBackgroundTask(background)
        background = .invalid
    }

    private func ask() {
        // Not on a simulator, and not with Background App Refresh off.
        try? BGTaskScheduler.shared.submit(BGAppRefreshTaskRequest(identifier: Self.refresh))
        let request = BGProcessingTaskRequest(identifier: Self.send)
        request.requiresNetworkConnectivity = true
        try? BGTaskScheduler.shared.submit(request)
    }

    private func cancel() {
        for id in [Self.refresh, Self.send] { BGTaskScheduler.shared.cancel(taskRequestWithIdentifier: id) }
    }

    private func run(_ task: BGTask) {
        var over = false
        func finish(_ done: Bool) {
            guard !over else { return }
            over = true
            if done { cancel() } else { ask() }
            task.setTaskCompleted(success: done)
        }
        task.expirationHandler = { DispatchQueue.main.async { MainActor.assumeIsolated { finish(false) } } }
        Task { finish(await model.finishSending()) }
    }
}
