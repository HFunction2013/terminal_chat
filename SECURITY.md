# Security Policy

## Supported versions

Security fixes are provided for the latest published release line (`0.1.x`, including the
current beta pre-release). Older preview or beta builds are not maintained separately; please
reproduce issues on the latest GitHub release before reporting when possible.

## Reporting a vulnerability

**Do not open a public issue, discussion, or pull request with exploit details or sensitive
reproduction data.**

Report vulnerabilities privately through GitHub's **Report a vulnerability** form in the
repository's **Security** tab (private vulnerability reporting). Please include:

- affected version, tag/commit, operating system, and front-end (REPL / TUI / GUI / server);
- a concise description of the impact and attack scenario;
- reproduction steps or a proof of concept;
- any known mitigations or related configuration details.

If private vulnerability reporting is unavailable, contact the maintainer
[@HFunction2013](https://github.com/HFunction2013) through GitHub to arrange a private channel
before sharing details. Do not include secrets, user data, or exploitation details in a public
issue.

Please allow reasonable time for triage, a fix, and coordinated disclosure. Credit can be
included in the release notes if desired.

## Scope

In scope: the client and server binaries, plugin loading and FFI boundaries, the wire protocol
and session encryption, remote file operations, release workflows, and repository scripts.

The handshake is unauthenticated and carries ephemeral public keys by design; the documented
threat model and known handshake tradeoff live in
[docs/client/contributor/architecture.md](docs/client/contributor/architecture.md). Reports
should describe an impact beyond that documented model.

For vulnerable third-party dependencies without a demonstrated impact in Terminal Chat, please
also report upstream; we still welcome a private note so we can update the dependency.
