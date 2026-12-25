//! The AI apps: where they are, whether the user is signed in.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::opencode;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    Claude,
    ChatGpt,
    Antigravity,
    OpenCode,
}

/// Who does the work: an AI app, and the model it is told to use (`None`: the app's own choice).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ai {
    pub provider: Provider,
    pub model: Option<String>,
}

impl From<Provider> for Ai {
    fn from(provider: Provider) -> Self {
        Ai { provider, model: None }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Model {
    /// What the app calls it.
    pub id: String,
    pub name: String,
    pub about: String,
    /// It runs on this computer, so nothing the assistant looks at leaves it.
    pub local: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// The app is not on this computer.
    Missing,
    /// Too old to be kept to the editor's tools.
    Old,
    /// Newer than this editor knows how to keep to its tools.
    New,
    SignedOut,
    Ready,
}

impl Provider {
    pub const ALL: [Provider; 4] = [Provider::Claude, Provider::ChatGpt, Provider::Antigravity, Provider::OpenCode];

    pub fn id(self) -> &'static str {
        match self {
            Provider::Claude => "claude",
            Provider::ChatGpt => "chatgpt",
            Provider::Antigravity => "antigravity",
            Provider::OpenCode => "opencode",
        }
    }
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.id() == id)
    }
    pub fn label(self) -> &'static str {
        match self {
            Provider::Claude => "Claude",
            Provider::ChatGpt => "ChatGPT",
            Provider::Antigravity => "Antigravity",
            Provider::OpenCode => "OpenCode",
        }
    }
    /// The vendor's app this uses, and who gets what the assistant looks at.
    pub fn app(self) -> &'static str {
        match self {
            Provider::Claude => "Claude Code",
            Provider::ChatGpt => "Codex",
            Provider::Antigravity => "Antigravity CLI",
            Provider::OpenCode => "OpenCode",
        }
    }
    pub fn company(self) -> &'static str {
        match self {
            Provider::Claude => "Anthropic",
            Provider::ChatGpt => "OpenAI",
            Provider::Antigravity => "Google",
            Provider::OpenCode => "the OpenCode project",
        }
    }
    pub fn install_url(self) -> &'static str {
        match self {
            Provider::Claude => "https://code.claude.com/docs/en/setup",
            Provider::ChatGpt => "https://developers.openai.com/codex/cli",
            Provider::Antigravity => "https://antigravity.google/docs/install?tab=cli",
            Provider::OpenCode => "https://opencode.ai/docs/",
        }
    }
    /// What the user can type in a terminal to sign in.
    pub fn sign_in_command(self) -> &'static str {
        match self {
            Provider::Claude => "claude auth login",
            Provider::ChatGpt => "codex login",
            Provider::Antigravity => "agy login",
            Provider::OpenCode => "opencode auth login",
        }
    }
    fn program(self) -> &'static str {
        match self {
            Provider::Claude => "claude",
            Provider::ChatGpt => "codex",
            Provider::Antigravity => "agy",
            Provider::OpenCode => "opencode",
        }
    }

    pub fn find(self) -> Option<PathBuf> {
        find(self.program(), &search_dirs())
    }

    /// Asks the app itself. Takes up to a few seconds: call it off the main thread.
    pub fn status(self) -> Status {
        let Some(exe) = self.find() else { return Status::Missing };
        // the first version with `--restricted`
        if self == Provider::Claude && output(command(&exe).arg("--version"), Duration::from_secs(20)).is_none_or(|(_, v)| version(&v) < Some([2, 1, 314])) {
            return Status::Old;
        }
        // which model it may use, and whether that needs a sign-in, is chosen in the model menu
        if self == Provider::OpenCode {
            return opencode::version(&exe);
        }
        let args: &[&str] = match self {
            Provider::Claude => &["auth", "status"],
            Provider::ChatGpt => &["login", "status"],
            Provider::Antigravity => &["login", "--status"],
            Provider::OpenCode => &["--version"],
        };
        match output(command(&exe).args(args), Duration::from_secs(20)) {
            Some((true, text)) if self == Provider::Claude => {
                let signed_in = serde_json::from_str::<serde_json::Value>(&text).is_ok_and(|v| v["loggedIn"] == true);
                if signed_in { Status::Ready } else { Status::SignedOut }
            }
            Some((true, _)) => Status::Ready,
            _ => Status::SignedOut,
        }
    }

    /// The models worth offering, the strongest first. Asks the app: call it off the main thread.
    pub fn models(self) -> Vec<Model> {
        match self {
            // names that always stand for the newest of their kind; the app has no list to ask for
            Provider::Claude => [
                ("fable", "Fable", "The strongest. Uses up your plan fastest."),
                ("opus", "Opus", "Very strong. For big edits and graphics."),
                ("sonnet", "Sonnet", "A good balance for everyday edits."),
                ("haiku", "Haiku", "Fast, but misses more. For small jobs."),
            ]
            .map(|(id, name, about)| Model { id: id.into(), name: name.into(), about: about.into(), local: false })
            .into(),
            Provider::ChatGpt => {
                let Some(exe) = self.find() else { return Vec::new() };
                let (_, text) = output(command(&exe).args(["debug", "models"]), Duration::from_secs(20)).unwrap_or_default();
                codex_models(&text)
            }
            Provider::Antigravity => {
                let Some(exe) = self.find() else { return Vec::new() };
                let (ok, text) = output(command(&exe).arg("models"), Duration::from_secs(20)).unwrap_or_default();
                if ok { agy_models(&text) } else { Vec::new() }
            }
            Provider::OpenCode => self.find().map(|exe| opencode::models(&exe)).unwrap_or_default(),
        }
    }

    /// Starts the app's own sign-in, which opens the user's browser. The login stays with the app.
    pub fn sign_in(self) -> std::io::Result<()> {
        let exe = self.find().ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, format!("{} is not installed", self.app())))?;
        let mut child =
            command(&exe).args(self.sign_in_command().split(' ').skip(1)).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
        std::thread::spawn(move || child.wait());
        Ok(())
    }
}

/// The current models in Codex's catalogue that can see pictures; none when it can't be read.
fn codex_models(catalogue: &str) -> Vec<Model> {
    let v: serde_json::Value = serde_json::from_str(catalogue).unwrap_or_default();
    let mut all: Vec<_> = v["models"].as_array().into_iter().flatten().collect();
    all.sort_by_key(|m| m["priority"].as_i64().unwrap_or(i64::MAX));
    let text = |m: &serde_json::Value, k: &str| m[k].as_str().unwrap_or_default().trim().to_string();
    let current = |m: &&serde_json::Value| {
        let sees = m["input_modalities"].as_array().is_none_or(|i| i.iter().any(|x| x == "image"));
        let old = ["Legacy", "Previous generation"].iter().any(|w| text(m, "description").starts_with(w));
        m["visibility"] == "list" && sees && !old && !text(m, "slug").is_empty()
    };
    let model = |m: &serde_json::Value| {
        let (id, name) = (text(m, "slug"), text(m, "display_name"));
        Model { name: if name.is_empty() { id.clone() } else { name }, id, about: text(m, "description"), local: false }
    };
    all.into_iter().filter(current).map(model).collect()
}

/// The models `agy models` lists (`slug\tDisplay Name` per line).
fn agy_models(list: &str) -> Vec<Model> {
    list.lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() {
                return None;
            }
            let (id, name) = match line.split_once('\t') {
                Some((a, b)) => (a.trim(), b.trim()),
                None => {
                    let mut parts = line.split_whitespace();
                    let a = parts.next()?;
                    (a, line[a.len()..].trim())
                }
            };
            if id.is_empty() || id.starts_with("error:") {
                return None;
            }
            let about = if id.contains("orchestrator") {
                "Plans with a larger model, edits with a faster one."
            } else if id.contains("neon") {
                "Flagship Gemini reasoning model."
            } else if id.contains("carbon") {
                "Frontier Gemini model."
            } else if id.contains("hydrogen") {
                "Fast Gemini model for everyday edits."
            } else if id.starts_with("claude-opus") {
                "Claude Opus on your Antigravity plan."
            } else if id.starts_with("claude-sonnet") {
                "Claude Sonnet on your Antigravity plan."
            } else {
                ""
            };
            Some(Model { id: id.into(), name: if name.is_empty() { id.into() } else { name.into() }, about: about.into(), local: false })
        })
        .collect()
}

/// `2.1.332 (Claude Code)` → its three numbers.
pub(crate) fn version(text: &str) -> Option<[u32; 3]> {
    let mut n = text.split_whitespace().next()?.split('.').map(|n| n.parse().ok());
    Some([n.next()??, n.next()??, n.next()??])
}

/// Where command-line apps get installed. An app started from the Dock or the Start menu has none of
/// these in its `PATH`.
pub(crate) fn search_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).filter(|d| d.is_absolute()).collect()).unwrap_or_default();
    if let Some(home) = std::env::home_dir() {
        dirs.extend(
            [".local/bin", ".opencode/bin", ".npm-global/bin", ".volta/bin", ".bun/bin", ".cargo/bin", "Library/pnpm", ".local/share/pnpm"]
                .map(|d| home.join(d)),
        );
        // nvm keeps one folder per version of Node; newest last in name order is close enough
        if let Ok(versions) = std::fs::read_dir(home.join(".nvm/versions/node")) {
            let mut v: Vec<PathBuf> = versions.flatten().map(|e| e.path().join("bin")).collect();
            v.sort();
            dirs.extend(v.into_iter().rev());
        }
    }
    if let Some(d) = std::env::var_os("APPDATA") {
        dirs.push(Path::new(&d).join("npm"));
    }
    if cfg!(unix) {
        dirs.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"].map(PathBuf::from));
    }
    let mut seen = std::collections::HashSet::new();
    dirs.retain(|d| seen.insert(d.clone()));
    dirs
}

pub(crate) fn find(name: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    let names: Vec<String> = if cfg!(windows) { vec![format!("{name}.exe"), format!("{name}.cmd")] } else { vec![name.to_string()] };
    dirs.iter().flat_map(|d| names.iter().map(move |n| d.join(n))).find(|p| p.is_file())
}

/// What an AI app is given of the environment: enough to run and find its own login. API keys are
/// left out, so the user's plan is what pays.
const ENVIRONMENT: &[&str] = &[
    "HOME",
    "USER",
    "LOGNAME",
    "TMPDIR",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "SHELL",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_CACHE_HOME",
    "XDG_RUNTIME_DIR",
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "DBUS_SESSION_BUS_ADDRESS",
    "CLAUDE_CONFIG_DIR",
    "CODEX_HOME",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "NO_PROXY",
    "http_proxy",
    "https_proxy",
    "no_proxy",
    "SSL_CERT_FILE",
    "NODE_EXTRA_CA_CERTS",
    "USERPROFILE",
    "USERNAME",
    "APPDATA",
    "LOCALAPPDATA",
    "PROGRAMDATA",
    "PROGRAMFILES",
    "SYSTEMROOT",
    "SYSTEMDRIVE",
    "WINDIR",
    "COMSPEC",
    "PATHEXT",
    "TEMP",
    "TMP",
];

pub(crate) fn command(exe: &Path) -> Command {
    let mut c = Command::new(exe);
    c.env_clear();
    c.envs(ENVIRONMENT.iter().filter_map(|k| std::env::var_os(k).map(|v| (*k, v))));
    // codex is a script that looks for `node`
    let dirs = exe.parent().map(Path::to_path_buf).into_iter().chain(search_dirs());
    if let Ok(path) = std::env::join_paths(dirs) {
        c.env("PATH", path);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

/// Whether it succeeded, and its output; `None` when it did not start or took too long.
pub(crate) fn output(c: &mut Command, limit: Duration) -> Option<(bool, String)> {
    use std::io::Read as _;
    let mut child = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut out = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut s = Vec::new();
        let _ = out.read_to_end(&mut s);
        String::from_utf8_lossy(&s).into_owned()
    });
    let end = Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some((status.success(), reader.join().unwrap_or_default())),
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_keys_are_not_passed_on() {
        let c = command(Path::new("/usr/bin/true"));
        let names: Vec<String> = c.get_envs().filter(|e| e.1.is_some()).map(|e| e.0.to_string_lossy().into_owned()).collect();
        assert!(names.iter().any(|n| n == "PATH"));
        assert!(!names.iter().any(|n| n.contains("KEY") || n.contains("TOKEN")), "{names:?}");
    }

    #[test]
    fn codex_offers_its_current_models_that_see() {
        let m = |slug: &str, about: &str, list: &str, priority: i32, sees: &str| serde_json::json!({"slug": slug, "display_name": slug.to_uppercase(), "description": about, "visibility": list, "priority": priority, "input_modalities": ["text", sees]});
        let all = serde_json::json!({"models": [
            m("light", "Fast.", "list", 9, "image"), m("best", "Our best.", "list", 1, "image"), m("old", "Legacy model.", "list", 2, "image"),
            m("secret", "x", "hide", 3, "image"), m("blind", "x", "list", 4, "audio"),
        ]});
        let found = codex_models(&all.to_string());
        assert_eq!(found.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["best", "light"]);
        assert_eq!((found[0].name.as_str(), found[0].about.as_str()), ("BEST", "Our best."));
        assert!(codex_models("error: no such command").is_empty());
    }

    #[test]
    fn agy_offers_its_listed_models() {
        let found = agy_models("gemini-4-neon-high\tGemini 4 Neon (High)\ngemini-pro-orchestrator-neon\tOrchestrator (Neon)\n");
        assert_eq!(found.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["gemini-4-neon-high", "gemini-pro-orchestrator-neon"]);
        assert_eq!(found[0].name, "Gemini 4 Neon (High)");
        assert!(found[0].about.contains("Gemini") && found[1].about.contains("Plans"));
        assert!(agy_models("error: not signed in").is_empty());
    }

    #[test]
    fn versions_compare_as_numbers() {
        assert_eq!(version("2.1.332 (Claude Code)\n"), Some([2, 1, 332]));
        assert!(version("2.1.99") < version("2.1.314") && version("?") < Some([0, 0, 0]));
    }

    #[test]
    fn finds_only_files() {
        let d = tempfile::tempdir().unwrap();
        let name = if cfg!(windows) { "thing.exe" } else { "thing" };
        assert_eq!(find("thing", &[d.path().into()]), None);
        std::fs::write(d.path().join(name), "").unwrap();
        assert_eq!(find("thing", &[d.path().join("no"), d.path().into()]), Some(d.path().join(name)));
        assert!(Provider::ALL.iter().all(|p| Provider::from_id(p.id()) == Some(*p)));
    }
}
