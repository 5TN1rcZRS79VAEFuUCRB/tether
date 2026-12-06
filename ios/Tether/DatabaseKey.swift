import Foundation
import Security

/// The key for the encrypted database: 32 random bytes in the Keychain,
/// readable once the iPhone has been unlocked after a restart (a call can
/// come in while it's locked), and never moved to another device.
enum DatabaseKey {
    struct Failure: LocalizedError {
        let status: OSStatus
        var errorDescription: String? {
            let reason = SecCopyErrorMessageString(status, nil) as String? ?? "unknown"
            return "The Keychain didn't give Tether its database key: \(reason) (\(status))"
        }
    }

    private static let item: [CFString: Any] = [
        kSecClass: kSecClassGenericPassword,
        kSecAttrService: "xyz.t3500000.tether",
        kSecAttrAccount: "database-key",
    ]

    /// Without it, whatever is left of the database can't be read.
    static func delete() {
        SecItemDelete(item as CFDictionary)
    }

    static func get() throws -> Data {
        var found: CFTypeRef?
        let status = SecItemCopyMatching(item.merging([kSecReturnData: true]) { $1 } as CFDictionary, &found)
        if status == errSecSuccess, let key = found as? Data { return key }
        // Anything else, such as a locked iPhone, must not make a new key.
        guard status == errSecItemNotFound else { throw Failure(status: status) }

        var key = Data(count: 32)
        let random = key.withUnsafeMutableBytes { SecRandomCopyBytes(kSecRandomDefault, 32, $0.baseAddress!) }
        guard random == errSecSuccess else { throw Failure(status: random) }
        let added = SecItemAdd(item.merging([
            kSecValueData: key,
            kSecAttrAccessible: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
        ]) { $1 } as CFDictionary, nil)
        guard added == errSecSuccess else { throw Failure(status: added) }
        return key
    }
}
