import SwiftUI
import UIKit
import XCTest

@testable import Tether

/// The lines there are to type into, and what stands on the keyboard.
@MainActor
final class EntryTests: XCTestCase {
    enum Field { case name, key }

    @Observable
    final class Typed {
        var name = ""
        var key = ""
        var dots = true
        var field: Field?
    }

    private struct Lines: View {
        @Bindable var typed: Typed

        var body: some View {
            VStack {
                EntryLine(title: "Name", text: $typed.name, focused: $typed.field.at(.name), words: true, key: .next) { typed.field = .key }
                EntryLine(title: "Key", text: $typed.key, focused: $typed.field.at(.key), dots: typed.dots, kind: .password) { typed.field = nil }
            }
        }
    }

    private var window: UIWindow!

    override func setUp() async throws {
        window = UIWindow(windowScene: try XCTUnwrap(UIApplication.shared.connectedScenes.first as? UIWindowScene))
    }

    override func tearDown() async throws {
        window.isHidden = true
        window = nil
    }

    func testTheKeyboardGoesFromLineToLine() async throws {
        let typed = Typed()
        typed.field = .name
        let (name, key) = try await lines(typed)
        try await until("the first one has it") { name.isFirstResponder }
        XCTAssertFalse(Handover.now.going, "Nobody had it before.")
        var gone = false
        let watch = NotificationCenter.default.addObserver(forName: UIResponder.keyboardWillHideNotification, object: nil, queue: nil) { _ in
            gone = true
        }
        defer { NotificationCenter.default.removeObserver(watch) }
        name.insertText("Trail")
        XCTAssertEqual(name.delegate?.textFieldShouldReturn?(name), false)
        try await until("the next one has it") { key.isFirstResponder }
        XCTAssertTrue(Handover.now.going)
        XCTAssertEqual(typed.name, "Trail")
        XCTAssertFalse(gone)
        try await until("it's there") { !Handover.now.going }
        XCTAssertEqual(key.delegate?.textFieldShouldReturn?(key), false)
        try await until("it's closed") { !key.isFirstResponder }
        XCTAssertNil(typed.field)
    }

    func testWhatsTypedStaysWhenItsShownAndHidden() async throws {
        let typed = Typed()
        typed.field = .key
        let (_, key) = try await lines(typed)
        try await until("it has the keyboard") { key.isFirstResponder }
        XCTAssertTrue(key.isSecureTextEntry)
        key.insertText("ab12")
        typed.dots = false
        try await until("it can be read") { !key.isSecureTextEntry }
        key.insertText("c")
        typed.dots = true
        try await until("there are dots again") { key.isSecureTextEntry }
        // iOS would begin anew with this letter.
        key.insertText("d")
        XCTAssertEqual(typed.key, "ab12cd")
    }

    func testAKeyThatWasntUsedIsForgotten() {
        window.isHidden = false
        for used in [false, true] {
            let line = EntryLine.Line()
            (line.textContentType, line.sent) = (.password, used)
            window.addSubview(line)
            line.text = "ab12"
            line.removeFromSuperview()
            XCTAssertEqual(line.text, used ? "ab12" : "")
        }
    }

    private func lines(_ typed: Typed) async throws -> (UITextField, UITextField) {
        window.rootViewController = UIHostingController(rootView: Lines(typed: typed))
        window.makeKeyAndVisible()
        var found: [UITextField] = []
        try await until("both lines are there") {
            found = all(in: window)
            return found.count == 2
        }
        let name = try XCTUnwrap(found.first { $0.accessibilityLabel == "Name" })
        return (name, try XCTUnwrap(found.first { $0 !== name }))
    }

    private func all(in view: UIView) -> [UITextField] { view.subviews.flatMap { ($0 as? UITextField).map { [$0] } ?? all(in: $0) } }

    private func until(_ what: String, _ done: () -> Bool) async throws {
        let end = Date.now.addingTimeInterval(10)
        while !done() {
            guard Date.now < end else { return XCTFail("Waited for nothing: \(what)") }
            try await Task.sleep(for: .milliseconds(10))
        }
    }
}
