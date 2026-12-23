# Notifications Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Tell the person when a session needs them or is done, and open it with one click.

**Architecture:** `app-state` decides what raises a notice and which ones still hold, with no I/O.
`Workspace` feeds it the core's status events, draws the cards from a new `ui` component and posts
GPUI system notifications while Visr isn't in front. `config` holds the two switches.

**Tech Stack:** Rust 2024, GPUI 0.3.0 (`show_system_notification`, `dismiss_system_notification`,
`on_system_notification_response`, `set_app_identity`).

**Spec:** `docs/superpowers/specs/2026-12-23-notifications-design.md`

## Global Constraints

- No new dependency, no `unsafe`, no `.unwrap()`, no `#[allow]`.
- Only `app` and `ui` use `gpui`. `app` styles nothing itself; `design_rules` must pass.
- Every module opens with `//!`; new types and non-obvious functions get `///`. English, no emoji.
- Keep every `Task` in a field; never `detach()` work that touches state.
- Never put `Status::msg` or terminal contents in a notice or a log.
- **Don't commit, push or launch the app unless the person asks.** Each task ends with its checks
  passing and the diff left in the working tree. Suggested header:
  `feat(app): tell when a session needs you or is done`.
- Checks for the crates a task touches: `cargo fmt --all --check`,
  `cargo clippy -p <crate> --all-targets -- -D warnings`, `cargo test -p <crate> --locked`.
  Start independent ones together in one call.

## Review Focus

1. A blocked session that reports `blocked` again with new text: no second notice. (Task 1)
2. A session in the active tab but behind the graph or a zoomed pane: it does raise one. (Task 1)
3. A session that ended, or changed while Visr was disconnected: its notice goes. (Task 1)
4. More sessions waiting than fit: the newest three show, and the rest follow as those go. (Task 1)
5. A click on the notification of a terminal that no longer runs: Visr comes forward, and the layout
   doesn't change. (Task 5, by hand)

---

### Task 1: The notice model

**Files:**
- Create: `crates/app-state/src/notices.rs` (with its tests)
- Modify: `crates/app-state/src/lib.rs` (`pub mod notices;`)

**Interfaces:**
- Consumes: `Indicator`, `indicator`, `Terminals`, `display_name`, `layout::Layout`.
- Produces:

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind { NeedsYou, Done }

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
  pub address: String,
  pub kind: NoticeKind,
  /// Raised while Visr wasn't in front, so the system shows it too.
  pub away: bool,
}

#[derive(Debug, Default)]
pub struct Notices { /* private, oldest first, one per terminal */ }

pub fn notice_kind(before: Indicator, after: Indicator, is_subagent: bool) -> Option<NoticeKind>;
/// The terminals of the active tab the person can see.
pub fn in_sight<'a>(layout: &'a Layout, zoomed: Option<&'a str>, graph_open: bool) -> Vec<&'a str>;
/// The name of the tab or row that shows it, else the terminal's own.
pub fn session_name(layout: &Layout, terminals: &Terminals, address: &str) -> String;

impl Notices {
  pub fn add(&mut self, notice: Notice);                       // replaces the terminal's earlier one
  pub fn remove(&mut self, address: &str) -> Option<Notice>;
  pub fn settle(&mut self, terminals: &Terminals, in_sight: &[&str]) -> Vec<Notice>; // returns removed
  pub fn latest(&self) -> Option<&Notice>;
  pub fn cards(&self) -> Vec<&Notice>;                         // newest first, at most 3
}
```

Rules: `NeedsYou` when `after` is `NeedsYou` and `before` isn't. `Done` when `after` is `Done`,
`before` is `Working` or `NeedsYou`, and it isn't a subagent. `settle` keeps a notice only while its
terminal still has the matching indicator and isn't in sight. A `Done` notice with `away` has no card.

- [ ] **Step 1: Write the failing tests** in `notices.rs`, using `layout::testing::{core, layout_with}`:

```rust
#[test]
fn a_notice_is_raised_once_when_the_status_changes() {
  use Indicator::*;
  assert_eq!(notice_kind(Working, NeedsYou, false), Some(NoticeKind::NeedsYou));
  assert_eq!(notice_kind(NeedsYou, NeedsYou, false), None);
  assert_eq!(notice_kind(Working, Done, false), Some(NoticeKind::Done));
  assert_eq!(notice_kind(NeedsYou, Done, false), Some(NoticeKind::Done));
  assert_eq!(notice_kind(Quiet, Done, false), None);
  assert_eq!(notice_kind(Done, Done, false), None);
  assert_eq!(notice_kind(Working, Finished, false), None);
}

#[test]
fn a_subagent_tells_only_that_it_needs_you() {
  use Indicator::*;
  assert_eq!(notice_kind(Working, NeedsYou, true), Some(NoticeKind::NeedsYou));
  assert_eq!(notice_kind(Working, Done, true), None);
}
```

  And, with the assertion each one makes:
  - `the_graph_and_a_zoomed_pane_hide_the_rest`: for an active tab split into t1 and t2, `in_sight` is
    `["t1", "t2"]`; with `zoomed = Some("t1")` it is `["t1"]`; with the graph open it is empty; t3 in
    another tab is never in it.
  - `a_notice_goes_when_it_no_longer_holds`: `settle` returns the notice for a terminal in sight, one
    now working, one finished, and one the core no longer has. It keeps a still blocked one.
  - `the_newest_three_have_cards`: after adding t1 to t4, `cards()` is t4, t3, t2; after removing t4 it
    is t3, t2, t1.
  - `a_done_notice_raised_away_has_no_card_but_is_the_latest`.
  - `a_new_notice_replaces_the_terminals_earlier_one`: `Done` after `NeedsYou` for t1 leaves one.
  - `a_session_is_called_what_its_row_is`: the tab's `name`, else `layout.names`, else `display_name`.
- [ ] **Step 2:** `cargo test -p app-state notices`. Expected: it doesn't compile, items not found.
- [ ] **Step 3:** Implement the interface above.
- [ ] **Step 4:** Run the checks for `app-state`. Expected: all pass.

### Task 2: The `[notifications]` table

**Files:**
- Modify: `crates/config/src/lib.rs`, `crates/config/src/edit.rs` (tests in each)

**Interfaces:**
- Produces: `Config::notifications: Notifications`, and
  `config::set_notifications(text: &str, on: &Notifications) -> Result<String, ConfigError>`.

```rust
/// What Visr tells the person about, from the `[notifications]` table. Both are on by default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Notifications { pub needs_you: bool, pub done: bool }
```

- [ ] **Step 1: Write the failing tests:**
  - `notifications_are_on_until_the_file_turns_one_off`: `Config::parse("")` gives both true;
    `"[notifications]\ndone = false\n"` gives `needs_you: true, done: false`.
  - `set_notifications_writes_and_removes_the_table` in `edit.rs`: from `HAND_WRITTEN`, writing
    `done: false` parses back equal and keeps `# my settings`; writing the default gives back
    `HAND_WRITTEN` exactly.
- [ ] **Step 2:** `cargo test -p config notifications`. Expected: it doesn't compile.
- [ ] **Step 3:** Implement as `[window]` is: a `RawNotifications` with `deny_unknown_fields` and
  `Option<bool>` fields, a hand-written `Default`, and `set_notifications` modeled on `set_window`.
- [ ] **Step 4:** Run the checks for `config`. Expected: all pass.

### Task 3: The card component

**Files:**
- Create: `crates/ui/src/notice_card.rs`, `crates/ui/assets/icons/solar/bell.svg`
- Modify: `crates/ui/src/lib.rs`, `crates/ui/src/tokens.rs`, `crates/ui/src/icons.rs`, `AGENTS.md`

**Interfaces:**
- Consumes: `StatusMark`, `status_icon`, `icon_button`, `Colors`.
- Produces: `icons::ICON_NOTIFICATIONS`; `tokens::{NOTICE_TOP, NOTICE_RIGHT}`; and

```rust
pub struct NoticeCard { pub mark: StatusMark, pub title: SharedString, pub details: SharedString }
/// The caller adds the click that opens it.
pub fn notice_card(
  id: impl Into<ElementId>, card: NoticeCard, colors: Colors,
  on_close: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div>;
```

- [ ] **Step 1:** Copy `package/dist/icons/linear/bell.svg` unchanged from `@solar-icons/static` 2.8.0,
  the package `NOTICE.txt` names, and add `ICON_NOTIFICATIONS => "bell"`.
- [ ] **Step 2:** Add the tokens: `NOTICE_TOP = PANE_EDGE + PANE_HEADER_HEIGHT + WINDOW_GAP`, so cards
  clear a pane header's buttons, and `NOTICE_RIGHT = PANE_EDGE + WINDOW_GAP`.
- [ ] **Step 3:** Implement the card: 320 px wide, `surface_raised`, `RADIUS_LG`, `shadow_lg`, 1 px
  border (`status_blocked` for `NeedsYou`, else `border`), `occlude()`, and hover and pressed states as
  in `node_card`. The status icon is on the left; the title (`TEXT_SM`, medium) sits over the details
  (`TEXT_XS`, `text_muted`), each truncated on one line; the close button is on the right, always
  visible, with the tooltip "Dismiss". Its click stops propagation, so it never opens the terminal.
- [ ] **Step 4:** Add to the table in `AGENTS.md`:
  `| News of a session, over the window | notice_card::notice_card |`, formatted like its neighbors.
- [ ] **Step 5:** Run the checks for `ui`. Expected: all pass.

### Task 4: Cards in the window, and the shortcut

**Files:**
- Create: `crates/app/src/workspace/notices.rs` (with its tests)
- Modify: `crates/app/src/workspace/{mod,session,render,panes,graph,actions,keys_view}.rs`,
  `crates/app/src/agents.rs`, `crates/config/src/lib.rs`, `crates/config/defaults/{macos,other}.toml`

**Interfaces:**
- Consumes: Tasks 1 to 3.
- Produces, on `Workspace`: `raise_notice(&mut self, address: &str, before: Indicator, window, cx)`,
  `settle_notices(&mut self, window, cx)`, `open_session(&mut self, address: &str, window, cx)`,
  `render_notices(&self, now, cx) -> Option<impl IntoElement>`. Also
  `Agent::name(self) -> &'static str`, `Action::OpenNotification` (`open_notification`), and
  `fn notice_text(who: &str, kind: NoticeKind, folder: Option<&str>, session: &str) -> (String, String)`.

- [ ] **Step 1: Write the failing test** `a_notice_names_the_agent_the_folder_and_the_session`:

```rust
let text = |kind, folder| notice_text("Claude", kind, folder, "fix login");
assert_eq!(text(NoticeKind::NeedsYou, Some("visr")),
  ("Claude needs you".into(), "visr · fix login".into()));
assert_eq!(text(NoticeKind::Done, None), ("Claude is done".into(), "fix login".into()));
```

  In `graph.rs`, add `Action::OpenNotification` to the `unaffected` list of
  `pane_actions_close_the_graph_first`: with nothing to open, the graph must stay.
- [ ] **Step 2:** `cargo test -p visr notice`. Expected: it doesn't compile.
- [ ] **Step 3: The action.** Add it to `Action` and `ACTIONS` (after `toggle_graph`; the array grows
  to 34), bind `cmd-j` and `ctrl-shift-j`, label it "Open latest notification" under General, and make
  it `Unaffected` in `graph_effect`. `run_action` opens `notices.latest()` and returns early.
- [ ] **Step 4: Opening.** Move the body of `open_from_graph` after its guards into `open_session`:
  return unless the terminal is live; `layout.show` it, or `new_tab` for a subagent no tab shows; drop
  the zoom when another pane is the zoomed one; close the graph; `changed`. `open_from_graph` keeps its
  `graph_open` guard and calls it.
- [ ] **Step 5: Raising.** In `on_notice`, take `indicator` of the terminal before `apply`, and call
  `raise_notice` on `Change::Status`. It asks `notice_kind` (subagent: `terminals.owner` is some), and
  returns when the matching switch is off or the terminal is in sight with Visr in front. Visr is in
  front when `window.is_window_active()`, or that holds for any other window in `cx.windows()`. Keep
  the notices in `notices: Notices`, and in
  `notice_cards: HashMap<String, NoticeCardState { shown: Tween, _timer: Option<Task<()>> }>`. A `Done`
  card gets an 8 s timer (`DONE_NOTICE_TIME`) that removes it. Replacing or removing a notice drops
  its state, and so its timer.
- [ ] **Step 6: Settling.** Call `settle_notices` at the end of `changed` and `on_notice`, in
  `toggle_zoom`, and in the activation observer once the window is active. Return at once when there
  are no notices. While Visr isn't in front, pass nothing as in sight.
- [ ] **Step 7: Drawing.** In `Workspace::render`, after the toolbar menu and before the entrance
  curtain, add a column at `NOTICE_TOP` and `NOTICE_RIGHT` with `gap_2`. Each card fades in with its
  tween and leaves at once. Add the tweens to `fading`. The card's click calls `open_session`; its
  close button removes the notice. The folder is the last part of the foreground's cwd, else the
  terminal's.
- [ ] **Step 8:** Run the checks for `config` and `visr`. Expected: all pass, `design_rules` included.

### Task 5: System notifications

**Files:**
- Modify: `crates/app/src/main.rs`, `crates/app/src/workspace/{mod,notices}.rs`,
  `scripts/windows/visr.iss`

**Interfaces:**
- Consumes: `raise_notice`, `settle_notices`, `open_session`, `notice_text`.

- [ ] **Step 1:** In `main`, before any window opens, call
  `cx.set_app_identity(APP_ID, "Visr")` with `APP_ID = "dev.visr.app"`, the macOS bundle's identifier.
  Add `AppUserModelID: "dev.visr.app"` to the shortcut under `[Icons]` in `visr.iss`, or Windows shows
  a pinned Visr and the running one as two taskbar buttons.
- [ ] **Step 2:** In `raise_notice`, when `away`, call `cx.show_system_notification` with the address as
  the tag, the text from `notice_text`, and no actions.
- [ ] **Step 3:** Wherever a notice is removed, if it was `away`, call
  `cx.dismiss_system_notification`. Its task can be dropped: GPUI documents that this doesn't cancel it.
- [ ] **Step 4:** In `Workspace::new`, register `cx.on_system_notification_response`. Using the window
  handle and a weak entity, as the events task does, it runs `cx.activate(true)` and
  `window.activate_window()`, then `open_session(&response.tag)`.
- [ ] **Step 5:** Run the checks for `visr`. Expected: all pass.
- [ ] **Step 6: Ask the person** to run `scripts/bundle-macos.sh` and open the app it builds, then:
  1. Leave an agent working, switch to another app and wait for it to finish. macOS asks for
     permission; allow it and repeat. The notification shows, and its click opens that terminal.
  2. The same with Visr minimized, and with an agent asking for permission.
  3. Click a notification after killing its terminal: Visr comes forward and nothing else changes.
  4. Rebuild, open it again and check whether macOS remembers the permission.
  5. On Windows: the notification, its click, and a single taskbar button when Visr is pinned.

  If finishing a turn raises nothing, watch the states with `hc events --json`, and fix the rule and
  its test in Task 1.

### Task 6: Settings and docs

**Files:**
- Create: `crates/app/src/workspace/notifications_view.rs`
- Modify: `crates/app/src/workspace/{mod,settings,appearance,appearance_write}.rs`, `README.md`,
  `CHANGELOG.md`

**Interfaces:**
- Consumes: `Config::notifications`, `config::set_notifications`, `ICON_NOTIFICATIONS`.
- Produces: `Section::Notifications`, `Pending::notifications: Option<Notifications>`,
  `Workspace::set_notifications(&mut self, on: Notifications, cx)`, `Settings::render_notifications`.

- [ ] **Step 1: Write the failing test** in `appearance_write.rs`,
  `notifications_are_written_and_survive_a_failed_write`: `write` with
  `notifications: Some(done off)` gives a file that parses back to it; `restore` brings a failed one
  back, unless a newer one is pending.
- [ ] **Step 2:** `cargo test -p visr notifications`. Expected: it doesn't compile.
- [ ] **Step 3:** Carry `notifications` through `Pending` (`overlay_config`, `restore`, `write`) as
  `graph_view` is, and save it at once from `Workspace::set_notifications`.
- [ ] **Step 4:** Add the section after Keyboard, with two `Switch`es in `setting_row`s: "When a session
  needs you" and "When a session is done". Below, a `setting_note`: on macOS "macOS asks once whether
  Visr may notify you. Change it in System Settings → Notifications." and elsewhere "Change how they
  look in Windows Settings → System → Notifications." Reset shows when either is off, and its question
  says "Both notifications will be turned on."
- [ ] **Step 5:** In the README, add `[notifications]` with both keys to the example, and
  "Open the latest notification" (`Cmd+J`, `Ctrl+Shift+J`) to the shortcuts. In `CHANGELOG.md`, under
  `## [Unreleased]`, add `### Added` with:
  - `Visr tells you when a session needs you or is done, with a card in the window or a system notification when you are in another app; click it to open that session`
  - `Open the latest notification with Cmd+J / Ctrl+Shift+J`
  - `Choose what Visr tells you about in Settings → Notifications or a [notifications] table in config.toml`
- [ ] **Step 6: Final checks**, started together in one call: `cargo fmt --all --check`,
  `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace --locked`.
  Expected: all pass.
- [ ] **Step 7: Ask the person** to check in a dark and a light theme: both cards, their hover, a long
  session name, four waiting sessions, the side panel open, a see-through window, reduced motion, and
  the Settings section with only the keyboard.
