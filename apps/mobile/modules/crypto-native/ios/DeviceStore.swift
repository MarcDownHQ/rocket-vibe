import Foundation
import Security
import ExpoModulesCore

public struct NativeFailure: CodedError {
  public let code: String
  public var description: String { code }
  public init(_ code: String) { self.code = code }
}

public enum PrivateFiles {
  public static func directory(_ component: String) throws -> URL {
    let manager = FileManager.default
    let base = try manager.url(for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true)
    var url = base.appendingPathComponent(component, isDirectory: true)
    try manager.createDirectory(at: url, withIntermediateDirectories: true, attributes: [
      .posixPermissions: 0o700, .protectionKey: FileProtectionType.completeUntilFirstUserAuthentication
    ])
    var values = URLResourceValues()
    values.isExcludedFromBackup = true
    try url.setResourceValues(values)
    return url
  }

  public static func local(_ uri: String) throws -> URL {
    guard let file = URL(string: uri), file.isFileURL, (file.host ?? "").isEmpty,
          file.resolvingSymlinksInPath().path.hasPrefix(URL(fileURLWithPath: NSHomeDirectory()).resolvingSymlinksInPath().path + "/")
    else { throw NativeFailure("invalid_local_file") }
    return file
  }
}

// A locked or unavailable Keychain must never look like a new installation.
public final class DeviceStore: ProtectedKeystore {
  private let service: String
  public init(_ service: String) { self.service = "dev.marcdown.rocketvibe." + service }
  private func query(_ name: String) -> [String: Any] {
    [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service,
     kSecAttrAccount as String: name, kSecAttrSynchronizable as String: false]
  }

  public func read(name: String) throws -> Data? {
    var request = query(name)
    request[kSecReturnData as String] = true
    var value: CFTypeRef?
    let status = SecItemCopyMatching(request as CFDictionary, &value)
    if status == errSecItemNotFound { return nil }
    guard status == errSecSuccess, let bytes = value as? Data else { throw CryptoBridgeError.Storage }
    return bytes
  }

  public func write(name: String, value: Data) throws {
    let request = query(name)
    let attributes: [String: Any] = [kSecValueData as String: value,
      kSecAttrAccessible as String: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly]
    var status = SecItemUpdate(request as CFDictionary, attributes as CFDictionary)
    if status == errSecItemNotFound {
      status = SecItemAdd(request.merging(attributes) { _, new in new } as CFDictionary, nil)
    }
    guard status == errSecSuccess else { throw CryptoBridgeError.Storage }
  }

  public func delete(_ name: String) throws {
    let status = SecItemDelete(query(name) as CFDictionary)
    guard status == errSecSuccess || status == errSecItemNotFound else { throw CryptoBridgeError.Storage }
  }
}
