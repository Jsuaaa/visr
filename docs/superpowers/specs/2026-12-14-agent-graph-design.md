# Agent graph for sidebar folders

Design agreed in conversation on 2026-12-14. Where this document makes a call the person did not
make, it says "Builder's call" or "Designer's call", so it can be checked.

## Why

A sidebar folder is a project. In it the person keeps several agent sessions, often three Claude
Code sessions doing different things. They want to arrange those sessions into a small team, an
"architecture" in their words:

- one session holds the context of feature X, and a second session reviews its work;
- one session orchestrates a set of other agents.

They want to see that team as a graph: who is in it, who works for whom, what each one is doing
and who needs them. A click on a session takes them to its chat (its terminal).

herdr-core already gives agents what they need to talk to each other: `hc send <t> "…"` types a
message into another terminal (tagged with the sender), `hc read <t>` reads its screen and
history, and `hc wait <t>` waits until it stops working. What is missing is that a session does
not know the others exist or what its role is, and the person has no picture of the team. Visr
fills that gap. It does not carry the conversation.

## Goals

1. Show a folder's sessions as a graph, in place of the panes area.
2. Open any session from the graph, by click or keyboard.
3. Connect two sessions that are already open with a typed line: one session **reviews** or
   **directs** another. Connecting introduces them: Visr types a message into each chat, after
   the person has seen both messages.
4. Show subagents that a session started with `hc run` under that session.
5. Keep lines when Visr restarts, and remove them with their sessions. Removing a line tells both
   sessions.

## Non-goals

- Visr relaying messages between sessions, deciding when a review happens, or running any
  workflow. The sessions drive their own interaction with `hc send`, `hc read` and `hc wait`.
- Starting new agents from the graph (for example "new agent under this one"). The person wants
  to connect sessions that are already open.
- Moving nodes by hand, or saving node positions.
- Relationship kinds other than reviews and directs, or free-text kinds.
- Editing the introduction messages in full. Only one optional line of extra instructions.
- Connecting sessions of different folders. A line still survives a session moving to another
  folder (see Lifetime).
- Showing the messages the sessions send each other. The core has no event for a send.
- A shared notes file or shared memory between sessions.
- Changing where subagents land in the sidebar (today they land loose at the end, outside their
  parent's folder). That is its own change.

## Anti-goals

The feature fails, even if it works, if:

- Visr types an introduction into a plain shell, where it would run as a command.
- Anything is typed into a session that the person did not see first.
- Nodes jump around when a status changes.
- The window freezes while a message waits to be delivered.
- A terminal is killed, hidden or closed as a side effect of anything here.

## Constraints

- Everything in `AGENTS.md` applies. The ones this feature leans on most:
  - The core is the source of truth.
  - Protocol types declare only fields seen in real core traffic.
  - The UI never blocks on the core for long, and every spawned task is stored.
  - No hardcoded colors and no new theme roles without need; motion goes through `ui::motion`.
  - Every action is in `config` with a shortcut, and works from the keyboard.
  - UI text is English, in sentence case.
  - CI runs clippy clean on macOS and Windows.
  - No new dependencies.
- herdr-core 0.1.21, checked on 2026-12-14:
  - Each terminal has `parent` (the terminal that started it, set once at start, never changed by
    any event). Terminals Visr starts have none.
  - Labels are free-form `key=value` pairs on a terminal. `terminal.label` sets them, and the core
    sends a `labels` event, which `Terminals::apply` already handles.
  - `terminal.send` pastes text and presses Enter. If the person is typing in that terminal, it
    first waits for them to send or clear their draft, for up to 60 seconds since their last key.
    Otherwise it waits for about 3 seconds of quiet.
    - It refuses a blocked program unless forced. Visr never forces.
    - It accepts `if: "idle" | "working"` to type only when the status is exactly that.
    - CLI exit codes name the refusals: `blocked`, `status_mismatch`, `finished`, `not_found`.
  - `status` is set while a program reports one (OSC 7501) and is null otherwise. On Unix it
    clears when the terminal's root shell returns to the foreground. On Windows and in Unix
    PowerShell it does not clear yet.
  - Agents report `idle` at startup and `done` after each finished turn, so `done` is where most
    agent sessions sit. `terminal.send`'s `if` cannot name `done`.
  - The CLI has no `hc doc`, so agents cannot read core documents. Agents can read labels with
    `hc get`.
- Visr's own client (`hc-client`):
  - `Client::call` gives up after 5 seconds (`DEFAULT_TIMEOUT`) and then drops the whole
    connection (`give_up`). That ends the event stream, shows the reconnecting banner and makes
    every pane attach again.
  - It is not known whether the core answers other requests on the same connection while a
    `terminal.send` waits.

## Approaches considered

| Decision | Options | Picked | By |
|---|---|---|---|
| How sessions get related | Connect sessions already open, with Visr keeping the relation; or start the reviewer or workers as core children of the session they serve, so the core keeps the relation and notifies the parent | Connect already-open sessions | Person |
| Where the graph lives | A: in place of the panes area. B: a third right-hand panel next to Files and Changes. C: an overlay opened with a shortcut | A. It has room for building the team, and nodes can show what each session is doing. B is cheaper to build but cramped for lines and labels. C is only for quick navigation. | Person |
| Line kinds | Fixed kinds (reviews, directs) or free text per line | Fixed kinds. A line says what it is, the graph can put directors above, and the messages come pre-written. | Person |
| Where lines are stored | Labels on the supervising terminal in the core; Visr's `visr.layout` document next to folders; a separate core document | Labels. A line is a fact about the agents, not about Visr's view. It disappears with its terminal, and an agent can see its role with `hc get`. Folders stay in the layout because they are Visr's view. | Designer, accepted by the person |
| Editing the introductions | Fixed messages plus one optional line; fully editable messages | Fixed plus one line. Visr's text field is single-line, and a multi-line editor is a new `ui` component that would make this work much bigger. | Person |
| Layout | Layered by role, ordered like the sidebar; force-directed; manual positions | Layered. It is deterministic and only moves when the team changes. Force-directed jumps and costs work every frame. Manual positions need storage and are a non-goal. | Designer, accepted by the person |
| Who drives the interaction | The agents, with hc; or Visr as a workflow engine | The agents | Designer, accepted by the person |

## Design

### Terms

- **Session**: a terminal the core reports, shown as one node. A tab with splits is several
  sessions.
- **Agent session**: a live session whose `status` is set right now, meaning a program in it is
  reporting status. A plain shell never is. Only agent sessions can be a connection end:
  - `idle`, `working` and `done` can be connected.
  - `blocked` and `error` need the person first, so Connect is disabled with the reason
    (Designer's call for `error`).
- **Line**: a relationship between two sessions:
  - **reviews** and **directs** are made by the person.
  - **started** comes from the core's `parent`.
- **Supervisor**: the session a reviews or directs line starts from (the reviewer, the director).
  The other end is the **supervised** session.

### Storing lines

- A line is one label on the supervisor: key `visr.link.<supervised address>`, value `reviews` or
  `directs`. For example, `visr.link.t5=reviews` on `t9`. There is one line per ordered pair.
  Mutual lines (A reviews B and B reviews A) are two labels on two terminals.
- Visr reads the lines from the labels in its `Terminals` state. It never keeps a copy. It draws a
  new line when the `labels` event comes back, and does not draw it optimistically.
- Visr ignores:
  - a label whose value is neither `reviews` nor `directs`;
  - a label whose supervised address is not a live session. Addresses are never reused on a core,
    so a stale label is harmless and is not cleaned up.

### The graph view

- **Opening it:**
  - From a button on each folder row. The button's room is reserved, so the row does not shift
    when it appears, and its tooltip shows the shortcut.
  - With the `toggle_graph` action, which opens the graph of the active tab's folder.
  - With `connect_sessions` from a terminal (see Keyboard).
- **What it replaces:** the panes area. The sidebar, the toolbar and the right-hand panel stay as
  they are. Pane views stay alive while hidden and keep their grid size, as they do for inactive
  tabs.
- **Closing it:** `toggle_graph` or Esc closes it, and so does opening a session from it or
  selecting a tab in the sidebar. Focus goes back to the pane that had it.
- **Another folder:** the button on another folder's row switches the graph to that folder.
- **Motion:** panes and graph crossfade with a `ui::motion` tween, which is instant when the system
  asks for reduced motion.
- **Not saved:** whether the graph is open is view state. Visr always starts on the panes.

### Who appears

In sidebar order:

1. **Members:** every session listed in the folder's rows. These are the terminals of the
   folder's tabs and loose rows, the same set `sidebar_items` puts in the folder.
2. **Subagents:** every live descendant of a member through `parent`, recursively, unless the
   descendant is listed in a different folder.
3. **Outside nodes:** a session that has a reviews or directs line to or from a node above but
   belongs to another folder, or to none. It is drawn faded with its folder's name, and its own
   lines and descendants are not followed.

Finished sessions appear only while the sidebar still lists them (a failed or killed program). They
show the ended cue and have no lines.

### Nodes

- **Name:** what its sidebar row reads, when the row holds only this session. Otherwise
  `display_name`.
- **Status:** the existing indicator color plus a second cue, an icon or a short word, so it reads
  without color (`AGENTS.md`, Status).
- **Activity:** one line from the agent's own status `title` or `msg`, truncated, with the full
  text in a tooltip.
- **Blocked:** a session that needs the person (`Indicator::NeedsYou`) is the most visible thing on
  screen, through its border and cue.
- **Plain sessions:** non-agent sessions look quieter and cannot be a connection end. A tooltip
  says why.
- **States:** default, hover, pressed, selected, drag source, valid target, invalid target,
  outside, finished. All colors come from existing `[ui]` roles. This adds no theme role.

### Lines

- **directs:** solid, with an arrow from director to directed and the label "directs".
- **reviews:** dashed, with an arrow from reviewer to reviewed and the label "reviews".
- **started:** thin dotted line from parent to child, with no label and no arrow, since the parent
  is always above.
- **Drawing:** a `canvas` with `gpui::PathBuilder`. Strokes take `dash_array`, and curves are
  supported. Arrowheads are small filled paths. Labels sit at the middle of their line on the
  surface color.
- **Colors:** lines and labels use `text_muted`. Hover and selection use existing roles.
- **States:** default, hover, selected.

### Layout

The layout is a pure function in `app-state`. It turns members, lines and sidebar order into a
level and a column per node, and `app` turns those into pixels with `ui` tokens.

- **Upper edges:** directs (director above) and started (parent above).
- **Level:** the longest chain of upper edges above the node. Level 0 is the top. If upper edges
  form a cycle, which can happen when labels are set by hand, the edge that closes it is skipped,
  in a fixed order.
- **Reviewers:** a session whose only lines are reviews it makes sits on the level of the session
  it reviews, right after it. If it reviews several, it sits after the first in sidebar order.
- **Unconnected sessions:** a session with no line of any kind goes in a last row, after a gap,
  so the team reads on its own.
- **Order within a level:** sidebar order. A subagent goes right after its parent, then by
  address. Outside nodes go last.
- **Geometry:** fixed node size and gaps from `ui` tokens. Rows are centered, and the view scrolls
  when the graph does not fit.
- **Stability:** positions change only when members, lines or sidebar order change, never on a
  status change. Cache the computed layout and invalidate it on those changes, not every frame.

> ponytail: no crossing reduction. Sidebar order is stable and is the person's own order. Add
> barycenter ordering if crossings get bad.

### Opening a session

Click or Enter on a node does what clicking its sidebar row does (`Layout::show`), then closes the
graph with focus on that pane. An outside node opens the same way.

### Connecting

1. **Start:**
   - Press on an agent node and drag past a small threshold. A short press is a click.
   - Or press `connect_sessions` with a node selected.
2. **Aim:**
   - A dashed preview line follows the pointer.
   - Valid targets highlight on hover. Invalid ones (the source itself, plain sessions, outside
     nodes) do not, and show a not-allowed cursor.
   - From the keyboard, the arrows move the target and Enter confirms.
   - Esc, or releasing over nothing, cancels.
3. **Kind menu:** a `ui::menu` at the release point, or at the target node from the keyboard. Each
   item reads as a sentence: "{A} reviews {B}" and "{A} directs {B}". An item is disabled, with
   its reason shown, when:
   - that ordered pair already has a line. To change a kind, remove the line and connect again;
   - "directs" would make a cycle through directs and started lines: "{B} already directs {A},
     directly or through others."
4. **Sheet:** over the graph area only, with the rest of the graph dimmed. It holds:
   - Title: the sentence.
   - "To {A} ({address})" and the message, read-only and wrapped.
   - "To {B} ({address})" and the message.
   - "Add instructions for {A}", an optional single-line `ui::text_field` that has focus first.
     Its text is added to A's message.
   - Cancel (Esc) and Connect. Enter in the field submits.
   - Connect is disabled, with the reason in one sentence, when either session is blocked
     ("api is waiting for you. Answer it first."), is in error ("api hit an error. Look at it
     first."), or is no longer an agent session.
5. **Sending:** see below.

> This sheet is the first overlay of its kind in Visr. It lives in `app` until a second use moves
> it to `ui`.

**Sending:**

- **Transport.** A send never goes through the window's connection. It can wait far longer than
  `Client::call`'s 5 seconds:
  - the core holds it while the person types a draft in that chat, until 60 seconds after their
    last key;
  - `draft_wait` can raise that limit.

  If the call timed out, `give_up` would drop the whole connection, and a waiting send might also
  delay the UI's own calls.

  So each send gets its own connection: a dedicated `Client`, or a `herdr-core send --json …`
  child process found the way `run_hc` finds `herdr-core`. That choice is the builder's.
  - It has no client-side timeout and ends when the core answers.
  - Like any child process, it is started in the foreground continuation and awaited in the
    background, in a task stored on `Workspace`, not on the sheet. If the graph is closed
    mid-send, the task still finishes, writes the label, and reports a failure in the window's
    banner.
- **Order and guard.**
  - Visr sends to B (the supervised session) first, then to A.
  - For a session Visr last saw `idle` or `working`, the send carries `if` set to that status, so
    the core refuses to type if the session has changed. An example is an agent that exited back
    to its shell.
  - `if` cannot name `done`, so a `done` session is sent to without it (Designer's call). The
    residual risk is an agent exiting in the seconds between Visr's check and the core typing.
    Every message is therefore inert in a shell (see Messages), so in that rare case it fails as
    an unknown command and nothing runs.
  - Follow-up outside Visr: ask herdr-core for an `if` that accepts `done`, or for a guard that
    types only while a program reports status. Switch to it when it exists.
- **Success.** When both messages are delivered, Visr sets the label on A and closes the sheet.
  The line appears when the `labels` event arrives.
- **While sending.**
  - Connect shows "Sending…".
  - Cancel kills the send's connection or process. If the core drops a pending send when its
    client goes away (to verify; `cancelled` is one of its error kinds), Cancel stays enabled while
    sending. If not, Cancel is disabled while sending, and its tooltip says a message can't be
    taken back once it's on its way.
- **Failure.**
  - If a send fails, the sheet stays open and says in one or two sentences which session failed
    and why. Connect becomes "Try again", which resends only the messages not yet delivered.
  - No label is written until both are delivered.
  - Closing the sheet after a partial delivery doesn't leave a session believing in a line that
    doesn't exist. The sheet shows the farewell for the session that was told, with "Send" and
    "Don't send" (Designer's call).

**Messages.** They are pure functions in `app-state`, so they are tested. The wording is a draft
the builder may polish, but it keeps what each sentence says.

- **Inert in a shell.** Text Visr writes uses only letters, digits, spaces, commas, periods and
  hyphens. In particular it has no backticks, quotes, apostrophes, `$`, parentheses, brackets,
  braces, `;`, `&`, `|`, `<`, `>`, `!`, `?` or `*`. Commands are named in plain words.
  - A test checks every generated message against that set.
  - The person's extra instructions are sent as typed, because they wrote them and see them.
- **Names.** A session is named by its core `name` when it has one (the core limits names to
  `a-z 0-9 - _ .`), else by its address. Titles and Visr renames can contain anything, so they
  never go into a message. Below, `{A}` and `{B}` stand for that name and `{a}` and `{b}` for the
  addresses.
- **A reviews B:**
  - To A: "Visr here. You now review the work of session {B}, address {b}. Read its conversation
    with hc read {b}, and look at its changes in the repository. Send it what you find with
    hc send {b} followed by your message in double quotes."
  - To B: "Visr here. Session {A}, address {a}, now reviews your work. When you finish a change,
    ask it for a review with hc send {a} followed by your message in double quotes."
- **A directs B:**
  - To A: "Visr here. You now direct session {B}, address {b}. Give it tasks with hc send {b}
    followed by the task in double quotes, wait for it with hc wait {b}, and read its results with
    hc read {b}."
  - To B: "Visr here. Session {A}, address {a}, now directs your work. When you finish a task or
    get stuck, report to it with hc send {a} followed by your report in double quotes."
- **Both:** every message ends with "If you do not know hc, run hc --skill first." When the person
  wrote extra instructions, A's message also ends with "Instructions from the person: {text}".

### Removing a line

- **Opening the lines menu:**
  - Right-click a line, or a node to get all of its lines.
  - Backspace on a selected node.
  - Each item reads "Remove line: {A} reviews {B}".
- **The sheet:** choosing an item opens the same sheet as connecting (Designer's call). Its title is
  "Remove line: {A} reviews {B}", it shows both farewells read-only, and it has Cancel (Esc) and
  Remove line buttons. This keeps the rule that nothing is typed into a chat the person hasn't
  seen. It isn't asking for confirmation because removing is dangerous: removing deletes nothing,
  and connecting again restores the line.
- **Removing:** a single quick call removes the label, on the window's connection. The line
  disappears when the `labels` event arrives.
- **Farewells:** sent like introductions, with the same transport, guard and shell-inert text.
  - To A: "Visr here. You no longer review session {B}, address {b}." For directs: "…no longer
    direct…".
  - To B: "Visr here. Session {A}, address {a}, no longer reviews your work." For directs: "…no
    longer directs…".
  - A farewell to a session that is blocked, in error or ended is skipped. One that fails does not
    bring the line back. The banner says who wasn't told.

### Lifetime

- A line is drawn only while both of its sessions are live. When either ends, Visr sends nothing
  and writes nothing. A removed supervisor takes its labels with it.
- If a session moves to another folder, its lines stay, because they live on the terminals. Each
  folder's graph shows the other end as an outside node.

### Keyboard

New actions in `config`, with defaults in `defaults/macos.toml` and `defaults/other.toml`:

| Action | macOS | Others | What it does |
|---|---|---|---|
| `toggle_graph` | `cmd-g` | `ctrl-shift-g` | Opens the active tab's folder graph, or closes the graph. |
| `connect_sessions` | `cmd-l` | `ctrl-shift-l` | In the graph: starts a connection from the selected node. From a terminal: opens its folder's graph with that session as the source. |

Without a folder, both actions open the graph's empty state. They follow the same rules as the
other actions: shortcuts never reach the terminal program, and tooltips and menus show the
configured shortcut.

Keys inside the graph, like a menu's own keys:

- **Arrows:** move the selection to the nearest node in that direction.
- **Enter:** opens the selected session.
- **Backspace:** opens the selected node's lines menu.
- **Esc:** cancels a connection in progress; otherwise it closes the graph.

While connecting, the arrows choose the target, Enter confirms and Esc cancels. Selection starts
on the active session's node.

**Other shortcuts while the graph is open** (Designer's call). The graph covers the panes, so no
shortcut may act on a pane the person can't see:

- `close_pane` and `close_tab` only close the graph. Today they kill the focused terminal
  (`close_address`, then `terminal.kill`), and with the graph open that terminal is hidden.
- Actions whose result shows in the panes close the graph first, then do what they do today:
  `new_tab`, `split_right`, `split_down`, `zoom_pane`, `focus_next`, `focus_prev`,
  `select_tab_N`, `move_tab_up` and `move_tab_down`.
- Sidebar and app actions leave the graph as it is: the folder actions, `toggle_sidebar`,
  `reload_theme` and `quit`.
- `copy` and `paste` do nothing in the graph, except inside the sheet's text field, which keeps
  its own keys.

### States

- **No active folder:** "Open a session in a folder to see its graph."
- **Empty folder:** "This folder has no sessions yet."
- **Sessions but no lines:** the nodes, plus a hint: "Drag from one session to another to connect
  them."
- **Lost connection to the core:** the existing reconnecting banner. Sends fail with a message
  saying so.
- **Send errors,** by the core's refusal kind:
  - blocked: "{name} is waiting for you. Answer it, then try again."
  - status_mismatch: "{name} changed what it was doing. Try again."
  - finished or not_found: "{name} has ended."
  - anything else: the core's message.

### Where the code goes

- **`hc-proto`:**
  - `Terminal.parent: Option<String>`, with `#[serde(default)]`.
  - Params for `terminal.send`: `terminal`, `text`, and an `if` enum for idle or working.
  - Result types only for fields Visr reads. Otherwise ignore the result.
  - `LabelParams` already exists.
- **`hc-client`:**
  - `terminal.label` is quick and goes through `Client::call`.
  - `terminal.send` needs its own connection or process with no timeout (see Sending), so it
    needs a small addition here. Either a way to open a dedicated `Client` and call it without a
    timeout, or a `run_hc`-like helper that spawns `herdr-core send --json …` and returns the child
    so it can be killed. Either way, the helper reports the core's error kind.
- **`app-state`:** a new `graph` module with tests:
  - line parsing from labels, and the label for a line;
  - members, subagents and outside nodes for a folder;
  - the level and column layout;
  - the checks that decide whether a pair and kind can be connected;
  - the introduction and farewell texts.
- **`config`:** the two actions and their defaults.
- **`app`:**
  - `workspace/graph.rs`: the view, nodes, lines, selection, drag and keyboard.
  - `workspace/connect.rs`: the kind menu, the sheet, and the send and remove tasks.
  - The folder row button in `workspace/sidebar.rs`.
  - Keep each file under about 1000 lines.
- **`ui`:**
  - An icon constant for the folder row button, a codicon from the bundled Lilex Nerd Font such as
    type-hierarchy.
  - A tooltip component. Visr has none yet, and this design leans on tooltips in several places:
    truncated activity, disabled reasons, shortcuts and plain sessions. It is one shared
    component, built in PR 1 on GPUI's own tooltip support.
  - Nothing else unless a component gets a second use.
- **`theme` and `docs/themes.md`:** no change.
- **`CHANGELOG.md`:** Added lines under Unreleased, in the person's words.

### Verify against the real core before declaring or relying on it

`AGENTS.md` asks for types to be written from real traffic. Use a scratch core with its own
`HC_SESSION` and XDG paths, never the person's:

`hc schema` on 0.1.21 already answers items 1 to 3. Confirm them in real traffic before
declaring:

1. `parent` appears in the `events.subscribe` snapshot and in `created` events. The schema has
   `Terminal.parent`, defaulting to null, and it already shows in `hc get --json`.
2. The shape of `terminal.send`'s result and its error kinds. The schema's `SendResult` has
   `turn`, `status`, `started` and `wait`, and the error kinds include blocked, status_mismatch,
   finished, not_found, cancelled, unavailable and config.
3. How `terminal.label` removes a label through the API. Values are strings, and `key=` removes
   one, so removal is expected to send an empty string.
4. Which characters a label key accepts: the dots in `visr.link.`, and `/` in a remote address
   like `vps/t7`. If `/` is refused, encode it and say so in the module doc.
5. That a Claude Code session in a Visr terminal reports a status while it runs, and on macOS
   clears it when Claude exits to the shell.
6. **Windows:** PowerShell does not clear status when the agent exits. Find a rule that never types
   into PowerShell before enabling connect there; for example, also require the foreground program
   not to be the terminal's own shell. Until such a rule is verified, connecting is disabled on
   Windows and a tooltip says why. The graph itself works on both platforms.
7. How a message Visr sends, with no `caller`, looks when it reaches the agent. Adjust the
   "Visr here." opening if the core already tags it.
8. Whether the core tests `if` when it types (after the draft hold) or only when the request
   arrives. If only on arrival, the guard does not cover a status change during the hold. In
   that case say so next to the guard; the shell-inert text still covers it.
9. Whether the core drops a pending send when the client that asked for it goes away (decides
   whether Cancel works while sending; see Sending).
10. That Claude Code reports `done` after a turn and `idle` at startup, as the core's docs imply.

## Delivery

Two pull requests into `dev`, each useful on its own:

1. `feat(app): show a folder's sessions as a graph`: the view, nodes, started lines, opening
   sessions, `toggle_graph`, the folder row button, keyboard navigation, the shortcut rules while
   the graph is open, empty states, and the `ui` tooltip component.
2. `feat(app): connect sessions so one reviews or directs another`: labels, the connect flow and
   sheet, messages, removal and lifetime, and `connect_sessions`.

Each commit builds and passes the checks on its own, and does one thing. For example, the protocol
field, the `app-state` model and the view are separate commits.

## Left to the builder

- Exact node size, gaps and the shape of curves, from `ui` tokens.
- The status cue (icon or word), and which existing roles mark hover and selection.
- The drag threshold, the hit area of a line (at least 24 px, per `AGENTS.md`), and the label
  placement.
- The final wording of the messages and empty states, within the meaning above.
- Whether thin typed helpers in `hc-client` read better than `call`.

## Manual checks for the person

Check in the dark and the light theme, on macOS and on Windows:

1. Open a folder's graph from its row button and with the shortcut. Esc returns to the same pane.
2. With three Claude sessions in a folder, the nodes show their names, status and what each is
   doing. A blocked one stands out.
3. Start a subagent with `hc run --bg` from one session. It appears under it with a dotted line.
4. Drag from one session to another, pick "reviews", read both messages, add an instruction,
   connect. Both chats receive their message, and the dashed line appears.
5. Do the same from the keyboard only, starting from a terminal with `connect_sessions`.
6. Try to connect to a plain shell. It is not allowed, and the tooltip says why.
7. While one session is blocked, Connect is disabled with the reason.
8. Type a draft in the supervised session, then connect. The sheet shows "Sending…" until the
   draft is sent, and the window stays responsive.
9. Remove the line from the right-click menu and with Backspace. The sheet shows both farewells,
   and after Remove line both chats get them.
10. Quit and reopen Visr. The lines are still there.
11. End one session. Its lines disappear and nothing is sent.
12. Turn on reduced motion. Opening and closing the graph is instant.
13. With the graph open, press the close pane and close tab shortcuts. Only the graph closes, and
    every terminal is still alive. Press new tab: the graph closes and the new tab shows.
14. Connect a session that is in `done`. Both messages arrive. Then type one of them by hand into
    a plain shell: it fails as an unknown command and runs nothing.
