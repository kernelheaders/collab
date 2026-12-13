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

//! The recap, as omp's idle recap: when a member's turn ends with news for
//! the person and the group then stays settled for a while, one line at the
//! stream's end says what was merged, what runs and what waits for the
//! person. `/recap` writes one at once. The line is the person's alone: no
//! member reads it and the group's messages do not keep it.

use std::time::{Duration, Instant};

use super::*;

/// How long the group stays settled before the recap: omp's default.
const IDLE: Duration = Duration::from_secs(240);
/// The longest recap, as omp shows one.
pub(super) const LIMIT: usize = 280;
/// The longest task title in a recap.
const TITLE: usize = 40;
/// The longest question line kept.
const QUESTION: usize = 120;

pub(super) struct State {
    /// A member's turn ended with news since the last recap or the
    /// person's last message.
    armed: bool,
    /// Since when the group has been settled while armed.
    settled: Option<Instant>,
    /// The newest group message the last recap covered.
    seen: i64,
    /// `COLLAB_RECAP=0`: no recap comes on its own; `/recap` still works.
    off: bool,
    /// `COLLAB_RECAP_IDLE`, in seconds.
    idle: Duration,
}

impl Default for State {
    fn default() -> Self {
        State { armed: false, settled: None, seen: 0, off: false, idle: IDLE }
    }
}

impl State {
    /// The settings as the environment gives them.
    pub(super) fn from_env() -> State {
        let off = std::env::var_os("COLLAB_RECAP").is_some_and(|v| v == "0");
        let idle = std::env::var("COLLAB_RECAP_IDLE").ok().and_then(|s| s.trim().parse::<u64>().ok()).map_or(IDLE, |s| Duration::from_secs(s.clamp(1, 3600)));
        State { off, idle, ..State::default() }
    }

    /// The person wrote or ran a command: they are here.
    pub(super) fn disarm(&mut self) {
        self.armed = false;
        self.settled = None;
    }
}

/// What a recap says.
#[derive(Default, Debug, PartialEq)]
pub(super) struct Facts {
    /// Tasks merged since, each with its title.
    pub(super) merged: Vec<(i64, String)>,
    /// Claimed tasks: id, owner, title.
    pub(super) running: Vec<(i64, String, String)>,
    /// What waits for the person: "plan #12", "poll 3", "2 questions",
    /// "74 commits to push".
    pub(super) waiting: Vec<String>,
    /// The first line of each question to the person they wrote nothing
    /// after.
    pub(super) questions: Vec<String>,
}

impl App {
    /// The newest group message in the stream; 0 with none.
    fn newest_post(&self) -> i64 {
        self.entries.iter().rev().map(|e| e.post).find(|&p| p > 0).unwrap_or(0)
    }

    /// The newest group message the person has seen for sure: their own
    /// last message, or the last recap's.
    fn recap_since(&self) -> (i64, bool) {
        let mine = self.entries.iter().rev().find(|e| e.kind == Kind::Mine && e.post > 0).map_or(0, |e| e.post);
        if self.recap.seen > mine { (self.recap.seen, true) } else { (mine, false) }
    }

    /// What was merged after group message `since`, what runs and what
    /// waits for the person, from the stream and the board: no new query.
    pub(super) fn recap_facts(&self, since: i64) -> Facts {
        let mut f = Facts::default();
        let mut ahead = None;
        for e in self.entries.iter().rev() {
            if e.kind != Kind::Notice || e.about.step.as_deref() != Some("merge.ok") {
                continue;
            }
            // the push count as the newest merge said it
            if ahead.is_none() {
                ahead = Some(commits_ahead(&e.text));
            }
            if e.post <= since {
                break;
            }
            if let Some(t) = e.about.task
                && !f.merged.iter().any(|m| m.0 == t)
            {
                f.merged.push((t, self.titles.get(&t).map_or_else(String::new, |t| cut(&secrets::mask(t), TITLE))));
            }
        }
        f.merged.reverse();
        let mut board = String::new();
        let _ = self.hub.board(&mut board);
        for (id, state, title) in refs::board_tasks(&board) {
            if let Some(owner) = state.strip_prefix('@').and_then(|s| s.split([',', ' ']).next()) {
                f.running.push((id, owner.to_owned(), cut(&secrets::mask(&title), TITLE)));
            }
        }
        let mut plans: Vec<i64> = self.review.formal_plans.iter().filter(|(_, waits)| **waits).map(|(id, _)| *id).collect();
        plans.sort_unstable();
        f.waiting.extend(plans.iter().map(|id| format!("plan #{id}")));
        let mut options = Vec::new();
        for (id, ..) in board.lines().filter_map(poll_item) {
            if let Ok(id) = id.parse::<i64>()
                && self.hub.ballot(id, &self.opts.human, &mut options).unwrap_or(false)
            {
                f.waiting.push(format!("poll {id}"));
            }
            options.clear();
        }
        // questions to the person that they wrote nothing after, oldest first
        for e in self.entries.iter().rev().take_while(|e| e.kind != Kind::Mine) {
            if e.kind == (Kind::Post { to_me: true })
                && let Some(body) = e.text.strip_prefix("[question] ")
            {
                f.questions.push(cut(&secrets::mask(body.lines().next().unwrap_or_default()), QUESTION));
            }
        }
        f.questions.reverse();
        match f.questions.len() {
            0 => {}
            1 => f.waiting.push("1 question".into()),
            n => f.waiting.push(format!("{n} questions")),
        }
        match ahead.flatten() {
            Some(1) => f.waiting.push("1 commit to push".into()),
            Some(n) if n > 1 => f.waiting.push(format!("{n} commits to push")),
            _ => {}
        }
        f
    }

    /// `/recap`, and the recap that comes on its own: written now.
    pub(super) fn recap(&mut self) {
        let newest = self.newest_post();
        let (since, recapped) = self.recap_since();
        let f = self.recap_facts(since);
        let text = if newest <= since {
            let head = if recapped { "No change since the last recap" } else { "No change since your last message" };
            recap_line(&Facts { merged: Vec::new(), running: Vec::new(), ..f }, Some(head))
        } else {
            recap_line(&f, None)
        };
        let ix = self.entry("collab", None, Kind::Info, text, String::new());
        self.entries[ix].topic = "recap".into();
        self.recap.seen = newest;
        self.recap.disarm();
    }

    /// A member's turn ended: news arms the recap. The advisor's closing
    /// report is a summary already: it counts as a recap.
    pub(super) fn recap_turn_ended(&mut self, report: bool) {
        let newest = self.newest_post();
        if report {
            self.recap.seen = newest;
            self.recap.disarm();
        } else if newest > self.recap_since().0 {
            self.recap.armed = true;
        }
    }

    /// Writes the recap once the group has stayed settled long enough;
    /// how long until then, while one is armed and the group settled.
    pub(super) fn recap_tick(&mut self, now: Instant) -> Option<Duration> {
        if !self.recap.armed || self.recap.off {
            return None;
        }
        if hub::busy(&self.agents) || self.agents.iter().any(|a| !a.removed && !a.queue.is_empty()) {
            self.recap.settled = None;
            return None;
        }
        let settled = *self.recap.settled.get_or_insert(now);
        let left = self.recap.idle.saturating_sub(now.saturating_duration_since(settled));
        if left.is_zero() {
            self.recap();
            return None;
        }
        Some(left)
    }
}

#[cfg(test)]
mod tests;

/// "main is 74 commits ahead of origin/main" in a merge notice: 74.
fn commits_ahead(text: &str) -> Option<u64> {
    let (_, rest) = text.rsplit_once(" is ")?;
    let (n, rest) = rest.split_once(' ')?;
    rest.starts_with("commit").then(|| n.parse().ok()).flatten()
}

/// The recap's text, at most `LIMIT` characters: what does not fit is
/// counted as "+N". `head` leads it in place of what was merged and runs.
pub(super) fn recap_line(f: &Facts, head: Option<&str>) -> String {
    let titled = |id: i64, title: &str| if title.is_empty() { format!("#{id}") } else { format!("#{id} {title}") };
    let mut parts: Vec<(String, Vec<String>)> = Vec::new();
    if !f.merged.is_empty() {
        parts.push(("Merged ".into(), f.merged.iter().map(|(id, t)| titled(*id, t)).collect()));
    }
    if !f.running.is_empty() {
        parts.push(("running ".into(), f.running.iter().map(|(id, who, t)| format!("{} @{who}", titled(*id, t))).collect()));
    }
    let waiting = if f.waiting.is_empty() { ("nothing waits for you".into(), Vec::new()) } else { ("waiting for you: ".into(), f.waiting.clone()) };
    let render = |parts: &[(String, Vec<String>)], waiting: &(String, Vec<String>), more: usize| {
        let mut text = head.map(str::to_owned).into_iter().chain(parts.iter().map(|(h, items)| format!("{h}{}", items.join(", ")))).collect::<Vec<_>>();
        text.push(format!("{}{}", waiting.0, waiting.1.join(", ")));
        let mut s = text.join(" · ");
        // the first part is a sentence's start
        if let Some(c) = s.chars().next() {
            s.replace_range(..c.len_utf8(), &c.to_uppercase().to_string());
        }
        if more > 0 {
            s.push_str(&format!(" +{more}"));
        }
        s
    };
    let mut waiting = waiting;
    let mut more = 0;
    loop {
        let s = render(&parts, &waiting, more);
        if s.chars().count() <= LIMIT {
            return s;
        }
        // the longest list gives up its last item; what waits for the
        // person goes last
        let longest = parts.iter_mut().map(|(_, items)| items).filter(|items| !items.is_empty()).max_by_key(|items| items.len());
        match longest {
            Some(items) => {
                items.pop();
            }
            None if !waiting.1.is_empty() => {
                waiting.1.pop();
            }
            None => return cut(&s, LIMIT),
        }
        more += 1;
        parts.retain(|(_, items)| !items.is_empty());
    }
}
