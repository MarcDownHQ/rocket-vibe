import Foundation
import RocketVibeCore

extension RoomModel {
    /// A page of the room's "Media and files". A Vibez private room's files
    /// are only in its open private view: the ones its messages show, at once.
    public func roomFiles(cursor: String?) async throws -> RoomFilePage {
        guard active else { throw CancellationError() }
        if provider.native != nil && room.encrypted {
            return RoomFilePage(files: cursor == nil ? Self.roomFiles(of: messages) : [], next: nil)
        }
        let page = try await provider.roomFiles(rid: room.rid, cursor: cursor)
        guard active, !Task.isCancelled else { throw CancellationError() }
        return page
    }

    /// The attachments of these messages, newest first, as `roomFiles` lists them.
    static func roomFiles(of items: [MessageItem]) -> [RoomFileItem] {
        var out: [RoomFileItem] = []
        for item in items {
            let day = Formatting.day(item.ts)
            for (index, image) in item.images.enumerated() {
                let name = image.title ?? ""
                out.append(RoomFileItem(
                    id: "\(item.id):i\(index)", messageId: item.id, name: name, mime: "", kind: .image, size: nil,
                    ts: item.ts, author: item.author, source: image.source, thumbnail: nil,
                    detail: [item.author, day].filter { !$0.isEmpty }.joined(separator: " · "),
                    file: FileItem(kind: .other, url: image.source, title: name, size: nil, mime: nil, description: nil,
                                   previewsUnasked: false)))
            }
            for (index, file) in item.files.enumerated() {
                let kind: RoomFileKind
                switch file.kind {
                case .audio: kind = .audio
                case .video: kind = .video
                case .pdf, .text, .other: kind = .file
                }
                out.append(RoomFileItem(
                    id: "\(item.id):f\(index)", messageId: item.id, name: file.title, mime: file.mime ?? "", kind: kind,
                    size: nil, ts: item.ts, author: item.author, source: file.url, thumbnail: nil,
                    detail: [file.size ?? "", item.author, day].filter { !$0.isEmpty }.joined(separator: " · "),
                    file: file))
            }
        }
        return out.sorted { $0.ts > $1.ts }
    }
}
