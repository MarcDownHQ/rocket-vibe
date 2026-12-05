import AppKit
import RocketVibeCore
import RocketVibeKit
import SwiftUI

/// "Export chat": with or without media, where, then the progress and the
/// end. A click outside the progress, like its Cancel, asks before stopping;
/// outside the end of an incomplete export, it keeps the partial file.
struct ExportChatButton: View {
    let model: RoomModel
    /// The room header's icon, else the label.
    var icon = false
    @State var choosing = false
    @State var showing = false
    @State var stopping = false
    @State var unavailable = false
    @State var export: ChatExport?

    var body: some View {
        Button { choosing = true } label: {
            if icon { Image(systemName: "square.and.arrow.down") } else { Text(L("export.action")) }
        }
        .help(L("export.action"))
            .confirmOverlay(isPresented: $choosing, title: L("export.title"), message: L("export.choose"),
                            cancel: L("export.cancel"), actions: [
                                ModalAction(title: L("export.without_media")) { choose(media: false) },
                                ModalAction(title: L("export.with_media")) { choose(media: true) },
                            ])
            .modalOverlay(isPresented: Binding(get: { showing }, set: { shown in if !shown { dismissed() } })) {
                if let export { ExportProgressCard(export: export, stop: { stopping = true }, close: finish) }
            }
            .confirmOverlay(isPresented: $stopping, title: L("export.stop_heading"), message: L("export.stop_body"),
                            cancel: L("export.continue"), actions: [
                                ModalAction(title: L("export.stop"), role: .destructive) { export?.cancel() },
                            ])
            .confirmOverlay(isPresented: $unavailable, title: L("export.failed"),
                            message: L("export.reason.private_history"), cancel: L("export.close"), actions: [])
            .onChange(of: stopping) { _, asking in
                if asking { showing = false } else if export != nil { showing = true }
            }
            .onChange(of: export?.cancelled) { _, cancelled in
                if cancelled == true { finish() }
            }
    }

    private func choose(media: Bool) {
        DispatchQueue.main.async {
            let panel = NSSavePanel()
            panel.title = L("export.title")
            panel.nameFieldStringValue = model.exportFileName(media: media)
            panel.canCreateDirectories = true
            guard panel.runModal() == .OK, let url = panel.url else { return }
            guard let started = model.startExport(dest: url, media: media) else { unavailable = true; return }
            export = started
            showing = true
        }
    }

    /// A click outside or Escape: while it runs, the question to stop it.
    private func dismissed() {
        guard let export else { showing = false; return }
        if export.running {
            stopping = true
        } else {
            finish()
        }
    }

    private func finish() {
        export?.keepPartial()
        showing = false
        export = nil
    }
}

struct ExportProgressCard: View {
    let export: ChatExport
    let stop: () -> Void
    let close: () -> Void

    var body: some View {
        VStack(spacing: 12) {
            if let done = export.done {
                if done.complete {
                    Image(systemName: "checkmark.circle").font(.largeTitle)
                    Text(L("export.done")).font(.headline)
                    Text(L("export.done_body", ["count": export.count(done.messages), "file": export.fileName]))
                        .multilineTextAlignment(.center)
                    if let missing = export.missingMedia { Text(missing).foregroundStyle(.secondary) }
                    Button(L("export.close")) { close() }.keyboardShortcut(.defaultAction)
                } else if done.path.isEmpty {
                    Image(systemName: "xmark.octagon").font(.largeTitle)
                    Text(L("export.failed")).font(.headline)
                    Text(export.reason).multilineTextAlignment(.center)
                    Button(L("export.close")) { close() }
                } else {
                    Image(systemName: "exclamationmark.triangle").font(.largeTitle)
                    Text(L("export.incomplete")).font(.headline)
                    Text(L("export.incomplete_body", ["reason": export.reason, "count": export.count(done.messages)]))
                        .multilineTextAlignment(.center)
                    if let missing = export.missingMedia { Text(missing).foregroundStyle(.secondary) }
                    HStack {
                        Button(L("export.delete"), role: .destructive) {
                            export.deletePartial()
                            close()
                        }
                        .foregroundStyle(Color.red)
                        Button(L("export.keep_partial")) { close() }.keyboardShortcut(.defaultAction)
                    }
                }
            } else {
                ProgressView()
                Text(L("export.running")).font(.headline)
                Text(export.count(export.progress.messages))
                if let oldest = export.oldest { Text(oldest).foregroundStyle(.secondary) }
                Button(L("export.cancel")) { stop() }
            }
        }
        .padding(20)
        .frame(width: 420)
    }
}
