# Contributing to Terminal Chat

Thanks for your interest in improving Terminal Chat. This repository is a Rust workspace
(edition 2024, rustc 1.93+) implementing a client, a relay server, shared core cdylibs, and
plugins.

## Before you start

- Search existing issues before opening a new one; for a bug or feature, open an issue first and
  reference it in your commit/PR.
- Report security vulnerabilities privately as described in [SECURITY.md](SECURITY.md), never in
  a public issue.
- Read [AGENTS.md](AGENTS.md) and the [contributor workflow](docs/client/contributor/workflow.md)
  for architecture, generated-code, i18n, testing, and release conventions.
- Keep changes focused and include tests and documentation updates with the code.

## Development setup

Install a stable Rust toolchain that satisfies `rust-version = "1.93"` and Python 3 for schema
validation. On Linux, building the GUI variant also needs the X11/Wayland development headers:

```sh
sudo apt-get install -y --no-install-recommends \
  libx11-dev libxcursor-dev libxrandr-dev libxi-dev libxkbcommon-dev \
  libwayland-dev libgl1-mesa-dev pkg-config
```

Typical local checks (run from the repository root):

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked
cargo check --workspace --all-targets --locked
cargo test --workspace --locked -- --test-threads=1
python3 scripts/validate_schemas.py
```

Enable the repository pre-commit hook once per clone:

```sh
git config core.hooksPath .githooks
```

Heavy workspace builds and large test suites should run on GitHub Actions; keep local work to
light edits, checks, and targeted crate tests. See the contributor workflow for the headless
TUI harness, `tester issue` regression suite, and local `tcmd` launcher.

## Making changes

- Create a topic branch from `main` and open a pull request rather than merging locally with a
  fast-forward.
- Use concise imperative commit messages with a conventional scope/prefix where useful
  (`feat:`, `fix:`, `docs:`, `build:`), and reference the related issue (for example `(#123)`).
- Add or update tests for behavior changes. Fixes should include a regression scenario; see
  `crates/tester/src/issue/` and `docs/client/contributor/workflow.md`.
- Do not commit generated artifacts such as `src/trans.rs`, ICO/ICNS binaries, build output, or
  local data directories. Generated command files carry a `// NOT-MODIFIED-TAG:` header; if you
  hand-edit one, remove that header as documented in the contributor workflow.
- Keep user-facing strings localized in all four host/plugin languages (`en-us`, `zh-cn`,
  `zh-tw`, `ja-jp`) and update `translations.toml` plus schemas as needed.
- Update the three documentation layers (user, developer, contributor) when behavior or public
  contracts change, and add a release note under `docs/release-notes/<tag>.md` for releases.

## Releases

Pushing a `v*` tag triggers `.github/workflows/release.yml`, which builds the platform matrix and
publishes a pre-release using `docs/release-notes/<tag>.md`. The same workflow can be dispatched
manually with a `tag` input to rebuild or supplement assets for an existing release tag without
moving the tag.

## License

By contributing, you agree that your contributions are licensed under the MIT License (see
[LICENSE](LICENSE)).
