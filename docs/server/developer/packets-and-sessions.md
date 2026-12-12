# Packets, sessions and pushes

This page follows one request from the socket to your handler and back, then covers the two ways a server can talk to a client outside that cycle.

## Request lifecycle

1. **Frame in.** The host reads a frame from the encrypted codec (`crates/net-frame`). After the handshake, the payload is already decrypted — no plugin ever sees ciphertext.
2. **Decode.** `protos::models::packet::Packet` is decoded: `channel`, `sender`, base64 `payload`, `timestamp`, `seq`.
3. **Session lookup.** The host maps peer `ip:port` to the session created at handshake time and normalises the identity to `user@ip`.
4. **Route.** `srv-core` finds the handler registered for `packet.channel` and calls it with the base64-decoded payload.
5. **Handle.** Your plugin decodes its own proto message, mutates state, and returns response bytes.
6. **Respond.** The host wraps the bytes in a response `Packet` carrying the same `seq`, encodes it, and writes it through the encrypted codec. The client matches the `seq` to the request it is waiting for.

A packet with an unknown channel is dropped with a log line; it is never broadcast or guessed at.

## Session model

| Field | Meaning |
| --- | --- |
| peer | `ip:port` of the TCP connection, the key for the pusher registry |
| username | Reported in the handshake (`sync_keys["username"]`), defaulting to `anonymous` |
| full identity | `username@ip`, the value used by every command that takes a user |
| pusher | Optional `mpsc::Sender<Vec<u8>>` registered by the host, used for pushes |

Sessions are created on handshake, registered in `srv-core`, and removed on disconnect. A disconnect is detected either by an explicit `DisconnectRequest`, by a read error/timeout, or by the OS closing the socket; all three paths converge on the same cleanup, which also unregisters the pusher.

Because identity is `user@ip`, the same nickname from two machines is two distinct users. Nothing prevents nickname reuse; moderation targets the full identity.

## Pushing without a request

Two primitives in `srv-core` reach a client outside the request cycle. Both take an already-encoded frame payload; `srv-core` only fans it out:

```c
int tc_srv_pusher_push(const char *user, const uint8_t *bytes, uint32_t len);   // user@ip
int tc_srv_pusher_broadcast(const uint8_t *bytes, uint32_t len);              // all online
int tc_srv_pusher_online(void);                                               // count
```

- `push` returns 1 when the frame was queued to that session, 0 when the user is offline. Notifications therefore need a durable queue in the plugin, which `srv-standard` keeps per user.
- `broadcast` returns how many sessions accepted the frame — useful for “server announcement” style messages.
- Pushes are **fire-and-forget**: a slow client's channel may fill, and the send then fails without retry. Treat pushes as best-effort and keep the durable copy for the next login.
- The client identifies pushes by `channel == "notification_push"`; it parses the notification proto and turns it into one display line. Do not send request/response traffic on that channel.

## Backpressure and timeouts

- Each connection has a read timeout (300 s); an idle-but-open connection is not an error.
- The client waits up to 60 s for a response to a given `seq`; a handler that exceeds that leaves the client reporting a timeout even if it later completes. Keep handlers fast and move long work to a background thread that pushes the result.
- Writes are synchronous per session; a blocked write only stalls that session.

## What not to do

- Do not keep a `TcpStream` in plugin state — the host owns it and may close it at any time.
- Do not assume a session still exists between two pushes; re-check with `has_session`.
- Do not encode responses as plain text strings: clients decode protos and fall back to an empty response on failure, which looks like “the command did nothing”.
