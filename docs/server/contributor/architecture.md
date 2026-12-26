# Server architecture

The server is the same **host + core library + plugin** pattern as the client, with a different job: instead of terminal I/O it owns sockets, sessions and fan-out.

## Startup order

1. `tcsrv` resolves the `srv_core` library (`which_dylib`), loads it, and binds the `srv_core` symbols it needs: `load_plugin`, `on_recieve_packet`, `add_session`, `remove_session`, `session_count`, `tc_srv_pusher_register`, `tc_srv_pusher_unregister`.
2. The logging module creates `<data>/logs/<date>/<pid>-<starttime>.log` and installs the level filter; from here every host line goes to stdout **and** the file.
3. The `init` module merges `<data>/tcsrvinit.toml` and `./tcsrvinit.toml` (later wins per key) into `{ plugins, access, port, data_dir, certificate }`. A parse or validation error exits here — see [the user guide](../user/configuration.md) for the grammar.
4. Each name in `plugins` goes through `load_plugin`; the plugin registers its channels in `on_init_plugin`. An empty list falls back to `srv_standard`. The first failure exits non-zero.
5. The listener binds `[::]:<port>` (argument → `SRV_PORT` → 50051).
6. The accept loop starts. For each connection the peer address is checked against the access policy **before** the thread is spawned: a denied peer is closed on the spot, so it never reaches the handshake and never creates a session. Each accepted connection gets its own thread.

Failures are loud and fatal: a missing library, a failed plugin load, or a bind error exits non-zero with a message that names the failing symbol or path. There is no degraded mode where the server runs without at least one plugin, and no mode where a connection is served before the access policy has accepted it.

## Threading model

| Thread | Responsibility |
| --- | --- |
| Main | Setup, then accept loop |
| Per connection | Read frames, handshake, dispatch packets, write responses, detect disconnect |
| Plugin background threads | GC heartbeat, notify retry, anything a plugin starts |
| No shared writer | Each connection writes through its own `TcpFramed`; `srv-core` never writes sockets |

Because each connection has its own reader, handlers for different sessions run concurrently and may touch the same plugin state. `srv-standard` guards its maps with mutexes; a new plugin must do the same or serialise through its own actor.

## Encryption boundary

`crates/net-frame` owns the handshake and cipher state. The server performs the same ECDH steps as the client, installs directional AES-256-GCM ciphers into `TcpFramed`, and from then on every `read_frame` / `write_frame` is transparently encrypted. Neither `srv-core` nor a plugin ever handles ciphertext or keys; they only see decoded protobuf bytes.

The handshake frames themselves are plaintext by design (the client must learn the server's ephemeral key), which is why the docs warn about the connecting identity being observable and recommend tunnelling when that matters. When `[certificate]` is configured, `srv` loads the certificate chain and PKCS#8 key at startup and signs the handshake transcript with `net_frame::cert::ServerIdentity`; the verification side lives in `net-frame` and is enabled by the client option `VERIFY_SERVER_CERTIFICATE`.

## Packet routing

```
frame → Packet::decode → channel lookup → handler(payload, session) → response bytes → frame
```

- `srv-core` keeps a channel registry keyed by name; registration is `tc_register_channel`, removal is part of plugin unload.
- `on_recieve_packet` is the single entry point from the host; it decodes the envelope, normalises `sender` to `user@ip`, and dispatches.
- Unknown channels are dropped and logged; the router never guesses at a prefix.
- Responses reuse the request's `seq`, which is how the client pairs them.

## Sessions and pushes

A session is created on handshake (`add_session`), keyed by peer `ip:port`, carrying the username. On disconnect — explicit request, read error, or timeout — the host removes the session and unregisters its pusher.

Pushers are `mpsc::Sender<Vec<u8>>` values boxed by the host and registered in `srv-core`, which exposes three primitives:

| Primitive | Semantics |
| --- | --- |
| `tc_srv_pusher_push(user, bytes, len)` | Best-effort send to one identity; 0 when offline |
| `tc_srv_pusher_broadcast(bytes, len)` | Fan out to every online session; returns the count |
| `tc_srv_pusher_online()` | Number of registered channels |

These primitives take **already-encoded frame payloads**. Fan-out is a core concern; content is a plugin concern. This split is what lets `srv-standard` implement notifications without knowing how a session writes to a socket.

## What lives where

| Concern | Owner |
| --- | --- |
| Listening socket, accepted streams, frame I/O | `crates/srv` host |
| Channel registry, packet dispatch, session table, pusher registry | `crates/srv-core` |
| Frequencies, membership, moderation, messaging, VFS, persistence | `crates/plugins/srv-standard` |
| Frame layout, handshake, cipher | `crates/net-frame` |
| Log file creation and levels | `crates/srv/src/logging.rs` |

Keeping that table true is the main architectural rule: a patch that writes frames from a plugin, or stores frequency state in the host, is a regression even if it works.

## Hooks

`srv-core` exports use the same `#[register_hook]` chain as `cli-core`: every annotated function (`register_channel`, `on_recieve_packet`, `add_session`, `print_content`, …) gets a `before_<name>` / `on_<name>` / `after_<name>` registration symbol and `clear_<name>_hooks`. Before/On/After hooks receive cloned parameters (`*mut` for Before, `*const` for On/After); returning `true` interrupts the chain. `srv-core-types/build.rs` scans the annotated functions and generates the matching `Before<Name>FnHook` / `On<Name>FnHook` / `After<Name>FnHook` and register types, so host and plugins resolve the registration symbols the same way they resolve plain hooks.

`clear_channel_handler` and `has_channel_handler` are part of the hook surface. `set_channel_handler` stays a plain `#[ffi_export]` because its second parameter is a function pointer, which the hook macro cannot clone into a hook argument; `tc_srv_pusher_*` keeps its raw C ABI for the same transport-level reason and is intentionally outside the chain. There is no server-side equivalent of `cli-core`'s terminal suspend/resume host callback, because the server owns no terminal.
