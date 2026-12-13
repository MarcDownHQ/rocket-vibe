import ExpoModulesCore
import WebKit

public final class WebCookiesModule: Module {
  public func definition() -> ModuleDefinition {
    Name("WebCookies")
    // Only the Slack sign-in flow consumes cookies. Never expose unrelated sites.
    AsyncFunction("get") { (origin: String, promise: Promise) in
      guard origin == "https://slack.com" else { promise.resolve(""); return }
      WKWebsiteDataStore.default().httpCookieStore.getAllCookies { cookies in
        let now = Date()
        let session = cookies.filter {
          ["slack.com", ".slack.com"].contains($0.domain.lowercased()) &&
          $0.path == "/" && $0.name == "d" && ($0.expiresDate ?? .distantFuture) > now
        }
        promise.resolve(HTTPCookie.requestHeaderFields(with: session)["Cookie"] ?? "")
      }
    }.runOnQueue(.main)
    AsyncFunction("userAgent") { (promise: Promise) in
      let view = WKWebView(frame: .zero)
      view.evaluateJavaScript("navigator.userAgent") { [view] agent, _ in
        withExtendedLifetime(view) { promise.resolve(agent as? String) }
      }
    }.runOnQueue(.main)
    AsyncFunction("clear") { (promise: Promise) in
      let types: Set<String> = [WKWebsiteDataTypeCookies, WKWebsiteDataTypeLocalStorage,
                                WKWebsiteDataTypeSessionStorage, WKWebsiteDataTypeIndexedDBDatabases]
      WKWebsiteDataStore.default().removeData(ofTypes: types, modifiedSince: .distantPast) {
        promise.resolve()
      }
    }.runOnQueue(.main)
  }
}
