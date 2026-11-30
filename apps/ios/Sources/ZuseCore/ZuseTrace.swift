import Foundation

/// Debug-only connection trace: timestamped lines on standard output, so a device run with
/// `xcrun devicectl device process launch --console` shows what each connection attempt does.
/// Release builds compile it out. Log hosts, routes and states only, never tokens, pairing
/// keys or message contents; pass URLs through `redact`.
public enum ZuseTrace {
  #if DEBUG
    private static let start = ContinuousClock.now
    nonisolated(unsafe) private static let traceFile: FileHandle? = {
      let url = FileManager.default.temporaryDirectory.appendingPathComponent("zusetrace.log")
      FileManager.default.createFile(atPath: url.path, contents: nil)
      return try? FileHandle(forWritingTo: url)
    }()
  #endif

  public static func log(_ area: String, _ message: @autoclosure () -> String) {
    #if DEBUG
      let elapsed = ContinuousClock.now - start
      let seconds =
        Double(elapsed.components.seconds) + Double(elapsed.components.attoseconds) / 1e18
      let line = "ZUSETRACE \(String(format: "%9.3f", seconds)) [\(area)] \(message())\n"
      // One unbuffered write per line: stdout is not a terminal under the device console.
      FileHandle.standardOutput.write(Data(line.utf8))
      // Also kept in a file, for runs whose output isn't captured (UI tests).
      if let handle = traceFile {
        handle.seekToEndOfFile()
        handle.write(Data(line.utf8))
      }
    #endif
  }

  /// Scheme, host and port only: drops credentials, path, query (tokens) and fragment
  /// (pairing keys).
  public static func redact(_ value: String) -> String {
    guard let url = URLComponents(string: value), let host = url.host else { return "<url>" }
    let scheme = url.scheme.map { $0 + "://" } ?? ""
    let port = url.port.map { ":\($0)" } ?? ""
    return scheme + host + port
  }

  /// Milliseconds since `start`, for timing a step.
  public static func ms(since start: ContinuousClock.Instant) -> Int {
    let elapsed = ContinuousClock.now - start
    return Int(elapsed.components.seconds * 1000)
      + Int(elapsed.components.attoseconds / 1_000_000_000_000_000)
  }
}
