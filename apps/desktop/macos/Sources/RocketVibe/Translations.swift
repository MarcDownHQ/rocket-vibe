import AppKit
import RocketVibeCore
import RocketVibeKit
import SwiftUI

struct TranslationSection: View {
    @Bindable var data: TranslationModel
    @State private var status = ""
    var body: some View {
        Section(L("tr.title")) {
            Text(L("tr.consent")).foregroundStyle(.secondary)
            Picker(L("tr.name"), selection: $data.draft.provider) {
                Text(L("tr.off")).tag("off")
                if data.experimental { Text("Google Translate (experimental)").tag("experimental") }
                Text("LibreTranslate").tag("libre")
                Text("Google Cloud Translation").tag("google")
                Text("OpenAI compatible").tag("openai")
            }.onChange(of: data.draft.provider) { _,_ in
                data.draft.key = ""
                data.draft.endpoint = ""
                data.draft.model = ""
            }
            if data.draft.provider != "off" {
                TextField(L("tr.target"), text: $data.draft.target)
                if data.draft.provider == "experimental" {
                    Text(L("tr.experimental")).foregroundStyle(.secondary)
                } else if data.draft.provider != "google" {
                    TextField(L("tr.url"), text: $data.draft.endpoint)
                        .onChange(of: data.draft.endpoint) { _,_ in data.draft.key = "" }
                }
                if data.draft.provider == "openai" {
                    TextField(L("tr.model"), text: $data.draft.model)
                }
                if data.draft.provider != "experimental" { SecureField(L("tr.key"), text: $data.draft.key) }
            }
            Button(L("tr.save")) { status = L(data.save() ? "tr.saved" : "tr.failed") }
            if !status.isEmpty { Text(status) }
            ForEach(data.settings.rules.keys.sorted(), id: \.self) { room in
                Button(L("tr.stop") + " · " + room) {
                    if !data.rule(room, source: nil) { status = L("tr.failed") }
                }
            }
        }
        CustomActionSection(data: data)
    }
}

struct TranslationLine: View {
    let data: TranslationModel
    let message: MessageItem
    @State private var target = ""
    @State private var confirm = false
    @State private var failed = false
    @State private var visible = false
    var rule: String? { data.settings.rules[message.rid] }
    var body: some View {
        VStack(alignment: .leading) {
            switch data.result(message) {
            case .loading: Text(L("tr.loading"))
            case .failed:
                Text(L(data.settings.provider == "off" ? "tr.setup" : "tr.failed"))
                Button(L("tr.retry")) { data.run(message) }
            case let .ready(value):
                DisclosureGroup {
                    Text("\(value.source) → \(value.target) · \(data.settings.provider)").font(.caption).foregroundStyle(.secondary)
                    HStack {
                        Button(L("actions.copy")) {
                            NSPasteboard.general.clearContents()
                            NSPasteboard.general.setString(value.text, forType: .string)
                        }
                        TextField(L("tr.target"), text: $target).frame(width: 56)
                            .onAppear { target = value.target }
                        Button(L("tr.translate")) { data.run(message, target: target) }
                        Button(L("tr.hide")) { data.hide(message) }
                    }
                    if rule != nil {
                        Button(L("tr.stop")) { failed = !data.rule(message.rid, source: nil) }
                    } else if value.source != "und", value.source != value.target, value.target == data.settings.target {
                        if confirm {
                            Text((data.settings.provider == "experimental" ? "Google Translate" : data.settings.provider) + " · " + L("tr.notice"))
                            HStack {
                                Button(L("tr.save")) { failed = !data.rule(message.rid, source: value.source); confirm = false }
                                Button(L("tr.cancel")) { confirm = false }
                            }
                        } else {
                            Button(L("tr.always") + " · " + value.source) { confirm = true }
                        }
                    }
                    if failed { Text(L("tr.failed")) }
                } label: {
                    Text(value.text).textSelection(.enabled)
                }
            default: EmptyView()
            }
            ForEach(data.settings.actions.keys.sorted(), id: \.self) { name in
                CustomLine(data: data, message: message, name: name)
            }
        }
        .frame(minHeight: 1)
        .buttonStyle(.link)
        .onScrollVisibilityChange(threshold: 0.1) { shown in
            visible = shown
            if shown { data.visible(message) }
        }
        .onChange(of: data.settings.actions) { _,_ in if visible { data.visible(message) } }
        .onChange(of: message.text) { _,_ in if visible { data.visible(message) } }
        .onChange(of: rule) { _,_ in if visible { data.visible(message) } }
    }
}


struct CustomStops: View {
    let data: TranslationModel
    let room: String
    @State private var failed = false
    var body: some View {
        ForEach(data.settings.actions.keys.sorted(), id: \.self) { name in
            if let filter = data.settings.actions[name]?.rules[room] {
                Button([L("tr.stopAction"), name, filter].filter { !$0.isEmpty }.joined(separator: " · ")) {
                    failed = !data.trigger(name, room: room, filter: nil)
                }
            }
        }
        if failed { Text(L("tr.actionFailed")) }
    }
}

private struct CustomActionSection: View {
    let data: TranslationModel
    @State private var name = ""
    @State private var prompt = false
    @State private var endpoint = ""
    @State private var key = ""
    @State private var model = ""
    @State private var instruction = ""
    @State private var status = ""

    func add() {
        let title = name.trimmingCharacters(in: .whitespacesAndNewlines)
        let action = PersonalAction(prompt: prompt, endpoint: endpoint, key: key, model: model,
                                    instruction: instruction, rules: [:])
        guard data.settings.actions[title] == nil, data.saveAction(title, action: action) else {
            status = L("tr.actionError")
            return
        }
        name = ""
        endpoint = ""
        key = ""
        model = ""
        instruction = ""
        status = L("tr.saved")
    }
    var body: some View {
        Section(L("tr.custom")) {
            Text(L("tr.actionConsent")).foregroundStyle(.secondary)
            ForEach(data.settings.actions.keys.sorted(), id: \.self) { name in
                if let a = data.settings.actions[name] {
                    Text(name + " · " + a.endpoint)
                    ForEach(a.rules.keys.sorted(), id: \.self) { room in
                        Button(L("tr.stopAction") + " · " + room + " · " + (a.rules[room] ?? "")) {
                            if !data.trigger(name, room: room, filter: nil) { status = L("tr.actionFailed") }
                        }
                    }
                    Button(L("tr.remove") + " · " + name) {
                        if !data.saveAction(name, action: nil) { status = L("tr.actionFailed") }
                    }
                }
            }
            TextField(L("tr.actionName"), text: $name)
            Toggle(L("tr.prompt"), isOn: $prompt).onChange(of: prompt) { _,_ in endpoint = ""; key = "" }
            TextField(L(prompt ? "tr.url" : "tr.address"), text: $endpoint)
                .onChange(of: endpoint) { _,_ in key = "" }
            if prompt { TextField(L("tr.model"), text: $model) }
            else { Text(L("tr.httpHint")).foregroundStyle(.secondary) }
            TextField(L("tr.instruction"), text: $instruction)
            SecureField(L("tr.key"), text: $key)
            Button(L("tr.add"), action: add)
            if !status.isEmpty { Text(status) }
        }
    }
}

private struct CustomLine: View {
    let data: TranslationModel
    let message: MessageItem
    let name: String
    @State private var confirm = false
    @State private var filter = ""
    @State private var failed = false
    var body: some View {
        if let action = data.settings.actions[name] {
            switch data.result(message, action: name) {
            case .loading: Text(name + " · " + L("tr.running"))
            case .failed:
                Text(name + " · " + L("tr.actionFailed"))
                Button(L("tr.retry")) { data.run(message, action: name) }
                Button(L("tr.hide")) { data.hide(message, action: name) }
            case let .custom(text):
                Text(name).font(.caption).foregroundStyle(.secondary)
                Text(verbatim: text).textSelection(.enabled)
                HStack {
                    Button(L("actions.copy")) {
                        NSPasteboard.general.clearContents()
                        NSPasteboard.general.setString(text, forType: .string)
                    }
                    Button(L("tr.hide")) { data.hide(message, action: name) }
                    if action.rules[message.rid] != nil {
                        Button(L("tr.stopAction")) { failed = !data.trigger(name, room: message.rid, filter: nil) }
                    } else { Button(L("tr.runHere")) { confirm.toggle() } }
                }
                if confirm && action.rules[message.rid] == nil {
                    Text(action.endpoint + " · " + L("tr.actionNotice"))
                    TextField(L("tr.filter"), text: $filter)
                    Button(L("tr.save")) {
                        failed = !data.trigger(name, room: message.rid, filter: filter)
                        confirm = false
                    }
                    Button(L("tr.cancel")) { confirm = false }
                }
                if failed { Text(L("tr.actionFailed")) }
            default: EmptyView()
            }
        }
    }
}

struct DraftReview: View {
    @Environment(\.closeModal) private var close
    @Environment(AppModel.self) private var app
    let model: RoomModel
    let data: TranslationModel
    @State private var original: String
    @State private var target: String
    @State private var settings: TranslationSettings
    @State private var result: (TranslatedMessage, TranslatedMessage)?
    @State private var pending: Task<Void, Never>?
    @State private var failed = false

    init(model: RoomModel, data: TranslationModel) {
        self.model = model
        self.data = data
        _original = State(initialValue: model.draft)
        _target = State(initialValue: data.settings.rules[model.rid] ?? data.settings.target)
        _settings = State(initialValue: data.settings)
    }

    private var current: Bool {
        app.translations === data && data.canTranslateDraft && data.settings == settings
            && model.canTranslateDraft && model.draft == original
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(L("tr.draft")).font(.headline)
            Text(L("tr.review")).foregroundStyle(.secondary)
            HStack {
                TextField(L("tr.target"), text: $target)
                    .textFieldStyle(.roundedBorder)
                    .firstModalField()
                    .disabled(pending != nil)
                    .onChange(of: target) { _,_ in result = nil; failed = false }
                Button(L(pending == nil ? "tr.translate" : "tr.loading")) {
                    result = nil
                    failed = false
                    pending = Task {
                        let pair = await data.review(original, target: target) { current }
                        guard !Task.isCancelled else { return }
                        result = pair
                        failed = pair == nil
                        pending = nil
                    }
                }.disabled(pending != nil || !current)
            }
            ScrollView {
                VStack(alignment: .leading, spacing: 8) {
                    Text(L("tr.original")).font(.headline)
                    Text(original)
                    if let (forward, back) = result {
                        Text("\(forward.source) → \(forward.target)").font(.headline)
                        Text(forward.text)
                        Text("\(L("tr.back")) · \(forward.target) → \(forward.source)").font(.headline)
                        Text(back.text)
                    }
                }.frame(maxWidth: .infinity, alignment: .leading).textSelection(.enabled)
            }.frame(maxHeight: 280)
            if failed { Text(L("tr.unverified")).foregroundStyle(.secondary) }
            HStack {
                Button(L("tr.cancel")) { close() }
                Spacer()
                Button(L("tr.use")) {
                    guard current, let (forward, _) = result else { return }
                    model.draft = forward.text
                    close()
                }.disabled(result == nil || !current)
            }
        }
        .padding()
        .frame(width: 480)
        .onDisappear { pending?.cancel() }
    }
}
