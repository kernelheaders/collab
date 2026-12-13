use super::*;
use std::process::Command;

fn task(status: &str, no_commit: bool, done_at: Option<&str>) -> TaskState {
    TaskState { id: 1, status: status.into(), no_commit, done_at: done_at.map(str::to_owned) }
}

#[test]
fn only_a_dropped_merged_or_no_commit_task_can_go() {
    let merged = |sha: &str| sha == "in";
    let of = |t: Option<TaskState>| state_of(t.as_ref(), merged);
    assert_eq!(of(Some(task("dropped", false, None))), ("dropped".into(), true));
    assert_eq!(of(Some(task("done", true, None))), ("done, no commit".into(), true));
    assert_eq!(of(Some(task("done", false, Some("in")))), ("merged".into(), true));
    assert_eq!(of(Some(task("done", false, Some("out")))), ("done, not merged yet".into(), false));
    // reopened after its approval: claimed again, kept
    assert_eq!(of(Some(task("claimed", false, Some("in")))), ("claimed".into(), false));
    assert_eq!(of(Some(task("review", false, Some("in")))), ("review".into(), false));
    assert_eq!(of(None), ("no such task".into(), false));
}

#[test]
fn a_commit_is_merged_as_it_is_or_as_a_rebase_moved_it() {
    let repo = tempfile::tempdir().unwrap();
    let r = repo.path();
    let git = |args: &[&str]| {
        let out = Command::new("git").arg("-C").arg(r).args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"]).args(args).output().unwrap();
        assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    };
    git(&["init", "-q", "-b", "main"]);
    std::fs::write(r.join("a"), "a").unwrap();
    git(&["add", "a"]);
    git(&["commit", "-q", "-m", "a"]);
    git(&["checkout", "-q", "-b", "work"]);
    std::fs::write(r.join("b"), "b").unwrap();
    git(&["add", "b"]);
    git(&["commit", "-q", "-m", "b"]);
    let done = git(&["rev-parse", "HEAD"]);
    git(&["checkout", "-q", "main"]);
    assert!(!merged(r, &done));
    // main moves on, and the work merges rebased: a new commit, the same change
    std::fs::write(r.join("c"), "c").unwrap();
    git(&["add", "c"]);
    git(&["commit", "-q", "-m", "c"]);
    git(&["cherry-pick", &done]);
    assert_ne!(git(&["rev-parse", "HEAD"]), done);
    assert!(merged(r, &done));
    // a sha git does not know is not merged
    assert!(!merged(r, "0123456789abcdef0123456789abcdef01234567"));
}
