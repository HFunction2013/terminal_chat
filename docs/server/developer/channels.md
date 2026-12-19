# Channels

A **channel** is the routing key of a packet: the host hands `packet.channel` to `srv-core`, which dispatches to the handler registered for that name. Channels are the only extension point for server behaviour, so choosing their names is an API decision.

## Registering

Registration happens in `on_init_plugin`, through the `tc_register_channel` symbol exported by `srv-core`:

```rust
let register: RegisterChannelFn = unsafe { lib.get(b"tc_register_channel\0")? };
let meta = ChannelMetadata {
    name: "create_freq".into(),
    description: "Create a frequency".into(),
    // whether the channel requires an authenticated session
    requires_session: 1,
};
register(&meta, handle_create_freq as *const ());
```

Return `Result::success()`; a duplicate name fails registration, which is deliberate — two plugins must not silently share a channel. Name conflicts are visible at load time in the server log rather than as mysterious routing later.

## Handler shape

A handler receives the decoded request bytes and the calling session, and returns encoded response bytes:

```rust
extern "C" fn handle_create_freq(payload: &[u8], session: &SessionInfo) -> Vec<u8> {
    let req = CreateFreqRequest::decode(payload).unwrap_or_default();
    let resp = CreateFreqResponse { status: /* … */ };
    resp.encode_to_vec()
}
```

Rules:

- **Pure where possible.** Read plugin state, compute, write plugin state, return bytes. Do not block on network I/O.
- **Errors are data.** Return an encoded response with a status/message field so the client can localise it; the host logs only transport-level failures.
- **Never trust the sender field.** The host rewrites `packet.sender` to `user@ip`; use the session view for identity checks.
- **No ordering guarantees.** Requests from one client arrive in order, but handlers for different sessions run on different threads. Protect shared state with a mutex or an actor; do not assume a global lock is held for you.

## Channel naming conventions in `srv-standard`

| Prefix / name | Meaning |
| --- | --- |
| `create_freq`, `join_freq`, `leave_freq`, `delete_freq` | Frequency lifecycle |
| `send_message`, `reply` | Messaging |
| `op`, `deop`, `kick`, `ban`, `mute` … | Moderation |
| `fs_list`, `fs_read`, `fs_write`, `fs_mkdir` … | Remote filesystem |
| `notification_push` | Server → client push envelope (reserved) |

Prefix families keep the registry readable and make it obvious which module owns a channel. Reserve `notification_push`: it is the client-side push channel and must not be used for request/response traffic.

## Unregistering

`on_shutdown_plugin` should unregister every channel the plugin registered. The host also drops the plugin's entry on unload, but explicitly removing handlers makes the lifecycle symmetric and keeps a reload from inheriting half a registry.

## Testing a channel

- Unit-test the handler directly: encode a request, call it with a fabricated `SessionInfo`, decode the response.
- End-to-end, use the `tester` crate: it starts a real `tcsrv` and `tccli` pair and drives the command that reaches your channel. Prefer this for anything that touches frequency state or the filesystem.

## tcpm channels

`tcpm-srv` adds `tcpm_list`, `tcpm_installed`, `tcpm_install`, `tcpm_remove` and
`tcpm_publish`. See [tcpm](../../client/developer/tcpm.md) for the message flow
and the registry layout.
