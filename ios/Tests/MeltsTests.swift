import SwiftUI
import UIKit
import XCTest

@testable import Tether

/// What changes on a page does so gently.
@MainActor
final class MeltsTests: XCTestCase {
    @Observable
    final class Shown { var ready = false }

    private struct Start: View {
        let shown: Shown
        let onChange: (Animation?) -> Void

        var body: some View {
            Color.clear.sheet(isPresented: .constant(true)) {
                Page("New Chat", .cancel) {
                    Color.clear
                } foot: {
                    let ready = shown.ready
                    MainButton(title: "Start", ready: ready) {}.transaction { if ready { onChange($0.animation) } }
                }
                .window()
            }
        }
    }

    func testAlsoTheFirstChange() async throws {
        let shown = Shown()
        var seen: [Animation?] = []
        let window = UIWindow(windowScene: try XCTUnwrap(UIApplication.shared.connectedScenes.first as? UIWindowScene))
        defer { window.isHidden = true }
        window.rootViewController = UIHostingController(rootView: Start(shown: shown) { seen.append($0) })
        window.makeKeyAndVisible()
        // It begins once it has its width.
        try await Task.sleep(for: .seconds(2))
        XCTAssertTrue(seen.isEmpty)
        shown.ready = true
        try await Task.sleep(for: .milliseconds(500))
        XCTAssertEqual(try XCTUnwrap(seen.first), .turns)
    }
}
