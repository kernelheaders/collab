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

//! The person's MCP tools that collab's own server lists to a member's
//! conversation: fixed as it begins, the same when it goes on.

use super::*;

/// What a member's conversation is offered.
#[derive(Debug, PartialEq)]
pub enum Offered {
    /// A new conversation: the servers are asked once, at its first list.
    Due,
    /// The tools as listed (a JSON array), and the notes on those not
    /// offered that the screen has not shown yet.
    Kept { tools: String, notes: String },
    /// A conversation that began before collab kept offers: no tool, so
    /// its tool list stays as it began.
    None,
}

/// The `calls` session of member `name`'s forwarded MCP calls.
pub fn mcp_calls(name: &str) -> String {
    format!("mcp:{name}")
}

/// The `calls` session of Claude member `name`'s Move Lines calls.
pub fn move_calls(name: &str) -> String {
    format!("move:{name}")
}

fn warning_key(session: &str, tool: &str) -> String {
    format!("{}:{session}{tool}", session.len())
}

impl Session {
    /// What member `name`'s conversation is offered: as kept; due when
    /// none is kept and the member has no conversation to go on with.
    pub fn mcp_offered(&self, name: &str) -> Result<Offered> {
        let mut rows = self.db.query("SELECT tools, notes FROM mcp_offers WHERE name = $1", (name,))?;
        if rows.advance() {
            let r = rows.current_row();
            return Ok(Offered::Kept { tools: text(r, 0).to_owned(), notes: text(r, 1).to_owned() });
        }
        rows.error().map_or(Ok(()), Err)?;
        drop(rows);
        Ok(if self.saved_session(name)?.is_some() { Offered::None } else { Offered::Due })
    }

    /// Keeps member `name`'s offer: `tools` from now on, `notes` until
    /// the screen shows them.
    pub fn mcp_offer_set(&self, name: &str, tools: &str, notes: &str) -> Result<()> {
        self.db.execute(
            "INSERT INTO mcp_offers (name, tools, notes) VALUES ($1, $2, $3) ON CONFLICT (name) DO UPDATE SET tools = $2, notes = $3",
            (name, tools, notes),
        )?;
        Ok(())
    }

    /// The notes of member `name`'s offer the screen has not shown, now
    /// marked shown.
    pub fn mcp_notes_take(&self, name: &str) -> Result<String> {
        let mut rows = self.db.query("SELECT notes FROM mcp_offers WHERE name = $1", (name,))?;
        if !rows.advance() {
            return rows.error().map_or(Ok(String::new()), Err);
        }
        let notes = text(rows.current_row(), 0).to_owned();
        drop(rows);
        if !notes.is_empty() {
            self.db.execute("UPDATE mcp_offers SET notes = '' WHERE name = $1", (name,))?;
        }
        Ok(notes)
    }

    /// The calls of `session` kept as started and never done: (call, tool).
    pub fn calls_started_in(&self, session: &str) -> Result<Vec<(String, String)>> {
        let mut rows = self.db.query("SELECT call, tool FROM calls WHERE session = $1 AND status = 'started'", (session,))?;
        let mut out = Vec::new();
        while rows.advance() {
            let r = rows.current_row();
            out.push((text(r, 0).to_owned(), text(r, 1).to_owned()));
        }
        rows.error().map_or(Ok(out), Err)
    }

    /// Keep an uncertain MCP call separately from a server's actual error.
    pub(crate) fn mcp_unknown(&self, session: &str, call: &str, tool: &str, result: &str, notified: bool) -> Result<()> {
        let mut tx = self.db.begin()?;
        let changed = tx.execute(
            "UPDATE calls SET status = $4, result = $3, is_error = TRUE WHERE session = $1 AND call = $2 AND status = 'started'",
            (session, call, result, if notified { "mcp_notified" } else { "mcp_unknown" }),
        )?;
        if changed != 0 {
            tx.execute(
                "INSERT INTO mcp_warnings (scope, session, call) VALUES ($1, $2, $3) ON CONFLICT (scope) DO UPDATE SET call = $3",
                (warning_key(session, tool), session, call),
            )?;
        }
        tx.commit()
    }

    pub(crate) fn mcp_warning(&self, session: &str, tool: &str) -> Result<Option<String>> {
        let mut rows = self.db.query("SELECT call FROM mcp_warnings WHERE scope = $1", (warning_key(session, tool),))?;
        if rows.advance() { Ok(Some(text(rows.current_row(), 0).to_owned())) } else { rows.error().map_or(Ok(None), Err) }
    }

    /// A card answered by the person acknowledges the warning it showed,
    /// not a later call whose result became unknown while the card was open.
    pub(crate) fn mcp_reviewed(&self, session: &str, tool: &str, call: &str) -> Result<()> {
        self.db.execute("DELETE FROM mcp_warnings WHERE scope = $1 AND call = $2", (warning_key(session, tool), call))?;
        Ok(())
    }

    pub(crate) fn mcp_unknown_notified(&self, session: &str, call: &str) -> Result<()> {
        self.db.execute("UPDATE calls SET status = 'mcp_notified' WHERE session = $1 AND call = $2 AND status = 'mcp_unknown'", (session, call))?;
        Ok(())
    }

    pub(crate) fn mcp_unknown_pending(&self, session: &str) -> Result<Vec<(String, String)>> {
        let mut rows = self.db.query("SELECT call, tool FROM calls WHERE session = $1 AND status = 'mcp_unknown'", (session,))?;
        let mut out = Vec::new();
        while rows.advance() {
            let row = rows.current_row();
            out.push((text(row, 0).to_owned(), text(row, 1).to_owned()));
        }
        rows.error().map_or(Ok(out), Err)
    }

    pub(super) fn mcp_warnings_drop(&self, session: &str) -> Result<()> {
        self.db.execute("DELETE FROM mcp_warnings WHERE session = $1", (session,))?;
        Ok(())
    }

    /// Whether `session` has a call other than `call` of a tool whose
    /// full name begins with `prefix`: a server's process that starts now
    /// lost what such a call did. An error reads as yes.
    pub(crate) fn mcp_called(&self, session: &str, prefix: &str, call: &str) -> bool {
        // LIKE's _ matches any byte: the prefix is checked again here
        let rows = self.db.query("SELECT tool FROM calls WHERE session = $1 AND tool LIKE $2 AND call <> $3", (session, format!("{prefix}%"), call));
        let Ok(mut rows) = rows else { return true };
        while rows.advance() {
            if text(rows.current_row(), 0).starts_with(prefix) {
                return true;
            }
        }
        rows.error().is_some()
    }

    /// Member `name` begins a new conversation: its offer and its
    /// forwarded calls' records go, so its next list asks the servers.
    pub(super) fn mcp_offer_drop(&self, name: &str) -> Result<()> {
        self.db.execute("DELETE FROM mcp_offers WHERE name = $1", (name,))?;
        self.db.execute("DELETE FROM calls WHERE session = $1", (mcp_calls(name),))?;
        self.mcp_warnings_drop(&mcp_calls(name))?;
        Ok(())
    }
}

/// Each read of an offer takes the one row by its member's unique name;
/// the calls a restart cut take the calls key.
#[cfg(test)]
#[test]
fn offer_reads_take_their_indexes() {
    let db = Database::open("memory://").unwrap();
    init_schema(&db).unwrap();
    db.execute("INSERT INTO mcp_offers (name, tools, notes) VALUES ('ann', '[]', '')", ()).unwrap();
    db.execute("INSERT INTO calls (session, call, tool, status) VALUES ('mcp:ann', 'c1', 't', 'started')", ()).unwrap();
    let check = super::openai_plans::check;
    check(&db, "offered", "SELECT tools, notes FROM mcp_offers WHERE name = $1", ("ann",), "Index", false);
    check(&db, "dropped", "DELETE FROM mcp_offers WHERE name = $1", ("ann",), "Index", false);
    check(&db, "started", "SELECT call, tool FROM calls WHERE session = $1 AND status = 'started'", ("mcp:ann",), "calls_key", false);
    check(&db, "warning", "SELECT call FROM mcp_warnings WHERE scope = $1", ("7:mcp:annt",), "Index", false);
}

#[cfg(test)]
#[test]
fn reviews_do_not_erase_a_later_warning_and_the_journal_changes_atomically() {
    let db = Database::open("memory://").unwrap();
    init_schema(&db).unwrap();
    let s = Session::new(db.clone()).unwrap();
    let (session, tool) = ("mcp:ann", "mcp__collab__example__echo");
    s.call_started(session, "lost", tool).unwrap();
    db.execute("DROP TABLE mcp_warnings", ()).unwrap();
    assert!(s.mcp_unknown(session, "lost", tool, "unknown", false).is_err());
    assert!(matches!(s.call_of(session, "lost").unwrap(), Some(Call::Started(_))));
    init_schema(&db).unwrap();
    s.mcp_unknown(session, "lost", tool, "unknown", false).unwrap();
    let shown = s.mcp_warning(session, tool).unwrap().unwrap();
    assert_eq!(shown, "lost");
    s.call_started(session, "later", tool).unwrap();
    s.mcp_unknown(session, "later", tool, "unknown too", false).unwrap();
    s.mcp_unknown_notified(session, "later").unwrap();
    s.mcp_reviewed(session, tool, &shown).unwrap();
    assert_eq!(s.mcp_warning(session, tool).unwrap().as_deref(), Some("later"));
    assert!(s.mcp_warning("mcp:bob", tool).unwrap().is_none());
    s.mcp_offer_drop("ann").unwrap();
    assert!(s.mcp_warning(session, tool).unwrap().is_none());
}
