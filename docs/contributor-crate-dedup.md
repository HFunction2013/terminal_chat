# Crate duplication inventory (#170)

Shared pieces live once in `cli-core-types`, `srv-core-types`, `standard-protos`,
`net-frame` and workspace dependencies. `cli-core` / `srv-core` keep thin
mirror wrappers because their cdylib FFI surfaces differ. Remaining duplicated
helpers (`cmp_version` in srv-core, small path/metric helpers) are documented
here; moving them into a common crate was evaluated and skipped to preserve the
existing cdylib ABI and avoid an extra crates dependency layer.
