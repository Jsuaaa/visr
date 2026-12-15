//! A folder's sessions drawn as a graph in place of the panes.

use app_state::graph::{Graph, Spot, Toward, activity, folder_graph, node_label};
use app_state::{indicator, indicator_word};
use ui::icons::ICON_GRAPH;
use ui::tokens::MIN_HIT_HEIGHT;
use ui::tooltip::tooltip;

use super::panes::{PANE_BUTTON, PANE_TITLE_SIZE, header_left};
use super::sidebar::{CLOSE_SLOT, indicator_color};
use super::*;

const NODE_WIDTH: f32 = 184.0;
const NODE_HEIGHT: f32 = 52.0;
const COLUMN_GAP: f32 = 24.0;
const ROW_GAP: f32 = 48.0;
/// The extra room above the unconnected row, so the team above reads on its own.
const UNCONNECTED_GAP: f32 = 32.0;
const GRAPH_PADDING: f32 = 24.0;
/// A card's side padding inside its 1 px border.
const NODE_PADDING_X: f32 = 12.0;
/// The selected card's side padding, 1 px less to make room for its 2 px border.
const SELECTED_PADDING_X: f32 = NODE_PADDING_X - 1.0;

/// The graph drawn in place of the panes: which folder, what it shows, and its fade.
pub(super) struct GraphView {
  /// The folder shown and its graph; `None` when it was opened with no folder to show.
  folder: Option<(FolderId, Graph)>,
  /// The node the keyboard acts on.
  selected: Option<String>,
  /// Still drawn while it fades out after closing.
  pub(super) open: bool,
  /// 0 shows the panes, 1 the graph.
  pub(super) fade: Tween,
  scroll: ScrollHandle,
}

/// What a shortcut does while the graph covers the panes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GraphEffect {
  /// It would act on a pane the person can't see, so it only closes the graph.
  CloseGraphOnly,
  /// Its result shows in the panes, so the graph closes and it runs.
  CloseGraphFirst,
  /// It has nothing to act on.
  Ignored,
  /// It doesn't touch the panes, so it runs as usual.
  Unaffected,
}

/// How `action` behaves while the graph covers the panes.
pub(super) fn graph_effect(action: Action) -> GraphEffect {
  match action {
    Action::ClosePane | Action::CloseTab => GraphEffect::CloseGraphOnly,
    Action::NewTab
    | Action::SplitRight
    | Action::SplitDown
    | Action::ZoomPane
    | Action::FocusNext
    | Action::FocusPrev
    | Action::SelectTab(_)
    | Action::MoveTabUp
    | Action::MoveTabDown => GraphEffect::CloseGraphFirst,
    Action::Copy | Action::Paste => GraphEffect::Ignored,
    Action::MoveToNewFolder
    | Action::NewFolder
    | Action::ToggleFolder
    | Action::RemoveFromFolder
    | Action::ToggleSidebar
    | Action::ToggleGraph
    | Action::ReloadTheme
    | Action::Quit => GraphEffect::Unaffected,
  }
}

impl Workspace {
  /// Whether the graph is open, not just still fading out.
  pub(super) fn graph_open(&self) -> bool {
    self.graph.as_ref().is_some_and(|view| view.open)
  }

  /// Opens the active tab's folder's graph, or closes the open one. The caller runs `changed`.
  pub(super) fn toggle_graph(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    if self.graph_open() {
      self.close_graph();
    } else {
      self.open_graph(self.active_folder(), window, cx);
    }
  }

  /// Opens `folder`'s graph, or switches to it.
  pub(super) fn open_graph(
    &mut self,
    folder: Option<FolderId>,
    window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    let now = Instant::now();
    let fade = match &self.graph {
      Some(view) if view.open => view.fade,
      Some(view) => view.fade.retarget(1.0, now, motion::duration()),
      None => Tween::new(0.0, 1.0, now, motion::duration()),
    };
    let items = sidebar_items(&self.layout, &self.terminals);
    let folder = folder.and_then(|id| Some((id, folder_graph(&items, id, &self.terminals)?)));
    let selected = folder
      .as_ref()
      .and_then(|(_, graph)| graph.pick(self.layout.focused()));
    self.graph = Some(GraphView {
      folder,
      selected,
      open: true,
      fade,
      scroll: ScrollHandle::new(),
    });
    window.focus(&self.focus_handle);
    cx.notify();
  }

  /// Starts the fade out. The caller runs `changed`, which puts focus back on the pane.
  pub(super) fn close_graph(&mut self) {
    let Some(view) = self.graph.as_mut().filter(|view| view.open) else {
      return;
    };
    view.open = false;
    view.fade = view.fade.retarget(0.0, Instant::now(), motion::duration());
  }

  /// Recomputes the open graph. A folder that is gone closes it.
  pub(super) fn refresh_graph(&mut self) {
    let Some(view) = self.graph.as_mut().filter(|view| view.open) else {
      return;
    };
    let Some((id, graph)) = &mut view.folder else {
      return;
    };
    let items = sidebar_items(&self.layout, &self.terminals);
    let Some(fresh) = folder_graph(&items, *id, &self.terminals) else {
      self.close_graph();
      return;
    };
    let wanted = view
      .selected
      .as_deref()
      .into_iter()
      .chain(self.layout.focused());
    view.selected = fresh.pick(wanted);
    *graph = fresh;
  }

  /// Shows `address` in its pane and closes the graph. Does nothing while the graph fades out,
  /// or for an ended session, which would take the focused pane's place and then leave the tab.
  pub(super) fn open_from_graph(
    &mut self,
    address: &str,
    window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    let live = self
      .terminals
      .get(address)
      .is_some_and(|terminal| terminal.state == TerminalState::Live);
    if !self.graph_open() || !live {
      return;
    }
    self.layout.show(address);
    self.close_graph();
    self.changed(window, cx);
  }

  /// The graph's own keys: Esc closes it, the arrows move the selection and Enter opens the
  /// selected session. Says whether `key` was one of them.
  // ponytail: the selected node isn't scrolled into view; `ScrollHandle` can do it if folders
  // outgrow the area.
  pub(super) fn graph_key(
    &mut self,
    key: &str,
    window: &mut Window,
    cx: &mut Context<Self>,
  ) -> bool {
    let toward = match key {
      "escape" => {
        self.close_graph();
        self.changed(window, cx);
        return true;
      }
      "enter" => {
        let selected = self.graph.as_ref().and_then(|view| view.selected.clone());
        if let Some(selected) = selected {
          self.open_from_graph(&selected, window, cx);
        }
        return true;
      }
      "up" => Toward::Up,
      "down" => Toward::Down,
      "left" => Toward::Left,
      "right" => Toward::Right,
      _ => return false,
    };
    let Some(view) = self.graph.as_mut() else {
      return true;
    };
    let (Some((_, graph)), Some(from)) = (&view.folder, view.selected.as_deref()) else {
      return true;
    };
    if let Some(next) = graph.step(from, toward) {
      view.selected = Some(next.to_string());
      cx.notify();
    }
    true
  }

  pub(super) fn render_graph(
    &self,
    items: &[SidebarItem],
    now: Instant,
    cx: &mut Context<Self>,
  ) -> Option<AnyElement> {
    let view = self.graph.as_ref()?;
    let colors = Colors::active(cx);
    let open = view.open;
    let title = view
      .folder
      .as_ref()
      .and_then(|(id, _)| self.layout.folder(*id))
      .map_or_else(|| "Graph".to_string(), |folder| folder.name.clone());
    let close = div()
      .id("close-graph")
      .size(px(PANE_BUTTON))
      .flex()
      .items_center()
      .justify_center()
      .rounded_md()
      .hover(|button| button.bg(colors.surface_hover))
      .child(close_icon(colors.text_muted))
      .when(open, |button| {
        button
          .tooltip(tooltip("Close graph", self.shortcut(Action::ToggleGraph)))
          .on_click(cx.listener(|workspace, _, window, cx| {
            cx.stop_propagation();
            workspace.close_graph();
            workspace.changed(window, cx);
          }))
      });
    // With the sidebar hidden, the header sits under the traffic lights and the sidebar toggle,
    // as the top left pane's does.
    let hidden = 1.0 - self.sidebar.value(now);
    let header = div()
      .h(px(PANE_HEADER_HEIGHT))
      .flex_none()
      .flex()
      .items_center()
      .gap_2()
      .pl(px(header_left(true, hidden)))
      .pr_1()
      .text_size(px(PANE_TITLE_SIZE))
      .when(open, |header| {
        header.on_mouse_down(MouseButton::Left, on_titlebar_mouse_down)
      })
      .child(div().flex_1().min_w_0().truncate().child(title))
      .child(close);
    let body = match &view.folder {
      None => graph_message("Open a session in a folder to see its graph.", colors),
      Some((_, graph)) if graph.nodes().next().is_none() => {
        graph_message("This folder has no sessions yet.", colors)
      }
      Some((_, graph)) => div()
        .id("graph-scroll")
        .flex_1()
        .min_h_0()
        .flex()
        .overflow_scroll()
        .track_scroll(&view.scroll)
        .child(
          // At least the area's size, so a graph that fits is centered, and one that doesn't
          // scrolls from its edge instead of being cut on both sides.
          div()
            .flex_none()
            .min_w_full()
            .min_h_full()
            .flex()
            .items_center()
            .justify_center()
            .child(self.graph_canvas(graph, items, cx)),
        )
        .into_any_element(),
    };
    let overlay = div()
      .absolute()
      .top_0()
      .left_0()
      .size_full()
      .flex()
      .flex_col()
      .rounded(px(PANE_RADIUS))
      .border(px(PANE_BORDER_WIDTH))
      .border_color(colors.border)
      .bg(colors.surface)
      .text_color(colors.text)
      .opacity(view.fade.value(now))
      // Fading out, it lets clicks through to the panes coming back.
      .when(open, |overlay| overlay.occlude())
      .child(header)
      .child(body);
    Some(overlay.into_any_element())
  }

  /// The folder row's button that shows or hides this folder's graph.
  pub(super) fn graph_button(&self, folder: FolderId, cx: &mut Context<Self>) -> AnyElement {
    let colors = Colors::active(cx);
    let shown = self
      .graph
      .as_ref()
      .is_some_and(|view| view.open && view.folder.as_ref().is_some_and(|(id, _)| *id == folder));
    let label = if shown { "Hide graph" } else { "Show graph" };
    // As wide as the close slot beside it, and taller than drawn so it is easy to hit.
    let drawn = div()
      .size(px(CLOSE_SLOT))
      .flex()
      .items_center()
      .justify_center()
      .rounded_md()
      .text_color(colors.text_muted)
      .when(shown, |drawn| drawn.bg(colors.surface_active))
      .group_hover("graph-button", |drawn| {
        drawn.bg(colors.surface_hover_strong)
      })
      .child(glyph_icon(ICON_GRAPH));
    div()
      .id(SharedString::from(format!("graph-{folder}")))
      .group("graph-button")
      .h(px(MIN_HIT_HEIGHT))
      .flex_none()
      .flex()
      .items_center()
      .when(!shown, |button| {
        button
          .opacity(0.0)
          .group_hover("row", |button| button.opacity(1.0))
      })
      .tooltip(tooltip(label, self.shortcut(Action::ToggleGraph)))
      .on_click(cx.listener(move |workspace, _, window, cx| {
        cx.stop_propagation();
        if shown {
          workspace.close_graph();
          workspace.changed(window, cx);
        } else {
          workspace.open_graph(Some(folder), window, cx);
        }
      }))
      .child(drawn)
      .into_any_element()
  }

  /// The graph at its full size: the lines under the nodes.
  fn graph_canvas(
    &self,
    graph: &Graph,
    items: &[SidebarItem],
    cx: &mut Context<Self>,
  ) -> AnyElement {
    let colors = Colors::active(cx);
    let origin_of = |address: &str| graph.spot(address).map(|spot| node_origin(graph, spot));
    let ends: Vec<(Point<Pixels>, Point<Pixels>)> = graph
      .lines
      .iter()
      .filter_map(|line| {
        let from = origin_of(&line.from)?;
        let to = origin_of(&line.to)?;
        let middle = px(NODE_WIDTH / 2.0);
        Some((
          point(from.x + middle, from.y + px(NODE_HEIGHT)),
          point(to.x + middle, to.y),
        ))
      })
      .collect();
    let line_color = colors.text_muted;
    let lines = canvas(
      |_, _, _| {},
      move |bounds, _, window, _| {
        for (from, to) in ends {
          let (from, to) = (bounds.origin + from, bounds.origin + to);
          let bend = (from.y + to.y) / 2.0;
          let mut path = gpui::PathBuilder::stroke(px(1.0)).dash_array(&[px(2.0), px(3.0)]);
          path.move_to(from);
          path.cubic_bezier_to(to, point(from.x, bend), point(to.x, bend));
          if let Ok(path) = path.build() {
            window.paint_path(path, line_color);
          }
        }
      },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full();
    let selected = self
      .graph
      .as_ref()
      .and_then(|view| view.selected.as_deref());
    let nodes = graph.nodes().filter_map(|address| {
      let at = origin_of(address)?;
      let terminal = self.terminals.get(address);
      let state = terminal.map(indicator);
      let needs_you = state == Some(Indicator::NeedsYou);
      let is_selected = selected == Some(address);
      // Plain shells and finished sessions are quieter, as the sidebar dims finished rows.
      let quiet = terminal
        .is_none_or(|terminal| terminal.status.is_none() || state == Some(Indicator::Finished));
      let word = state.and_then(indicator_word).map(|word| {
        let color = if needs_you {
          colors.status_blocked
        } else {
          colors.text_muted
        };
        div().flex_none().text_color(color).child(word)
      });
      let doing = terminal.and_then(activity);
      let border = if needs_you {
        colors.status_blocked
      } else if is_selected {
        colors.border_focused
      } else {
        colors.border
      };
      let is_live = terminal.is_some_and(|terminal| terminal.state == TerminalState::Live);
      let owned = address.to_string();
      let first_line = div()
        .flex()
        .items_center()
        .gap_2()
        .child(
          div()
            .size(px(6.0))
            .flex_none()
            .rounded_full()
            .when_some(state, |slot, state| slot.bg(indicator_color(state, colors))),
        )
        .child(
          div()
            .flex_1()
            .min_w_0()
            .truncate()
            .when(quiet, |name| name.text_color(colors.text_muted))
            .child(node_label(&self.layout, &self.terminals, items, address)),
        )
        .children(word);
      let card = div()
        .id(SharedString::from(format!("graph-node-{address}")))
        .absolute()
        .left(at.x)
        .top(at.y)
        .w(px(NODE_WIDTH))
        .h(px(NODE_HEIGHT))
        .flex()
        .flex_col()
        .justify_center()
        .rounded_md()
        // The selection's thicker border is its cue even when a blocked card keeps its color.
        // The padding gives back the width it takes, so the text doesn't move.
        .map(|card| {
          if is_selected {
            card.border_2().px(px(SELECTED_PADDING_X))
          } else {
            card.border_1().px(px(NODE_PADDING_X))
          }
        })
        .border_color(border)
        .bg(if is_selected {
          colors.surface_active
        } else {
          colors.surface_raised
        })
        .when(is_live && !is_selected, |card| {
          card.hover(|card| card.bg(colors.surface_raised_hover))
        })
        .when(is_live, |card| {
          card
            .cursor_pointer()
            .active(|card| card.bg(colors.surface_active))
            .on_click(cx.listener(move |workspace, _, window, cx| {
              cx.stop_propagation();
              workspace.open_from_graph(&owned, window, cx);
            }))
        })
        .child(first_line)
        .children(doing.map(|doing| {
          div()
            .truncate()
            .text_color(colors.text_muted)
            .child(doing.to_string())
        }))
        // GPUI can't tell whether the line was cut, so the full text is always one hover away.
        .when_some(doing, |card, doing| {
          card.tooltip(tooltip(doing.to_string(), None))
        });
      Some(card)
    });
    let size = graph_size(graph);
    div()
      .relative()
      .flex_none()
      .w(size.width)
      .h(size.height)
      .child(lines)
      .children(nodes)
      .into_any_element()
  }
}

/// A line of text in the middle of the graph's body, for when there is no graph to draw.
fn graph_message(message: &'static str, colors: Colors) -> AnyElement {
  div()
    .flex_1()
    .flex()
    .items_center()
    .justify_center()
    .text_color(colors.text_muted)
    .child(message)
    .into_any_element()
}

/// The rows drawn: the graph's rows, then the unconnected one when it has nodes.
fn drawn_rows(graph: &Graph) -> usize {
  graph.rows.len() + usize::from(!graph.unconnected.is_empty())
}

/// How far `count` things of `size` reach with `gap` between them.
fn span(count: usize, size: f32, gap: f32) -> f32 {
  let count = count as f32;
  (count * size + (count - 1.0) * gap).max(0.0)
}

/// The graph's full size: the widest row, every row, the gaps and the padding.
fn graph_size(graph: &Graph) -> gpui::Size<Pixels> {
  let widest = graph
    .rows
    .iter()
    .chain([&graph.unconnected])
    .map(Vec::len)
    .max()
    .unwrap_or(0);
  let gap_above_unconnected = if !graph.rows.is_empty() && !graph.unconnected.is_empty() {
    UNCONNECTED_GAP
  } else {
    0.0
  };
  gpui::size(
    px(span(widest, NODE_WIDTH, COLUMN_GAP) + 2.0 * GRAPH_PADDING),
    px(span(drawn_rows(graph), NODE_HEIGHT, ROW_GAP) + gap_above_unconnected + 2.0 * GRAPH_PADDING),
  )
}

/// Where a node's top left corner sits. Each row is centered in the graph's width; the
/// unconnected row drops by its gap when there are rows above it.
fn node_origin(graph: &Graph, spot: Spot) -> Point<Pixels> {
  let middle = f32::from(graph_size(graph).width) / 2.0;
  let x = middle + spot.offset * (NODE_WIDTH + COLUMN_GAP) - NODE_WIDTH / 2.0;
  let gap = if graph.is_unconnected_row(spot.row) && spot.row > 0 {
    UNCONNECTED_GAP
  } else {
    0.0
  };
  let y = GRAPH_PADDING + spot.row as f32 * (NODE_HEIGHT + ROW_GAP) + gap;
  point(px(x), px(y))
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn close_actions_only_close_the_graph() {
    for action in [Action::ClosePane, Action::CloseTab] {
      assert_eq!(
        graph_effect(action),
        GraphEffect::CloseGraphOnly,
        "{action:?}"
      );
    }
  }

  #[test]
  fn pane_actions_close_the_graph_first() {
    let first = [
      Action::NewTab,
      Action::SplitRight,
      Action::SplitDown,
      Action::ZoomPane,
      Action::FocusNext,
      Action::FocusPrev,
      Action::SelectTab(0),
      Action::MoveTabUp,
      Action::MoveTabDown,
    ];
    for action in first {
      assert_eq!(
        graph_effect(action),
        GraphEffect::CloseGraphFirst,
        "{action:?}"
      );
    }
    for action in [Action::Copy, Action::Paste] {
      assert_eq!(graph_effect(action), GraphEffect::Ignored, "{action:?}");
    }
    let unaffected = [
      Action::ToggleSidebar,
      Action::NewFolder,
      Action::ReloadTheme,
      Action::ToggleGraph,
    ];
    for action in unaffected {
      assert_eq!(graph_effect(action), GraphEffect::Unaffected, "{action:?}");
    }
  }

  #[test]
  fn nodes_never_overlap_and_fit_the_graph() {
    let names = |names: &[&str]| {
      names
        .iter()
        .map(|name| name.to_string())
        .collect::<Vec<_>>()
    };
    let graph = Graph {
      rows: vec![names(&["a"]), names(&["b", "c", "d", "e", "f"])],
      unconnected: names(&["g", "h"]),
      lines: Vec::new(),
    };
    let size = graph_size(&graph);
    let origin = |address: &str| {
      let spot = graph.spot(address).expect("every name is a node");
      node_origin(&graph, spot)
    };
    let rows = [
      names(&["a"]),
      names(&["b", "c", "d", "e", "f"]),
      names(&["g", "h"]),
    ];
    for row in &rows {
      for (i, a) in row.iter().enumerate() {
        for b in &row[i + 1..] {
          let gap = (origin(a).x - origin(b).x).abs();
          assert!(gap >= px(NODE_WIDTH + COLUMN_GAP), "{a} and {b} overlap");
        }
      }
    }
    for node in graph.nodes() {
      let at = origin(node);
      assert!(at.x >= px(0.0) && at.y >= px(0.0), "{node} starts outside");
      assert!(
        at.x + px(NODE_WIDTH) <= size.width,
        "{node} is past the right edge"
      );
      assert!(
        at.y + px(NODE_HEIGHT) <= size.height,
        "{node} is past the bottom"
      );
    }
    let unconnected = origin("g").y;
    let last_row = origin("b").y;
    assert!(unconnected >= last_row + px(NODE_HEIGHT + ROW_GAP + UNCONNECTED_GAP));
  }
}
