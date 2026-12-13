import ExpoModulesCore
import UIKit

private final class FileExport: NSObject, UIDocumentPickerDelegate {
  private var result: Promise?
  func present(_ url: URL, from controller: UIViewController, promise: Promise) {
    guard result == nil, !controller.isBeingDismissed, controller.view.window != nil else {
      promise.reject("export_busy", "Another export is in progress")
      return
    }
    result = promise
    let picker = UIDocumentPickerViewController(forExporting: [url], asCopy: true)
    picker.delegate = self
    controller.present(picker, animated: true)
  }
  func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
    result?.resolve(urls.first?.absoluteString)
    result = nil
  }
  func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) {
    result?.resolve(nil)
    result = nil
  }
}

public final class DownloadsModule: Module {
  private let exporter = FileExport()
  public func definition() -> ModuleDefinition {
    Name("Downloads")
    AsyncFunction("save") { (source: String, _: String, _: String?, promise: Promise) in
      guard let controller = self.appContext?.utilities?.currentViewController(),
            let file = URL(string: source), file.isFileURL, FileManager.default.isReadableFile(atPath: file.path) else {
        promise.reject("export_unavailable", "Cannot export this file")
        return
      }
      self.exporter.present(file, from: controller, promise: promise)
    }.runOnQueue(.main)
  }
}
