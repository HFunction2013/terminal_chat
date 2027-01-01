# User Guide

This guide is for everyday users. After reading it you should be able to connect to a server, join a frequency to chat, send and receive files, and manage installed plugins. See [commands.md](commands.md) for the full command parameters, [gui.md](gui.md) for the optional desktop window (`--gui`), [tcpm.md](tcpm.md) for the plugin registry, [shortcuts.md](shortcuts.md) for interface keys, and [logging.md](logging.md) for recording a session to a file.

## Basic concepts

- **Client**: the program running on your machine. It has three front-ends — a command-line **REPL** in the terminal, a full-screen **TUI**, and an optional desktop **GUI** window (`--gui`, see [gui.md](gui.md)). They share the same commands and options; only the interaction style differs. A release build that was compiled without a front-end answers `this frontend is not enabled: <name>` in your language; a debug build still names the cargo feature to rebuild with.
- **Server**: the backend program that relays messages and maintains frequencies and online users; it listens on port `50051` by default.
- **Frequency / freq**: a chat and call channel, similar to a chat room. After joining one you can see the members in that frequency and speak. A frequency can have a password, a member cap, and moderators.
- **User identity**: your full identity in the system is `username@IP` (for example `hfxd@127.0.0.1`). Commands that take a user argument (kick, mute, private message, etc.) usually expect this full identity.
- **Session**: a connection to the server. You can park the current session in the background (`background`) and open a new one, then switch between them with `sessions`. Parking or switching sessions does not leave the frequency; closing the client marks you offline while keeping your frequency membership, and messages that arrive while you are away are delivered when you connect again.
- **Plugin** and **namespace**: commands and features are organized by plugin; each plugin exposes one namespace, its `command_name`. `plugin list` shows loaded plugins; `namespace list` shows loaded namespaces. Plugins keep their own saved data under `<data dir>/saved_instances/<plugin>/`, which survives unloading (`plugin unload`) and restarts; `plugin terminate <plugin>` (or `tcpm uninstall`) erases it. You normally type a command directly (e.g. `connect`); core resolves it to the owning plugin through the loaded global command table. A namespace prefix (e.g. `std connect`) explicitly selects that plugin.
- **Option**: a behavioral setting. Options split into **global options** (`setg`/`getg`, kept across sessions) and **session options** (`set`/`get`, valid only for the current connection). Common built-in options are listed below. A command line may also start with temporary `KEY=value` overrides (e.g. `EDITOR=notepad /editor`, or `KEY=value command` after `/` such as `/EDITOR=notepad editor`), several at once: they apply to that one command only and are restored afterwards; unknown keys are rejected.
- **Input routing**: the prompt is `>` (the REPL shows `tc>`); a leading `/` marks a command and is not part of the prompt (`/connect`, `/ls`, `/exit`). With the default `PREFER_NAKED_COMMANDS false`, input without a leading `/` is a literal message to the whole current frequency. With `PREFER_NAKED_COMMANDS true`, bare input runs a command as well, `/` still marks a command, and a leading `-` marks a literal message.
- **Workspace**: an isolated set of aliases, macros, and local configuration. Use the `workspace` command to create, switch, import, and export one.

### Common built-in options

| Option | Meaning |
| --- | --- |
| `SERVER` | Server address, e.g. `127.0.0.1` |
| `PORT` | Server port, e.g. `50051` |
| `USERNAME` | Login nickname |
| `QUIET` | Set to `true` to silence background pushes and reduce screen noise |
| `PREFER_COMMAND_LINE` | Set to `true` so parameterized commands go straight to the terminal input instead of opening a parameter form |
| `EDITOR` | External editor invoked when composing long messages/macros |
| `PREFER_NAKED_COMMANDS` | Default `false`: bare input is a literal message sent to the whole current frequency; prefix commands with `/` (`/exit`, `/help`, `/ls`). Set to `true` so bare input runs a command too, `/` still marks a command, and a leading `-` is the literal message |
| `PREFER_EXTERNAL_EDITOR` | Default `false`: in the TUI/GUI, `msg`, `reply` and `schedule_msg` without a message body open a scrollable multi-line form (`Enter` inserts a newline, `Ctrl+Enter` submits, `Esc` cancels). Set to `true` to open the external `EDITOR` instead. The REPL has no form and always uses the editor |
| `TIMESTAMP` | Status-bar timestamp format: `human` (default, `2026-12-23 21:04:05`) or `raw` (epoch seconds). `clock` toggles it, and clicking the status bar does the same |
| `SHOW_NOTIFICATION` | Default `true`: in the TUI/GUI show the `N [count]` notification badge, the middle dynamic status messages and the right-side notification bar; `ui component add|remove notification` toggles the same switch |
| `LANGUAGE` | Client interface language: `en-us` (English), `zh-cn` (Simplified Chinese), `zh-tw` (Traditional Chinese) or `ja-jp` (Japanese); set with `setg LANGUAGE ja-jp`. Takes effect without restarting the TUI |
| `HISTORY_FILE` | Path of the command history file, overriding the default `.tcclihistory` location (`setg HISTORY_FILE ~/my.history`); takes effect immediately in the REPL, TUI and GUI. `$TC_HISTORY_FILE` still takes precedence |
| `VERIFY_SERVER_CERTIFICATE` | Default `off`: when set to `on`/`yes`/`true`/`1`, the client requires the server to present a valid X.509 certificate and a signature over the handshake transcript before deriving session keys. Requires the server to configure `[certificate]` in `tcsrvinit.toml` |
| `SERVER_CA_CERTIFICATE` | Optional PEM file with trusted CA certificates for `VERIFY_SERVER_CERTIFICATE`. When unset, the built-in Mozilla root store is used |
| `SERVER_PASSWORD` | Optional shared server password, sent in an encrypted post-handshake authentication frame when the server requests it. Hidden as `******` by `show globals` |

## Startup script (`~/.tcclirc`)

At startup the client reads the lowest-priority defaults from `~/.tcclirc` first and then `./.tcclirc` in the current directory (later files win), loads the configured initial plugin (default `cli-standard`), and runs the two startup scripts in order. Each non-empty line is one command; lines starting with `#` are comments.

The first run creates `~/.tcclirc` with:

```
# default mode = REPL
# Initial plugin = cli-standard
namespace load std
```

The two header directives are order-independent (they may be swapped or placed anywhere in either rc file). `# default mode = REPL|TUI|GUI` selects the front end only when neither `--gui` nor `--tui` was passed on the command line, so the rc setting has the lowest priority and explicit CLI flags win. `# Initial plugin = <plugin>` selects which plugin code is loaded first (hyphens map to the plugin dylib name); it falls back to `cli-standard` when omitted. If both rc files set the same directive, the later file (`./.tcclirc`) wins; an invalid value prints a warning and is ignored, and directive comments are never executed as commands.

The client no longer mounts the `std` namespace implicitly: it is mounted by that line. If you delete the line, `std` commands stay unavailable until you run `namespace load std` yourself — that is the intended way to start with a minimal command set and load only the plugins you want. Every other line is executed as a normal command, one command per line: there is no `\` continuation and `#` only starts a comment at the beginning of a line (a `#` in the middle belongs to the command's arguments). A failing line prints `<file>:<line>: <command> (<message>)` to stderr and startup continues with the next line, so a typo in a project `./.tcclirc` never locks you out of the client.

## Choosing an interface

- **REPL**: type commands directly in the terminal command line. Suited to scripting, keyboard-driven flow, and background operation.
- **TUI**: a full-screen interface with a top menu, the chat log in the middle, a members/sessions/plugins sidebar on the right, and a status bar at the bottom. You can click menus with the mouse or drive it from the keyboard.

Launch without arguments for the REPL; pass `--tui` for the TUI.

## Interface language

Built-in client and server messages ship in four languages:

| Language | Primary code | Acceptable aliases |
| --- | --- | --- |
| English | `en-us` | `en`, `en_US` |
| Simplified Chinese | `zh-cn` | `zh`, `zh-hans`, `zh_CN` |
| Traditional Chinese | `zh-tw` | `zh-hant`, `zh-hk`, `zh-mo`, `zh_HK` |
| Japanese | `ja-jp` | `ja`, `ja_JP` |

**Client (cli).** The active language is resolved in this order:

1. Global option `LANGUAGE` — set it with `setg LANGUAGE zh-tw`, `setg LANGUAGE ja-jp`, `setg LANGUAGE zh-cn` or `setg LANGUAGE en-us`. In the TUI the menu, forms, sidebar and status bar refresh immediately; no restart is needed. The `LANGUAGE` option also appears as a static completion candidate alongside the three other codes.
2. Environment variables, in GNU priority order `LANGUAGE` → `LC_ALL` → `LC_MESSAGES` → `LANG`. A value may be a `:`-separated priority list; the first non-empty segment wins. Each segment is normalized before matching: lowercased, `_` changed to `-`, and any `.UTF-8` / `@euro` encoding or modifier suffix stripped (so `zh_CN.UTF-8`, `zh-hant@euro` are recognized).
3. On Windows, when no POSIX locale variable is set, the system preferred UI language is used.
4. If nothing matches, English is the default.

**Server (srv).** Server-pushed response messages follow the server process's own locale only: `LANGUAGE`/`LC_ALL`/`LC_MESSAGES`/`LANG`, falling back to English. Language codes use the `xx-xx` form on both sides: `en-us`, `zh-cn`, `zh-tw`, `ja-jp` (the short `ja` is still accepted as an alias). The client does not send its language to the server, and the handshake protocol is unchanged.

**Missing translations.** A few strings may still lack a translation in a given language. They fall back automatically along the chain below; you should not see a broken or missing message:

| Active language | Fallback order |
| --- | --- |
| Japanese (`ja-jp`) | Japanese → Traditional Chinese → Simplified Chinese → English |
| Traditional Chinese (`zh-tw`) | Traditional Chinese → Simplified Chinese → English |
| Simplified Chinese (`zh-cn`) | Simplified Chinese → English |
| English (`en-us`) | English |

Command names, option keys, paths, identifiers, plugin/namespace names and server console logs stay in English; only human-readable labels and messages are translated. Command descriptions and argument help follow the client language; clap's own `Usage:` / error lines and the help text embedded in shell completion scripts remain English.


## Five-step walkthrough

### 1. Configure the connection

```
tc> /setg SERVER 127.0.0.1
tc> /setg PORT 50051
tc> /setg USERNAME hfxd
```

`setg` writes a global option that persists across restarts. You can also pass the address directly after `connect`: `connect 127.0.0.1:50051`.

### 2. Connect

```
tc> /connect
Connect: success welcome, hfxd@127.0.0.1.
```

If `SERVER` or `USERNAME` is unset, `/connect` (and the TUI/GUI **Connection → Connect** menu item) opens one form containing all connection fields at once: `Server [host:port]`, `Nickname`, `Verify certificate [on/off]`, `CA certificate file` and `Server password`. Fill or edit any field and submit; the client writes the corresponding `SERVER`/`PORT`/`USERNAME`/`VERIFY_SERVER_CERTIFICATE`/`SERVER_CA_CERTIFICATE`/`SERVER_PASSWORD` options and then connects. The password field is masked as you type and is sent only over the encrypted session when the server advertises `password_required`.

Use `disconnect` to drop the current connection, `reconnect` to re-establish it after a drop, and `status` to test reachability.

### 3. Join or create a frequency

```
tc> /join_freq general
tc> /create_freq dev --max-people 20
```

- `join_freq <frequency>`: join an existing frequency; add the password argument if it has one.
- `create_freq <frequency>`: create a frequency. `-p/--password` sets a password interactively, `--max-people` sets the member cap, `-n/--no-mod` creates it without a moderator.
- `leave_freq` leaves the current frequency; `freq_info` shows frequency details.

### 4. Send messages

```
tc> /msg hello everyone
tc> /reply agreed
tc> /call alice@192.168.1.10
```

- `msg [message] [users...]`: send a message. Without users it goes to everyone in the current frequency; without a message body it opens the editor.
- `reply`: quickly reply to the last person who spoke to you.
- `call <user>`: call a user.
- Scheduled speech: `schedule_msg +5m remind everyone about the meeting later`; scheduled command: `schedule +10s status`; use `tasks` to list scheduled tasks and `cancel <task-id>` to cancel one.

### 5. Transfer files

```
tc> /upload ./notes.txt /notes.txt
tc> /download /notes.txt ./
tc> /ls
tc> /tree
```

Remote file operations (`cd`/`pwd`/`ls`/`mkdir`/`rm`/`mv`/`cp`, etc.) act on the server's current directory; local directories use `lls`/`lcd`/`lpwd`.

## Managing plugins

```
tc> /plugin list              # loaded plugins
tc> /plugin load <plugin>
tc> /plugin unload <plugin>
tc> /tcpm install <plugin>    # install from the registry
tc> /tcpm search <keyword>
tc> /tcpm list installed
```

`tcpm` (Terminal Chat Package Manager) handles plugin search, install, download, update, and uninstall. See the [plugins and package manager section](commands.md#plugins-and-package-management) in commands.md.

## Running a server

To deploy or operate the backend yourself, see the [server user guide](../../server/user/README.md): startup and port configuration, the persisted file store and 14-day garbage collection, runtime session/frequency state, and how moderation actions are enforced. [Configuration](../../server/user/configuration.md) and [operations](../../server/user/operations.md) go deeper on environment variables and log files.

## Getting help

- Type `help` inside the command line; in the TUI, open the help popup from the top menu.
- List available option keys: `show options`; inspect current variable values: `show variables`.
- List online members, moderators, and frequencies: `show active_users`, `show moderators`, `show active_freqs`.

## Portable mode

Set `setg PORTABLE yes` to keep the client data directory (logs, rc, translations, plugins, workspaces) under `./terminal_chat/` in the current working directory instead of `~/.terminal_chat/`. Default is `no`. The server's `data_dir = "portable"` resolves to a `terminal_chat` folder next to the server executable and ignores `TC_SRV_DATA_DIR`; `non_portable` (default) honors a non-empty `TC_SRV_DATA_DIR`.

## Startup rc file

The default rc file starts with `# default mode = REPL` and `# Initial plugin = cli-standard` (in either order) followed by `namespace load std`; without a `namespace load` entry no plugin is mounted. The header directives are lowest-priority defaults: explicit `--gui`/`--tui` flags override `# default mode`, `./.tcclirc` overrides `~/.tcclirc`, and the built-in fallbacks are REPL and `cli-standard`. `#If <expr>` gates the next command or brace block. Expressions combine the atoms `mode=repl`, `mode=tui`, `mode=gui` and `mode=ui` (`ui` matches the TUI and the GUI together) with the operators `Not`, `And`, `Xor`, `Or` and parentheses; everything is case-sensitive (`Not`, `And`, `Xor`, `Or`, lowercase `mode` and lowercase mode names). Precedence is `Not` > `And` > `Xor` > `Or`, and binary operators are left-associative. A malformed expression prints a `file:line` warning and skips the gated command. `{ ... }` groups commands (multi-line blocks open and close on their own lines). Release archives include this default `.tcclirc`.

## Project links

- Source and releases: <https://github.com/HFunction2013/terminal_chat>
- Website (product intro, docs mirror, downloads): <https://github.com/HFunction2013/terminal-chat-web> — a small PHP site; deploy the repository root behind any PHP-capable web server and set the feedback endpoint with `setg FEEDBACK <url>/feedback.php`.
