# GUI window (`--gui`)

The GUI build opens a normal desktop window instead of taking over the terminal. It is the third front-end of the same client — same commands, plugins and options as the REPL and TUI — and it is laid out **exactly like the TUI**:

```
┌ File  Connection  Workspace  Frequency  Message  …  Help ┐  menu bar
├──────────────┬──────────────────────────────────────────┤
│ 会话 / 成员   │  chat log (pushes + command records)      │  26-cell sidebar + log
├──────────────┴──────────────────────────────────────────┤
│ / type a command                                        │  prompt row
├─────────────────────────────────────────────────────────┤
│ status bar (fragments · dynamic spinner · N badge)      │  status row
└─────────────────────────────────────────────────────────┘
```

Every region is in the same place, in the same order, as the TUI. The difference is the paint layer: each control the TUI draws itself is a native widget here — menus are real menu buttons, the sidebar sections are clickable headers, entries are clickable rows, the prompt is a text field, dialogs are real windows with fields and buttons.

![GUI window with a live conversation](../../images/gui.png)

`history` in the prompt opens the same list as the TUI, as a real window:

![GUI command history window](../../images/gui-history.png)

## Running it

```
tccli --gui            # add --auto-connect to connect to 127.0.0.1:50051 with a random nickname
```

The GUI build ships as `cli/gui/tccli-gui` (`tccli-gui.exe` on Windows) inside the release archive; its plugin folder sits next to the binary as `plugins/`. Build it from source with:

```
cargo build --release -p cli -p cli-standard --features enable-gui
```

If your build has no GUI (plain `tccli`), `--gui` prints `GUI support is not compiled in; rebuild with --features enable-gui` and exits with status 1.

## What each area does

| Area | Content | Native control |
| --- | --- | --- |
| Menu bar | Groups registered by plugins, plus `File → Exit` and the `Help` group; entries whose visibility toggle would be a no-op are hidden | menu buttons with drop-down items |
| Sidebar (26 cells) | Sessions, members and plugins from the registry; the current session is green; `name*` marks a mounted namespace; a `>` gutter marks the row the keyboard is on | section headers that collapse, clickable rows |
| Chat log | Command echoes (`tc> /…`), command output and server pushes, coloured per line kind | scrollable text (monospace) |
| Prompt row | `>` plus the command being typed (commands start with `/`) | single-line text field |
| Completion floater | Candidates for the current word, up to 5 rows, following the highlight | floating list of clickable rows |
| Status bar | Left: the fragments plugins register through the bottom-fragment callback, joined with a pipe separator (click toggles the timestamp). Middle: dynamic notifications with an animated spinner in the remaining space. Right: `N [count]` (`99+` for 100+); click to open/close the notification bar | text row with clickable labels |
| Notification bar | Right-side scrollable bar opened from the `N` badge; each entry has an `X` remove control and at most 3 preview lines with `…` when collapsed; single-click expands/collapses, double-click opens the full message | scrollable list of clickable labels |
| Dialogs | Unified command forms (including Connect: server, nickname, certificate verification, CA certificate), danger confirmation, info | window with all fields visible at once and buttons |

## Keys and mouse

| Input | Effect |
| --- | --- |
| Enter | Run the typed command; in a dialog, advance to the next field (or submit from the last) |
| ↑ / ↓ | Move through the completion list (first `↓` highlights the first candidate, first `↑` the last, then wraps), or through the sidebar while it holds the keyboard |
| Shift+↑ / Shift+↓ | Walk the command history (same ring as the REPL) |
| Tab | Accept the highlighted completion; in a dialog without candidates, focus the next field (`Shift+Tab` previous) |
| Esc | Close the completion floater; in a dialog, cancel |
| Ctrl+Q | Close the window (same as the TUI quit key) |
| Mouse | Click a menu, collapse a sidebar section, click an entry to insert its name (double-click runs its command), click a completion, scroll the log, click the status-bar timestamp or `N` badge, click `X` to remove a notification, single-click to expand/collapse and double-click to open its full text |
| Typing | Always reaches the prompt, even right after a sidebar click |

The sidebar takes the keyboard when you click one of its entries: the clicked row gets the `> ` gutter and green background, ↑/↓ walk the entries and Enter runs the row's command. Typing, clicking the prompt or pressing Esc hands the keyboard back. This is the TUI list cursor, not a separate concept.

`exit`/`quit` typed into the prompt close the window, exactly as they leave the TUI.

## Behaviour shared with the terminal front-ends

- Both front-ends drive the same state machine (`tui::App` + `tui::Wiring` + `App::pump`): commands, completion sources, menu actions, sidebar actions, forms, confirmations and pushes are handled by one implementation, not two.
- The command history is the same `.tcclihistory` file the REPL and the TUI use: `Shift+↑`/`Shift+↓` walk it, `history` lists it, `history <N>` / `history search <keyword>` filter it, `history clear` empties both the ring and the file, and `setg HISTORY_FILE <path>` switches the file on the fly. `↑`/`↓` stay bound to completion, so the two popups never fight over the arrow keys. The first `↓` activates the list on the first candidate rather than skipping it, and the first `↑` activates it on the last candidate; in form dialogs the same arrows highlight candidates inside the focused field.
- Commands are dispatched through the same core router, so aliases, namespaces, forms and every option (`setg LANGUAGE`, `QUIET`, …) behave identically.
- `Tab` (and clicking a completion candidate) inserts the accepted completion plus a trailing space and puts the cursor at the end of the line, ready for the next argument; the same cursor-at-end rule applies after `Shift+↑`/`Shift+↓`, prefill actions and sidebar inserts.
- Startup scripts (`~/.tcclirc`, then `./.tcclirc`) run before the window appears.
- Command output is captured rather than printed to stdout, so a GUI started from a terminal does not scribble over the shell prompt.
- Commands that block on the network run on a worker thread; the window stays responsive.
- `setg LANGUAGE` switches plugin text, menu labels and the sidebar immediately; the status bar and prompt follow on the next frame.
- If you scroll the log up, the window stops following new lines and shows a **Follow latest** button (`gui.follow_latest`) to jump back.

## Fonts and colours

- **CJK text**: the window loads a system CJK font at startup (Microsoft YaHei / SimHei / SimSun / Microsoft JhengHei on Windows, PingFang / Hiragino / STHeiti / Arial Unicode on macOS, Noto Sans CJK / WenQuanYi / Droid Sans Fallback / AR PL UMing on Linux) and appends it as a fallback to both the proportional and the monospace family, so Chinese, Traditional Chinese and Japanese text renders correctly in labels, logs and popups. Set `TC_GUI_FONT=/path/to/font.ttf` (or `.ttc`/`.otf`) to force a specific font file.
- **Contrast**: body text is light grey (`#EBEBEB`), menu/message text is white on hover or focus, and the background is dark (`#121214`, popups, menus and dialogs `#000000`) so grey text never blends into the background.
- **Black popups**: completion list, menu drop-downs and dialogs all use a pure black panel with a thin grey border and bright text.

## Limitations

- Remote file editing still opens your external `EDITOR`; there is no embedded editor pane.
- The GUI needs a working OpenGL driver. On a headless machine use the REPL or TUI instead.
