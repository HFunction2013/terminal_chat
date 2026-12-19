# Plugin registry (`tcpm`)

`tcpm` installs, removes and publishes plugins from a registry. It is provided
by the separate `tcpm-dev` plugin (`plugins/tcpm-dev/tcpm_dev.*`), so it is
available only while that plugin is loaded.

## Point the client at a registry

There is no built-in registry: you must name one.

```
setg REGISTRY /srv/terminal-chat/registry      # a directory
setg REGISTRY https://github.com/O/R           # a GitHub repository
setg REGISTRY gh:O/R                           # same, short form
```

`getg REGISTRY` prints the current value; `tcpm registry` prints it together
with the plugin directory the client loads from.

A directory registry uses this layout (the server-side `tcpm-srv` produces it):

```
registry/
  plugins/<name>/<version>/manifest.toml
  plugins/<name>/<version>/<dylib>
```

A GitHub registry is served from the newest release of that repository and
expects the `plugins-<os>-<arch>.tar.gz` asset that the release workflow builds.
`tcpm` downloads it with the `gh` CLI (which must be installed and logged in)
and caches the unpacked bundle under `~/.terminal_chat/tcpm-cache/`.

## Commands

| Command | What it does |
| --- | --- |
| `tcpm registry` | Show the registry source and the local plugin directory |
| `tcpm list [QUERY]` | List plugins in the registry, newest version each, filtered by name/tag/description |
| `tcpm installed` | List plugins installed on this client, then on the connected server |
| `tcpm install NAME [VERSION]` | Copy a plugin from the registry into `<exe>/plugins/NAME/` |
| `tcpm install NAME --server` | Ask the connected server to install it there |
| `tcpm remove NAME` | Delete `<exe>/plugins/NAME/` |
| `tcpm remove NAME --server` | Ask the connected server to remove it |
| `tcpm publish FILE --name NAME --version V` | Upload a library into the server registry |

`VERSION` is optional: without it, the highest published version is used.
After installing locally, restart the client or run `load <plugin>` to activate
the plugin; after removing, restart to unload it.

## Publishing

```
tcpm publish target/release/libmy_plugin.so --name my-plugin --version 0.1.0 \
  --description "my plugin" --tag demo --tag tools
```

The library is uploaded in 256 KiB chunks over the `tcpm_publish` channel and
written to the server registry only after the SHA-256 of the whole file matches
what the client reported. `tcpm-srv` must be loaded on the server.

## manifest.toml

```toml
name = "my-plugin"
version = "0.1.0"
description = "my plugin"
author = ""
license = "MIT"
homepage = ""
dylib = "libmy_plugin.so"
tags = ["demo"]
```

`dylib` is a plain file name: it must stay inside the version directory, and
`tcpm` refuses values containing `/` or `\`. `sha256` and `size` are not stored
in the manifest — both sides compute them from the library on disk so a manifest
cannot lie about them.
