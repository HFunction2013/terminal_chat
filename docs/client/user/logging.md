# Client logging

The client can record what it does into a log file. Logging is off until you turn it on, and the amount of detail is your choice. Everything here happens locally: the log never leaves your machine and no server sees it.

## Turning it on and off

```
tc> log on          # start recording at the current level (info by default)
tc> log verbose     # start recording and include connection and push traffic
tc> log silly       # most detail; useful when reporting a bug
tc> log error       # keep only failures
tc> log off         # stop recording
```

`logs` is an accepted alias for `log`, so older habits and older scripts keep working.

The level you set is remembered, so the next session continues at the same verbosity once logging is on.

## What each level records

| Level | Content |
| --- | --- |
| `error` | Failures only: failed connects, rejected requests, decode errors |
| `info` (default) | Session milestones: when a connection opens and closes |
| `verbose` | Adds every notification push the client receives |
| `silly` | Everything the client is willing to record; use for bug reports |

Lines are filtered by `current level >= line level`, so raising the level never removes the error lines you already had.

## Where the file is

```
~/.terminal_chat/logging.log
```

The `~/.terminal_chat/` directory also holds workspaces, installed-plugin bookkeeping, tasks and your `logging_level` / `logging` state files. If `HOME` is not set the client falls back to the current directory.

Each line starts with a Unix timestamp, for example:

```
1765500000 [connected to 127.0.0.1:50051]
1765500012 push !! [msg:general] hello from tester
```

## What is not logged

- Message bodies you send are not written to the log; only the fact that a push arrived.
- Passwords given to `create` / `join` are never logged.
- The server has its own log files; see [server operations](../../server/user/operations.md#log-files). Client and server logs are independent, and correlating them is easiest by timestamp.

## Practical tips

- To report a problem, run `log silly`, reproduce it, then attach `~/.terminal_chat/logging.log` together with the server's `<data>/logs/<date>/<pid>-*.log`.
- Turn logging back to `log off` afterwards: at `silly` the file grows with every push.
- Deleting the log file while logging is on is safe; the next line recreates it.
