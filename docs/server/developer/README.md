# Server plugin developer guide

A server plugin is a `cdylib` loaded by `tcsrv` through `srv-core`. It receives decoded packets, applies business rules, and returns response bytes; it never touches sockets, framing or encryption — those belong to the host and `srv-core`.

Read this page, then [channels](channels.md), [packets and sessions](packets-and-sessions.md) and [logging](logging.md). For the client side of a feature, see the [client developer guide](../../client/developer/README.md).

## What a plugin must provide

| Symbol | Type | Purpose |
| --- | --- | --- |
| `get_plugin_metadata` | `GetPluginMetadataFn` | Return `name`, `dylib_name`, optional version constraints |
| `on_init_plugin` | `OnInitPluginFn` | Register channels and handlers; runs once, before any packet arrives |
| `on_shutdown_plugin` | `OnShutdownPluginFn` | Optional cleanup; called when the plugin is unregistered |
| channel handlers | `ChannelHandlerFn` | One per registered channel; receive the decoded packet, return response bytes |

All symbols cross a C ABI produced by `safer-ffi` + `hook_macro`. Types live in `srv-core-types`; function-pointer aliases are generated from the core source by its `build.rs`, so adding a hook to `srv-core` automatically gives plugins a matching `…Fn` alias. Most `srv-core` exports are wrapped in `#[register_hook]`, so plugins (and the host) can also resolve `register_before_<name>`, `register_on_<name>`, `register_after_<name>` and `clear_<name>_hooks` to observe or short-circuit them; `set_channel_handler` (function-pointer argument) and the raw `tc_srv_pusher_*` helpers are intentionally plain C exports. See [hooks](../../contributor/architecture.md#hooks).

## Minimal plugin skeleton

```rust
use safer_ffi::ffi_export;
use srv_core_types::{ChannelMetadata, RegisterChannelFn};

#[ffi_export]
fn get_plugin_metadata(out: Out<'_, PluginMetadata>) -> Result { /* name + dylib_name */ }

#[ffi_export]
fn on_init_plugin(meta: HostMetadata) -> PluginResult {
    // resolve `tc_register_channel` from srv_core, then register each channel
    register(&"chat".into(), handle_chat);
    PluginResult::success()
}
```

Register the library in the workspace and point the host at its dylib name; `srv-core` loads it from the same search path as `srv_standard`.

## The contract in one paragraph

The host decodes a frame into `protos::models::packet::Packet`, normalises `sender` to `user@ip`, and calls `on_recieve_packet`. `srv-core` looks up the packet's `channel` in its registry and invokes the handler with the request bytes and a session view. The handler returns response bytes (or an error string). The host writes the response back through the same encrypted frame codec. Anything a handler wants to push asynchronously (a message to another user, a notification) goes through `srv-core`'s pusher primitives, not through a direct socket write.

## Rules that keep the architecture intact

1. **No sockets, no keys.** A plugin never opens a `TcpStream` and never sees the session cipher. If you need to reach a client outside a request/response cycle, use `tc_srv_pusher_push` (one user) or `tc_srv_pusher_broadcast` (all online).
2. **Bytes in, bytes out.** Handlers receive prost-encoded request bytes and return prost-encoded response bytes; the proto package is the contract.
3. **State belongs to the plugin, not the host.** Frequencies, bans, mutes and the VFS index live in `srv-standard`; the host only knows sessions and channels.
4. **Persist under the data root.** Use `TC_SRV_DATA_DIR` (or `~/.terminal_chat/server`) so operators can back up one directory.
5. **Log through the host primitives.** Do not write your own file layout; see [logging](logging.md).
6. **Declare what you register.** Channels, and any future registrable concept, must be removable in `on_shutdown_plugin` so unloading does not leave dangling handlers.

## Where to look in the reference plugin

| Concern | File in `crates/plugins/srv-standard/src/` |
| --- | --- |
| Plugin metadata and channel table | `lib.rs` |
| Frequency lifecycle, membership, moderation | `freq.rs`, `moderation.rs` |
| Messaging and notifications | `message.rs`, `notify.rs` |
| Remote virtual filesystem | `fs.rs`, `storage.rs` |
| Persistence and GC | `storage.rs` |
