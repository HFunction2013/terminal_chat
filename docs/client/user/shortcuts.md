# Interface & Shortcuts

## TUI layout

After entering the TUI (`cargo run -p cli -- --tui`), the interface is split into:

- **Top menu bar**: menu items registered by plugins, grouped together. Click with the mouse, or expand a group with a keyboard shortcut.
- **Chat log**: shows results of commands you actively run, plus messages and call notifications pushed by the server. Background auto-refresh of member/session/plugin lists only updates the sidebar on the right; it does not flood this area.
- **Right sidebar**: collapsible sections such as `Sessions`, `Members`, and `Plugins`. Click a section title to collapse/expand it.
- **Bottom status bar**: shows the current user, frequency, timestamp and other fragments (registered by plugins). Clicking the row toggles the timestamp between the readable form and raw epoch seconds (same as `clock`), except on the right-end `N [count]` badge: clicking that opens/closes the right-side notification bar. Dynamic notifications (such as upload/download progress) appear in the middle remaining space of the status bar with an animated spinner `⠋` and never push the left/right items; they are not printed while running. Static notifications are printed in the chat log and pushed onto the notification stack. The `sound`/`quiet` indicator was removed; `QUIET` still silences pushes without a status-bar label.
- **Right-side notification bar**: opened from the `N` badge; scrollable. Each entry has an `X` on the left to remove it, renders at most 3 lines (collapsed with `…`), single-click an ellipsized entry to expand/collapse, and double-click to open the full text. Hide/restore the whole notification UI with `ui component remove|add notification` or `setg SHOW_NOTIFICATION no|yes`.
- **Input box**: at the bottom; the prompt is `>` and commands start with `/` (`/ls`, `/exit`). Press Enter to submit. With the default `PREFER_NAKED_COMMANDS false`, bare text is sent as a message to the whole current frequency; with `true`, bare text runs a command too, `/` still marks a command, and a leading `-` marks a message. A line may also start with temporary `KEY=value` overrides (`/QUIET=no ls`).

## Keyboard shortcuts (TUI)

| Key | Action |
| --- | --- |
| `Enter` | Run the command in the input box; accept the highlighted candidate when the completion popup is active; confirm in a popup |
| `Tab` | Accept the highlighted completion candidate and fill it into the input box |
| `↑` / `↓` | Move between completion candidates only: the first `↓` highlights the first candidate, the first `↑` highlights the last, and repeated presses wrap around |
| `Shift+↑` / `Shift+↓` | Walk the command history |
| `Esc` | Close the current popup / overlay |
| `F10` | Open the top menu |
| `Alt+mnemonic` | Open the matching menu (the underlined letter marked on the menu item) |
| `Ctrl+Z` / `Ctrl+Y` | Undo / redo the last edit in the input box |
| `Ctrl+C` | Interrupt a running background command; does not exit when no command is running |
| `Ctrl+Q` | Exit the TUI |
| `PgUp` | Scroll the chat log up one page |

![TUI: menu bar, sidebar, chat log, prompt and status bar](../../images/tui.png)

`history` opens the recorded commands in a popup; `Esc` or the `Close` button dismisses it:

![TUI command history popup](../../images/tui-history.png)

## Mouse operations (TUI)
- **Menu**: click a menu item to trigger its action directly (run the command line or open the parameter form).
- **Sidebar entry**: double-click (or press `Enter` on the entry) to append its name to the end of the main input box, separated by a space.
- **Sidebar title**: click to collapse / expand the section.
- **Popup button**: click to activate; with focus on a button, `Enter` confirms, `Esc` cancels.
- **Notification badge (`N [n]`)**: click to open or close the right-side notification bar.
- **Notification entry**: click `X` to remove it; single-click an ellipsized entry to expand/collapse; double-click to open the full message. Scroll with the mouse wheel over the bar.

## Form popups

Parameterized commands open a unified parameter form when you are not in command-line preference mode. Every field is shown in the same dialog:

- All fields are visible and editable in one popup; commands without a hand-written form get an automatic form from their `commands.yaml` arguments (value-taking positionals and `--option` flags; boolean `set_true` flags are not fields). Multi-word commands such as `ui component remove` open when typed without trailing arguments.
- `Enter` advances to the next field (or submits from the last field); a missing required field keeps the dialog open and focuses that field. `Esc` cancels.
- `↑` / `↓` highlight completion candidates inside the focused field (the first `↓` selects the first candidate, the first `↑` selects the last, then both cycle with the highlight visible).
- `Tab` accepts the highlighted completion when candidates are open, otherwise moves focus to the next field; `Shift+Tab` moves to the previous field. Click a field to focus it directly.
- Fields marked secret (password) do not echo input.
- The `connect` form (opened by `/connect` when connection settings are incomplete, or the Connection menu item) shows server, nickname, certificate verification and CA certificate in one dialog, prefilled from the current options; `VERIFY_SERVER_CERTIFICATE` defaults to `off`.
- A multi-line field (`msg`/`reply`/`schedule_msg` without a message body while `PREFER_EXTERNAL_EDITOR` is `false`) is a scrollable text box: `Enter` inserts a newline, `Ctrl+Enter` advances/submits, `Esc` cancels, `Tab`/`Shift+Tab` move focus. Set `setg PREFER_EXTERNAL_EDITOR true` to use the external editor instead.
- To run such commands directly on the terminal command line instead, set `setg PREFER_COMMAND_LINE true`.

## REPL interface

Launch without `--tui` for the REPL command line:

- `↑` / `↓`: recall command history (also `history` to list it, `history <N>` for the last N entries, `history search <keyword>` to filter, `history clear` to wipe it).
- `Ctrl+Z` / `Ctrl+Y`: undo / redo the last edit of the line you are typing. Undo is multi-level; redo restores one undone step at a time (the line as it was right before that undo).
- `Tab`: trigger completion for commands, subcommands, and arguments (member names, plugin names, namespaces, remote paths, etc.; candidates come from the current sidebar snapshot and registered options).
- Press Enter after typing a command to run it; commands run one at a time, and the prompt comes back when the running command finishes, so its output never interleaves with the line you are typing.
- Input routing matches the TUI: the prompt is `tc>`, commands start with `/`, and with the default `PREFER_NAKED_COMMANDS false` bare text is sent as a message to the whole current frequency. With `true`, bare text runs a command too, `/` still marks a command, and a leading `-` marks a message; `KEY=value` prefixes set temporary options for that one command. The REPL has no form surface, so `msg`/`reply` without a body still open the external editor.
- Keys typed while a command is still running are not lost: they are queued, complete lines are echoed as `tc> /…` and run as soon as the command finishes, and a half-typed line is pre-filled into the next prompt for editing (Backspace and Ctrl+U work while typing ahead; Ctrl+C still interrupts the running command).
- Notifications keep their REPL semantics: static notifications print with their `!!` marker, and dynamic notifications (such as upload/download progress) never print intermediate steps — only the final static form appears.

![REPL: four clients on one frequency](../../images/repl.png)

## GUI window

`--gui` (feature `enable-gui`) opens the same layout as the window version of this screen. Keys are the TUI keys — `Shift+↑`/`Shift+↓` for history, `↑`/`↓` for completion, `Tab`, `Enter`, `Esc`, `Ctrl+Q` — plus the mouse: click a menu, a sidebar section, an entry or a completion candidate. `Tab` (or clicking a candidate) inserts the accepted completion followed by a space and leaves the cursor at the end of the line.

![GUI window with a live conversation](../../images/gui.png)

## Quick reference

- Open help: the Help group in the menu, or `help` on the command line.
- List online members: `show active_users`; list frequencies: `show active_freqs`.
- Interrupt a stuck background command: `Ctrl+C`.
- Exit: `Ctrl+Q` in the TUI; exit the shell to leave the REPL.
