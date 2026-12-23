# Notifications: design

Status: approved on 2026-12-23. Lines marked **(call)** are choices made while writing this down,
open to correction.

## Why

A person starts agents and goes on with something else: another project in Visr, or another app. Today
they have to come back and look to learn that an agent finished or is waiting for them. Visr should
tell them, and one click should take them to that terminal.

## What it does

A **notice** is raised when a session

- starts needing a person: its status becomes `blocked` or `error` ("Claude needs you"), or
- finishes its turn: its status goes from working or blocked to `done` ("Claude is done").

Nothing is raised for a terminal that is already in sight.

| Where the person is | Needs you | Done |
| --- | --- | --- |
| In Visr, terminal in sight | nothing | nothing |
| In Visr, terminal not in sight | card, top right, until handled | card, gone after 8 s **(call)** |
| Visr behind or minimized | system notification, and a card waiting on return | system notification |

- **In sight** means drawn in the active tab: not covered by the graph or by another zoomed pane.
  Visr counts as in front while any of its windows, Settings included, is active **(call)**.
- **A click** on either opens that terminal, as a click in the sidebar or the graph does. On a system
  notification it also brings Visr to the front.
- **A notice goes away by itself** when its terminal comes in sight, changes to another status, or
  ends. Its system notification is withdrawn with it.
- **Subagents** raise "needs you" but not "done".
- **Text**: title "Claude needs you" or "Claude is done" (the terminal's name when the program is not a
  known agent), then "folder · session name". The agent's own message is never included, as system
  notifications show on a locked screen **(call)**.
- **At most three cards** show, newest on top. Older ones appear as those go **(call)**.
- **Shortcut** `open_notification` opens the latest notice: `cmd-j` on macOS, `ctrl-shift-j` elsewhere
  **(call)**.
- **Settings → Notifications** has two switches, "When a session needs you" and "When a session is
  done", and a sound to pick, played as it is picked: None, Chime (the default), Ping, Pop, Soft or
  Fanfare. They are saved as `needs_you`, `done` and `sound` under `[notifications]`.

## Limits we accept

- GPUI 0.3 posts system notifications without sound, so Visr plays one of the system's own sounds.
  It is heard in Do Not Disturb too, as Visr can't tell that it is on.
- The system decides the size of its notifications.
- macOS shows them only from `Visr.app`, never from `cargo run`. It asks for permission at the first
  one, so that first notice may be lost behind the question.
- GPUI doesn't report a denied permission, so Settings says where to change it.
- Quitting Visr, which closing its window does, stops the notifications.

## Not included

- The Dock or taskbar counter: GPUI has no API for it, so it needs native code per platform. It gets
  its own change.
- Notices for plain shells whose command ended, and a history of notices.

## Approaches

1. **Cards in the window, and GPUI's own system notifications outside it (chosen).** No new
   dependency. It follows Do Not Disturb and each platform's look. We don't control size or sound.
2. **A floating window of our own.** Any size and look, but it ignores Do Not Disturb and full-screen
   apps, and we would handle displays and stacking ourselves.
3. **System notifications everywhere.** Least code, but it is heavy while the person is already in
   Visr, and nothing would show under `cargo run`.

## To check first on real systems

- That an ad-hoc signed `Visr.app` gets the permission question, and keeps the answer after a rebuild.
- That agents go `working` → `done` directly at the end of a turn. Live sessions showed both states,
  but the change itself was not captured while writing this.
