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
    pub(crate) fn mcp_unknown(&self, session: &str, call: &str, result: &str) -> Result<()> {
        self.db.execute(
            "UPDATE calls SET status = 'mcp_unknown', result = $3, is_error = TRUE WHERE session = $1 AND call = $2 AND status = 'started'",
            (session, call, result),
        )?;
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

    pub(crate) fn mcp_has_unknown(&self, session: &str, prefix: &str) -> Result<bool> {
        let mut rows = self.db.query(
            "SELECT call FROM calls WHERE session = $1 AND status IN ('mcp_unknown', 'mcp_notified') AND call LIKE $2 LIMIT 1",
            (session, format!("{prefix}%")),
        )?;
        if rows.advance() { Ok(true) } else { rows.error().map_or(Ok(false), Err) }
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
}
