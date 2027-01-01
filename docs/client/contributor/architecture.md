# Architecture

This document explains how the pieces fit together: layering, the FFI boundary, dynamic loading, the wire protocol, the client event loop and state snapshots, server-side routing, and how hook types are generated.

## 1. Layering

```
┌──────────────────────────── cli host (binary) ────────────────────────────┐
│  REPL (rustyline) / TUI (edit-tui)  ·  input loop  ·  command dispatch       │
└─────────────── loads ────────────────────────────────┬────────────────────┘
                                                          │ libloading
┌──────────────────────── cli-core (cdylib) ─────────────▼───────────────────┐
│  registries (plugins / options / menus / forms / sidebar / bottom)          │
│  state (options, freq, aliases, macros) · push queue · terminal hooks       │
└─────────────── calls hooks ───────────────────────────┬────────────────────┘
                                                          │ C ABI
┌──────────────────────── client plugins (cdylib) ───────▼───────────────────┐
│  cli-standard · example …                                        │
└───────────────────────────────────────────────────────────────────────────┘
```

The server side mirrors this with `srv` host, `srv-core` cdylib, and server plugins.

- **Host** owns the terminal or socket lifecycle, parses raw input, and dispatches commands/packets. It knows nothing about any plugin's concrete menu labels, sidebar sections, or status-bar text.
- **Core** owns the registries and shared state, exposes registration primitives and query hooks, and routes hooks through the Before/On/After chain.
- **Plugin** contributes commands, UI registration, and business rules. It calls core hooks during `on_init_plugin` and answers later through `run_command` (cli) or a channel handler (srv).

### 1.1 Front-end ownership boundary (#213)

The core stays free of any concrete toolkit: `cli-core` holds only the shared registration API, snapshots, and state (options, freq, aliases, macros, push queue, terminal hooks, frontend gate). Toolkit-specific rendering lives in the host: TUI code under `crates/cli/src/tui/` (module pieces included from `mod.rs`), GUI code under `crates/cli/src/gui/` (with shared pure helpers in `gui_view.rs`). `cli-core` must not reference `egui`, `crossterm`/raw terminal state, or the alternate screen. A plugin therefore registers one component through the shared core API; the TUI and GUI reach the same registration, each through their own module. The REPL and TUI each bind their own suspend/resume hook pair on startup; re-registering replaces the previous pair (`terminal_hooks::tests::repl_reregistration_replaces_previous_hook_pair`).

## 2. Dynamic loading and handle lifetimes

- The host locates its core library with `which_dylib` and opens it once through `libloading`. The core handle is held in a `OnceLock<Library>` for the process lifetime.
- A plugin cdylib is located by `dylib_name` in this order: `<exe dir>/plugins`, `<exe dir>`, `<$TC_DATA_DIR>/plugins` (skipped when unset), then the default `which_dylib` locations. The server core uses the same order. Release archives ship the standard plugins under `plugins/`. It is opened, and its `get_plugin_metadata` / `on_init_plugin` symbols are resolved. The host passes the core library path inside `HostMetadata`; the plugin opens the same core and resolves its own hook symbols.
- The plugin's `Arc<Library>` handle is stored in `PLUGIN_LIBS` and kept for the process lifetime. This matters on Windows, where each `LoadLibrary` returns a fresh handle; reloading by path would re-run the plugin's `static` initializers and lose in-process state. The same stored handle is reused for every later `run_command`.
- Libraries are not `dlclose`d while executing. After a registry entry is removed the command stops working; the handle is released when the process exits.
- Version compatibility: `min_host_version` / `max_host_version` are checked with dotted numeric comparison before `on_init_plugin`; a mismatch returns a nonzero exit code.

## 3. FFI boundary

Cross-boundary data follows `safer-ffi` rules:

- Structures are `#[derive_ReprC] #[repr(C)]`. Under the current `safer-ffi` version a ReprC struct **cannot embed a `Vec`** (`String` is opaque). Complex lists travel as flat record lines through `Out<'_, Vec<String>>`.
- Strings are `safer_ffi::String`; numbers are passed by reference (`&i32`, `&u64`); output parameters are `Out<'_, T>` written by the callee.
- Optionals use `TaggedOption::Some(v)` / `TaggedOption::None`; Rust references, boxes, or `Vec`s never cross the boundary directly.
- The core exposes `Result { code: i32, message: String }`; plugins return `PluginResult { success: i32, exit_code: i32, msg: TaggedOption<String> }`.

## 4. Hook type generation

`cli-core-types/build.rs` parses every `cli-core` source file and scans functions annotated with `#[register_hook]`. For each one it generates, into `OUT_DIR/fn_type.rs`:

1. The direct function-pointer type, e.g. `GetGlobalOptionFn = extern "C" fn(&String, Out<TaggedOption<String>>) -> Result`.
2. Before/On/After hook-chain types (`Before<Name>FnHook`, `On<Name>FnHook`, `After<Name>FnHook`) and their register functions, plus a `Clear<Name>HooksFn` clear hook.
3. The registration function types.

`cli-core-types/lib.rs` `include!`s that generated file. On the plugin side, `cli-core-macros`'s `load_core_symbols!(lib, register_option, …)` resolves each snake_case symbol and binds it to a local variable whose type is the matching `PascalCaseFn` from `cli_core_types`.

## 5. Wire protocol

No gRPC/tonic. The protocol is a custom frame with prost-encoded payloads, implemented once in the shared crate `crates/net-frame` and used by both hosts. Neither side keeps a second frame implementation, and plugins never receive a bare `TcpStream`, so they cannot bypass encryption when sending.

The **client transport lives in `cli-core`** (`network.rs`): connect, handshake, key installation, the background reader, request/response matching by `seq`, and the push subscription. A plugin calls `server_request(channel, payload_b64)` and receives response bytes; it never sees a socket or a key. The **server fan-out lives in `srv-core`** (`pusher.rs`): `tc_srv_pusher_push` / `tc_srv_pusher_broadcast` / `tc_srv_pusher_online` accept already-encoded frames, so broadcasting is a core primitive while content stays a plugin concern.

- **Frame**: 1-byte frame type, then a `u32` big-endian length prefix, then the payload. Frame types: `1` = `Packet`, `2` = `ConnectRequest`, `3` = `ConnectResponse`, `4` = `DisconnectRequest`, `5` = `DisconnectResponse`, `6` = `ServerShutdown` (a `DisconnectResponse` carrying the shutdown message).
- **Handshake (plaintext)**: client sends `ConnectRequest` carrying an ephemeral X25519 public key in `ecdh_pubkey`; the server answers with `ConnectResponse` carrying its own `ecdh_pubkey`. When the server configures `[certificate]`, the response also carries the leaf X.509 certificate, intermediate chain, and a private-key signature over `certificate_transcript(client_pub, server_pub)`.
- **Key schedule**: both sides run X25519 ECDH, then HKDF-SHA256 with `salt = client_pub || server_pub` and `info = terminal_chat/aes-256-gcm/c2s` and `.../s2c`. The two derivations produce direction-isolated 32-byte keys: the client encrypts with `c2s` and decrypts with `s2c`, the server the other way round. A non-32-byte peer key or an all-zero shared secret (low-order point) is rejected.
- **Encryption**: every frame after the handshake is AES-256-GCM. The 12-byte nonce is random per frame and the frame type byte is the AAD, so a flipped type byte fails authentication. Wire layout of an encrypted payload is `nonce(12) || ciphertext || tag(16)`.
- **Enforcement**: encryption lives in the frame reader/writer inside `net-frame`, not at the call sites. Writing a data frame without an installed cipher fails before a single byte is written; a handshake frame on an already-encrypted connection is rejected; reading a data frame with no key, or failing authentication, is an error. `TcpFramed` bundles the socket with its read/write ciphers and only exposes `read_frame`/`write_frame`.
- **Certificate verification (#219)**: `VERIFY_SERVER_CERTIFICATE` (global option, default `off`) makes the client require and verify the server certificate chain, host name/IP SAN, and handshake signature before installing session keys; `SERVER_CA_CERTIFICATE` supplies a custom PEM trust bundle, otherwise the compiled-in Mozilla roots are used. With the option off, certificate fields are ignored for backwards compatibility. The handshake itself remains plaintext, so connection metadata and the certificate are observable on the wire; without verification an active man-in-the-middle can still substitute keys.
- **Optional server password (#243)**: `[access].password` in `tcsrvinit.toml` makes `ConnectResponse.password_required` true. After session keys are installed, the client sends `AUTH_REQUEST` with a `ConnectAuthRequest`, the server validates it with a constant-time comparison and replies with `AUTH_RESPONSE` (`ConnectAuthResponse`), and only then registers the session and starts the frame loop. Clients send the password from `SERVER_PASSWORD`; servers without a password keep the old flow, and the password never appears in plaintext handshake frames.
- **Data**: both sides exchange `models.packet.Packet`:

  ```
  Packet { channel: String, sender: String, payload: String, timestamp: u64, seq: u64 }
  ```

  The business message is prost-encoded and base64-encoded into `payload`. The server normalizes `sender` to `user@ip`.
- **Routing**: `srv-core`'s `on_recieve_packet` reads `packet.channel`, looks up the registered `ChannelHandlerFn`, and calls it with the borrowed packet. The handler decodes the request, processes it, and returns a `PacketResult { handled, code, message, payload }` with the base64-encoded response.
- **Disconnect**: client sends `DisconnectRequest`; server replies and closes the session.
- **Server shutdown**: on `SIGINT`/`SIGTERM` the server stops accepting, sends a `ServerShutdown` frame to every connected client (bounded by a short write timeout so a half-open peer cannot stall it), closes the sockets, and waits up to three seconds for sessions to drain. The client's background reader shows the notice as a friendly push message and reuses it as the error text for any request that was in flight, instead of surfacing a generic closed-connection error.
- Standard message schemas live in `crates/protos/standard-protos/proto/**/*.proto`; `standard-protos/build.rs` compiles them with a vendored protoc so CI needs no system install. A plugin that introduces its own `.proto` package puts it in a dedicated `crates/protos/<plugin>-protos/` crate, mirroring `standard-protos`.

## 6. Client event loop and state

### Startup sequence

1. Resolve and load `cli-core`; resolve the symbols the host needs (`run_command`, plugin listing/loading/mounting, push drain, options, i18n).
2. Read the lowest-priority rc header defaults first (writing the default `~/.tcclirc` if missing, then scanning `~/.tcclirc` and `./.tcclirc`, later valid values winning). `# default mode = REPL|TUI|GUI` is consulted only when no `--gui`/`--tui` flag is present; `# Initial plugin = <plugin>` selects the plugin loaded first (`cli-standard` fallback, hyphens normalized to the dylib underscore name). Load only that plugin's code — nothing is mounted implicitly.
3. Report the selected front end to cli-core (`tc_cli_set_tui_mode` for `--tui`; both it and `tc_cli_set_gui_mode` for `--gui`) before running startup files, then execute `~/.tcclirc` followed by `./.tcclirc`. `rc::parse_commands_reporting` filters the lines for the active front end (`repl`, `tui` or `gui`): case-sensitive `#If` boolean expressions (`mode=` atoms including `mode=ui` for TUI+GUI, `Not`/`And`/`Xor`/`Or`, parentheses; precedence `Not > And > Xor > Or`) gate the next command or brace block, and malformed expressions print a `file:line` warning and skip that command. `namespace load <name>` lines go straight to the core mount primitive; every other line is routed through `run_command`. A failing line prints a diagnostic and startup continues.
4. Build the clap command tree from the plugins whose namespace is now active, filtering each plugin's YAML command tree to the active front end (so help/completion in the REPL omit commands whose `type` excludes `repl`), then start the REPL or TUI.
5. The core command table (`registered_commands.rs`) also stores each command's `type` front-end mask from the YAML; `frontend.rs` tracks the host-reported front end (`repl` by default, `tui` via `tc_cli_set_tui_mode`, `gui` via `tc_cli_set_gui_mode`), `run_command` rejects commands unavailable there with ``command `x` is not available in this front end``, and `list_commands` / `list_subcommands` / `arg_spec` filter candidates by the same mask. Subcommand masks are intersected with their parent's.

This is why a fresh install still works (`std` is mounted by the default rc) while an empty rc gives a deliberately minimal client.

### Background command worker

Commands run off the UI thread in a single serial `CommandWorker`:

- A `tx/rx` channel carries `(argv, silent)` jobs; an `AtomicBool` tracks running state; a `Mutex<Option<JobResult>>` holds the completed result.
- The per-job silent marker is an `Arc<AtomicBool>` set on `submit` and kept across completion until the next submit overwrites it. This binds echo attribution to the job whose drained lines are still in the buffer, instead of a shared global bool that a neighboring job's completion callback could flip early.
- Real-time output is drained per frame: non-silent jobs echo to the output log; silent backfill only accumulates into `worker_output` for sidebar reconcile and never enters the log.
- Submission splits two paths. A user-typed command submitted while the worker is still busy is rejected with the busy hint. Internal batch sequences (the debug autoconnect seed, the connect-dialog backfill) are queued straight onto the channel and run serially in order, bypassing the busy reject so later backfill commands are not dropped.

### Input routing and temporary options (#209)

- **Naked input** (`crates/cli/src/input_route.rs`): `route_input(line, prefer_naked)` returns `Command(line)`, `Message(text)` or `None` (empty / marker-only). A leading `/` always marks a command and is stripped before dispatch (built-ins included); with `PREFER_NAKED_COMMANDS` off (the default, read from the global option on every REPL iteration and on every `App::pump`) bare input is a literal message turned into `["msg", text]` by `message_argv`, while with the option on bare input is a command and a leading `-` is stripped to form the literal message. The REPL prompt is `tc>`, the TUI/GUI prompt is `>`; `/` is the command prefix, not part of the prompt.
- **Inline `KEY=value` prefixes**: `run_command` in `cli-core` parses leading `KEY=value` tokens before alias expansion, writes each override into the global option map and restores the previous value (or removes the key) when the command returns, including early-return paths (`InlineOptionGuard`); unknown keys are rejected, and a prefix with no command after it is an error. The host separately calls `split_inline_options` only to decide which command the line targets (builtin dispatch, connection requirement, form spec, confirm prompt), never to apply the override itself.
- **Unified multi-field forms** (`#230`/`#231`): command forms are one dialog with every field painted together; `FormDialog.focus` only selects the editable field. In the TUI `Tab`/`Shift+Tab` move between fields (completion acceptance still wins when candidates are open), `Enter` advances/submits and required fields block submission by focusing the first missing field; the GUI mirrors the same layout with one `TextEdit` per field and updates `focus` from the clicked/focused widget. Forms are registry-driven: `register_yaml` in `cli-core` derives an automatic default form for every command with value-taking arguments (positionals and options; `set_true` flags excluded; nested command paths such as `ui component remove` become the form key; `flag`/`split` metadata is appended to the `FIELD` row), while hand-written `register_form_spec` entries replace the default and never get overwritten by the later YAML pass. Host form lookup tries the longest command-path prefix, and `execute_or_dialog` opens the form when no trailing arguments were typed. `connect` is a five-field hand-written form (server, nickname, certificate verification, CA certificate, server password) prefilled from effective options; the password field is secret/masked, submitting queues `setg` calls for the changed settings and then `connect`, and the Connection menu item is a `FORM` action.
- **Multi-line form** (`PREFER_EXTERNAL_EDITOR`): `cli-standard` registers the `msg`/`reply`/`schedule_msg` message fields with `ui_field_kind::MULTILINE` (11). When `PREFER_EXTERNAL_EDITOR` is off and the line is `msg`/`reply` without message text, the TUI shortcuts `execute_or_dialog` to open the registered form (prefilling the users field for `msg`) instead of running the plugin, and renders the field with `edit-tui`'s multi-line editing (`Context::editline_multiline`; plain Enter writes a newline, Ctrl+Enter advances/submits, Tab/Shift+Tab move focus, Esc cancels). The GUI renders the same field as a scrollable `egui::TextEdit::multiline`; `finish_form` normalizes CRLF from the Windows text buffer back to LF before building argv. The REPL has no form surface and keeps the plugin's external-editor path.

### Push queue

Asynchronous pushes from the server are enqueued by the plugin's background reader thread through `tc_cli_push_enqueue`. The host receive thread blocks on `tc_cli_push_wait` (Condvar, woken on enqueue, with a timeout heartbeat), then drains with `tc_cli_push_drain`. The queue lives in `cli-core` rather than the plugin because a plugin can be loaded more than once; its own statics would not be shared across instances, while the core is loaded once and reached through the host handle. `QUIET` silences drained pushes.

### Notification system (#206)

- **Core-owned state**: `crates/cli-core/src/notifications.rs` keeps the static stack (`id`, `!!`-prefixed text, `expanded`), dynamic entries (`id`, text) and a monotonic id counter. `notify_static` / `push_static` adds the `!! ` marker when missing, appends to the stack and enqueues the line through the push queue (so REPL and TUI/GUI chat log print it); `notify_dynamic` upserts by id and never prints; `notify_finish` removes the dynamic entry and converts a non-empty final text into a normal static notification. Server pushes (`network.rs`) and the `notifications` command use the same static path, so all events share one notification format and marker.
- **Host snapshots**: the host resolves `get_notifications` (rows `id|expanded|text`), `get_dynamic_notifications` (`id|text`), `remove_notification` and `toggle_notification_expand`; TUI `App::pump` and GUI `frame` re-read both snapshots every frame and store owned models in `crates/cli/src/notifications.rs`. Both front ends render the same helpers: `badge(count)` yields `N [count]` (100+ → `N [99+]`), `spinner(frame)` cycles the 10 gh-CLI-style glyphs, `preview_lines` wraps to 3 lines with `…` when collapsed and expands when toggled, and `dynamic_status_line` lays out dynamic messages with even space splitting and ellipsis when the middle status-bar space is too small.
- **Rendering**: the status bar keeps left fragments and the right `N` badge fixed; dynamic messages occupy the remaining middle space without shifting them. Clicking the badge toggles the right-side `notification` bar (TUI 34 cells; GUI a right side panel): scrollable, `X` removes an entry, single-click on a truncated preview toggles expansion, double-click opens the full text in an info dialog. `SHOW_NOTIFICATION` (and `ui component add|remove notification`) hides/restores the badge, dynamic line and bar in both TUI and GUI.
- **Input**: `edit-tui` exposes `Context::mouse_click_activated()` (edge-triggered, consumes the click) and `Context::mouse_down_position()` so the status row can distinguish a click on the right-aligned badge from a timestamp click without focusable widgets stealing prompt focus or re-firing during redraw settling frames.

### REPL type-ahead and shared command history

- **Type-ahead buffer** (`crates/cli/src/typeahead.rs`): while a submitted command runs, the REPL stops blocking on rustyline and instead switches stdin to a non-canonical, no-echo mode (`Capture`: `libc` termios on Unix, `SetConsoleMode` on Windows, restored on `Drop`; `ICANON|ECHO` cleared, `ISIG` kept so Ctrl+C still interrupts). The wait loop polls every 10 ms and feeds bytes into `PendingInput`, a pure state machine that splits lines on `\r`/`\n`, supports backspace (`0x7F`/`0x08`) and Ctrl+U, drops escape sequences (CSI/SS3/Alt), and stitches UTF-8 sequences across reads. When the command finishes, complete queued lines are echoed as `tc> /…` and submitted in order; a trailing partial line is handed to the next `readline_with_initial` so the user can keep editing. Without a terminal `Capture::start()` returns `None` and the loop falls back to a plain 5 ms sleep, so piped stdin/scripts behave as before. Input typed during the run *before* `Capture` starts is still subject to rustyline's `TCSAFLUSH` on re-entry; the buffering starts with the wait loop.
- **History** (`crates/cli/src/history.rs`): one module shared by all three front ends. `path(portable, option)` resolves the file with precedence `$TC_HISTORY_FILE` → `HISTORY_FILE` global option (`~` expansion, relative paths anchored at cwd) → `<cwd>/terminal_chat/.tcclihistory` when `PORTABLE` → platform data dir (honouring `TC_DATA_DIR`). `parse_query`/`rows` implement `history [list]`, `history <N>`, `history search <keyword>` and `history clear`, keeping the original line numbers after filtering. The TUI/GUI `App` re-reads the option through `live_history_path()`/`sync_history_path()` on submit and on every `history` call, reloading the in-memory list when the path changed; the REPL does the same at the top of every loop iteration and clears rustyline's own history when the path changes. The global option is registered as a built-in by `cli-standard` (`BUILTIN_OPTIONS`).

### Sidebar snapshots and UI registry

- The host holds owned snapshots: `members`, `sessions`, `plugins`. Member/session backfill refreshes (`show active_users`, `sessions list`) run as silent background jobs and update only these snapshots. The `plugins` snapshot is rebuilt directly from core (`get_all_plugins` + `is_namespace_active`) after a plugin/namespace mutation; this does not depend on a routable `plugin list` command, so detaching a namespace cannot leave a stale active star. The drained `plugin list` / `show plugins` text remains only a fallback when those core symbols are unavailable.
- Reconciliation normalizes each snapshot with a stable sort and name-based dedupe: members by string, plugins by name, sessions by `(!current, name)` (current session first). Snapshots are replaced only when the normalized list differs (`PartialEq` guard), so order jitter does not repaint the whole section.
- UI is registry-driven: the host fetches flat record rows from core (`Out<Vec<String>>`, fields `|`-separated) for menu items, form specs, sidebar sections/items, View rows, View output components, and bottom fragments, parses them into owned models, and renders.
- **Views**: the shared View registry in `cli-core` (`registered_ui.rs`) stores each View's name/title/owner/removed/added/current flags and the View scope of the plugin currently initializing. Menu items, sidebar sections/items, bottom fragments and output components carry the View they belong to; queries filter by the current View. TUI and GUI both read `list_views` and `get_view_components` through the same host bindings every frame: a change in the View rows refreshes the rendered Views list, output components and menu/sidebar snapshots. The fixed Views section (`source == "views"`) and the fixed `UI` menu (switch/remove/add View, backed by `cli-standard` forms) are rendered by both front ends, with `main` as the protected default View that `cli-standard` registers. The output area currently hosts registered text components (`TEXT_KEY` translated, or literal `TEXT`); no separate remote-filesystem abstraction was added for Views — plugin Views use the existing remote file commands for their content.
- Menu groups and sidebar section/item templates are cached in the host. After any plugin/namespace load or unload command (whether it reports success or not), the idle event loop re-fetches the menu and sidebar registries, rebuilds the menu groups, and re-fills the sidebar templates (bottom fragments are re-fetched every frame). The runtime roster/session/plugin-name snapshots are a separate silent-backfill path; a zero-match namespace unload still triggers the refetch so stale entries do not linger.
- Each registered entry records its owning plugin through an internal core owner context set during `on_init_plugin`; the FFI registration primitives take no owner parameter. `unregister_plugin` invokes `on_shutdown_plugin`, then drops the plugin's metadata/namespace/global-command entries and every option/UI entry owned by it. `detach_namespace` removes only the bare unprefixed global aliases and the active flag; it keeps the namespace alias route and unified command rows so the prefix entry and its prefix/subcommand completion remain, alongside the plugin code, handle, and ownership entries. The dylib handle is retained for the process lifetime to avoid executing from an unloaded code page; persisted aliases are user configuration and are not touched on unload.
- Command routing keeps two maps: namespace (`command_name`) → plugin, and global command name → plugin. Both maps, plus the unified command table, are populated only when a namespace is mounted (not when code is merely loaded). Dispatch matches an explicit namespace first, then the global map; core supplies the namespace token internally when calling the plugin, instead of rewriting the user command line with a hard-coded default namespace.

### Completion candidates

Completion is driven by a unified command table in `cli-core` (`registered_commands.rs`); the host keeps no hard-coded command or subcommand list. `App::cycle_completion` owns popup activation in both TUI and GUI: when the list is inactive, the first Down selects index 0 and the first Up selects the last candidate; later presses wrap and keep `comp_scroll` aligned. Form-dialog arrow keys use the same helper, so the highlighted candidate is painted inside the focused field before Tab accepts it. Do not set `completion_active = true` before calling it, or the first Down skips candidate 0 (covered by the TUI/GUI `arrow_keys_activate_and_cycle_*` tests).

- **Command names and subcommands**: built-in commands are registered in the table at initialization; plugin commands, subcommands, and argument specs are parsed from each plugin's `command_yaml` when its namespace is mounted. The host reads top-level names through `list_commands` and a parent's direct subcommands through `list_subcommands`. `list_commands` also appends every mounted plugin's namespace (`command_name`), since the router accepts a namespace as the first token; names are de-duplicated.
- **Argument specs**: each argument's declared `type` is mapped to a `ui_field_kind` category. `arg_spec(command_path, arg_index)` returns one flat row `kind|custom`. The incoming path may already contain filled arguments, so core locates the entry by longest registered-prefix match and recomputes the argument index against the matched command's depth. Options (a flag or valued option declared with `short`/`long` or an `action`) do not occupy a positional slot; the positional index counts only positional arguments, so a flag declared before a positional argument does not shift that argument's spec.
- **Built-in categories** reuse existing host snapshots and registries: member names from the sidebar member snapshot, plugin names and namespaces from the live plugin registry (`get_all_plugins`), option keys from the registered-option registry (`get_registered_options`), option values from the same registry (`get_option_values`: language codes, `yes`/`no`, or a declared list), remote paths from the plugin's directory listing, and local paths from the local filesystem. The REPL pulls plugin/option candidates live per completion (with the startup snapshot only as a fallback when the symbol is missing), so unloading a plugin removes its names, namespace, and option keys from the next completion; the first-word list comes from the live core command table rather than the startup clap command tree.
- **Custom concepts**: a type name core does not recognize is kept as the raw `custom` type name. The host routes that argument position to `complete_arg`, which resolves the owning plugin by the first token and forwards to its optional `tc_complete_arg` callback; a missing owner, symbol, or empty result yields no candidates.
- A command or position that cannot supply candidates falls back to `NO_COMPLETION`; free text maps to `PLAIN`.

## 7. Server side

- **Sessions**: `srv` keeps a per-connection session and maps the peer address to the handshake username; `srv-core` exposes add/remove/count session hooks.
- **Channels**: a plugin registers `ChannelMetadata { name, channel_type, description, version, author, capacity }`, then binds a handler to the channel name. Channel types: `CHAT=0`, `CALL=1`, `FILE=2`, `BROADCAST=3`, `CUSTOM=4`.
- **State**: business state (frequency rooms, user profiles, banned sets, per-user virtual filesystem, pending notifications) lives inside the server plugin behind its own mutexes; the core is agnostic to it.
- **File persistence**: uploaded chunks are content-addressed by SHA256 and written to disk on upload; the VFS index (`freq → path → entry`) is persisted after every mutating operation and flushed on plugin shutdown, so files survive server restart and plugin unload/reload. The index is stored in the plugin's saved instance (`saved_instances/srv-standard/vfs_index`, falling back to `index.yaml` when the core hooks are unavailable, e.g. in unit tests). The data root is `~/.terminal_chat/server/`, overridable by the `TC_SRV_DATA_DIR` environment variable. A background heartbeat runs GC once 14 days have elapsed: entries older than the TTL are dropped, and chunks no longer referenced by any live entry are deleted. A disbanded freq drops its in-memory entry; on-disk residue is reclaimed by GC rather than deleted immediately.
- **Saved instance & offline presence (#208)**: `srv-standard` persists its whole business state plus the unread notification backlog as YAML in `saved_instances/srv-standard/state` after every RPC that changes nothing-or-something (writes are skipped when the serialized text is unchanged) and on shutdown; `on_init_plugin` restores it and marks every user offline. The `srv` host fires `tc_srv_session_event(user@ip, 0|1)` after a session is registered / removed; on close the plugin only flips `UserProfile.online = false` — freq membership and pending notifications are kept — and pushes a `[presence:<freq>] … offline` notification to the other members. On open the plugin marks the user online again and replays the retained backlog through the pusher (`flush_retained`); anything that cannot be pushed stays queued in order. `background` no longer calls `leave_freq`, so switching sessions never counts as leaving a frequency; `kill` only drops the local background entry.
- **Out-of-band push**: `srv-core` exposes three primitives — `tc_srv_pusher_push(user, bytes, len)` (one identity), `tc_srv_pusher_broadcast(bytes, len)` (every online session, returns the count) and `tc_srv_pusher_online()` (channel count). They take an encoded `Packet` frame; offline targets are skipped, and the plugin keeps the notification queued for later poll.
- **Logging**: `srv/src/logging.rs` creates `<data>/logs/<YYYY-MM-DD>/<pid>-<HHMMSS>.log`, filters by `TC_SRV_LOG_LEVEL`, and writes every line to stdout as well, so a live operator and a post-mortem reader see the same stream.

## 8. Concurrency and state ownership

- Core registries and shared state use `LazyLock<Mutex<…>>` (or atomics) and are mutated only through core hooks.
- Plugin-internal state is guarded by its own locks; plugins must not hold a lock across a core call that could re-enter.
- The UI thread renders from snapshots; background workers and reader threads never mutate UI nodes directly.

## 9. Internationalization (i18n)

### 9.1 Supported languages

The runtime and the build-time generator both know four languages. The internal enum is `Lang { En, ZhCn, ZhTw, Ja }`; the FFI exposes a stable ordinal for hosts that resolve through core.

| Internal variant | Primary code | Accepted aliases | `get_current_lang` ordinal |
| --- | --- | --- | --- |
| `En` | `en-us` | `en`, `en_US` | `0` |
| `ZhCn` | `zh-cn` | `zh`, `zh-hans`, `zh_CN` | `1` |
| `ZhTw` | `zh-tw` | `zh-hant`, `zh-hk`, `zh-mo`, `zh_HK`, any `zh` tag whose script subtag is `hant` or whose region is `tw`/`hk`/`mo` (`zh-Hant-TW`, `zh-Hant-HK`; underscore and `.encoding` forms are normalized first) | `2` |
| `Ja` | `ja-jp` | `ja`, `ja_JP` | `3` |

Anything that does not map to a listed alias, and the empty/missing case, falls back to `En`.

### 9.2 Dictionary files

- **Host dictionaries** live in the host crate roots: `crates/cli/translations.toml` (cli host) and `crates/srv/translations.toml` (srv host handshake). The vendored `edit-tui` no longer ships a dictionary: its upstream `i18n/edit.toml` was never `include!`d and its generator was pruned.
- **Plugin dictionaries** keep their own `translations.toml` at the plugin root (next to `commands.yaml`). YAML/TOML configs may be folder-split (`translations/`, `commands/`, `scenarios/`): `crates/tc-config` rejects a file and same-stem folder coexisting, reads matching files recursively in relative-path order, deep-merges mappings/tables and concatenates sequences. `cli-standard` splits its large commands/translations and the tester splits scenarios this way.
- **Remote file viewer View** (`files`): `cli-core` owns dynamic View component callbacks (`register_view_component_callback` + `get_current_view`); `cli-standard` renders the active remote directory from `remote_pwd`/`remote_ls` plus the last `/view <path>` preview (bounded and cached, invalidated on each command).

The TOML subset is hand-parsed by `i18n-build`. Each entry is a `[key]` section with four columns; `en` is required, the other three are optional:

```toml
[menu.file]
en = "File"
zh = "文件"
zh-tw = "檔案"
ja = "ファイル"
```

Placeholders such as `{user}`, `{ip}`, `{target}` are never translated here; the caller fills them with `replace` / `format!`. Command names, argv tokens, option keys, prefix glyphs and identifier values stay out of the dictionary.

### 9.3 Build-time generated lookup module

`crates/helper/i18n-build` is a std-only helper that parses a dictionary TOML and emits a Rust source module. The emitted module exposes:

- a `Lang` enum (`En`/`ZhCn`/`ZhTw`/`Ja`);
- `detect_lang_env()`, cached behind a `OnceLock`;
- a static lookup `TABLE` of `(key, en, zh, zh_tw, ja)` five-tuples;
- `entries()`, the same five-tuple slice, for reporting the compiled-in dictionary to core;
- `t(key)` for the detected active language, and `t_lang(lang, key)` used by tests.

Two consumers wire this module differently:

- **Hosts** compile their own dictionary through their crate `build.rs` into an `OUT_DIR` module (e.g. `i18n_cli.rs`, `i18n_srv.rs`), which `main.rs` includes.
- **Plugins** compile their dictionary the same way: the plugin `build.rs` reads `translations.toml`, calls `i18n_build::generate`, writes `trans.rs` into `$OUT_DIR`, and `lib.rs` includes it with `include!(concat!(env!("OUT_DIR"), "/trans.rs"))`. No generated source is committed; `cmd-gen` no longer writes `src/trans.rs`.

### 9.4 Runtime language resolution

`cli-core` keeps a runtime dictionary in `src/i18n.rs`. The current language is resolved on every read (it is not cached as a snapshot); resolution order is:

1. The global option `LANGUAGE`, when set and parseable;
2. The process environment, in GNU priority order `LANGUAGE` → `LC_ALL` → `LC_MESSAGES` → `LANG`;
3. On Windows only, when no POSIX locale variable is set, the system preferred UI language;
4. `En` as the final default.

A locale value may be a `:`-separated priority list; resolution takes the first non-empty segment. Each segment is normalized before matching: lowercased, `_` normalized to `-`, and any `.UTF-8` / `@euro` encoding or modifier suffix stripped. Aliases map per the table in §9.1.

UI registries store i18n keys rather than translated snapshots; every query read translates through the current language. The generated host module caches its own environment detection in a `OnceLock`, but core's `current_lang()` re-resolves the `LANGUAGE` option each call so a `setg LANGUAGE …` takes effect on the next lookup without a restart.

### 9.5 Lookup rules and fallback chains

An unknown key echoes the key itself (a typo surfaces at lookup time rather than panicking). A missing translation falls back along the per-language chain to English:

| Active language | Fallback order |
| --- | --- |
| `Ja` (`ja-jp`) | `ja-jp` → `zh-tw` → `zh-cn` → `en` |
| `ZhTw` (`zh-tw`) | `zh-tw` → `zh-cn` → `en` |
| `ZhCn` (`zh-cn`) | `zh-cn` → `en` |
| `En` (`en`) | `en` |

The parser rejects a missing `en`, duplicate keys, and any language column other than `en`/`zh`/`zh-tw`/`ja`.

### 9.6 FFI hooks

| Hook | Signature | Purpose |
| --- | --- | --- |
| `register_i18n_entry` | `fn(key: &String, en: &String, zh: &String, zh_tw: &String, ja: &String) -> Result` | Register one dictionary entry. Owner comes from the internal plugin context; an empty owner is recorded as `host`. Same owner+key overwrites. |
| `lookup_i18n` | `fn(key: &String, Out<String>) -> Result` | Translate a key for the current language; an unknown key is returned verbatim. |
| `get_current_lang` | `fn(Out<i32>) -> Result` | Current language ordinal: `0` = `En`, `1` = `ZhCn`, `2` = `ZhTw`, `3` = `Ja`. |

A plugin reports its compiled-in entries to core during `on_init_plugin` (the cli-standard loop walks `entries()` and calls `register_i18n_entry` per row). Dictionary entries are owner-scoped and are dropped when the owning plugin unloads or on `clear_plugins`.

### 9.7 Scope and boundaries

**Localized today:** built-in `cli` host UI strings (menus, dialogs, REPL/startup messages), the two core `srv` handshake messages, and the `srv-standard` plugin response messages pushed back to clients (freq / remote fs / messaging / moderation / user / session). The `cli-standard` plugin's menu groups/items, form titles/fields, sidebar sections, static status-bar words, in-command local prompts / validation errors, and info-screen labels are keyed under `std.prompt.*` / `std.err.*` / `std.label.*` (shared yes/no/bytes/current under `std.common.*` / `std.status.*`) and reported from its `translations.toml` during `on_init_plugin`.

**Two reporting paths.** The core runtime dictionary (§9.6) is populated by cli-side plugins: cli-standard walks its generated `i18n::entries()` five-tuple and calls `register_i18n_entry` per row during `on_init_plugin`. The srv-standard plugin does not report into that dictionary; it resolves its response messages through its own generated `trans.rs` module (`crate::i18n::t` / `t_lang`) at the point of use, because the server has no shared core locale registry to read from.

**Command metadata localization:** after the generated clap `Command` tree is built, the `cli-standard` plugin walks it once (`cmd_i18n::localize_commands`) and rewrites command `about` and argument `help` text from dictionary keys `std.help.<cmd>[.<subcmd>].about` and `std.help.<cmd>[.<subcmd>].<arg>.help`, resolved through `lookup_i18n` on every read. Only description fields are touched; subcommands, aliases, short/long flags, required flags, actions, default values, `num_args`, `conflicts_with` and hidden flags are preserved by clap's single-field builder setters.

**Kept English:** protocol/transport diagnostics, IO and local-tooling error strings, pure data display rows, `eprintln!` console logs; clap's own `Usage:`, `error:` and built-in help templates, and the help strings embedded in generated shell completion scripts; argument `value_name` placeholders (`KEY`, `FREQ_ID`, …) are usage-line identifiers rather than prose. The `example` plugin's `commands.yaml` has no i18n reporting chain; its about/help copy stays English and no dictionary link is built for it.
