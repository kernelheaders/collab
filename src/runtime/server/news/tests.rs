use super::*;

fn session() -> Session {
    let db = Database::open("memory://").unwrap();
    store::init_schema(&db).unwrap();
    Session::new(db).unwrap()
}

fn fill(s: &Session, from: i64, to: i64) {
    for id in from..=to {
        s.post(id, "bob", "finding", "ordinary news", &About::default()).unwrap();
    }
}

#[test]
fn catch_up_keeps_the_latest_result_for_each_older_task() {
    let s = session();
    for id in 1..=8 {
        s.add_task(id, &format!("Title {id}"), "bob", None, None).unwrap();
    }
    s.add_task(9, &format!("{}\nnot part of the title", "字".repeat(100)), "bob", None, None).unwrap();
    let notice = |id, task, kind, step, actor, owner: Option<&str>, sha: Option<&str>, body| {
        let about = About { whom: owner.map(str::to_owned), sha: sha.map(str::to_owned), ..About::of(actor, Some(task), Some(step)) };
        s.post(id, SYSTEM, kind, body, &about).unwrap();
    };
    notice(1, 2, "review", "review.back", "bob", Some("ann"), Some("ab123456"), "send back");
    notice(2, 2, "merge", "merge.ok", "ann", None, Some("ff234567"), "merged later");
    notice(3, 2, "review", "review.approve", "bob", Some("ann"), Some("ff234567"), "approved after merge");
    notice(4, 1, "review", "review.approve", "bob", Some("ann"), None, NO_COMMIT_END);
    notice(5, 3, "review", "review.back", "bob", Some("alice"), None, "sent back without a commit");
    notice(6, 4, "drop", "drop.drop", "bob", None, None, "dropped");
    notice(7, 5, "review", "review.approve", "bob", Some("alice"), Some("abcd9876"), "approved, not merged");
    notice(8, 6, "drop", "drop.give", "alice", None, None, "gave back");
    notice(9, 7, "check", "check.alone", "alice", None, Some("c1234567"), "✓ passed: it made no commit, so nothing of it merges");
    notice(10, 8, "done", "done.alone", "alice", None, None, "finished");
    notice(11, 9, "drop", "drop.drop", "bob", None, None, "dropped long title");
    fill(&s, 12, 200);
    notice(201, 5, "merge", "merge.ok", "alice", None, Some("abcd9876"), "recent merge, already shown whole");
    let mut out = String::new();
    assert_eq!(news(&s, "ann", &[], 0, &mut out).unwrap(), 201);
    let results = out.split_once("Task results:\n").expect("results are lost from the older page").1.split_once("\nThe latest,").unwrap().0;
    let expected = format!(
        "- task 1 done, no commit: Title 1\n- task 2 merged ff23456: Title 2\n- task 9 dropped: {}\n- task 8 done, no commit: Title 8\n- task 7 done, no commit: Title 7\n- task 4 dropped: Title 4\n- task 3 sent back: Title 3\n",
        "字".repeat(40),
    );
    assert_eq!(results, expected);
    assert!(out.ends_with("#201 collab [merge] recent merge, already shown whole\n"));
}

#[test]
fn catch_up_without_results_keeps_its_previous_bytes() {
    let s = session();
    s.post(1, "reader", "say", "Look here.", &About::default()).unwrap();
    fill(&s, 2, 201);
    let mut out = String::new();
    assert_eq!(news(&s, "ann", &[], 0, &mut out).unwrap(), 201);
    let mut expected = "You missed 171 messages, #1 to #171. Of those, below are only the ones that mention you \
        and the user's, whole, and plans and decisions, cut to one line; `read` with before=N shows the messages before #N whole.\n\
        #1 reader [say] Look here.\n\nThe latest, from #172:\n"
        .to_owned();
    for id in 172..=201 {
        let _ = writeln!(expected, "#{id} bob [finding] ordinary news");
    }
    assert_eq!(out, expected);
}
