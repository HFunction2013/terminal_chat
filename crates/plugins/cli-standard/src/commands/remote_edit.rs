//! Remote edit/view plumbing (#177): lock, download, upload, unlock.

use anyhow::{Result, anyhow};
use sha2::{Digest, Sha256};

/// Chunk size matches the upload path (256 KiB, content-addressed on the server).
const CHUNK_SIZE: usize = 256 * 1024;

/// Take the exclusive edit lock for `path`; refuse when another session holds it.
pub(crate) fn lock(path: &str) -> Result<()> {
    let resp: protos::remote::lock::LockResponse = crate::connection::rpc(
        "lock_file",
        &protos::remote::lock::LockRequest { path: path.to_string() },
    )?;
    if !resp.success {
        return Err(anyhow!("{}", resp.message));
    }
    Ok(())
}

/// Release the lock for `path`; failures are reported but never fatal on cleanup.
pub(crate) fn unlock(path: &str) -> Result<()> {
    let resp: protos::remote::lock::UnlockResponse = crate::connection::rpc(
        "unlock_file",
        &protos::remote::lock::UnlockRequest { path: path.to_string() },
    )?;
    if !resp.success {
        return Err(anyhow!("{}", resp.message));
    }
    Ok(())
}

/// Release every lock held by this client (used when disconnecting).
pub(crate) fn unlock_all() -> Result<()> {
    let _: protos::remote::lock::UnlockResponse = crate::connection::rpc(
        "unlock_file",
        &protos::remote::lock::UnlockRequest { path: String::new() },
    )?;
    Ok(())
}

/// Fetch the remote file content.
pub(crate) fn download(path: &str) -> Result<Vec<u8>> {
    let resp: protos::remote::fs::DownloadResponse = crate::connection::rpc(
        "download",
        &protos::remote::fs::DownloadRequest {
            remote_path: path.to_string(),
            local_path: String::new(),
            recursive: false,
        },
    )?;
    if !resp.found {
        return Err(anyhow!("{}", resp.message));
    }
    Ok(resp.content)
}

/// Upload `content` to the remote path, chunked like the `upload` command.
pub(crate) fn upload(path: &str, content: &[u8]) -> Result<()> {
    let mut chunks = Vec::new();
    for block in content.chunks(CHUNK_SIZE) {
        let hash = format!("{:x}", Sha256::digest(block));
        chunks.push(protos::remote::fs::UploadChunkRef { hash, data: block.to_vec() });
    }
    let resp: protos::remote::fs::UploadResponse = crate::connection::rpc(
        "upload",
        &protos::remote::fs::UploadRequest {
            local_path: String::new(),
            remote_path: path.to_string(),
            total_size: content.len() as i64,
            chunks,
        },
    )?;
    if !resp.success {
        return Err(anyhow!("{}", resp.message));
    }
    Ok(())
}

/// Local temp file used while the editor runs.
pub(crate) fn staging_path(remote: &str) -> std::path::PathBuf {
    let name = remote.rsplit('/').next().unwrap_or("edit").to_string();
    let stamp = format!("{:x}", Sha256::digest(remote.as_bytes()));
    std::env::temp_dir().join(format!("tc-edit-{}-{name}", &stamp[..8]))
}
