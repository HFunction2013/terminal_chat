// download.rs
// Download file or folder from server
use crate::commands::CommandExecutor;
#[allow(unused_imports)]
use anyhow::{Result, anyhow};
use clap::ArgMatches;

const DOWNLOAD_ID: &str = "download";

fn download_notify(text: String) {
    let Some(lib) = crate::LIB.get() else { return };
    cli_core_macros::load_core_symbols!(lib, notify_dynamic);
    let _ = notify_dynamic(&DOWNLOAD_ID.into(), &text.into());
}

fn download_finish(final_text: &str) {
    let Some(lib) = crate::LIB.get() else { return };
    cli_core_macros::load_core_symbols!(lib, notify_finish);
    let _ = notify_finish(&DOWNLOAD_ID.into(), &final_text.into());
}

pub struct DownloadCommand;

impl DownloadCommand {
    #[allow(unused_variables)]
    pub fn execute(
        &self,
        remote_path: String,
        local_path: Option<String>,
        recursive: bool,
    ) -> Result<()> {
        download_notify("Downloading... (0.0%)".to_string());
        let resp: protos::remote::fs::DownloadResponse = match crate::connection::rpc(
            "download",
            &protos::remote::fs::DownloadRequest {
                remote_path: remote_path.clone(),
                local_path: local_path.clone().unwrap_or_default(),
                recursive,
            },
        ) {
            Ok(r) => r,
            Err(e) => {
                download_finish("");
                return Err(e);
            }
        };
        download_notify("Downloading... (100.0%)".to_string());
        if !resp.found {
            download_finish(&format!("[!] {}", resp.message));
            return Ok(());
        }
        if !resp.files.is_empty() {
            // 目录递归下载：按相对路径写本地目录。
            let base = local_path.unwrap_or_else(|| {
                remote_path
                    .rsplit('/')
                    .next()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("download")
                    .to_string()
            });
            let total = resp.files.len().max(1) as f64;
            for (idx, f) in resp.files.iter().enumerate() {
                let pct = (idx as f64 + 1.0) / total * 100.0;
                download_notify(format!("Downloading... ({pct:.1}%)"));
                let dest = format!("{}/{}", base.trim_end_matches('/'), f.path);
                if let Some(parent) = std::path::Path::new(&dest).parent() {
                    if let Err(e) = std::fs::create_dir_all(parent) {
                        download_finish("");
                        return Err(anyhow!("cannot create `{}`: {e}", parent.display()));
                    }
                }
                if let Err(e) = std::fs::write(&dest, &f.content) {
                    download_finish("");
                    return Err(anyhow!("cannot write `{dest}`: {e}"));
                }
            }
            let msg = crate::tr("std.prompt.fs.files_downloaded")
                .replace("{count}", &resp.files.len().to_string())
                .replace("{base}", &base);
            download_finish(&msg);
            return Ok(());
        }
        let dest = local_path.unwrap_or_else(|| {
            remote_path
                .rsplit('/')
                .next()
                .filter(|s| !s.is_empty())
                .unwrap_or("download.bin")
                .to_string()
        });
        if let Err(e) = std::fs::write(&dest, &resp.content) {
            download_finish("");
            return Err(anyhow!("cannot write `{dest}`: {e}"));
        }
        let msg = crate::tr("std.prompt.fs.bytes_downloaded")
            .replace("{count}", &resp.content.len().to_string())
            .replace("{dest}", &dest);
        download_finish(&msg);
        Ok(())
    }
}

impl CommandExecutor for DownloadCommand {
    fn name(&self) -> &'static str {
        "download"
    }

    #[allow(unused_variables)]
    fn run(&self, matches: &ArgMatches) -> Result<()> {
        let remote_path = matches
            .get_one::<String>("remote_path")
            .ok_or_else(|| {
                anyhow!(
                    "{}",
                    crate::tr("std.err.misc.missing_argument").replace("{arg}", "remote_path")
                )
            })?
            .clone();
        let local_path = matches.get_one::<String>("local_path").cloned();
        let recursive = matches.get_flag("recursive");
        self.execute(remote_path, local_path, recursive)
    }
}
