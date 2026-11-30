import SwiftUI
import Textual
import ZuseCore

#if os(iOS)
  import UIKit
#endif

#if os(iOS)
  /// The conversation, newest at the bottom. SwiftUI lays rows out one after another at their
  /// real height, so they can't overlap or jump while they measure. The list follows new content
  /// only while the reader is at the latest message; scrolled back, what they read stays put.
  struct TranscriptView: View {
    let messages: [ChatMessage]
    let sessionID: String
    let rpc: RPCClient?
    /// The host reports a turn in progress.
    var running = false
    var bottomInset: CGFloat = 0
    var respond: ((ChatMessage, String) async throws -> Void)?
    /// Opens the computer's working changes from a turn's changes card.
    var openChanges: (() -> Void)?

    var body: some View {
      TranscriptScroll(
        sessionID: sessionID, items: ChatTimeline.project(messages, running: running), rpc: rpc,
        bottomInset: bottomInset, respond: respond, openChanges: openChanges
      )
      // Each chat keeps its own scroll state and opens at its latest message.
      .id(sessionID)
    }
  }

  /// One message row. It compares only its content, so an update re-renders the rows that
  /// changed (a streaming reply) rather than every visible row.
  private struct TranscriptRow: View, @MainActor Equatable {
    let item: TimelineItem
    let rpc: RPCClient?
    let respond: ((ChatMessage, String) async throws -> Void)?
    let openChanges: (() -> Void)?
    static func == (lhs: Self, rhs: Self) -> Bool {
      lhs.item == rhs.item && lhs.rpc === rhs.rpc
        && (lhs.respond == nil) == (rhs.respond == nil)
        && (lhs.openChanges == nil) == (rhs.openChanges == nil)
    }
    var body: some View {
      TimelineItemView(
        item: item, rpc: rpc, respond: respond, resize: TranscriptScroll.resizeInPlace,
        openChanges: openChanges)
    }
  }

  private struct TranscriptScroll: View {
    let sessionID: String
    let items: [TimelineItem]
    let rpc: RPCClient?
    let bottomInset: CGFloat
    let respond: ((ChatMessage, String) async throws -> Void)?
    let openChanges: (() -> Void)?
    @State private var position = ScrollPosition(
      edge: TranscriptPreviewFlags.startAtTop ? .top : .bottom)
    /// Whether new content scrolls into view: true at the latest message, false once the reader
    /// takes hold of the list, and true again when they let go at the bottom.
    @State private var following = !TranscriptPreviewFlags.startAtTop
    /// Hidden while a chat settles the first time it opens, then faded in. A chat already shown
    /// once in this run is never hidden again, even if its view is rebuilt mid-conversation.
    @State private var settled = false
    @MainActor private static var shown = Set<String>()
    @State private var geometryChanges = 0

    var body: some View {
      ScrollView {
        LazyVStack(spacing: 0) {
          ForEach(items) { item in
            TranscriptRow(item: item, rpc: rpc, respond: respond, openChanges: openChanges)
              .equatable()
          }
        }
        .scrollTargetLayout()
      }
      .scrollPosition($position)
      .defaultScrollAnchor(
        TranscriptPreviewFlags.startAtTop ? .top : .bottom, for: .initialOffset
      )
      // Following, every size change (a streamed line, a new row measuring, the composer)
      // keeps the latest message at the bottom; scrolled back, the top stays where it is, so
      // what is being read doesn't move.
      .defaultScrollAnchor(following ? .bottom : .top, for: .sizeChanges)
      .contentMargins(.bottom, bottomInset, for: .scrollContent)
      // Scrolling back to read puts the keyboard away at once, as it did before.
      .scrollDismissesKeyboard(.immediately)
      .onScrollGeometryChange(for: [Int].self) { geometry in
        // Watched only while opening: once shown, scrolling must not redraw the list.
        settled
          ? []
          : [
            Int(geometry.contentSize.height), Int(geometry.contentOffset.y),
            Int(geometry.containerSize.height), Int(geometry.contentInsets.bottom),
          ]
      } action: { _, _ in
        // Opening, the composer measures itself, the tab bar leaves and rows load for the
        // first time, each moving the list; it shows once that has stopped.
        if !settled { geometryChanges += 1 }
      }
      .onScrollPhaseChange { old, phase, context in
        if phase == .interacting {
          following = false
        } else if phase == .idle, old == .interacting || old == .decelerating {
          // Only the reader's own scrolling decides; the scroll view's settling never does.
          following = Self.isAtLatest(context.geometry)
        }
      }
      // While following, new content and a resized composer bring the end into view exactly.
      .onChange(of: items.last) { followLatest() }
      .onChange(of: bottomInset) { followLatest() }
      .accessibilityIdentifier("chat-transcript")
      .opacity(settled || Self.shown.contains(sessionID) ? 1 : 0)
      .task {
        if Self.shown.contains(sessionID) {
          settled = true
          return
        }
        // Shown once the geometry has been still for 150 ms, and after 0.6 s at the latest.
        let opened = ContinuousClock.now
        var seen = -1
        while !settled, !Task.isCancelled, ContinuousClock.now - opened < .milliseconds(600) {
          if seen == geometryChanges, ContinuousClock.now - opened > .milliseconds(150) { break }
          seen = geometryChanges
          try? await Task.sleep(for: .milliseconds(150))
        }
        followLatest()
        Self.shown.insert(sessionID)
        withAnimation(.easeOut(duration: 0.15)) { settled = true }
      }
    }

    private func followLatest() {
      guard following, !TranscriptPreviewFlags.startAtTop else { return }
      scrollToEnd()
      // A row that just appeared is placed by an estimate; once it has measured (the next
      // layout pass, and shortly after for text that lays out late), the end is set again.
      Task { @MainActor in
        await Task.yield()
        if following { scrollToEnd() }
        try? await Task.sleep(for: .milliseconds(50))
        if following { scrollToEnd() }
      }
    }
    private func scrollToEnd() {
      var quiet = Transaction()
      quiet.disablesAnimations = true
      withTransaction(quiet) { position.scrollTo(edge: .bottom) }
    }
    /// Within a short distance of the end counts as reading the latest message.
    private static func isAtLatest(_ geometry: ScrollGeometry) -> Bool {
      geometry.visibleRect.maxY >= geometry.contentSize.height - 60
    }
    /// A row opening or closing a disclosure changes height in place, without animation.
    static let resizeInPlace: RowResize = { change in
      var quiet = Transaction()
      quiet.disablesAnimations = true
      withTransaction(quiet, change)
    }
  }

#else
  import AppKit

  /// AppKit recycles hosting cells and estimates offscreen row heights.
  struct TranscriptView: NSViewControllerRepresentable {
    let messages: [ChatMessage]
    let sessionID: String
    let rpc: RPCClient?
    /// The host reports a turn in progress.
    var running = false
    var bottomInset: CGFloat = 0
    var respond: ((ChatMessage, String) async throws -> Void)?
    var openChanges: (() -> Void)?
    func makeNSViewController(context: Context) -> MacTranscriptController {
      MacTranscriptController()
    }
    func updateNSViewController(_ controller: MacTranscriptController, context: Context) {
      controller.update(
        ChatTimeline.project(messages, running: running), sessionID: sessionID, rpc: rpc,
        respond: respond, openChanges: openChanges)
    }
  }

  @MainActor
  final class MacTranscriptController: NSViewController,
    NSTableViewDataSource, NSTableViewDelegate
  {
    private let table = NSTableView()
    private let scroll = NSScrollView()
    private let latest = NSButton(title: "Latest", target: nil, action: nil)
    private var messages: [TimelineItem] = []
    private var sessionID = ""
    private var heights: [String: CGFloat] = [:]
    private var measuredWidth: CGFloat = 0
    private var rpc: RPCClient?
    private var respond: ((ChatMessage, String) async throws -> Void)?
    private var openChanges: (() -> Void)?
    override func loadView() {
      view = NSView()
      let column = NSTableColumn(identifier: NSUserInterfaceItemIdentifier("message"))
      column.resizingMask = .autoresizingMask
      table.addTableColumn(column)
      table.headerView = nil
      table.columnAutoresizingStyle = .uniformColumnAutoresizingStyle
      table.backgroundColor = .clear
      table.selectionHighlightStyle = .none
      table.intercellSpacing = .zero
      table.rowHeight = 160
      table.usesAutomaticRowHeights = false
      table.dataSource = self
      table.delegate = self
      table.setAccessibilityIdentifier("chat-transcript")
      scroll.documentView = table
      scroll.hasVerticalScroller = true
      scroll.drawsBackground = false
      scroll.translatesAutoresizingMaskIntoConstraints = false
      view.addSubview(scroll)
      latest.target = self
      latest.action = #selector(showLatest)
      latest.bezelStyle = .rounded
      latest.translatesAutoresizingMaskIntoConstraints = false
      latest.isHidden = true
      view.addSubview(latest)
      NSLayoutConstraint.activate([
        scroll.leadingAnchor.constraint(equalTo: view.leadingAnchor),
        scroll.trailingAnchor.constraint(equalTo: view.trailingAnchor),
        scroll.topAnchor.constraint(equalTo: view.topAnchor),
        scroll.bottomAnchor.constraint(equalTo: view.bottomAnchor),
        latest.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -20),
        latest.bottomAnchor.constraint(equalTo: view.bottomAnchor, constant: -12),
      ])
      scroll.contentView.postsBoundsChangedNotifications = true
      NotificationCenter.default.addObserver(
        self, selector: #selector(boundsChanged),
        name: NSView.boundsDidChangeNotification, object: scroll.contentView)
    }
    @objc private func boundsChanged() { updateLatestButton() }
    func numberOfRows(in tableView: NSTableView) -> Int { messages.count }
    func tableView(_ tableView: NSTableView, shouldSelectRow row: Int) -> Bool { false }
    func tableView(_ tableView: NSTableView, heightOfRow row: Int) -> CGFloat {
      heights[messages[row].id] ?? 120
    }
    func tableViewColumnDidResize(_ notification: Notification) {
      guard abs(measuredWidth - table.bounds.width) > 1 else { return }
      measuredWidth = table.bounds.width
      heights.removeAll()
      table.noteHeightOfRows(withIndexesChanged: IndexSet(integersIn: messages.indices))
    }
    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int)
      -> NSView?
    {
      let id = NSUserInterfaceItemIdentifier("message-cell")
      let cell =
        table.makeView(withIdentifier: id, owner: nil) as? MacMessageCell ?? MacMessageCell()
      cell.identifier = id
      let item = messages[row]
      cell.set(
        TimelineItemView(
          item: item, rpc: rpc, respond: respond,
          resize: { [weak self] change in
            change()
            DispatchQueue.main.async { self?.measure(item.id) }
          }, openChanges: openChanges))
      DispatchQueue.main.async { [weak self] in self?.measure(item.id) }
      return cell
    }
    /// Sizes a visible row to its content after it renders or changes.
    private func measure(_ id: String) {
      guard let index = messages.firstIndex(where: { $0.id == id }),
        let cell = table.view(atColumn: 0, row: index, makeIfNecessary: false) as? MacMessageCell
      else { return }
      let follow = atBottom
      let height = max(24, cell.measuredHeight(width: table.bounds.width))
      guard abs((heights[id] ?? 0) - height) > 1 else { return }
      heights[id] = height
      table.noteHeightOfRows(withIndexesChanged: IndexSet(integer: index))
      if follow { table.scrollRowToVisible(messages.count - 1) }
    }
    func update(
      _ incoming: [TimelineItem], sessionID: String, rpc: RPCClient?,
      respond: ((ChatMessage, String) async throws -> Void)?,
      openChanges: (() -> Void)? = nil
    ) {
      _ = view
      let actionChanged = (self.openChanges == nil) != (openChanges == nil)
      self.openChanges = openChanges
      let switched = self.sessionID != sessionID
      let follow = switched || atBottom
      let visible = table.rows(in: scroll.documentVisibleRect)
      let anchor = visible.location < messages.count ? messages[visible.location].id : nil
      let offset =
        visible.location < messages.count
        ? table.rect(ofRow: visible.location).minY - scroll.contentView.bounds.minY : 0
      let structureChanged = switched || messages.map(\.id) != incoming.map(\.id)
      let changed = IndexSet(
        incoming.indices.filter {
          actionChanged || self.rpc !== rpc || $0 >= messages.count || messages[$0] != incoming[$0]
        })
      self.sessionID = sessionID
      self.rpc = rpc
      self.respond = respond
      if switched { heights.removeAll() }
      for index in changed { heights.removeValue(forKey: incoming[index].id) }
      messages = incoming
      if structureChanged {
        table.reloadData()
      } else if !changed.isEmpty {
        table.reloadData(forRowIndexes: changed, columnIndexes: IndexSet(integer: 0))
        table.noteHeightOfRows(withIndexesChanged: changed)
      } else {
        return
      }
      view.layoutSubtreeIfNeeded()
      if follow {
        scrollToLatest(sessionID: sessionID, passes: 3)
      } else if let anchor, let row = messages.firstIndex(where: { $0.id == anchor }) {
        scroll.contentView.scroll(to: NSPoint(x: 0, y: table.rect(ofRow: row).minY - offset))
        scroll.reflectScrolledClipView(scroll.contentView)
      }
      updateLatestButton()
    }
    private var atBottom: Bool {
      table.bounds.height - scroll.documentVisibleRect.maxY < 100
    }
    private func updateLatestButton() { latest.isHidden = messages.isEmpty || atBottom }
    @objc private func showLatest() { scrollToLatest(sessionID: sessionID, passes: 3) }
    private func scrollToLatest(sessionID: String, passes: Int) {
      guard self.sessionID == sessionID, !messages.isEmpty else { return }
      table.scrollRowToVisible(messages.count - 1)
      updateLatestButton()
      if passes > 0 {
        DispatchQueue.main.async { [weak self] in
          self?.scrollToLatest(sessionID: sessionID, passes: passes - 1)
        }
      }
    }
  }

  @MainActor private final class MacMessageCell: NSTableCellView {
    private var hosting: NSHostingView<TimelineItemView>?
    func measuredHeight(width: CGFloat) -> CGFloat {
      frame.size.width = width
      layoutSubtreeIfNeeded()
      return hosting?.fittingSize.height ?? 160
    }
    func set(_ content: TimelineItemView) {
      if let hosting {
        hosting.rootView = content
        return
      }
      let hosting = NSHostingView(rootView: content)
      hosting.translatesAutoresizingMaskIntoConstraints = false
      addSubview(hosting)
      NSLayoutConstraint.activate([
        hosting.leadingAnchor.constraint(equalTo: leadingAnchor),
        hosting.trailingAnchor.constraint(equalTo: trailingAnchor),
        hosting.topAnchor.constraint(equalTo: topAnchor),
        hosting.bottomAnchor.constraint(equalTo: bottomAnchor),
      ])
      self.hosting = hosting
    }
  }

#endif
