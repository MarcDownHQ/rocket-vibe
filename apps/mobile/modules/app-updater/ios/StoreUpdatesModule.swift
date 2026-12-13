import ExpoModulesCore
import Foundation

public final class StoreUpdatesModule: Module {
  public func definition() -> ModuleDefinition {
    Name("StoreUpdates")
    Function("version") { Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "" }
    AsyncFunction("lookup") { () async throws -> [String: String]? in
      guard let id = Bundle.main.bundleIdentifier else { throw URLError(.badURL) }
      var url = URLComponents(string: "https://itunes.apple.com/lookup")
      url?.queryItems = [URLQueryItem(name: "bundleId", value: id),
                         URLQueryItem(name: "country", value: Locale.current.region?.identifier ?? "US")]
      guard let endpoint = url?.url else { throw URLError(.badURL) }
      let request = URLRequest(url: endpoint, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 15)
      let (data, response) = try await URLSession.shared.data(for: request)
      guard (response as? HTTPURLResponse)?.statusCode == 200 else { throw URLError(.badServerResponse) }
      let entries = try JSONDecoder().decode(Page.self, from: data).results
      guard let app = entries.first(where: { $0.bundleId == id && $0.trackId > 0 }) else { return nil }
      return ["version": app.version, "page": "https://apps.apple.com/app/id\(app.trackId)"]
    }
  }

  private struct Page: Decodable {
    let results: [Listing]
    struct Listing: Decodable {
      let bundleId: String
      let version: String
      let trackId: Int64
    }
  }
}
