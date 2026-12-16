# Agent graph view (PR 1) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development
> (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use
> checkbox (`- [ ]`) syntax for tracking.

**Goal:** Show a sidebar folder's sessions, and the subagents they started, as a graph in place of
the panes, and open any session from it.

**Architecture:**
- **Model (`app-state`):** a new `graph` module computes the graph as pure, tested functions, from
  the sidebar items and the core's terminals:
  - who is in it;
  - the lines from each session to the subagents it started;
  - which row and offset each node takes;
  - keyboard steps between nodes.
- **View (`app`):** it draws that graph in `workspace/graph.rs`, with state in `Workspace.graph`,
  in an overlay over the panes area that crossfades with the panes.
- **Shared pieces:** `ui` gains a tooltip component and an icon, `config` gains a `toggle_graph`
  action, and `hc-proto` gains `Terminal.parent`.

**Tech Stack:** Rust 2024 and GPUI 0.2.2 (`canvas`, `PathBuilder::stroke(..).dash_array(..)`,
`.tooltip(..)`, `ScrollHandle`), with herdr-core 0.1.21 as the core.

**Spec:** `docs/superpowers/specs/2026-12-14-agent-graph-design.md`. This plan covers PR 1 of its
Delivery section. PR 2 (connections) gets its own plan once this lands and the core facts in the
spec's "Verify" list are checked, because those answers shape it.

Not in this plan, because they only exist once sessions can be connected (PR 2):
- reviews and directs lines from labels;
- outside nodes;
- reviewer placement and cycle skipping in the layout;
- the "Drag from one session to another" hint;
- `connect_sessions`;
- Backspace.

The only lines here are started lines.

## Global Constraints

- **Formatting and lints:** `cargo fmt --all` (2-space indent, 100 columns), and
  `cargo clippy --workspace --all-targets -- -D warnings` clean on macOS and Windows. Never add
  `#[allow]`.
- **Error handling:** no `.unwrap()` (`Mutex::lock().unwrap()` aside), and no `unsafe`.
- **Dependencies:**
  - Only `app` and `ui` depend on `gpui`.
  - `app-state` stays pure: no I/O, no clock, no GPUI.
  - No new dependency.
- **Colors and motion:**
  - Every color comes from a role in `Colors::active(cx)`, and this adds no theme role.
  - Motion goes through `ui::motion` (`Tween`, `motion::duration()`). Request animation frames
    only while a tween runs.
- **Docs in code:** every new module opens with `//!`, and every type and non-obvious function has
  `///`.
- **UI text:** English, in sentence case. Labels end with no period; full sentences end with one.
- **Shortcut:** `toggle_graph` is `cmd-g` on macOS and `ctrl-shift-g` elsewhere. Shortcuts never
  reach the terminal program, and tooltips show the configured shortcut, from
  `Workspace::shortcut`.
- **Protocol:** declare only `Terminal.parent`. It was seen in `hc get --json` on core 0.1.21 as
  `"parent": null` and is documented as `string | null` by `hc schema`.
- **Commits:**
  - Conventional Commits, `type(scope): description`, with the header at most 72 characters and
    the crate as scope.
  - Each commit builds and passes the checks on its own.
  - Show the person the full message, and commit only when they agree. They may agree to all
    commits of this plan at once.
- **Branch and changelog:** work on `feat/graphs`. Never push or open a PR unless the person asks.
  `CHANGELOG.md` gets lines under `## [Unreleased]`, `### Added`.
- **Running the app:** agents don't run the app. The person runs the manual checks at the end.

## Review Focus

1. Keys pressed while the graph is open must never reach the hidden terminal. Expected: nothing is
   typed into any terminal. Pinned by Task 5, step 5 (the workspace itself holds focus, checked
   with `is_focused`, because `contains_focused` is also true while a hidden pane holds it), and
   by Task 6's manual check 2.
2. With the graph open, `close_pane` or `close_tab` must not kill a terminal the person can't see.
   Expected: only the graph closes. Pinned by Task 5's `close_actions_only_close_the_graph`.
3. The selected node's session ends or leaves the folder. Expected: selection moves to the active
   session, else the first node, with no panic. Pinned by Task 2's `selection_stays_or_falls_back`.
4. The folder is removed while its graph is open. Expected: the graph closes. Pinned by Task 2's
   `a_missing_folder_has_no_graph`, Task 5's `refresh_graph`, and Task 6's manual check 6.
5. A status change arrives. Expected: no node moves. Pinned by Task 2's
   `status_changes_do_not_move_nodes`.

---

### Task 1: Read which terminal started each terminal

**Files:**
- Modify: `crates/hc-proto/src/types.rs` (struct `Terminal`, plus a new `#[cfg(test)] mod tests`
  at the end)
- Modify: `crates/app-state/src/layout/testing.rs` (fn `core`, the `Terminal` literal)

**Interfaces:**
- Produces: `hc_proto::types::Terminal::parent: Option<String>`.

- [ ] **Step 1: Write the failing tests** in a new `mod tests` at the end of `types.rs`.

```rust
#[cfg(test)]
mod tests {
  use super::*;

  /// A terminal as `hc get --json` prints it on core 0.1.21, with the fields we declare.
  fn terminal_json(parent: Option<&str>) -> Value {
    let mut json = serde_json::json!({
      "address": "t4", "name": null, "argv": ["claude"], "cwd": "/repo", "state": "live",
      "labels": {}, "cols": 80, "rows": 24, "title": "", "status": null, "foreground": null,
      "template": null, "exit_code": null, "reason": null
    });
    if let Some(parent) = parent {
      json["parent"] = parent.into();
    }
    json
  }

  #[test]
  fn a_terminal_names_the_terminal_that_started_it() {
    let terminal: Terminal =
      serde_json::from_value(terminal_json(Some("t1"))).expect("a terminal the core sends");
    assert_eq!(terminal.parent.as_deref(), Some("t1"));
  }

  #[test]
  fn a_terminal_without_a_parent_has_none() {
    let terminal: Terminal =
      serde_json::from_value(terminal_json(None)).expect("a terminal the core sends");
    assert_eq!(terminal.parent, None);
  }
}
```

- [ ] **Step 2: Run them to see them fail.** Run `cargo test -p hc-proto`. Expected: a compile
  error, no field `parent` on `Terminal`.

- [ ] **Step 3: Add the field.** Add
  `pub parent: Option<String>` to `Terminal`, after `reason`, with the doc
  `/// The terminal that started it (`t3`), set once at start; `None` for those Visr starts.`
  Missing `Option` fields read as `None`, as `name` does. Then add `parent: None` to the literal
  in `layout::testing::core`.

- [ ] **Step 4: Run the tests and checks.** Run
  `cargo test -p hc-proto -p app-state && cargo clippy --workspace --all-targets -- -D warnings`.
  Expected: all pass and no warnings.

- [ ] **Step 5: Commit**, after the person agrees.

```bash
git add crates/hc-proto/src/types.rs crates/app-state/src/layout/testing.rs
git commit -m "feat(hc-proto): read which terminal started each terminal"
```

---

### Task 2: Lay out a folder's sessions as a graph

**Files:**
- Create: `crates/app-state/src/graph.rs`, which ends with `#[cfg(test)] mod tests;`
- Create: `crates/app-state/src/graph/tests.rs`
- Modify: `crates/app-state/src/lib.rs` (add `pub mod graph;` after `pub mod layout;`)

**Interfaces:**
- Consumes: `Terminal::parent` (Task 1), `sidebar::{SidebarItem, folder_of}`,
  `layout::FolderId`, `Terminals`, `Entry::terminals`.
- Produces, in `app_state::graph`:

```rust
/// A line from a session to a subagent it started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line { pub from: String, pub to: String }

/// A folder's sessions laid out: rows of sessions with lines, top down, then the rest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Graph {
  /// Sessions with at least one line. A session sits one row below the one that started it.
  pub rows: Vec<Vec<String>>,
  /// Sessions with no line, drawn last, after a gap.
  pub unconnected: Vec<String>,
  pub lines: Vec<Line>,
}

/// Where a node sits: its row from the top (the unconnected row is `rows.len()`), and its
/// offset from the middle of that row, in node widths.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot { pub row: usize, pub offset: f32 }

/// A keyboard step between nodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toward { Up, Down, Left, Right }

/// `None` when `folder` isn't in `items`.
pub fn folder_graph(items: &[SidebarItem], folder: FolderId, terminals: &Terminals)
  -> Option<Graph>;

impl Graph {
  /// Every node in reading order: rows top down and left to right, then the unconnected row.
  pub fn nodes(&self) -> impl Iterator<Item = &str> + '_;
  pub fn spot(&self, address: &str) -> Option<Spot>;
  /// Whether `row` is the unconnected row, so it is drawn after its gap.
  pub fn is_unconnected_row(&self, row: usize) -> bool;
  pub fn step(&self, from: &str, toward: Toward) -> Option<&str>;
  /// The node to select: the first of `wanted` that is a node, else the first node. Callers
  /// pass the current selection, then the active session.
  pub fn pick<'a>(&self, wanted: impl IntoIterator<Item = &'a str>) -> Option<String>;
}
```

`folder_graph` is decided by the following rules, which the signature does not determine:

1. **Members:** the terminals of the folder's rows, in order (`SidebarFolder::rows`, then
   `Entry::terminals`).
2. **Order:**
   - Walk depth-first: each member, then its live children (terminals whose `parent` is it),
     sorted by address, recursively.
   - A terminal appears once, at its first place.
   - A child that `folder_of(items, child)` puts in a different folder is skipped, together with
     its descendants.
3. **Lines:** one from each node's parent to the node, when the parent is a node and both are
   `TerminalState::Live`.
4. **Rows:** a node with a line goes in row `n`, where `n` is the number of line steps up to a
   node with no line from above. Nodes keep their order inside each row. Nodes with no line go to
   `unconnected`, in order.

`spot` gives offset `column - (len - 1) / 2` within the node's row.

`step` follows these rules:
- **Up and Down:** go to the nearest row in that direction that has nodes. In it, take the
  smallest `|offset - from.offset|`, and on a tie the smaller offset.
- **Left and Right:** take the nearest node in the same row with a smaller or larger offset.

**Test fixtures.** Use `crate::layout::testing::{core, folder, id, layout_with, top}` and
`crate::sidebar::sidebar_items`. Graph tests sit inside the crate, so they can set
`terminals.terminals[i].parent` and `.state` directly. Add a test helper:
`fn started(terminals: &mut Terminals, child: &str, parent: &str)`.

The base fixture:
- Terminals: `core(&["t1", "t2", "t3", "t4", "t5"])`.
- Layout: `layout_with(&[], vec![folder(1, false, &["t1", "t2"]), top("t3")])`.
- `t4` and `t5` are unlisted, so the sidebar puts them last, at the top level.

- [ ] **Step 1: Write the failing tests** in `graph/tests.rs`. Each assertion uses exactly these
  values:
  - `the_graph_holds_the_folders_sessions_in_sidebar_order`: `rows` is empty,
    `unconnected == ["t1", "t2"]`, and `lines` is empty.
  - `a_missing_folder_has_no_graph`: `folder_graph(&items, id(9), &terminals)` is `None`.
  - `subagents_hang_under_the_session_that_started_them`: with `t4` started by `t1`, `rows` is
    `[["t1"], ["t4"]]`, `unconnected` is `["t2"]`, and `lines` is
    `[Line { from: "t1", to: "t4" }]`.
  - `deeper_subagents_go_a_row_further_down`: add `t5` started by `t4`. `rows` is
    `[["t1"], ["t4"], ["t5"]]`.
  - `children_of_one_session_sit_side_by_side_by_address`: `t5` and `t4` are both started by
    `t1`. `rows` is `[["t1"], ["t4", "t5"]]`.
  - `a_subagent_filed_in_another_folder_stays_out`: `t4` is started by `t1`, and the order is
    `[folder(1, false, &["t1", "t2"]), folder(2, false, &["t4"])]`. `t4` is not in
    `graph.nodes()`.
  - `a_finished_session_stays_without_lines`: `t1` is `Finished` and `t4` (live) is started by
    `t1`. `lines` is empty and `unconnected` is `["t1", "t4", "t2"]`.
  - `spots_center_each_row`: `t4` and `t5` are started by `t1`.
    - `spot("t1")` is `Spot { row: 0, offset: 0.0 }`, `spot("t4")` is `{ row: 1, offset: -0.5 }`,
      `spot("t5")` is `{ row: 1, offset: 0.5 }`, and `spot("t2")` is `{ row: 2, offset: 0.0 }`.
    - `is_unconnected_row(2)` is true and `is_unconnected_row(1)` is false.
  - `steps_move_to_the_nearest_node`: same graph.
    - `step("t1", Down)` is `"t4"` (the tie goes left), `step("t4", Right)` is `"t5"`, and
      `step("t5", Up)` is `"t1"`.
    - `step("t4", Down)` is `"t2"`.
    - `step("t5", Right)`, `step("t1", Up)` and `step("t1", Left)` are `None`.
  - `status_changes_do_not_move_nodes`: compute a graph, set `t1`'s status to `Working` and
    `t2`'s to `Blocked`, then compute again. Both graphs are equal.
  - `selection_stays_or_falls_back`: `t4` is started by `t1`, and `folder(2, false, &[])` is
    added to the order.
    - `pick(["t4"])` is `Some("t4")`.
    - `pick(["t9", "t2"])` is `Some("t2")`.
    - `pick(["t9", "t3"])` is `Some("t1")`, the first node.
    - On folder 2's graph, `pick(["t1"])` is `None`.

- [ ] **Step 2: Run them to see them fail.** Run `cargo test -p app-state graph::`. Expected: a
  compile error, unresolved module `graph`.

- [ ] **Step 3: Implement `graph.rs`** to the interface and rules above. The module doc:
  `//! A folder's sessions as a graph: who is in it, the subagents they started, and where each
  sits.`

- [ ] **Step 4: Run the tests and checks.** Run
  `cargo test -p app-state && cargo clippy --workspace --all-targets -- -D warnings`. Expected:
  all pass and no warnings.

- [ ] **Step 5: Commit**, after the person agrees.

```bash
git add crates/app-state/src
git commit -m "feat(app-state): lay out a folder's sessions as a graph"
```

---

### Task 3: Name and describe a graph's sessions

**Files:**
- Modify: `crates/app-state/src/graph.rs`, `crates/app-state/src/graph/tests.rs`
- Modify: `crates/app-state/src/lib.rs` (next to `indicator`, with a test in its `mod tests`)

**Interfaces:**
- Consumes: `entry_label`, `display_name`, `sidebar::find_row`, `Indicator`.
- Produces:
  - `pub fn node_label(layout: &Layout, terminals: &Terminals, items: &[SidebarItem], address:
    &str) -> String`, in `graph`. It returns what the row reads (`entry_label`) when the row holds
    only this terminal, else `display_name`, and the address when the core doesn't know the
    terminal.
  - `pub fn activity(terminal: &Terminal) -> Option<&str>`, in `graph`. It returns the status's
    `title` if not empty, else its `msg` if not empty, else `None`.
  - `pub fn indicator_word(indicator: Indicator) -> Option<&'static str>`, in `lib.rs`. This is
    the second cue besides color. The words are fixed copy: `Working` → "Working", `NeedsYou` →
    "Needs you", `Done` → "Done", `Finished` → "Ended", and `Quiet` → `None`.

- [ ] **Step 1: Write the failing tests:**
  - `a_node_reads_like_its_own_row`:
    - Loose `t1`, named in `layout.names` as "api", gives "api".
    - In a two-pane tab `[t2, t3]` named "pair", `t2` has `title` "claude". `node_label` for
      `t2` is "claude", not "pair".
    - Build the split with `Layout::new_tab("t2")`, then `split(Axis::Horizontal, "t3")`, then
      set `tabs[0].name`.
  - `activity_prefers_the_title_then_the_message`:
    - Title "Editing x.rs" with msg "m" gives "Editing x.rs".
    - An empty title with msg "Waiting" gives "Waiting".
    - Both empty, or no status, give `None`.
  - `every_status_but_quiet_has_a_word`: the five mappings above.

- [ ] **Step 2: Run them to see them fail.** Run `cargo test -p app-state`. Expected: unresolved
  `node_label`, `activity` and `indicator_word`.

- [ ] **Step 3: Implement the three functions** with the signatures above.

- [ ] **Step 4: Run the tests and checks.** Run
  `cargo test -p app-state && cargo clippy --workspace --all-targets -- -D warnings`. Expected:
  all pass.

- [ ] **Step 5: Commit**, after the person agrees.

```bash
git add crates/app-state/src
git commit -m "feat(app-state): name and describe a graph's sessions"
```

---

### Task 4: Add a tooltip and the graph icon to `ui`

**Files:**
- Create: `crates/ui/src/tooltip.rs`
- Modify: `crates/ui/src/lib.rs` (add `pub mod tooltip;`, and add "tooltips" to the `//!` list)
- Modify: `crates/ui/src/icons.rs` (a new const next to `ICON_FOLDER`)

**Interfaces:**
- Produces:
  - `pub fn tooltip(text: impl Into<SharedString>, shortcut: Option<String>) -> impl Fn(&mut
    Window, &mut App) -> AnyView + 'static`, for `Stateful<Div>::tooltip`.
    - It builds a small `Render` view: `surface_raised` background, `border`, `rounded_md()` and
      `px_2()` as `ui::menu` uses, `py_1()`, the text in `text` at 12 px, then the shortcut in
      `text_muted`.
    - The `//!` says it's a view rather than a `RenderOnce` because GPUI's tooltip API takes an
      `AnyView`.
  - `pub const ICON_GRAPH: (&str, f32) = ("\u{ebb9}", 18.0);`. That is `cod-type_hierarchy`,
    which is confirmed in `crates/app/assets/fonts/LilexNerdFontMono-Regular.ttf`. The doc says
    which glyph it is, like the others.

- [ ] **Step 1: Implement both.** This is visual with no logic to test: no unit test, per the
  project's practice for `ui` components. Task 5 uses both. Until then, `pub` items in a library
  crate raise no dead-code warning.

- [ ] **Step 2: Run the checks.** Run `cargo clippy --workspace --all-targets -- -D warnings`.
  Expected: no warnings.

- [ ] **Step 3: Commit**, after the person agrees.

```bash
git add crates/ui/src
git commit -m "feat(ui): add a tooltip and a graph icon"
```

---

### Task 5: Open a folder's graph in place of the panes

**Files:**
- Modify `crates/config/src/lib.rs`:
  - add `Action::ToggleGraph`;
  - add `"toggle_graph"` in `action_named`;
  - add the test below.
- Modify `crates/config/defaults/macos.toml` (`toggle_graph = "cmd-g"`) and
  `crates/config/defaults/other.toml` (`toggle_graph = "ctrl-shift-g"`).
- Create `crates/app/src/workspace/graph.rs`, which holds `GraphView`, open and close, the
  overlay, geometry, `graph_effect` and its tests.
- Modify `crates/app/src/workspace/mod.rs`:
  - add `mod graph;`;
  - add the field `graph: Option<graph::GraphView>`, starting as `None`;
  - in `changed()`, call `self.refresh_graph()` first.
- Modify `crates/app/src/workspace/actions.rs`:
  - in `run_action`, apply `graph_effect` and handle `ToggleGraph`;
  - in `new_tab_in`, close the graph before `changed`. The toolbar menu's new tab comes this way,
    not through `run_action`, and its tab would otherwise open hidden behind the graph;
  - in `on_key_down`, add Esc.
- Modify `crates/app/src/workspace/render.rs` for the overlay, the bookkeeping, `fading` and
  focus.
- Modify `crates/app/src/workspace/session.rs`:
  - in `sync_panes`, skip focusing a pane while the graph is open;
  - in `on_notice`, call `self.refresh_graph()` in the two closing branches that don't run
    `changed`, since `changed` already does.
- Modify `crates/app/src/workspace/sidebar.rs`:
  - add the `SidebarRow::graph_button` field;
  - make the tab and loose rows' `on_open` close the graph;
  - add the button to the folder row.

**Interfaces:**
- Consumes:
  - `folder_graph`, `Graph`, `Graph::pick` and `Spot` (Task 2), and `node_label` (Task 3);
  - `ui::tooltip::tooltip` and `ICON_GRAPH` (Task 4);
  - `app_state::indicator`, `Workspace::shortcut`, `active_folder`, `changed` and
    `ui::icons::close_icon`.
- Produces, in `workspace/graph.rs`:

```rust
/// The graph drawn in place of the panes: which folder, what it shows, and its fade.
pub(super) struct GraphView {
  /// The folder shown and its graph; `None` when it was opened with no folder to show.
  folder: Option<(FolderId, Graph)>,
  /// The node the keyboard acts on.
  selected: Option<String>,
  /// Still drawn while it fades out after closing.
  open: bool,
  /// 0 shows the panes, 1 the graph.
  fade: Tween,
  scroll: ScrollHandle,
}

/// What a shortcut does while the graph covers the panes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GraphEffect { CloseGraphOnly, CloseGraphFirst, Ignored, Unaffected }
fn graph_effect(action: Action) -> GraphEffect;

impl Workspace {
  pub(super) fn graph_open(&self) -> bool;
  pub(super) fn toggle_graph(&mut self, window: &mut Window, cx: &mut Context<Self>);
  /// Opens `folder`'s graph, or switches to it.
  pub(super) fn open_graph(&mut self, folder: Option<FolderId>, window: &mut Window,
    cx: &mut Context<Self>);
  /// Starts the fade out. The caller runs `changed`, which puts focus back on the pane.
  pub(super) fn close_graph(&mut self);
  /// Recomputes the open graph. A folder that is gone closes it.
  pub(super) fn refresh_graph(&mut self);
  pub(super) fn render_graph(&self, now: Instant, cx: &mut Context<Self>) -> Option<AnyElement>;
  /// The folder row's button that shows or hides this folder's graph.
  pub(super) fn graph_button(&self, folder: FolderId, cx: &mut Context<Self>) -> AnyElement;
}
```

`graph_effect` is fixed by the spec:

| Effect | Actions |
|---|---|
| `CloseGraphOnly` | `ClosePane`, `CloseTab` |
| `CloseGraphFirst` | `NewTab`, `SplitRight`, `SplitDown`, `ZoomPane`, `FocusNext`, `FocusPrev`, `SelectTab(_)`, `MoveTabUp`, `MoveTabDown` |
| `Ignored` | `Copy`, `Paste` |
| `Unaffected` | every other action, `ToggleGraph` included |

Geometry consts and pure functions, in `graph.rs`. They are local, since nothing else lines up
with them:

- `NODE_WIDTH = 184.0`, `NODE_HEIGHT = 52.0`, `COLUMN_GAP = 24.0`, `ROW_GAP = 48.0`,
  `UNCONNECTED_GAP = 32.0` and `GRAPH_PADDING = 24.0`.
- `fn graph_size(graph: &Graph) -> Size<Pixels>`: the widest row and every row, with the gaps and
  padding.
- `fn node_origin(graph: &Graph, spot: Spot) -> Point<Pixels>`: each row is centered in
  `graph_size`'s width. The unconnected row drops by `UNCONNECTED_GAP` more when there are rows
  above it.

- [ ] **Step 1: Write the failing tests.**
  - `graph_actions_have_a_default_key_on_every_platform`, in config's `mod tests`: the same shape
    as `folder_actions_have_a_default_key_on_every_platform`, for `["toggle_graph"]`.
  - In `workspace/graph.rs`'s `mod tests`:
    - `close_actions_only_close_the_graph`: `ClosePane` and `CloseTab` give `CloseGraphOnly`.
    - `pane_actions_close_the_graph_first`: every action in that row of the table gives
      `CloseGraphFirst`. `Copy` and `Paste` give `Ignored`. `ToggleSidebar`, `NewFolder`,
      `ReloadTheme` and `ToggleGraph` give `Unaffected`.
    - `nodes_never_overlap_and_fit_the_graph`: build
      `Graph { rows: [["a"], ["b", "c", "d", "e", "f"]], unconnected: ["g", "h"], lines: [] }`.
      For every pair of nodes in one row, the origins' `x` differ by at least
      `px(NODE_WIDTH + COLUMN_GAP)`. Every node's rect lies inside `graph_size`. The unconnected
      row's `y` is at least the last row's `y + px(NODE_HEIGHT + ROW_GAP + UNCONNECTED_GAP)`.

- [ ] **Step 2: Run them to see them fail.** Run `cargo test -p config -p visr`. Expected: compile
  errors for the missing action, `graph_effect`, `Graph` use and the geometry functions.

- [ ] **Step 3: Implement the config action and its defaults.** Then implement `GraphView` and
  the `impl Workspace` items above, following the spec's "The graph view":
  - `open_graph`:
    - sets `fade` to `Tween::new(0.0, 1.0, now, motion::duration())`, or to
      `fade.retarget(1.0, now, motion::duration())` when a view is still fading out;
    - computes the graph;
    - sets `selected = graph.pick(self.layout.focused())`;
    - calls `window.focus(&self.focus_handle)` and `cx.notify()`.
  - `toggle_graph` opens `self.active_folder()` when closed, and closes otherwise. With no active
    folder it opens with `folder: None`.
  - `refresh_graph` does nothing when closed. Otherwise it recomputes from
    `sidebar_items(&self.layout, &self.terminals)`. A `None` from `folder_graph` calls
    `close_graph()`. Then it sets `selected` to `graph.pick`, given the current selection
    followed by `self.layout.focused()`.

- [ ] **Step 4: Draw it.** `render_graph` returns `None` when `self.graph` is `None`. Otherwise it
  is an `absolute().top_0().left_0().size_full().occlude()` overlay, with opacity
  `fade.value(now)`. While it fades out after closing, it still draws but takes no mouse input,
  so a click meant for a pane isn't swallowed and a node can't open twice. It is shaped like
  `render_empty`'s card:
  - **Card:** `PANE_RADIUS`, `PANE_BORDER_WIDTH` and `colors.border`.
  - **Header:**
    - `PANE_HEADER_HEIGHT` tall, with `on_titlebar_mouse_down`.
    - It shows the folder's name, or "Graph" when there is no folder.
    - It has a close button (`close_icon`) with the tooltip "Close graph" plus the
      `ToggleGraph` shortcut. Clicking it closes the graph and calls `changed`.
  - **Body:**
    - No folder: "Open a session in a folder to see its graph."
    - A graph with no nodes: "This folder has no sessions yet."
    - Otherwise a scroll area (`id("graph-scroll")`, `overflow_scroll()`,
      `track_scroll(&scroll)`), centered when it fits. It holds a box of `graph_size`:
      - **Lines:** a `canvas` paints a dotted line for every `Line`, from the parent's bottom
        center to the child's top center, with `PathBuilder::stroke(px(1.0))`,
        `.dash_array(&[px(2.0), px(3.0)])` and `colors.text_muted`. A straight line or a
        vertical-tangent cubic is the builder's call. Compute the endpoints before the closure
        and move them in.
      - **Nodes:** a card at `node_origin` for each node, `NODE_WIDTH` by `NODE_HEIGHT`, with
        `surface_raised`, `border` and `rounded_md()`. Its id is `graph-node-{address}`. It
        shows the status dot (`sidebar::indicator_color(indicator(terminal), colors)`) and
        `node_label(..)`. Task 6 adds the rest.

- [ ] **Step 5: Wire it in.**
  - **`render.rs`:**
    - At the top, set `self.graph = None` when it is closed and `fade.done(now)`.
    - Add `|| self.graph.as_ref().is_some_and(|graph| !graph.fade.done(now))` to `fading`.
    - When the graph is open and its fade is done, render `div()` in place of `panes`, and skip
      `render_zoom`.
    - Add `.children(self.render_graph(now, cx))` after `render_zoom` in the panes area.
    - Next to the "no pane holds the keyboard" block: while `graph_open()` and not renaming,
      focus `self.focus_handle` if `!self.focus_handle.is_focused(window)`. Use `is_focused`,
      not that block's `contains_focused`, which is also true while a hidden pane holds focus.
  - **`run_action`:** before its `match`, when `graph_open()`, match `graph_effect(action)`:
    - `CloseGraphOnly`: `close_graph()`, then `changed`, then return.
    - `CloseGraphFirst`: `close_graph()`, then carry on.
    - `Ignored`: return.
    - `Unaffected`: carry on.

    Add `Action::ToggleGraph => self.toggle_graph(window, cx)`.
  - **`on_key_down`:** when no action matched, `graph_open()`, and the keystroke is `escape` with
    no modifiers (`!keystroke.modifiers.modified()`): `close_graph()`, then `changed`, then
    `cx.stop_propagation()`. A rename already returns early at the top.
  - **`sidebar.rs`:**
    - Add `graph_button: Option<AnyElement>` to `SidebarRow`. `sidebar_row` draws it just before
      the close slot. It is `None` on session rows.
    - `render_folder_row` sets it to `self.graph_button(folder.id, cx)`. It shows the
      `ICON_GRAPH` glyph in `text_muted`, with `hover` `surface_hover_strong` and the tooltip
      "Show graph" or "Hide graph" plus the shortcut. It is drawn to line up with the close slot
      next to it, and is at least `MIN_HIT_HEIGHT` to click.
      - It is shown on the row's `group_hover("row", ..)`, and always while this folder's graph
        is open, then with `surface_active`.
      - A click calls `cx.stop_propagation()`. It closes the graph, then `changed`, when this
        folder's graph is open; otherwise it opens this folder's graph.
    - The tab row's and loose row's `on_open` call `workspace.close_graph()` before what they do
      today.

- [ ] **Step 6: Run the tests and checks.** Run
  `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt
  --all --check`. Expected: all pass.

- [ ] **Step 7: Commit**, after the person agrees. The app checks for this task are in Task 6,
  step 5, so the person runs the app once.

```bash
git add crates/config crates/app/src/workspace
git commit -m "feat(app): open a folder's graph in place of the panes"
```

---

### Task 6: Show what each session is doing and open it from the graph

**Files:**
- Modify: `crates/app/src/workspace/graph.rs` (node cards, selection, click, keys)
- Modify: `crates/app/src/workspace/actions.rs` (`on_key_down`: arrows and Enter)
- Modify: `CHANGELOG.md`

**Interfaces:**
- Consumes: `Graph::step` and `Toward` (Task 2); `node_label`, `activity` and `indicator_word`
  (Task 3); `tooltip` (Task 4); `GraphView` and the Esc handling in `on_key_down` (Task 5).
- Produces: `fn open_from_graph(&mut self, address: &str, window: &mut Window,
  cx: &mut Context<Self>)`. It calls `self.layout.show(address)`, then `close_graph()`, then
  `changed`.

- [ ] **Step 1: Fill in the node card** (spec, "Nodes"):
  - **First line:** the dot, then the name, truncated, then `indicator_word` at the right. The
    word is in `status_blocked` for `NeedsYou` and `text_muted` otherwise.
  - **Second line:** `activity`, truncated, in `text_muted`. When there is one, the card's tooltip
    shows it in full. GPUI can't tell whether text was cut, so the tooltip is always there.
  - **Border:** `status_blocked` for `NeedsYou`. For the selected node, an existing role chosen by
    the builder, such as `border_focused` with a `surface_active` background. Otherwise `border`.
  - **Quieter nodes:** plain sessions (live, with no status) and finished ones have their name in
    `text_muted`, as the sidebar dims finished rows.
  - **States:** `hover(surface_raised_hover)` and `active(surface_active)`.
  - **Click:** `open_from_graph`.

- [ ] **Step 2: Handle the keys.** In `on_key_down`, next to Esc and under the same conditions:
  - `up`, `down`, `left` and `right` set `selected` to `graph.step(selected, toward)` when that is
    `Some`, then call `cx.notify()`;
  - `enter` calls `open_from_graph(selected)`;
  - each handled key calls `cx.stop_propagation()`.

  Leave a `// ponytail:` comment that the selected node isn't scrolled into view, and that
  `ScrollHandle` can do it if folders outgrow the area.

- [ ] **Step 3: Add the changelog lines.** Under `## [Unreleased]`, add a `### Added` heading if
  missing, with:

```markdown
- See a folder's sessions, and the subagents they start, as a graph that shows what each one is
  doing, and open any of them from there
- Open or close the active folder's graph with Cmd+G / Ctrl+Shift+G
```

- [ ] **Step 4: Run the tests and checks.** Run
  `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt
  --all --check`. Expected: all pass.

- [ ] **Step 5: Ask the person to check the whole PR** in the app, in a dark and a light theme, on
  macOS and Windows. This covers spec "Manual checks" items 1 to 3, 12 and 13:
  1. Open the graph from the folder row button and with the shortcut. It fades in over the panes,
     and Esc fades it out with focus back in the same pane.
  2. With the graph open, type letters. Nothing reaches any terminal.
  3. Press the close pane and close tab shortcuts. Only the graph closes, and every terminal is
     still alive.
  4. Press new tab, and then pick a new tab from the toolbar menu. Each time the graph closes and
     the new tab shows.
  5. On a tab outside any folder, press the shortcut. "Open a session in a folder to see its
     graph." shows.
  6. Remove the folder while its graph is open. The graph closes.
  7. With three Claude sessions in a folder, each node shows its name, status word and what it is
     doing. A blocked one stands out.
  8. Start a subagent with `hc run --bg` from one session. It appears below it with a dotted line.
  9. Arrows move the selection, and Enter or a click opens that session with focus in its pane.
  10. A long activity line ends in an ellipsis, and its tooltip shows all of it.
  11. With reduced motion on, opening and closing the graph is instant.

- [ ] **Step 6: Commit**, after the person agrees.

```bash
git add crates/app/src/workspace CHANGELOG.md
git commit -m "feat(app): show what each session is doing and open it from the graph"
```
