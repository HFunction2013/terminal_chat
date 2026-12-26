# Working on the TUI (edit-tui)

The full-screen interface is not hand-rolled inside the client: it is built on **edit-tui**, a retained-mode TUI framework developed upstream at <https://github.com/microsoft/edit>. Before changing anything in `crates/edit-tui`, read the upstream project's contributing guide and component documentation — this page only records how *this* repository consumes the framework and which conventions a patch must respect.

## Why read upstream first

`crates/edit-tui` is a vendored copy of the upstream framework (component tree, framebuffer diffing, layout solver, input decoding, clipboard, unicode width handling, color math, suspend/resume). Bug reports and design questions about those layers belong upstream. Reading upstream tells you:

- the component lifecycle (`build` → `layout` → `render`) and why state must live outside the render function;
- how the framebuffer diff is produced, and why "it renders in my terminal but not in a snapshot" usually means a diff, not a draw bug;
- the input model (key events normalized before dispatch) that the client's keymap assumes;
- terminal state handling for suspend/resume, alternate screen and mouse capture.

## Upstream baseline

`crates/edit-tui` tracks upstream <https://github.com/microsoft/edit> at commit `c1c3a5437206fd9a929274532968cfd31455386f` (2026-12-24). Keep the upstream files in sync when updating; local-only additions that must be preserved across a merge are listed here:

- `framebuffer.rs`: `force_full_redraw` and `testing_lines` hooks used by the headless snapshots.
- `sys/unix.rs` / `sys/windows.rs`: `suspend_terminal` / `resume_terminal`.
- `build/main.rs`: skip Windows resource compilation where the host build does not need it.
- `tui.rs`: `editline_password`, `editline_multiline`, the `NodeSnapshot`/`testing_node` harness, `scroll_delta`, `mouse_click_activated`, `mouse_down_position`, `hover_in_classname`, `row_button`, and the sidebar scrollbar/ellipsis extensions.

## How the client consumes it

| Layer | Location | Responsibility |
| --- | --- | --- |
| Framework | `crates/edit-tui` | Components, layout, framebuffer, input, terminal state |
| Host shell | `crates/cli/src/tui/` | Application state, menus, dialogs, sidebar, status bar, completion popups, worker dispatch (split into small `include!` pieces under `mod.rs`) |
| Registries | `crates/cli-core/src/registered_ui.rs` | Plugin-registered menus, forms, sidebar sections/items, status-bar fragments |
| Plugin UI | `crates/plugins/cli-standard/src/{menu,forms,sidebar,statusbar}.rs` | The concrete entries the standard plugin contributes |

Two rules follow from this split:

1. **No plugin-specific knowledge in the host.** If a menu item, form field, sidebar row or status-bar word appears in the host, it is a bug; it should be registered by a plugin through the core registry.
2. **No business logic in render.** Rendering reads a snapshot; anything expensive (RPC, directory listing, plugin loading) happens in a worker and lands in state before the next frame.

## Testing without a terminal

TUI patches must be testable headlessly. The repository ships an in-memory harness: construct the app against an arena/framebuffer, feed key events, render, then read node text back (`draw` → `testing_find` / `testing_nodes`). It needs no pty, no raw mode and no alternate screen, so it runs in CI.

Covered by this harness: command dispatch on the host side, registry-driven menu/sidebar/form rendering, completion candidate generation, and snapshot refill. Genuinely environment-bound behaviour — executing a plugin command body from a cdylib, resolving core symbols via `dlopen`, Win32 system language, and self-`exec` restart — is exercised by the `tester` crate instead.

## Checklist for a TUI change

- [ ] Does the change belong upstream (framework) or here (host/registry/plugin)? Put it in the right layer.
- [ ] Is new UI registered by a plugin rather than hardcoded in the host?
- [ ] Does a headless snapshot test cover the new rendering or completion path?
- [ ] Did you re-read the upstream contributing guide if you touched `crates/edit-tui`?
- [ ] Do the user docs (`docs/client/user/shortcuts.md`, feature pages) still match the keys and layout?
