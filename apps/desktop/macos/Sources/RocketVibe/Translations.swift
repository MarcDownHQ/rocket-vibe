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
                Text("\(value.source) → \(value.target) · \(data.settings.provider)").font(.caption).foregroundStyle(.secondary)
                Text(value.text).textSelection(.enabled)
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
            default: EmptyView()
            }
        }
        .frame(minHeight: 1)
        .buttonStyle(.link)
        .onScrollVisibilityChange(threshold: 0.1) { shown in
            visible = shown
            if shown { data.run(message, automatic: true) }
        }
        .onChange(of: rule) { _,_ in if visible { data.run(message, automatic: true) } }
    }
}
