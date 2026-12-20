import Foundation
import Observation
import RocketVibeCore

@MainActor @Observable
public final class TranslationModel {
    public enum Result {
        case loading, failed, hidden, ready(TranslatedMessage)
    }
    private struct Key: Hashable {
        let room: String
        let id: String
        let text: String
        init(_ message: MessageItem) {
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
        cancel()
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

    public func result(_ message: MessageItem) -> Result? { results[Key(message)] }
    public func hide(_ message: MessageItem) {
        let key = Key(message)
        tasks.removeValue(forKey: key)?.cancel()
        results[key] = .hidden
    }

    public func run(_ message: MessageItem, target: String? = nil, automatic: Bool = false) {
        let key = Key(message)
        let rule = settings.rules[key.room]
        guard settings.provider != "experimental" || experimental else { return }
        guard !automatic || (rule != nil && results[key] == nil) else { return }
        guard settings.provider != "off" else { results[key] = .failed; return }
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
