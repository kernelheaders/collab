use std::path::{Path, PathBuf};

/// How many times in a row a member makes the same call with the same
/// result before its hook refuses that call once (omp's loop guard).
pub const LOOP: u32 = 3;

/// A call as the loop guard compares it: its tool and its input, whose keys
/// serde_json keeps sorted, on one line.
pub fn call_key(tool: &str, input: &serde_json::Value) -> String {
    format!("{tool} {input}")
}

/// Where the call member `name` loops on waits for its hook.
fn loop_file(data: &Path, name: &str) -> PathBuf {
    data.join("loops").join(name)
}

/// Keeps the call `key` member `name` loops on, with its `result`, for its
/// hook to refuse; None forgets it.
pub fn keep_loop(data: &Path, name: &str, looped: Option<(&str, &str)>) -> std::io::Result<()> {
    let file = loop_file(data, name);
    let Some((key, result)) = looped else {
        return match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    };
    std::fs::create_dir_all(data.join("loops"))?;
    let short: String = result.chars().take(200).collect::<String>().replace('\n', " ");
    std::fs::write(file, format!("{key}\n{short}"))
}

/// Why member `name`'s call is refused: it is the one it loops on.
pub(super) fn looped(data: &Path, name: &str, tool: &str, input: &serde_json::Value) -> Option<String> {
    let kept = std::fs::read_to_string(loop_file(data, name)).ok()?;
    let (key, result) = kept.split_once('\n')?;
    (key == call_key(tool, input)).then(|| {
        format!(
            "you made this {tool} call {LOOP} times in a row and it gave the same result each time ({result}). Do not make it again: \
             change the call or try another way; if you are stuck, drop your task with reopen and a handoff note"
        )
    })
}
