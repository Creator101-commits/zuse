import XCTest

/// A streaming reply must not move what someone scrolled back to read.
final class TranscriptScrollStabilityTests: XCTestCase {
  @MainActor func testStreamingReplyDoesNotMoveOlderMessagesBeingRead() throws {
    let app = XCUIApplication()
    app.launchArguments = ["--native-preview", "--conversation-preview", "--streaming-preview"]
    app.launch()
    let transcript = app.collectionViews["chat-transcript"]
    XCTAssertTrue(transcript.waitForExistence(timeout: 20))
    // Scroll well away from the latest message, to the start of the conversation.
    for _ in 0..<4 {
      transcript.swipeDown(velocity: .fast)
      sleep(1)
    }
    let reading = app.staticTexts.containing(
      NSPredicate(format: "label CONTAINS %@", "feels cramped on iPhone")
    ).firstMatch
    XCTAssertTrue(reading.isHittable, "scrolled back to an older message")
    // Let any momentum settle, then watch it through several streamed updates.
    sleep(2)
    let before = reading.frame.minY
    sleep(3)
    XCTAssertEqual(reading.frame.minY, before, accuracy: 2, "older message moved while streaming")
  }
}
