import Foundation
import RocketVibeCore

extension RoomModel {
    /// Why the server's rules reject the file `name`.
    static func attachRefusal(_ error: Error, name: String) -> String {
        guard case let RvError.Local(message) = error else { return error.localizedDescription }
        if message == "encrypted-files-off" { return L("attach.encrypted_off", ["name": name]) }
        if message == "unwritable" { return L("upload.failed") }
        if message.hasPrefix("too-large:") {
            return L("attach.too_large", ["name": name, "max": String(message.dropFirst("too-large:".count))])
        }
        return L("attach.type_refused", ["name": name, "type": String(message.dropFirst("type-not-allowed:".count))])
    }

    /// The server's limit when the draft is over it (Rocket.Chat).
    public var draftTooLong: MessageLimit? { chat?.tooLong(rid: room.rid, text: draft) }

    /// The limit a failed send is over: sending it again cannot succeed.
    public func failedTooLong(_ id: String) -> MessageLimit? { chat?.failedTooLong(id: id) }

    /// Sends the draft as a text file written under `directory`, its quote as
    /// the caption. Refused, the draft stays and the reason comes back.
    public func sendDraftAsFile(directory: String) async -> String? {
        guard active, let chat else { return L("native.error") }
        let text = draft
        do {
            let file = try chat.writeTextFile(text: text, dir: directory)
            if let refusal = await attach(
                path: file.path, name: file.name, mime: file.mime, caption: file.caption, temporary: true)
            {
                try? FileManager.default.removeItem(atPath: file.path)
                return refusal
            }
        } catch { return Self.attachRefusal(error, name: "") }
        if draft == text { draft = "" }
        return nil
    }

    /// Sends the failed message `id` as a text file; refused, it stays.
    public func resendAsFile(_ id: String, directory: String) async -> String? {
        guard active, let chat else { return L("native.error") }
        do {
            try await chat.resendAsFile(id: id, dir: directory)
            reload()
            refreshUploads()
            return nil
        } catch { return Self.attachRefusal(error, name: "message.txt") }
    }
}
