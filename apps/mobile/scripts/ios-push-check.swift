// Exercise the shared app and notification extension code with synthetic sessions.
// This test runs on the build Mac without Keychain access or network requests.
import Foundation

@main
struct PushCheck {
  static func main() throws {
    let session: VibezPush.Object = [
      "kind": "vibez", "baseUrl": "https://chat.example.org/sub/",
      "authToken": "fixture", "nativeInstanceId": "instance",
      "nativeDataEpoch": "epoch", "userId": "alice", "nativePushDeviceId": "phone"
    ]
    let info: [AnyHashable: Any] = [
      "product": "vibez", "instanceId": "instance", "dataEpoch": "epoch",
      "userId": "alice", "deviceId": "phone", "rid": "room",
      "notificationId": "notification", "messageId": "message",
      "host": "https://unrelated.example.org"
    ]
    var other = session
    other["userId"] = "bob"
    other["baseUrl"] = "https://other.example.org"
    guard let push = VibezPush(info, sessions: [other, session]) else { fatalError("Missing message") }
    precondition(push.host == "https://chat.example.org/sub" && push.room == "room" && push.ring == nil)
    let scope = try JSONSerialization.jsonObject(with: Data(push.navigation.utf8)) as? [String: String]
    precondition(scope == ["instanceId": "instance", "dataEpoch": "epoch", "userId": "alice"])
    precondition(VibezPush(info, sessions: [other]) == nil)
    for field in ["instanceId", "dataEpoch", "userId", "deviceId", "product"] {
      var changed = info
      changed[field] = "different"
      precondition(VibezPush(changed, sessions: [session]) == nil, "Accepted different " + field)
    }
    for field in ["notificationId", "messageId", "rid"] {
      var invalid = info
      invalid[field] = "../other"
      precondition(VibezPush(invalid, sessions: [session]) == nil)
    }
    for url in ["http://chat.example.org", "https://user@chat.example.org", "https://chat.example.org/?query"] {
      var invalid = session
      invalid["baseUrl"] = url
      precondition(VibezPush(info, sessions: [invalid]) == nil)
    }
    var call = info
    call["notificationId"] = nil
    call["messageId"] = nil
    call["type"] = "voice_ring"
    precondition(VibezPush(call, sessions: [session]) == nil)
    call["ringId"] = "ring"
    let ring = VibezPush(call, sessions: [session])
    precondition(ring?.ring == "ring" && ring?.family == push.family)
    call["type"] = "voice_ring_end"
    precondition(VibezPush(call, sessions: [session])?.family == push.family)
    print("iOS push account selection, navigation and call scope passed")
  }
}
