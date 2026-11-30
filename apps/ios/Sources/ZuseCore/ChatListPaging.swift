import Foundation

/// What one project section of the Chats list shows: its first few chats, the rest behind a
/// "Show N more" row that expands in place, or nothing while the section is folded.
public struct ChatListPage: Hashable, Sendable {
  public let rows: [ChatListRow]
  /// Chats left out of the preview; 0 when every chat shows.
  public let hiddenCount: Int
  /// The section is expanded past its preview and can fold back with "Show less".
  public let canShowLess: Bool
  public init(rows: [ChatListRow], hiddenCount: Int = 0, canShowLess: Bool = false) {
    self.rows = rows
    self.hiddenCount = hiddenCount
    self.canShowLess = canShowLess
  }
  /// The toggle row's label, nil when the section is short enough to show whole.
  public var toggleTitle: String? {
    if hiddenCount > 0 { return "Show \(hiddenCount) more" }
    return canShowLess ? "Show less" : nil
  }
}

extension ChatListSection {
  /// The rows this section shows. A folded section shows none; an expanded one shows them all;
  /// otherwise the first `limit` show, stretched to reach `keeping` (the open chat) so opening
  /// an older chat never hides it or moves the rows above it.
  public func page(
    folded: Bool = false, expanded: Bool = false, keeping kept: String? = nil,
    limit: Int = ChatList.previewCount
  ) -> ChatListPage {
    if folded { return ChatListPage(rows: []) }
    guard rows.count > limit else { return ChatListPage(rows: rows) }
    if expanded { return ChatListPage(rows: rows, canShowLess: true) }
    var shown = max(limit, 0)
    if let kept, let index = rows.firstIndex(where: { $0.id == kept }), index >= shown {
      shown = index + 1
    }
    return ChatListPage(rows: Array(rows.prefix(shown)), hiddenCount: rows.count - shown)
  }
}

extension ChatListRow {
  /// The short label at the end of a compact row: the chat's state while it is doing something
  /// or stuck ("Paused", "Starting"; `status` replaces the row's own), otherwise how long ago it
  /// was active ("now", "11h", "2d"). Empty when neither is known.
  public func trailing(status override: String? = nil, now: Date = Date()) -> String {
    activeStatus(override) ?? lastActivity.map { CompactTime.label($0, now: now) } ?? ""
  }
  /// The chat's state when it is worth a mention (`status` replaces the row's own): nil while it
  /// is simply ready to use.
  public func activeStatus(_ override: String? = nil) -> String? {
    guard let state = override ?? status, !state.isEmpty, !Self.settledStatuses.contains(state)
    else { return nil }
    return state
  }
  /// States that need no mention: the chat is simply there to use.
  static let settledStatuses: Set<String> = ["Ready", "Idle"]
}

extension ChatList {
  /// Chats a project section shows before "Show N more".
  public static let previewCount = 6

  /// The branch to show for a chat: nil for blank names and for the placeholder names Zuse Cloud
  /// gives workspaces nobody named (`cloud-` and a hex id, like `cloud-5c4156c6d7c1`), so only
  /// branches a person chose ever appear.
  public static func namedBranch(_ branch: String?) -> String? {
    guard let name = branch?.trimmingCharacters(in: .whitespacesAndNewlines), !name.isEmpty
    else { return nil }
    let prefix = "cloud-"
    if name.lowercased().hasPrefix(prefix) {
      let id = name.dropFirst(prefix.count)
      if id.count >= 8, id.allSatisfy({ "0123456789abcdefABCDEF".contains($0) }) { return nil }
    }
    return name
  }
}

/// The project sections a person folded in the Chats list, kept as one string so it can live in
/// user defaults: section ids, one per line, sorted so the stored value is stable.
public enum ChatListFolds {
  public static func decode(_ stored: String) -> Set<String> {
    Set(stored.split(separator: "\n").map(String.init).filter { !$0.isEmpty })
  }
  public static func encode(_ ids: Set<String>) -> String {
    ids.filter { !$0.isEmpty && !$0.contains("\n") }.sorted().joined(separator: "\n")
  }
  /// `stored` with `id` folded if it was open, or opened if it was folded.
  public static func toggling(_ id: String, in stored: String) -> String {
    var ids = decode(stored)
    if ids.remove(id) == nil { ids.insert(id) }
    return encode(ids)
  }
}
