# Server configuration

Everything the server needs is decided by command-line arguments, environment variables, an optional startup file `tcsrvinit.toml`, and the plugins that file loads. The file is meant for things a supervisor cannot express with environment variables: which plugins to start, who may connect, and whether a connection password is required.

## Port and listen address

| Setting | How to set it | Default |
| --- | --- | --- |
| Port | `--port <N>` argument, else `SRV_PORT`, else `port` in `tcsrvinit.toml`, else built-in default | `50051` |
| Listen address | fixed: the unspecified dual-stack socket `[::]` | — |

The server binds `[::]:<port>`, which accepts IPv6 and IPv4-mapped IPv6 connections. It does not bind a specific interface; restrict access with a firewall or run it inside a container network if you need isolation.

```sh
tcsrv                      # default 50051
tcsrv --port 60000         # explicit port
SRV_PORT=60000 tcsrv       # port from the environment
```

The listener is announced once it is up:

```
[srv] listening on [::]:60000 (TCP dual-stack, prost frames)
```

## Startup file (`tcsrvinit.toml`)

The server reads an optional TOML file at startup and then never looks at it again: edit it, restart to apply. Two locations are consulted, and **for every key the later file wins**:

1. `<data dir>/tcsrvinit.toml` — the same root as `chunks/` and `logs/`.
2. `./tcsrvinit.toml` — the working directory of the process, so one deployment can override the volume's defaults.

Without the file, the server loads `srv_standard` and accepts every connection — exactly the behaviour of earlier releases.

```toml
port = 60000        # optional; --port and SRV_PORT still win
data_dir = "portable"   # optional; portable | non_portable (default)

[plugins]
load = ["srv_standard"]

[access]
mode = "allow"
ips = ["10.0.0.0/8", "203.0.113.7", "2001:db8::/32"]
password = "choose-a-strong-password"

[certificate]
cert = "/etc/terminal_chat/server.pem"
key = "/etc/terminal_chat/server-key.pem"
```

### `port` and `data_dir`

`port` sets the default listen port; precedence is `--port` flag → `SRV_PORT` environment variable → `tcsrvinit.toml` `port` → `50051`. `0` or values above 65535 are startup errors.

`data_dir` selects where the server keeps `chunks/`, `index.yaml`, `logs/` and its startup file: `non_portable` (default) keeps the `TC_SRV_DATA_DIR` / `~/.terminal_chat/server` rule, while `portable` resolves the data directory to a `terminal_chat` folder next to the running executable. Because the working-directory `./tcsrvinit.toml` is read first to discover this mode, put `data_dir = "portable"` there when switching an existing installation. Any other value is a startup error.

### `[plugins] load`

Library names, loaded in the order written. `srv-standard` and `srv_standard` are the same library, and duplicates are ignored. Leaving the key out — or writing an empty list — falls back to `srv_standard`, so the server always has at least one plugin.

If **any** listed plugin fails to load, the process prints the loader error and exits with status 1: a server that silently runs without its storage plugin would accept connections it cannot serve.

### `[access] mode` and `ips`

| `mode` | Behaviour |
| --- | --- |
| `off` (default) | Every peer is accepted; `ips` is ignored |
| `deny` | Peers matching any entry of `ips` are dropped, everyone else is accepted |
| `allow` | Only peers matching an entry are accepted — **plus loopback**, which is always accepted |

Aliases are accepted for convenience: `blacklist`/`block` mean `deny`, `whitelist` means `allow`, `none` means `off`.

`ips` entries are single addresses (`203.0.113.7`) or CIDR blocks (`10.0.0.0/8`, `2001:db8::/32`), IPv4 or IPv6. Since the listener is dual-stack, an IPv4 peer arrives as `::ffff:1.2.3.4`; the server folds that form to plain IPv4, so one IPv4 rule matches both. A rule never matches across families: a `10.0.0.0/8` entry does not match a native IPv6 peer.

Loopback is spared only in `allow` mode. That is deliberate: an empty or mistyped allow list must not lock the operator out of their own machine. In `deny` mode `127.0.0.1` is an ordinary address, so listing it blocks local clients too — useful for testing the filter.

### `[access].password`

Optional shared password. When set, the server advertises `password_required = true` in its successful `ConnectResponse` and validates a `ConnectAuthRequest` frame sent by the client **inside the encrypted session**, after ECDH session keys are installed but before any session, pusher or command is served. When the password is missing or wrong, the server returns an encrypted `ConnectAuthResponse` with `server password is incorrect`, logs `[srv] rejected <peer>: wrong password`, and closes the connection.

The value must be non-empty after trimming; an empty or whitespace-only password is a startup error. Later startup files override earlier ones like every other key. Client credentials come from the global option `SERVER_PASSWORD` or the password field in the unified `connect` form. Logs and `describe()` only report `password=set` / `password=off` and never print the password; clients show `******` for `SERVER_PASSWORD` in `show globals`.

### `[certificate]` cert and key

Optional. When both paths are present, the server loads the PEM certificate chain (leaf first, intermediates after) and the matching PKCS#8 private key at startup, and signs the handshake transcript in every `ConnectResponse`. Clients with `VERIFY_SERVER_CERTIFICATE=on` verify the chain (against the built-in Mozilla roots or `SERVER_CA_CERTIFICATE`), the host name, and that signature. Supported private keys are Ed25519, ECDSA P-256, and RSA in PKCS#8 (`BEGIN PRIVATE KEY`) form. Both keys must be configured together; a partial or invalid section is a startup error. Without this section the server sends no certificate, and clients with verification off keep connecting as before.

Rejection happens after `accept` and before the handshake: no session is created and no plugin sees the peer. The server writes one plaintext `ConnectResponse` carrying the reason before closing, so the client prints

```
127.0.0.1:50051: connection refused: this address is not allowed by the server's access policy
```

A client that only sees a closed socket — an older server, or a firewall dropping the reply — prints a hint that the address is probably not on the allow list instead of a bare read error. Every rejection is logged on the server:

```
[srv] rejected [::ffff:203.0.113.9]:51820: access policy denies it
```

### Invalid files

The file is parsed strictly. Anything the server cannot honour — an unknown `mode`, an unparsable address, a prefix longer than `/32` or `/128`, `ips` without `mode`, a key that does not exist — is a startup error naming the file and the offending entry:

```
[srv] init config: tcsrvinit.toml: [access].ips[0]: `10.0.0.0/33`: /33 is longer than the /32 limit here
```

The server never guesses: a typo must not quietly become "allow everyone". A copy of the annotated file ships as `examples/tcsrvinit.toml`, and `schemas/tcsrvinit.schema.json` gives editors completion and validation.

## Data directory

| Variable | Purpose | Default |
| --- | --- | --- |
| `TC_SRV_DATA_DIR` | Root for persisted upload blocks, the VFS index and log files (ignored in `portable` mode) | `~/.terminal_chat/server/` |

The same variable is honoured by both the host (log files) and the `srv-standard` plugin (blocks and index), so setting it once keeps everything in one place:

```
<data>/
  chunks/<sha256>                 # content-addressed upload blocks
  index.yaml                      # per-frequency virtual filesystem index
  logs/<YYYY-MM-DD>/<pid>-<HHMMSS>.log
  tcsrvinit.toml                  # optional startup file, see above
```

Point it at a real volume in production, for example `TC_SRV_DATA_DIR=/var/lib/terminal-chat`.

## Logging

| Variable | Values | Default |
| --- | --- | --- |
| `TC_SRV_LOG_LEVEL` | `error`, `warn`, `info`, `verbose`, `silly` | `info` |

The level filters what is written to the per-run log file. Standard output always receives every line, so an operator watching the process still sees the full stream. See [operations](operations.md#log-files) for the file layout and how to find the log of a past run.

## Language of server messages

Server-pushed responses (welcome message, frequency and file errors) follow the server process locale, resolved in GNU order `LANGUAGE` → `LC_ALL` → `LC_MESSAGES` → `LANG`, falling back to English. The client does not send its interface language during the handshake, so a Japanese client talking to an English server still receives English server text.

```sh
LANGUAGE=zh-cn tcsrv        # server-side messages in Simplified Chinese
LANGUAGE=ja-jp tcsrv        # server-side messages in Japanese (xx-xx form; short `ja` also accepted)
```

## Libraries that must sit next to the executable

The host resolves two dynamic libraries at startup:

| File | Role |
| --- | --- |
| `srv_core` (`libsrv_core.so` / `.dylib` / `.dll`) | Channel registry, session table, packet router, plugin loading, pusher |
| `srv_standard` (`libsrv_standard.so` / `.dylib` / `.dll`) | Frequencies, users, messaging, calls, moderation, remote files |

The loader searches the executable directory, the working directory and the platform library path. A missing or mismatched pair fails at startup with a `NotFoundError` / `AmbiguousError` message naming the library.

## Verifying a configuration

1. Start the server and confirm the `listening on` line and the log-file path line.
2. From a client: `setg USERNAME tester`, `setg SERVER 127.0.0.1`, `connect`. A successful connect prints the welcome message pushed by the server.
3. Check `<data>/logs/<today>/` contains a file whose size grows while clients connect and disconnect.
