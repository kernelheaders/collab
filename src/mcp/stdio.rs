// Copyright 2026 Stoolap Contributors
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! A local MCP server: a command collab starts with no shell, one
//! JSON-RPC message a line on its stdin and stdout. The process runs in a
//! group of its own, in an empty directory of its own under collab's
//! private directory, with only the inherited variables below and those
//! the person gave. Every write and read waits at most until the idle or
//! total limit, or /stop; then the process and what it started end.

use std::ffi::OsStr;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::{BODY_MAX, EVENTS_MAX, Why};
use crate::platform::proc;

/// The variables a server inherits from collab, as the MCP SDKs have
/// them; no key of collab's or of a provider's.
#[cfg(unix)]
pub const INHERITED: &[&str] = &["PATH", "HOME", "USER", "LOGNAME", "SHELL", "TERM", "LANG", "TMPDIR"];
#[cfg(windows)]
pub const INHERITED: &[&str] = &[
    "APPDATA",
    "HOMEDRIVE",
    "HOMEPATH",
    "LOCALAPPDATA",
    "PATH",
    "PROCESSOR_ARCHITECTURE",
    "SYSTEMDRIVE",
    "SYSTEMROOT",
    "TEMP",
    "USERNAME",
    "USERPROFILE",
    "PROGRAMFILES",
];
#[cfg(not(any(unix, windows)))]
pub const INHERITED: &[&str] = &[];

/// The most arguments a command may have.
pub const ARGS_MAX: usize = 64;
/// The most bytes a command's program and arguments may have in all: the
/// person sees each byte before it runs.
pub const COMMAND_MAX: usize = 8 << 10;
/// How long a closed stdin has to end the process before it is killed.
const CLOSE: Duration = Duration::from_millis(300);
/// How often a wait looks at /stop.
const POLL: Duration = Duration::from_millis(20);
/// The most lines read and not yet taken: the reader waits for the rest,
/// so a fast server holds `LINES` times `BODY_MAX` bytes at most.
const LINES: usize = 4;

/// How to start a server.
pub struct Launch<'a> {
    /// An absolute path, as `add` resolved it.
    pub program: &'a str,
    pub args: &'a [String],
    pub env: &'a [(String, String)],
    /// Collab's private directory: the process's working directory is made
    /// in it.
    pub base: &'a Path,
    /// Whether the server's stderr reaches the person's terminal: only
    /// while `add` runs.
    pub stderr: bool,
}

/// `command` as an absolute path: a name without a path separator from
/// the absolute directories of `path` only, else the path made absolute.
/// The file must be one collab can start with no shell.
pub fn resolve(command: &str, path: Option<&OsStr>) -> Result<String, String> {
    if command.is_empty() {
        return Err("Name the server's command after --.".into());
    }
    let named = Path::new(command);
    let found = if named.components().count() == 1 && !command.contains(['/', '\\']) {
        let dirs = path.map(std::env::split_paths).into_iter().flatten().filter(|d| d.is_absolute());
        dirs.map(|d| d.join(command)).find(|p| runnable(p)).ok_or_else(|| format!("No program named {} is in PATH.", command.escape_debug()))?
    } else {
        let full = std::path::absolute(named).map_err(|_| format!("Cannot find the program {}.", command.escape_debug()))?;
        if !runnable(&full) {
            return Err(format!("{} is not a program collab can start.", command.escape_debug()));
        }
        full
    };
    shellless(&found)?;
    found.into_os_string().into_string().map_err(|_| "Use a program path that is UTF-8.".into())
}

/// Whether `path` is a file this user may run.
fn runnable(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else { return false };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    meta.is_file()
}

/// Windows runs a `.cmd` or `.bat` file only through its shell.
fn shellless(path: &Path) -> Result<(), String> {
    let ext = path.extension().and_then(OsStr::to_str).unwrap_or_default().to_ascii_lowercase();
    if cfg!(windows) && matches!(ext.as_str(), "cmd" | "bat") {
        return Err("A .cmd or .bat file needs a shell; collab starts no shell. Name the program it runs.".into());
    }
    Ok(())
}

/// A running server.
pub(crate) struct Process<'a> {
    child: Child,
    /// To the writer: each message, then none to close stdin.
    jobs: Option<Sender<Vec<u8>>>,
    written: Receiver<io::Result<()>>,
    lines: Receiver<Result<Vec<u8>, Why>>,
    _dir: tempfile::TempDir,
    stop: &'a AtomicBool,
    idle: Duration,
    until: Instant,
}

impl<'a> Process<'a> {
    pub(crate) fn start(launch: &Launch, stop: &'a AtomicBool, idle: Duration, total: Duration) -> Result<Self, Why> {
        let until = Instant::now() + total;
        live(stop, until)?;
        let dir = tempfile::Builder::new().prefix(".run-").tempdir_in(launch.base).map_err(|e| Why::Start(e.kind()))?;
        let mut cmd = Command::new(launch.program);
        cmd.args(launch.args).current_dir(dir.path()).env_clear().stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(if launch.stderr {
            Stdio::inherit()
        } else {
            Stdio::null()
        });
        for name in INHERITED {
            if let Some(value) = std::env::var_os(name) {
                cmd.env(name, value);
            }
        }
        cmd.envs(launch.env.iter().map(|(k, v)| (k, v)));
        let mut child = proc::spawn_group(&mut cmd).map_err(|e| Why::Start(e.kind()))?;
        let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            end(&mut child);
            return Err(Why::Start(io::ErrorKind::BrokenPipe));
        };
        let (jobs, todo) = mpsc::channel::<Vec<u8>>();
        let (done, written) = mpsc::channel();
        // Neither thread is joined: a process that keeps a pipe open
        // holds only its own thread.
        thread::spawn(move || {
            for job in todo {
                let result = stdin.write_all(&job).and_then(|()| stdin.flush());
                let failed = result.is_err();
                if done.send(result).is_err() || failed {
                    return;
                }
            }
        });
        let (line, lines) = mpsc::sync_channel(LINES);
        thread::spawn(move || read_lines(BufReader::new(stdout), &line));
        Ok(Self { child, jobs: Some(jobs), written, lines, _dir: dir, stop, idle, until })
    }

    /// Sends `body`, and reads the answer to its id, or none for a
    /// notification. Answers to other ids and notifications are dropped,
    /// `EVENTS_MAX` at most; the server's requests get "method not found".
    pub(crate) fn exchange(&mut self, body: &[u8]) -> Result<Option<Value>, Why> {
        let id = serde_json::from_slice::<Value>(body).ok().and_then(|v| v.get("id").cloned());
        self.write(body)?;
        let Some(id) = id else { return Ok(None) };
        for _ in 0..=EVENTS_MAX {
            let line = self.wait(|p| &p.lines)??;
            let message: Value = serde_json::from_slice(&line).map_err(|_| Why::Protocol("a line of the server's output is not JSON"))?;
            match (message.get("method"), message.get("id")) {
                (Some(_), Some(theirs)) => {
                    let refusal = json!({"jsonrpc": "2.0", "id": theirs, "error": {"code": -32601, "message": "collab takes no request from a server"}});
                    self.write(refusal.to_string().as_bytes())?;
                }
                (None, Some(theirs)) if *theirs == id => return Ok(Some(message)),
                // a notification, or the answer to another request
                _ => {}
            }
        }
        Err(Why::TooLong)
    }

    fn write(&mut self, body: &[u8]) -> Result<(), Why> {
        let mut line = Vec::with_capacity(body.len() + 1);
        line.extend_from_slice(body);
        line.push(b'\n');
        live(self.stop, self.until)?;
        let sent = self.jobs.as_ref().is_some_and(|jobs| jobs.send(line).is_ok());
        if !sent {
            return Err(Why::Protocol("the server's process ended"));
        }
        self.wait(|p| &p.written)?.map_err(|e| Why::Io(e.kind()))
    }

    /// The next item of `rx`, waiting until the idle or total limit or /stop.
    fn wait<T>(&self, rx: impl Fn(&Self) -> &Receiver<T>) -> Result<T, Why> {
        let idle = Instant::now() + self.idle;
        loop {
            live(self.stop, self.until)?;
            let now = Instant::now();
            if now >= idle {
                return Err(Why::Idle);
            }
            match rx(self).recv_timeout(POLL.min(self.until.saturating_duration_since(now)).min(idle - now)) {
                Ok(item) => return Ok(item),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(Why::Protocol("the server's process ended")),
            }
        }
    }
}

impl Drop for Process<'_> {
    /// Closes stdin, gives the process `CLOSE` to end, then ends its tree.
    fn drop(&mut self) {
        self.jobs = None;
        let until = Instant::now() + CLOSE;
        while Instant::now() < until && matches!(self.child.try_wait(), Ok(None)) {
            thread::sleep(POLL);
        }
        end(&mut self.child);
    }
}

/// `Why::Stopped` after /stop, `Why::TooLong` from `until`: then nothing
/// more starts or is sent.
fn live(stop: &AtomicBool, until: Instant) -> Result<(), Why> {
    if stop.load(Ordering::Relaxed) {
        return Err(Why::Stopped);
    }
    if Instant::now() >= until {
        return Err(Why::TooLong);
    }
    Ok(())
}

/// Ends `child`, what it started, and what is left in its group.
fn end(child: &mut Child) {
    let pid = child.id();
    proc::kill_tree(child);
    let _ = proc::kill_group(pid);
    proc::ended(pid);
}

/// Each line of `out`, `BODY_MAX` bytes at most, read as it comes: a
/// longer line ends the reading, and so does a dropped receiver, which
/// also frees a full channel's wait.
fn read_lines(mut out: impl BufRead, line: &SyncSender<Result<Vec<u8>, Why>>) {
    loop {
        let mut buf = Vec::new();
        let read = out.by_ref().take(BODY_MAX as u64 + 1).read_until(b'\n', &mut buf);
        let item = match read {
            Ok(0) => return,
            Ok(_) if buf.last() != Some(&b'\n') && buf.len() > BODY_MAX => Err(Why::TooLong),
            Ok(_) => Ok(buf),
            Err(e) => Err(Why::Io(e.kind())),
        };
        let last = item.is_err();
        if line.send(item).is_err() || last {
            return;
        }
    }
}

/// While held, Ctrl+C sets `flag()` instead of ending collab, so the
/// server's group, which the terminal's signal misses, is ended too.
pub struct Interrupt(());

static INTERRUPTED: AtomicBool = AtomicBool::new(false);

impl Interrupt {
    pub fn catch() -> Self {
        INTERRUPTED.store(false, Ordering::Relaxed);
        #[cfg(unix)]
        // SAFETY: the handler only stores to an atomic.
        unsafe {
            libc::signal(libc::SIGINT, interrupted as *const () as libc::sighandler_t);
        }
        Self(())
    }

    pub fn flag(&self) -> &'static AtomicBool {
        &INTERRUPTED
    }
}

impl Drop for Interrupt {
    fn drop(&mut self) {
        #[cfg(unix)]
        // SAFETY: restores the default action.
        unsafe {
            libc::signal(libc::SIGINT, libc::SIG_DFL);
        }
    }
}

#[cfg(unix)]
extern "C" fn interrupted(_: libc::c_int) {
    INTERRUPTED.store(true, Ordering::Relaxed);
}

#[cfg(all(test, unix))]
mod tests;
