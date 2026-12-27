# Documentation

The docs are split by **side** (client or server) and by **audience** (user, plugin developer, framework contributor), so you can jump straight to the page that matches what you are doing. Every page is written to be readable without prior knowledge of the codebase; terminology is introduced where it first appears.

```
docs/
  client/
    user/          run and use the client: install, connect, commands, shortcuts, logging
    developer/     write a client plugin: contract, hooks, command tree, completion
    contributor/   work on the client host/core: architecture, event loop, edit-tui
  server/
    user/          run and operate the server: configuration, data layout, logs
    developer/     write a server plugin: channels, packet handlers, broadcasts
    contributor/   work on the server host/core: routing, sessions, lifecycle
  release-notes/   per-release highlights
```

## Which page do I need?

| I want to… | Start here |
| --- | --- |
| Install the client and chat | [docs/client/user](client/user/README.md) |
| Look up a command or key binding | [command reference](client/user/commands.md) · [shortcuts](client/user/shortcuts.md) |
| Turn on client logging or read its log file | [client logging](client/user/logging.md) |
| Deploy and operate a server | [docs/server/user](server/user/README.md) |
| Change ports, data dir, log level | [server configuration](server/user/configuration.md) |
| Find the server's log files, back up data | [server operations](server/user/operations.md) |
| Write a client plugin | [docs/client/developer](client/developer/README.md) |
| Write a server plugin (channel / handler) | [docs/server/developer](server/developer/README.md) |
| Understand the architecture | [client architecture](client/contributor/architecture.md) · [server architecture](server/contributor/architecture.md) |
| Contribute code, run tests, follow CI | [client workflow](client/contributor/workflow.md) · [server workflow](server/contributor/workflow.md) |
| Work on the TUI framework | [edit-tui guide](client/contributor/edit-tui.md) |

## Conventions used in these docs

- `tccli` is the client executable, `tcsrv` the server executable (renamed from `cli` / `srv`).
- `<ns>` means a plugin namespace, the `command_name` a plugin declares (for example `std`).
- `~/.terminal_chat/` is the client state directory; `<data>` is the server data root.
- Command snippets are shown as a user would type them; standalone command lines include the leading `/` command prefix and omit the `tc>` prompt.
