# tcpm: plugin manager internals

Two plugin crates plus two proto crates implement the plugin manager (#181).

| Crate | Kind | Role |
| --- | --- | --- |
| `crates/protos/tcpm-protos` | proto | registry messages (`tcpm` package) |
| `crates/protos/tcpm-dev-protos` | proto | chunked publish messages (`tcpm.dev` package) |
| `crates/plugins/tcpm-srv` | server plugin | serves the five `tcpm_*` channels, owns the registry directory |
| `crates/plugins/tcpm-dev` | client plugin | the `tcpm` command group and TUI menu entries |

## Wire flow

All four RPCs follow the standard packet convention: the request proto is
encoded, base64-encoded into `Packet.payload`, and the handler answers with a
base64-encoded response proto. `tcpm-dev` reuses the host symbol
`server_request`; `tcpm-srv` decodes with its own `rpc_handler!` copy (the macro
in `srv-standard/src/lib.rs` is crate-local and deliberately not exported).

`tcpm_publish` is the only multi-round trip: each chunk is one request, the
server keys buffers by `sender|name|version`, and the last chunk triggers the
SHA-256 check and the disk write.

## Registry sources

`tcpm-dev/src/source.rs` resolves `REGISTRY` in this order:

1. `TC_TCPM_REGISTRY` (tests/CI),
2. the `REGISTRY` global option read through the `get_global_option` hook,
3. nothing — the plugin reports "no registry configured" instead of inventing a
   default.

Values are either a local directory or a GitHub repository
(`https://github.com/O/R`, `github.com/O/R`, `gh:O/R`). GitHub access always
shells out to `gh` (per project policy: GitHub operations use the CLI), and the
bundle asset `plugins-<os>-<arch>.tar.gz` is unpacked into
`~/.terminal_chat/tcpm-cache/<owner>_<repo>/`.

## Host integration

`tcpm-dev` registers, at init:

* the `REGISTRY` option key, so `show options` documents it;
* four dictionary rows (`tcpm.group`, `tcpm.menu.*`) through
  `register_i18n_entry` — the same runtime-override path user dictionaries use;
* three TUI menu entries in the `Plugins` group, accelerators on `M`.

Because every registration goes through the host hooks, unloading `tcpm-dev`
removes its menu entries, option key and dictionary rows with the plugin.

## Release layout

The release workflow publishes, per platform:

* `terminal-chat-cli-*` — includes `plugins/tcpm_dev.*`;
* `terminal-chat-srv-*` — includes `plugins/tcpm_srv.*`;
* `terminal-chat-tcpm-dev-*` — the standalone `tcpm-dev` package
  (`plugins/tcpm-dev/<version>/manifest.toml` + library), usable as a registry
  entry;
* `plugins-*` — the registry bundle consumed by a GitHub `REGISTRY`.
