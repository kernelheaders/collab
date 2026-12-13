use std::path::{Component, Path, PathBuf};

/// Why an edit of a file in collab's data `data` is refused: its rules,
/// check, allowed calls and database are the person's, and another
/// member's worktree is that member's; member `name` at `cwd` changes only
/// what is in its own worktree there (with no name, a hook of an older
/// collab, the tree `cwd` is in). None for a call that edits no file in it.
/// Codex's `apply_patch` edits every file its patch names.
pub(super) fn closed(data: &Path, name: Option<&str>, cwd: &Path, tool: &str, input: &serde_json::Value) -> Option<String> {
    let read = match tool {
        "Read" => input["file_path"].as_str(),
        "Grep" | "Glob" => input["path"].as_str(),
        _ => None,
    };
    if let Some(settings) = read.and_then(|p| private_settings(data, &cwd.join(p))) {
        return Some(settings.message(false));
    }
    let paths = match tool {
        "Edit" | "Write" | "MultiEdit" => vec![input["file_path"].as_str()?],
        "NotebookEdit" => vec![input["notebook_path"].as_str()?],
        "apply_patch" => patched(input["command"].as_str()?),
        "move_lines" | "mcp__collab__move_lines" => vec![input["source"].as_str()?, input["target"].as_str()?],
        _ => return None,
    };
    let own = own_tree(data, name, cwd);
    let at = paths.into_iter().map(|p| cwd.join(p)).find(|at| shut(data, own.as_deref(), at))?;
    Some(not_yours(&at))
}

fn not_yours(at: &Path) -> String {
    format!("{} is collab's, not yours to change: post what should change in it, or ask the person", lexical(at).display())
}

/// The files in collab's data that are the person's to change: a Claude
/// Code member's Edit or Write of one is asked of the person, not refused.
/// `env/` is not one of them: a key in it would show on the card.
const PERSON_FILES: [&str; 6] = ["check", "check-timeout", "rules", "roles", "allowed", "DESIGN.md"];

/// What a refusal of a shell write to one of `PERSON_FILES` adds, for a
/// Claude Code member: the edit tools ask the person.
pub(super) const ASK_HINT: &str = ". To change it, use your Edit or Write tool: collab asks the person";

/// Whether `at`, as the file system has it, is one of `PERSON_FILES` in
/// collab's data `data`: a link to the database is not.
pub(super) fn person_file(data: &Path, at: &Path) -> bool {
    let data = real(data, 0).unwrap_or_else(|| data.to_path_buf());
    let at = real(at, 0).unwrap_or_else(|| lexical(at));
    PERSON_FILES.iter().map(|f| data.join(f)).any(|f| under(&at, &f) && under(&f, &at))
}

/// Why member `name`'s Edit, Write, MultiEdit or NotebookEdit in `cwd` is
/// asked of the person, not refused: the file it edits is collab's and one
/// of `PERSON_FILES`. None for any other call; `refusal` then says whether
/// it runs. The person's yes allows that one call.
pub fn asked(data: &Path, name: Option<&str>, cwd: &Path, tool: &str, input: &serde_json::Value) -> Option<String> {
    let path = match tool {
        "Edit" | "Write" | "MultiEdit" => input["file_path"].as_str()?,
        "NotebookEdit" => input["notebook_path"].as_str()?,
        _ => return None,
    };
    // only a path named as one of them is: a link by another name to one
    // is refused (`closed`), and no other edit pays for the file system
    if !Path::new(path).file_name().is_some_and(|n| PERSON_FILES.iter().any(|f| n == *f)) {
        return None;
    }
    let at = cwd.join(path);
    (shut(data, own_tree(data, name, cwd).as_deref(), &at) && person_file(data, &at)).then(|| not_yours(&at))
}

/// The files a Codex patch adds, updates, deletes or moves one to.
pub(super) fn patched(patch: &str) -> Vec<&str> {
    let heads = ["*** Add File: ", "*** Update File: ", "*** Delete File: ", "*** Move to: "];
    let mut hunk = false;
    patch
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim_start();
            if trimmed.starts_with("@@") {
                hunk = true;
            }
            // Inside a hunk a single leading space marks a context line.
            if hunk && line.starts_with(' ') && !line.starts_with("  ") {
                return None;
            }
            let path = heads.iter().find_map(|h| trimmed.strip_prefix(h))?;
            hunk = false;
            Some(path.trim())
        })
        .collect()
}

/// Member `name`'s worktree in collab's data `data`; with no name, a hook
/// of an older collab, the tree `cwd` is in.
pub(super) fn own_tree(data: &Path, name: Option<&str>, cwd: &Path) -> Option<PathBuf> {
    let trees = data.join("worktrees");
    match name {
        Some(n) => Some(trees.join(n)),
        None => cwd.strip_prefix(&trees).ok().and_then(|r| r.components().next()).map(|c| trees.join(c)),
    }
}

/// Whether `at` is `base` or under it; on Windows in any letter case, as
/// NTFS takes a path (/c/users/u is C:\Users\u).
pub(super) fn under(at: &Path, base: &Path) -> bool {
    if cfg!(windows) {
        let low = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
        low(at).starts_with(low(base))
    } else {
        at.starts_with(base)
    }
}

pub(super) fn mcp_settings_message() -> String {
    "Only the person can change MCP servers. Ask them to use collab mcp-server in their terminal.".into()
}

fn mcp_private_message() -> String {
    "MCP settings are private. Use collab mcp-server list to see the configured server names and hosts.".into()
}

fn mcp_settings_path(at: &Path) -> bool {
    // Ordinary tool paths never need to look up the person's settings directory.
    at.components().any(|part| part.as_os_str().eq_ignore_ascii_case("mcp"))
        && crate::mcp_config::directory().is_ok_and(|dir| under(at, &dir) || real(&dir, 0).is_some_and(|dir| under(at, &dir)))
}

#[derive(Clone, Copy)]
pub(super) enum PrivateSettings {
    Mcp,
    Trust,
}

impl PrivateSettings {
    pub(super) fn message(self, write: bool) -> String {
        match self {
            Self::Mcp if write => mcp_settings_message(),
            Self::Mcp => mcp_private_message(),
            Self::Trust => "Only the person can access repository trust records. Restart collab to review repository trust.".into(),
        }
    }
}

pub(super) fn private_settings(data: &Path, at: &Path) -> Option<PrivateSettings> {
    let read = |path: &Path| {
        if path.file_name().is_some_and(|name| name.eq_ignore_ascii_case(crate::trust::FILE) || name.eq_ignore_ascii_case(crate::trust::PENDING_FILE))
            && let Some(parent) = path.parent()
            && (parent == data || real(data, 0).is_some_and(|dir| parent == dir || cfg!(windows) && under(parent, &dir) && under(&dir, parent)))
        {
            return Some(PrivateSettings::Trust);
        }
        mcp_settings_path(path).then_some(PrivateSettings::Mcp)
    };
    read(&lexical(at)).or_else(|| real(at, 0).and_then(|path| read(&path)))
}

/// Whether path `at`, as given (../ and all), is collab's or another
/// member's: in the data `data`, past the member's own tree `own`; as
/// written, or as the file system has it, so a symlink in its own tree to
/// past it (`ln -s ../.. up`) does not open the rest. Each
/// starts from `at` as given: after a symlink, its ../ is the file
/// system's. A path whose links this cannot follow (a loop)
/// is shut when it is in the data as written.
pub(super) fn shut(data: &Path, own: Option<&Path>, at: &Path) -> bool {
    let shut_in = |at: &Path, data: &Path, own: Option<&Path>| under(at, data) && !own.is_some_and(|o| under(at, o));
    let written = lexical(at);
    if shut_in(&written, data, own) || mcp_settings_path(&written) {
        return true;
    }
    match real(at, 0) {
        Some(r) => shut_in(&r, &real(data, 0).unwrap_or_else(|| data.to_path_buf()), own.and_then(|o| real(o, 0)).as_deref()) || mcp_settings_path(&r),
        None => under(&written, data),
    }
}

/// Whether an edit is both written under `tree` and stays there after links.
pub(crate) fn in_tree(tree: &Path, at: &Path) -> bool {
    under(&lexical(at), &lexical(tree)) && real(at, 0).zip(real(tree, 0)).is_some_and(|(at, tree)| under(&at, &tree))
}

/// `at` as the file system has it: its deepest part that is there with
/// its symlinks followed, the rest as written (the file need not exist);
/// a symlink whose target is not there yet (a write makes it) is followed
/// too. None past 40 links, as a loop is.
pub(super) fn real(at: &Path, links: u32) -> Option<PathBuf> {
    let parts: Vec<Component> = at.components().collect();
    for n in (1..=parts.len()).rev() {
        let base: PathBuf = parts[..n].iter().collect();
        let rest: PathBuf = parts[n..].iter().collect();
        if let Ok(r) = std::fs::canonicalize(&base) {
            // a ../ past a part not there may climb back to a link
            return if parts[n..].contains(&Component::ParentDir) { real(&lexical(&r.join(rest)), links) } else { Some(r.join(rest)) };
        }
        if let Ok(to) = std::fs::read_link(&base) {
            if links >= 40 {
                return None;
            }
            return real(&base.parent().unwrap_or(&base).join(to).join(rest), links + 1);
        }
    }
    Some(at.to_path_buf())
}

/// `path` from `cwd` as written, ../ and all: the file need not exist yet.
pub(super) fn resolve(cwd: &Path, path: &str) -> PathBuf {
    lexical(&cwd.join(path))
}

/// `path` with its ../ and ./ taken as written.
pub(super) fn lexical(path: &Path) -> PathBuf {
    let mut at = PathBuf::new();
    for c in path.components() {
        match c {
            Component::ParentDir => {
                at.pop();
            }
            Component::CurDir => {}
            c => at.push(c),
        }
    }
    at
}
