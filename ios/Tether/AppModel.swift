import Combine
import Network
import SwiftUI

/// The signed-in account, if any, and everything that happens to it.
@MainActor @Observable
final class AppModel {
    private(set) var client: TetherClient?
    /// Still opening the account on this iPhone.
    private(set) var starting = true
    /// The account on this iPhone couldn't be opened.
    private(set) var problem: String?
    /// This iPhone was removed from the account: what's on it is out of sight
    /// until it's erased.
    private(set) var signedOut = false
    /// Tether is on screen.
    private(set) var active = false
    /// The phone has a connection of some kind.
    private(set) var online = true
    @ObservationIgnored private let network = NWPathMonitor()

    @ObservationIgnored let events = PassthroughSubject<Event, Never>()
    @ObservationIgnored private(set) lazy var calls = Calls(model: self)
    @ObservationIgnored private(set) lazy var notifications = Notifications(model: self)
    @ObservationIgnored private(set) lazy var sendLater = SendLater(model: self)
    @ObservationIgnored private(set) lazy var emojis = Emojis { [weak self] in self?.client }
    @ObservationIgnored private var opening: Task<Void, Never>?
    /// The conversation that's open. It needs no notifications, unless a call
    /// is over it.
    @ObservationIgnored var visible: String?
    @ObservationIgnored var pushToken: String?
    /// A new recovery key is on screen. It's shown once, so nothing closes it.
    @ObservationIgnored var showingKey = false
    /// Whether there's a recovery key, and your devices, as last heard: opened again, the settings are right from the start.
    /// Nil and none until the server has said.
    var hasKey: Bool?
    var devices: [Device] = []
    /// A notification asked to open this conversation.
    var openRequest: String?
    /// Goes up when someone's picture changes, so what shows pictures redraws.
    private var pictureVersion = 0
    @ObservationIgnored private var pictures: [String: UIImage?] = [:]
    /// Everybody in your chats, by name.
    @ObservationIgnored var ids: [String: String] = [:]
    /// What's picked to send, by chat.
    @ObservationIgnored private var picked: [String: Picks] = [:]
    /// Chats that became part of another with the same person, as both began
    /// one at the same moment, and which that is.
    private(set) var partOf: [String: String] = [:]
    /// How often Tether was left: iOS stops some work then.
    @ObservationIgnored private(set) var timesLeft = 0
    /// Tells the notification extension the app is fetching messages itself.
    @ObservationIgnored private let live = Shared.LiveMark()

    var serverURL: String {
        #if DEBUG
        if let server = ProcessInfo.processInfo.environment["TETHER_SERVER"] { return server }
        #endif
        return "https://t.3500000.xyz"
    }

    init() {
        network.pathUpdateHandler = { [weak self] path in
            let online = path.status == .satisfied
            DispatchQueue.main.async { MainActor.assumeIsolated { if self?.online != online { self?.online = online } } }
        }
        network.start(queue: .main)
        Outgoing.clear()
    }

    func picks(_ conversation: String) -> Picks {
        if let known = picked[conversation] { return known }
        let new = Picks(model: self)
        picked[conversation] = new
        return new
    }

    /// The chat became part of that one: what's being written in it, and picked
    /// to send, goes along.
    func goOn(in kept: String, from chat: String) {
        guard partOf[chat] != kept else { return }
        Drafts.move(from: chat, to: kept)
        if let files = picked.removeValue(forKey: chat), files.any { picked[kept] = files }
        if visible == chat { visible = kept }
        partOf[chat] = kept
    }

    private var deviceName: String { UIDevice.current.model }

    /// Open the account on this iPhone, if there is one.
    func start() async {
        if client != nil { return }
        if let opening { return await opening.value }
        let task = Task {
            do {
                let config = try config()
                if try accountExists(config: config) {
                    signedIn(try await open(config: config))
                }
                problem = nil
            } catch {
                // Such as a call before the first unlock after a restart;
                // opening the app tries again.
                problem = error.text
            }
            starting = false
        }
        opening = task
        await task.value
        opening = nil
    }

    /// It couldn't be opened, and somebody would like it to be.
    func tryAgain() async {
        starting = true
        problem = nil
        await start()
    }

    /// A push arrived: fetch what's waiting.
    @discardableResult
    func wake(connect: Bool) async -> Bool {
        await start()
        guard let client else { return false }
        if connect { client.connect() }
        return (try? await client.sync()) != nil
    }

    /// Whether something said here still has to reach the others.
    func anythingToSend() async -> Bool {
        guard let client else { return false }
        return (try? await offMain { try client.anythingToSend() }) == true
    }

    /// Fetch and send everything that's waiting. Whether that's all done.
    func finishSending() async -> Bool {
        await start()
        guard let client else { return problem == nil }
        return (try? await client.finishSending()) == true
    }

    /// Read without opening it: from the list, or its notification.
    func read(_ conversation: String) async {
        await start()
        guard let client else { return }
        _ = try? await offMain { try client.markRead(conversationId: conversation) }
        notifications.clear(conversation)
        events.send(.conversationsChanged)
        try? await client.sendReadReceipt(conversationId: conversation)
        if !active { sendLater.left() }
    }

    /// Answered from its notification.
    func reply(_ text: String, in conversation: String) async {
        await start()
        do {
            guard let client else { throw TetherError.Invalid(message: problem ?? "You're signed out.") }
            _ = try await client.sendReply(conversationId: conversation, text: text, replyTo: nil)
            await read(conversation)
        } catch {
            // In the chat too, as "Not sent", to try again there.
            notifications.notSent(error.text, conversation)
        }
    }

    /// Call someone back, from the notification that they called.
    func call(_ conversation: String, video: Bool) async {
        await start()
        openRequest = conversation
        guard let chat = try? client?.conversation(conversationId: conversation) else { return }
        calls.start(chat, video: video)
    }

    /// Get into the call that somebody started there, from its notification. Tether may have slept since, and the call be
    /// over: that's found out first, unless it takes long.
    func join(_ conversation: String) async {
        await start()
        guard let client else { return }
        openRequest = conversation
        await Notice.within(seconds: 3) { try? await client.sync() }
        guard let chat = try? client.conversation(conversationId: conversation) else { return }
        guard let call = chat.call else { return calls.said = "The call is over." }
        // Only heard: nobody is filmed by surprise.
        calls.start(chat, callId: call.callId, video: false)
    }

    /// Tell the server where to send pushes.
    func registerPush() {
        guard let client, pushToken != nil || calls.voipToken != nil else { return }
        let (token, voip) = (pushToken, calls.voipToken)
        // The notification extension shows messages (see `Shared`). Another server may not have this app's keys, and then
        // needs to know whose they are.
        Task { try? await client.registerPush(service: "apns-nse", token: token, voipToken: voip, app: Bundle.main.bundleIdentifier) }
    }

    /// Nobody sees the chats: there's a call over them.
    private var covered: Bool { calls.active?.hidden == false }

    /// Somebody has the conversation that's open in front of them.
    var reading: Bool { active && !covered }

    /// While Tether is in use here, your other devices don't notify you.
    func useChanged() {
        client?.setInUse(inUse: active || calls.active != nil)
        live.set(client != nil && (active || calls.busy))
    }

    /// A call ended: drop the live connection too if Tether isn't open.
    func callFinished() {
        useChanged()
        if !calls.busy, UIApplication.shared.applicationState == .background { client?.disconnect() }
    }

    /// Live while Tether is open.
    func phaseChanged(_ phase: ScenePhase) {
        active = phase == .active
        if phase == .background { timesLeft += 1 }
        useChanged()
        switch phase {
        case .active:
            Today.shared.look(at: .now)
            guard let client else {
                if problem != nil { Task { await start() } }
                return
            }
            client.connect()
            notifications.clearPushed()
            clearRead()
            Task {
                try? await client.sync()
                // The notification extension may have fetched messages meanwhile.
                events.send(.conversationsChanged)
                clearRead()
            }
        case .background:
            notifications.count()
            Drafts.save()
            if !calls.busy { client?.disconnect() }
            sendLater.left()
        default:
            break
        }
    }

    /// Some servers want an invite code for it.
    func signUp(on server: String, username: String, inviteCode: String?) async throws {
        signedIn(try await register(
            config: config(server), username: username, deviceName: deviceName, platform: "ios", inviteCode: inviteCode
        ))
    }

    func startLinking(on server: String) async throws -> PendingLink {
        try await beginLink(config: config(server), deviceName: deviceName, platform: "ios")
    }

    func finishLinking(_ pending: PendingLink) async throws {
        signedIn(try await pending.wait())
    }

    /// Restore an account with its recovery key; its other devices are signed out.
    func restore(on server: String, username: String, recoveryKey: String) async throws {
        signedIn(try await recover(
            config: config(server), username: username, recoveryKey: recoveryKey, deviceName: deviceName, platform: "ios"
        ))
    }

    /// Delete the account from the server, then everything on this device.
    func deleteAccount(username: String) async throws {
        guard let client else { return }
        try await client.deleteAccount(username: username)
        erase()
    }

    /// Take this device out of the account, and erase it.
    func signOut() async throws {
        guard let client else { return }
        try await client.signOut()
        erase()
    }

    /// Everything of the account on this device goes.
    func erase() {
        calls.hangUp()
        client?.disconnect()
        client = nil
        (signedOut, problem) = (false, nil)
        (hasKey, devices) = (nil, [])
        Drafts.open(nil)
        picked.values.forEach { $0.clear() }
        (picked, partOf) = ([:], [:])
        Outgoing.clear()
        pictures = [:]
        emojis.forget()
        DatabaseKey.delete()
        try? FileManager.default.removeItem(at: Self.folder)
        notifications.clearAll()
    }

    private func signedIn(_ client: TetherClient) {
        client.listen(listener: Listener { [weak self] event in
            // In order, unlike a Task for each.
            DispatchQueue.main.async { MainActor.assumeIsolated { self?.heard(event) } }
        })
        Drafts.open(client)
        signedOut = client.signedOut()
        // Whatever comes first already has its colours.
        if let chats = try? client.conversations() { Hues.shared.know(Hues.given(chats, client)) }
        self.client = client
        Task { await emojis.readOwn() }
        useChanged()
        if active || calls.busy { client.connect() }
        registerPush()
        notifications.ask()
    }

    private func heard(_ event: Event) {
        if case .pictureChanged(let id) = event {
            pictures[id] = nil
            pictureVersion += 1
        }
        calls.heard(event)
        switch event {
        case .conversationsChanged:
            clearRead()
            // The server can have been wrong about that.
            if signedOut, let client { signedOut = client.signedOut() }
        case .signedOut:
            signedOut = true
            calls.hangUp()
            notifications.clearAll()
        case .emojiChanged(let id): emojis.changed(id)
        case .ownEmojisChanged: Task { await emojis.readOwn() }
        case .message: notifications.count()
        case .announced(let announcement):
            if isNews(announcement) { notifications.announce(announcement, late: !isFresh(announcement)) }
        case .announcementChanged(let announcement): notifications.change(announcement)
        case .announcementGone(let conversation, let id): notifications.withdraw(conversation, id)
        default: break
        }
        events.send(event)
    }

    /// Notifications for chats with nothing unread: read here or elsewhere.
    private func clearRead() {
        notifications.clearRead { [weak self] id in
            (try? self?.client?.conversation(conversationId: id))?.unread == 0
        }
    }

    /// Whether something worth a notification isn't on screen already.
    private func isNews(_ announcement: Announcement) -> Bool {
        // In the background (woken by a push) everything new is news; what
        // piled up while iOS kept Tether asleep is merged (see `late`).
        if UIApplication.shared.applicationState == .background { return true }
        // Opening Tether fetches what piled up; the list shows that already.
        // (Not `active`: that's still false while a tap is opening Tether.)
        return isFresh(announcement) && (covered || visible != announcement.conversationId)
    }

    /// Came in just now, not while Tether was kept from running.
    private func isFresh(_ announcement: Announcement) -> Bool {
        Int64(Date.now.timeIntervalSince1970 * 1000) - announcement.at < 60_000
    }

    private static var folder: URL { Shared.folder }

    /// An account that's here already stays on the server it's on.
    private func config(_ server: String? = nil) throws -> ClientConfig {
        // The database key never leaves this iPhone, so a backup of the
        // database couldn't be opened anywhere else.
        Shared.moveOldFolder()
        var folder = Self.folder
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try folder.setResourceValues(values)
        return ClientConfig(serverUrl: server ?? serverURL, dataDir: folder.path(percentEncoded: false), dbKey: try DatabaseKey.get())
    }

    /// Someone's profile picture (or a group's, by its id), once this iPhone has it.
    func picture(_ id: String?) -> UIImage? {
        _ = pictureVersion
        guard let id, let client else { return nil }
        if let known = pictures[id] { return known }
        let image = (try? client.picture(id: id)).flatMap { $0 }.flatMap(face)
        pictures.updateValue(image, forKey: id)
        return image
    }

    /// Read these before anybody asks for them: what's on its way onto the screen would have to wait for each.
    func look(up ids: [String]) async {
        let new = Set(ids).subtracting(pictures.keys)
        guard let client, !new.isEmpty else { return }
        let version = pictureVersion
        let read = try? await offMain {
            new.map { id in (id, (try? client.picture(id: id)).flatMap { $0 }.flatMap(face)) }
        }
        // One of them may have changed meanwhile.
        guard let read, version == pictureVersion, self.client === client else { return }
        for (id, image) in read where !pictures.keys.contains(id) { pictures.updateValue(image, forKey: id) }
    }

    /// The same by their name, of somebody you have a chat with.
    func picture(named name: String) -> UIImage? { picture(ids[name]) }
}

/// Somebody's picture the way a display takes it. One that isn't, like a PNG with a palette, would be converted anew
/// whenever it's drawn after a pause, and hold up everything that moves just then.
func face(_ data: Data) -> UIImage? {
    guard let image = UIImage(data: data), image.size.width > 0, image.size.height > 0 else { return nil }
    let scale = min(512 / max(image.size.width, image.size.height), 1)
    let size = CGSize(width: max((image.size.width * scale).rounded(), 1), height: max((image.size.height * scale).rounded(), 1))
    let format = UIGraphicsImageRendererFormat()
    format.scale = 1
    format.preferredRange = .standard
    return UIGraphicsImageRenderer(size: size, format: format).image { _ in image.draw(in: CGRect(origin: .zero, size: size)) }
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
             .Invalid(let message), .NotFound(let message), .KeyChanged(let message), .InviteNeeded(let message):
            message
        case nil:
            localizedDescription
        }
    }
}

/// Reads something again each time it may have changed. Meanwhile it may once more, or many times: that's one more time in the end.
@MainActor
final class Again {
    private var stale = false
    private var reading = false

    func read(_ reload: @escaping @MainActor () async -> Void) {
        stale = true
        guard !reading else { return }
        reading = true
        Task {
            while stale {
                stale = false
                await reload()
            }
            reading = false
        }
    }
}

/// Run blocking work (the core's database calls) off the main thread.
func offMain<T: Sendable>(_ work: @escaping @Sendable () throws -> T) async throws -> T {
    try await Task.detached(priority: .userInitiated) { try work() }.value
}
