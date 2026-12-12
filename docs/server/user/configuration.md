# Server configuration

Everything the server needs is decided by three inputs: command-line arguments, environment variables, and the plugin it loads. There is no configuration file — the server is meant to be started by a supervisor (systemd, a container entrypoint, or `tester` during development) that can pass environment variables.

## Port and listen address

| Setting | How to set it | Default |
| --- | --- | --- |
| Port | `--port <N>` argument, else `SRV_PORT`, else built-in default | `50051` |
| Listen address | fixed: the unspecified dual-stack socket `[::]` | — |

The server binds `[::]:<port>`, which accepts IPv6 and IPv4-mapped IPv6 connections. It does not bind a specific interface; restrict access with a firewall or run it inside a container network if you need isolation.

```sh
tcsrv                      # default 50051
tcsrv --port 60000         # explicit port
SRV_PORT=60000 tcsrv       # port from the environment
```

The listener is announced once it is up:

```
[srv] listening on [::]:60000 (TCP dual-stack, prost frames)
```

## Data directory

| Variable | Purpose | Default |
| --- | --- | --- |
| `TC_SRV_DATA_DIR` | Root for persisted upload blocks, the VFS index and log files | `~/.terminal_chat/server/` |

The same variable is honoured by both the host (log files) and the `srv-standard` plugin (blocks and index), so setting it once keeps everything in one place:

```
<data>/
  chunks/<sha256>                 # content-addressed upload blocks
  index.yaml                      # per-frequency virtual filesystem index
  logs/<YYYY-MM-DD>/<pid>-<HHMMSS>.log
```

Point it at a real volume in production, for example `TC_SRV_DATA_DIR=/var/lib/terminal-chat`.

## Logging

| Variable | Values | Default |
| --- | --- | --- |
| `TC_SRV_LOG_LEVEL` | `error`, `warn`, `info`, `verbose`, `silly` | `info` |

The level filters what is written to the per-run log file. Standard output always receives every line, so an operator watching the process still sees the full stream. See [operations](operations.md#log-files) for the file layout and how to find the log of a past run.

## Language of server messages

Server-pushed responses (welcome message, frequency and file errors) follow the server process locale, resolved in GNU order `LANGUAGE` → `LC_ALL` → `LC_MESSAGES` → `LANG`, falling back to English. The client does not send its interface language during the handshake, so a Japanese client talking to an English server still receives English server text.

```sh
LANGUAGE=zh-cn tcsrv        # server-side messages in Simplified Chinese
```

## Libraries that must sit next to the executable

The host resolves two dynamic libraries at startup:

| File | Role |
| --- | --- |
| `srv_core` (`libsrv_core.so` / `.dylib` / `.dll`) | Channel registry, session table, packet router, plugin loading, pusher |
| `srv_standard` (`libsrv_standard.so` / `.dylib` / `.dll`) | Frequencies, users, messaging, calls, moderation, remote files |

The loader searches the executable directory, the working directory and the platform library path. A missing or mismatched pair fails at startup with a `NotFoundError` / `AmbiguousError` message naming the library.

## Verifying a configuration

1. Start the server and confirm the `listening on` line and the log-file path line.
2. From a client: `setg USERNAME tester`, `setg SERVER 127.0.0.1`, `connect`. A successful connect prints the welcome message pushed by the server.
3. Check `<data>/logs/<today>/` contains a file whose size grows while clients connect and disconnect.
