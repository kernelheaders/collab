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

//! The person approves remote MCP tools before Collab saves their settings.

use std::io::{self, BufRead, Write};
use std::path::Path;

use crate::mcp::stdio::{self, quoted};
use crate::mcp::{Discovery, Tool};
use crate::mcp_config;

pub fn require_person(interactive: bool, member: bool) -> io::Result<()> {
    if member {
        return Err(io::Error::other("Only the person can change MCP servers. Run this outside the member."));
    }
    if !interactive {
        return Err(io::Error::other("Change MCP servers in an interactive terminal."));
    }
    Ok(())
}

pub fn add(
    dir: &Path,
    name: &str,
    address: &str,
    token: Option<&str>,
    mut input: impl BufRead,
    mut output: impl Write,
    discover: impl FnOnce(&str, &str, Option<&str>) -> io::Result<Discovery>,
) -> io::Result<bool> {
    if mcp_config::read(dir, name)?.is_some() {
        return Err(io::Error::other(format!("Remove MCP server {name} before adding it again.")));
    }
    mcp_config::endpoint(address).map_err(io::Error::other)?;
    if token.is_some_and(|t| !mcp_config::valid_token(t)) {
        return Err(io::Error::other("Enter one valid MCP bearer token."));
    }
    let found = discover(name, address, token)?;
    let Some(tools) = approve(name, &address.escape_debug().to_string(), found, &mut input, &mut output)? else {
        return Ok(false);
    };
    mcp_config::save(dir, name, address, token, &tools)?;
    Ok(true)
}

/// Shows what the server offers and asks; the tools the person took.
fn approve(name: &str, source: &str, found: Discovery, input: &mut impl BufRead, output: &mut impl Write) -> io::Result<Option<Vec<Tool>>> {
    let Discovery { tools, refused } = found;
    writeln!(output, "Tools from {source}:")?;
    for tool in &tools {
        writeln!(output, "  {}: {}", tool.name.escape_debug(), tool.description.escape_debug())?;
    }
    if tools.is_empty() {
        writeln!(output, "  No usable tools.")?;
    }
    for tool in refused {
        writeln!(output, "  Skipped {}: {}", tool.name.escape_debug(), tool.why)?;
    }
    Ok(confirm(&format!("Add {name} with these tools?"), input, output)?.then_some(tools))
}

fn confirm(question: &str, input: &mut impl BufRead, output: &mut impl Write) -> io::Result<bool> {
    write!(output, "{question} Type yes: ")?;
    output.flush()?;
    let mut answer = String::new();
    Ok(input.read_line(&mut answer)? != 0 && answer.trim() == "yes")
}

/// What `add` was given after the name.
#[derive(Debug, PartialEq)]
pub enum Target {
    Address(String),
    /// `--env` names, then the command and its arguments after `--`.
    Command {
        env: Vec<String>,
        command: Vec<String>,
    },
}

/// `URL`, or `[--env NAME]... -- COMMAND [ARG]...`.
pub fn target(args: &[String]) -> Result<Target, String> {
    if let [address] = args
        && address != "--"
    {
        return Ok(Target::Address(address.clone()));
    }
    let mut env = Vec::new();
    let mut rest = args;
    loop {
        match rest {
            [flag, name, more @ ..] if flag == "--env" => {
                if !mcp_config::valid_env_name(name) {
                    return Err(format!("Use a variable name of letters, digits and _: {}.", quoted(name)));
                }
                if env.contains(name) {
                    return Err(format!("Give --env {name} once."));
                }
                env.push(name.clone());
                rest = more;
            }
            [dash, command @ ..] if dash == "--" && !command.is_empty() => break Ok(Target::Command { env, command: command.to_vec() }),
            _ => break Err("Give a URL, or -- and the server's command.".into()),
        }
    }
}

/// A local server's command, resolved, before it runs.
pub struct Command {
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<String>,
}

impl Command {
    /// `command` with its program resolved from `path` to an absolute path,
    /// within the limits.
    pub fn new(command: &[String], env: Vec<String>, path: Option<&std::ffi::OsStr>) -> Result<Self, String> {
        let [program, args @ ..] = command else { return Err("Name the server's command after --.".into()) };
        if args.len() > stdio::ARGS_MAX {
            return Err(format!("Give the command {} arguments at most.", stdio::ARGS_MAX));
        }
        if env.len() > mcp_config::ENV_MAX {
            return Err(format!("Give {} variables at most.", mcp_config::ENV_MAX));
        }
        let program = stdio::resolve(program, path)?;
        if mcp_config::command_len(&program, args) > stdio::COMMAND_MAX {
            return Err(format!("The command has more than {} bytes; collab shows each byte before it runs.", stdio::COMMAND_MAX));
        }
        Ok(Self { program, args: args.to_vec(), env })
    }

    /// The command as the person approves it: each part on a line of its
    /// own, quoted, every byte visible.
    fn show(&self, name: &str, output: &mut impl Write) -> io::Result<()> {
        writeln!(output, "Command for MCP server {name}:")?;
        writeln!(output, "  program {}", quoted(&self.program))?;
        for (i, arg) in self.args.iter().enumerate() {
            writeln!(output, "  arg {:<4}{}", i + 1, quoted(arg))?;
        }
        for k in &self.env {
            let replaces = if stdio::INHERITED.contains(&k.as_str()) { "; it replaces the inherited one" } else { "" };
            writeln!(output, "  env     {k} (value hidden{replaces})")?;
        }
        writeln!(
            output,
            "It runs on this machine with your permissions and no sandbox. Approval fixes this path, not the file's contents: the file or what it starts can change later."
        )
    }
}

/// `add` of a local server: the command is shown and approved before it
/// runs; `ask` gets each variable's value, hidden, after that.
pub fn add_command(
    dir: &Path,
    name: &str,
    command: &Command,
    mut ask: impl FnMut(&str) -> io::Result<Option<String>>,
    mut input: impl BufRead,
    mut output: impl Write,
    discover: impl FnOnce(&str, &stdio::Launch) -> io::Result<Discovery>,
) -> io::Result<bool> {
    if mcp_config::read(dir, name)?.is_some() {
        return Err(io::Error::other(format!("Remove MCP server {name} before adding it again.")));
    }
    let work = mcp_config::work_dir(dir, name);
    if mcp_config::work_dir_used(&work)? {
        return Err(io::Error::other(format!(
            "{} holds the files of an earlier server {name}. Delete it, or add the server under another name.",
            work.display()
        )));
    }
    command.show(name, &mut output)?;
    if !confirm("Start it to list its tools?", &mut input, &mut output)? {
        return Ok(false);
    }
    let mut env = Vec::new();
    for k in &command.env {
        let Some(value) = ask(k)? else { return Ok(false) };
        if !mcp_config::valid_env_value(&value) {
            return Err(io::Error::other(format!("Enter a value of {k} with no NUL, 16 KiB at most.")));
        }
        env.push((k.clone(), value));
    }
    mcp_config::private_dir(dir)?;
    let launch = stdio::Launch { program: &command.program, args: &command.args, env: &env, dir: &work, stderr: true };
    let found = discover(name, &launch)?;
    let Some(tools) = approve(name, &quoted(&command.program), found, &mut input, &mut output)? else {
        return Ok(false);
    };
    mcp_config::save_stdio(dir, name, &command.program, &command.args, &env, &tools)?;
    Ok(true)
}

/// Says how a member gets the tools of a server that `add` saved.
pub fn added(name: &str, mut output: impl Write) -> io::Result<()> {
    writeln!(output, "Added {name}. Members get its tools in a new conversation. To start one, type /clear @member in collab.")
}

pub fn list(dir: &Path, mut output: impl Write) -> io::Result<()> {
    for (name, server) in mcp_config::list(dir)? {
        match server.command() {
            Some((program, _)) => writeln!(output, "{name}\t{}", quoted(program))?,
            None => writeln!(output, "{name}\t{}", mcp_config::endpoint(&server.address).map_err(io::Error::other)?.escape_debug())?,
        }
        for tool in server.always_allowed_tools() {
            writeln!(output, "  Always Allow: {}", tool.escape_debug())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::{Refused, Tool};

    #[test]
    fn mcp_add_discovers_before_it_saves_and_requires_explicit_consent() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("mcp");
        let address = "https://example.invalid:8443/a";
        let mut out = Vec::new();
        let discover = |name: &str, addr: &str, token: Option<&str>| {
            assert_eq!((name, addr, token), ("one", address, None));
            assert!(!dir.exists());
            Ok(Discovery {
                tools: vec![Tool { name: "peek".to_owned(), description: "Look\n\x1b[31m".to_owned(), input_schema: serde_json::json!({}) }],
                refused: vec![Refused { name: "long".to_owned(), why: "the name is too long" }],
            })
        };
        assert!(!add(&dir, "one", address, None, &b"no\n"[..], &mut out, discover).unwrap());
        assert!(!dir.exists());
        assert!(add(&dir, "one", address, None, &b"yes\n"[..], &mut out, discover).unwrap());
        assert_eq!(mcp_config::list(&dir).unwrap().len(), 1);
        let mut said = Vec::new();
        added("one", &mut said).unwrap();
        assert_eq!(said, b"Added one. Members get its tools in a new conversation. To start one, type /clear @member in collab.\n");
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains(r"peek: Look\n\u{1b}[31m"));
        assert!(text.contains("Skipped long: the name is too long"));
        assert!(!text.contains('\x1b'));
        let mut out = Vec::new();
        list(&dir, &mut out).unwrap();
        assert_eq!(String::from_utf8(out).unwrap(), "one\texample.invalid\n");
    }

    fn strings(args: &[&str]) -> Vec<String> {
        args.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn add_takes_a_url_or_a_command_after_its_variables() {
        assert_eq!(target(&strings(&["https://example.invalid"])), Ok(Target::Address("https://example.invalid".into())));
        assert_eq!(
            target(&strings(&["--env", "FAKE_KEY", "--", "fake-server", "--env", "X"])),
            Ok(Target::Command { env: strings(&["FAKE_KEY"]), command: strings(&["fake-server", "--env", "X"]) })
        );
        for bad in [&["--"][..], &["--env", "1X", "--", "s"], &["--env", "A", "--env", "A", "--", "s"], &["a", "b"], &["--env", "A"]] {
            assert!(target(&strings(bad)).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_command_shows_every_hidden_character() {
        for (raw, shown) in [
            ("a\u{202e}b", r#""a\u{202e}b""#),
            ("a\u{200b}b", r#""a\u{200b}b""#),
            ("a\u{a0}b", r#""a\u{a0}b""#),
            ("a\nb", r#""a\nb""#),
            ("a\x1bb", r#""a\u{1b}b""#),
            ("a b\"", r#""a b\"""#),
        ] {
            assert_eq!(quoted(raw), shown);
        }
    }

    #[test]
    fn a_command_past_its_limits_is_refused_not_cut() {
        // a program each platform has, so only the limits refuse it
        let program = std::env::current_exe().unwrap().into_os_string().into_string().unwrap();
        let long = Command::new(&[program.clone(), "a".repeat(stdio::COMMAND_MAX)], Vec::new(), None).err().unwrap();
        assert!(long.contains("shows each byte"));
        let many: Vec<String> = std::iter::once(program).chain((0..=stdio::ARGS_MAX).map(|i| i.to_string())).collect();
        assert!(Command::new(&many, Vec::new(), None).is_err());
    }

    #[test]
    fn a_command_runs_only_after_the_person_approves_it() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("mcp");
        // absolute on each platform; the command never runs
        let program = std::env::temp_dir().join("fake server").into_os_string().into_string().unwrap();
        let shown = quoted(&program);
        let command = Command { program: program.clone(), args: strings(&["--path", "a\u{200b}"]), env: strings(&["FAKE_KEY", "PATH"]) };
        let mut out = Vec::new();
        let never = |_: &str, _: &stdio::Launch| -> io::Result<Discovery> { panic!("the command ran") };
        let asked = |_: &str| -> io::Result<Option<String>> { panic!("a value was asked") };
        assert!(!add_command(&dir, "local", &command, asked, &b"no\n"[..], &mut out, never).unwrap());
        assert!(!dir.exists());
        let text = String::from_utf8(out).unwrap();
        assert!(text.starts_with(&format!(
            "Command for MCP server local:\n  program {shown}\n  arg 1   \"--path\"\n  arg 2   \"a\\u{{200b}}\"\n  env     FAKE_KEY (value hidden)\n  env     PATH (value hidden; it replaces the inherited one)\nIt runs on this machine with your permissions and no sandbox."
        )));

        let mut out = Vec::new();
        let ask = |k: &str| Ok(Some(format!("fake-{k}")));
        let discover = |name: &str, launch: &stdio::Launch| {
            assert_eq!((name, launch.program, launch.stderr), ("local", program.as_str(), true));
            assert_eq!(launch.env, [("FAKE_KEY".to_owned(), "fake-FAKE_KEY".to_owned()), ("PATH".to_owned(), "fake-PATH".to_owned())]);
            Ok(Discovery { tools: vec![Tool { name: "peek".into(), description: "Look".into(), input_schema: serde_json::json!({}) }], refused: vec![] })
        };
        assert!(add_command(&dir, "local", &command, ask, &b"yes\nyes\n"[..], &mut out, discover).unwrap());
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains(&format!("Tools from {shown}:\n  peek: Look\nAdd local with these tools? Type yes: ")));
        let mut out = Vec::new();
        list(&dir, &mut out).unwrap();
        assert_eq!(String::from_utf8(out).unwrap(), format!("local\t{shown}\n"));

        // files an earlier server left: kept at remove, and no new add takes them
        let work = mcp_config::work_dir(&dir, "local");
        mcp_config::work_dir_ready(&work).unwrap();
        std::fs::write(work.join("data"), "kept").unwrap();
        assert!(mcp_config::remove(&dir, "local").unwrap());
        assert_eq!(std::fs::read_to_string(work.join("data")).unwrap(), "kept");
        let asked = |_: &str| -> io::Result<Option<String>> { panic!("a value was asked") };
        let error = add_command(&dir, "local", &command, asked, &b"yes\n"[..], Vec::new(), never).unwrap_err();
        assert!(error.to_string().contains("holds the files of an earlier server local"), "{error}");
    }

    #[test]
    fn mcp_mutations_require_the_persons_terminal() {
        assert!(require_person(true, false).is_ok());
        assert!(require_person(false, false).is_err());
        assert!(require_person(true, true).is_err());
    }

    #[test]
    fn list_shows_the_grant_until_the_person_revokes_it() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("mcp");
        let tool = Tool { name: "read".into(), description: "Read".into(), input_schema: serde_json::json!({"type":"object"}) };
        mcp_config::save(&dir, "test", "https://example.invalid/mcp", None, std::slice::from_ref(&tool)).unwrap();
        let id = mcp_config::read(&dir, "test").unwrap().unwrap().registration().to_owned();
        mcp_config::allow_always(&dir, "test", &id, &tool.name, &mcp_config::fingerprint(&tool)).unwrap();
        let mut out = Vec::new();
        list(&dir, &mut out).unwrap();
        assert_eq!(out, b"test\texample.invalid\n  Always Allow: read\n");
        assert!(mcp_config::revoke_always(&dir, "test", "read").unwrap());
        assert!(!mcp_config::revoke_always(&dir, "test", "read").unwrap());
        let mut out = Vec::new();
        list(&dir, &mut out).unwrap();
        assert_eq!(out, b"test\texample.invalid\n");
    }
}
