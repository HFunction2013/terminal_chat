# Server user guide

The server relays messages, calls, frequencies (channels), moderation actions and remote file operations over TCP. It has no interactive console: moderation and file operations are issued from a client and validated by server-side handlers.

If you have never run it before, work through this page top to bottom; configuration details live in [configuration](configuration.md), long-running operations in [operations](operations.md). Client usage is documented in the [client user guide](../../client/user/README.md).

## What you are starting

| Piece | File | Role |
| --- | --- | --- |
| Host | `tcsrv` (`tcsrv.exe`) | TCP listener, handshake, per-connection sessions, packet dispatch, disconnect cleanup |
| Core library | `srv_core` | Channel registry, session table, packet router, plugin loading, push fan-out |
| Standard plugin | `srv_standard` | Frequencies, users, messaging, calls, moderation, remote virtual filesystem |

The three must come from the same build; the host loads the two libraries from the executable directory, the working directory or the platform library path. A missing library stops startup with a `NotFoundError` naming it.

## Quick start

```sh
# 1. Start the server (default port 50051)
./tcsrv

# 2. In another terminal, point a client at it
tccli
tc> /setg USERNAME tester
tc> /setg SERVER 127.0.0.1
tc> /connect

# 3. Create a frequency and talk
tc> /create general
tc> /join general
tc> /msg hello everyone
```

After step 1 the server prints:

```
[srv] srv-standard loaded.
[srv] listening on [::]:50051 (TCP dual-stack, prost frames)
```

After step 2 the client shows the server's welcome message, which proves the handshake, key agreement and encrypted frame path all work.

## Concepts you will meet

- **Session** — one accepted TCP connection, identified in the log by peer `ip:port` and in the system by `username@ip`.
- **Frequency (freq)** — a chat/call room with members, a creator, moderators, a ban list, per-user mute expiry and an optional password.
- **Virtual filesystem** — a per-frequency shared tree backed by content-addressed blocks on disk; uploads and downloads act on the frequency you are in.
- **Notification push** — message, call and moderation events are cached per user and delivered over the `notification_push` channel when the client is online.
- **Moderation** — `op`/`deop`, `trop`, `kick`, `ban`/`unban`, `mute`/`unmute`, all issued from the client and authorised inside the frequency. The full identity (`name@ip`) is the argument.

## Moderation reference

| Command | Action | Requirement |
| --- | --- | --- |
| `op <USER>` | Grant moderator rights | Moderator or creator |
| `deop <USER>` | Revoke moderator rights | Moderator; the creator cannot be removed |
| `trop <USER>` | Transfer creator rights | Creator |
| `kick <USER>` | Remove a user from the frequency | Moderator |
| `ban <USER>` / `unban <USER>` | Ban or lift a ban | Moderator |
| `mute <USER>` / `unmute <USER>` | Mute or unmute | Moderator |

## Wire protocol

Custom frames, no gRPC/tonic dependency:

- Frame: 1-byte type, `u32` big-endian length, then prost bytes.
- Handshake: client `ConnectRequest` (ephemeral X25519 public key) → server `ConnectResponse` (its public key). These two frames are plaintext.
- Keys: X25519 ECDH plus HKDF-SHA256 produce directional AES-256-GCM keys, one per direction.
- Encryption: every later frame is AES-256-GCM (`nonce || ciphertext || tag`, random 12-byte nonce, frame type as AAD). Encryption lives in the shared frame codec (`crates/net-frame`), so plugins never see plaintext on the wire.
- Data: both sides exchange `models.packet.Packet`; the server routes by `channel` to the registered handler.
- Disconnect: client sends `DisconnectRequest`; the server answers `DisconnectResponse`, closes and deregisters the session.

Because the handshake is plaintext, an observer learns the connecting username, platform and client version and could mount an active man-in-the-middle there. Everything after the handshake is encrypted; tunnel the connection (SSH port forwarding, VPN) if the connecting identity must be hidden too.

## What the release archive contains

- `tcsrv` server executable
- `srv_core` and `srv_standard` dynamic libraries
- This guide plus the project `README.md`
- `LICENSE` (MIT)
