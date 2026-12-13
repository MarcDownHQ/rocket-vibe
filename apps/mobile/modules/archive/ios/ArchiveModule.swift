import ExpoModulesCore
import Foundation
import RVCryptoNative

public final class ArchiveModule: Module {
  public func definition() -> ModuleDefinition {
    Name("Archive")
    AsyncFunction("zip") { (target: String, entries: [[String: Any]]) in
      let destination = try PrivateFiles.local(target)
      let temporary = destination.deletingLastPathComponent().appendingPathComponent(UUID().uuidString)
      defer { try? FileManager.default.removeItem(at: temporary) }
      let files = try entries.map { entry -> [String: Any] in
        var item = entry
        item["path"] = try PrivateFiles.local(entry["path"] as? String ?? "").path
        return item
      }
      let payload = try JSONSerialization.data(withJSONObject: files)
      guard let json = String(data: payload, encoding: .utf8), rv_zip(temporary.path, json),
            rename(temporary.path, destination.path) == 0 else { throw NativeFailure("archive_failed") }
    }
  }
}
