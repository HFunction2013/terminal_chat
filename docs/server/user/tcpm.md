# Server plugin registry (`tcpm-srv`)

`tcpm-srv` lets clients browse, install, remove and publish server plugins. It
ships in the server package (`plugins/tcpm_srv.*`) and registers five channels:

| Channel | Request | Response |
| --- | --- | --- |
| `tcpm_list` | `ListRequest` | `ListResponse` |
| `tcpm_installed` | `InstalledRequest` | `InstalledResponse` |
| `tcpm_install` | `InstallRequest` | `InstallResponse` |
| `tcpm_remove` | `RemoveRequest` | `RemoveResponse` |
| `tcpm_publish` | `PublishRequest` | `PublishResponse` |

## Registry location

The registry is a directory:

```
<registry>/plugins/<name>/<version>/manifest.toml
<registry>/plugins/<name>/<version>/<dylib>
```

`TC_TCPM_REGISTRY_DIR` overrides it; otherwise it is
`~/.terminal_chat/server/registry`. Installing copies the library and the
manifest into `<exe>/plugins/<name>/`, the layout the server loader scans, so a
restart of the server activates the plugin. Removing deletes that directory.

## Publishing to the server

Publishing is driven from a client with `tcpm publish ...` (see
[the client guide](../../client/user/tcpm.md)). The server buffers chunks per
`sender|name|version` in memory, verifies the SHA-256 on the last chunk, and
only then writes `manifest.toml` and the library. Paths containing `/` or `\`
are rejected so a manifest cannot escape its directory.

Incomplete uploads are dropped when the plugin unloads; nothing partial reaches
disk.
