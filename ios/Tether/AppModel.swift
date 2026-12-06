import Combine
import SwiftUI

/// The signed-in account, if any, and everything that happens to it.
@MainActor @Observable
final class AppModel {
    private(set) var client: TetherClient?
    /// Still opening the account on this iPhone.
    private(set) var starting = true
    /// The account on this iPhone couldn't be opened.
    private(set) var problem: String?
    /// Tether is on screen.
    private(set) var active = false

    @ObservationIgnored let events = PassthroughSubject<Event, Never>()
    @ObservationIgnored private var started = false
    /// Goes up when someone's picture changes, so what shows pictures redraws.
    private var pictureVersion = 0
    @ObservationIgnored private var pictures: [String: UIImage?] = [:]

    var serverURL: String {
        #if DEBUG
        if let server = ProcessInfo.processInfo.environment["TETHER_SERVER"] { return server }
        #endif
        return "https://t.3500000.xyz"
    }

    private var deviceName: String { UIDevice.current.model }

    func start() async {
        if started { return }
        started = true
        do {
            let config = try config()
            if try accountExists(config: config) {
                signedIn(try await open(config: config))
            }
        } catch {
            problem = error.text
        }
        starting = false
    }

    /// Live while Tether is open.
    func phaseChanged(_ phase: ScenePhase) {
        active = phase == .active
        switch phase {
        case .active:
            guard let client else { return }
            client.connect()
            Task { try? await client.sync() }
        case .background:
            client?.disconnect()
        default:
            break
        }
    }

    func signUp(username: String) async throws {
        signedIn(try await register(
            config: config(), username: username, deviceName: deviceName, platform: "ios"
        ))
    }

    func startLinking() async throws -> PendingLink {
        try await beginLink(config: config(), deviceName: deviceName, platform: "ios")
    }

    func finishLinking(_ pending: PendingLink) async throws {
        signedIn(try await pending.wait())
    }

    /// Restore an account with its recovery key; its other devices are signed out.
    func restore(username: String, recoveryKey: String) async throws {
        signedIn(try await recover(
            config: config(), username: username, recoveryKey: recoveryKey, deviceName: deviceName, platform: "ios"
        ))
    }

    private func signedIn(_ client: TetherClient) {
        client.listen(listener: Listener { [weak self] event in
            // In order, unlike a Task for each.
            DispatchQueue.main.async { MainActor.assumeIsolated { self?.heard(event) } }
        })
        self.client = client
        if active { client.connect() }
    }

    private func heard(_ event: Event) {
        if case .pictureChanged(let id) = event {
            pictures[id] = nil
            pictureVersion += 1
        }
        events.send(event)
    }

    private func config() throws -> ClientConfig {
        // The database key never leaves this iPhone, so a backup of the
        // database couldn't be opened anywhere else.
        var folder = URL.applicationSupportDirectory.appending(path: "account")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try folder.setResourceValues(values)
        return ClientConfig(serverUrl: serverURL, dataDir: folder.path(percentEncoded: false), dbKey: try DatabaseKey.get())
    }

    /// Someone's profile picture (or a group's, by its id), once this iPhone has it.
    func picture(_ id: String?) -> UIImage? {
        _ = pictureVersion
        guard let id, let client else { return nil }
        if let known = pictures[id] { return known }
        let image = (try? client.picture(id: id)).flatMap { $0 }.flatMap(UIImage.init(data:))
        pictures.updateValue(image, forKey: id)
        return image
    }
}

private final class Listener: EventListener {
    private let hear: @Sendable (Event) -> Void

    init(_ hear: @escaping @Sendable (Event) -> Void) {
        self.hear = hear
    }

    func onEvent(event: Event) {
        hear(event)
    }
}

extension Error {
    /// What went wrong, for people.
    var text: String {
        switch self as? TetherError {
        case .Server(let message), .Network(let message), .Storage(let message), .Crypto(let message),
             .Invalid(let message), .NotFound(let message), .KeyChanged(let message):
            message
        case nil:
            localizedDescription
        }
    }
}

/// Run blocking work (the core's database calls) off the main thread.
func offMain<T: Sendable>(_ work: @escaping @Sendable () throws -> T) async throws -> T {
    try await Task.detached(priority: .userInitiated) { try work() }.value
}
