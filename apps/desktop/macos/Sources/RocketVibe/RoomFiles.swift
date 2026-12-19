import AppKit
import RocketVibeCore
import RocketVibeKit
import SwiftUI

/// A room's "Media and files": its images and videos in a grid, its other
/// files in a list, a page at a time as either is scrolled. Each opens like
/// the same attachment in the timeline.
struct RoomFilesView: View {
    @Environment(AppModel.self) var app
    let model: RoomModel
    @State var tab = 0
    @State var media: [RoomFileItem] = []
    @State var files: [RoomFileItem] = []
    @State var next: String?
    @State var started = false
    @State var loading = false
    @State var failed = false
    @State var viewing: ImageItem?
    @State var playing: URL?

    var body: some View {
        SheetFrame(title: L("gallery.title")) {
            VStack(spacing: 0) {
                Picker("", selection: $tab) {
                    Text(L("gallery.media")).tag(0)
                    Text(L("gallery.files")).tag(1)
                }
                .pickerStyle(.segmented)
                .labelsHidden()
                .padding(12)
                ScrollView {
                    VStack(spacing: 0) {
                        if tab == 0 { grid } else { list }
                        footer
                    }
                }
            }
        }
        .modalOverlay(item: Binding(get: { viewing.map(Viewing.init) }, set: { viewing = $0?.image }), style: .fullWindow) { v in
            ImageViewer(path: v.image.source, title: v.image.title)
        }
        .modalOverlay(item: Binding(get: { playing.map(Playing.init) }, set: { playing = $0?.url }), style: .media) { p in
            PlayerView(url: p.url)
        }
        .task(id: app.sessionId) { await load(reset: true) }
    }

    var grid: some View {
        LazyVGrid(columns: [GridItem(.adaptive(minimum: 100), spacing: 4)], spacing: 4) {
            ForEach(media, id: \.id) { item in
                tile(item)
            }
        }
        .padding(12)
    }

    func tile(_ item: RoomFileItem) -> some View {
        Button { open(item) } label: {
            ZStack {
                if item.kind == .image {
                    RemoteImage(path: item.thumbnail ?? item.source, width: 100, height: 100)
                } else {
                    RoundedRectangle(cornerRadius: 12).fill(Vibe.card).frame(width: 100, height: 100)
                    Image(systemName: "play.fill").font(.title).foregroundStyle(.secondary)
                }
            }
        }
        .buttonStyle(.plain)
        .help("\(item.name)\n\(item.detail)")
    }

    var list: some View {
        LazyVStack(alignment: .leading, spacing: 10) {
            ForEach(files, id: \.id) { item in
                VStack(alignment: .leading, spacing: 3) {
                    FileCard(file: item.file)
                    Text(item.detail).font(.vibe(11.5)).foregroundStyle(Vibe.muted)
                }
            }
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    @ViewBuilder var footer: some View {
        let shown = tab == 0 ? media : files
        if loading {
            ProgressView().padding()
        } else if failed {
            VStack(spacing: 8) {
                Text(L("gallery.failed")).foregroundStyle(.secondary)
                Button(L("gallery.retry")) { Task { await load(reset: false) } }
            }
            .padding()
        } else if next != nil {
            Color.clear.frame(height: 1).onAppear { Task { await load(reset: false) } }
        } else if started && shown.isEmpty {
            Text(L(tab == 0 ? "gallery.no_media" : "gallery.no_files"))
                .foregroundStyle(.secondary)
                .padding(40)
        }
    }

    func load(reset: Bool) async {
        if reset {
            media = []; files = []; next = nil; started = false; failed = false
        }
        guard !loading, !started || next != nil else { return }
        let cursor = next
        let account = app.sessionId
        loading = true; failed = false
        do {
            let page = try await model.roomFiles(cursor: cursor)
            loading = false
            guard app.sessionId == account, !Task.isCancelled else { return }
            started = true
            media += page.files.filter { $0.kind == .image || $0.kind == .video }
            files += page.files.filter { $0.kind != .image && $0.kind != .video }
            next = page.next
        } catch {
            loading = false
            if !Task.isCancelled { failed = true }
        }
    }

    /// An image in the timeline's viewer; a video in its player, from a local copy.
    func open(_ item: RoomFileItem) {
        if item.kind == .image {
            viewing = ImageItem(source: item.source, width: nil, height: nil, title: item.name, description: nil, inGallery: false)
            return
        }
        Task {
            guard let store = app.media else { return }
            do { playing = try await store.localCopy(item.source, name: item.name) }
            catch { app.notice = L("file.failed") }
        }
    }
}
