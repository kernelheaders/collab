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
use crate::mcp::fake::{Log, echo, recorded, serve};
use crate::mcp_config;
use serde_json::json;

const TOKEN: &str = "fake-forward-token-1401";
const FULL: &str = "mcp__collab__fixture__fixture_echo";

fn store() -> Session {
    let db = stoolap::Database::open("memory://").unwrap();
    crate::store::init_schema(&db).unwrap();
    Session::new(db).unwrap()
}

fn requests(log: &Log, method: &str) -> usize {
    log.lock().unwrap().iter().filter(|r| r.json()["method"] == method).count()
}

/// The fake server `fixture` with the echo tool approved, its token fake.
fn fixture(dir: &Path) -> Log {
    let (url, log) = serve(recorded("call_json"));
    mcp_config::save(dir, "fixture", &url, Some(TOKEN), &[echo()]).unwrap();
    log
}

/// Member `name`'s call `call_id` of the fixture's echo with `args`, as
/// the member's program sends it; collab not closing.
fn send(s: &Session, dir: &Path, name: &str, call_id: &str, args: &Value) -> (String, bool) {
    call(s, Some(dir), name, call_id, FULL, args, Arc::default(), &AtomicBool::new(false))
}

/// Member `name`'s card for call `call` with `args`, answered: allowed
/// as shown, or refused.
fn card(name: &str, dir: &Path, request: &str, call: &str, args: &Value, allow: bool) {
    asked(name, Some(dir), request, call, FULL, args).unwrap();
    answered(name, request, allow.then_some(args));
}

/// The server's `tools/list` names a person's tool `<server>__<tool>`:
/// none of collab's own tools has `__`, so the hook tells them apart.
#[test]
fn no_collab_tool_name_has_two_underscores() {
    let list: Value = serde_json::from_str(crate::runtime::mcp::TOOLS).unwrap();
    for t in list["tools"].as_array().unwrap() {
        let name = t["name"].as_str().unwrap();
        assert!(!name.contains("__"), "{name}");
        assert!(!is_forwarded(&format!("{COLLAB}{name}")), "{name}");
    }
    assert!(is_forwarded(FULL));
    assert!(!is_forwarded("mcp__fixture__fixture_echo"));
}

/// A new conversation asks the servers once and keeps what it lists; a
/// second list (a reconnect) and a resume get the same bytes, asking
/// nothing. A conversation from before collab kept offers lists none,
/// and a new one (/clear) asks again.
#[test]
fn a_conversation_s_tools_are_asked_once_and_kept() {
    let disk = tempfile::tempdir().unwrap();
    let dir = disk.path().join("mcp");
    let log = fixture(&dir);
    let s = store();
    let stop = AtomicBool::new(false);

    let first = list(&s, Some(&dir), "ann", &stop);
    assert_eq!(first, [json!({"name": "fixture__fixture_echo", "description": echo().description, "inputSchema": echo().input_schema})]);
    assert_eq!(requests(&log, "tools/list"), 1);
    assert_eq!(list(&s, Some(&dir), "ann", &stop), first);
    s.save_session("ann", "session-1", None).unwrap();
    assert_eq!(list(&s, Some(&dir), "ann", &stop), first);
    assert_eq!(requests(&log, "tools/list"), 1, "a kept offer asks no server");

    // a conversation begun before collab kept offers
    s.save_session("bob", "old-session", None).unwrap();
    assert_eq!(list(&s, Some(&dir), "bob", &stop), Vec::<Value>::new());
    assert_eq!(requests(&log, "tools/list"), 1);

    s.forget_session("bob").unwrap();
    assert_eq!(list(&s, Some(&dir), "bob", &stop), first);
    assert_eq!(requests(&log, "tools/list"), 2);
}

/// What `list` adds to a Claude Code member's start, per call: with no
/// settings, no server, one server asked (a new conversation) and one
/// kept (a resume).
/// `cargo test --lib list_cost -- --ignored --nocapture`.
#[test]
#[ignore]
fn list_cost() {
    use std::sync::atomic::Ordering::Relaxed;
    let disk = tempfile::tempdir().unwrap();
    let (empty, dir) = (disk.path().join("empty"), disk.path().join("mcp"));
    fixture(&dir);
    let s = store();
    let stop = AtomicBool::new(false);
    let measure = |label: &str, rounds: u32, f: &dyn Fn(u32)| {
        let (allocs, bytes, at) = (crate::ALLOCS.load(Relaxed), crate::ALLOC_BYTES.load(Relaxed), std::time::Instant::now());
        for n in 0..rounds {
            f(n);
        }
        let took = at.elapsed() / rounds;
        let (allocs, bytes) = ((crate::ALLOCS.load(Relaxed) - allocs) / u64::from(rounds), (crate::ALLOC_BYTES.load(Relaxed) - bytes) / u64::from(rounds));
        println!("{label}: {took:?}, {allocs} allocations, {bytes} bytes per call");
    };
    measure("no settings", 200, &|n| drop(list(&s, None, &format!("a{n}"), &stop)));
    measure("no server", 200, &|n| drop(list(&s, Some(&empty), &format!("b{n}"), &stop)));
    measure("one server, asked", 50, &|n| drop(list(&s, Some(&dir), &format!("c{n}"), &stop)));
    measure("one server, kept", 200, &|_| drop(list(&s, Some(&dir), "c0", &stop)));
}

/// With no MCP server the list is empty and nothing is asked.
#[test]
fn no_server_lists_nothing() {
    let disk = tempfile::tempdir().unwrap();
    let s = store();
    let stop = AtomicBool::new(false);
    assert!(list(&s, Some(&disk.path().join("mcp")), "ann", &stop).is_empty());
    assert!(list(&s, None, "cid", &stop).is_empty());
}

/// Two calls with the same arguments each want a card: one allowed sends
/// one request, the other none. The allowed call again gets its kept
/// result, sending nothing. The token is in no output.
#[test]
fn one_allowance_sends_at_most_one_request() {
    let disk = tempfile::tempdir().unwrap();
    let dir = disk.path().join("mcp");
    let log = fixture(&dir);
    let s = store();
    list(&s, Some(&dir), "ann", &AtomicBool::new(false));
    let args = json!({"text": "hello"});
    card("ann", &dir, "r1", "toolu_1", &args, true);
    asked("ann", Some(&dir), "r2", "toolu_2", FULL, &args).unwrap();

    let (text, is_error) = send(&s, &dir, "ann", "toolu_1", &args);
    assert_eq!((text.as_str(), is_error), (format!("{}hello", mcp_tools::OUTPUT_HEAD).as_str(), false));
    let (text, is_error) = send(&s, &dir, "ann", "toolu_2", &args);
    assert_eq!((text.as_str(), is_error), (format!("{FULL} not run: the person did not allow this call.").as_str(), true));
    assert_eq!(requests(&log, "tools/call"), 1);
    assert_eq!(send(&s, &dir, "ann", "toolu_1", &args).0, format!("{}hello", mcp_tools::OUTPUT_HEAD));
    assert_eq!(requests(&log, "tools/call"), 1);
    let sent = log.lock().unwrap().iter().find(|r| r.json()["method"] == "tools/call").unwrap().clone();
    assert_eq!(sent.header("authorization"), Some(format!("Bearer {TOKEN}").as_str()));
    assert!(!text.contains(TOKEN));
}

/// A refused card, other arguments than the card showed, a server
/// removed after the card, a /stop before the answer or before the call:
/// no request goes, and the member reads why.
#[test]
fn a_call_the_person_did_not_allow_as_it_comes_sends_nothing() {
    let disk = tempfile::tempdir().unwrap();
    let dir = disk.path().join("mcp");
    let log = fixture(&dir);
    let s = store();
    list(&s, Some(&dir), "ann", &AtomicBool::new(false));
    let args = json!({"text": "hello"});
    let not = |call_id: &str, args: &Value| send(&s, &dir, "ann", call_id, args);

    card("ann", &dir, "r1", "toolu_1", &args, false);
    assert_eq!(not("toolu_1", &args).0, format!("{FULL} not run: the person did not allow this call."));

    card("ann", &dir, "r2", "toolu_2", &args, true);
    assert_eq!(not("toolu_2", &json!({"text": "other"})).0, format!("{FULL} not run: the person allowed another call."));

    // the answer of an ask from before a /stop allows nothing
    asked("ann", Some(&dir), "r3", "toolu_3", FULL, &args).unwrap();
    revoke("ann");
    assert_eq!(answered("ann", "r3", Some(&args)), None);
    assert_eq!(not("toolu_3", &args).0, format!("{FULL} not run: the person did not allow this call."));

    // a /stop after the answer, before the call
    card("ann", &dir, "r4", "toolu_4", &args, true);
    revoke("ann");
    assert_eq!(not("toolu_4", &args).0, format!("{FULL} not run: the person did not allow this call."));

    card("ann", &dir, "r5", "toolu_5", &args, true);
    mcp_config::remove(&dir, "fixture").unwrap();
    assert_eq!(not("toolu_5", &args).0, format!("{FULL} not run: MCP server fixture was removed."));
    assert_eq!(requests(&log, "tools/call"), 0);
}

/// A call the conversation does not offer, or whose server is gone, is
/// not pinned: its ask is refused with why, and no card shows.
#[test]
fn a_call_that_cannot_be_pinned_is_refused_with_why() {
    let disk = tempfile::tempdir().unwrap();
    let dir = disk.path().join("mcp");
    fixture(&dir);
    let s = store();
    let args = json!({});
    assert_eq!(asked("ann", Some(&dir), "r1", "toolu_1", FULL, &args).unwrap_err(), "this conversation does not offer it");
    assert_eq!(refusal("ann", "r1").as_deref(), Some("this conversation does not offer it."));
    list(&s, Some(&dir), "ann", &AtomicBool::new(false));
    mcp_config::remove(&dir, "fixture").unwrap();
    let why = asked("ann", Some(&dir), "r2", "toolu_2", FULL, &args).unwrap_err();
    assert_eq!(why, "no approved MCP server has this tool now: its server was removed or replaced");
    assert_eq!(answered("ann", "r2", Some(&args)), None);
    assert_eq!(asked("ann", None, "r3", "toolu_3", FULL, &args).unwrap_err(), "this member has no MCP server settings");
}

/// A /stop while the server works on the call ends the wait; its result
/// is then not known, which the same call again says.
#[test]
fn a_stop_while_the_call_runs_ends_it() {
    let disk = tempfile::tempdir().unwrap();
    let dir = disk.path().join("mcp");
    let (url, log) = serve(|req| if req.json()["method"] == "tools/call" { None } else { recorded("call_json")(req) });
    mcp_config::save(&dir, "fixture", &url, Some(TOKEN), &[echo()]).unwrap();
    let s = store();
    list(&s, Some(&dir), "ann", &AtomicBool::new(false));
    let args = json!({"text": "hello"});
    card("ann", &dir, "r1", "toolu_1", &args, true);
    std::thread::scope(|scope| {
        let running = scope.spawn(|| send(&s, &dir, "ann", "toolu_1", &args));
        while requests(&log, "tools/call") == 0 {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        revoke("ann");
        let (text, is_error) = running.join().unwrap();
        assert!(is_error && text.starts_with(&format!("{FULL} failed: ")), "{text}");
    });
    assert_eq!(requests(&log, "tools/call"), 1);
}

/// The store kept in `at`, opened: as collab opens it as it starts.
fn store_in(at: &Path) -> Session {
    let db = stoolap::Database::open(&format!("file://{}", at.join("db").display())).unwrap();
    crate::store::init_schema(&db).unwrap();
    Session::new(db).unwrap()
}

/// collab stops after the server got the call and before its result was
/// kept: a child collab sends the call and is killed while the server
/// holds it. After the restart, with the store opened again, the call is
/// not sent again. Its member, and no other, is told once that its result
/// is not known, and the same call again says so.
#[test]
fn a_call_cut_by_a_restart_is_not_sent_again() {
    const CHILD: &str = "COLLAB_TEST_FORWARD_CUT";
    let args = json!({"text": "hello"});
    if let Some(at) = std::env::var_os(CHILD) {
        // the collab that stops: it waits on the answer until it is killed
        let at = std::path::PathBuf::from(at);
        let (s, dir) = (store_in(&at), at.join("mcp"));
        list(&s, Some(&dir), "ann", &AtomicBool::new(false));
        card("ann", &dir, "r1", "toolu_1", &args, true);
        let out = send(&s, &dir, "ann", "toolu_1", &args);
        panic!("the server holds the call, yet it ended: {out:?}");
    }
    let disk = tempfile::tempdir().unwrap();
    let dir = disk.path().join("mcp");
    let (url, log) = serve(|req| if req.json()["method"] == "tools/call" { None } else { recorded("call_json")(req) });
    mcp_config::save(&dir, "fixture", &url, Some(TOKEN), &[echo()]).unwrap();
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "runtime::forward::tests::a_call_cut_by_a_restart_is_not_sent_again"])
        .env(CHILD, disk.path())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while requests(&log, "tools/call") == 0 {
        assert!(child.try_wait().unwrap().is_none() && std::time::Instant::now() < deadline, "the child collab sent no call");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    child.kill().unwrap();
    child.wait().unwrap();

    let s = store_in(disk.path());
    assert!(cut(&s, "bob").unwrap().is_empty(), "another member is told nothing");
    let open = cut(&s, "ann").unwrap();
    assert_eq!(open, [("toolu_1".to_owned(), FULL.to_owned())]);
    // not sent yet: a second restart tells it again
    assert_eq!(cut(&s, "ann").unwrap(), open);
    told(&s, "ann", &open).unwrap();
    assert!(cut(&s, "ann").unwrap().is_empty(), "told once");
    // the conversation goes on with its kept offer
    list(&s, Some(&dir), "ann", &AtomicBool::new(false));
    card("ann", &dir, "r1", "toolu_1", &args, true);
    assert_eq!(send(&s, &dir, "ann", "toolu_1", &args), (unknown(FULL), true));
    assert_eq!(requests(&log, "tools/call"), 1);
}

/// Two members' programs give the same request and call ids for the same
/// arguments: each answer allows only its own member's call, in either
/// order.
#[test]
fn a_member_s_answer_allows_only_its_own_call() {
    let disk = tempfile::tempdir().unwrap();
    let dir = disk.path().join("mcp");
    let log = fixture(&dir);
    let s = store();
    let args = json!({"text": "hello"});
    for (yes, no) in [("ann", "bob"), ("bob", "ann")] {
        let (request, call_id) = (format!("r-{yes}"), format!("toolu-{yes}"));
        for name in [yes, no] {
            list(&s, Some(&dir), name, &AtomicBool::new(false));
            asked(name, Some(&dir), &request, &call_id, FULL, &args).unwrap();
        }
        // answered in the order they did not ask
        assert_eq!(answered(no, &request, None), None);
        assert_eq!(answered(yes, &request, Some(&args)).as_deref(), Some(call_id.as_str()));
        assert_eq!(send(&s, &dir, no, &call_id, &args).0, format!("{FULL} not run: the person did not allow this call."));
        assert_eq!(send(&s, &dir, yes, &call_id, &args).0, format!("{}hello", mcp_tools::OUTPUT_HEAD));
    }
    assert_eq!(requests(&log, "tools/call"), 2);
    // a request withdrawn before its answer allows nothing
    asked("ann", Some(&dir), "r-w", "toolu-w", FULL, &args).unwrap();
    unask("ann", "r-w");
    assert_eq!(answered("ann", "r-w", Some(&args)), None);
}

/// A member renamed keeps its calls: the same call again gets its kept
/// result under the new name and, the rename undone, under the old one.
#[test]
fn a_renamed_member_s_call_is_not_sent_again() {
    let disk = tempfile::tempdir().unwrap();
    let dir = disk.path().join("mcp");
    let log = fixture(&dir);
    let s = store();
    let args = json!({"text": "hello"});
    let done = format!("{}hello", mcp_tools::OUTPUT_HEAD);
    list(&s, Some(&dir), "ann", &AtomicBool::new(false));
    s.save_session("ann", "session-1", None).unwrap();
    card("ann", &dir, "r1", "toolu_1", &args, true);
    assert_eq!(send(&s, &dir, "ann", "toolu_1", &args).0, done);
    s.rename_member("ann", "cleo", false).unwrap();
    list(&s, Some(&dir), "cleo", &AtomicBool::new(false));
    card("cleo", &dir, "r2", "toolu_1", &args, true);
    assert_eq!(send(&s, &dir, "cleo", "toolu_1", &args).0, done);
    s.rename_member("cleo", "ann", true).unwrap();
    card("ann", &dir, "r3", "toolu_1", &args, true);
    assert_eq!(send(&s, &dir, "ann", "toolu_1", &args).0, done);
    assert_eq!(requests(&log, "tools/call"), 1);
}

/// A /stop while the servers are asked for a new conversation's tools
/// ends the asking: none are listed, and none kept.
#[test]
fn a_stop_while_the_tools_are_asked_ends_it() {
    let disk = tempfile::tempdir().unwrap();
    let dir = disk.path().join("mcp");
    let (url, log) = serve(|req| if req.json()["method"] == "tools/list" { None } else { recorded("call_json")(req) });
    mcp_config::save(&dir, "fixture", &url, Some(TOKEN), &[echo()]).unwrap();
    let s = store();
    let listed = std::thread::scope(|scope| {
        let listing = scope.spawn(|| list(&s, Some(&dir), "ann", &AtomicBool::new(false)));
        while requests(&log, "tools/list") == 0 {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        revoke("ann");
        listing.join().unwrap()
    });
    assert!(listed.is_empty());
    assert!(matches!(s.mcp_offered("ann").unwrap(), Offered::Due), "nothing kept");
    // collab closing ends it as well, also one that begins after
    stop_all();
    let closing = AtomicBool::new(true);
    assert!(list(&s, Some(&dir), "ann", &closing).is_empty());
}
