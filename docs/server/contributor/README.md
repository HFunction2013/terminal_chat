# Server contributor guide

This section is for people changing the server host or `srv-core` itself: the listener, the session lifecycle, the packet router, the plugin loader, and the pusher primitives. To write a plugin instead, start from the [server developer guide](../developer/README.md). Shared tooling (Rust version, `cargo fmt`/`clippy`, CI, the `tester` crate) is documented once in the [client contributor guide](../../client/contributor/workflow.md); this section only adds what differs on the server.

## Reading path

1. [architecture](architecture.md) — startup order, threading model, routing, session and pusher lifecycle, encryption boundary.
2. [workflow](workflow.md) — building and running a server locally, log-driven debugging, what to test where.
3. [server developer guide](../developer/README.md) — the contract a plugin sees; useful context even when you only work on the host.

## Crate map (server side)

| Crate | Role |
| --- | --- |
| `crates/srv` | Host binary `tcsrv`: socket2 dual-stack listener, handshake, per-connection threads, symbol resolution, logging module |
| `crates/srv-core` | cdylib: channel registry, session table, packet router, plugin loading, pusher (`push` / `broadcast` / `online`) |
| `crates/srv-core-types` | ReprC types and generated function-pointer aliases shared with plugins |
| `crates/plugins/srv-standard` | Reference plugin: frequencies, users, messaging, calls, moderation, VFS |
| `crates/net-frame` | Shared frame codec: framing, X25519 handshake, HKDF, AES-256-GCM `TcpFramed` |

## Where to look first

- Listener, handshake and per-connection loop: `crates/srv/src/main.rs`
- Logging (path, levels, dual write): `crates/srv/src/logging.rs`
- Channels and dispatch: `crates/srv-core/src/channels.rs`, `packets.rs`
- Sessions: `crates/srv-core/src/sessions.rs`
- Push primitives: `crates/srv-core/src/pusher.rs`
- Plugin loading: `crates/srv-core/src/plugins.rs`
