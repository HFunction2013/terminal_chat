# Crate duplication inventory (#170)

Shared pieces live once in `cli-core-types`, `srv-core-types`, `standard-protos`,
`net-frame` and workspace dependencies. `cli-core` / `srv-core` keep thin
mirror wrappers because their cdylib FFI surfaces differ. Remaining duplicated
helpers (`cmp_version` in srv-core, small path/metric helpers) are documented
here; moving them into a common crate was evaluated and skipped to preserve the
existing cdylib ABI and avoid an extra crates dependency layer.

## Applied extraction: `tc-common` (#170)

The following helpers were duplicated across hosts/plugins and now live once in
`crates/tc-common`:

| Helper | Used by |
| --- | --- |
| `data_dir()`, `server_data_dir()`, `workspace_state_dir()` | `cli`, `cli-core`, `srv`, `srv-standard` |
| `now_secs()` | available to hosts/plugins |
| `sanitize_log()` | feedback pipeline (#184) |

Binary/build impact: `tc-common` is a `rlib` with no dependencies, so it adds one
small crate to the build graph and removes four copies of the directory rules.
The cdylib ABI is untouched — plugins only gained a plain Rust dependency.

Remaining duplication (tracked, not yet merged): `cli-standard/src/local.rs`
keeps its portable-mode directory logic because `PORTABLE yes` intentionally
relocates the state root next to the executable.
