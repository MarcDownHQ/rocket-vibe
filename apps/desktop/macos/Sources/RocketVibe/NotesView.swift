import RocketVibeCore
import RocketVibeKit
import SwiftUI

/// A room's notes beside its conversation: rendered like messages, edited as
/// markdown with a formatting bar, saved whole against the revision the edit
/// started from. An edit left unsaved comes back when the pane reopens.
struct NotesView: View {
    @Environment(AppModel.self) var app
    let model: RoomModel
    @State var base = ""
    @State var selection: TextSelection?
    @State var notes: RoomNotes?
    @State var failed = false
    @State var editing = false
    @State var draft = ""
    @State var saving = false
    @State var notice: String?
    @State private var live: LiveNotes?
    @State private var cursors: [NoteCursor] = []
    @State private var changed: Date?
    @State private var loading = false

    var body: some View {
            VStack(alignment: .leading, spacing: 0) {
                HStack {
                    Text(L("notes.title")).font(.headline)
                    Spacer()
                    Button { app.toggleNotes() } label: { Image(systemName: "xmark") }
                        .buttonStyle(.borderless)
                        .help(L("notes.close"))
                }
                .padding(12)
                Divider()
                if !cursors.isEmpty {
                    Text(cursors.map { position($0) }.joined(separator: " · "))
                        .font(.caption).foregroundStyle(Vibe.pink).padding(8)
                }
                if editing {
                    NotesFormatBar { apply($0) }
                    Divider()
                    TextEditor(text: Binding(get: { draft }, set: { draft = $0; changed = Date() }), selection: $selection)
                        .font(.system(.body, design: .monospaced))
                        .padding(8)
                } else if let notes {
                    ScrollView {
                        if notes.markdown.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                            Text(L("notes.empty")).foregroundStyle(.secondary).padding(16)
                        } else {
                            BodyView(blocks: notes.body)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .padding(16)
                        }
                    }
                } else if failed {
                    Text(L("notes.load_failed")).foregroundStyle(.secondary).frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
                }
                if let notice {
                    Text(notice).font(.caption).foregroundStyle(.orange).padding(.horizontal, 14).padding(.top, 6)
                }
                Divider().padding(.top, 6)
                HStack {
                    if let notes, let by = notes.updatedBy, let at = notes.updatedAtMs, !editing {
                        Text(L("notes.edited", ["name": by, "time": Formatting.shortTime(at)]))
                            .font(.caption).foregroundStyle(.secondary)
                    }
                    Spacer()
                    if editing {
                        Button(L("notes.cancel")) { editing = false; notice = nil; changed = nil }.disabled(saving || loading)
                        Button(L("notes.save")) { Task { await save() } }
                            .keyboardShortcut(.defaultAction)
                            .disabled(saving || loading)
                    } else if notes?.editable == true {
                        Button(L("notes.edit")) {
                            draft = notes?.markdown ?? ""
                            base = notes?.revision ?? ""
                            notice = nil
                            changed = nil
                            editing = true
                        }
                    }
                }
                .padding(12)
            }
        .onAppear {
            let key = app.notesDraftKey(model.rid)
            if let kept = app.notesDrafts.removeValue(forKey: key) {
                draft = kept.text
                base = kept.revision
                editing = true
            }
        }
        .onDisappear {
            live = nil
            if editing {
                app.notesDrafts[app.notesDraftKey(model.rid)] = NotesDraft(text: draft, revision: base)
            }
        }
        .task {
            await load()
            guard !Task.isCancelled else { return }
            live = model.provider.legacy?.liveNotes(rid: model.rid)
            var seen: Int64 = 0
            var refresh = Date()
            while !Task.isCancelled {
                do { try await Task.sleep(for: .milliseconds(live == nil ? 10000 : 250)) }
                catch { return }
                let update = live?.update(offset: caret)
                if let update { cursors = update.cursors }
                if saving { continue }
                if (update?.sequence ?? 0) != seen || Date().timeIntervalSince(refresh) >= 10 {
                    if !editing || live != nil { await load() }
                    seen = update?.sequence ?? 0
                    refresh = Date()
                }
                if editing, live != nil, notice == nil, let changed, Date().timeIntervalSince(changed) >= 1 {
                    await save(automatic: true)
                }
            }
        }
    }

    private var caret: Int32? {
        guard editing, case let .selection(range)? = selection?.indices else { return nil }
        return Int32(draft.unicodeScalars.distance(from: draft.startIndex, to: range.lowerBound))
    }

    private func position(_ cursor: NoteCursor) -> String {
        let prefix = (editing ? draft : notes?.markdown ?? "").unicodeScalars.prefix(max(0, Int(cursor.offset)))
        let lines = prefix.split(separator: "\n", omittingEmptySubsequences: false)
        return "\(cursor.name) \(lines.count):\((lines.last?.count ?? 0) + 1)"
    }

    func load() async {
        guard !loading, !saving else { return }
        loading = true
        defer { loading = false }
        do {
            let fresh = try await model.roomNotes()
            if editing, base != fresh.revision {
                if let notes, notes.revision == base, notice == nil,
                   let merged = mergeNotes(base: notes.markdown, local: draft, remote: fresh.markdown) {
                    if draft != merged { selection = nil; draft = merged }
                } else {
                    notice = L("notes.conflict")
                }
                base = fresh.revision
            }
            notes = fresh
            failed = false
        } catch {
            if notes == nil { failed = true }
        }
    }

    func save(automatic: Bool = false) async {
        guard !saving, !loading, editing, !Task.isCancelled else { return }
        let sent = draft
        if sent == notes?.markdown {
            changed = nil
            if !automatic { editing = false }
            return
        }
        saving = true
        defer { saving = false }
        do {
            let fresh = try await model.saveRoomNotes(markdown: sent, revision: base)
            notes = fresh
            base = fresh.revision
            notice = nil
            if draft == sent {
                changed = nil
                if draft != fresh.markdown { selection = nil; draft = fresh.markdown }
                if !automatic { editing = false }
            } else if let merged = mergeNotes(base: sent, local: draft, remote: fresh.markdown) {
                if draft != merged { selection = nil; draft = merged }
            } else {
                notice = L("notes.conflict")
            }
        } catch let RvError.Server(_, _, code, _, _, _) where code == "revision_conflict" {
            saving = false
            if live == nil { notice = L("notes.conflict") }
            await load()
            if failed || live == nil { notice = L("notes.conflict") }
        } catch let RvError.Server(_, _, code, _, _, _) where code == "notes_structure" {
            notice = L("notes.structure")
        } catch {
            notice = L("notes.save_failed")
        }
    }

    /// Applies a format to the selection, which stays selected, in Unicode scalars like the core.
    func apply(_ format: NotesFormat) {
        let scalars = draft.unicodeScalars
        var start = scalars.count, end = scalars.count
        if case let .selection(range)? = selection?.indices {
            start = scalars.distance(from: scalars.startIndex, to: range.lowerBound)
            end = scalars.distance(from: scalars.startIndex, to: range.upperBound)
        }
        let edited = formatNotes(text: draft, start: UInt32(start), end: UInt32(end), format: format)
        changed = Date()
        draft = edited.text
        let out = draft.unicodeScalars
        let from = out.index(out.startIndex, offsetBy: Int(edited.start))
        let to = out.index(out.startIndex, offsetBy: Int(edited.end))
        selection = TextSelection(range: from..<to)
    }
}

/// The notes editor's bar, in the composer toolbars' order; a provider without
/// inline marks offers blocks only.
struct NotesFormatBar: View {
    let apply: (NotesFormat) -> Void

    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 2) { tools(menu: false) }
                .padding(.horizontal, 8)
                .padding(.vertical, 4)
                .fixedSize(horizontal: true, vertical: false)
            Menu {
                tools(menu: true)
            } label: {
                Image(systemName: "ellipsis.circle")
            }
            .fixedSize()
            .menuStyle(.borderlessButton)
            .help(L("composer.formatting"))
            .accessibilityLabel(L("composer.formatting"))
        }
    }

    @ViewBuilder
    private func tools(menu: Bool) -> some View {
        item(menu, "format.bold", .bold, Text("B").bold())
        item(menu, "format.italic", .italic, Text("I").italic())
        item(menu, "format.strike", .strike, Text("S").strikethrough())
        if menu { Divider() } else { Divider().frame(height: 16) }
        item(menu, "format.heading", .heading, Text("H"))
        item(menu, "format.link", .link, Text(Image(systemName: "link")))
        item(menu, "format.code", .code, Text("</>"))
        item(menu, "format.code_block", .codeBlock, Text("{ }"))
        if menu { Divider() } else { Divider().frame(height: 16) }
        item(menu, "format.quote", .quote, Text("“"))
        item(menu, "format.bullets", .bullets, Text(Image(systemName: "list.bullet")))
        item(menu, "format.numbers", .numbers, Text(Image(systemName: "list.number")))
    }

    private func item(_ menu: Bool, _ key: String, _ format: NotesFormat, _ label: Text) -> some View {
        Button { apply(format) } label: {
            if menu { Text(L(key)) } else { label.frame(minWidth: 24, minHeight: 22) }
        }
        .buttonStyle(.borderless)
        .help(L(key))
        .accessibilityLabel(L(key))
    }
}
