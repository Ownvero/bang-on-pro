//! Where a sound effect could belong, read from the timeline itself: what happens in the picture,
//! whether somebody speaks there, and what is heard there already. And what is wrong with a set of
//! sounds before it is shown to the user.

use std::fmt::Write as _;

use filmcraft_project::{ItemKind, Sequence, TrackItem};
use serde_json::{Value, json};

use crate::commands::{CommandSpec, NamedKeys, has_seq};
use crate::sounds::{self, Level};
use crate::{EngineError, Result, Session, motion_graphics as motion};

/// A sound belongs to a moment this close to it (seconds).
const NEAR: f64 = 0.35;
/// Sounds closer together than this are heard as one noise.
const APART: f64 = 0.7;
/// At most one sound in this many seconds, taken over the whole timeline.
const EACH: f64 = 4.0;
/// Pauses this long are a place for a longer sound.
const PAUSE: f64 = 0.6;
const MOST: usize = 120;

#[derive(Clone, Debug, PartialEq)]
pub struct Moment {
    pub at: f64,
    pub what: String,
    /// Worth a sound by itself; a plain cut within one shot is not.
    pub strong: bool,
    /// The word said there, when somebody speaks.
    pub said: Option<String>,
    /// A sound effect that is there already.
    pub sound: Option<String>,
}

fn is_effect(s: &Session, i: &TrackItem) -> bool {
    i.essential.as_ref().is_some_and(|e| e.kind == filmcraft_project::AudioType::Sfx) || {
        let name = s.project.item(i.item).map_or(i.name.as_str(), |x| x.name.as_str());
        filmcraft_audio_dsp::foley::SOUNDS.iter().any(|f| name.trim_end_matches(".wav") == f.name)
    }
}

/// Everything in the picture a sound could go with, in order.
pub fn moments(s: &Session) -> Result<Vec<Moment>> {
    let q = s.active_sequence().ok_or(EngineError::NoSequence)?;
    let words = crate::assistant::heard_words(s);
    let effects: Vec<(f64, f64, String)> = q
        .audio_tracks
        .iter()
        .flat_map(|t| &t.items)
        .filter(|i| i.enabled && is_effect(s, i))
        .map(|i| (i.start.seconds(), i.end().seconds(), i.name.clone()))
        .collect();
    let mut out: Vec<Moment> = Vec::new();
    let mut add = |at: f64, what: String, strong: bool| {
        let said = words.iter().find(|w| w.start.seconds() - 0.05 <= at && at <= w.end.seconds() + 0.05).map(|w| w.text.trim().to_string());
        let sound = effects.iter().find(|e| e.0 - NEAR <= at && at <= e.1 + NEAR).map(|e| e.2.clone());
        out.push(Moment { at, what, strong, said, sound });
    };
    in_picture(s, q, &mut add);
    for m in &q.markers {
        add(m.start.seconds(), format!("marker {:?}", if m.name.is_empty() { &m.comment } else { &m.name }), true);
    }
    for (a, b) in words.iter().zip(words.iter().skip(1)) {
        let (from, to) = (a.end.seconds(), b.start.seconds());
        if to - from >= PAUSE {
            add(from, format!("nobody speaks for {:.1} s", to - from), false);
        }
    }
    out.sort_by(|a, b| a.at.total_cmp(&b.at));
    Ok(out)
}

fn in_picture(s: &Session, q: &Sequence, add: &mut impl FnMut(f64, String, bool)) {
    for (n, t) in q.video_tracks.iter().enumerate().filter(|(_, t)| !t.muted) {
        for x in &t.transitions {
            let middle = x.start.seconds() + x.duration.seconds() / 2.0;
            let name = filmcraft_project::find_effect(&x.effect.effect).map_or(x.effect.effect.as_str(), |e| e.name);
            add(middle, format!("transition {name}"), true);
        }
        let mut before: Option<&TrackItem> = None;
        for i in t.items.iter().filter(|i| i.enabled) {
            let kind = s.project.item(i.item).map(|x| &x.kind);
            let made = motion::shown(&s.project, i.item).is_some();
            if n > 0 || made || matches!(kind, Some(ItemKind::Graphic { .. })) {
                let what = if made {
                    "motion graphic"
                } else if matches!(kind, Some(ItemKind::Graphic { .. })) {
                    "title"
                } else {
                    "picture on top"
                };
                add(i.start.seconds(), format!("{what} {:?} comes in", i.name), true);
                add(i.end().seconds(), format!("{what} {:?} leaves", i.name), false);
            } else if let Some(b) = before.filter(|b| (i.start - b.end()).seconds().abs() < 0.1) {
                // the same take going on after something was cut out of it
                let same = b.item == i.item;
                add(i.start.seconds(), if same { "cut within one take".into() } else { format!("change of shot to {:?}", i.name) }, !same);
            }
            before = Some(i);
        }
    }
}

/// The moments as text for the assistant.
pub fn report(s: &Session) -> Result<String> {
    let all = moments(s)?;
    if all.is_empty() {
        return Ok("Nothing happens in the picture that a sound could go with: one shot, no graphics, no transitions, no markers. Suggest no sound effects, or ask the user which moment they mean.".into());
    }
    let mut out = String::from("Moments a sound could go with. Most need none.\n");
    for m in all.iter().take(MOST) {
        let _ = write!(out, "{:.2} s: {}", m.at, m.what);
        if let Some(w) = &m.said {
            let _ = write!(out, "; speech there ({w:?})");
        }
        if let Some(x) = &m.sound {
            let _ = write!(out, "; has the sound {x:?} already");
        }
        if !m.strong {
            out.push_str("; weak reason for a sound");
        }
        out.push('\n');
    }
    if all.len() > MOST {
        let _ = writeln!(out, "… {} more", all.len() - MOST);
    }
    Ok(out)
}

/// A sound that is suggested.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Wish {
    pub name: String,
    pub at: f64,
    /// `soft`, `normal` or `strong`.
    #[serde(default)]
    pub level: String,
    pub why: String,
}

impl Wish {
    pub fn read(v: &Value) -> Option<Self> {
        let level = v["level"].as_str().filter(|l| matches!(*l, "soft" | "strong")).unwrap_or("normal");
        Some(Wish { name: v["name"].as_str()?.into(), at: v["at"].as_f64()?, level: level.into(), why: v["why"].as_str().unwrap_or_default().trim().into() })
    }
    pub fn order(&self) -> (String, f64, Level) {
        (self.name.clone(), self.at, Level::from_name(Some(&self.level)))
    }
}

/// Whether something still happens where `w` was meant to go.
pub fn holds(s: &Session, w: &Wish) -> bool {
    moments(s).is_ok_and(|all| all.iter().any(|m| (m.at - w.at).abs() <= NEAR))
}

/// Puts each sound exactly on the moment it was meant for: a quarter of a second beside it is heard.
pub fn settle(s: &Session, wishes: &mut [Wish]) -> Result<()> {
    let all = moments(s)?;
    for w in wishes {
        let away = |m: &&Moment| (m.at - w.at).abs();
        // of two moments nearly together the stronger one is meant
        let near =
            all.iter().filter(|m| away(m) <= NEAR).min_by(|a, b| (!a.strong, away(a)).partial_cmp(&(!b.strong, away(b))).unwrap_or(std::cmp::Ordering::Equal));
        if let Some(m) = near.filter(|_| !w.name.starts_with("Riser")) {
            w.at = m.at;
        }
    }
    Ok(())
}

/// What would make these sounds random or jarring. Empty: they can be shown to the user.
pub fn faults(s: &Session, wishes: &[Wish]) -> Result<Vec<String>> {
    let end = s.active_sequence().ok_or(EngineError::NoSequence)?.duration().seconds();
    let (there, all) = (sounds::all(sounds::folder(s).as_deref()), moments(s)?);
    let mut out = Vec::new();
    let mut sorted: Vec<&Wish> = wishes.iter().collect();
    sorted.sort_by(|a, b| a.at.total_cmp(&b.at));
    for w in &sorted {
        let id = format!("{:?} at {:.2} s", w.name, w.at);
        if !there.iter().any(|c| c.name.eq_ignore_ascii_case(&w.name)) {
            out.push(format!("{id}: there is no such sound; `sounds` lists them"));
        }
        if !(0.0..=end).contains(&w.at) {
            out.push(format!("{id}: the timeline is {end:.2} s long"));
            continue;
        }
        let near = all.iter().filter(|m| (m.at - w.at).abs() <= NEAR).min_by(|a, b| (a.at - w.at).abs().total_cmp(&(b.at - w.at).abs()));
        match near {
            None => out.push(format!("{id}: nothing happens in the picture there; use the times `sound_moments` gives")),
            Some(m) if m.sound.is_some() => out.push(format!("{id}: a sound is there already")),
            Some(m) if m.said.is_some() && w.level == "strong" => out.push(format!("{id}: somebody speaks there; `strong` would cover the words")),
            _ => {}
        }
        if w.why.is_empty() {
            out.push(format!("{id}: say in `why` what it goes with"));
        }
    }
    for p in sorted.windows(2) {
        // a riser ends where the hit it leads to begins
        let pair = p[0].name != p[1].name && [p[0], p[1]].iter().any(|w| w.name.starts_with("Riser"));
        if p[1].at - p[0].at < APART && !pair {
            out.push(format!("{:?} and {:?} are {:.2} s apart; keep one", p[0].name, p[1].name, p[1].at - p[0].at));
        }
        if p[0].name == p[1].name {
            out.push(format!("{:?} twice in a row ({:.2} and {:.2} s); take another or leave one out", p[0].name, p[0].at, p[1].at));
        }
    }
    let most = ((end / EACH).ceil() as usize).max(1);
    if wishes.len() > most {
        out.push(format!("{} sounds are too many for {end:.0} s; at most {most}, only for the moments that matter", wishes.len()));
    }
    Ok(out)
}

fn read_all(p: &Value) -> Vec<Wish> {
    p["sounds"].as_array().into_iter().flatten().filter_map(Wish::read).collect()
}

pub(crate) fn commands() -> Vec<CommandSpec> {
    let spec =
        |id, label, params, journal, run| CommandSpec { id, label, menu: &[], shortcut: None, params, enabled: has_seq, run, journal, named: NamedKeys::NONE };
    vec![
        spec(
            "sounds.moments",
            "Find Moments for Sound Effects",
            "{}",
            false,
            (|s, _| {
                let of = |m: &Moment| json!({"at": m.at, "what": m.what, "strong": m.strong, "said": m.said, "sound": m.sound});
                Ok(json!({"moments": moments(s)?.iter().map(of).collect::<Vec<_>>()}))
            }) as crate::commands::Run,
        ),
        spec(
            "sounds.check",
            "Check Sound Effect Placement",
            r#"{"sounds":[{"name":str,"at":seconds,"level":"soft|normal|strong"?,"why":str}]}"#,
            false,
            |s, p| Ok(json!({"faults": faults(s, &read_all(p))?})),
        ),
        spec("sounds.place", "Add Sound Effects", r#"{"sounds":[{"name":str,"at":seconds,"level":"soft|normal|strong"?}]}"#, true, |s, p| {
            let orders: Vec<_> = read_all(p).iter().map(Wish::order).collect();
            if orders.is_empty() {
                return Err(crate::commands::bad("sounds.place", "need `sounds`"));
            }
            let placed = sounds::place(s, &orders)?;
            Ok(json!({"clips": placed.iter().map(|x| json!({"clip": x.clip, "name": x.name, "from": x.from, "to": x.to})).collect::<Vec<_>>()}))
        }),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn film() -> Session {
        let mut s = Session::default();
        s.execute("file.newSequence", json!({"width": 320, "height": 180, "fps": 25})).unwrap();
        for (n, color) in ["#0000ff", "#00ff00"].iter().enumerate() {
            let item = s.execute("file.newColorMatte", json!({"color": color, "seconds": 10})).unwrap()["item"].clone();
            s.execute("timeline.place", json!({"item": item, "track": "V1", "time": n as i64 * 10 * filmcraft_time::TICKS_PER_SECOND})).unwrap();
        }
        s
    }
    fn wish(name: &str, at: f64) -> Wish {
        Wish { name: name.into(), at, level: "normal".into(), why: "the scene changes".into() }
    }

    #[test]
    fn a_sound_needs_something_in_the_picture() {
        let s = film();
        let m = moments(&s).unwrap();
        assert!(m.iter().any(|m| (m.at - 10.0).abs() < 0.01 && m.strong), "{m:?}");
        assert!(faults(&s, &[wish("Whoosh", 10.0)]).unwrap().is_empty());
        let mut beside = [wish("Whoosh", 9.8)];
        settle(&s, &mut beside).unwrap();
        assert!((beside[0].at - 10.0).abs() < 0.01, "{beside:?}");
        for bad in [
            vec![wish("Whoosh", 4.0)],
            vec![wish("Whoosh", 99.0)],
            vec![wish("Kazoo", 10.0)],
            vec![wish("Pop", 10.0), wish("Hit", 10.2)],
            vec![wish("Pop", 9.8), wish("Pop", 10.2)],
            (0..9).map(|_| wish("Pop", 10.0)).collect(),
            vec![Wish { why: String::new(), ..wish("Pop", 10.0) }],
        ] {
            assert!(!faults(&s, &bad).unwrap().is_empty(), "{bad:?}");
        }
        assert!(faults(&s, &[wish("Riser", 9.9), wish("Hit deep", 10.0)]).unwrap().is_empty(), "a build-up and its hit belong together");
    }

    #[test]
    fn a_moment_that_has_a_sound_gets_no_second() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = film();
        s.execute("file.saveAs", json!({"path": dir.path().join("a.fcproj").to_string_lossy()})).unwrap();
        s.execute("sounds.place", json!({"sounds": [{"name": "Whoosh", "at": 10.0}]})).unwrap();
        assert!(faults(&s, &[wish("Hit", 10.0)]).unwrap()[0].contains("already"));
    }
}
