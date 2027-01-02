import SwiftUI
import UIKit
import XCTest

@testable import Tether

/// A picture's way from its place in a chat to the whole screen, and back.
@MainActor
final class FlightTests: XCTestCase {
    private var window: UIWindow!
    private let room = CGRect(x: 0, y: 0, width: 400, height: 800)

    override func setUp() async throws {
        window = UIWindow(windowScene: try XCTUnwrap(UIApplication.shared.connectedScenes.first as? UIWindowScene))
        window.rootViewController = UIViewController()
        window.isHidden = false
    }

    override func tearDown() async throws {
        window.isHidden = true
        window = nil
        Origins.shared.away = nil
    }

    func testAsLargeAsTheScreenLetsIt() {
        XCTAssertEqual(Flight.fit(CGSize(width: 1600, height: 1000), in: room), CGRect(x: 0, y: 275, width: 400, height: 250))
        XCTAssertEqual(Flight.fit(CGSize(width: 10, height: 40), in: room), CGRect(x: 100, y: 0, width: 200, height: 800))
        let place = CGRect(x: 10, y: 20, width: 100, height: 100)
        XCTAssertEqual(Flight.fill(CGSize(width: 1600, height: 1000), place), CGRect(x: -20, y: 20, width: 160, height: 100))
        XCTAssertEqual(Flight.fit(.zero, in: room), room)
    }

    func testGoesOnAsFastAsTheFinger() {
        let here = CGRect(x: 50, y: 500, width: 100, height: 100), there = CGRect(x: 0, y: 50, width: 200, height: 0)
        XCTAssertEqual(Flight.pace(CGPoint(x: 0, y: -1000), from: here, to: there), 2, accuracy: 0.001)
        XCTAssertEqual(Flight.pace(CGPoint(x: 0, y: 1000), from: here, to: there), -2, accuracy: 0.001)
        XCTAssertEqual(Flight.pace(CGPoint(x: 1000, y: 0), from: here, to: there), 0, accuracy: 0.001)
        XCTAssertEqual(Flight.pace(CGPoint(x: 0, y: -1_000_000), from: here, to: there), 24)
        XCTAssertEqual(Flight.pace(CGPoint(x: 0, y: 1_000_000), from: here, to: there), -12)
        XCTAssertEqual(Flight.pace(CGPoint(x: 0, y: 1000), from: here, to: here), 0)
    }

    func testKnowsWhereAPictureIs() async throws {
        // As in a chat's list: what's above it is cut off.
        let list = UIView(frame: CGRect(x: 0, y: 100, width: 300, height: 400))
        list.clipsToBounds = true
        window.addSubview(list)
        let picture = place("a", CGRect(x: 40, y: 50, width: 200, height: 100), in: list)
        try await settle()
        var origin = try XCTUnwrap(Origins.shared.find("a"))
        XCTAssertEqual(origin.all, CGRect(x: 40, y: 150, width: 200, height: 100))
        XCTAssertEqual(origin.seen, origin.all)
        XCTAssertEqual(origin.corner, 13)
        XCTAssertEqual(origin.corners, [.layerMinXMinYCorner, .layerMaxXMinYCorner, .layerMinXMaxYCorner, .layerMaxXMaxYCorner])

        picture.view.frame.origin.y = -40
        origin = try XCTUnwrap(Origins.shared.find("a"))
        XCTAssertEqual(origin.all, CGRect(x: 40, y: 60, width: 200, height: 100))
        XCTAssertEqual(origin.seen, CGRect(x: 40, y: 100, width: 200, height: 60))
        XCTAssertEqual(origin.corners, [.layerMinXMaxYCorner, .layerMaxXMaxYCorner])

        // Nobody would see where it comes from.
        picture.view.frame.origin.y = -80
        XCTAssertNil(Origins.shared.find("a"))
        XCTAssertNil(Origins.shared.find("b"))
    }

    /// In the chat and among all of its pictures, for one: it goes where more of it shows.
    func testTheSamePictureTwice() async throws {
        let list = UIView(frame: CGRect(x: 0, y: 100, width: 300, height: 400))
        list.clipsToBounds = true
        window.addSubview(list)
        let half = place("a", CGRect(x: 40, y: -45, width: 100, height: 100), in: list)
        let whole = place("a", CGRect(x: 160, y: 200, width: 100, height: 100), in: list)
        try await settle()
        XCTAssertEqual(Origins.shared.find("a")?.all.minX, 160)
        whole.view.removeFromSuperview()
        XCTAssertEqual(Origins.shared.find("a")?.all.minX, 40)
        half.view.removeFromSuperview()
        XCTAssertNil(Origins.shared.find("a"))
    }

    func testThereAndBack() async throws {
        let flight = Flight()
        flight.air.frame = window.bounds
        window.addSubview(flight.air)
        let image = UIGraphicsImageRenderer(size: CGSize(width: 160, height: 100)).image { $0.fill(CGRect(x: 0, y: 0, width: 160, height: 100)) }
        let place = CGRect(x: 40, y: 150, width: 200, height: 100)
        let origin = Origins.Origin(all: place, seen: CGRect(x: 40, y: 190, width: 200, height: 60), corner: 13)
        let large = Flight.fit(image.size, in: window.bounds)
        let flying = try XCTUnwrap(flight.air.subviews.first)

        let there = expectation(description: "there")
        flight.arrive(image, from: origin) { there.fulfill() }
        try await Task.sleep(for: .milliseconds(20))
        // It begins where it was, and what's behind it gets dark on the way.
        let start = try XCTUnwrap(flying.layer.presentation()).frame
        XCTAssertLessThan(start.width, (place.width + large.width) / 2)
        XCTAssertLessThan(start.minY, large.minY)
        await fulfillment(of: [there], timeout: 3)
        XCTAssertEqual(flying.frame, large)
        XCTAssertEqual(flight.ground.alpha, 1)
        XCTAssertFalse(flying.isHidden)
        flight.arrived()
        try await Task.sleep(for: .milliseconds(200))
        XCTAssertTrue(flying.isHidden)

        flight.pulled(200)
        XCTAssertEqual(flight.ground.alpha, 0.5, accuracy: 0.01)
        flight.pulled(4000)
        XCTAssertEqual(flight.ground.alpha, 0.3, accuracy: 0.01)

        let (landed, back) = (expectation(description: "landed"), expectation(description: "back"))
        flight.leave(Lifted(image: image, frame: large.offsetBy(dx: 0, dy: 200)), to: origin, speed: CGPoint(x: 0, y: 500)) {
            // The one in the chat is drawn again under it, before it goes.
            XCTAssertEqual(flying.alpha, 1)
            landed.fulfill()
        } then: {
            XCTAssertEqual(flying.alpha, 0)
            back.fulfill()
        }
        await fulfillment(of: [landed, back], timeout: 3, enforceOrder: true)
        XCTAssertEqual(flying.frame, origin.seen)
        XCTAssertEqual(flying.layer.cornerRadius, 13)
        XCTAssertEqual(flight.ground.alpha, 0)
        // All of it is where all of it is in the chat, though only a part of that shows.
        let picture = try XCTUnwrap(flying.subviews.first)
        XCTAssertEqual(picture.convert(picture.bounds, to: nil).midY, place.midY, accuracy: 0.01)
        XCTAssertFalse(flying.isHidden)
    }

    /// Scrolled away meanwhile, or a video whose picture isn't known: it ends all the same.
    func testNowhereToGo() async throws {
        let flight = Flight()
        flight.air.frame = window.bounds
        window.addSubview(flight.air)
        let image = UIGraphicsImageRenderer(size: CGSize(width: 10, height: 10)).image { _ in }
        for lifted in [nil, Lifted(image: image, frame: CGRect(x: 0, y: 100, width: 300, height: 300))] {
            flight.ground.alpha = 1
            let (landed, gone) = (expectation(description: "landed"), expectation(description: "gone"))
            flight.leave(lifted, to: nil, speed: .zero) { landed.fulfill() } then: { gone.fulfill() }
            await fulfillment(of: [landed, gone], timeout: 3, enforceOrder: true)
            XCTAssertEqual(flight.ground.alpha, 0)
        }
    }

    private func place(_ id: String, _ frame: CGRect, in view: UIView) -> UIHostingController<some View> {
        let picture = UIHostingController(rootView: Color.red.origin(of: id, corner: 13).ignoresSafeArea())
        picture.view.frame = frame
        view.addSubview(picture.view)
        return picture
    }

    private func settle() async throws {
        window.layoutIfNeeded()
        try await Task.sleep(for: .milliseconds(50))
    }
}
