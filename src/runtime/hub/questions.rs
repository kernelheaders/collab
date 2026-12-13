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

use super::*;
use crate::store::questions::{self, Answer, Question};

pub(crate) enum Ask {
    Sent(i64),
    Pending(i64),
    Stopped,
}

pub(crate) struct QuestionCall {
    hub: Arc<Hub>,
    pub(crate) stop: Arc<AtomicBool>,
}

impl Drop for QuestionCall {
    fn drop(&mut self) {
        self.hub.question_calls.lock().unwrap_or_else(|e| e.into_inner()).retain(|(_, flag)| !Arc::ptr_eq(flag, &self.stop));
    }
}

impl Hub {
    pub(crate) fn question_call(self: &Arc<Self>, name: &str) -> QuestionCall {
        let stop = Arc::new(AtomicBool::new(false));
        self.question_calls.lock().unwrap_or_else(|e| e.into_inner()).push((name.to_owned(), stop.clone()));
        QuestionCall { hub: self.clone(), stop }
    }

    pub(crate) fn stop_question_calls(&self, names: &[String]) {
        let all = names.iter().any(|n| n == "all");
        for (name, stop) in &*self.question_calls.lock().unwrap_or_else(|e| e.into_inner()) {
            if all || names.contains(name) {
                stop.store(true, Ordering::Release);
            }
        }
    }

    pub(crate) fn open_question(&self, member: &str, questions: &[Question], stop: impl Fn() -> bool) -> stoolap::Result<Ask> {
        let Some(st) = self.lock_until(&self.state, &stop) else { return Ok(Ask::Stopped) };
        if let Some(id) = st.session.pending_question_id(member)? {
            return Ok(Ask::Pending(id));
        }
        if stop() || self.is_stopping() {
            return Ok(Ask::Stopped);
        }
        let id = st.next_msg;
        let body = format!("Asked the user question #{id}.");
        let about = About { step: Some(questions::OPEN.into()), ..About::default() };
        st.session.post_question(id, member, questions, &body)?;
        let person = st.person.clone();
        self.publish_locked(st, member, "ask", &body, None, person.as_deref(), &about, false);
        Ok(Ask::Sent(id))
    }

    pub(crate) fn answer_question(&self, id: i64, person: &str, answers: Option<&[Answer]>, wake: bool) -> Result<bool, String> {
        let Some(st) = self.lock_until(&self.state, || false) else { return Ok(false) };
        let Some(card) = st.session.pending_question(id).map_err(|e| e.to_string())? else { return Ok(false) };
        let body = match answers {
            Some(answers) => questions::answer_text(&card, answers)?,
            None => format!("The user closed question #{id} without an answer."),
        };
        let step = if wake { questions::ANSWER } else { questions::CLOSED };
        let about = About { step: Some(step.into()), whom: Some(card.member.clone()), ..About::default() };
        self.settle_question(st, id, person, &body, &about, wake.then_some(card.member.as_str())).map_err(|e| e.to_string())
    }

    pub(crate) fn close_member_question(&self, name: &str, person: &str) -> Result<bool, String> {
        let Some(st) = self.lock_until(&self.state, || false) else { return Ok(false) };
        let id = st.session.pending_question_id(name).map_err(|e| e.to_string())?;
        drop(st);
        id.map_or(Ok(false), |id| self.answer_question(id, person, None, false))
    }

    fn settle_question(&self, st: MutexGuard<'_, State>, card: i64, person: &str, body: &str, about: &About, wake: Option<&str>) -> stoolap::Result<bool> {
        if !st.session.settle_question(card, st.next_msg, person, body, about)? {
            return Ok(false);
        }
        self.publish_locked(st, person, "ask", body, None, wake, about, false);
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::questions::OptionItem;

    fn hub() -> Hub {
        let db = stoolap::Database::open_in_memory().unwrap();
        crate::store::init_schema(&db).unwrap();
        let hub = Hub::new(Session::new(db).unwrap()).unwrap();
        hub.set_person("pat");
        hub.set_roster(vec!["ann".into(), "bob".into()]);
        hub
    }

    fn input() -> [Question; 1] {
        [Question {
            header: "Format".into(),
            question: "Which format?".into(),
            options: vec![OptionItem { label: "SQL".into(), description: "Database".into() }, OptionItem { label: "Text".into(), description: "File".into() }],
            multi: false,
        }]
    }

    #[test]
    fn commits_one_result_and_wakes_only_its_member() {
        let hub = hub();
        let (tx, rx) = std::sync::mpsc::channel();
        hub.set_listener(tx);
        let Ask::Sent(id) = hub.open_question("ann", &input(), || false).unwrap() else { panic!("question not sent") };
        assert_eq!(rx.try_recv().unwrap().mentions, ["pat"]);
        assert!(matches!(hub.open_question("ann", &input(), || false).unwrap(), Ask::Pending(n) if n == id));
        let answers = [Answer { selected: vec![], other: "@all and @bob".into() }];
        assert!(hub.answer_question(id, "pat", Some(&answers), true).unwrap());
        let post = rx.try_recv().unwrap();
        assert_eq!(post.author, "pat");
        assert_eq!(post.mentions, ["ann"]);
        assert!(post.body.ends_with("@all and @bob"));
        assert!(!hub.answer_question(id, "pat", None, true).unwrap());
        assert!(rx.try_recv().is_err());

        let Ask::Sent(id) = hub.open_question("ann", &input(), || false).unwrap() else { panic!("question not sent") };
        let _ = rx.try_recv().unwrap();
        assert!(hub.close_member_question("ann", "pat").unwrap());
        let post = rx.try_recv().unwrap();
        assert!(post.mentions.is_empty());
        assert_eq!(post.body, format!("The user closed question #{id} without an answer."));
    }

    #[test]
    fn stop_before_lock_and_before_commit_creates_no_question() {
        let hub = hub();
        assert!(matches!(hub.open_question("ann", &input(), || true).unwrap(), Ask::Stopped));
        let checks = std::cell::Cell::new(0);
        assert!(matches!(
            hub.open_question("ann", &input(), || {
                let n = checks.get();
                checks.set(n + 1);
                n > 0
            })
            .unwrap(),
            Ask::Stopped
        ));
        assert!(hub.read(|s| s.pending_questions()).unwrap().is_empty());
    }
}
