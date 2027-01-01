import UIKit

/// Deprecated for apps, but it's what iOS itself does while it turns.
protocol TakesTouches {
    var isIgnoringInteractionEvents: Bool { get }
    func beginIgnoringInteractionEvents()
    func endIgnoringInteractionEvents()
}

extension UIApplication: TakesTouches {}

/// While the display turns, iOS takes no touches: not until every animation of that has said that it's over. In one of
/// our tests one never did. Everything was drawn as it should be, but nothing could be pressed any more.
@MainActor
enum Turning {
    private static var geometry: NSKeyValueObservation?
    private static var watching: Task<Void, Never>?

    /// From now on touches are taken again a second after a turn began, whatever iOS still waits for.
    static func watch() {
        NotificationCenter.default.addObserver(forName: UIScene.willConnectNotification, object: nil, queue: .main) { note in
            MainActor.assumeIsolated {
                // The keyboard gets one of its own.
                guard let scene = note.object as? UIWindowScene, scene.session.role == .windowApplication else { return }
                geometry = scene.observe(\.effectiveGeometry) { scene, _ in MainActor.assumeIsolated { began(scene) } }
            }
        }
    }

    private static func began(_ scene: UIWindowScene) {
        watching?.cancel()
        watching = Task {
            let app: TakesTouches = UIApplication.shared
            // It takes a third of a second, but a busy phone gets to it late: so it's asked more than once.
            guard (try? await Task.sleep(for: .milliseconds(600))) != nil else { return }
            for _ in 1...4 {
                if !app.isIgnoringInteractionEvents { return }
                guard (try? await Task.sleep(for: .milliseconds(100))) != nil else { return }
            }
            while app.isIgnoringInteractionEvents { app.endIgnoringInteractionEvents() }
            // And nothing can be pressed through the empty view that it puts over the keyboard's window for as long.
            for window in scene.windows {
                for cover in window.subviews where cover.isMember(of: UIView.self) && cover.subviews.isEmpty && cover.frame == window.bounds {
                    cover.removeFromSuperview()
                }
            }
        }
    }
}
