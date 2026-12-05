# Server Guide

This guide covers running and operating the `srv` server host. The server relays messages, calls, frequencies (channels), moderation actions and remote file operations over TCP; it does not provide an interactive console of its own. Management actions are issued from the client and enforced by the server handlers.

For client-side usage see [README.md](README.md); for the full command reference see [commands.md](commands.md).

## What the server loads

At startup the server locates and loads two dynamic libraries, which must sit next to the server executable (the loader also checks the executable directory, the working directory and the platform library path):

| File | Role |
| --- | --- |
| `srv_core` (`libsrv_core.<so/dylib/dll>`) | Server core library: channels, sessions, packet routing, plugin registration |
| `srv_standard` (`libsrv_standard.<so/dylib/dll>`) | Standard server business: frequencies, users, messages, calls, moderation, remote files |

The server host itself is the `srv` executable (`srv.exe` on Windows).

## Starting the server

```sh
# Default port 50051
./srv

# Override the port with a command-line argument
./srv --port 50051
```

- Listen address: the unspecified dual-stack socket `[::]:<port>`, accepting both IPv4-mapped IPv6 and IPv6 connections.
- Port resolution order: `--port <N>` argument → `SRV_PORT` environment variable → default `50051`.
- The server prints `[srv] listening on [::]:<port> (TCP dual-stack, prost frames)` once the listener is up.

### Environment variables

| Variable | Purpose | Default |
| --- | --- | --- |
| `SRV_PORT` | Default listen port when `--port` is not given | `50051` |
| `TC_SRV_DATA_DIR` | Root directory for persisted files and the VFS index | `~/.terminal_chat/server/` |
| `LANGUAGE` / `LC_ALL` / `LC_MESSAGES` / `LANG` | Locale for server-pushed response messages; resolved in that priority order, falling back to English | English |

Server message localization follows the server process's own locale only; the client does not send its language to the server, and the handshake protocol is unchanged.

## Persisted data and garbage collection

All persisted state lives under the data root (`TC_SRV_DATA_DIR`, otherwise `~/.terminal_chat/server/`):

```
<data-root>/
  chunks/<sha256-hex>   # content-addressed file blocks, written on upload
  index.yaml            # VFS tree index per frequency, persisted incrementally
```

- **Content-addressed blocks:** each uploaded block is stored by its SHA-256 hash; identical content is not duplicated.
- **VFS index:** the per-frequency shared file tree is serialized to `index.yaml` after every change.
- **Garbage collection (GC):** files are kept for 14 days, judged by `modified_at` (last-modified time, not the unreliable `atime`). A background heartbeat checks once every 24 hours; entries older than the threshold are removed, and any blocks no longer referenced by a surviving entry are cleaned up.
- **Backup / migration:** stop the server, then back up the whole data root directory; restoring it brings the file store and VFS index back together.

## Runtime state

- **Sessions:** each accepted connection maps a peer `ip:port` to the username reported in the handshake. The full identity used across the system is `user@ip`.
- **Frequencies:** each frequency tracks its members, creator, moderators, banned identities and per-user mute expiry (Unix seconds, `0` = unmuted).
- **Shared file system:** the remote file tree is shared within a frequency; uploads, downloads and directory operations act on that frequency's VFS.
- **Notifications:** pending message / call / moderation notifications are cached per user and pushed through the `notification_push` channel; the client pulls them with `notifications`.

## Moderation

The server exposes no separate admin shell. Moderation commands are run from the client and validated inside the frequency:

| Command | Action | Requirement |
| --- | --- | --- |
| `op <USER>` | Grant moderator rights | Frequency moderator / creator |
| `deop <USER>` | Revoke moderator rights | Moderator; the creator cannot be removed |
| `trop <USER>` | Transfer creator rights | Creator |
| `kick <USER>` | Kick a user from the frequency | Moderator |
| `ban <USER>` / `unban <USER>` | Ban or lift a ban | Moderator |
| `mute <USER>` / `unmute <USER>` | Mute or unmute a user | Moderator |

`<USER>` is the full `name@ip` identity. See [commands.md](commands.md#frequencies--member-management) for parameters and aliases.

## Logs

`[srv] ...` lines go to standard output / standard error and cover: listener startup, plugin load, handshakes, session registration and removal, push registration/removal, disconnects, and accept or write errors. There is no structured log file; redirect output if you need to retain a record.

## Wire protocol

Custom frames, no gRPC/tonic dependency:

- Frame: `u32` big-endian length prefix followed by prost-encoded message bytes.
- Handshake: client sends `ConnectRequest`; server replies with `ConnectResponse`.
- Data: both sides exchange `models.packet.Packet`; the server routes each packet by its channel to the registered handler.
- Disconnect: client sends `DisconnectRequest`; the server replies with `DisconnectResponse` before closing the connection and deregistering the session.

## Contents of the server release package

The `srv` release archive contains:

- The `srv` server executable (`srv.exe` on Windows)
- `srv_core` core dynamic library
- `srv_standard` standard server plugin dynamic library
- This server guide and the project `README.md`
- `LICENSE` (MIT)
