//! Handing a cut to another local app and taking it back (`file.exportHandoff`,
//! `file.importHandoff`). The contract is `docs/handoff.md`: a folder with `handoff.json` and a
//! timeline in an open interchange format. Neither app needs the other, no media is copied, and
//! nothing leaves the computer.
//!
//! Everything read is data from another program: names of files stay inside the folder, sizes are
//! bounded, and wishes about style are only taken over when the user asks for that.

use std::path::{Path, PathBuf};

use filmcraft_project::{ItemKind, MediaRef};
use filmcraft_time::Tick;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::commands::{CommandSpec, NamedKeys, always, bad, bool_p, has_seq, str_p};
use crate::memory::{self, Kind, Scope};
use crate::{EngineError, Result, Session};

pub const SCHEMA: &str = "bangon.handoff";
/// Goes up when a reader of the version before would get something wrong.
pub const VERSION: u32 = 1;
const FILE: &str = "handoff.json";
/// Largest description, and the most notes, media and wishes taken from one.
const MOST_BYTES: u64 = 4 << 20;
const MOST: usize = 2000;
/// Name of a marker that holds a note without a name of its own.
const NOTE: &str = "Note";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Handoff {
    pub schema: String,
    pub version: u32,
    /// Stays the same while the cut goes back and forth.
    pub id: String,
    /// Goes up by one with every export.
    pub revision: u32,
    pub title: String,
    pub created_by: App,
    pub timeline: Timeline,
    pub media: Vec<Medium>,
    pub preferences: Vec<Wish>,
    pub notes: Vec<Note>,
    /// What the timeline format could not carry.
    pub not_carried: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct App {
    pub app: String,
    pub version: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Timeline {
    /// `otio`, `fcpxml` or `xml` (Final Cut Pro 7).
    pub format: String,
    /// Its name in the folder.
    pub file: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Medium {
    pub name: String,
    /// Where the original is. It is never copied into the folder.
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    pub seconds: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wish {
    pub text: String,
    /// `creator` or `project`.
    pub scope: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Note {
    /// Seconds on the timeline.
    pub at: f64,
    pub title: String,
    pub text: String,
    pub by: String,
}

fn other(e: impl Into<String>) -> EngineError {
    EngineError::Other(e.into())
}

/// The description in the folder `dir`; `None` when there is none.
fn read(dir: &Path) -> Result<Option<Handoff>> {
    let path = dir.join(FILE);
    let size = match std::fs::metadata(&path) {
        Ok(m) => m.len(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(other(format!("{}: {e}", path.display()))),
    };
    if size > MOST_BYTES {
        return Err(other(format!("{} is too large", path.display())));
    }
    let bytes = std::fs::read(&path).map_err(|e| other(format!("{}: {e}", path.display())))?;
    // which version it is comes first: a newer one may not fit the rest
    let v: Value = serde_json::from_slice(&bytes).map_err(|e| other(format!("{} is damaged: {e}", path.display())))?;
    if v["schema"] != SCHEMA {
        return Err(other(format!("{} is not a handoff", path.display())));
    }
    match v["version"].as_u64() {
        Some(1) => {}
        Some(n) if n > u64::from(VERSION) => return Err(other(format!("this handoff has version {n}; this app reads up to {VERSION}. Update the app"))),
        _ => return Err(other("this handoff has no version this app knows")),
    }
    let h: Handoff = serde_json::from_value(v).map_err(|e| other(format!("{} is damaged: {e}", path.display())))?;
    Ok(Some(h))
}

/// The timeline of a handoff: a plain name of a file in its folder, of a format of the contract.
fn timeline_of(dir: &Path, t: &Timeline) -> Result<PathBuf> {
    let name = Path::new(&t.file);
    let plain = !t.file.contains(['/', '\\', ':']) && name.components().count() == 1 && name.file_name().is_some_and(|n| n == t.file.as_str());
    if !plain {
        return Err(other(format!("the timeline {:?} is not a file in the handoff's folder", t.file)));
    }
    let ext = name.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    if !matches!(t.format.as_str(), "otio" | "fcpxml" | "xml") || ext != t.format {
        return Err(other(format!("the timeline {:?} is not in a format of the handoff (otio, fcpxml, xml)", t.file)));
    }
    let path = dir.join(name);
    match std::fs::symlink_metadata(&path) {
        Ok(m) if m.is_file() => Ok(path),
        _ => Err(other(format!("the timeline {:?} is missing from the handoff's folder", t.file))),
    }
}

/// The files the open sequence shows, also through nested ones.
fn media(s: &Session) -> Vec<Medium> {
    let mut seen = std::collections::BTreeSet::new();
    let mut todo: Vec<_> = s.state.active_sequence.into_iter().collect();
    let mut out = Vec::new();
    while let Some(id) = todo.pop() {
        if !seen.insert(id) {
            continue;
        }
        let Some(item) = s.project.item(id) else { continue };
        match &item.kind {
            ItemKind::Sequence(q) => todo.extend(q.all_tracks().flat_map(|t| &t.items).map(|i| i.item)),
            ItemKind::Subclip { parent, .. } => todo.push(*parent),
            ItemKind::Media(m) => {
                if let MediaRef::File { path } = &m.media {
                    let file = s.media.follow(path).map_or_else(|_| path.clone(), |p| p.to_string());
                    let bytes = std::fs::metadata(&file).ok().map(|m| m.len());
                    out.push(Medium { name: item.name.clone(), path: file, bytes, seconds: item.duration().seconds() });
                }
            }
            _ => {}
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

/// `file.exportHandoff {path: folder, format?, creatorPreferences?, basedOn?}`
fn export(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "file.exportHandoff";
    let dir = std::path::absolute(str_p(p, "path").ok_or_else(|| bad(CMD, "need `path`: a folder"))?).map_err(|e| other(e.to_string()))?;
    let format = str_p(p, "format").unwrap_or("otio");
    if !matches!(format, "otio" | "fcpxml" | "xml") {
        return Err(bad(CMD, "`format` is otio, fcpxml or xml"));
    }
    let before = read(&dir)?;
    if before.is_none() && std::fs::read_dir(&dir).is_ok_and(|mut d| d.next().is_some()) {
        return Err(bad(CMD, format!("{} has other files in it; choose an empty or new folder", dir.display())));
    }
    let now = before.as_ref().map_or(0, |b| b.revision);
    if let Some(based) = p["basedOn"].as_u64()
        && based != u64::from(now)
    {
        return Err(bad(CMD, format!("the handoff is at revision {now}, not {based}: somebody changed it since. Import it first")));
    }
    std::fs::create_dir_all(&dir).map_err(|e| other(format!("{}: {e}", dir.display())))?;
    let revision = now.checked_add(1).ok_or_else(|| other("this handoff has too many revisions"))?;
    // the revisions before stay as they are
    let file = format!("timeline-r{revision}.{format}");
    let made = crate::interchange::export(s, &json!({"format": format, "path": dir.join(&file).to_string_lossy()}))?;

    let q = s.active_sequence().ok_or(EngineError::NoSequence)?;
    let notes = q
        .markers
        .iter()
        .filter(|m| !(m.name.is_empty() && m.comment.is_empty()))
        .take(MOST)
        .map(|m| Note { at: m.start.seconds(), title: m.name.clone(), text: m.comment.clone(), by: m.author.clone() })
        .collect();
    let mut preferences: Vec<Wish> = Vec::new();
    let mut scopes = vec![Scope::Project];
    if bool_p(p, "creatorPreferences") == Some(true) {
        scopes.push(Scope::Creator);
    }
    for scope in scopes {
        let all = memory::notes(s, scope).iter().filter(|n| n.kind != Kind::Feedback);
        preferences.extend(all.map(|n| Wish { text: n.text.clone(), scope: scope.name().into() }));
    }
    let title = s.state.active_sequence.and_then(|i| s.project.item(i)).map(|i| i.name.clone()).unwrap_or_default();
    let h = Handoff {
        schema: SCHEMA.into(),
        version: VERSION,
        id: before.map(|b| b.id).filter(|i| !i.is_empty()).unwrap_or_else(|| format!("{:x}-{:x}", crate::autosave::unix_now(), std::process::id())),
        revision,
        title,
        created_by: App { app: "Bang On Pro".into(), version: env!("CARGO_PKG_VERSION").into() },
        timeline: Timeline { format: format.into(), file },
        media: media(s),
        preferences,
        notes,
        not_carried: made["report"].as_array().into_iter().flatten().filter_map(|r| r.as_str().map(str::to_string)).collect(),
    };
    let bytes = serde_json::to_vec_pretty(&h).map_err(|e| other(e.to_string()))?;
    // last, and whole: a reader never finds a description of a timeline that is not there yet
    filmcraft_format::atomic_write(&dir.join(FILE), &bytes).map_err(|e| other(format!("{}: {e}", dir.display())))?;
    Ok(
        json!({"path": dir.to_string_lossy(), "id": h.id, "revision": h.revision, "timeline": h.timeline.file, "media": h.media.len(), "notes": h.notes.len(), "preferences": h.preferences.len(), "report": h.not_carried}),
    )
}

/// `file.importHandoff {path: folder or its handoff.json, preferences?}`
fn import(s: &mut Session, p: &Value) -> Result<Value> {
    let path = PathBuf::from(str_p(p, "path").ok_or_else(|| bad("file.importHandoff", "need `path`"))?);
    let dir = if path.is_dir() { path } else { path.parent().map(Path::to_path_buf).unwrap_or_default() };
    let dir = std::path::absolute(&dir).map_err(|e| other(e.to_string()))?;
    let h = read(&dir)?.ok_or_else(|| other(format!("there is no {FILE} in {}", dir.display())))?;
    let file = timeline_of(&dir, &h.timeline)?;
    let name = file.to_string_lossy().into_owned();
    let bytes = s.services.read_file_bounded(&name, filmcraft_format::MAX_PROJECT_BYTES).map_err(|e| other(format!("{name}: {e}")))?;
    let format = crate::interchange::detect(&name, &bytes).ok_or_else(|| other(format!("{:?} is not a timeline this app reads", h.timeline.file)))?;
    let mut done = s.edit_group(&format!("Import {} (revision {})", if h.title.is_empty() { "handoff" } else { &h.title }, h.revision), |s| {
        let done = crate::interchange::import(s, &name, &bytes, format, None)?;
        let first = done["sequences"][0].as_u64().ok_or_else(|| other("there is no sequence in the handoff"))?;
        let id = filmcraft_project::ItemId(first);
        s.state.active_sequence = Some(id);
        notes_in(s, &h)?;
        // it lies beside the cut that is open, so say which one it is
        let title = format!("{} (revision {})", s.project.item(id).map_or(h.title.clone(), |i| i.name.clone()), h.revision);
        s.edit("Name", |pr, _| {
            if let Some(i) = pr.item_mut(id) {
                i.name = title;
            }
            Ok(())
        })?;
        Ok(done)
    })?;
    let mut taken = 0;
    if bool_p(p, "preferences") == Some(true) {
        // another app's word is about this project only, whatever it says
        for w in h.preferences.iter().take(memory::MOST) {
            taken += usize::from(memory::add(s, Scope::Project, Kind::Preference, &w.text).is_ok());
        }
    }
    done["id"] = json!(h.id);
    done["revision"] = json!(h.revision);
    done["from"] = json!(h.created_by.app);
    done["notes"] = json!(h.notes.len());
    done["preferences"] = json!({"offered": h.preferences.len(), "taken": taken});
    Ok(done)
}

/// The notes as markers, except those the timeline format brought along itself.
fn notes_in(s: &mut Session, h: &Handoff) -> Result<()> {
    let near = s.sequence_rate().frame_duration();
    for n in h.notes.iter().take(MOST).filter(|n| n.at.is_finite() && n.at >= 0.0 && !(n.text.is_empty() && n.title.is_empty())) {
        let at = Tick::from_seconds_f64(n.at);
        let name = if n.title.is_empty() { NOTE } else { &n.title };
        let there = |m: &filmcraft_project::Marker| (m.start - at).0.abs() <= near.0 && (m.name == n.title || m.name == name) && m.comment == n.text;
        if s.active_sequence().is_some_and(|q| q.markers.iter().any(there)) {
            continue;
        }
        s.execute("markers.add", json!({"time": at.0, "name": name, "comment": n.text, "author": n.by}))?;
    }
    Ok(())
}

pub(crate) fn commands() -> Vec<CommandSpec> {
    let spec =
        |id, label, menu, params, enabled, run| CommandSpec { id, label, menu, shortcut: None, params, enabled, run, journal: true, named: NamedKeys::NONE };
    vec![
        spec(
            "file.exportHandoff",
            "NextDraft Handoff…",
            &["File", "Export"],
            r#"{"path":folder,"format":"otio|fcpxml|xml"=otio,"creatorPreferences":bool=false,"basedOn":revision?}"#,
            has_seq,
            export as crate::commands::Run,
        ),
        spec("file.importHandoff", "Import NextDraft Handoff…", &["File"], r#"{"path":str,"preferences":bool=false}"#, always, import),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn film(dir: &Path) -> Session {
        let wav = dir.join("talk.wav");
        let tone: Vec<f32> = (0..48_000 * 4 * 2).map(|n| (n as f32 * 0.03).sin() * 0.2).collect();
        std::fs::write(&wav, crate::previews::write_wav_f32(&tone, 48_000)).unwrap();
        let mut s = Session::default();
        s.execute("file.newSequence", json!({"width": 320, "height": 180, "fps": 25})).unwrap();
        s.execute("file.import", json!({"paths": [wav.to_string_lossy()]})).unwrap();
        let item = s.project.items.values().find(|i| matches!(i.kind, ItemKind::Media(_))).unwrap().id;
        s.execute("timeline.place", json!({"item": item.0, "time": 0})).unwrap();
        s.execute("markers.add", json!({"time": Tick::from_seconds_f64(1.0).0, "name": "Hook", "comment": "shorter", "author": "Ana"})).unwrap();
        s
    }

    #[test]
    fn a_cut_goes_out_is_revised_and_comes_back() {
        let dir = tempfile::tempdir().unwrap();
        for format in ["otio", "fcpxml", "xml"] {
            let folder = dir.path().join(format);
            let path = folder.to_string_lossy().into_owned();
            let mut a = film(dir.path());
            memory::add(&mut a, Scope::Project, Kind::Preference, "Yellow captions").unwrap();
            let out = a.execute("file.exportHandoff", json!({"path": path, "format": format})).unwrap();
            assert_eq!((out["revision"].as_u64(), out["media"].as_u64()), (Some(1), Some(1)), "{out}");

            // the other side: import, change, export
            let mut b = Session::default();
            let got = b.execute("file.importHandoff", json!({"path": path, "preferences": true})).unwrap();
            assert_eq!((&got["linkedMedia"], &got["offlineMedia"]), (&json!(1), &json!([])), "{format}: {got}");
            assert_eq!(memory::notes(&b, Scope::Project)[0].text, "Yellow captions");
            let q = b.active_sequence().unwrap();
            q.check().unwrap();
            assert_eq!(q.duration(), a.active_sequence().unwrap().duration());
            let notes: Vec<_> = q.markers.iter().map(|m| (m.name.as_str(), m.comment.as_str())).collect();
            assert_eq!(notes, [("Hook", "shorter")], "{format}: once, not twice");
            assert_eq!(b.undo().map(|l| l.contains("revision 1")), Some(true), "one undo step");
            b.redo();
            b.execute("sequence.open", json!({"item": got["sequences"][0]})).unwrap();
            let at = Tick::from_seconds_f64(2.0).0;
            b.execute("sequence.addEditAllTracks", json!({"time": at})).unwrap();
            b.execute("markers.add", json!({"time": at, "name": "Cut here"})).unwrap();
            let pieces = b.active_sequence().unwrap().audio_tracks.iter().map(|t| t.items.len()).sum::<usize>();
            b.execute("file.exportHandoff", json!({"path": path, "format": format, "basedOn": 1})).unwrap();

            // back again, beside the first cut
            let was = a.active_sequence().unwrap().clone();
            let first = a.state.active_sequence.unwrap();
            assert!(a.execute("file.exportHandoff", json!({"path": path, "basedOn": 1})).is_err(), "it would undo the work of the other side");
            let got = a.execute("file.importHandoff", json!({"path": folder.join(FILE).to_string_lossy()})).unwrap();
            assert_eq!((&got["revision"], &got["id"]), (&json!(2), &out["id"]));
            let q = a.active_sequence().unwrap();
            assert_eq!(q.audio_tracks.iter().map(|t| t.items.len()).sum::<usize>(), pieces, "{format}");
            assert_eq!(q.markers.len(), 2, "{format}");
            assert_eq!(a.project.sequence(first), Some(&was), "the first cut is as it was");
        }
    }

    #[test]
    fn what_another_program_wrote_is_not_trusted() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("h");
        let path = folder.to_string_lossy().into_owned();
        film(dir.path()).execute("file.exportHandoff", json!({"path": path})).unwrap();
        let good: Value = serde_json::from_slice(&std::fs::read(folder.join(FILE)).unwrap()).unwrap();
        std::fs::copy(folder.join("timeline-r1.otio"), dir.path().join("outside.otio")).unwrap();
        let mut s = Session::default();
        let empty = s.project.clone();
        for (at, v) in [
            ("/version", json!(2)),
            ("/version", json!("1")),
            ("/schema", json!("x")),
            ("/timeline/file", json!("../outside.otio")),
            ("/timeline/file", json!(dir.path().join("outside.otio").to_string_lossy())),
            ("/timeline/file", json!("..")),
            ("/timeline/file", json!("gone.otio")),
            ("/timeline/format", json!("aaf")),
            ("/notes", json!(7)),
        ] {
            let mut h = good.clone();
            *h.pointer_mut(at).unwrap() = v.clone();
            std::fs::write(folder.join(FILE), h.to_string()).unwrap();
            assert!(s.execute("file.importHandoff", json!({"path": path})).is_err(), "{at} {v}");
        }
        std::fs::write(folder.join(FILE), "{").unwrap();
        assert!(s.execute("file.importHandoff", json!({"path": path})).is_err());
        assert_eq!(*s.project, *empty);
        // fields of a later 1.x are passed over
        let mut h = good;
        h["later"] = json!({"a": 1});
        std::fs::write(folder.join(FILE), h.to_string()).unwrap();
        s.execute("file.importHandoff", json!({"path": path})).unwrap();
    }

    #[test]
    fn a_folder_with_other_files_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = film(dir.path());
        assert!(s.execute("file.exportHandoff", json!({"path": dir.path().to_string_lossy()})).is_err());
        assert!(!dir.path().join(FILE).exists());
    }
}
