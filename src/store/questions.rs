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

use std::fmt::Write;

use serde::{Deserialize, Serialize};

use super::{About, INSERT_MESSAGE, Session};

pub(crate) const OPEN: &str = "ask.open";
pub(crate) const ANSWER: &str = "ask.answer";
pub(crate) const CLOSED: &str = "ask.closed";

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct PendingQuestion {
    pub id: i64,
    pub member: String,
    pub questions: Vec<Question>,
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct Question {
    pub header: String,
    pub question: String,
    pub options: Vec<OptionItem>,
    #[serde(default)]
    pub multi: bool,
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct OptionItem {
    pub label: String,
    pub description: String,
}

/// Both front ends send indices, not unchecked copies of option labels.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Answer {
    pub selected: Vec<usize>,
    pub other: String,
}

pub(crate) fn validate(questions: &[Question]) -> Result<(), &'static str> {
    if !(1..=4).contains(&questions.len()) {
        return Err("Enter one to four questions.");
    }
    for q in questions {
        if q.header.trim().is_empty() || q.question.trim().is_empty() {
            return Err("Enter a header and text for each question.");
        }
        if !(2..=4).contains(&q.options.len()) {
            return Err("Enter two to four options for each question.");
        }
        for (i, option) in q.options.iter().enumerate() {
            if option.label.trim().is_empty() || option.description.trim().is_empty() {
                return Err("Enter a label and description for each option.");
            }
            if q.options[..i].iter().any(|o| o.label.trim() == option.label.trim()) {
                return Err("Use a different label for each option in a question.");
            }
        }
    }
    Ok(())
}

pub(crate) fn validate_answers(questions: &[Question], answers: &[Answer]) -> Result<(), &'static str> {
    if questions.len() != answers.len() {
        return Err("Answer each question before you send.");
    }
    for (q, a) in questions.iter().zip(answers) {
        let custom = !a.other.trim().is_empty();
        let count = a.selected.len() + usize::from(custom);
        if count == 0 {
            return Err("Answer each question before you send.");
        }
        if !q.multi && count != 1 {
            return Err("Choose one answer for each single-choice question.");
        }
        for (i, &n) in a.selected.iter().enumerate() {
            if n >= q.options.len() || a.selected[..i].contains(&n) {
                return Err("An answer contains an invalid option.");
            }
        }
    }
    Ok(())
}

pub(crate) fn answer_text(card: &PendingQuestion, answers: &[Answer]) -> Result<String, &'static str> {
    validate_answers(&card.questions, answers)?;
    let mut text = format!("The user answered question #{}.", card.id);
    for (q, a) in card.questions.iter().zip(answers) {
        let _ = write!(text, "\n{}:", q.header);
        for (i, option) in q.options.iter().enumerate() {
            if a.selected.contains(&i) {
                let _ = write!(text, "\n- {}", option.label);
            }
        }
        if !a.other.trim().is_empty() {
            let _ = write!(text, "\n- Other:\n{}", a.other);
        }
    }
    Ok(text)
}

impl Session {
    pub(crate) fn unread_question_answers(&self) -> stoolap::Result<Vec<(String, i64, String)>> {
        self.db
            .query(
                "SELECT m.whom, m.id, m.body FROM messages m LEFT JOIN agents a ON a.name = m.whom \
                 WHERE m.step = $1 AND m.whom IS NOT NULL AND m.id > COALESCE(a.seen, 0) ORDER BY m.id",
                (ANSWER,),
            )?
            .map(|row| row.and_then(|r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))))
            .collect()
    }

    pub(crate) fn pending_questions(&self) -> stoolap::Result<Vec<PendingQuestion>> {
        self.db
            .query("SELECT id, member, questions FROM pending_questions ORDER BY id", ())?
            .map(|row| {
                let row = row?;
                let json: String = row.get(2)?;
                Ok(PendingQuestion {
                    id: row.get(0)?,
                    member: row.get(1)?,
                    questions: serde_json::from_str(&json).map_err(|e| stoolap::Error::internal(format!("Invalid question record: {e}")))?,
                })
            })
            .collect()
    }

    pub(crate) fn pending_question_id(&self, member: &str) -> stoolap::Result<Option<i64>> {
        let mut rows = self.db.query("SELECT id FROM pending_questions WHERE member = $1", (member,))?;
        if rows.advance() { Ok(Some(super::int(rows.current_row(), 0))) } else { rows.error().map_or(Ok(None), Err) }
    }

    pub(crate) fn pending_question(&self, id: i64) -> stoolap::Result<Option<PendingQuestion>> {
        let mut rows = self.db.query("SELECT member, questions FROM pending_questions WHERE id = $1", (id,))?;
        let Some(row) = rows.next().transpose()? else { return Ok(None) };
        let json: String = row.get(1)?;
        let questions = serde_json::from_str(&json).map_err(|e| stoolap::Error::internal(format!("Invalid question record: {e}")))?;
        Ok(Some(PendingQuestion { id, member: row.get(0)?, questions }))
    }

    pub(crate) fn post_question(&self, id: i64, member: &str, questions: &[Question], body: &str) -> stoolap::Result<()> {
        let json = serde_json::to_string(questions).map_err(|e| stoolap::Error::internal(format!("Cannot save question: {e}")))?;
        let mut tx = self.db.begin()?;
        tx.execute("INSERT INTO pending_questions (id, member, questions) VALUES ($1, $2, $3)", (id, member, json.as_str()))?;
        tx.execute(INSERT_MESSAGE, (id, member, "ask", body, None::<&str>, None::<i64>, None::<&str>, Some(OPEN), None::<&str>))?;
        tx.commit()
    }

    pub(crate) fn settle_question(&self, card: i64, id: i64, person: &str, body: &str, about: &About) -> stoolap::Result<bool> {
        let mut tx = self.db.begin()?;
        if tx.execute("DELETE FROM pending_questions WHERE id = $1", (card,))? == 0 {
            return Ok(false);
        }
        let About { actor, task, sha, step, whom } = about;
        tx.execute(INSERT_MESSAGE, (id, person, "ask", body, actor.as_deref(), *task, sha.as_deref(), step.as_deref(), whom.as_deref()))?;
        tx.commit()?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::init_schema;

    fn example() -> Vec<Question> {
        serde_json::from_str(
            r#"[{"header":"Format","question":"How should we store the values?","multi":true,"options":[
              {"label":"Plain text","description":"Use a text file."},{"label":"SQL","description":"Use a database."}]}]"#,
        )
        .unwrap()
    }

    #[test]
    fn validate_and_format_the_persons_answer() {
        let questions = example();
        validate(&questions).unwrap();
        let card = PendingQuestion { id: 2, member: "ann".into(), questions };
        let a = Answer { selected: vec![1, 0], other: "  keep this\nand this  ".into() };
        assert_eq!(answer_text(&card, &[a]).unwrap(), "The user answered question #2.\nFormat:\n- Plain text\n- SQL\n- Other:\n  keep this\nand this  ");
        assert!(answer_text(&card, &[]).is_err());
        assert!(answer_text(&card, &[Answer { selected: vec![1, 1], ..Answer::default() }]).is_err());
    }

    #[test]
    fn save_question_and_answer_with_group_history() {
        let dir = tempfile::tempdir().unwrap();
        let dsn = format!("file://{}", dir.path().join("db").display());
        let db = stoolap::Database::open(&dsn).unwrap();
        init_schema(&db).unwrap();
        let s = Session::new(db.clone()).unwrap();
        s.post_question(7, "ann", &example(), "Question #7 sent.").unwrap();
        assert!(s.post_question(8, "ann", &example(), "Duplicate").is_err());
        assert_eq!(s.pending_question_id("ann").unwrap(), Some(7));
        s.rename_member("ann", "rob", false).unwrap();
        drop(s);
        db.close().unwrap();

        let db = stoolap::Database::open(&dsn).unwrap();
        let s = Session::new(db).unwrap();
        assert_eq!(s.pending_questions().unwrap(), [PendingQuestion { id: 7, member: "rob".into(), questions: example() }]);
        let about = About { whom: Some("rob".into()), step: Some(ANSWER.into()), ..About::default() };
        assert!(s.settle_question(7, 7, "person", "Colliding message", &about).is_err());
        assert_eq!(s.pending_question_id("rob").unwrap(), Some(7));
        assert!(s.settle_question(7, 8, "person", "The user answered question #7.", &about).unwrap());
        assert!(!s.settle_question(7, 9, "person", "Duplicate", &about).unwrap());
        assert!(s.pending_questions().unwrap().is_empty());
        let mut posts = Vec::new();
        s.recent(10, &mut posts).unwrap();
        assert_eq!(posts.len(), 2);
        let post = posts.iter().find(|p| p.id == 8).unwrap();
        assert_eq!((post.author.as_str(), post.body.as_str()), ("person", "The user answered question #7."));
        assert_eq!(post.about.whom.as_deref(), Some("rob"));
        assert_eq!(s.unread_question_answers().unwrap(), [("rob".into(), 8, post.body.clone())]);
    }

    #[test]
    fn a_renamed_member_recovers_only_its_unread_answer() {
        let dir = tempfile::tempdir().unwrap();
        let dsn = format!("file://{}", dir.path().join("db").display());
        let db = stoolap::Database::open(&dsn).unwrap();
        init_schema(&db).unwrap();
        let s = Session::new(db.clone()).unwrap();
        s.join("ann").unwrap();
        let about = About { whom: Some("ann".into()), step: Some(ANSWER.into()), ..About::default() };
        for id in [1, 3] {
            s.post_question(id, "ann", &example(), "Question sent.").unwrap();
            assert!(s.settle_question(id, id + 1, "person", "The user answered.", &about).unwrap());
        }
        s.set_seen("ann", 2).unwrap();
        s.rename_member("ann", "rob", false).unwrap();
        drop(s);
        db.close().unwrap();

        let db = stoolap::Database::open(&dsn).unwrap();
        let s = Session::new(db).unwrap();
        assert_eq!(s.unread_question_answers().unwrap(), [("rob".into(), 4, "The user answered.".into())]);
        s.rename_member("rob", "ann", true).unwrap();
        assert_eq!(s.unread_question_answers().unwrap(), [("ann".into(), 4, "The user answered.".into())]);
        s.set_seen("ann", 4).unwrap();
        assert!(s.unread_question_answers().unwrap().is_empty());
    }
}
