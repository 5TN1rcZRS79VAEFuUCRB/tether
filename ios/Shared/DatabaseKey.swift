import Foundation
import Security

/// The key for the encrypted database: 32 random bytes in the Keychain,
/// readable once the iPhone has been unlocked after a restart (a call can
/// come in while it's locked), and never moved to another device. Kept in
/// the App Group's keychain group, so the notification extension can read it.
enum DatabaseKey {
    struct Failure: LocalizedError {
        let status: OSStatus
        var errorDescription: String? {
            let reason = SecCopyErrorMessageString(status, nil) as String? ?? "unknown"
            return "The Keychain didn't give Tether its database key: \(reason) (\(status))"
        }
    }

    /// Any copy, wherever it is.
    private static let item: [CFString: Any] = [
        kSecClass: kSecClassGenericPassword,
        kSecAttrService: "xyz.t3500000.tether",
        kSecAttrAccount: "database-key",
    ]

    /// The shared one.
    private static let shared = item.merging([kSecAttrAccessGroup: Shared.group]) { $1 }

    /// Without it, whatever is left of the database can't be read.
    static func delete() {
        SecItemDelete(item as CFDictionary)
    }

    private static func find(_ query: [CFString: Any]) throws -> Data? {
        var found: CFTypeRef?
        let status = SecItemCopyMatching(query.merging([kSecReturnData: true]) { $1 } as CFDictionary, &found)
        if status == errSecSuccess, let key = found as? Data { return key }
        // Anything else, such as a locked iPhone, must not make a new key.
        // (Missing the entitlement: a build without the App Group, as in
        // the simulator tests.)
        guard status == errSecItemNotFound || status == errSecMissingEntitlement else { throw Failure(status: status) }
        return nil
    }

    /// `create`: make one if there's none (the app; the extension never does).
    static func get(create: Bool = true) throws -> Data {
        if let key = try find(shared) { return key }
        // From before the extension: copied where it can read it too.
        if let key = try find(item) {
            try add(key)
            return key
        }
        guard create else { throw Failure(status: errSecItemNotFound) }

        var key = Data(count: 32)
        let random = key.withUnsafeMutableBytes { SecRandomCopyBytes(kSecRandomDefault, 32, $0.baseAddress!) }
        guard random == errSecSuccess else { throw Failure(status: random) }
        try add(key)
        return key
    }

    private static func add(_ key: Data) throws {
        let attributes: [CFString: Any] = [
            kSecValueData: key,
            kSecAttrAccessible: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
        ]
        var added = SecItemAdd(shared.merging(attributes) { $1 } as CFDictionary, nil)
        if added == errSecMissingEntitlement { added = SecItemAdd(item.merging(attributes) { $1 } as CFDictionary, nil) }
        guard added == errSecSuccess || added == errSecDuplicateItem else { throw Failure(status: added) }
    }
}
