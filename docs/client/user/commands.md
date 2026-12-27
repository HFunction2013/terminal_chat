# Command Reference

Commands are grouped by usage scenario. Parameter names match the built-in help; `<UPPERCASE>` is required, `[brackets]` are optional. Aliases are given in parentheses after the command. Full parameters can be inspected in-program with `help <command>`.

## Connection & sessions

| Command | Purpose | Main parameters / examples |
| --- | --- | --- |
| `connect` (`conn`) | Connect to the server | `connect [HOST[:PORT]]`, e.g. `connect 127.0.0.1:50051`; in the TUI/GUI, `/connect` with missing connection settings opens the unified form (server, nickname, certificate verification, CA certificate); a refusal by the server's access policy is printed with the server's own reason |
| `disconnect` (`dc`) | Drop the current connection | — |
| `reconnect` (`rc`) | Reconnect to the server | — |
| `restart` | Reload runtime state; `hard` respawns the client process | `restart` reloads aliases/macros/options in-process; `restart hard` exits and relaunches with the original arguments |
| `status` (`away`) | Set away/busy presence; auto-reply to private messages | `status [away\|busy]`, default `away` |
| `ping` | Measure round-trip time to the server | — |
| `whoami` | Show the current username | — |
| `sessions` | Multi-session manager | `sessions list`; `sessions interact <SESSION_ID>` switch; `sessions kill <SESSION_ID>` close |
| `background` (`bg`) | Park the current session in the background, return to the main console. This does **not** leave the frequency: you stay a member, are shown as offline to others, and keep receiving messages | — |
| `foreground` (`fg`) | Bring back to foreground when there is a single session | — |

`status` sets presence; `away` is kept as an alias so older scripts keep working. The round-trip probe used to be called `status`; it is now `ping`, because "status" reads as presence everywhere else.

## Frequencies & member management

| Command | Purpose | Main parameters / examples |
| --- | --- | --- |
| `join_freq` (`jfreq`) | Join a frequency | `join_freq <FREQ_ID> [PASSWORD]` |
| `create_freq` (`cfreq`) | Create a frequency | `create_freq <FREQ_ID> [PASSWORD]`; `-p/--password` sets password interactively; `--max-people <NUM>`; `-n/--no-mod` creates without a moderator |
| `leave_freq` (`lfreq`) | Leave the current frequency | — |
| `freq_info [FREQ]` | Show frequency information | Omit the argument to inspect the current frequency |
| `show active_freqs` (`afreqs`) | List all active frequencies | — |
| `show active_users` (`ausers`) | List online members in the current frequency | — |
| `show moderators` (`mods`) | List moderators of the current frequency | — |
| `op <USER>` | Grant moderator rights | USER is the full `name@ip` identity |
| `deop <USER>` | Revoke moderator rights (the creator cannot be removed) | — |
| `trop <USER>` | Transfer creator rights | — |
| `kick <USER>` | Kick a user from the frequency (moderator) | — |
| `ban <USER>` | Ban a user | — |
| `unban <USER>` | Lift a ban | — |
| `mute <USER>` | Mute a user | `set QUIET true` silences everyone except moderators |
| `unmute <USER>` | Unmute a user | — |

Every moderation action also notifies the user it acts on: `op`, `deop`, `trop`, `kick`, `ban`, `unban`, `mute` and `unmute` push a `[op:…]` / `[deop:…]` / `[trop:…]` / `[kick:…]` / `[ban:…]` / `[unban:…]` / `[mute:…]` / `[unmute:…]` notice to the target on top of the reply the operator gets. `QUIET` is a local option that silences your own incoming pushes; it has no remote target, so there is nothing to notify.
| `disband` | Disband the current frequency | `-f/--force` disbands forcibly with members present |

## Messages & calls

| Command | Purpose | Main parameters / examples |
| --- | --- | --- |
| `msg` | Send a message | `msg [-m message] [USERS...]`; without users, sends to the whole frequency; without a body, opens the multi-line form in the TUI/GUI (or the editor when `PREFER_EXTERNAL_EDITOR` is on or in the REPL) |
| `reply` | Quickly reply to the last private message / call from you | `reply [-m message]`; without a body, opens the same form/editor as `msg` |
| `call <USER>` | Call a user | — |
| `ignore <USER>` | Ignore a user's messages | — |
| `unignore <USER>` | Stop ignoring a user | — |
| `user_info <USER>` | Show user information | — |
| `feedback [body]` | Send a feedback report; opens the editor without a body. In the TUI it asks for confirmation first (the dialog runs `feedback --confirm`), the REPL sends directly. `--confirm` delivers a report staged by a crash, `--cancel` discards it | — |
| `notifications` | Pull pending notifications (message/call/mute/kick/ban) | — |

## Scheduled tasks

| Command | Purpose |
| --- | --- |
| `schedule_msg <TIME> -m <message> [USERS...]` | Send a message on a schedule. TIME: `+30s`/`+5m`/`+2h`/`+1d`, local `HH:MM`, or a raw number of seconds |
| `schedule <TIME> <CMD...>` | Run a command on a schedule (argv form). TIME as above |
| `tasks` | List scheduled tasks |
| `cancel <TASK_ID>` | Cancel a scheduled task |

## Remote files (server directory)

| Command | Purpose | Parameters |
| --- | --- | --- |
| `pwd` | Print the server working directory | — |
| `cd <DIR>` | Change the server directory | — |
| `ls [DIR]` (`dir`) | List the server directory | Directories carry a trailing `/` (`x1/`), files are bare; same convention as `tree` |
| `tree [DIR]` | Show the directory tree | — |
| `mkdir` (`md`) `<DIR>` | Create a directory | — |
| `upload` (`upl`) `<LOCAL_PATH> [REMOTE_PATH]` | Upload a file/directory | — |
| `download` (`dl`) `<REMOTE_PATH> [LOCAL_PATH]` | Download a file/directory | `-r/--recursive` download directories recursively |
| `rm` (`remove`, `del`) `<PATH>` | Delete a remote file/directory | `-r/--recursive`; `del` is the familiar Windows command name |
| `mv` (`move`) `<FROM> <TO>` | Move/rename | — |
| `cp` (`copy`) `<FROM> <TO>` | Copy | — |
| `file_info <FILE>` | Show remote file information | — |
| `checksum <FILE>` | Compute remote file SHA256 (directories unsupported) | — |

### Local directories (your machine)

| Command | Purpose |
| --- | --- |
| `lpwd` | Print the local working directory |
| `lcd [DIR]` | Change the local directory |
| `lls` | List the local current directory |

## Local commands & editor

| Command | Purpose | Parameters |
| --- | --- | --- |
| `shell` (`sh`) `<COMMAND...>` | Run a local shell command on this machine (not remote). stdout/stderr are captured and echoed to the output area by default; a `[finish]` line reports elapsed time and return value | `--tui` inherit the terminal to run an interactive TUI program |
| `editor [FILE]` | Open the editor | `-e/--editor <EDITOR>` choose the editor |
| `route` | Trace the route to the server | — |

## Input routing and temporary options

- A command starts with `/` (the prompt is `>` / `tc>`; the `/` is not part of the prompt): `/ls`, `/reply hi`, `/exit`. Input without a leading `/` is a literal message sent to the whole current frequency while `PREFER_NAKED_COMMANDS` is `false` (default). With `setg PREFER_NAKED_COMMANDS true` bare input is a command too, `/` still starts a command, and a leading `-` is the literal message.
- A line may start with one or more temporary `KEY=value` overrides (`/QUIET=no ls` or `KEY=value command` after `/`): keys are `[A-Za-z_][A-Za-z0-9_]*` (upper-cased), only registered option keys are accepted, the override applies to that one command and is restored afterwards; an unknown key or a prefix with no command after it is an error.
- `msg` / `reply` / `schedule_msg` without message text open a multi-line form in the TUI/GUI when `PREFER_EXTERNAL_EDITOR` is `false`, or the external editor when it is `true` (always the editor in the REPL).

## Configuration options

| Command | Purpose | Parameters |
| --- | --- | --- |
| `set <KEY> <VALUE>` | Set a session option | — |
| `get <KEY>` | Read a session option | — |
| `setg <KEY> [VALUE]` | Set a global option | `-p/--password` read the value as a password |
| `getg <KEY>` | Read a global option | `getg LANGUAGE` prints `LANGUAGE is not set globally` when the key is registered but empty; an unknown key reports `Key … doesn't exist` |
| `unset [KEY]` | Clear a session option | `unset all` clears all session options |
| `unsetg [KEY]` | Clear a global option | `unsetg all` clears all global options |
| `show options` | List registered option keys, current effective value, owner and description | — |
| `show globals` | Show all global variables | — |
| `show locals` | Show all session variables | — |
| `show variables` (`vars`) | Show all variables | — |
| `show plugins` (`namespaces`) | List loaded plugins and their namespaces | — |
| `proxy on` / `proxy off` | Toggle the system proxy | — |
| `clock [human\|raw\|toggle]` | Status-bar timestamp format | Bare `clock` (or `clock toggle`) switches between the readable form and raw epoch seconds; it writes the `TIMESTAMP` option, so `setg TIMESTAMP raw` pins it |

## Aliases & macros

| Command | Purpose |
| --- | --- |
| `create alias <CMD> <ALIAS>` | Create an alias |
| `create macro <MACRO_NAME> [-c <BODY>]` | Create a macro; without a body, open the editor to enter it |
| `run <MACRO_NAME>` | Run a macro |
| `delete alias <ALIAS>` | Delete an alias |
| `delete macro <MACRO_NAME>` | Delete a macro |

## Plugins and package management

### Plugin / namespace loading

| Command | Purpose |
| --- | --- |
| `plugin list` | List loaded plugins |
| `plugin load <PLUGIN>` | Load plugin code; the namespace stays unmounted, so its commands are not routable / completable until `namespace load` |
| `plugin unload <PLUGIN_NAME>` | Unload the plugin completely: run shutdown, remove its commands and all registered entries. The plugin's saved data (`saved_instances/<plugin>/`) is kept, so loading it again restores its state |
| `plugin terminate <PLUGIN_NAME>` | Unload the plugin **and** erase its saved data (`saved_instances/<plugin>/`). `tcpm uninstall` also clears it |
| `namespace list` | List mounted namespaces (`command_name`) |
| `namespace load <NAMESPACE>` | Mount a namespace: load its commands into the routing / command table; idempotent if already mounted |
| `namespace unload <NAMESPACE_NAME>` | Detach a namespace: bare unprefixed command aliases and the active marker are removed; the namespace prefix (`std <command>`) and its prefix/subcommand completion stay available. Plugin code stays loaded |
| `load plugin <PLUGIN>` | **Deprecated.** Use `plugin load`. Load a single plugin by name |
| `load namespace <NAMESPACE>` | **Deprecated.** Use `namespace load`. Resolve by `command_name`, not a text manifest group |
| `unload plugin <PLUGIN_NAME>` | **Deprecated.** Use `plugin unload`. Unload one plugin by name |
| `unload namespace <NAMESPACE_NAME>` | **Deprecated.** Use `namespace unload`. Resolve by `command_name` |

**Views**: a View is a selectable layout (menu, left sidebar, status bar and output area). `ui view switch <View>` switches to it; `ui view list` (`ls`) lists every View — non-removed Views carry `*`, the current one carries `·`, and removed ones carry `-`; filter with `--removed`, `--active` or `--added`. `ui view remove <View...>` (`rm`, `delete`, `del`) hides Views from the list while keeping their definitions; `ui view add <View...>` restores removed Views. `main` is the default View and cannot be removed. `ui component add|remove sidebar|statusbar|notification` toggles the sidebar, status bar and notification badge/right-side bar (the `notification` component is backed by the `SHOW_NOTIFICATION` option). The left sidebar shows a fixed top-level `View` section listing non-removed Views (click to switch; the current entry starts with `·`), and the fixed `UI` menu offers Switch/Remove/Add View with parameter forms. Views and their names complete like other arguments, and their input forms open in both the TUI and the GUI. A single click on a View in the sidebar inserts its name into the input buffer; a double click switches to it. The built-in `files` View is a remote file viewer: it shows the current remote directory and a bounded preview of the last `/view <path>` file, refreshed after each command (run `/connect`, `/ls`, `/cd`, `/view <path>` to browse).

Short aliases for the list/removal verbs: `sessions ls`, `plugin ls`, `namespace ls`, `workspace ls` and `tcpm ls` all mean `list`; `plugin uninstall` / `plugin rm` / `plugin del` / `plugin remove` all mean `plugin unload`; `tcpm rm` / `tcpm del` / `tcpm delete` mean `tcpm uninstall`; `workspace rm` / `workspace remove` mean `workspace delete`; `ui component rm` / `del` mean `ui component remove`; `ui view rm` / `del` / `delete` mean `ui view remove`, and `ui view ls` means `ui view list`. Aliases only affect routing — completion and `help` keep listing the real names.

The sidebar lists loaded plugins. A mounted namespace is shown with a trailing `*` (e.g. `std*`); a loaded-but-unmounted plugin shows its namespace without `*`. `cli-standard` itself is not mounted implicitly: the default `~/.tcclirc` contains `namespace load std`, and a project `./.tcclirc` can add more. Remove that line and `std` stays unmounted until you mount it yourself.

### `tcpm` package manager

| Subcommand | Purpose |
| --- | --- |
| `tcpm install <PLUGIN...>` | Install plugins; `--registry <URL>` pick a source; `-u/--uload` load the namespace on startup; `-l/--local <PATH>` install locally; `-f/--force` overwrite an older version |
| `tcpm uninstall <PLUGIN...>` | Uninstall; `-d/--delete-local-file` also remove the local file |
| `tcpm download <PLUGIN...>` | Download; `-l/--load` load after download; `-u/--use-namespace` load the namespace together after download |
| `tcpm search <keyword>` | Search the registry |
| `tcpm show <PLUGIN>` | Show registry info; `-l/--local` view local storage |
| `tcpm list installed` / `downloaded` / `loaded` / `registry` / `updates` | List plugins filtered by constraint |
| `tcpm update <PLUGIN...>` | Update; `--registry <URL>`; `-r/--reload` reload after update; `-f/--force` overwrite; `standard` refers to the main program |
`status` sets presence; `away` is kept as an alias so older scripts keep working. The round-trip probe used to be called `status`; it is now `ping`, because "status" reads as presence everywhere else.


## Workspace

The `workspace` subcommands: `new`, `rename` (alias `mv`), `delete` (alias `del`), `switch` (alias `sw`/`use`), `list` (alias `ls`), `show` (alias `info`/`get`), `clone` (alias `cp`), `export`, `import`.

```
tc> /workspace new work-project --enter
tc> /workspace switch work-project
tc> /workspace export -o ./work-project.toml
tc> /workspace import ./work-project.toml
```

## User translations

The `translation-cli` plugin lets you override built-in UI text without rebuilding anything.

| Command | Purpose |
| --- | --- |
| `translation path` | Print the dictionary directory (and the single-file dictionary when it exists) |
| `translation list` | List the loaded dictionary files with per-file row counts |
| `translation reload` | Re-read the dictionaries and apply them over the built-in text |
| `translation get <KEY>` | Print every row stored for one key |

Dictionaries are read from two places, in this order:

1. every `*.toml` in `<data dir>/translations/` (name order; `TC_TRANSLATIONS_DIR` moves this directory and then disables the single-file form);
2. `<data dir>/translations.toml` — loaded last, so its rows win over rows with the same key in the directory.

Each file holds an array of `[[entry]]` tables with `key` plus any of `en`, `zh`, `zh-tw`, `ja`. A user row replaces the built-in text for the same key, so a missing translation can be filled and a wrong one corrected. Rows are reported to core with the plugin as owner, so unloading the plugin drops them again and the built-in text comes back. Changes need `translation reload` (or a restart).

## Command history

The REPL, the TUI and the GUI all record the commands you submit into the same `.tcclihistory` file, so history survives a restart and is carried between front ends.

| Command | Purpose |
| --- | --- |
| `history` (or `history list`) | Print the recorded commands as a numbered list; in the TUI it opens a scrollable popup |
| `history <N>` | Print only the last `N` recorded commands; the original line numbers are kept |
| `history search <keyword>` | Print only the entries containing `<keyword>` (case-sensitive substring; multi-word keywords are joined with a single space); the original line numbers are kept |
| `history clear` | Drop the in-memory ring and delete the history file |

Details:

- The file holds one command per line. Blank lines and adjacent duplicates are collapsed; at most 500 entries are kept (the oldest are dropped first).
- `history` (all forms) and `history clear` are never recorded themselves, otherwise `history` would list itself and `history clear` would write a fresh entry into the file it just deleted. A filter that matches nothing prints "No matching commands." rather than an empty list.
- The location, in order of precedence: `$TC_HISTORY_FILE` (full path) → the `HISTORY_FILE` option (`setg HISTORY_FILE <path>`; `~` expands to your home directory, a relative path is anchored at the current working directory) → `<cwd>/terminal_chat/.tcclihistory` when `setg PORTABLE yes` → `$TC_DATA_DIR/.tcclihistory` → `~/.terminal_chat/.tcclihistory` (the platform data directory).
- Changing `HISTORY_FILE` takes effect immediately in all three front ends: the next recorded command goes to the new file, and `history` reads the new file right away (the in-memory list is reloaded when the path changes).
- Recall: `↑`/`↓` in the REPL, `Shift+↑`/`Shift+↓` in the TUI and in the GUI (`↑`/`↓` stay bound to completion there).
- REPL type-ahead: keys typed while a command is still running are buffered instead of discarded. Each complete line is echoed as `tc> /<line>` and run as soon as the command finishes (Ctrl+C during the command still interrupts it); a partial line is dropped into the next prompt as its initial text so you can keep editing it. Backspace, Ctrl+U (clear line) and UTF-8 input are handled; escape sequences such as arrow keys are ignored. The buffer only exists when stdin is a terminal.

## Debug & hidden commands

- `log [on|off|error|info|verbose|silly]`: turn client logging on or off and choose how much it records; `silly`/`verbose` add connection and push traffic, `error` keeps only failures. `logs` still works as an alias.
- `sleep <TIME>`: hidden placeholder command.

- `source <FILE>` — execute commands from an rc-syntax file (relative paths use the process working directory; per-line failures print `file:line: command (message)` and continue).
- `mksource <FILE>` — write the startup rc commands and the current command history to an rc file.

- `setg FEEDBACK <url>` — website feedback endpoint. A report carries system/arch, client version, server version (read from the live `status` channel, `offline` when not connected), build commit@branch, the plugin libraries in the data dir, the endpoint choice and the sanitized tail of the newest log. With `FEEDBACK` set the report goes to the website and is mirrored to the connected server; without it the report goes to the server only, and fails straight away when nothing is connected. In the TUI the report is staged and waits for `feedback --confirm`; a REPL send goes out immediately.
- Crash recall: a panic writes the sanitized crash summary to `feedback_pending.txt` in the state dir and the next start prints one line asking whether to send it — `feedback --confirm` sends, `feedback --cancel` discards.
