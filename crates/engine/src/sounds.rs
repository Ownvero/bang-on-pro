//! Sound effects and music for the timeline: effects made by code (`filmcraft_audio_dsp::foley`),
//! the tunes that come with the app (`assets/music`), and the files in a folder of the user's own. Sounds land on the moment they belong to and are
//! set against the loudness of the speech; music is fitted to its length and steps back for speech.

use std::path::{Path, PathBuf};

use filmcraft_audio_dsp::{LoudnessMeter, foley};
use filmcraft_project::{AudioType, EssentialSound, ItemId, TrackKind};
use filmcraft_render::SourceProvider;
use filmcraft_time::Tick;
use serde_json::{Value, json};

use crate::{EngineError, Result, Session};

/// The folder of the user is followed this deep, and this many files are offered.
const DEEP: usize = 4;
const MOST: usize = 3000;
/// Only so much of a file is listened to (seconds).
const HEARD: f64 = 240.0;
const SR: u32 = 48_000;
/// How much quieter music gets while somebody speaks, dB.
const DUCK: f64 = 9.0;
/// A quiet opening of music is left out up to this long (seconds).
const OPENING: f64 = 30.0;
/// Loudness to set sounds against where nobody speaks.
const SPEECH: f64 = -16.0;

/// A sound that can be used.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    /// How it is asked for. A file of the user is named by its path inside the folder, without the extension.
    pub name: String,
    pub about: String,
    /// `None`: made by code.
    pub file: Option<PathBuf>,
    /// Comes with the app.
    pub built_in: bool,
}

/// The tunes that come with the app: the name, which is also that of the file, and what it is.
pub const TUNES: &[(&str, &str)] = &[
    ("Bright and friendly", "easy, positive background music in the style of company videos. Explainers, products, good news"),
    ("Upbeat pop", "energetic and confident, the same loudness all through, so it sits steadily under speech. Promos, fast edits"),
    ("Hopeful piano pop", "pop with piano, hopeful, a little wistful. Stories of people, brand films"),
    ("Dreamy beat", "slow hip hop beat, dreamy, a little sad; starts quietly. Reflective stories"),
    ("Lo-fi chill", "calm lo-fi hip hop, soft and dark in tone. Talking to camera, tutorials, vlogs"),
    ("Lo-fi warm", "warm, cozy lo-fi that grows. Vlogs, food, home"),
    ("Lo-fi soul", "laid-back lo-fi beat, cool; starts quietly. Interviews, style, places"),
    ("Hip hop bounce", "bass-heavy hip hop beat, playful and confident. Social clips, sport, street"),
    ("Synthwave drive", "driving electronic music, futuristic, the same energy from start to end. Technology, cars, games"),
    ("Space ambient", "soft synthesizer pads without sharp edges, futuristic, builds slowly. Technology, science, landscapes"),
    ("Dark and tense", "dark pads that build tension, with a big hit near the end. Mystery, problems, true crime"),
    ("Sad orchestra", "slow film score, sad and tender, going from nearly silent to full. For moments without speech, which would cover its quiet parts"),
];

/// Where a sound was put.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub clip: u64,
    pub name: String,
    pub from: f64,
    pub to: f64,
}

/// How loud, against the speech.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Level {
    Soft,
    #[default]
    Normal,
    Strong,
}

impl Level {
    pub fn from_name(s: Option<&str>) -> Self {
        match s {
            Some("soft") => Level::Soft,
            Some("strong") => Level::Strong,
            _ => Level::Normal,
        }
    }
    /// Loudness units under the speech.
    fn under(self) -> f64 {
        match self {
            Level::Soft => 10.0,
            Level::Normal => 5.0,
            Level::Strong => 1.0,
        }
    }
    /// The same for music while somebody speaks.
    fn music_under(self) -> f64 {
        match self {
            Level::Soft => 18.0,
            Level::Normal => 15.0,
            Level::Strong => 11.0,
        }
    }
}

fn no(e: impl Into<String>) -> EngineError {
    EngineError::Other(e.into())
}

/// Where the tunes of the app are: beside the program, in its bundle, or in `share`.
fn tunes() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let exe = exe.canonicalize().unwrap_or(exe);
    let near = exe.ancestors().skip(1).take(2).flat_map(|d| ["music", "Resources/music", "share/bang-on-pro/music"].map(|m| d.join(m)));
    let source = cfg!(debug_assertions).then(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/music"));
    near.chain(source).find(|d| TUNES.iter().any(|t| tune(d, t.0).is_file()))
}

fn tune(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.mp3"))
}

/// Every sound there is: the built-in ones, then the files in `folder`.
pub fn all(folder: Option<&Path>) -> Vec<Choice> {
    let mut out: Vec<Choice> = foley::SOUNDS.iter().map(|s| Choice { name: s.name.into(), about: s.about.into(), file: None, built_in: true }).collect();
    if let Some(dir) = tunes() {
        let there = TUNES.iter().map(|(name, about)| (name, about, tune(&dir, name))).filter(|t| t.2.is_file());
        out.extend(there.map(|(name, about, f)| Choice { name: (*name).into(), about: (*about).into(), file: Some(f), built_in: true }));
    }
    if let Some(root) = folder {
        let mut found = Vec::new();
        files(root, 0, &mut found);
        found.sort();
        for f in found {
            let inside = f.strip_prefix(root).unwrap_or(&f).with_extension("");
            let name = inside.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
            out.push(Choice { name, about: String::new(), file: Some(f), built_in: false });
        }
    }
    out
}

fn files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let (path, Ok(kind)) = (e.path(), e.file_type()) else { continue };
        // a link could lead anywhere
        if out.len() >= MOST || e.file_name().to_string_lossy().starts_with('.') || kind.is_symlink() {
            continue;
        }
        if kind.is_dir() && depth < DEEP {
            files(&path, depth + 1, out);
        } else if kind.is_file() && path.extension().is_some_and(|x| filmcraft_media::AUDIO_EXTENSIONS.iter().any(|a| x.eq_ignore_ascii_case(a))) {
            out.push(path);
        }
    }
}

/// The folder of the user, when one was chosen and is there.
pub fn folder(s: &Session) -> Option<PathBuf> {
    Some(PathBuf::from(&s.prefs.sounds_folder)).filter(|p| !p.as_os_str().is_empty() && p.is_dir())
}

fn choose(s: &Session, name: &str) -> Result<Choice> {
    let all = all(folder(s).as_deref());
    let found = all.iter().find(|c| c.name == name).or_else(|| all.iter().find(|c| c.name.eq_ignore_ascii_case(name.trim())));
    found.cloned().ok_or_else(|| no(format!("there is no sound {name:?}; `sounds` lists them")))
}

/// The project's item for a sound. Built-in ones are written beside the project first.
fn item(s: &mut Session, c: &Choice) -> Result<ItemId> {
    let path = match &c.file {
        // kept beside the project, which must not lose its music when the app is moved or replaced
        Some(f) if c.built_in => {
            let path = crate::motion_graphics::beside(s, "sounds", "Sounds")?.join(f.file_name().unwrap_or_default());
            if !path.is_file() {
                let part = path.with_extension("part");
                let copy = || {
                    path.parent().map_or(Ok(()), std::fs::create_dir_all)?;
                    // the content alone: a file of the app may be read-only
                    std::fs::write(&part, std::fs::read(f)?)?;
                    std::fs::rename(&part, &path)
                };
                copy().map_err(|e: std::io::Error| no(format!("{}: {e}", path.display())))?;
            }
            path
        }
        Some(f) => f.clone(),
        None => {
            let made = foley::SOUNDS.iter().find(|x| x.name == c.name).ok_or_else(|| no("no such sound"))?;
            let path = crate::motion_graphics::beside(s, "sounds", "Sounds")?.join(format!("{}.wav", made.name));
            if !path.is_file() {
                let x = made.make();
                let both: Vec<f32> = x.left.iter().zip(&x.right).flat_map(|(l, r)| [*l, *r]).collect();
                let wav = crate::previews::write_wav_f32(&both, foley::RATE);
                let fail = |e: std::io::Error| no(format!("{}: {e}", path.display()));
                path.parent().map_or(Ok(()), std::fs::create_dir_all).map_err(fail)?;
                std::fs::write(&path, wav).map_err(fail)?;
            }
            path
        }
    };
    let path = path.to_string_lossy().into_owned();
    let there = s.project.items.iter().find(|(id, i)| {
        matches!(i.kind, filmcraft_project::ItemKind::Media(_))
            && s.project.resolve_media(**id).is_some_and(|(_, m, _)| matches!(&m.media, filmcraft_project::MediaRef::File { path: p } if *p == path))
    });
    if let Some((id, _)) = there {
        return Ok(*id);
    }
    const BIN: &str = "Sounds";
    let bin = s.project.root.children.iter().find_map(|c| match c {
        filmcraft_project::BinEntry::Bin(b) if b.name == BIN => Some(b.id),
        _ => None,
    });
    let bin = match bin {
        Some(b) => b,
        None => s.edit("New Bin", |p, _| Ok(p.add_bin(BIN, None)))?,
    };
    crate::commands::import_streamed(s, &path, Some(bin))
}

/// What a file sounds like, as far as placing it needs.
struct Heard {
    seconds: f64,
    /// Loudness of the whole, and of its loudest moment.
    whole: f64,
    loudest: f64,
    /// Highest sample, dB.
    peak: f64,
    lands: f64,
    /// Where it has reached its usual level; 0 unless it opens clearly quieter.
    gets_going: f64,
    /// Where it has died away, which can be long before the file ends.
    over: f64,
}

fn hear(s: &Session, item: ItemId) -> Result<Heard> {
    let src = s.media.provider(s.project.clone(), s.services.clone()).source(item).ok_or_else(|| no("the sound can't be opened"))?;
    let seconds = s.project.item(item).map_or(0.0, |i| i.duration().seconds());
    if !src.info().has_audio() || seconds <= 0.0 {
        return Err(no("there is no sound in that file"));
    }
    let mut meter = LoudnessMeter::new(f64::from(SR), 2);
    // a sound shorter than the meter's window is heard with the silence around it
    let quiet = vec![0.0f32; SR as usize / 2];
    meter.process(&[&quiet, &quiet]);
    let win = SR as usize / 100;
    let mut levels: Vec<f64> = Vec::new();
    for n in 0..seconds.min(HEARD).ceil() as i64 {
        let b = src.audio(n * i64::from(SR), SR as usize, SR).map_err(|e| no(e.to_string()))?;
        let Some(l) = b.channels.first() else { break };
        let r = b.channels.get(1).unwrap_or(l);
        meter.process(&[l, r]);
        levels.extend(l.chunks(win).zip(r.chunks(win)).map(|(a, b)| a.iter().zip(b).map(|(a, b)| f64::from(a * a + b * b)).sum::<f64>()));
    }
    meter.process(&[&quiet, &quiet]);
    if meter.sample_peak() < 1e-4 {
        return Err(no("that file is silent"));
    }
    Ok(Heard {
        seconds,
        whole: meter.integrated(),
        loudest: meter.max_momentary(),
        peak: 20.0 * meter.sample_peak().max(1e-6).log10(),
        lands: lands(&levels),
        gets_going: gets_going(&levels),
        over: if seconds > HEARD { seconds } else { over(&levels).min(seconds) },
    })
}

/// The moment (seconds) that belongs on the moment in the picture, from the level of every 10 ms:
/// the top of a sound that builds up, otherwise its first hit.
fn lands(levels: &[f64]) -> f64 {
    let top = levels.iter().copied().fold(0.0, f64::max);
    let at = |share: f64| levels.iter().position(|l| *l >= top * share).unwrap_or(0) as f64 / 100.0;
    let (starts, high, peak) = (at(0.003), at(0.5), at(1.0));
    if high - starts > 0.08 { peak } else { starts }
}

/// The level of every second, and the usual one, from the level of every 10 ms.
fn each_second(levels: &[f64]) -> (Vec<f64>, f64) {
    let blocks: Vec<f64> = levels.chunks(100).map(|c| c.iter().sum::<f64>()).collect();
    let mut sorted = blocks.clone();
    sorted.sort_by(f64::total_cmp);
    let usual = sorted.get(sorted.len() / 2).copied().unwrap_or(0.0);
    (blocks, usual)
}

/// When it has died away: after the last second that is less than 16 dB under the usual level, and one more.
pub(crate) fn over(levels: &[f64]) -> f64 {
    let (blocks, usual) = each_second(levels);
    blocks.iter().rposition(|l| *l >= usual / 40.0).map_or(0.0, |n| n as f64 + 2.0)
}

/// The first moment from which three seconds are near the usual level.
pub(crate) fn gets_going(levels: &[f64]) -> f64 {
    let (blocks, usual) = each_second(levels);
    // 6 dB below
    let near = |w: &[f64]| w.iter().all(|l| *l >= usual / 4.0);
    blocks.windows(3).position(near).map_or(0.0, |n| n as f64)
}

/// How loud a clip is where it lies on the timeline, heard alone.
pub(crate) fn alone(s: &Session, clip: u64) -> Option<f64> {
    let mut q = s.active_sequence()?.clone();
    let id = filmcraft_project::ClipId(clip);
    let (from, to) = q.find_item(id).map(|(_, i)| (i.start, i.end()))?;
    q.video_tracks.iter_mut().chain(q.audio_tracks.iter_mut()).for_each(|t| t.items.retain(|i| i.id == id));
    let provider = s.media.provider(s.project.clone(), s.services.clone());
    let sr = q.settings.sample_rate.max(8000);
    let mut meter = LoudnessMeter::new(f64::from(sr), 2);
    let end = to.to_units_floor(i64::from(sr));
    let mut at = from.to_units_floor(i64::from(sr));
    let stop = end.min(at + i64::from(sr) * HEARD as i64);
    while at < stop {
        let m = filmcraft_render::audio::mix_sequence(&s.project, &q, at, (stop - at).min(i64::from(sr)) as usize, &provider);
        let l = m.channels.first()?;
        meter.process(&[l, m.channels.get(1).unwrap_or(l)]);
        at += i64::from(sr);
    }
    Some(meter.integrated()).filter(|l| l.is_finite() && *l > -60.0)
}

/// Loudness of the speech on the timeline, when there is any.
fn speech(s: &Session) -> Option<f64> {
    let heard = crate::assistant::heard_words(s);
    let q = s.active_sequence()?;
    let provider = s.media.provider(s.project.clone(), s.services.clone());
    let sr = q.settings.sample_rate.max(8000);
    let mut meter = LoudnessMeter::new(f64::from(sr), 2);
    let mut left = 60.0;
    for w in heard.chunks(8) {
        let (a, b) = (w.first()?.start, w.last()?.end);
        let seconds = (b - a).seconds().clamp(0.0, left);
        let m = filmcraft_render::audio::mix_sequence(&s.project, q, a.to_units_floor(i64::from(sr)), (seconds * f64::from(sr)) as usize, &provider);
        let l = m.channels.first()?;
        meter.process(&[l, m.channels.get(1).unwrap_or(l)]);
        left -= seconds;
        if left <= 0.0 {
            break;
        }
    }
    Some(meter.integrated()).filter(|l| l.is_finite() && *l > -50.0)
}

/// A sound track without speech on it that is free between `a` and `b`.
fn track(s: &Session, a: Tick, b: Tick) -> Value {
    let free = s.active_sequence().and_then(|q| {
        q.audio_tracks.iter().position(|t| {
            let ours = |k: &EssentialSound| k.kind != AudioType::Dialogue;
            !t.locked && !t.muted && t.items.iter().all(|i| i.essential.as_ref().is_some_and(ours) && (i.start >= b || i.end() <= a))
        })
    });
    free.map_or_else(|| json!("new"), |n| json!(format!("A{}", n + 1)))
}

/// Put sounds on the timeline: name, moment in seconds, level. Each lands on its moment. One undo step.
pub fn place(s: &mut Session, sounds: &[(String, f64, Level)]) -> Result<Vec<Placed>> {
    let end = s.active_sequence().ok_or(EngineError::NoSequence)?.duration().seconds();
    let chosen = sounds
        .iter()
        .map(|(name, at, level)| {
            if !(at.is_finite() && (0.0..=end).contains(at)) {
                return Err(no(format!("the timeline is {end:.2} s long; {at} lies outside it")));
            }
            Ok((choose(s, name)?, *at, *level))
        })
        .collect::<Result<Vec<_>>>()?;
    let speech = speech(s).unwrap_or(SPEECH);
    s.edit_group("Sound effects", |s| {
        let mut out = Vec::new();
        for (c, at, level) in chosen {
            let item = item(s, &c)?;
            let h = hear(s, item)?;
            // the start is left out when it would lie before the timeline
            let (from, skip) = if at >= h.lands { (at - h.lands, 0.0) } else { (0.0, h.lands - at) };
            let long = (h.seconds - skip).min(end - from);
            if long < 0.04 {
                return Err(no(format!("{:?} does not fit at {at:.2} s: the timeline ends there", c.name)));
            }
            let gain = (speech - level.under() - h.loudest).min(-2.0 - h.peak);
            out.push(put(s, &c.name, item, AudioType::Sfx, (from, long, skip), gain)?);
        }
        Ok(out)
    })
}

/// Lay music under the timeline between two moments (seconds). It is refitted to that length where
/// it can be, fades at both ends, and gets quieter while someone speaks. One undo step.
pub fn music(s: &mut Session, name: &str, from: f64, to: Option<f64>, level: Level) -> Result<(Placed, String)> {
    let end = s.active_sequence().ok_or(EngineError::NoSequence)?.duration().seconds();
    let to = to.unwrap_or(end).min(end);
    if !(from.is_finite() && from >= 0.0 && to - from >= 1.0) {
        return Err(no(format!("music needs at least a second; the timeline is {end:.2} s long")));
    }
    let c = choose(s, name)?;
    let talk = speech(s);
    s.edit_group("Music", |s| {
        let item = item(s, &c)?;
        let h = hear(s, item)?;
        if h.seconds < 3.0 {
            return Err(no(format!("{:?} is only {:.1} s long: that is a sound effect, not music", c.name, h.seconds)));
        }
        let want = to - from;
        // a quiet opening would hardly be heard under speech, but a short tune is needed whole
        let skip = if h.gets_going <= OPENING && h.over - h.gets_going >= want { h.gets_going } else { 0.0 };
        let (long, most) = (h.over - skip, -2.0 - h.peak);
        let aim = match talk {
            Some(t) => t - level.music_under() + DUCK,
            None => SPEECH - level.under(),
        };
        let gain = (aim - h.whole).min(most);
        // the whole of it first, so that refitting can choose among all its bars and keep its ending
        let mut p = put(s, &c.name, item, AudioType::Music, (from, long, skip), gain)?;
        let mut said = String::new();
        if (long - want).abs() > 0.5 {
            // refitting needs the whole tune in the clip, and a beat to cut on
            // with a single joint it can work where the usual number finds no place
            let refit = s
                .execute("clip.remix", json!({"clip": p.clip, "seconds": want}))
                .or_else(|_| s.execute("clip.remix", json!({"clip": p.clip, "seconds": want, "segments": 0, "variations": 100})));
            match refit {
                Ok(_) => said = format!("refitted from {:.0} s to the length", h.seconds),
                Err(_) if long > want => said = "cut off at the end, with a fade".into(),
                Err(_) => said = format!("only {:.0} s long and it can't be refitted, so it ENDS EARLY, which sounds like a mistake. Take it out again with timeline.delete, or end it where the subject changes", h.seconds),
            }
        }
        let clip = filmcraft_project::ClipId(p.clip);
        let stop = Tick::from_seconds_f64(to);
        if let Some((_, i)) = s.active_sequence().and_then(|q| q.find_item(clip)) {
            let over = i.end() - stop;
            if over > Tick::ZERO {
                s.execute("timeline.trim", json!({"clip": p.clip, "edge": "out", "delta": -over.0}))?;
            }
        }
        // the part that is used can be quieter than the whole
        if let Some(heard) = alone(s, p.clip) {
            s.edit_sequence("Music", move |q, _, _| {
                if let Some((_, i)) = q.find_item_mut(clip) {
                    i.gain_db = (i.gain_db + aim - heard).min(most).clamp(-60.0, 24.0);
                }
                Ok(())
            })?;
        }
        if talk.is_some() {
            s.execute("essentialSound.generateDucking", json!({"clips": [p.clip]}))?;
            said = format!("{said}{}quieter while someone speaks", if said.is_empty() { "" } else { ", " });
        }
        let rate = s.sequence_rate();
        for (edge, seconds) in [("in", if from < 0.1 { 0.15 } else { 0.8 }), ("out", 1.5f64.min(want / 4.0))] {
            let frames = rate.frame_at(Tick::from_seconds_f64(seconds)).max(1);
            s.execute("sequence.applyAudioTransition", json!({"clip": p.clip, "edge": edge, "frames": frames}))?;
        }
        if let Some((_, i)) = s.active_sequence().and_then(|q| q.find_item(clip)) {
            (p.from, p.to) = (i.start.seconds(), i.end().seconds());
        }
        Ok((p, said))
    })
}

fn put(s: &mut Session, name: &str, item: ItemId, kind: AudioType, (from, long, skip): (f64, f64, f64), gain: f64) -> Result<Placed> {
    let rate = s.sequence_rate();
    let start = rate.snap_nearest(Tick::from_seconds_f64(from));
    // at least a frame, and the whole of a very short sound
    let length = Tick::from_seconds_f64(long).max(rate.frame_duration());
    let length = rate.snap_nearest(length + Tick(rate.frame_duration().0 / 2)).max(rate.frame_duration());
    let track = track(s, start, start + length);
    let selection = s.state.selection.clone();
    let r = s.execute(
        "timeline.place",
        json!({"item": item.0, "video": false, "audioTrack": track, "time": start.0, "duration": length.0, "sourceIn": Tick::from_seconds_f64(skip).0}),
    )?;
    s.state.selection = selection;
    let q = s.active_sequence().ok_or(EngineError::NoSequence)?;
    let on = |n: &u64| q.find_item(filmcraft_project::ClipId(*n)).is_some_and(|(t, _)| q.track(t).is_some_and(|t| t.kind == TrackKind::Audio));
    let clip = r["clips"].as_array().into_iter().flatten().filter_map(Value::as_u64).find(on).ok_or_else(|| no("the sound found no place on the timeline"))?;
    s.edit_sequence("Sound", move |q, _, _| {
        if let Some((_, i)) = q.find_item_mut(filmcraft_project::ClipId(clip)) {
            i.gain_db = gain.clamp(-60.0, 24.0);
            let mut e = EssentialSound::new(kind);
            e.ducking.against_untyped = true;
            e.ducking.reduce_db = -DUCK;
            e.ducking.fade_s = 0.4;
            i.essential = Some(e);
        }
        Ok(())
    })?;
    Ok(Placed { clip, name: name.into(), from: start.seconds(), to: (start + length).seconds() })
}
