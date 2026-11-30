import XCTest

/// A streaming reply must not move what someone scrolled back to read.
final class TranscriptScrollStabilityTests: XCTestCase {
  @MainActor func testStreamingReplyDoesNotMoveOlderMessagesBeingRead() throws {
    let app = XCUIApplication()
    app.launchArguments = ["--native-preview", "--conversation-preview", "--streaming-preview"]
    app.launch()
    let transcript = app.scrollViews["chat-transcript"]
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

  /// Scrolled back, a button brings the latest message into view and then goes away.
  @MainActor func testScrollToLatestButton() throws {
    let app = XCUIApplication()
    app.launchArguments = ["--native-preview", "--large-transcript"]
    app.launch()
    let latest = app.staticTexts["Review the changes for task 9999."]
    XCTAssertTrue(latest.waitForExistence(timeout: 20), "opened at the latest message")
    let button = app.buttons["scroll-to-latest"]
    XCTAssertFalse(button.exists, "no button at the latest message")
    let transcript = app.scrollViews["chat-transcript"]
    for _ in 0..<3 { transcript.swipeDown(velocity: .fast) }
    XCTAssertTrue(button.waitForExistence(timeout: 5), "button while scrolled back")
    button.tap()
    XCTAssertTrue(latest.waitForExistence(timeout: 5))
    XCTAssertTrue(latest.isHittable, "latest message in view")
    let gone = XCTNSPredicateExpectation(
      predicate: NSPredicate(format: "exists == false"), object: button)
    XCTAssertEqual(XCTWaiter.wait(for: [gone], timeout: 5), .completed, "button goes away")
  }
}
