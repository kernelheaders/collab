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

//! Capture a command's output without waiting for a Unix pipe to close.

use std::io::{self, Read};
#[cfg(unix)]
use std::{
    os::fd::AsRawFd,
    time::{Duration, Instant},
};

#[cfg(unix)]
pub(crate) trait Pipe: Read + Send + AsRawFd {}
#[cfg(unix)]
impl<T: Read + Send + AsRawFd> Pipe for T {}

#[cfg(windows)]
pub(crate) trait Pipe: Read + Send {}
#[cfg(windows)]
impl<T: Read + Send> Pipe for T {}

/// What the reader thread gives back.
#[derive(Default)]
pub(crate) struct Output {
    pub kept: Vec<u8>,
    pub more: usize,
    pub cut: bool,
}

pub(crate) struct Capture {
    reader: std::thread::JoinHandle<io::Result<Output>>,
    #[cfg(unix)]
    wake: io::PipeWriter,
}

impl Capture {
    /// `pipe` must have no other reader. Keep up to `limit` bytes.
    pub(crate) fn start(mut pipe: impl Pipe + 'static, limit: usize) -> io::Result<Self> {
        #[cfg(unix)]
        let (closed, wake) = io::pipe()?;
        let reader = std::thread::Builder::new().spawn(move || {
            let (mut out, mut buf) = (Output::default(), [0; 8192]);
            #[cfg(unix)]
            let mut deadline = None;
            loop {
                #[cfg(unix)]
                if !readable(&pipe, &closed, &mut deadline)? {
                    out.cut = true;
                    return Ok(out);
                }
                let n = match pipe.read(&mut buf) {
                    Ok(0) => return Ok(out),
                    Ok(n) => n,
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) => return Err(e),
                };
                let room = limit.saturating_sub(out.kept.len()).min(n);
                out.kept.extend_from_slice(&buf[..room]);
                out.more += n - room;
            }
        })?;
        Ok(Self {
            reader,
            #[cfg(unix)]
            wake,
        })
    }

    pub(crate) fn is_finished(&self) -> bool {
        self.reader.is_finished()
    }

    /// The caller ends the command's group first. On Windows, closing
    /// the job must close the command's output before the reader joins.
    pub(crate) fn finish(self) -> io::Result<Output> {
        #[cfg(unix)]
        drop(self.wake);
        self.reader.join().map_err(|_| io::Error::other("the command's output reader panicked"))?
    }
}

/// Wait for stdout or for its owner to end capture. After that signal,
/// collect the bytes still arriving, but never wait long for EOF. This is
/// the sole reader; nothing else can consume bytes after poll reports them.
#[cfg(unix)]
fn readable(pipe: &impl AsRawFd, closed: &io::PipeReader, deadline: &mut Option<Instant>) -> io::Result<bool> {
    const DRAIN: Duration = Duration::from_millis(50);
    loop {
        let wait = match *deadline {
            Some(end) if Instant::now() >= end => return Ok(false),
            Some(end) => end.saturating_duration_since(Instant::now()).as_millis().max(1) as i32,
            None => -1,
        };
        let mut fds = [
            libc::pollfd { fd: pipe.as_raw_fd(), events: libc::POLLIN, revents: 0 },
            libc::pollfd { fd: if deadline.is_none() { closed.as_raw_fd() } else { -1 }, events: libc::POLLIN, revents: 0 },
        ];
        // SAFETY: both descriptors are held by the reader and `fds` is writable.
        match unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, wait) } {
            -1 => {
                let e = io::Error::last_os_error();
                if e.kind() != io::ErrorKind::Interrupted {
                    return Err(e);
                }
            }
            0 => return Ok(false),
            _ => {
                if fds[1].revents != 0 {
                    *deadline = Some(Instant::now() + DRAIN);
                }
                if fds[0].revents != 0 {
                    return Ok(true);
                }
            }
        }
    }
}
