//! Process harness for the issue regression suite.
//!
//! Scenarios drive the real binaries (`target/debug/tcsrv` and
//! `target/debug/tccli`) instead of re-implementing their behaviour, so a check
//! asserts what a user would actually see. One server is started per run and
//! shared by every scenario; each scenario gets a fresh client process so
//! state cannot leak between checks.

use anyhow::{Context, Result, anyhow};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Longest a single expectation may take before it counts as failed.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(20);

/// Resolve a debug-profile binary built under `<workspace>/target/debug`.
pub fn debug_bin(name: &str) -> PathBuf {
    workspace_root()
        .join("target")
        .join("debug")
        .join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
}

/// Repository root (the parent of `crates/`).
pub fn workspace_root() -> PathBuf {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest.parent().and_then(|p| p.parent()).expect("workspace root").to_path_buf()
}

/// Per-run scratch root, so no scenario reads state another run left behind.
///
/// The server keeps its virtual filesystem on disk and the client stores
/// workspaces, command history and options under `$HOME`. Without a private
/// `HOME` a second run sees the first run's directories ("already exists") and
/// its named workspaces, which makes every scenario order-dependent.
fn run_root() -> &'static Path {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        let root = std::env::temp_dir().join(format!("tc-issue-{}-{nanos}", std::process::id()));
        let _ = std::fs::create_dir_all(&root);
        root
    })
}

/// A private home directory for one child process.
fn isolated_home(tag: &str) -> PathBuf {
    let home = run_root().join(tag);
    let _ = std::fs::create_dir_all(&home);
    home
}

/// Point a child process at `home` instead of the caller's real home.
fn with_home<'a>(command: &'a mut Command, home: &Path) -> &'a mut Command {
    command
        .env("HOME", home)
        .env("USERPROFILE", home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_DATA_HOME", home.join(".local/share"))
        .env("XDG_CACHE_HOME", home.join(".cache"))
}

/// Delete the scratch root once the suite is done (best effort).
pub fn cleanup_run_root() {
    let _ = std::fs::remove_dir_all(run_root());
}

/// Pick a free TCP port on the loopback interface.
fn free_port() -> Result<u16> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).context("failed to reserve a port")?;
    let port = listener.local_addr()?.port();
    drop(listener);
    Ok(port)
}

/// Remove ANSI escape sequences so assertions can match plain text.
pub fn strip_ansi(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('[') => {
                for inner in chars.by_ref() {
                    if ('@'..='~').contains(&inner) {
                        break;
                    }
                }
            }
            Some(']') => {
                while let Some(inner) = chars.next() {
                    if inner == '\u{7}' {
                        break;
                    }
                    if inner == '\u{1b}' && chars.peek() == Some(&'\\') {
                        chars.next();
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn collect(mut reader: impl Read + Send + 'static, sink: Arc<Mutex<Vec<u8>>>) {
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => sink.lock().unwrap().extend_from_slice(&buf[..n]),
            }
        }
    });
}

fn snapshot(sink: &Arc<Mutex<Vec<u8>>>, from: usize) -> String {
    let buf = sink.lock().unwrap();
    let slice = if from <= buf.len() { &buf[from..] } else { &buf[..] };
    strip_echo(&strip_ansi(&String::from_utf8_lossy(slice)))
}

/// Human-visible text including the `tc> …` echo lines.
fn snapshot_echoed(sink: &Arc<Mutex<Vec<u8>>>, from: usize) -> String {
    let buf = sink.lock().unwrap();
    let slice = if from <= buf.len() { &buf[from..] } else { &buf[..] };
    strip_ansi(&String::from_utf8_lossy(slice))
}

/// Remove the REPL's own `tc> …` echo lines.
///
/// In pipe mode the host echoes every typed line as `tc> <line>` before the
/// command output. Leaving it in would let an assertion match its own command
/// (for example looking for `hello` in `msg -m hello`), so observations drop
/// those lines.
fn strip_echo(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        if line.trim_start().starts_with("tc>") {
            continue;
        }
        out.push_str(line);
    }
    out
}

/// A running `srv` instance on a private port.
pub struct Server {
    child: Child,
    port: u16,
    log: Arc<Mutex<Vec<u8>>>,
}

impl Server {
    pub fn start() -> Result<Server> {
        Self::spawn(None)
    }

    /// Start a server whose data directory already holds `tcsrvinit.toml`.
    ///
    /// The private home keeps a denial policy away from the server that every
    /// other scenario shares.
    pub fn start_with_init(init: &str) -> Result<Server> {
        Self::spawn(Some(init))
    }

    fn spawn(init: Option<&str>) -> Result<Server> {
        let port = free_port()?;
        let home = match init {
            None => isolated_home("srv"),
            Some(_) => {
                static SEQUENCE: std::sync::atomic::AtomicUsize =
                    std::sync::atomic::AtomicUsize::new(0);
                let index = SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                isolated_home(&format!("srv-init{index}"))
            }
        };
        if let Some(body) = init {
            let dir = home.join(".terminal_chat").join("server");
            std::fs::create_dir_all(&dir).context("failed to create the server data dir")?;
            std::fs::write(dir.join("tcsrvinit.toml"), body)
                .context("failed to write tcsrvinit.toml")?;
        }
        let mut command = Command::new(debug_bin("tcsrv"));
        command
            .arg("--port")
            .arg(port.to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = with_home(&mut command, &home)
            .spawn()
            .context("failed to spawn target/debug/tcsrv (run `cargo build --workspace` first)")?;

        let log = Arc::new(Mutex::new(Vec::new()));
        if let Some(out) = child.stdout.take() {
            collect(out, log.clone());
        }
        if let Some(err) = child.stderr.take() {
            collect(err, log.clone());
        }

        let server = Server { child, port, log };
        server.wait_listen(Duration::from_secs(30))?;
        Ok(server)
    }

    fn wait_listen(&self, timeout: Duration) -> Result<()> {
        let start = Instant::now();
        while start.elapsed() < timeout {
            if TcpStream::connect(("127.0.0.1", self.port)).is_ok() {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Err(anyhow!(
            "server did not listen on 127.0.0.1:{} within {timeout:?}; log:\n{}",
            self.port,
            self.log()
        ))
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn log(&self) -> String {
        snapshot(&self.log, 0)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A `cli` process driven over stdin and asserted through its own output.
pub struct Client {
    child: Child,
    stdin: std::process::ChildStdin,
    out: Arc<Mutex<Vec<u8>>>,
}

impl Client {
    /// Spawn the client and wait for its REPL prompt.
    pub fn spawn() -> Result<Client> {
        static SEQUENCE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let index = SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let home = isolated_home(&format!("cli{index}"));
        let mut command = Command::new(debug_bin("tccli"));
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = with_home(&mut command, &home)
            .spawn()
            .context("failed to spawn target/debug/tccli (run `cargo build --workspace` first)")?;
        let stdin = child.stdin.take().expect("piped stdin");
        let out = Arc::new(Mutex::new(Vec::new()));
        if let Some(stdout) = child.stdout.take() {
            collect(stdout, out.clone());
        }
        if let Some(stderr) = child.stderr.take() {
            collect(stderr, out.clone());
        }
        let client = Client { child, stdin, out };
        // In pipe mode the REPL prints no prompt; the banner's last line is
        // the only startup marker.
        client.wait("for more information", DEFAULT_TIMEOUT)?;
        Ok(client)
    }

    /// Spawn a client, set a username, and connect to `port`.
    pub fn connect(port: u16, username: &str) -> Result<Client> {
        let mut client = Client::spawn()?;
        client.run(&format!("setg USERNAME {username}"), "=>")?;
        let text = client.run(&format!("connect 127.0.0.1:{port}"), "Connected")?;
        if text.contains("Failed to connect") {
            return Err(anyhow!("client failed to connect to 127.0.0.1:{port}"));
        }
        Ok(client)
    }

    fn mark(&self) -> usize {
        self.out.lock().unwrap().len()
    }

    /// Everything written after `mark`, escape codes removed.
    pub fn since(&self, mark: usize) -> String {
        snapshot(&self.out, mark)
    }

    /// Full transcript so far.
    pub fn transcript(&self) -> String {
        self.since(0)
    }

    /// Block until `needle` appears in output produced after `mark`.
    pub fn wait_since(&self, mark: usize, needle: &str, timeout: Duration) -> Result<String> {
        let start = Instant::now();
        loop {
            let text = self.since(mark);
            if text.contains(needle) {
                return Ok(text);
            }
            if start.elapsed() > timeout {
                return Err(anyhow!(
                    "timed out waiting for {needle:?}\n--- output since mark ---\n{text}\n--- transcript ---\n{}",
                    self.transcript()
                ));
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    pub fn wait(&self, needle: &str, timeout: Duration) -> Result<String> {
        self.wait_since(0, needle, timeout)
    }

    /// Send a command line. The REPL defaults to slash commands (`PREFER_NAKED_COMMANDS`
    /// off), so plain lines are prefixed with `/` unless they already carry a marker.
    pub fn send(&mut self, line: &str) -> Result<()> {
        let wire = if line.starts_with('/') || line.starts_with('-') {
            line.to_string()
        } else {
            format!("/{line}")
        };
        self.stdin.write_all(wire.as_bytes())?;
        self.stdin.write_all(b"\n")?;
        self.stdin.flush().context("failed to flush client stdin")
    }

    /// Wait until output has stopped growing, so the serial worker is idle.
    fn settle(&self, mark: usize, min_wait: Duration) -> String {
        let start = Instant::now();
        let mut last_len = self.since(mark).len();
        let mut stable_since = Instant::now();
        while start.elapsed() < DEFAULT_TIMEOUT {
            std::thread::sleep(Duration::from_millis(50));
            let text = self.since(mark);
            if text.len() != last_len {
                last_len = text.len();
                stable_since = Instant::now();
                continue;
            }
            if start.elapsed() >= min_wait && stable_since.elapsed() > Duration::from_millis(250) {
                return text;
            }
        }
        self.since(mark)
    }

    /// Send `line` and require `needle` in the echoed output it produces.
    ///
    /// Prompt and echo checks need the `tc> <line>` prefix, which `run` strips
    /// so assertions cannot match their own command.
    pub fn run_with_echo(&mut self, line: &str, needle: &str) -> Result<String> {
        let mark = self.mark();
        self.send(line)?;
        let start = Instant::now();
        loop {
            let text = snapshot_echoed(&self.out, mark);
            if text.contains(needle) {
                return Ok(text);
            }
            if start.elapsed() > DEFAULT_TIMEOUT {
                return Err(anyhow!("timed out waiting for {needle:?}\n--- output ---\n{text}"));
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    /// Send `line` and require `needle` in the output it produces.
    ///
    /// The REPL runs commands on one serial worker and rejects a line typed
    /// while the previous one is still finishing ("Previous command still
    /// running"). A test that types at machine speed hits that window even
    /// though a human would not, so a rejected line is retried once the worker
    /// is idle again instead of failing the scenario.
    pub fn run(&mut self, line: &str, needle: &str) -> Result<String> {
        for _ in 0..3 {
            let mark = self.mark();
            self.send(line)?;
            match self.wait_since(mark, needle, DEFAULT_TIMEOUT) {
                Ok(text) => return Ok(text),
                Err(err) => {
                    if self.since(mark).contains("Previous command still running") {
                        std::thread::sleep(Duration::from_millis(300));
                        continue;
                    }
                    return Err(err);
                }
            }
        }
        Err(anyhow!("command {line:?} was rejected as busy three times"))
    }

    /// Send `line` and return whatever it printed, without asserting content.
    pub fn run_raw(&mut self, line: &str) -> Result<String> {
        let mark = self.mark();
        self.send(line)?;
        Ok(self.settle(mark, Duration::from_millis(400)))
    }

    /// Close the REPL cleanly.
    pub fn quit(mut self) -> Result<()> {
        let _ = self.send("quit");
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            if self.child.try_wait()?.is_some() {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        Ok(())
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
