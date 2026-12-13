import ExpoModulesCore
import Foundation

private typealias DTO = [String: Any]
private func dto(_ status: InstallationStatus) -> DTO {
  ["phase": String(describing: status.phase), "accountFingerprint": status.accountFingerprint, "incarnation": status.incarnation]
}
private func dto(_ value: IdentityStatus) -> DTO {
  let phase: String
  switch value.phase {
  case .identityCreated: phase = "identity_created"
  case .waitingForApproval: phase = "waiting_for_approval"
  default: phase = String(describing: value.phase)
  }
  return ["phase": phase, "rootFingerprint": value.rootFingerprint, "remoteFingerprint": value.remoteFingerprint,
          "requestFingerprint": value.requestFingerprint, "requestCode": value.requestCode,
          "controlsRoot": value.controlsRoot, "certificateExpiresAt": value.certificateExpiresAt as Any? ?? NSNull()]
}
private func dto(_ value: IdentityApproval) -> DTO {
  ["id": value.id, "rootFingerprint": value.rootFingerprint, "requestFingerprint": value.requestFingerprint,
   "device": value.device, "expiresAt": value.expiresAt]
}
private func dto(_ value: PeerReview) -> DTO { ["id": value.id, "statusJson": value.statusJson] }
private func dto(_ value: PeerApproval) -> DTO {
  ["id": value.id, "user": value.user, "rootFingerprint": value.rootFingerprint, "device": value.device,
   "fingerprint": value.fingerprint, "incarnation": value.incarnation, "expiresAt": value.expiresAt]
}

private func checked<T>(_ operation: () throws -> T) throws -> T {
  do { return try operation() }
  catch CryptoBridgeError.Changed { throw NativeFailure("crypto_scope_changed") }
  catch CryptoBridgeError.Closed { throw NativeFailure("crypto_view_closed") }
  catch CryptoBridgeError.Untrusted { throw NativeFailure("crypto_peer_untrusted") }
  catch CryptoBridgeError.Integrity { throw NativeFailure("crypto_integrity_failed") }
  catch { throw NativeFailure("crypto_storage_unavailable") }
}

public final class CryptoNativeModule: Module {
  private var views = [String: CryptoInstallation]()
  private var stopped = false
  private let lock = NSLock()

  private func access<T>(_ id: String, _ operation: (CryptoInstallation) throws -> T) throws -> T {
    try checked {
      lock.lock()
      defer { lock.unlock() }
      guard let view = views[id] else { throw CryptoBridgeError.Closed }
      return try operation(view)
    }
  }

  private func openView(_ scope: [String: String]) throws -> DTO {
    lock.lock()
    defer { lock.unlock() }
    guard !stopped, views.count < 16 else { throw CryptoBridgeError.Closed }
    guard scope.count == 5, let origin = scope["origin"], let instance = scope["instance"],
          let epoch = scope["dataEpoch"], let user = scope["user"], let device = scope["device"]
    else { throw CryptoBridgeError.Changed }
    let directory = try PrivateFiles.directory("rocketvibe-crypto")
    let account = CryptoAccount(origin: origin, instance: instance, dataEpoch: epoch, user: user, device: device)
    let view = try CryptoInstallation.open(directory: directory.path, account: account, keystore: DeviceStore("crypto.v1"))
    var result = dto(try view.status())
    let id = UUID().uuidString
    views[id] = view
    result["handle"] = id
    return result
  }

  public func definition() -> ModuleDefinition {
    Name("CryptoNative")
    OnDestroy {
      self.lock.lock()
      defer { self.lock.unlock() }
      self.stopped = true
      self.views.values.forEach { $0.stop() }
      self.views.removeAll()
    }
    AsyncFunction("sealFile") { (source: String, target: String) in
      try checked { try sealFile(source: PrivateFiles.local(source).path, object: PrivateFiles.local(target).path) }
    }
    AsyncFunction("openFile") { (key: String, bytes: String, sha256: String, source: String, target: String) in
      try checked { try openFile(key: key, bytes: bytes, sha256: sha256,
                                 object: PrivateFiles.local(source).path, target: PrivateFiles.local(target).path) }
    }
    AsyncFunction("open") { (scope: [String: String]) in try checked { try self.openView(scope) } }
    AsyncFunction("status") { (id: String) in try self.access(id) { dto(try $0.status()) } }
    AsyncFunction("initialize") { (id: String, fingerprint: String) in
      try self.access(id) { dto(try $0.initialize(expectedFingerprint: fingerprint)) }
    }
    AsyncFunction("removed") { (id: String, fingerprint: String) in
      try self.access(id) { view in
        try view.retire(expectedFingerprint: fingerprint)
        self.views.removeValue(forKey: id)
      }
    }
    AsyncFunction("close") { (id: String) in
      self.lock.lock()
      defer { self.lock.unlock() }
      self.views.removeValue(forKey: id)?.stop()
    }
    AsyncFunction("peerView") { (id: String, own: String, user: String, peer: String) in
      try self.access(id) { dto(try $0.peerView(ownDirectory: own, user: user, peerDirectory: peer)) }
    }
    AsyncFunction("peerPin") { (id: String, own: String, peer: String, view: String, choice: String, confirmed: String, old: String) in
      try self.access(id) { dto(try $0.peerPin(ownDirectory: own, peerDirectory: peer, viewId: view, choice: choice, confirmed: confirmed, old: old)) }
    }
    AsyncFunction("peerPreview") { (id: String, own: String, peer: String, view: String, device: String) in
      try self.access(id) { dto(try $0.peerPreview(ownDirectory: own, peerDirectory: peer, viewId: view, device: device)) }
    }
    AsyncFunction("peerApprove") { (id: String, own: String, peer: String, approval: String) in
      try self.access(id) { dto(try $0.peerApprove(ownDirectory: own, peerDirectory: peer, approvalId: approval)) }
    }
    AsyncFunction("identityView") { (id: String, directory: String) in
      try self.access(id) { dto(try $0.identityView(directory: directory)) }
    }
    AsyncFunction("identityPending") { (id: String, directory: String) in
      try self.access(id) { try $0.identityPending(directory: directory) }
    }
    AsyncFunction("identityBegin") { (id: String, directory: String, expectedRoot: String) in
      try self.access(id) { dto(try $0.identityBegin(directory: directory, expectedRoot: expectedRoot)) }
    }
    AsyncFunction("identityRenew") { (id: String, directory: String, expectedRoot: String) in
      try self.access(id) { dto(try $0.identityRenew(directory: directory, expectedRoot: expectedRoot)) }
    }
    AsyncFunction("identityPreview") { (id: String, directory: String, requestCode: String) in
      try self.access(id) { dto(try $0.identityPreview(directory: directory, requestCode: requestCode)) }
    }
    AsyncFunction("identityApprove") { (id: String, directory: String, approvalId: String) in
      try self.access(id) { try $0.identityApprove(directory: directory, approvalId: approvalId) }
    }
    AsyncFunction("identityInstall") { (id: String, directory: String, grantCode: String) in
      try self.access(id) { dto(try $0.identityInstall(directory: directory, grantCode: grantCode)) }
    }
    AsyncFunction("identityAcknowledge") { (id: String, directory: String, receipt: String) in
      try self.access(id) { dto(try $0.identityAcknowledge(directory: directory, receipt: receipt)) }
    }
    AsyncFunction("withdrawalAction") { (id: String, directory: String, input: String) in
      try self.access(id) { try $0.withdrawalAction(directory: directory, input: input) }
    }
    AsyncFunction("recoveryAction") { (id: String, directory: String, input: String) in
      try self.access(id) { try $0.recoveryAction(directory: directory, input: input) }
    }
    AsyncFunction("historyBackupAction") { (id: String, directory: String, input: String) in
      try self.access(id) { try $0.historyBackupAction(directory: directory, input: input) }
    }
    AsyncFunction("storageAction") { (id: String, directory: String, input: String) in
      try self.access(id) { try $0.storageAction(directory: directory, input: input) }
    }
    AsyncFunction("historyAction") { (id: String, directory: String, input: String) in
      try self.access(id) { try $0.historyAction(directory: directory, input: input) }
    }
    AsyncFunction("groupAction") { (id: String, directory: String, input: String) in
      try self.access(id) { try $0.groupAction(directory: directory, input: input) }
    }
    AsyncFunction("conversationAction") { (id: String, directory: String, input: String) in
      try self.access(id) { try $0.conversationAction(directory: directory, input: input) }
    }
  }
}
