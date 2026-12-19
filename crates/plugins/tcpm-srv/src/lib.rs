//! tcpm-srv: server-side plugin manager (#181).
//!
//! Publishes five channels to the server:
//!
//! | channel        | request            | response            |
//! |----------------|--------------------|---------------------|
//! | `tcpm_list`      | `ListRequest`      | `ListResponse`      |
//! | `tcpm_install`   | `InstallRequest`   | `InstallResponse`   |
//! | `tcpm_remove`    | `RemoveRequest`    | `RemoveResponse`    |
//! | `tcpm_installed` | `InstalledRequest` | `InstalledResponse` |
//! | `tcpm_publish`   | `PublishRequest`   | `PublishResponse`   |
//!
//! The registry is a directory (`TC_TCPM_REGISTRY_DIR`, else
//! `<server data>/registry`); installing copies a published plugin into the
//! host plugin directory so the next restart loads it. Publishing accepts
//! chunked uploads and verifies the SHA-256 reported in the manifest before
//! writing anything to disk.

mod registry;

use base64::Engine;
use libloading::{Library, Symbol};
use prost::Message;
use safer_ffi::ffi_export;
use safer_ffi::option::TaggedOption;
use safer_ffi::prelude::*;
use sha2::{Digest, Sha256};
use srv_core_types::channels::ChannelMetadata;
use srv_core_types::packets::{Packet, PacketResult};
use srv_core_types::plugin_fn_types::{ChannelHandlerFn, SetChannelHandlerFn};
use srv_core_types::plugins::{SrvHostMetadata, SrvPluginMetadata, SrvPluginResult};
use srv_core_types::{RegisterChannelFn, Result as SrvResult};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, OnceLock};
use tcpm_dev_protos::{PublishRequest, PublishResponse};
use tcpm_protos::*;

static METADATA: LazyLock<SrvPluginMetadata> = LazyLock::new(|| SrvPluginMetadata {
    name: "tcpm-srv".into(),
    dylib_name: "tcpm_srv".into(),
    version: env!("CARGO_PKG_VERSION").into(),
    author: option_env!("CARGO_PKG_AUTHORS").unwrap_or("").into(),
    description: "server plugin manager: browse, install, remove and publish plugins".into(),
    homepage: "".into(),
    license: option_env!("CARGO_PKG_LICENSE").unwrap_or("UNLICENSED").into(),
    min_host_version: TaggedOption::Some("0.1.0".into()),
    max_host_version: TaggedOption::None,
});

static LIB: OnceLock<Library> = OnceLock::new();

/// Upload buffers keyed by `<sender>|<name>|<version>`.
static UPLOADS: LazyLock<Mutex<HashMap<String, Vec<u8>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn b64d(s: &str) -> Option<Vec<u8>> {
    base64::engine::general_purpose::STANDARD.decode(s).ok()
}

fn b64e(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn request_bytes(p: &Packet) -> Result<Vec<u8>, String> {
    b64d(&p.payload).ok_or_else(|| "payload is not valid base64".to_string())
}

fn respond(resp: &impl Message, msg: &str) -> PacketResult {
    PacketResult::handled_with(msg, b64e(&resp.encode_to_vec()))
}

macro_rules! rpc_handler {
    ($name:ident, $req_ty:ty, $resp_ty:ty, $handler:expr) => {
        extern "C" fn $name(packet: *const Packet) -> PacketResult {
            let p = unsafe { &*packet };
            let bytes = match request_bytes(p) {
                Ok(b) => b,
                Err(e) => return PacketResult::unhandled(format!("bad request: {e}")),
            };
            let req = match <$req_ty as Message>::decode(&bytes[..]) {
                Ok(r) => r,
                Err(e) => return PacketResult::unhandled(format!("bad request: {e}")),
            };
            let resp: $resp_ty = $handler(p.sender.to_string(), req);
            respond(&resp, concat!(stringify!($name), " ok"))
        }
    };
}

fn handle_list(_sender: String, req: ListRequest) -> ListResponse {
    let root = registry::registry_root();
    ListResponse {
        entries: registry::list(&root, &req.query),
        source: root.display().to_string(),
        message: String::new(),
    }
}

fn handle_installed(_sender: String, _req: InstalledRequest) -> InstalledResponse {
    let dir = registry::install_dir();
    InstalledResponse { entries: registry::installed(&dir), plugin_dir: dir.display().to_string() }
}

fn handle_install(_sender: String, req: InstallRequest) -> InstallResponse {
    let root = registry::registry_root();
    let dir = registry::install_dir();
    match registry::install(&root, &dir, &req.name, &req.version) {
        Ok(entry) => InstallResponse {
            success: true,
            message: format!("installed {} {} into {}", entry.name, entry.version, dir.display()),
            entry: Some(entry),
        },
        Err(err) => InstallResponse { success: false, message: err, entry: None },
    }
}

fn handle_remove(_sender: String, req: RemoveRequest) -> RemoveResponse {
    let dir = registry::install_dir();
    if registry::remove(&dir, &req.name) {
        RemoveResponse { success: true, message: format!("removed {}", req.name) }
    } else {
        RemoveResponse { success: false, message: format!("{} is not installed", req.name) }
    }
}

/// Accumulate chunks; verify SHA-256 on the last one before writing.
fn handle_publish(sender: String, req: PublishRequest) -> PublishResponse {
    let Some(entry) = req.entry.clone() else {
        return PublishResponse {
            success: false,
            message: "missing entry".into(),
            ..Default::default()
        };
    };
    if entry.name.is_empty() || entry.version.is_empty() || entry.dylib.is_empty() {
        return PublishResponse {
            success: false,
            message: "manifest needs name, version and dylib".into(),
            ..Default::default()
        };
    }
    if entry.dylib.contains('/') || entry.dylib.contains('\\') || entry.name.contains('/') {
        return PublishResponse {
            success: false,
            message: "manifest paths must stay inside the registry".into(),
            ..Default::default()
        };
    }

    let key = format!("{}|{}|{}", sender, entry.name, entry.version);
    let mut uploads = UPLOADS.lock().unwrap();
    let buf = uploads.entry(key.clone()).or_default();
    buf.extend_from_slice(&req.chunk);

    if !req.last {
        return PublishResponse {
            success: true,
            message: format!("received {} byte(s)", buf.len()),
            sha256: String::new(),
            size: buf.len() as u64,
        };
    }

    let bytes = uploads.remove(&key).unwrap_or_default();
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    let sha256 = format!("{:x}", hasher.finalize());
    if !entry.sha256.is_empty() && entry.sha256 != sha256 {
        return PublishResponse {
            success: false,
            message: format!("sha256 mismatch: got {sha256}"),
            sha256,
            size: bytes.len() as u64,
        };
    }

    let dir = registry::registry_root().join("plugins").join(&entry.name).join(&entry.version);
    if let Err(err) = std::fs::create_dir_all(&dir) {
        return PublishResponse {
            success: false,
            message: format!("{}: {err}", dir.display()),
            sha256,
            size: bytes.len() as u64,
        };
    }
    let manifest = registry::Manifest {
        name: entry.name.clone(),
        version: entry.version.clone(),
        description: entry.description.clone(),
        author: entry.author.clone(),
        license: entry.license.clone(),
        homepage: entry.homepage.clone(),
        dylib: entry.dylib.clone(),
        tags: entry.tags.clone(),
    };
    let written = std::fs::write(dir.join(&manifest.dylib), &bytes).and_then(|()| {
        std::fs::write(dir.join("manifest.toml"), toml::to_string(&manifest).unwrap_or_default())
    });
    match written {
        Ok(()) => PublishResponse {
            success: true,
            message: format!(
                "published {} {} ({} bytes)",
                manifest.name,
                manifest.version,
                bytes.len()
            ),
            sha256,
            size: bytes.len() as u64,
        },
        Err(err) => PublishResponse {
            success: false,
            message: format!("{}: {err}", dir.display()),
            sha256,
            size: bytes.len() as u64,
        },
    }
}

rpc_handler!(on_tcpm_list, ListRequest, ListResponse, handle_list);
rpc_handler!(on_tcpm_installed, InstalledRequest, InstalledResponse, handle_installed);
rpc_handler!(on_tcpm_install, InstallRequest, InstallResponse, handle_install);
rpc_handler!(on_tcpm_remove, RemoveRequest, RemoveResponse, handle_remove);
rpc_handler!(on_tcpm_publish, PublishRequest, PublishResponse, handle_publish);

fn channel_metadata(name: &str, description: &str) -> ChannelMetadata {
    ChannelMetadata {
        name: name.into(),
        channel_type: srv_core_types::channels::channel_type::CHAT,
        description: description.into(),
        version: env!("CARGO_PKG_VERSION").into(),
        author: option_env!("CARGO_PKG_AUTHORS").unwrap_or("").into(),
        capacity: 16,
    }
}

fn register_channel_with_handler(
    lib: &Library,
    metadata: &ChannelMetadata,
    handler: ChannelHandlerFn,
) {
    let register_channel: Symbol<RegisterChannelFn> =
        unsafe { lib.get(b"register_channel") }.expect("Failed to find symbol 'register_channel'");
    let set_channel_handler: Symbol<SetChannelHandlerFn> =
        unsafe { lib.get(b"set_channel_handler") }
            .expect("Failed to find symbol 'set_channel_handler'");

    if register_channel(metadata).code != 0 {
        println!("[tcpm-srv] channel '{}' already registered, skipping.", metadata.name);
        return;
    }
    if set_channel_handler(&metadata.name, handler).code != 0 {
        println!("[tcpm-srv] failed to bind handler for channel '{}'.", metadata.name);
    }
}

#[ffi_export]
pub fn get_plugin_metadata(out: Out<'_, SrvPluginMetadata>) -> SrvResult {
    out.write(METADATA.clone());
    SrvResult::success()
}

#[ffi_export]
pub fn on_init_plugin(h_meta: SrvHostMetadata) -> SrvPluginResult {
    let lib = LIB.get_or_init(|| unsafe {
        Library::new(&*h_meta.srv_core_path).expect("Failed to load srv-core")
    });

    let channels: [(&str, ChannelHandlerFn); 5] = [
        ("tcpm_list", on_tcpm_list),
        ("tcpm_installed", on_tcpm_installed),
        ("tcpm_install", on_tcpm_install),
        ("tcpm_remove", on_tcpm_remove),
        ("tcpm_publish", on_tcpm_publish),
    ];
    for (name, handler) in channels {
        register_channel_with_handler(lib, &channel_metadata(name, "tcpm plugin manager"), handler);
    }

    SrvPluginResult {
        success: true.into(),
        exit_code: 0,
        msg: TaggedOption::Some(
            format!("registry at {}", registry::registry_root().display()).into(),
        ),
    }
}

#[ffi_export]
pub fn on_shutdown_plugin() -> SrvPluginResult {
    UPLOADS.lock().unwrap().clear();
    SrvPluginResult { success: true.into(), exit_code: 0, msg: TaggedOption::None }
}
