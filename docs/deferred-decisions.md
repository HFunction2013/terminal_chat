# Deferred decisions

This list tracks work items that are blocked on a product/design decision. They stay open
until the reporter replies; do not implement the contested part on a guess. Items whose
core behavior is unambiguous may proceed with the contested detail left out and recorded here.

| Issue | Blocking question | Status |
|---|---|---|
| #164 | What is the third plugin search directory? The handwritten list duplicates the second. | Decided: use a `TC_PLUGIN_DIR` environment-variable directory (skipped when unset). Order: `<exe dir>/plugins` → `<$TC_DATA_DIR>/plugins` (when `TC_DATA_DIR` is set) → `$TC_PLUGIN_DIR`. |
| #163 | Port precedence among `tcsrvinit.toml`, `--port` flag and `SRV_PORT` env var. | Decided: precedence `--port` flag > `SRV_PORT` env > `tcsrvinit.toml` `port` > `50051`; portable data dir resolves to `terminal_chat` next to the executable; `data_dir` values `portable` / `non_portable` (default). |
| #169 | Exact reserved internal prompt namespace name (`internal` vs `_internal`). | Decided: reserve `internal` (no leading underscore). |
| #175 | Whether the connect flow should merge server/username into one titled form, or stay sequential. | Decided: keep the connect flow sequential; only align the local/remote file picker style. |
| #176 | Hard size targets per artifact; whether `panic=abort` and full LTO are acceptable. | Decided: no hard numeric gate; record baseline sizes, use `lto = "thin"` and `strip = true` in release, keep unwinding (no `panic=abort`). |
| #177 | Remote file lock storage: in-memory on the server (cleared on restart) vs. persisted lock state. | Decided: in-memory lock table on the server; locks clear on disconnect and on restart. |
| #180 | User-supplied translations: override built-in entries, or only fill missing keys? | Decided: user entries only fill missing keys; built-in entries win. |
| #181 | tcpm registry backend: GitHub Releases, custom HTTP registry, or local plugin-dir registry; release packaging layout. | Decided: GitHub Releases as the registry backend; assets laid out as `plugins/<name>/<dylib>` with a manifest. |
| #182 | Update channel semantics (stable/beta/nightly?) and default channel. | Decided: channels `stable` and `beta`, default `stable`; no nightly channel. |
| #183 | Site implementation: PHP template app vs. static HTML+JS; whether the feedback POST endpoint ships now; repo placement (separate repo vs `web/` dir). | Decided: static HTML+JS under `web/` in this repo; no PHP; feedback POST ships in a later step. |
| #184 | Whether the website feedback endpoint is implemented now or stubbed. | Decided: implement client/server mirroring now; the website endpoint is stubbed and wired when the site lands. |
| #185 | GUI toolkit choice: egui / iced / system GTK / skeleton-only this round. | Decided: skeleton-only this round (feature flag + shared TUI harness reuse), no toolkit binding yet. |
| #152 (audit) | `i18n/edit.toml` is vendored framework data: its generated module is written to `OUT_DIR` but never `include!`d by any crate, so missing zh/zh-tw/ja entries do not surface at runtime. | Decided: prune the dead vendored dictionary (`i18n/edit.toml`) and its unused build generator; the four-locale cli/srv host dictionaries and plugin `translations.toml` remain enforced by `validate_schemas.py`. |
| #160 | Should the Windows-style aliases (`del`, `dir`) be registered only on Windows via a platform condition, or statically on every platform (as the current `aliases` field does)? The core table and `commands.schema.json` currently have no platform gate; a conditional mechanism would belong to the `#If`/scoping work tracked in #165. | Decided: keep `del`/`dir` as static aliases on every platform (no platform gate); the `aliases` field and schema stay unchanged. |
| #161 | What "host-side hooks" should `srv-core` expose? `cli-core` has a concrete host callback surface (terminal suspend/resume) plus `#[register_hook]` chains on nearly every export, while `srv-core` has the hook chains on most exports already but no host callback surface, and its pusher (`tc_srv_pusher_*`) and channel-handler (`set_channel_handler` / `clear_channel_handler` / `has_channel_handler`) exports use raw/no-chain signatures. Should #161 only document the existing chains, convert those remaining exports to `#[register_hook]` (and which ABI), or add a specific server host callback (e.g. for shutdown/logging)? | Decided: wrap `clear_channel_handler` / `has_channel_handler` in `#[register_hook]`; keep `set_channel_handler` plain (fn-pointer arg) and `tc_srv_pusher_*` raw (transport ABI); document the hook contract; no new host callback surface. |

## Reconfirmed certain items

The following are explicit in the handwritten checklist and are not blocked:
`#150` per-issue test files, `#151` prior-item sweep, `#152` missing translations, `#153`
msg completion excludes self, `#154` branch display, `#155` key/id leak fallback, `#156`
QUIET self-mute, `#157` key binding split, `#158` interpolated strings, `#159` option
descriptions, `#160` Windows aliases, `#162` shutdown notice, `#165`
default rc + conditionals, `#166` cli PORTABLE, `#167` source/mksource, `#168` LOGLEVEL and
cli log file, `#171` remove `pb_len`, `#172` startup animation/API, `#173` sidebar
click/double-click model, `#174` panel toggles, `#178` packets.yaml + cmd-gen, `#179` tcmd
scaffold, `#186` docs sync.
