# GUI front-end (`enable-gui`)

The optional desktop window is a thin front-end over the same core pipeline the REPL and TUI use. This page covers the feature flag, the call path, and the rules for extending it.

## Feature flag

`crates/cli/Cargo.toml` defines:

```toml
[features]
default = ["enable-tui"]
enable-tui = ["dep:edit-tui"]
enable-gui = ["dep:eframe"]
```

- One workspace-level flag per front-end; do not add per-crate GUI flags.
- `eframe`/`egui` are **optional** dependencies, so a default build never compiles them. The GUI is the only consumer.
- `crates/cli/src/gui.rs` is the whole front-end: without `enable-gui` it compiles to `launch() -> Err("GUI support is not compiled in; …")`, and `main.rs` turns that error into a message plus exit status 1.

## Call path

```
main() → load cli_standard → apply_rc_files() → (--gui) → gui::launch()
gui: text line → shell_words::split → core `run_command` hook
                                     → core router → plugin clap → handler
gui: tc_cli_output_drain() ← core TUI output buffer (print_content)
```

Details that matter when changing it:

- The GUI sets `tc_cli_set_tui_mode(true)` for the lifetime of the window, so core buffers `print_content` output instead of letting `println!` write to a stdout nobody reads; the window drains that buffer after each command.
- Dispatch uses the exported `run_command` symbol (`cli_core_types::RunCommandFn`) exactly like the host's own REPL path, so alias expansion, canonicalisation, namespace routing and the ambiguity rules are not re-implemented.
- Commands run on a worker thread and hand their lines back over an `mpsc` channel; the UI thread only appends text and calls `ctx.request_repaint_after` while a job is in flight. Never call a core hook that can block on the UI thread.
- The scrollback is capped at 5000 lines; terminal front-ends keep a much longer history, but a window does not need it.

## Adding UI

Keep the window generic. Anything a plugin wants to show belongs in the registries (menu items, forms, sidebar sections, status bar) that the TUI already renders; a GUI widget that knows a specific plugin would break the registry-only rule stated in [README.md](README.md). If a registry concept has no GUI rendering yet, the correct change is to extend the shared snapshot the TUI consumes, not to add a GUI-only code path.

## Testing

There is no GUI test harness, and there should not be one. The pieces worth asserting are:

- the core command pipeline (already covered by `cli-core` tests and the tester's REPL scenarios),
- the registry → snapshot rendering (covered by the headless TUI harness, `tc_cli_*` snapshot functions),
- feature gating (a REPL-only build must report `--tui` unavailable; a non-GUI build must report `--gui` unavailable).

A GUI-specific test would only re-assert egui itself, which is why the release matrix builds the GUI variant instead of testing it separately.

CI checks that the feature really changes the build, not just that the command exits 0: the
`gui-build` job requires `eframe` in `cargo tree -p cli --features enable-gui`, and
`no-tui-build` requires `edit-tui` to be absent. Add the same guard when you add a variant —
a `cargo check` that silently compiled a stub looks identical to one that worked.
