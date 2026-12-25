//! What the user asked the AI assistant to keep in mind (`assistant.memory.*`).
//!
//! There are two places. Notes about the creator's own style hold for every project and are kept in
//! one file beside the preferences; notes about this video are stored in its project file and go
//! nowhere else. Nothing gets in by itself except what the user turned down in this project, which
//! stays with the project. Forgetting a note removes it from its file; saved copies and auto-saves
//! of a project made before keep what they had.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::commands::{CommandSpec, NamedKeys, always, bad, bool_p, str_p};
use crate::{EngineError, Result, Session};

const FILE: &str = "assistant-memory.json";
/// Longest note (characters), and the most notes in one place.
pub const LONGEST: usize = 500;
pub const MOST: usize = 200;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    /// Holds for everything the user makes.
    #[default]
    Creator,
    /// Holds for this project only.
    Project,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// How the user likes things.
    #[default]
    Preference,
    /// Something settled about this video.
    Decision,
    /// What the user said or did about an edit that was made.
    Feedback,
}

impl Scope {
    pub fn from_name(s: Option<&str>) -> Self {
        if s == Some("project") { Scope::Project } else { Scope::Creator }
    }
    pub fn name(self) -> &'static str {
        if self == Scope::Project { "project" } else { "creator" }
    }
}

impl Kind {
    pub fn from_name(s: Option<&str>) -> Self {
        match s {
            Some("decision") => Kind::Decision,
            Some("feedback") => Kind::Feedback,
            _ => Kind::Preference,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub kind: Kind,
    /// When it was last written (Unix seconds).
    #[serde(default)]
    pub at: i64,
}

/// The file with the creator's notes.
#[derive(Default, Serialize, Deserialize)]
struct Stored {
    version: u32,
    notes: Vec<Note>,
}

fn file(s: &Session) -> Option<PathBuf> {
    s.prefs_path.as_ref()?.parent().map(|d| d.join(FILE))
}

fn read(s: &Session) -> Result<Vec<Note>> {
    let Some(path) = file(s) else { return Ok(s.creator_notes.clone()) };
    match std::fs::read(&path) {
        Ok(b) => match serde_json::from_slice::<Stored>(&b) {
            Ok(x) if x.version <= 1 => Ok(x.notes),
            // never written over: it may be from a newer version, or be put right by hand
            _ => Err(EngineError::Other(format!("what you asked to remember can't be read: {}", path.display()))),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(EngineError::Other(format!("{}: {e}", path.display()))),
    }
}

/// Reads the creator's notes again: another window of the app may have changed them.
pub fn refresh(s: &mut Session) -> Result<()> {
    s.creator_notes = read(s)?;
    Ok(())
}

pub fn notes(s: &Session, scope: Scope) -> &[Note] {
    match scope {
        Scope::Creator => &s.creator_notes,
        Scope::Project => s.project_notes(),
    }
}

/// Changes the notes of one place and stores them.
fn change<T>(s: &mut Session, scope: Scope, f: impl FnOnce(&mut Vec<Note>) -> Result<T>) -> Result<T> {
    if scope == Scope::Creator {
        refresh(s)?;
    }
    let mut all = notes(s, scope).to_vec();
    let r = f(&mut all)?;
    match scope {
        Scope::Creator => {
            {
                let path = file(s).ok_or_else(|| EngineError::Other("there is no preferences folder to keep that in; use the scope `project`".into()))?;
                let fail = |e: std::io::Error| EngineError::Other(format!("{}: {e}", path.display()));
                path.parent().map_or(Ok(()), std::fs::create_dir_all).map_err(fail)?;
                let bytes = serde_json::to_vec_pretty(&Stored { version: 1, notes: all.clone() }).map_err(|e| EngineError::Other(e.to_string()))?;
                filmcraft_format::atomic::atomic_write(&path, &bytes).map_err(fail)?;
            }
            s.creator_notes = all;
        }
        Scope::Project => s.set_project_notes(all),
    }
    Ok(r)
}

fn tidy(text: &str) -> Result<String> {
    let t = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.is_empty() {
        return Err(EngineError::Other("there is nothing to remember".into()));
    }
    if t.chars().count() > LONGEST {
        return Err(EngineError::Other(format!("a note is at most {LONGEST} characters long")));
    }
    Ok(t)
}

/// Keeps a note and returns its id. The same words again only make it newer.
pub fn add(s: &mut Session, scope: Scope, kind: Kind, text: &str) -> Result<String> {
    let text = tidy(text)?;
    let at = crate::autosave::unix_now();
    change(s, scope, |all| {
        if let Some(n) = all.iter_mut().find(|n| n.text.to_lowercase() == text.to_lowercase()) {
            n.at = at;
            return Ok(n.id.clone());
        }
        if all.len() >= MOST {
            return Err(EngineError::Other(format!("there are {MOST} notes already; forget some first")));
        }
        // never the number of a forgotten one that is still named somewhere
        let last = all.iter().filter_map(|n| n.id.get(1..)?.parse::<u64>().ok()).max().unwrap_or(0);
        let id = format!("{}{}", &scope.name()[..1], (last + 1).max(at.unsigned_abs()));
        all.push(Note { id: id.clone(), text, kind, at });
        Ok(id)
    })
}

fn scope_of(id: &str) -> Scope {
    if id.starts_with('p') { Scope::Project } else { Scope::Creator }
}

pub fn correct(s: &mut Session, id: &str, text: &str) -> Result<()> {
    let text = tidy(text)?;
    change(s, scope_of(id), |all| {
        let n = all.iter_mut().find(|n| n.id == id).ok_or_else(|| EngineError::Other("that note is gone".into()))?;
        n.text = text;
        n.at = crate::autosave::unix_now();
        Ok(())
    })
}

pub fn forget(s: &mut Session, id: &str) -> Result<()> {
    change(s, scope_of(id), |all| {
        let before = all.len();
        all.retain(|n| n.id != id);
        if all.len() == before { Err(EngineError::Other("that note is gone already".into())) } else { Ok(()) }
    })
}

pub fn forget_all(s: &mut Session, scope: Scope) -> Result<usize> {
    change(s, scope, |all| Ok(std::mem::take(all).len()))
}

/// Words that say what a text is about.
pub fn topics(text: &str) -> std::collections::HashSet<String> {
    const COMMON: &[&str] =
        &["the", "and", "for", "with", "that", "this", "from", "have", "make", "please", "video", "want", "like", "was", "are", "you", "but", "not", "can"];
    let word = |w: &str| {
        let w: String = w.to_lowercase();
        // "captions" is about the same as "caption"
        if w.chars().count() > 3 && w.is_ascii() { w.trim_end_matches('s').to_string() } else { w }
    };
    text.split(|c: char| !c.is_alphanumeric()).map(word).filter(|w| w.chars().count() > 2 && !COMMON.contains(&w.as_str())).collect()
}

/// The notes to send along with `request`, at most `room` characters: what it is about first, then the newest.
pub fn context(s: &Session, request: &str, room: usize) -> String {
    let about = topics(request);
    let mut left = room;
    let mut out = String::new();
    for (scope, title) in [(Scope::Project, "About this video:"), (Scope::Creator, "About everything this user makes:")] {
        let mut all: Vec<(usize, &Note)> = notes(s, scope).iter().map(|n| (topics(&n.text).intersection(&about).count(), n)).collect();
        all.sort_by_key(|(fits, n)| std::cmp::Reverse((*fits, n.at)));
        let mut first = true;
        for (_, n) in all {
            let kind = if n.kind == Kind::Feedback { " (feedback on an earlier edit)" } else { "" };
            let line = format!("- {}{kind}\n", n.text);
            let Some(rest) = left.checked_sub(line.len()) else { continue };
            left = rest;
            if std::mem::take(&mut first) {
                out.push_str(title);
                out.push('\n');
            }
            out.push_str(&line);
        }
    }
    out
}

pub(crate) fn commands() -> Vec<CommandSpec> {
    // not journaled: what is forgotten must not stay in a log
    let spec =
        |id, label, params, run| CommandSpec { id, label, menu: &[], shortcut: None, params, enabled: always, run, journal: false, named: NamedKeys::NONE };
    vec![
        spec("assistant.memory.list", "List What the Assistant Remembers", "{}", |s, _| {
            refresh(s)?;
            Ok(json!({"creator": notes(s, Scope::Creator), "project": notes(s, Scope::Project)}))
        }),
        spec(
            "assistant.memory.add",
            "Have the Assistant Remember",
            r#"{"text":str,"scope":"creator"|"project"?,"kind":"preference"|"decision"|"feedback"?}"#,
            |s, p| {
                let text = str_p(p, "text").ok_or_else(|| bad("assistant.memory.add", "need `text`"))?;
                Ok(json!({"id": add(s, Scope::from_name(str_p(p, "scope")), Kind::from_name(str_p(p, "kind")), text)?}))
            },
        ),
        spec("assistant.memory.correct", "Correct What the Assistant Remembers", r#"{"note":str,"text":str}"#, |s, p| {
            let (Some(id), Some(text)) = (str_p(p, "note"), str_p(p, "text")) else { return Err(bad("assistant.memory.correct", "need `note` and `text`")) };
            correct(s, id, text).map(|()| Value::Null)
        }),
        spec("assistant.memory.forget", "Have the Assistant Forget", r#"{"note":str?,"all":bool?,"scope":"creator"|"project"?}"#, |s, p| {
            match (str_p(p, "note"), bool_p(p, "all"), str_p(p, "scope")) {
                (Some(id), _, _) => forget(s, id).map(|()| json!({"forgotten": 1})),
                (None, Some(true), Some(scope @ ("creator" | "project"))) => Ok(json!({"forgotten": forget_all(s, Scope::from_name(Some(scope)))?})),
                _ => Err(bad("assistant.memory.forget", "need `note`, or `all` with a `scope`")),
            }
        }),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(dir: &std::path::Path) -> Session {
        let mut s = Session { prefs_path: Some(dir.join("preferences.json")), ..Default::default() };
        refresh(&mut s).unwrap();
        s
    }

    #[test]
    fn creator_notes_hold_everywhere_and_project_notes_stay_in_their_project() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.fcproj").to_string_lossy().into_owned();
        let mut s = session(dir.path());
        s.execute("assistant.memory.add", json!({"text": "Yellow captions"})).unwrap();
        s.execute("assistant.memory.add", json!({"text": "Keep the dog scene", "scope": "project", "kind": "decision"})).unwrap();
        assert!(s.is_dirty(), "closing asks to save it");
        s.execute("file.saveAs", json!({"path": path})).unwrap();
        s.execute("file.newProject", json!({})).unwrap();
        let c = context(&s, "captions", 1000);
        assert!(c.contains("Yellow captions") && !c.contains("dog"), "{c}");
        // another run of the app
        let mut s = session(dir.path());
        s.execute("file.open", json!({"path": path})).unwrap();
        assert!(!s.is_dirty());
        let c = context(&s, "captions", 1000);
        assert!(c.contains("Yellow captions") && c.contains("dog"), "{c}");
    }

    #[test]
    fn a_note_is_corrected_and_forgotten_for_good() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = session(dir.path());
        let id = add(&mut s, Scope::Creator, Kind::Preference, "Fast cuts").unwrap();
        assert_eq!(add(&mut s, Scope::Creator, Kind::Preference, " fast  cuts ").unwrap(), id, "said twice, kept once");
        correct(&mut s, &id, "Slow cuts").unwrap();
        assert!(context(&s, "", 1000).contains("Slow cuts") && !context(&s, "", 1000).contains("ast cuts"));
        forget(&mut s, &id).unwrap();
        assert!(!std::fs::read_to_string(dir.path().join(FILE)).unwrap().contains("cuts"));
        assert!(forget(&mut s, &id).is_err());
        assert!(context(&s, "cuts", 1000).is_empty());
    }

    #[test]
    fn what_can_not_be_read_is_not_written_over() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = session(dir.path());
        std::fs::write(dir.path().join(FILE), r#"{"version": 9, "notes": []}"#).unwrap();
        assert!(add(&mut s, Scope::Creator, Kind::Preference, "x").is_err());
        assert!(std::fs::read_to_string(dir.path().join(FILE)).unwrap().contains('9'));
    }

    #[test]
    fn what_the_request_is_about_goes_first_when_room_is_short() {
        let mut s = Session::default();
        for t in ["Captions in yellow", "No whoosh sounds", "Warm colours"] {
            add(&mut s, Scope::Project, Kind::Preference, t).unwrap();
        }
        let c = context(&s, "add a caption", 30);
        assert!(c.contains("yellow") && !c.contains("Warm"), "{c}");
    }
}
