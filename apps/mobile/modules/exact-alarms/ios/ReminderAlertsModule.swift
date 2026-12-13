import ExpoModulesCore
import UIKit
import UserNotifications

public final class ReminderAlertsModule: Module {
  public func definition() -> ModuleDefinition {
    Name("ReminderAlerts")
    AsyncFunction("enabled") { () async -> Bool in
      let settings = await UNUserNotificationCenter.current().notificationSettings()
      return settings.authorizationStatus == .notDetermined || settings.alertSetting == .enabled
    }
    AsyncFunction("openSettings") { () async -> Bool in
      guard let url = URL(string: UIApplication.openNotificationSettingsURLString) else { return false }
      return await UIApplication.shared.open(url)
    }
  }
}
