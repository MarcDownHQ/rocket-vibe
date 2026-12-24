extension AppDelegate {
  func start(in window: UIWindow, _ options: [UIApplication.LaunchOptionsKey: Any]) {
    self.window = window
    initialOptions = nil
    reactNativeFactory?.startReactNative(withModuleName: "main", in: window, launchOptions: options)
  }

  /// A call answered on a locked phone runs before any scene: the first one takes over this window's content.
  @objc func startWithoutScene() {
    guard window == nil else { return }
    start(in: UIWindow(frame: UIScreen.main.bounds), initialOptions ?? [:])
  }
}

@objc(RocketVibeSceneDelegate)
final class RocketVibeSceneDelegate: UIResponder, UIWindowSceneDelegate {
  var window: UIWindow?
  private var app: AppDelegate? { UIApplication.shared.delegate as? AppDelegate }

  func scene(_ scene: UIScene, willConnectTo session: UISceneSession,
             options connection: UIScene.ConnectionOptions) {
    guard let scene = scene as? UIWindowScene, let app, app.reactNativeFactory != nil else { return }
    let window = UIWindow(windowScene: scene)
    self.window = window
    if let root = app.window?.rootViewController {
      app.window?.rootViewController = nil
      app.window = window
      window.rootViewController = root
      window.makeKeyAndVisible()
    } else {
      var options = app.initialOptions ?? [:]
      if let url = connection.urlContexts.first?.url ?? connection.userActivities.first?.webpageURL {
        options[.url] = url
      }
      if let response = connection.notificationResponse {
        options[.remoteNotification] = response.notification.request.content.userInfo
      }
      app.start(in: window, options)
    }
    self.scene(scene, openURLContexts: connection.urlContexts)
    for activity in connection.userActivities { self.scene(scene, continue: activity) }
  }

  func scene(_ scene: UIScene, openURLContexts contexts: Set<UIOpenURLContext>) {
    for context in contexts {
      var options: [UIApplication.OpenURLOptionsKey: Any] = [.openInPlace: context.options.openInPlace]
      options[.sourceApplication] = context.options.sourceApplication
      options[.annotation] = context.options.annotation
      _ = app?.application(.shared, open: context.url, options: options)
    }
  }

  func scene(_ scene: UIScene, continue activity: NSUserActivity) {
    _ = app?.application(.shared, continue: activity, restorationHandler: { _ in })
  }

  func sceneDidBecomeActive(_ scene: UIScene) { app?.applicationDidBecomeActive(.shared) }
  func sceneWillResignActive(_ scene: UIScene) { app?.applicationWillResignActive(.shared) }
  func sceneWillEnterForeground(_ scene: UIScene) { app?.applicationWillEnterForeground(.shared) }
  func sceneDidEnterBackground(_ scene: UIScene) { app?.applicationDidEnterBackground(.shared) }
}
