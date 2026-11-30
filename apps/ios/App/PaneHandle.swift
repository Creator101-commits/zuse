import SwiftUI

#if os(iOS)
  /// The bar under every page on iPhone: dots for the chat's pages, and the place to drag up
  /// from to zoom out to the cards, the way the Home Screen's bar opens the app switcher. It
  /// sits above the system's own edge, so going Home still takes one swipe. A tap zooms out too.
  struct PaneHandle: View {
    let count: Int
    let index: Int
    /// The drag so far, in points upward.
    let dragged: (CGFloat) -> Void
    /// Whether a released drag should open the cards.
    let released: (Bool) -> Void
    let tapped: () -> Void

    /// Height of the strip pages leave free for it.
    static let height: CGFloat = 26

    var body: some View {
      HStack(spacing: 6) {
        ForEach(0..<max(count, 1), id: \.self) { page in
          Capsule()
            .fill(page == index ? AnyShapeStyle(.primary) : AnyShapeStyle(.tertiary))
            .frame(width: page == index ? 14 : 5, height: 5)
        }
      }
      .animation(.snappy(duration: 0.25), value: index)
      .frame(maxWidth: .infinity)
      .frame(height: Self.height)
      .contentShape(Rectangle())
      .gesture(
        DragGesture(minimumDistance: 4, coordinateSpace: .global)
          .onChanged { value in dragged(max(0, -value.translation.height)) }
          .onEnded { value in
            let distance = -value.translation.height
            let flung = -value.predictedEndTranslation.height
            // Past a third of the way, or flicked up after a real start.
            released(distance > 90 || (distance > 40 && flung > 220))
          }
      )
      .onTapGesture(perform: tapped)
      .accessibilityElement()
      .accessibilityLabel("Page \(index + 1) of \(count)")
      .accessibilityHint("Shows all panes")
      .accessibilityAddTraits(.isButton)
      .accessibilityAction { tapped() }
      // The same name as the header dots it stands in for on iPhone.
      .accessibilityIdentifier("pane-dots")
    }
  }
#endif
