// upload.rs
// Upload file or folder to server
use crate::commands::CommandExecutor;
#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;
use sha2::{Digest, Sha256};

/// 固定分块大小：256 KiB（与服务端内容寻址口径一致）。
const CHUNK_SIZE: usize = 256 * 1024;

const UPLOAD_ID: &str = "upload";

fn upload_notify(text: String) {
    let Some(lib) = crate::LIB.get() else { return };
    cli_core_macros::load_core_symbols!(lib, notify_dynamic);
    let _ = notify_dynamic(&UPLOAD_ID.into(), &text.into());
}

fn upload_finish(final_text: &str) {
    let Some(lib) = crate::LIB.get() else { return };
    cli_core_macros::load_core_symbols!(lib, notify_finish);
    let _ = notify_finish(&UPLOAD_ID.into(), &final_text.into());
}

pub struct UploadCommand;

impl UploadCommand {
    fn upload_one(
        &self,
        local: &str,
        remote: String,
        base: f64,
        span: f64,
    ) -> Result<protos::remote::fs::UploadResponse> {
        let content = std::fs::read(local).map_err(|e| anyhow!("cannot read `{local}`: {e}"))?;
        // 切块并对每块算 SHA256；服务端按 hash 落盘内容，VFS 只存块 hash 索引。
        let total_chunks = content.chunks(CHUNK_SIZE).count().max(1);
        let mut chunks = Vec::new();
        for (idx, block) in content.chunks(CHUNK_SIZE).enumerate() {
            let pct = base + span * (idx as f64 / total_chunks as f64);
            upload_notify(format!("Uploading... ({pct:.1}%)"));
            let hash = format!("{:x}", Sha256::digest(block));
            chunks.push(protos::remote::fs::UploadChunkRef { hash, data: block.to_vec() });
        }
        upload_notify(format!("Uploading... ({:.1}%)", base + span));
        let req = protos::remote::fs::UploadRequest {
            local_path: local.to_string(),
            remote_path: remote.clone(),
            total_size: content.len() as i64,
            chunks,
        };
        let resp: protos::remote::fs::UploadResponse = crate::connection::rpc("upload", &req)?;
        Ok(resp)
    }

    /// 递归收集目录下所有普通文件：(相对路径, 绝对路径)。
    fn collect_files(
        dir: &std::path::Path,
        rel: &str,
        out: &mut Vec<(String, String)>,
    ) -> Result<()> {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            let rel_child = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
            if path.is_dir() {
                Self::collect_files(&path, &rel_child, out)?;
            } else {
                out.push((rel_child, path.to_string_lossy().to_string()));
            }
        }
        Ok(())
    }

    #[allow(unused_variables)]
    pub fn execute(&self, local_path: String, remote_path: Option<String>) -> Result<()> {
        let base_name = |p: &str| p.rsplit(['/', '\\']).next().unwrap_or("file").to_string();
        let meta = std::fs::metadata(&local_path)
            .map_err(|e| anyhow!("cannot stat `{local_path}`: {e}"))?;
        if meta.is_dir() {
            // 目录上传：递归逐个文件上传到 remote/<相对路径>，保留目录结构。
            let base = remote_path.unwrap_or_else(|| base_name(&local_path));
            let mut files = Vec::new();
            Self::collect_files(std::path::Path::new(&local_path), "", &mut files)?;
            let total = files.len().max(1) as f64;
            upload_notify("Uploading... (0.0%)".to_string());
            let mut ok = 0usize;
            for (idx, (rel, abs)) in files.iter().enumerate() {
                let remote = format!("{}/{}", base.trim_end_matches('/'), rel);
                let resp =
                    match self.upload_one(abs, remote, idx as f64 / total * 100.0, 100.0 / total) {
                        Ok(r) => r,
                        Err(e) => {
                            upload_finish("");
                            return Err(e);
                        }
                    };
                if !resp.success {
                    upload_finish(&format!("[!] {}", resp.message));
                    return Ok(());
                }
                ok += 1;
            }
            let msg = crate::tr("std.prompt.fs.uploaded_dir")
                .replace("{count}", &ok.to_string())
                .replace("{local_path}", &local_path)
                .replace("{base}", &base);
            upload_finish(&msg);
            Ok(())
        } else {
            let remote = remote_path.unwrap_or_else(|| base_name(&local_path));
            upload_notify("Uploading... (0.0%)".to_string());
            let resp = match self.upload_one(&local_path, remote.clone(), 0.0, 100.0) {
                Ok(r) => r,
                Err(e) => {
                    upload_finish("");
                    return Err(e);
                }
            };
            if !resp.success {
                upload_finish(&format!("[!] {}", resp.message));
                return Ok(());
            }
            let msg = crate::tr("std.prompt.fs.uploaded_one")
                .replace("{local_path}", &local_path)
                .replace("{remote}", &remote);
            upload_finish(&msg);
            Ok(())
        }
    }
}

impl CommandExecutor for UploadCommand {
    fn name(&self) -> &'static str {
        "upload"
    }

    #[allow(unused_variables)]
    fn run(&self, matches: &ArgMatches) -> Result<()> {
        let local_path = matches
            .get_one::<String>("local_path")
            .ok_or_else(|| {
                anyhow!(
                    "{}",
                    crate::tr("std.err.misc.missing_argument").replace("{arg}", "local_path")
                )
            })?
            .clone();
        let remote_path = matches.get_one::<String>("remote_path").cloned();
        self.execute(local_path, remote_path)
    }
}
