# GUI window (`--gui`)

A GUI build of the client opens a normal desktop window instead of taking over the terminal. It runs the same commands, plugins and options as the REPL and TUI — it is a third front-end, not a separate program.

## Running it

```
tccli --gui
```

The GUI build ships as `cli/gui/tccli-gui` (`tccli-gui.exe` on Windows) inside the release archive; its plugin folder sits next to the binary as `plugins/`. Build it from source with:

```
cargo build --release -p cli -p cli-standard --features enable-gui
```

If your build has no GUI (the plain `tccli`), `--gui` prints `GUI support is not compiled in; rebuild with --features enable-gui` and exits with status 1. Nothing else changes: the same flag is available in every build, so a startup script can decide at run time.

## What the window contains

| Area | Content |
| --- | --- |
| Top bar | Program name, `running…` while a command executes, and a short hint |
| Scrollback | Everything the command printed, newest at the bottom; the last 5000 lines are kept |
| Input line | One command per line; Enter sends, **Send** does the same |

Keys: **Enter** runs the current line, **↑**/**↓** recall earlier input (the same history ring the REPL uses). `exit`/`quit` are refused with a hint — close the window instead, because the GUI owns the process.

## Behaviour shared with the terminal front-ends

- Commands are dispatched through the same core router, so aliases, namespaces, forms, completion metadata and every option (`setg LANGUAGE`, `QUIET`, …) behave identically.
- Startup scripts (`~/.tcclirc`, then `./.tcclirc`) run before the window appears.
- Command output is captured rather than printed to stdout, so a GUI started from a terminal does not scribble over the shell prompt.
- Commands that block on the network run on a worker thread; the window stays responsive and shows `running…` until the output arrives.
- `setg LANGUAGE` affects plugin text immediately. The GUI's own few labels (window title, `running…`, the hint, `Send`) are part of the compiled host text, so they follow the language active at startup in this build.

## Limitations

- There is no GUI-specific test harness, by design: the GUI reuses the TUI harness and the core command pipeline, so tests keep targeting those layers.
- Remote file editing still opens your external `EDITOR`; there is no embedded editor pane in the window.
- The GUI needs a working OpenGL driver. On a headless machine use the REPL or TUI instead.
