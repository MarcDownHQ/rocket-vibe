import Foundation
import Observation
import RocketVibeCore

extension ChatProvider {
    func exportChat(rid: String, dest: String, media: Bool, privateView: NativeCryptoMessages?) -> ExportJob {
        switch self {
        case let .rocketChat(chat): return chat.exportChat(rid: rid, dest: dest, media: media)
        case let .vibez(chat): return chat.exportChat(room: rid, dest: dest, media: media, privateView: privateView)
        case let .whatsapp(chat): return chat.exportChat(rid: rid, dest: dest, media: media)
        }
    }
}

extension RoomModel {
    /// `WhatsApp Chat with <room>.txt`, or `.zip` with the media.
    public func exportFileName(media: Bool) -> String {
        RocketVibeCore.exportFileName(title: room.name, media: media)
    }

    /// Exports the whole room to `dest`; nil for a private room whose view is not open.
    public func startExport(dest: URL, media: Bool) -> ChatExport? {
        let privateView = provider.native != nil && room.encrypted ? exportView : nil
        if provider.native != nil && room.encrypted && privateView == nil { return nil }
        let job = provider.exportChat(rid: room.rid, dest: dest.path, media: media, privateView: privateView)
        return ChatExport(job: job, phone: provider.whatsapp != nil)
    }
}

/// An export under way, then its end: complete, or incomplete with its
/// reason and the partial file kept under a partial name or deleted.
@MainActor @Observable
public final class ChatExport {
    public private(set) var progress = ExportProgress(messages: 0, oldestTs: 0)
    public private(set) var done: ExportDone?
    /// The partial file's fate, once chosen: its new name, or "" when deleted or not renamed.
    public private(set) var kept: String?
    @ObservationIgnored let job: ExportJob
    let phone: Bool

    init(job: ExportJob, phone: Bool) {
        self.job = job
        self.phone = phone
        Task { await follow() }
    }

    private func follow() async {
        while done == nil {
            if let end = job.done() {
                done = end
                return
            }
            progress = job.progress()
            await job.changed()
        }
    }

    public var cancelled: Bool { done?.reason == "cancelled" }
    public var running: Bool { done == nil }

    public func cancel() { job.cancel() }

    /// "120 messages".
    public func count(_ messages: UInt64) -> String { L("export.count", count: Int(messages)) }

    /// "Back to 05/12/2026", once a message was read.
    public var oldest: String? {
        guard progress.oldestTs > 0 else { return nil }
        let format = DateFormatter()
        format.dateFormat = "dd/MM/yyyy"
        let date = format.string(from: Date(timeIntervalSince1970: TimeInterval(progress.oldestTs) / 1000))
        return L("export.oldest", ["date": date])
    }

    public var reason: String { RocketVibeCore.exportReason(reason: done?.reason ?? "", phone: phone) }

    public var fileName: String { (done?.path as NSString?)?.lastPathComponent ?? "" }

    public var missingMedia: String? {
        guard let missing = done?.missingMedia, missing > 0 else { return nil }
        return L("export.missing_media", count: Int(missing))
    }

    /// An incomplete file is never left under the complete name.
    public func keepPartial() {
        guard let done, !done.complete, !done.path.isEmpty, kept == nil else { return }
        kept = exportKeepPartial(path: done.path).map { ($0 as NSString).lastPathComponent } ?? ""
    }

    public func deletePartial() {
        guard let done, !done.complete, !done.path.isEmpty, kept == nil else { return }
        try? FileManager.default.removeItem(atPath: done.path)
        kept = ""
    }
}
