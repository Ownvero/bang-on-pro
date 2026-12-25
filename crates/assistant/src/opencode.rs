//! OpenCode: an AI app that is not tied to one company. It runs hosted models the user signed in to,
//! and models on the user's own computer (Ollama, LM Studio, llama.cpp).
//!
//! It is given a home folder of its own for each request. OpenCode merges every configuration it
//! finds, so with the real home it would start the user's other MCP servers and put their global
//! instructions before ours. Of the user's set-up only the model providers are taken over; sign-ins
//! stay where OpenCode keeps them and are found through `XDG_DATA_HOME`.

use std::io::Read as _;
use std::net::{SocketAddr, TcpStream, ToSocketAddrs as _};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use serde_json::{Map, Value, json};

use crate::provider::{Model, Status, command, output, version as numbers};
use crate::run::{Event, private_dir};
use crate::server::{Server, TOOL_TIMEOUT};
use crate::{ADDR_VAR, SERVER, TOKEN_VAR, TOOLS_ARG};

/// The versions known to keep to the settings below, from the first up to but without the second.
/// OpenCode 2 writes its permissions in another way, and could take ours for none at all.
const FROM: [u32; 3] = [1, 19, 0];
const BEFORE: [u32; 3] = [2, 0, 0];
/// The agent the request runs as.
const AGENT: &str = "bang-on-editor";
/// Our instructions, the tools and a short conversation need about this many tokens.
const ROOM: u64 = 24_000;
const WAIT: Duration = Duration::from_secs(20);
/// Most bytes read from a model server's list.
const MOST: u64 = 4 << 20;

/// Programs that serve models on this computer: id, name, and the address each uses by default.
const SERVERS: &[(&str, &str, &str)] = &[
    ("bangon-ollama", "Ollama", "http://127.0.0.1:11434"),
    ("bangon-lmstudio", "LM Studio", "http://127.0.0.1:1234"),
    ("bangon-llamacpp", "llama.cpp", "http://127.0.0.1:8080"),
];

/// The providers of the last look, as OpenCode's `provider` setting.
static PROVIDERS: Mutex<Option<Map<String, Value>>> = Mutex::new(None);

/// `command` in a home folder of its own, `dir`, with `config` as its whole configuration.
fn isolated(exe: &Path, dir: &Path, config: &Value) -> std::io::Result<Command> {
    let home = dir.join("home");
    std::fs::create_dir_all(&home)?;
    let file = dir.join("opencode.json");
    std::fs::write(&file, config.to_string())?;
    let mut c = command(exe);
    let real = |var: &str, sub: &str| std::env::var_os(var).map(PathBuf::from).or_else(|| std::env::home_dir().map(|h| h.join(sub)));
    for (var, sub) in [("XDG_DATA_HOME", ".local/share"), ("XDG_CACHE_HOME", ".cache")] {
        if let Some(d) = real(var, sub) {
            c.env(var, d);
        }
    }
    c.env("HOME", &home).env("USERPROFILE", &home).env("XDG_CONFIG_HOME", home.join("config")).env("XDG_STATE_HOME", home.join("state"));
    c.env("OPENCODE_CONFIG", file);
    // the conversation belongs to the project, not to OpenCode's history
    c.env("OPENCODE_DB", ":memory:");
    for off in ["PROJECT_CONFIG", "CLAUDE_CODE", "EXTERNAL_SKILLS", "AUTOUPDATE", "LSP_DOWNLOAD", "MODELS_FETCH"] {
        c.env(format!("OPENCODE_DISABLE_{off}"), "1");
    }
    Ok(c)
}

fn is_local(url: &str) -> bool {
    host_port(url).is_some_and(|(h, _)| matches!(h.as_str(), "localhost" | "::1" | "0.0.0.0") || h.parse::<std::net::Ipv4Addr>().is_ok_and(|a| a.is_loopback()))
}

/// Host and port of an http(s) address.
fn host_port(url: &str) -> Option<(String, u16)> {
    let (scheme, rest) = url.split_once("://")?;
    let place = rest.split(['/', '?', '#']).next()?;
    // what stands before an @ is a user name
    let place = place.rsplit('@').next()?;
    let usual = if scheme.eq_ignore_ascii_case("https") { 443 } else { 80 };
    if let Some(v6) = place.strip_prefix('[') {
        let (h, port) = v6.split_once(']')?;
        return Some((h.to_ascii_lowercase(), port.strip_prefix(':').map_or(Some(usual), |p| p.parse().ok())?));
    }
    match place.split_once(':') {
        Some((h, p)) => Some((h.to_ascii_lowercase(), p.parse().ok()?)),
        None if place.is_empty() => None,
        None => Some((place.to_ascii_lowercase(), usual)),
    }
}

fn answers(url: &str) -> bool {
    let Some((host, port)) = host_port(url) else { return false };
    let Ok(all) = (host.as_str(), port).to_socket_addrs() else { return false };
    all.collect::<Vec<SocketAddr>>().iter().any(|a| TcpStream::connect_timeout(a, Duration::from_millis(700)).is_ok())
}

/// Asks a model server on this computer. Never through a proxy, and never another computer.
fn ask(url: &str, body: Option<&Value>) -> Option<Value> {
    if !is_local(url) {
        return None;
    }
    let agent: ureq::Agent = ureq::Agent::config_builder().proxy(None).max_redirects(0).timeout_global(Some(Duration::from_secs(4))).build().into();
    let r = match body {
        None => agent.get(url).call(),
        Some(b) => agent.post(url).header("Content-Type", "application/json").send(b.to_string().as_bytes()),
    };
    let mut text = Vec::new();
    r.ok()?.into_body().into_reader().take(MOST).read_to_end(&mut text).ok()?;
    serde_json::from_slice(&text).ok()
}

/// A model found on this computer. `None` where its server does not say.
#[derive(Debug, Default, PartialEq)]
struct Found {
    id: String,
    tools: Option<bool>,
    sees: Option<bool>,
    /// Tokens it has room for as it is loaded now.
    room: Option<u64>,
}

fn says(list: &Value, what: &[&str]) -> Option<bool> {
    list.as_array().map(|l| l.iter().filter_map(Value::as_str).any(|x| what.contains(&x)))
}

/// Ollama: its list, what it says about one model, and which are loaded.
fn ollama(name: &str, about: &Value, loaded: &Value) -> Found {
    let now = loaded["models"].as_array().into_iter().flatten().find(|m| m["name"] == name || m["model"] == name);
    let can = &about["capabilities"];
    Found { id: name.into(), tools: says(can, &["tools"]), sees: says(can, &["vision"]), room: now.and_then(|m| m["context_length"].as_u64()) }
}

fn lm_studio(m: &Value) -> Option<Found> {
    if m["type"] == "embeddings" {
        return None;
    }
    Some(Found {
        id: m["id"].as_str().filter(|i| !i.is_empty())?.into(),
        tools: says(&m["capabilities"], &["tool_use"]),
        sees: m["type"].as_str().map(|t| t == "vlm"),
        room: m["loaded_context_length"].as_u64(),
    })
}

/// The models a server on this computer has; none when it is not running.
fn on(id: &str, url: &str) -> Vec<Found> {
    if !answers(url) {
        return Vec::new();
    }
    let list = |v: &Value, key: &str| v[key].as_array().cloned().unwrap_or_default();
    match id {
        "bangon-ollama" => {
            let loaded = ask(&format!("{url}/api/ps"), None).unwrap_or_default();
            let all = ask(&format!("{url}/api/tags"), None).unwrap_or_default();
            let names = list(&all, "models").into_iter().filter_map(|m| Some(m["name"].as_str()?.to_string()));
            names.take(60).map(|n| ollama(&n, &ask(&format!("{url}/api/show"), Some(&json!({"model": n}))).unwrap_or_default(), &loaded)).collect()
        }
        "bangon-lmstudio" => list(&ask(&format!("{url}/api/v0/models"), None).unwrap_or_default(), "data").iter().filter_map(lm_studio).collect(),
        _ => {
            let props = ask(&format!("{url}/props"), None).unwrap_or_default();
            // other programs use this port too
            if !props["default_generation_settings"].is_object() {
                return Vec::new();
            }
            let models = list(&ask(&format!("{url}/v1/models"), None).unwrap_or_default(), "data");
            let one = |m: &Value| {
                Some(Found {
                    id: m["id"].as_str()?.into(),
                    tools: None,
                    sees: props["modalities"]["vision"].as_bool(),
                    room: props["default_generation_settings"]["n_ctx"].as_u64(),
                })
            };
            models.iter().filter_map(one).collect()
        }
    }
}

/// OpenCode's description of a model server on this computer.
fn as_provider(name: &str, url: &str, found: &[Found]) -> Value {
    let models: Map<String, Value> = found
        .iter()
        .filter(|f| f.tools != Some(false))
        .map(|f| {
            let input = if f.sees == Some(true) { json!(["text", "image"]) } else { json!(["text"]) };
            let mut m = json!({"name": f.id, "tool_call": true, "attachment": f.sees == Some(true), "modalities": {"input": input, "output": ["text"]}});
            // what it could have says nothing: Ollama loads models with a short context unless told otherwise
            if let Some(room) = f.room {
                m["limit"] = json!({"context": room, "output": (room / 4).min(8192)});
            }
            (f.id.clone(), m)
        })
        .collect();
    json!({"name": name, "npm": "@ai-sdk/openai-compatible", "options": {"baseURL": format!("{url}/v1"), "apiKey": "local"}, "models": models})
}

/// The providers of the user's own OpenCode set-up. OpenCode masks keys written into its
/// configuration when it prints it; those are left out, so such a provider needs `opencode auth login`.
fn of_user(printed: &str) -> Map<String, Value> {
    let v: Value = printed.find('{').and_then(|n| serde_json::from_str(&printed[n..]).ok()).unwrap_or_default();
    let mut all = v["provider"].as_object().cloned().unwrap_or_default();
    for p in all.values_mut() {
        let local = p["options"]["baseURL"].as_str().is_some_and(is_local);
        if let Some(o) = p.get_mut("options").and_then(Value::as_object_mut)
            && let Some(key) = o.remove("apiKey")
        {
            match key.as_str() {
                _ if local => drop(o.insert("apiKey".into(), "local".into())),
                Some(k) if !k.is_empty() && !k.chars().all(|c| c == '*') => drop(o.insert("apiKey".into(), key)),
                _ => {}
            }
        }
    }
    all
}

/// `opencode models --verbose`: a line `provider/model`, then a JSON object about it, and so on.
fn listed(text: &str, local: &dyn Fn(&str) -> Option<String>) -> Vec<Model> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(n) = rest.find('{') {
        let id = rest[..n].trim().lines().last().unwrap_or_default().trim().to_string();
        let mut read = serde_json::Deserializer::from_str(&rest[n..]).into_iter::<Value>();
        let Some(Ok(m)) = read.next() else { break };
        rest = &rest[n + read.byte_offset()..];
        let can = &m["capabilities"];
        let Some((provider, name)) = id.split_once('/').filter(|_| can["toolcall"] == true) else { continue };
        // Ollama answers for these on this computer, but its own servers run them
        let elsewhere = name.ends_with("-cloud") || name.ends_with(":cloud");
        let on = local(provider).filter(|_| !elsewhere);
        let mut notes = Vec::new();
        if can["input"]["image"] != true {
            notes.push("It can't see pictures, so it edits by words and times only.".to_string());
        }
        if on.is_some()
            && let Some(room) = m["limit"]["context"].as_u64().filter(|r| (1..ROOM).contains(r))
        {
            notes.push(format!("It has room for only {room} tokens and needs about {ROOM}: it may forget what you asked. Raise its context length."));
        }
        if on.is_some() && m["limit"]["context"].as_u64().unwrap_or(0) == 0 {
            notes.push(format!("It needs room for about {ROOM} tokens: check its context length."));
        }
        let place = match &on {
            Some(server) => format!("On this computer, through {server}. Nothing leaves it."),
            None if elsewhere => "Ollama runs this model on its own servers, not on this computer.".into(),
            None if provider == "opencode" => "Runs on OpenCode's servers. Read its privacy terms before you use private footage.".into(),
            None => format!("Runs on the servers of {provider}."),
        };
        let shown = m["name"].as_str().filter(|n| !n.is_empty()).unwrap_or(name);
        let about = std::iter::once(place).chain(notes).collect::<Vec<_>>().join(" ");
        out.push(Model { id: id.clone(), name: shown.into(), about, local: on.is_some() });
    }
    // what stays on this computer comes first
    out.sort_by_key(|m| !m.local);
    out
}

fn keep(p: Map<String, Value>) -> Map<String, Value> {
    *PROVIDERS.lock().unwrap_or_else(PoisonError::into_inner) = Some(p.clone());
    p
}

/// Looks for providers again: the user's, and the model servers running on this computer.
fn look(exe: &Path) -> Map<String, Value> {
    let printed = tempfile::tempdir()
        .ok()
        .and_then(|d| output(command(exe).env("OPENCODE_DISABLE_MODELS_FETCH", "1").args(["debug", "config", "--pure"]).current_dir(d.path()), WAIT));
    let mut all = of_user(&printed.unwrap_or_default().1);
    let known: Vec<(String, u16)> = all.values().filter_map(|p| host_port(p["options"]["baseURL"].as_str()?)).collect();
    let found: Vec<_> = std::thread::scope(|scope| {
        let new = SERVERS.iter().filter(|s| host_port(s.2).is_some_and(|(_, port)| !known.iter().any(|k| k.1 == port && is_local(&format!("http://{}", k.0)))));
        let asked: Vec<_> = new.map(|s| (s, scope.spawn(|| on(s.0, s.2)))).collect();
        asked.into_iter().map(|(s, t)| (s, t.join().unwrap_or_default())).collect()
    });
    for ((id, name, url), models) in found {
        if !models.is_empty() {
            all.insert((*id).into(), as_provider(name, url, &models));
        }
    }
    keep(all)
}

fn providers(exe: &Path) -> Map<String, Value> {
    let known = PROVIDERS.lock().unwrap_or_else(PoisonError::into_inner).clone();
    known.unwrap_or_else(|| look(exe))
}

/// The server on this computer that `provider` stands for: its name and address.
fn local(all: &Map<String, Value>, provider: &str) -> Option<(String, String)> {
    let p = all.get(provider)?;
    let url = p["options"]["baseURL"].as_str().filter(|u| is_local(u))?;
    Some((p["name"].as_str().unwrap_or(provider).into(), url.into()))
}

/// The models that can use tools, those on this computer first.
pub(crate) fn models(exe: &Path) -> Vec<Model> {
    let all = look(exe);
    let Ok(dir) = private_dir() else { return Vec::new() };
    let config = json!({"provider": all, "autoupdate": false, "share": "disabled"});
    let Ok(mut c) = isolated(exe, dir.path(), &config) else { return Vec::new() };
    let (_, text) = output(c.args(["models", "--verbose", "--pure"]).current_dir(dir.path()), WAIT).unwrap_or_default();
    listed(&text, &|p| local(&all, p).map(|l| l.0))
}

/// Everything OpenCode may do: use the editor's tools with the one model the user chose.
fn configuration(all: &Map<String, Value>, model: &str, this: &Path, server: &Server, instructions: &str) -> Value {
    let provider = model.split('/').next().unwrap_or_default();
    // the last rule that fits decides
    let only_ours = json!({"*": "deny", format!("{SERVER}_*"): "allow"});
    let timeout = TOOL_TIMEOUT.as_millis() as u64;
    let mut c = json!({
        "share": "disabled", "autoupdate": false, "snapshot": false, "formatter": false, "lsp": false,
        "model": model, "small_model": model, "enabled_providers": [provider], "default_agent": AGENT,
        "permission": only_ours,
        "agent": {AGENT: {"mode": "primary", "prompt": instructions, "permission": only_ours}},
        "mcp": {SERVER: {
            "type": "local", "command": [this, TOOLS_ARG], "enabled": true, "timeout": timeout,
            "environment": {ADDR_VAR: server.addr, TOKEN_VAR: server.token}
        }},
        "experimental": {"mcp_timeout": timeout},
        "tool_output": {"max_lines": 5000, "max_bytes": 200_000},
    });
    if let Some(p) = all.get(provider) {
        c["provider"] = json!({provider: p});
    }
    c
}

fn fits(v: Option<[u32; 3]>) -> Status {
    match v {
        Some(v) if v >= BEFORE => Status::New,
        Some(v) if v >= FROM => Status::Ready,
        _ => Status::Old,
    }
}

pub(crate) fn version(exe: &Path) -> Status {
    fits(output(command(exe).arg("--version"), WAIT).filter(|o| o.0).and_then(|o| numbers(&o.1)))
}

/// Why a request can't be sent to `model` now, in words for the user.
pub(crate) fn ready(exe: &Path, model: Option<&str>) -> Result<String, String> {
    let model = model
        .filter(|m| m.contains('/'))
        .ok_or("Choose a model for OpenCode in the model menu below. Without one, OpenCode could send your footage to a hosted model you did not pick.")?;
    // asked each time: it updates itself, and a version that reads its permissions differently must not run
    if version(exe) != Status::Ready {
        return Err(
            "This version of OpenCode is not one Bang On Pro can keep to the editor's tools. It works with OpenCode 1.19 and later 1.x versions.".into()
        );
    }
    if let Some((name, url)) = local(&providers(exe), model.split('/').next().unwrap_or_default())
        && !answers(&url)
    {
        // OpenCode itself would go on trying for ever without a word
        return Err(format!("{name} is not answering at {url}. Start it, then try again. Nothing was sent anywhere else."));
    }
    Ok(model.into())
}

pub(crate) fn start(exe: &Path, dir: &Path, work: &Path, this: &Path, server: &Server, instructions: &str, model: &str) -> std::io::Result<Command> {
    let mut c = isolated(exe, dir, &configuration(&providers(exe), model, this, server, instructions))?;
    // with a title of ours it does not ask the model for one
    c.args(["run", "--pure", "--format", "json", "--title", "Bang On Pro", "--agent", AGENT, "--model", model]);
    c.current_dir(work);
    Ok(c)
}

/// What one line of its output means. It is done when the program ends by itself.
pub(crate) fn read(v: &Value) -> Vec<Event> {
    let part = &v["part"];
    match v["type"].as_str().unwrap_or_default() {
        "text" => part["text"].as_str().map(str::trim).filter(|t| !t.is_empty()).map(|t| Event::Said(t.into())).into_iter().collect(),
        "tool_use" => {
            let name = part["tool"].as_str().unwrap_or("a tool");
            // a tool it does not have is refused by OpenCode, and the model is told so. Small models
            // make names up; only one that really ran would be outside the editor
            let ran = part["state"]["status"] == "completed";
            if ran && !name.starts_with(&format!("{SERVER}_")) && name != "invalid" { vec![Event::Strayed(name.into())] } else { vec![] }
        }
        "step_finish" if part["reason"] == "length" => {
            vec![Event::Failed("The model ran out of room before it finished. Give it a longer context, or choose a larger model.".into())]
        }
        "error" => {
            let e = &v["error"];
            let why = e["data"]["message"].as_str().or_else(|| e["message"].as_str()).or_else(|| e["name"].as_str()).unwrap_or("it stopped with an error");
            vec![Event::Failed(plain(why))]
        }
        _ => vec![],
    }
}

fn plain(why: &str) -> String {
    let low = why.to_lowercase();
    let any = |w: &[&str]| w.iter().any(|x| low.contains(x));
    if any(&["unauthorized", "api key", "apikey", "401", "authentication"]) {
        return "This model's provider wants you to sign in: type `opencode auth login` in a terminal. Keys in environment variables are not passed on.".into();
    }
    if any(&["context length", "context window", "context size", "too many tokens"]) {
        return "The request does not fit in this model's context. Give it a longer context, or choose a larger model.".into();
    }
    if any(&["does not support tools", "tool use is not supported"]) {
        return "This model can't use tools, so it can't edit. Choose another one in the model menu below.".into();
    }
    if low.contains("check server logs") {
        return "OpenCode could not start with this model. Choose another one in the model menu below, or press Change and Check again.".into();
    }
    why.chars().take(300).collect()
}

/// Small models sometimes write a tool call as text. Nothing was edited then, whatever they say.
pub(crate) fn wrote_a_call(said: &str) -> bool {
    let t = said.trim_start_matches("```json").trim();
    ["<tool_call>", "<function=", "[TOOL_CALLS]", "<|tool_call"].iter().any(|m| t.contains(m))
        || (t.starts_with('{') && t.contains("\"name\"") && (t.contains("\"arguments\"") || t.contains("\"parameters\"")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_loopback_is_this_computer() {
        for (url, yes) in [
            ("http://localhost:11434/v1", true),
            ("http://127.0.0.1:1234", true),
            ("http://[::1]:8080/v1", true),
            ("https://api.example.com/v1", false),
            ("http://localhost.example.com/v1", false),
            ("http://localhost@example.com/v1", false),
            ("http://127.0.0.1.example.com", false),
            ("http://192.168.1.5:11434", false),
            ("nonsense", false),
        ] {
            assert_eq!(is_local(url), yes, "{url}");
        }
        assert!(ask("http://192.168.1.5:11434/api/tags", None).is_none());
    }

    #[test]
    fn model_servers_say_what_their_models_can_do() {
        let about = json!({"capabilities": ["completion", "tools"], "model_info": {"qwen3.context_length": 40960}});
        let loaded = json!({"models": [{"name": "qwen3:4b", "context_length": 4096}]});
        let f = ollama("qwen3:4b", &about, &loaded);
        assert_eq!((f.tools, f.sees, f.room), (Some(true), Some(false), Some(4096)));
        let f = lm_studio(&json!({"id": "gemma", "type": "vlm", "capabilities": ["tool_use"], "max_context_length": 8192})).unwrap();
        assert_eq!((f.tools, f.sees, f.room), (Some(true), Some(true), None));
        assert!(lm_studio(&json!({"id": "e", "type": "embeddings"})).is_none());
        let p = as_provider("Ollama", "http://127.0.0.1:11434", &[f, Found { id: "no-tools".into(), tools: Some(false), ..Default::default() }]);
        assert!(p["models"]["gemma"].is_object() && p["models"].get("no-tools").is_none(), "{p}");
    }

    #[test]
    fn of_the_users_set_up_only_providers_are_taken_and_no_masked_key() {
        let all = of_user(
            r#"note
            {"mcp": {"mail": {}}, "permission": "allow", "provider": {
              "home": {"options": {"baseURL": "http://localhost:9/v1", "apiKey": "***"}},
              "far": {"options": {"baseURL": "https://api.example.com", "apiKey": "***"}}}}"#,
        );
        assert_eq!(all.keys().collect::<Vec<_>>(), ["far", "home"]);
        assert_eq!(all["home"]["options"]["apiKey"], "local");
        assert!(all["far"]["options"].get("apiKey").is_none());
        assert!(of_user("error").is_empty());
    }

    #[test]
    fn local_models_come_first_and_say_what_is_missing() {
        let m = |tools: bool, image: bool, room: u64| json!({"name": "M", "capabilities": {"toolcall": tools, "input": {"image": image}}, "limit": {"context": room}});
        let cloud = listed(&format!("bangon-ollama/big:1b-cloud\n{:#}", m(true, true, 0)), &|_| Some("Ollama".into()));
        assert!(!cloud[0].local && cloud[0].about.contains("not on this computer"));
        let text = format!("opencode/free\n{:#}\nbangon-ollama/a:b/c\n{:#}\nx/blunt\n{:#}\n", m(true, true, 1000), m(true, false, 4096), m(false, true, 0));
        let found = listed(&text, &|p| (p == "bangon-ollama").then(|| "Ollama".into()));
        assert_eq!(found.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["bangon-ollama/a:b/c", "opencode/free"]);
        assert!(found[0].local && found[0].about.contains("4096") && found[0].about.contains("can't see"), "{}", found[0].about);
        assert!(!found[1].local && found[1].about.contains("servers"), "{}", found[1].about);
        assert!(listed("Error: no", &|_| None).is_empty());
    }

    #[test]
    fn output() {
        let tool = |name: &str, status: &str| read(&json!({"type": "tool_use", "part": {"tool": name, "state": {"status": status}}}));
        assert_eq!(tool("editor_cut", "completed"), []);
        assert_eq!(tool("bash", "error"), [], "refused by OpenCode");
        assert_eq!(tool("bash", "completed"), [Event::Strayed("bash".into())]);
        assert_eq!(read(&json!({"type": "text", "part": {"text": " Hi "}})), [Event::Said("Hi".into())]);
        assert!(
            matches!(&read(&json!({"type": "error", "error": {"name": "X", "data": {"message": "Unauthorized"}}}))[..], [Event::Failed(w)] if w.contains("auth login"))
        );
        assert!(wrote_a_call(r#"{"name": "cut", "arguments": {}}"#) && !wrote_a_call("I cut the name out."));
    }

    #[test]
    fn only_versions_that_keep_to_the_tools_are_used() {
        let of = |t: &str| fits(numbers(t));
        assert_eq!((of("1.19.6"), of("1.18.9"), of("2.0.0"), of("?")), (Status::Ready, Status::Old, Status::New, Status::Old));
    }

    #[test]
    fn a_hosted_model_is_never_chosen_for_the_user() {
        assert!(ready(Path::new("/nowhere"), None).unwrap_err().contains("Choose a model"));
    }
}
