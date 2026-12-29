import Foundation
import Observation
import RocketVibeCore

@MainActor @Observable
public final class TranslationModel {
    public enum Result {
        case loading, failed, hidden, ready(TranslatedMessage), custom(String)
    }
    private struct Key: Hashable {
        let room: String
        let id: String
        let text: String
        let action: String
        init(_ message: MessageItem, action: String = "") {
            self.action = action
            room = message.rid
            id = message.id
            text = message.text ?? ""
        }
    }
    private let owner: String
    public private(set) var settings: TranslationSettings
    public var draft: TranslationSettings
    private var results: [Key: Result] = [:]
    private var tasks: [Key: Task<Void, Never>] = [:]

    private let client: Client
    public var experimental: Bool { client.experimentalProviders() }

    init(_ provider: ChatProvider, client: Client) {
        self.client = client
        let key: String
        switch provider {
        case let .rocketChat(chat): key = chat.translationOwner()
        case let .vibez(chat): key = chat.translationOwner()
        case let .whatsapp(chat): key = chat.translationOwner()
        }
        owner = key
        var saved = translationPreferences(owner: key)
        if saved.provider == "experimental" && !client.experimentalProviders() { saved.provider = "off"; saved.rules = [:] }
        settings = saved
        draft = saved
    }

    public func save() -> Bool {
        var next = draft
        if next.provider == "off" {
            next.endpoint = ""
            next.key = ""
            next.model = ""
        }
        if next.provider != settings.provider || next.endpoint != settings.endpoint ||
            next.key != settings.key || next.model != settings.model {
            next.rules = [:]
        }
        guard saveTranslationPreferences(owner: owner, preferences: next) else { return false }
        for key in Array(results.keys) where key.action.isEmpty { clear(key) }
        settings = next
        draft = next
        return true
    }

    func cancel() {
        for task in tasks.values { task.cancel() }
        tasks.removeAll()
        results.removeAll()
    }

    public func rule(_ room: String, source: String?) -> Bool {
        guard settings.provider != "experimental" || experimental else { return false }
        var next = settings
        next.rules[room] = source
        guard saveTranslationPreferences(owner: owner, preferences: next) else { return false }
        settings = next
        draft.rules = next.rules
        return true
    }

    private func clear(_ key: Key) {
        tasks.removeValue(forKey: key)?.cancel()
        results.removeValue(forKey: key)
    }

    public func saveAction(_ name: String, action: PersonalAction?) -> Bool {
        var next = settings
        next.actions[name] = action
        guard saveTranslationPreferences(owner: owner, preferences: next) else { return false }
        if action == nil {
            for key in Array(results.keys) where key.action == name { clear(key) }
        }
        settings = next
        draft.actions = next.actions
        return true
    }

    public func trigger(_ name: String, room: String, filter: String?) -> Bool {
        guard var action = settings.actions[name] else { return false }
        action.rules[room] = filter?.trimmingCharacters(in: .whitespacesAndNewlines)
        guard saveAction(name, action: action) else { return false }
        for key in Array(tasks.keys) where key.action == name && key.room == room { clear(key) }
        return true
    }

    public func result(_ message: MessageItem, action: String = "") -> Result? { results[Key(message, action: action)] }
    public func hide(_ message: MessageItem, action: String = "") {
        let key = Key(message, action: action)
        tasks.removeValue(forKey: key)?.cancel()
        results[key] = .hidden
    }

    public func visible(_ message: MessageItem) {
        run(message, automatic: true)
        for (name, action) in settings.actions {
            if let filter = action.rules[message.rid],
               filter.isEmpty || (message.text ?? "").lowercased().contains(filter.lowercased()) {
                run(message, action: name, automatic: true)
            }
        }
    }

    public var canTranslateDraft: Bool {
        settings.provider != "off" && (settings.provider != "experimental" || experimental)
    }

    public func review(_ original: String, target: String, current: () -> Bool) async -> (TranslatedMessage, TranslatedMessage)? {
        let saved = settings
        var request = saved
        request.target = target.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        func valid() -> Bool {
            !Task.isCancelled && current() && canTranslateDraft && settings == saved
        }
        guard valid(), let forward = try? await client.translateMessage(preferences: request, text: original, automaticRoom: nil),
              valid(), forward.source != "und", forward.source != forward.target else { return nil }
        request.target = forward.source
        guard let back = try? await client.translateMessage(preferences: request, text: forward.text, automaticRoom: nil),
              valid() else { return nil }
        return (forward, back)
    }

    public func run(_ message: MessageItem, action: String = "", target: String? = nil, automatic: Bool = false) {
        let key = Key(message, action: action)
        let rule = settings.rules[key.room]
        guard !automatic || results[key] == nil else { return }
        let custom = settings.actions[action]
        if action.isEmpty {
            guard settings.provider != "experimental" || experimental else { return }
            guard !automatic || rule != nil else { return }
            guard settings.provider != "off" else { results[key] = .failed; return }
        } else if custom == nil { return }
        var config = settings
        if let target { config.target = target }
        if results.count >= 256, let oldest = results.keys.first {
            results.removeValue(forKey: oldest)
            tasks.removeValue(forKey: oldest)?.cancel()
        }
        tasks[key]?.cancel()
        results[key] = .loading
        let service = client
        tasks[key] = Task { [weak self] in
            if let custom {
                let text = await service.runPersonalAction(action: custom, text: key.text, automaticRoom: automatic ? key.room : nil)
                guard !Task.isCancelled, let self else { return }
                tasks[key] = nil
                results[key] = text.map(Result.custom) ?? .failed
                return
            }
            let value = try? await service.translateMessage(preferences: config, text: key.text, automaticRoom: automatic ? key.room : nil)
            guard !Task.isCancelled, let self else { return }
            tasks[key] = nil
            if automatic && (settings.rules[key.room] != rule || value?.source != rule) {
                results[key] = .hidden
            } else if let value { results[key] = .ready(value) }
            else { results[key] = .failed }
        }
    }
}
