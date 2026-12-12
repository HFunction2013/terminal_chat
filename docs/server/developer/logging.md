# Logging from a server plugin

The server host owns the log file and its format. A plugin should not open its own log file, rotate files, or invent a second timestamp format: it should emit lines through the same path the host uses, so an operator reads one coherent stream.

## Where lines go

```
<data>/logs/<YYYY-MM-DD>/<pid>-<HHMMSS>.log
```

`<data>` is `TC_SRV_DATA_DIR` or `~/.terminal_chat/server`. Each line is `HHMMSS LEVEL message`, with level one of `ERROR`, `WARN`, `INFO`, `VERBOSE`, `SILLY`. The file is filtered by `TC_SRV_LOG_LEVEL` (default `info`); standard output always receives everything.

## How a plugin emits a line

The host's logging module is not part of `srv-core`'s stable ABI. Two supported patterns:

1. **Return errors as data.** For anything the user caused (bad channel payload, permission denied, missing frequency), encode the failure in the response proto. The client localises it and the host's own request log records the traffic.
2. **Print to standard output for operator-visible events.** The host's supervisor captures stdout, and during development it is the fastest signal. Use the same `[plugin-name]` prefix convention as the host (`[srv-standard] …`) so lines are attributable.

If a future `srv-core` logging hook is added, it will be the preferred path; until then, avoid writing to files under `<data>/logs` from a plugin, because the host's per-run directory is keyed by its own PID and start time.

## What is worth logging

| Event | Level | Why |
| --- | --- | --- |
| Plugin initialised, N channels registered | INFO | Confirms the load order and channel table |
| Rejected request (unknown user, wrong password, permission) | WARN | Security-relevant and cheap to keep |
| Corrupt payload / decode failure | WARN | Distinguishes client bugs from rule violations |
| Background job start/finish (GC, compaction) | INFO | Explains disk changes |
| Per-packet detail (channel, sender, size) | VERBOSE/SILLY | Only when debugging a specific incident |

Never log secrets: passwords from `create_freq`/`join_freq`, uploaded file contents, or full session keys. Identities (`user@ip`) are acceptable and are already logged by the host.

## Reading logs during development

```sh
TC_SRV_LOG_LEVEL=verbose TC_SRV_DATA_DIR=/tmp/tc tcsrv
tail -f /tmp/tc/logs/$(date +%F)/*.log
```

The `tester` crate starts its own server per run with an isolated data directory, so test logs never mix with your development server.
