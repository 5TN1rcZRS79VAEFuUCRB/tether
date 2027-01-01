@testable import Tether
import XCTest

final class TurningTests: XCTestCase {
    /// As if one of a turn's animations had never told iOS that it's over: then it takes no touches for good.
    @MainActor
    func testTouchesComeBackAfterATurn() async throws {
        try XCTSkipIf(UIDevice.current.userInterfaceIdiom == .pad, "an iPad turns only when it's turned")
        let app: TakesTouches = UIApplication.shared
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.first as? UIWindowScene)
        // The keyboard has been out.
        let field = UITextField()
        scene.windows.first?.addSubview(field)
        XCTAssert(field.becomeFirstResponder())
        try await Task.sleep(for: .seconds(0.5))
        field.removeFromSuperview()

        scene.requestGeometryUpdate(.iOS(interfaceOrientations: .landscape))
        try await until(app.isIgnoringInteractionEvents, for: 5)
        XCTAssert(app.isIgnoringInteractionEvents, "iOS takes no touches while it turns")
        app.beginIgnoringInteractionEvents()
        let window = try XCTUnwrap(scene.windows.last)
        let cover = UIView(frame: window.bounds)
        cover.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        window.addSubview(cover)
        try await Task.sleep(for: .seconds(0.5))
        XCTAssert(app.isIgnoringInteractionEvents, "the turn is over, and iOS doesn't know")
        try await until(!app.isIgnoringInteractionEvents, for: 5)
        XCTAssertFalse(app.isIgnoringInteractionEvents, "touches are taken again")
        XCTAssertNil(cover.superview, "and there's nothing over the buttons")

        // The next one is like any other.
        scene.requestGeometryUpdate(.iOS(interfaceOrientations: .portrait))
        try await until(app.isIgnoringInteractionEvents, for: 5)
        XCTAssert(app.isIgnoringInteractionEvents, "it turns back")
        try await until(!app.isIgnoringInteractionEvents, for: 5)
        XCTAssertFalse(app.isIgnoringInteractionEvents, "and touches are taken again")
    }

    @MainActor
    private func until(_ met: @autoclosure () -> Bool, for seconds: Double) async throws {
        let end = Date.now.addingTimeInterval(seconds)
        while !met(), Date.now < end { try await Task.sleep(for: .milliseconds(20)) }
    }
}
