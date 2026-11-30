#if os(iOS)
  import Foundation
  import MetricKit

  /// iOS's own freeze reports. When the main thread stalls for a quarter second or more, iOS
  /// records the call stacks and hands them over on a later launch; they are kept on the device
  /// in `tmp/hang-reports` so a test phone's reports can be copied off over USB with
  /// `devicectl device copy from`. Nothing is sent anywhere.
  final class HangReports: NSObject, MXMetricManagerSubscriber, @unchecked Sendable {
    static let shared = HangReports()

    func start() { MXMetricManager.shared.add(self) }

    func didReceive(_ payloads: [MXDiagnosticPayload]) {
      let folder = FileManager.default.temporaryDirectory.appendingPathComponent("hang-reports")
      try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
      for payload in payloads {
        let name = "\(Int(Date().timeIntervalSince1970))-\(UUID().uuidString.prefix(8)).json"
        try? payload.jsonRepresentation().write(to: folder.appendingPathComponent(name))
      }
    }
  }
#endif
