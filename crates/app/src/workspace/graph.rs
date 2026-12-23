//! A folder's sessions, or a single one, drawn as a graph in place of the panes.

use app_state::graph::{self, Graph, Spot, Toward, activity, node_label};
use app_state::{indicator, indicator_word};
use ui::icons::ICON_GRAPH;
use ui::tokens::{MIN_HIT_HEIGHT, PANE_BORDER_WIDTH, PANE_RADIUS, RADIUS_MD};
use ui::tooltip::tooltip;

use super::panes::header_left;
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
/// How far the pointer may travel on a card and still count as a click, not a move.
const CLICK_SLOP: f32 = 4.0;
/// The status dot's size, and the gap between the dot, the name and the status word.
const DOT_SIZE: f32 = 6.0;
const NAME_GAP: f32 = 8.0;
/// Everything on a card's first line besides its name and word: border, padding, dot and gaps.
const CARD_CHROME: f32 = 2.0 + 2.0 * NODE_PADDING_X + DOT_SIZE + 2.0 * NAME_GAP;
/// The widest a card grows by itself to show a long name. Past it the name is cut.
const FITTED_WIDTH_MAX: f32 = 2.0 * NODE_WIDTH;
/// How narrow and how wide a card can be dragged.
const NODE_WIDTH_RANGE: (f32, f32) = (NODE_WIDTH, 3.0 * NODE_WIDTH);
/// The strip on a card's right edge that takes the pointer to resize it.
const RESIZE_STRIP: f32 = 8.0;

/// The graph drawn in place of the panes: whose sessions, what it shows, and its fade.
pub(super) struct GraphView {
  /// Whose sessions are shown and their graph; `None` when it was opened with no terminal open.
  shown: Option<(Scope, Graph)>,
  /// The node the keyboard acts on.
  selected: Option<String>,
  /// Still drawn while it fades out after closing.
  pub(super) open: bool,
  /// 0 shows the panes, 1 the graph.
  pub(super) fade: Tween,
  /// How wide cards are drawn unless the person resized them: wide enough for the longest name.
  card_width: f32,
  /// How far the person has dragged the canvas from its centered spot.
  pan: Point<Pixels>,
  drag: Option<GraphDrag>,
}

/// A press on the graph that the pointer is carrying.
enum GraphDrag {
  /// The canvas moves with the pointer, from where it last was.
  Pan { last: Point<Pixels> },
  /// A card follows the pointer once it leaves the click slop; released inside it, the press
  /// was a click that opens the session.
  Card {
    address: String,
    start: Point<Pixels>,
    origin: Point<Pixels>,
    moved: bool,
  },
  /// A card's right edge follows the pointer: where the pointer went down and the width then.
  Resize {
    address: String,
    start_x: Pixels,
    start_width: f32,
  },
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
    | Action::OpenSettings
    | Action::ReloadTheme
    | Action::Quit => GraphEffect::Unaffected,
  }
}

impl Workspace {
  /// Whether the graph is open, not just still fading out.
  pub(super) fn graph_open(&self) -> bool {
    self.graph.as_ref().is_some_and(|view| view.open)
  }

  /// Opens the graph of the active tab's folder, or of its session outside folders, or closes the open one. The caller runs `changed`.
  pub(super) fn toggle_graph(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    if self.graph_open() {
      self.close_graph();
    } else {
      let scope = match self.active_folder() {
        Some(folder) => Some(Scope::Folder(folder)),
        None => self.active_row().map(Scope::Row),
      };
      self.open_graph(scope, window, cx);
    }
  }

  /// Opens the graph of `scope`, or switches to it.
  pub(super) fn open_graph(
    &mut self,
    scope: Option<Scope>,
    window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    let now = Instant::now();
    let fade = match &self.graph {
      Some(view) if view.open => view.fade,
      Some(view) => view.fade.retarget(1.0, now, motion::duration()),
      None => Tween::new(0.0, 1.0, now, motion::duration()),
    };
    let items = self.sidebar_items();
    let shown = scope.and_then(|scope| {
      let graph = graph::graph(&items, &scope, &self.terminals)?;
      Some((scope, graph))
    });
    let selected = shown
      .as_ref()
      .and_then(|(_, graph)| graph.pick(self.layout.focused()));
    let card_width = shown.as_ref().map_or(NODE_WIDTH, |(_, graph)| {
      self.fitted_card_width(graph, &items, window)
    });
    self.graph = Some(GraphView {
      shown,
      selected,
      card_width,
      open: true,
      fade,
      pan: Point::default(),
      drag: None,
    });
    window.focus(&self.focus_handle, cx);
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

  /// Recomputes the open graph. A folder or a session that is gone closes it.
  pub(super) fn refresh_graph(&mut self, window: &Window) {
    let Some(scope) = self
      .graph
      .as_ref()
      .filter(|view| view.open)
      .and_then(|view| view.shown.as_ref())
      .map(|(scope, _)| scope.clone())
    else {
      return;
    };
    let items = self.sidebar_items();
    let Some(fresh) = graph::graph(&items, &scope, &self.terminals) else {
      self.close_graph();
      return;
    };
    let card_width = self.fitted_card_width(&fresh, &items, window);
    let Some(view) = self.graph.as_mut() else {
      return;
    };
    let Some((_, graph)) = &mut view.shown else {
      return;
    };
    view.card_width = card_width;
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
    let is_open = self.layout.shown().contains(&address);
    if is_open || self.terminals.owner(address).is_none() {
      self.layout.show(address);
    } else {
      // Never in place of a pane: the subagent goes away when it ends or is left.
      self.layout.new_tab(address);
    }
    self.close_graph();
    self.changed(window, cx);
  }

  /// The graph's own keys: Esc closes it, the arrows move the selection and Enter opens the
  /// selected session. Says whether `key` was one of them.
  // ponytail: the selected node isn't panned into view; set `pan` from its origin if folders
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
    let (Some((_, graph)), Some(from)) = (&view.shown, view.selected.as_deref()) else {
      return true;
    };
    if let Some(next) = graph.step(from, toward) {
      view.selected = Some(next.to_string());
      cx.notify();
    }
    true
  }

  /// A press on a card selects it and starts what may be a click or a move.
  fn press_card(&mut self, address: &str, at: Point<Pixels>, origin: Point<Pixels>) {
    let Some(view) = self.graph.as_mut() else {
      return;
    };
    view.selected = Some(address.to_string());
    view.drag = Some(GraphDrag::Card {
      address: address.to_string(),
      start: at,
      origin,
      moved: false,
    });
  }

  /// How wide `address`'s card is drawn: as the person left it, or as wide as the graph's
  /// longest name needs.
  fn card_width(&self, address: &str) -> f32 {
    let fitted = self
      .graph
      .as_ref()
      .map_or(NODE_WIDTH, |view| view.card_width);
    self.graph_widths.get(address).copied().unwrap_or(fitted)
  }

  /// The card width that shows every name in `graph` in full, beside the longest status word
  /// so a status change never resizes the cards. Between the default and `FITTED_WIDTH_MAX`.
  fn fitted_card_width(&self, graph: &Graph, items: &[SidebarItem], window: &Window) -> f32 {
    // The cards don't set a font, so they draw in the window's.
    let style = window.text_style();
    let font_size = style.font_size.to_pixels(window.rem_size());
    let text_width = |text: &str| {
      let run = style.to_run(text.len());
      let line = window
        .text_system()
        .shape_line(text.to_string().into(), font_size, &[run], None);
      f32::from(line.width)
    };
    let indicators = [
      Indicator::Working,
      Indicator::NeedsYou,
      Indicator::Done,
      Indicator::Finished,
    ];
    let word = indicators
      .into_iter()
      .filter_map(indicator_word)
      .map(text_width)
      .fold(0.0, f32::max);
    let name = graph
      .nodes()
      .map(|address| text_width(&node_label(&self.layout, &self.terminals, items, address)))
      .fold(0.0, f32::max);
    (name + word + CARD_CHROME).clamp(NODE_WIDTH, FITTED_WIDTH_MAX)
  }

  /// A press on a card's right edge starts resizing it; a double click gives back its width.
  fn press_card_edge(&mut self, address: &str, event: &MouseDownEvent) {
    if event.click_count == 2 {
      self.graph_widths.remove(address);
      return;
    }
    let start_width = self.card_width(address);
    let Some(view) = self.graph.as_mut() else {
      return;
    };
    view.drag = Some(GraphDrag::Resize {
      address: address.to_string(),
      start_x: event.position.x,
      start_width,
    });
  }

  fn graph_drag_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
    let Some(view) = self.graph.as_mut() else {
      return;
    };
    if event.pressed_button != Some(MouseButton::Left) {
      // Released outside the graph, where its mouse up never came.
      view.drag = None;
      return;
    }
    match &mut view.drag {
      None => return,
      Some(GraphDrag::Pan { last }) => {
        view.pan += event.position - *last;
        *last = event.position;
      }
      Some(GraphDrag::Card {
        address,
        start,
        origin,
        moved,
      }) => {
        let travel = event.position - *start;
        if !*moved && f32::from(travel.x.abs().max(travel.y.abs())) < CLICK_SLOP {
          return;
        }
        *moved = true;
        self.graph_moved.insert(address.clone(), *origin + travel);
      }
      Some(GraphDrag::Resize {
        address,
        start_x,
        start_width,
      }) => {
        let raw = *start_width + f32::from(event.position.x - *start_x);
        let width = raw.clamp(NODE_WIDTH_RANGE.0, NODE_WIDTH_RANGE.1);
        self.graph_widths.insert(address.clone(), width);
      }
    }
    cx.notify();
  }

  fn graph_drag_end(&mut self, _: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
    let Some(drag) = self.graph.as_mut().and_then(|view| view.drag.take()) else {
      return;
    };
    if let GraphDrag::Card {
      address,
      moved: false,
      ..
    } = drag
    {
      self.open_from_graph(&address, window, cx);
    }
    cx.notify();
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
    let title = match view.shown.as_ref().map(|(scope, _)| scope) {
      Some(Scope::Folder(id)) => self.layout.folder(*id).map(|folder| folder.name.clone()),
      Some(Scope::Row(row)) => {
        find_row(items, row).map(|entry| entry_label(&self.layout, &self.terminals, entry))
      }
      None => None,
    };
    let title = title.unwrap_or_else(|| "Graph".to_string());
    let close = icon_button("close-graph", colors)
      .child(icon(ICON_CLOSE, colors.text_muted, IconSize::Small))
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
      .text_size(px(TEXT_SM))
      .when(open, |header| {
        header.on_mouse_down(MouseButton::Left, on_titlebar_mouse_down)
      })
      .child(div().flex_1().min_w_0().truncate().child(title))
      .child(close);
    let body = match &view.shown {
      None => graph_message("Open a terminal to see its graph.", colors),
      Some((_, graph)) if graph.nodes().next().is_none() => {
        graph_message("This folder has no sessions yet.", colors)
      }
      Some((_, graph)) => div()
        .flex_1()
        .min_h_0()
        .flex()
        .overflow_hidden()
        .cursor_grab()
        .on_mouse_down(
          MouseButton::Left,
          cx.listener(|workspace, event: &MouseDownEvent, _, _| {
            if let Some(view) = workspace.graph.as_mut() {
              view.drag = Some(GraphDrag::Pan {
                last: event.position,
              });
            }
          }),
        )
        .on_scroll(cx.listener(|workspace, event: &ScrollEvent, window, cx| {
          if let Some(view) = workspace.graph.as_mut() {
            view.pan += event.delta.pixel_delta(window.line_height());
            cx.notify();
          }
        }))
        .child(
          // At least the area's size, so a graph that fits is centered, and one that doesn't
          // starts from its edge instead of being cut on both sides.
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
      // Fading out, it lets clicks through to the panes coming back. It blocks the mouse from
      // the window's own drag handlers, so it carries the graph's drags itself.
      .when(open, |overlay| {
        overlay
          .occlude()
          .on_mouse_move(cx.listener(Self::graph_drag_move))
          .on_mouse_up(MouseButton::Left, cx.listener(Self::graph_drag_end))
      })
      .child(header)
      .child(body);
    Some(overlay.into_any_element())
  }

  /// The button of a sidebar line that shows or hides its graph.
  pub(super) fn graph_button(&self, scope: Scope, cx: &mut Context<Self>) -> AnyElement {
    let colors = Colors::active(cx);
    let shown = self.graph.as_ref().is_some_and(|view| {
      view.open
        && view
          .shown
          .as_ref()
          .is_some_and(|(shown, _)| *shown == scope)
    });
    let label = if shown { "Hide graph" } else { "Show graph" };
    let id = match &scope {
      Scope::Folder(folder) => format!("graph-{folder}"),
      Scope::Row(row) => format!("graph-row-{row}"),
    };
    // As wide as the close slot beside it, and taller than drawn so it is easy to hit.
    let drawn = div()
      .size(px(CLOSE_SLOT))
      .flex()
      .items_center()
      .justify_center()
      .rounded(px(RADIUS_SM))
      .when(shown, |drawn| drawn.bg(colors.surface_active))
      .group_hover("graph-button", |drawn| {
        drawn.bg(colors.surface_hover_strong)
      })
      .child(small_icon(ICON_GRAPH, colors.text_muted, IconSize::Small));
    div()
      .id(SharedString::from(id))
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
          workspace.open_graph(Some(scope.clone()), window, cx);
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
    let fitted = self
      .graph
      .as_ref()
      .map_or(NODE_WIDTH, |view| view.card_width);
    let origin_of = |address: &str| {
      let placed = self.graph_moved.get(address).copied();
      placed.or_else(|| Some(node_origin(graph, graph.spot(address)?, fitted)))
    };
    let ends: Vec<(Point<Pixels>, Point<Pixels>)> = graph
      .lines
      .iter()
      .filter_map(|line| {
        let from = origin_of(&line.from)?;
        let to = origin_of(&line.to)?;
        Some((
          point(
            from.x + px(self.card_width(&line.from) / 2.0),
            from.y + px(NODE_HEIGHT),
          ),
          point(to.x + px(self.card_width(&line.to) / 2.0), to.y),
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
    let view = self.graph.as_ref();
    let selected = view.and_then(|view| view.selected.as_deref());
    let pan = view.map_or_else(Point::default, |view| view.pan);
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
      let edge_owner = owned.clone();
      // Over the card's border, so the card's own padding and text don't move. Its line shows on
      // hover, as the sidebar's edge does.
      let resize = div()
        .id(SharedString::from(format!("graph-node-edge-{address}")))
        .group("graph-node-edge")
        .absolute()
        .top_0()
        .right(px(-RESIZE_STRIP / 2.0))
        .h_full()
        .w(px(RESIZE_STRIP))
        .flex()
        .justify_center()
        .cursor_col_resize()
        .on_mouse_down(
          MouseButton::Left,
          cx.listener(move |workspace, event: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
            workspace.press_card_edge(&edge_owner, event);
            cx.notify();
          }),
        )
        .child(
          div()
            .w(px(2.0))
            .h_full()
            .group_hover("graph-node-edge", |line| line.bg(colors.border_focused)),
        );
      let first_line = div()
        .flex()
        .items_center()
        .gap(px(NAME_GAP))
        .child(
          div()
            .size(px(DOT_SIZE))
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
        .w(px(self.card_width(address)))
        .h(px(NODE_HEIGHT))
        .flex()
        .flex_col()
        .justify_center()
        .rounded(px(RADIUS_MD))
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
        .map(|card| {
          if is_live {
            card
              .cursor_pointer()
              .active(|card| card.bg(colors.surface_active))
          } else {
            card.cursor_grab()
          }
        })
        // Every card moves; a live one also opens on a press that doesn't move it.
        .on_mouse_down(
          MouseButton::Left,
          cx.listener(move |workspace, event: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
            workspace.press_card(&owned, event.position, at);
            cx.notify();
          }),
        )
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
        })
        .child(resize);
      Some(card)
    });
    let size = graph_size(graph, fitted);
    div()
      .relative()
      .left(pan.x)
      .top(pan.y)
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

/// The graph's full size, with cards `width` wide: the widest row, every row, the gaps and the
/// padding.
fn graph_size(graph: &Graph, width: f32) -> gpui::Size<Pixels> {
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
    px(span(widest, width, COLUMN_GAP) + 2.0 * GRAPH_PADDING),
    px(span(drawn_rows(graph), NODE_HEIGHT, ROW_GAP) + gap_above_unconnected + 2.0 * GRAPH_PADDING),
  )
}

/// Where a node's top left corner sits, with cards `width` wide. Each row is centered in the
/// graph's width; the unconnected row drops by its gap when there are rows above it.
fn node_origin(graph: &Graph, spot: Spot, width: f32) -> Point<Pixels> {
  let middle = f32::from(graph_size(graph, width).width) / 2.0;
  let x = middle + spot.offset * (width + COLUMN_GAP) - width / 2.0;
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
    let size = graph_size(&graph, NODE_WIDTH);
    let origin = |address: &str| {
      let spot = graph.spot(address).expect("every name is a node");
      node_origin(&graph, spot, NODE_WIDTH)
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
