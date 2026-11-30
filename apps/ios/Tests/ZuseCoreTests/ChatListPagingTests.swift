import Foundation
import Testing

@testable import ZuseCore

private func section(_ count: Int) -> ChatListSection {
  ChatListSection(
    id: "computer|p", title: "Zuse", isCloud: false,
    rows: (0..<count).map { index in
      ChatListRow(
        id: "computer|c\(index)", chatID: "c\(index)", placeKey: ChatList.computerPlace,
        placeLabel: "Studio", projectKey: "p", projectName: "Zuse", title: "Chat \(index)")
    })
}

@Test func shortSectionsShowEveryChatWithoutAToggle() {
  let page = section(6).page()
  #expect(page.rows.count == 6)
  #expect(page.hiddenCount == 0)
  #expect(page.toggleTitle == nil)
  #expect(section(0).page().rows.isEmpty)
}

@Test func longSectionsPreviewSixThenShowMore() {
  let long = section(9)
  let preview = long.page()
  #expect(preview.rows.map(\.chatID) == ["c0", "c1", "c2", "c3", "c4", "c5"])
  #expect(preview.hiddenCount == 3)
  #expect(preview.toggleTitle == "Show 3 more")
  let expanded = long.page(expanded: true)
  #expect(expanded.rows.count == 9)
  #expect(expanded.toggleTitle == "Show less")
  #expect(long.page(limit: 4).toggleTitle == "Show 5 more")
}

@Test func foldedSectionsShowNothing() {
  let page = section(9).page(folded: true, expanded: true, keeping: "computer|c8")
  #expect(page.rows.isEmpty)
  #expect(page.toggleTitle == nil)
}

@Test func previewStretchesToKeepTheOpenChat() {
  let long = section(10)
  let page = long.page(keeping: "computer|c7")
  #expect(page.rows.last?.chatID == "c7")
  #expect(page.rows.count == 8)
  #expect(page.toggleTitle == "Show 2 more")
  // A chat already in the preview, or one from elsewhere, changes nothing.
  #expect(long.page(keeping: "computer|c2").rows.count == 6)
  #expect(long.page(keeping: "cloud|other").rows.count == 6)
  // Keeping the last chat shows them all, with nothing left to toggle.
  #expect(long.page(keeping: "computer|c9").toggleTitle == nil)
}

@Test func trailingLabelIsTheAgeUnlessTheChatIsBusyOrStuck() {
  let now = Date()
  func row(status: String?, minutesAgo: Double?) -> ChatListRow {
    ChatListRow(
      id: "cloud|w", chatID: "w", placeKey: ChatList.cloudPlace, placeLabel: "Zuse Cloud",
      projectKey: "p", projectName: "acme/web", title: "Chat",
      lastActivity: minutesAgo.map { now.addingTimeInterval(-$0 * 60) }, status: status)
  }
  #expect(row(status: nil, minutesAgo: 0.2).trailing(now: now) == "now")
  #expect(row(status: "Ready", minutesAgo: 11 * 60).trailing(now: now) == "11h")
  #expect(row(status: nil, minutesAgo: 2 * 1_440).trailing(now: now) == "2d")
  #expect(row(status: "Paused", minutesAgo: 30).trailing(now: now) == "Paused")
  #expect(row(status: "Starting", minutesAgo: nil).trailing(now: now) == "Starting")
  #expect(
    row(status: "Ready", minutesAgo: 5).trailing(status: "Pause pending", now: now)
      == "Pause pending")
  #expect(row(status: nil, minutesAgo: nil).trailing(now: now).isEmpty)
  #expect(row(status: "Ready", minutesAgo: 5).activeStatus() == nil)
  #expect(row(status: "Paused", minutesAgo: 5).activeStatus() == "Paused")
}

@Test func generatedCloudBranchNamesNeverShow() {
  #expect(ChatList.namedBranch("cloud-5c4156c6d7c1") == nil)
  #expect(ChatList.namedBranch("Cloud-5C4156C6D7C1") == nil)
  #expect(ChatList.namedBranch(" cloud-0123456789abcdef ") == nil)
  #expect(ChatList.namedBranch(nil) == nil)
  #expect(ChatList.namedBranch("  ") == nil)
  // Names a person chose stay, even when they start the same way.
  #expect(ChatList.namedBranch("cloud-sync") == "cloud-sync")
  #expect(ChatList.namedBranch("cloud-cafe") == "cloud-cafe")
  #expect(ChatList.namedBranch("cloud-5c4156c6d7c1-retry") == "cloud-5c4156c6d7c1-retry")
  #expect(ChatList.namedBranch("feature/cloud-5c4156c6d7c1") == "feature/cloud-5c4156c6d7c1")
  #expect(ChatList.namedBranch("fix-flake") == "fix-flake")
}

@Test func cloudRowsDropGeneratedBranches() {
  var chat = CloudChat(
    workspaceId: "ws", projectId: "proj", chatId: "c", initialSessionId: "s",
    activeSessionId: nil, title: "Chat", repositoryDisplayName: "acme/web", state: "paused",
    desiredState: "paused", runtimeState: "offline")
  chat.branch = "cloud-5c4156c6d7c1"
  #expect(ChatList.row(cloud: chat).branch == nil)
  #expect(chat.summary() == "acme/web · Paused")
  chat.branch = "pricing-refresh"
  #expect(ChatList.row(cloud: chat).branch == "pricing-refresh")
}

@Test func foldsRoundTripThroughOneStableString() {
  var stored = ""
  stored = ChatListFolds.toggling("computer|p", in: stored)
  stored = ChatListFolds.toggling("cloud|acme/web", in: stored)
  #expect(stored == "cloud|acme/web\ncomputer|p")
  #expect(ChatListFolds.decode(stored) == ["computer|p", "cloud|acme/web"])
  stored = ChatListFolds.toggling("computer|p", in: stored)
  #expect(ChatListFolds.decode(stored) == ["cloud|acme/web"])
  #expect(ChatListFolds.decode("").isEmpty)
  #expect(ChatListFolds.encode(["", "bad\nid"]).isEmpty)
}
