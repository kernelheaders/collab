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

//! One-call permissions that collab gives a provider's member and its
//! own server checks: a permission request is asked, its answer allows
//! one call, the call takes the allowance as it begins. A key is the
//! provider's call id (Claude Code's `tool_use_id`), any string.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// How many of each list a member's tool keeps at most: a call the
/// provider dropped leaves its entry until it falls out. A call that
/// falls out of `asked` or `allowed` is refused, never run.
const KEPT: usize = 16;

/// One tool's permissions. `A`: what an ask keeps until its answer; `G`:
/// what an allowance keeps until its call begins.
pub(crate) struct Grants<A, G> {
    /// The last number given: each ask and each revoke takes the next.
    seq: u64,
    /// Asked: the request id, the call id, its data and its number.
    asked: Vec<(String, String, A, u64)>,
    /// Revoked: the member and the number of its last revoke. An ask
    /// from before it is not allowed when its answer comes.
    revoked: Vec<(String, u64)>,
    /// Allowed: the member, the call id, its data, and its stop, which a
    /// revoke sets.
    allowed: Vec<(String, String, G, Arc<AtomicBool>)>,
    /// Running: the member, the call id and its stop.
    running: Vec<(String, String, Arc<AtomicBool>)>,
}

fn keep<T>(list: &mut Vec<T>, item: T) {
    if list.len() == KEPT {
        list.remove(0);
    }
    list.push(item);
}

impl<A, G> Grants<A, G> {
    pub(crate) const fn new() -> Self {
        Grants { seq: 0, asked: Vec::new(), revoked: Vec::new(), allowed: Vec::new(), running: Vec::new() }
    }

    /// The provider asks collab about call `call` with request
    /// `request_id`; `data` waits for the answer.
    pub(crate) fn ask(&mut self, request_id: &str, call: &str, data: A) {
        self.seq += 1;
        let seq = self.seq;
        keep(&mut self.asked, (request_id.to_owned(), call.to_owned(), data, seq));
    }

    /// The data of request `request_id`, while it waits for its answer.
    pub(crate) fn asked(&self, request_id: &str) -> Option<&A> {
        self.asked.iter().find(|(r, ..)| r == request_id).map(|(_, _, data, _)| data)
    }

    /// Member `name`'s answer to request `request_id`: `allow` makes the
    /// allowance of its data, none if refused. The call's id when it may
    /// run once. An ask from before the member's last revoke is not
    /// allowed: its turn was stopped or its mode changed.
    pub(crate) fn answer(&mut self, name: &str, request_id: &str, allow: impl FnOnce(A) -> Option<G>) -> Option<String> {
        let at = self.asked.iter().position(|(r, ..)| r == request_id)?;
        let (_, call, data, seq) = self.asked.remove(at);
        let revoked = self.revoked.iter().find(|(n, _)| n == name).map_or(0, |(_, s)| *s);
        let given = allow(data).filter(|_| seq > revoked)?;
        keep(&mut self.allowed, (name.to_owned(), call.clone(), given, Arc::new(AtomicBool::new(false))));
        Some(call)
    }

    /// Member `name`'s allowance for `call` ends unused: its answer did not
    /// reach the provider.
    pub(crate) fn withdraw(&mut self, name: &str, call: &str) {
        self.allowed.retain(|(n, id, ..)| !(n == name && id == call));
    }

    /// Member `name`'s allowances end: a /stop, a mode change, a turn's
    /// end, its process's end. A call running gets its stop; one not
    /// begun never runs; an ask not answered yet is not allowed.
    pub(crate) fn revoke(&mut self, name: &str) {
        self.seq += 1;
        let seq = self.seq;
        match self.revoked.iter_mut().find(|(n, _)| n == name) {
            Some((_, s)) => *s = seq,
            None => self.revoked.push((name.to_owned(), seq)),
        }
        self.allowed.retain(|(n, .., stop)| {
            if n == name {
                stop.store(true, Ordering::SeqCst);
            }
            n != name
        });
        for (.., stop) in self.running.iter().filter(|(n, ..)| n == name) {
            stop.store(true, Ordering::SeqCst);
        }
    }

    /// Member `name`'s call `call` begins: its allowance, taken (none if
    /// there is none), and the stop a revoke sets from here until `end`.
    /// None if the same call runs already.
    pub(crate) fn begin(&mut self, name: &str, call: &str) -> Option<(Option<G>, Arc<AtomicBool>)> {
        if self.running.iter().any(|(n, id, _)| n == name && id == call) {
            return None;
        }
        let allowed = self.allowed.iter().position(|(n, id, ..)| n == name && id == call).map(|at| self.allowed.remove(at));
        let (given, stop) = match allowed {
            Some((.., given, stop)) => (Some(given), stop),
            None => (None, Arc::default()),
        };
        self.running.push((name.to_owned(), call.to_owned(), stop.clone()));
        Some((given, stop))
    }

    /// Member `name`'s call `call` ended.
    pub(crate) fn end(&mut self, name: &str, call: &str) {
        self.running.retain(|(n, id, _)| !(n == name && id == call));
    }
}

/// Member `name`'s one-call permissions of every tool end: see
/// `Grants::revoke`.
pub(crate) fn revoke(name: &str) {
    crate::runtime::move_lines::revoke(name);
    crate::runtime::forward::revoke(name);
}
