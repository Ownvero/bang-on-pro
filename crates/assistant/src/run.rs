//! One request, answered by an AI app.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};

use crate::opencode;
use crate::provider::{command, output};
use crate::server::{Server, TOOL_TIMEOUT};
use crate::{ADDR_VAR, Ai, Provider, SERVER, TOKEN_VAR, TOOLS_ARG};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// Something the assistant said. The last one before [`Event::Done`] is its answer.
    Said(String),
    Done,
    Failed(String),
    /// It tried to use something that is not one of the editor's tools, and was stopped.
    Strayed(String),
}

/// Parts of Codex that reach beyond the editor's tools. What this version does not have is skipped.
const CODEX_OFF: &[&str] = &[
    "apps",
    "plugins",
    "remote_plugin",
    "plugin_sharing",
    "browser_use",
    "browser_use_external",
    "browser_use_full_cdp_access",
    "in_app_browser",
    "computer_use",
    "image_generation",
    "multi_agent",
    "shell_tool",
    "unified_exec",
    "unified_exec_tty",
    "skill_search",
    "skill_mcp_dependency_install",
    "tool_suggest",
    "hooks",
    "goals",
    "view_image",
    "shell_snapshot",
    "workspace_dependencies",
    "in_app_local_automation",
    "sleep_tool",
];

pub struct Run {
    pub events: Receiver<Event>,
    child: Arc<Mutex<Child>>,
    /// Its private folder.
    place: std::path::PathBuf,
}

impl Drop for Run {
    fn drop(&mut self) {
        self.stop();
        // the thread that reads its output does this too, but not when the editor itself is closing
        let _ = std::fs::remove_dir_all(&self.place);
    }
}

/// A new folder only this user can open: it holds the token of the tools.
pub(crate) fn private_dir() -> std::io::Result<tempfile::TempDir> {
    let mut b = tempfile::Builder::new();
    #[cfg(unix)]
    b.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700));
    b.prefix("bang-on-ai-").tempdir()
}

impl Run {
    /// `instructions` say how to work, `request` is the conversation so far and what to do now.
    /// `careful` has it think longer.
    pub fn start(ai: &Ai, server: &Server, instructions: &str, request: &str, careful: bool, wake: impl Fn() + Send + 'static) -> Result<Run, String> {
        let provider = ai.provider;
        let exe = provider.find().ok_or_else(|| format!("{} is not installed", provider.app()))?;
        let this = std::env::current_exe().map_err(|e| e.to_string())?;
        let mut ai = ai.clone();
        if provider == Provider::OpenCode {
            ai.model = Some(opencode::ready(&exe, ai.model.as_deref())?);
        }
        Self::start_with(&ai, &exe, &this, server, instructions, request, careful, wake).map_err(|e| format!("{} did not start: {e}", provider.app()))
    }

    #[allow(clippy::too_many_arguments)]
    fn start_with(
        ai: &Ai,
        exe: &Path,
        this: &Path,
        server: &Server,
        instructions: &str,
        request: &str,
        careful: bool,
        wake: impl Fn() + Send + 'static,
    ) -> std::io::Result<Run> {
        let provider = ai.provider;
        // an empty folder only this user can read: the AI app finds no project files to load, and the
        // token is not on a command line others can list
        let dir = private_dir()?;
        let place = dir.path().to_path_buf();
        let work = dir.path().join("work");
        std::fs::create_dir(&work)?;
        let mut c = command(exe);
        c.current_dir(&work).env(ADDR_VAR, &server.addr).env(TOKEN_VAR, &server.token);
        let input = match provider {
            Provider::Claude => {
                claude(&mut c, dir.path(), this, server, instructions)?;
                if careful {
                    c.args(["--effort", "high"]);
                }
                if let Some(m) = &ai.model {
                    c.args(["--model", m]);
                }
                request.to_string()
            }
            Provider::ChatGpt => {
                codex(&mut c, &work, this, &codex_features(exe), careful, ai.model.as_deref());
                format!("<instructions>\n{instructions}\n</instructions>\n\n{request}")
            }
            Provider::Antigravity => {
                antigravity(&mut c, dir.path(), &work, this, server, ai.model.as_deref())?;
                let prompt = format!("<instructions>\n{instructions}\n</instructions>\n\n{request}");
                format!("{}\n", json!({"event": "user", "message": {"content": prompt}}))
            }
            Provider::OpenCode => {
                c = opencode::start(exe, dir.path(), &work, this, server, instructions, ai.model.as_deref().unwrap_or_default())?;
                request.to_string()
            }
        };
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt as _;
            // its own group, so that stopping it also stops what it started
            c.process_group(0);
        }
        let mut child = c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
        let (stdin, stdout, stderr) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let child = Arc::new(Mutex::new(child));
        let (tx, events) = channel();
        let running = child.clone();
        std::thread::Builder::new().name("assistant-run".into()).spawn(move || {
            if let Some(mut i) = stdin {
                std::thread::spawn(move || {
                    let _ = i.write_all(input.as_bytes());
                });
            }
            let errors = std::thread::spawn(move || {
                let mut s = Vec::new();
                if let Some(mut e) = stderr {
                    let _ = e.read_to_end(&mut s);
                }
                String::from_utf8_lossy(&s).into_owned()
            });
            let mut ended = false;
            // OpenCode has no last word: it is done when it ends by itself
            let (mut said, mut used) = (None, false);
            let mut agy_conversation: Option<String> = None;
            for line in stdout.map(BufReader::new).into_iter().flat_map(|r| r.lines()).map_while(Result::ok) {
                let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
                if provider == Provider::Antigravity && v["event"] == "init" {
                    let cid = v["conversation_id"].as_str().or_else(|| v["init"]["conversation_id"].as_str());
                    if let Some(cid) = cid.filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')) {
                        agy_conversation = Some(cid.to_string());
                    }
                }
                used |= v["type"] == "tool_use";
                for e in read(provider, &v, agy_conversation.as_deref()) {
                    if let Event::Said(t) = &e {
                        said = Some(t.clone());
                    }
                    let strayed = matches!(e, Event::Strayed(_));
                    ended |= !matches!(e, Event::Said(_));
                    let _ = tx.send(e);
                    if strayed {
                        stop(&running);
                    }
                }
                wake();
                if ended {
                    break;
                }
            }
            let status = wait(&running);
            if !ended && provider == Provider::OpenCode && status.is_some_and(|s| s.success()) {
                ended = true;
                let _ = tx.send(match said {
                    Some(t) if !used && opencode::wrote_a_call(&t) => {
                        Event::Failed("This model wrote its edits as text instead of making them, so nothing was changed. Choose another model.".into())
                    }
                    Some(_) => Event::Done,
                    None => Event::Failed("The model gave no answer. Its context may be too short; try a longer one or a larger model.".into()),
                });
            }
            if !ended {
                let why = errors.join().unwrap_or_default();
                log::warn!("assistant: {} ended early ({status:?}): {}", provider.app(), why.trim());
                let last = why.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("it ended without an answer");
                let _ = tx.send(Event::Failed(last.trim().chars().take(300).collect()));
            }
            drop(tx);
            drop(dir);
            wake();
        })?;
        Ok(Run { events, child, place })
    }

    /// Stops the AI app. Edits it already made stay.
    pub fn stop(&self) {
        stop(&self.child);
    }
}

fn wait(child: &Mutex<Child>) -> Option<std::process::ExitStatus> {
    // it has said its last word; give it a moment to leave by itself
    for n in 0..250 {
        match child.lock().unwrap_or_else(PoisonError::into_inner).try_wait() {
            Ok(Some(s)) => return Some(s),
            Err(_) => return None,
            Ok(None) if n == 200 => {}
            Ok(None) => {}
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    stop(child);
    child.lock().unwrap_or_else(PoisonError::into_inner).wait().ok()
}

fn stop(child: &Mutex<Child>) {
    let mut c = child.lock().unwrap_or_else(PoisonError::into_inner);
    // a finished child's id may belong to another program by now
    if !matches!(c.try_wait(), Ok(None)) {
        return;
    }
    kill_all(&mut c);
}

/// Ends a running child that leads its own process group, with all it started.
pub(crate) fn kill_all(c: &mut Child) {
    let id = c.id();
    let mut all = if cfg!(windows) {
        let mut k = Command::new("taskkill");
        k.args(["/T", "/F", "/PID", &id.to_string()]);
        k
    } else {
        let mut k = Command::new("/bin/kill");
        k.args(["-KILL", "--", &format!("-{id}")]);
        k
    };
    let _ = all.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    let _ = c.kill();
}

fn claude(c: &mut Command, dir: &Path, this: &Path, server: &Server, instructions: &str) -> std::io::Result<()> {
    let config = json!({"mcpServers": {SERVER: {
        "command": this, "args": [TOOLS_ARG], "env": {ADDR_VAR: server.addr, TOKEN_VAR: server.token}
    }}});
    let settings = json!({"disableAllHooks": true});
    let write = |name: &str, text: String| std::fs::write(dir.join(name), text).map(|()| dir.join(name));
    let (config, settings, system) =
        (write("tools.json", config.to_string())?, write("settings.json", settings.to_string())?, write("instructions.txt", instructions.to_string())?);
    c.args(["-p", "--restricted", "--permission-mode", "dontAsk", "--tools", "", "--allowedTools", &format!("mcp__{SERVER}__*")]);
    c.args(["--strict-mcp-config", "--disable-slash-commands", "--no-session-persistence", "--output-format", "stream-json", "--verbose"]);
    c.arg("--mcp-config").arg(config).arg("--settings").arg(settings).arg("--system-prompt-file").arg(system);
    c.env("MCP_TOOL_TIMEOUT", TOOL_TIMEOUT.as_millis().to_string());
    Ok(())
}

/// The names of the features this Codex has.
fn codex_features(exe: &Path) -> Vec<String> {
    let (_, text) = output(command(exe).args(["features", "list"]), Duration::from_secs(15)).unwrap_or_default();
    text.lines().filter_map(|l| l.split_whitespace().next()).map(str::to_string).collect()
}

fn codex(c: &mut Command, work: &Path, this: &Path, features: &[String], careful: bool, model: Option<&str>) {
    // JSON strings are TOML basic strings
    let quoted = |s: &str| Value::from(s).to_string();
    c.args(["exec", "--json", "--ephemeral", "--skip-git-repo-check", "--ignore-user-config", "--ignore-rules", "-s", "read-only"]);
    for f in CODEX_OFF.iter().filter(|f| features.iter().any(|x| x == *f)) {
        c.args(["--disable", f]);
    }
    for setting in ["approval_policy=\"never\"", "web_search=\"disabled\""] {
        c.args(["-c", setting]);
    }
    if careful {
        c.args(["-c", "model_reasoning_effort=\"high\""]);
    }
    if let Some(m) = model {
        c.args(["-m", m]);
    }
    c.arg("-c").arg(format!(
        "mcp_servers.{SERVER}={{command={},args=[{}],env_vars=[{},{}],default_tools_approval_mode=\"approve\",tool_timeout_sec={}}}",
        quoted(&this.to_string_lossy()),
        quoted(TOOLS_ARG),
        quoted(ADDR_VAR),
        quoted(TOKEN_VAR),
        TOOL_TIMEOUT.as_secs()
    ));
    c.arg("-C").arg(work).arg("-");
}

fn antigravity(c: &mut Command, dir: &Path, work: &Path, this: &Path, server: &Server, model: Option<&str>) -> std::io::Result<()> {
    let agents_dir = work.join(".agents");
    std::fs::create_dir_all(&agents_dir)?;
    // Mark every editor tool eager so `agy` calls `mcp_editor_<tool>` directly in one turn instead
    // of reading schema files from disk first.
    let mut eager_tools = serde_json::Map::new();
    for name in crate::chat::all_tools().into_iter().map(|t| t.name).chain(crate::design::TOOL_NAMES.iter().copied()) {
        eager_tools.insert(name.into(), json!({"eager": true}));
    }
    let mcp_config = json!({
        "mcpServers": {
            SERVER: {
                "command": this,
                "args": [TOOLS_ARG],
                "env": {ADDR_VAR: server.addr, TOKEN_VAR: server.token},
                "timeoutSeconds": TOOL_TIMEOUT.as_secs(),
                "tools": eager_tools,
            }
        }
    });
    std::fs::write(agents_dir.join("mcp_config.json"), mcp_config.to_string())?;

    let mut trusted = vec![work.to_string_lossy().into_owned()];
    if let Ok(canon) = std::fs::canonicalize(work) {
        let s = canon.to_string_lossy().into_owned();
        if !trusted.contains(&s) {
            trusted.push(s);
        }
    }
    let mut allow = vec![format!("mcp({SERVER}/*)")];
    if let Some(home) = std::env::home_dir() {
        let base = home.join(".gemini").join("antigravity-cli");
        for sub in [base.join("mcp").join(SERVER), base.join("brain")] {
            allow.push(format!("read_file({})", sub.to_string_lossy().replace('\\', "/")));
        }
    }
    let settings = json!({
        "agentMode": "",
        "toolPermission": "request-review",
        "trustedWorkspaces": trusted,
        "disableSlashCommands": true,
        "permissions": {
            "allow": allow,
            "deny": ["command(*)", "write_file(*)", "read_url(*)", "execute_url(*)", "download_url(*)"],
        }
    });
    let settings_path = dir.join("settings.json");
    std::fs::write(&settings_path, settings.to_string())?;

    c.args(["--input-format", "stream-json", "--output-format", "stream-json", "--disable-slash-commands"]);
    c.arg("--settings").arg(settings_path);
    if let Some(m) = model {
        c.args(["--model", m]);
    }
    Ok(())
}

/// What one line of the app's output means.
fn read(provider: Provider, v: &Value, agy_conversation: Option<&str>) -> Vec<Event> {
    match provider {
        Provider::Claude => read_claude(v),
        Provider::ChatGpt => read_codex(v),
        Provider::Antigravity => read_agy(v, agy_conversation),
        Provider::OpenCode => opencode::read(v),
    }
}

/// Why it failed, without advice that only fits a terminal.
fn plain(why: &str) -> String {
    let low = why.to_lowercase();
    let about_model = low.contains("model")
        && ["may not exist", "not supported", "does not exist", "not have access", "not available", "not recognized", "invalid model"]
            .iter()
            .any(|w| low.contains(w));
    if about_model {
        return "This model can't be used with your plan. Choose another one in the model menu below.".into();
    }
    why.chars().take(300).collect()
}

fn read_claude(v: &Value) -> Vec<Event> {
    let ours = format!("mcp__{SERVER}__");
    match v["type"].as_str().unwrap_or_default() {
        // the list of tools it has, before it does anything
        "system" if v["subtype"] == "init" => {
            let other = v["tools"].as_array().into_iter().flatten().filter_map(Value::as_str).find(|t| !t.starts_with(&ours));
            other.map(|t| Event::Strayed(t.into())).into_iter().collect()
        }
        "assistant" => v["message"]["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| match c["type"].as_str().unwrap_or_default() {
                "text" => c["text"].as_str().filter(|t| !t.trim().is_empty()).map(|t| Event::Said(t.trim().into())),
                "tool_use" | "server_tool_use" => c["name"].as_str().filter(|n| !n.starts_with(&ours)).map(|n| Event::Strayed(n.into())),
                _ => None,
            })
            .collect(),
        _ if v.get("is_error") == Some(&true.into()) => {
            vec![Event::Failed(plain(v["result"].as_str().unwrap_or("it stopped with an error")))]
        }
        "result" => vec![Event::Done],
        _ => vec![],
    }
}

fn read_codex(v: &Value) -> Vec<Event> {
    let item = &v["item"];
    let message = |m: &Value| m.as_str().unwrap_or("it stopped with an error").chars().take(300).collect::<String>();
    match v["type"].as_str().unwrap_or_default() {
        "item.started" | "item.updated" | "item.completed" => match item["type"].as_str().unwrap_or_default() {
            "agent_message" if v["type"] == "item.completed" => {
                item["text"].as_str().filter(|t| !t.trim().is_empty()).map(|t| Event::Said(t.trim().into())).into_iter().collect()
            }
            "mcp_tool_call" if item["server"] != SERVER => vec![Event::Strayed(format!("{} {}", message(&item["server"]), message(&item["tool"])))],
            // warnings about its own set-up come as items too; a real failure ends the turn
            "agent_message" | "mcp_tool_call" | "reasoning" | "todo_list" | "error" => vec![],
            other => vec![Event::Strayed(other.replace('_', " "))],
        },
        "turn.completed" => vec![Event::Done],
        "turn.failed" => vec![Event::Failed(plain(&message(&v["error"]["message"])))],
        _ => vec![],
    }
}

/// Whether `path` points only at `agy`'s own cached schema for our server or offloaded tool output
/// from the current Antigravity run (never another conversation's files).
fn agy_internal_path(path: &str, conversation_id: Option<&str>) -> bool {
    let norm = path.replace('\\', "/");
    if norm.split('/').any(|seg| seg == "..") {
        return false;
    }
    let mcp = format!("/.gemini/antigravity-cli/mcp/{SERVER}/");
    if norm.contains(&mcp) {
        return true;
    }
    if let Some(cid) = conversation_id {
        let own = format!("/.gemini/antigravity-cli/brain/{cid}/.system_generated/");
        return norm.contains(&own);
    }
    false
}

fn read_agy(v: &Value, conversation_id: Option<&str>) -> Vec<Event> {
    let ours = format!("mcp_{SERVER}_");
    match v["event"].as_str().unwrap_or_default() {
        "step_update" => {
            let s = &v["step_update"];
            if s["step_type"] != "tool" {
                return vec![];
            }
            let info = &s["tool_info"];
            let name = s["tool_name"].as_str().or_else(|| info["name"].as_str()).unwrap_or_default();
            if name.is_empty() || name.starts_with(&ours) || matches!(name, "update_focus" | "update_steps" | "finish") {
                return vec![];
            }
            let params = &info["parameters"];
            if name == "call_mcp_tool" {
                if params.is_object() {
                    if params["ServerName"] == SERVER {
                        return vec![];
                    }
                    let server = params["ServerName"].as_str().unwrap_or("other");
                    let tool = params["ToolName"].as_str().unwrap_or("tool");
                    return vec![Event::Strayed(format!("{server} {tool}"))];
                }
                return vec![];
            }
            if matches!(name, "read_file" | "view_file") {
                if let Some(p) = params["Path"].as_str().or_else(|| params["AbsolutePath"].as_str()) {
                    return if agy_internal_path(p, conversation_id) { vec![] } else { vec![Event::Strayed(name.into())] };
                }
                return if s["state"] == "DONE" { vec![Event::Strayed(name.into())] } else { vec![] };
            }
            vec![Event::Strayed(name.into())]
        }
        "result" => {
            let r = &v["result"];
            if r["status"] == "SUCCESS" {
                let mut events = Vec::new();
                if let Some(text) = r["response"].as_str().map(str::trim).filter(|t| !t.is_empty()) {
                    events.push(Event::Said(text.into()));
                }
                events.push(Event::Done);
                events
            } else {
                let why = r["error"].as_str().filter(|e| !e.trim().is_empty()).unwrap_or("it stopped with an error");
                vec![Event::Failed(plain(why))]
            }
        }
        _ => vec![],
    }
}

#[cfg(test)]
mod tests;
