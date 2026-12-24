import Foundation

/// What the app and its notification extension share: the account's
/// folder, in the App Group container both can reach, and a mark saying
/// the app is live (so the extension leaves new messages to it).
enum Shared {
    static let group = "group.xyz.t3500000.tether"

    /// Notifications of messages, which can be answered in place.
    static let chatCategory = "chat"

    /// The account's database and files.
    static var folder: URL {
        guard let container = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group) else {
            // Only without the App Group entitlement, as in the simulator tests.
            return .applicationSupportDirectory.appending(path: "account")
        }
        return container.appending(path: "account")
    }

    /// Where the account was before the extension existed.
    static var oldFolder: URL { .applicationSupportDirectory.appending(path: "account") }

    /// Move an account from before the extension into the shared folder.
    static func moveOldFolder() {
        let (old, new) = (oldFolder, folder)
        let files = FileManager.default
        guard old != new, files.fileExists(atPath: old.path(percentEncoded: false)),
              !files.fileExists(atPath: new.path(percentEncoded: false)) else { return }
        try? files.createDirectory(at: new.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? files.moveItem(at: old, to: new)
    }

    /// Held (a lock on a file) while the app has its live connection. A
    /// lock goes with the process, so a crash can't leave it behind.
    final class LiveMark {
        private var descriptor: Int32 = -1
        private let path = Shared.folder.appending(path: "live.lock").path(percentEncoded: false)

        /// The app: whether it's live now.
        func set(_ live: Bool) {
            if live, descriptor < 0 {
                let opened = open(path, O_CREAT | O_RDWR, 0o600)
                guard opened >= 0 else { return }
                if flock(opened, LOCK_EX | LOCK_NB) == 0 { descriptor = opened } else { close(opened) }
            } else if !live, descriptor >= 0 {
                // Before iOS suspends the app: it ends apps holding locks in shared folders.
                flock(descriptor, LOCK_UN)
                close(descriptor)
                descriptor = -1
            }
        }

        /// The extension: whether the app is live.
        static var held: Bool {
            let opened = open(Shared.folder.appending(path: "live.lock").path(percentEncoded: false), O_RDWR)
            guard opened >= 0 else { return false }
            defer { close(opened) }
            if flock(opened, LOCK_SH | LOCK_NB) == 0 {
                flock(opened, LOCK_UN)
                return false
            }
            return true
        }
    }
}
