# Server operations

This page covers running a server over time: where the logs are, how the file store grows and shrinks, what to back up, and how to read the runtime state of a live process.

## Log files

Every server process writes one file per run:

```
<data>/logs/<YYYY-MM-DD>/<pid>-<HHMMSS>.log
```

- `<data>` is `TC_SRV_DATA_DIR` or `~/.terminal_chat/server` (see [configuration](configuration.md#data-directory)).
- The directory is the date the process started; the file name carries the PID and start time, so an incident report ("the server started at 14:32") maps to exactly one file.
- The file is written in append mode and flushed per line, so it stays readable while the process is running (`tail -f` works).
- Each line is `HHMMSS LEVEL message`, for example `143207 INFO    [srv] handshake from 127.0.0.1:53012: user=tester vers=0.1.0`.

Which lines reach the file depends on `TC_SRV_LOG_LEVEL` (`error` → `silly`, default `info`). Errors are never filtered out. Standard output keeps the full stream regardless of level.

Typical content: listener startup and the log path, plugin load result, handshakes (peer, user, client version), key-negotiation failures, session registration/removal, pusher registration/removal, disconnects, accept/read/write errors.

**Retention:** the server does not rotate or delete old log files. Add a logrotate rule or a cron job if the directory matters to you; one file per run makes age-based cleanup simple (`find <data>/logs -type f -mtime +30 -delete`).

## Uploaded files and garbage collection

```
<data>/chunks/<sha256>     # content-addressed blocks
<data>/index.yaml          # per-frequency VFS index, rewritten after each change
```

- Blocks are addressed by SHA-256, so identical content is stored once and shared across frequencies.
- The index is persisted incrementally; a crash loses at most the most recent mutation.
- A background heartbeat runs once every 24 hours and removes entries whose `modified_at` is older than **14 days**, then deletes blocks no surviving entry references. Age is judged by modification time, not `atime`, because access time is unreliable on most filesystems.
- The GC only considers file entries, not accounts or frequencies; an inactive frequency keeps its (empty) tree.

## Backup and migration

1. Stop the server (`SIGINT` or `SIGTERM`). The server stops accepting new connections, sends a shutdown notice to every connected client so they show "Server is shutting down; connection closed." instead of a generic reset, closes the sockets, and waits up to three seconds for sessions to drain before exiting. A second signal exits immediately without waiting.
2. Copy the whole data root, including `chunks/`, `index.yaml` and `logs/`.
3. On the new host, set `TC_SRV_DATA_DIR` to the restored path and start the server.

Restoring the directory brings the file store and VFS index back together; there is no external database. Because blocks are content-addressed, you can also restore only `index.yaml` and re-upload referenced files if a chunk backup is lost — clients will see missing files rather than corrupted ones.

## Reading runtime state

The server has no admin shell. State is observed through the client:

| Question | How to answer |
| --- | --- |
| Is the listener up? | `[srv] listening on …` in the log, or `nc -z <host> <port>` |
| Who is connected? | Log lines `session registered` / `session removed`; in a frequency, `freq info` lists members |
| Why did a client fail to join? | Log lines around the handshake: `key negotiation failed`, `bad ConnectRequest`, `unexpected handshake frame type` |
| Are pushes reaching a user? | `pusher registered` / `pusher removed` lines, plus `notifications` on the client |
| Is the access policy rejecting someone? | `[srv] rejected <addr>: access policy denies it` — the peer never got to the handshake, so no other line mentions it. Check `[access]` in [the startup file](configuration.md) |
| Did the process crash or exit? | Compare the last log timestamp with the expected shutdown; a missing shutdown line plus a fresh PID file means a restart |

## Capacity notes

- One thread per connection plus one reader/writer pair per session; the server is optimized for tens of concurrent clients, not thousands.
- Memory grows with online sessions and the cached VFS index; disk grows with uploads until GC.
- A single process serves one port; run multiple processes on different ports/data roots if you need isolation between groups.
