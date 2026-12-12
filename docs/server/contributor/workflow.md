# Server contribution workflow

Shared conventions — Rust version, formatting, clippy, commit style, issue-first fixes, CI expectations — are defined once in the [client contributor workflow](../../client/contributor/workflow.md). This page covers only the server-specific loop.

## Build and run

```sh
export PATH="$HOME/.cargo/bin:$PATH"
cargo build --workspace

# Run the server with an isolated data root and verbose file logging
TC_SRV_DATA_DIR=/tmp/tc-dev TC_SRV_LOG_LEVEL=verbose ./target/debug/tcsrv --port 50051
```

Development builds produce `tccli` and `tcsrv` plus `libsrv_core` / `libsrv_standard`. The host resolves libraries from the executable directory, so `target/debug` works without extra environment variables.

## Debugging with logs

The per-run file is the primary tool:

```sh
ls /tmp/tc-dev/logs/$(date +%F)/
tail -f /tmp/tc-dev/logs/$(date +%F)/*.log
```

Handshake failures, session churn and plugin load problems all appear there with a level. Raise `TC_SRV_LOG_LEVEL` to `verbose` while chasing a routing bug; drop it back to `info` for normal runs so the file stays readable.

## What to test where

| Change | Test |
| --- | --- |
| Pure helper (parsing, status calculation) | Unit test in the crate |
| Channel handler behaviour | Unit test the handler with an encoded request and a fabricated session |
| Host/routing/session lifecycle | Live scenario through the `tester` crate (starts real `tcsrv` + `tccli`) |
| Log path or format | Assert the file exists at `<data>/logs/<date>/<pid>-*.log` and contains an expected line |
| Push / broadcast | Register two sender channels in a unit test, or drive two clients in a live scenario |

The `tester` suite (`tester issue run`) is the regression net; a server change that breaks `connect`, frequency lifecycle or the remote filesystem will show up there. Heavy suites belong on CI, not on a laptop.

## Review checklist

- [ ] No socket, cipher or key handling added to a plugin; transport stays in the host/core.
- [ ] New channels registered in `on_init_plugin` and released on shutdown.
- [ ] Plugin state guarded for concurrent handlers.
- [ ] Errors encoded as response data, not panics; a bad packet cannot crash a connection thread.
- [ ] Log lines do not leak passwords or file contents.
- [ ] Data written under `TC_SRV_DATA_DIR`.
- [ ] Docs updated: this section for architecture changes, [server user](../user/README.md) for operator-visible changes.
