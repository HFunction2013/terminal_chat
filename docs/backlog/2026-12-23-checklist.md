# Backlog sweep — 2026-12-23 handwritten checklist

Transcribed from the four handwritten note pages. Each item below is tracked by a
grouped GitHub issue; decisions that still need a product call are recorded in
`docs/deferred-decisions.md`.

Front-end terms used below: **REPL**, **TUI**, **GUI**. "UI mode" means TUI or GUI.

## A. Notification system (concept: Notification)

> Note: throughout this section, "the sidebar" means the **new right-side message
> bar**, not the existing left sidebar.

1. Notifications are split into **static** and **dynamic**.
2. Static notifications exist in every front end; dynamic notifications are UI-only.
3. Notification is a cli-core concept (the `!!`-prefixed style text lives in core);
   core also adds the leading double-bang marker.
4. In REPL, notification semantics stay the same; dynamic notifications only reach
   the user as their final static form (see item 18).
5. In UI mode, a static notification is printed **and** pushed onto the notification stack.
6. In UI mode the right end of the status bar shows an `N` button followed by a
   bracketed count of messages in the notification stack; 100+ shows `99+`.
7. Clicking the `N` button opens the right-side notification bar; this bar is a
   `notification` component that `ui component` can add/remove.
8. Each entry in the bar has an `X` button on its left to remove that message.
9. One entry renders at most 3 lines, then an ellipsis.
10. The right-side bar must be scrollable.
11. An ellipsized message can be single-clicked to expand/collapse; double-click
    opens the full message.
12. Items 5–11 describe how static messages are handled in UI mode.
13. A dynamic message is one that updates itself over time (event-driven refresh).
14. Dynamic messages also appear in the remaining middle space of the status bar,
    without pushing the left/right fixed items; if there is not enough room the text
    is ellipsized (space split evenly between the dynamic messages).
15. Every dynamic message, wherever it renders, starts with a "in progress" spinner
    made from large glyphs, in the style of the spinner gh CLI shows during a network request.
16. A dynamic message can become static: when the dynamic task finishes it is
    converted to a static notification.
17. Dynamic messages are not printed to the user while still dynamic; only their
    final static form is printed.
18. REPL can use dynamic messages too, but the intermediate dynamic steps are not
    shown; only the final static message appears.
19. User messages and similar events also go through the notification system.
20. Upload/download progress shows as a dynamic message, e.g. `Downloading... (92.3%)`.

## B. View system (concept: View)

1. A View comprises: the **menu**, the **left sidebar**, the **status bar**, and the
   **original output area**.
2. Plugins can register a View, or "attach" to someone else's View.
3. Plugins may modify these four areas, but some are fixed:
   - The menu's `File` and `About` entries are fixed; the `UI` menu entry is fixed too.
   - The left sidebar has a fixed top-level item `View` listing all Views as children;
     single/double click selects; only non-removed Views show; the current View has a
     centered dot marker in front.
   - The status bar controls discussed here are the left-side ones; dynamic messages
     and the leading `N` badge button are excluded; the prompt area cannot be controlled.
   - The output area is not limited to plain output: plugins may register arbitrary
     components in their own space there.
4. "Attaching to a View" means modifying that View.
5. Commands:
   - `ui view switch <View>`
   - `ui view list` (`ls`) — lists every View including removed ones; non-removed
     carry an `*` marker; the current one carries the centered dot.
   - `ui view remove` (`rm`, `delete`, `del`) `<View...>`
   - `ui view add` `<View...>` — `remove` means hidden from the list but still kept;
     `add` brings a removed one back.
6. Views carry completion + form; `add` completes against already-removed Views.
7. `cli-standard` registers its current layout as the View named `main`.
8. The fixed `UI` menu has sub-items: (8.1) switch view (mirroring Microsoft Edit),
   (8.2) remove view, (8.3) add view.
9. Do **not** put all UI logic (GUI+TUI) in one crate. The GUI calls the same API the
   TUI registers against, so a View author writes one code path that works on both;
   View authors may only register components shared by TUI and GUI.
10. `ui view list` supports `--removed`, `--active`, `--added` filters.
11. A new View is backed by a remote file system: its contents carry out vendor file
    operations.

## C. savedInstance persistence (concept: savedInstance)

1. Both cli and srv expose an interface for persisting data.
2. Persisted data is stored **per plugin**; it is deleted when the plugin is
   **terminated** (the `plugin terminate`/uninstall path, not `unload`).
3. Storage lives under the data directory's `saved_instances/` folder (respecting
   PORTABLE); each plugin gets one folder (or file, whichever fits).
4. What each side stores:
   - cli-standard: received history, macros, etc.
   - server: frequency info, file index, and other state that must survive.
   - Items already kept in `.tcclirc` (alias, options, etc.) do not need to be saved.
5. Information must survive a restart of either the server or the client.
6. Closing the client does **not** count as leaving a frequency; switching sessions
   does not either. The user is only marked `offline` and stays in the frequency.
7. When the client disconnects with pending messages, the server keeps them in the
   savedInstance and pushes them on the next connect.

> Implemented in #208: `tc-common` saved-instance helpers; `cli-core`/`srv-core` hooks;
> `plugin terminate` (+ `tcpm uninstall`) clear the plugin folder while `unload` keeps it;
> `cli-standard` saves received messages and macros; `srv-standard` saves state + backlog +
> VFS index and replays the backlog on reconnect; closing/switching sessions never leaves a
> frequency (only `offline`).

## D. Command input / editor options

### D.1 `PREFER_NAKED_COMMANDS`
1. Global option, default off.
2. `/` is the command prefix in all modes (prompt is `>` / REPL `tc>`). When
   `PREFER_NAKED_COMMANDS` is on, input without a leading slash is treated as a
   command, `/` still marks a command, and a leading dash marks the literal
   text message. When off (default), bare input is a literal message and `/`
   marks a command (built-ins included).
3. REPL sends naked input to the initial plugin; UI sends it to the current View.
   For cli-standard's main View (and itself), the default action sends to the whole
   current frequency; when on, behavior matches today.

### D.2 Inline `option=value` prefix
Shell-style: a command line may set temporary options before the command, e.g.
`EDITOR=notepad editor`; several such pairs may appear at once. Keys are
`[A-Za-z_][A-Za-z0-9_]*` normalized to upper case, the override lasts for that one
command and is restored afterwards; unknown keys are rejected and a prefix with no
command following it is an error.

### D.3 `PREFER_EXTERNAL_EDITOR`
Global option, default off. On = behaves as today. Off = every place that can carry
multi-line text goes into a form with a scrollable multi-line text input where Enter
inserts a newline. Implemented with `ui_field_kind::MULTILINE` (11) for the message
fields of `msg`, `reply` and `schedule_msg`; Ctrl+Enter submits, Esc cancels. The
REPL has no form surface and keeps using the external editor.

## E. Other fixes

1. Add an icon to the packaged executables (fall back to skipping it if the OS
   cannot use it). Icon asset: a macOS terminal-style icon with a white chat mark —
   **asset to be supplied by the user**.
2. The server prints its own build info on startup, in the same format as the cli.
3. Add a test confirming hooks also work on the cli-first (REPL) path.
4. Ensure all shared UI-related code lives in the appropriate shared crate (see B.9).
5. If packaged release docs reference images, those images must be packaged too.
6. The prompt area in all three front ends supports `Ctrl+Z` and `Ctrl+Y` (undo/redo).
7. A failed connection and a failed frequency join must not update the status bar.
8. Check whether the Ban-related strings are missing their `ja-jp` translation.
9. Moderation operations must notify the operated target: e.g. `op`, `deop`, `mute`,
   `set QUIET`, and similar actions currently do not notify the acted-on user.
10. Remove the unused `sound` indicator from the status bar.
11. The status bar timestamp is clickable to toggle between raw timestamp and the
    human-readable form.
12. `ui component` can also operate the menu bar.
13. The triggered preview release should be published as a pre-release.
14. GUI should show a root completion popup like the TUI even without drag targets.
15. Release (end-user) builds that lack the CLI/TUI feature show a plain localized
    `this frontend is not enabled`; debug builds keep the original developer hint.
16. The prompts in item 15 (and similar cli prompts) are translated via the existing
    `_internal` dictionary.
17. Confirm the left sidebar is scrollable.
18. Commands run on a separate thread.
19. All `remove` commands take aliases `rm`, `delete`, `del`; all `list` commands take
    alias `ls`.
