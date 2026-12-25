//! A finished video the user likes, studied so that the assistant can edit in its style: where it
//! cuts, how it zooms, how fast it talks, what its sound and colours are like. The open timeline is
//! measured the same way ([`of_timeline`]), so the two can be compared in numbers.
//!
//! The reference is opened in a session of its own on a thread of its own. It never becomes part of
//! the user's project, and nothing of it is written anywhere.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::json;

use filmcraft_project::{ItemId, ItemKind, Project};
use filmcraft_render::scene::{SceneDetector, SceneOptions};
use filmcraft_render::{Image, RenderOptions, SourceProvider};
use filmcraft_time::Tick;

use crate::{Result, Session, motion_graphics as motion};

/// No more than this much of a video is studied.
const LONGEST: f64 = 600.0;
/// Frames two cuts are apart at least.
const APART: usize = 4;
const DECODE_SIDE: f64 = 256.0;
/// Longest side of the grey pictures zooms are measured on.
const SMALL: usize = 64;
/// Longest side of a picture on the overview, and how many are on a sheet and in all.
const CELL: usize = 300;
const PER_SHEET: usize = 12;
const CELLS: usize = 36;
const LISTED: usize = 90;
/// A silence between two words that is heard as a pause.
const PAUSE: f64 = 0.3;

/// How one shot follows the one before.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Follows {
    /// Another picture.
    New,
    /// The same picture, this much larger (1.2 = punched in by 20%).
    Same(f64),
}

#[derive(Clone, Debug)]
pub struct Shot {
    pub from: f64,
    pub to: f64,
    /// `None` for the first.
    pub follows: Option<Follows>,
    /// How much the picture grows from its start to its end, when that can be told.
    pub grows: Option<f64>,
}

/// What was measured of a video.
#[derive(Clone, Debug, Default)]
pub struct Study {
    /// Seconds in all; `studied` of them were looked at.
    pub seconds: f64,
    pub studied: f64,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub shots: Vec<Shot>,
    /// Start, end, word. Empty with `unheard` set when nobody could listen.
    pub words: Vec<(f64, f64, String)>,
    pub unheard: Option<String>,
    /// Integrated loudness, LUFS.
    pub loudness: Option<f64>,
    /// How far the sound in pauses lies under the speech, dB.
    pub bed: Option<f64>,
    /// Tempo, and the share of cuts on a beat with the share chance would give.
    pub beat: Option<(f64, f64, f64)>,
    /// Brightness, contrast, saturation (0..1) and warmth (-1 blue .. 1 orange).
    pub colour: [f64; 4],
    /// Overview pictures (PNG), with the times on each.
    pub sheets: Vec<(Vec<u8>, String)>,
}

type Frames = std::result::Result<Vec<Vec<u8>>, String>;

/// A reference being studied, and afterwards looked at.
pub struct Reference {
    pub path: String,
    pub name: String,
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
    looks: Mutex<Sender<(Vec<f64>, Sender<Frames>)>>,
}

#[derive(Default)]
struct State {
    doing: &'static str,
    done: Option<std::result::Result<Arc<Study>, String>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Drop for Reference {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Reference {
    /// Starts studying the video at `path`. `wake` is called when [`Reference::study`] has an answer.
    pub fn open(s: &Session, path: &str, wake: impl Fn() + Send + 'static) -> Reference {
        let name = Path::new(path).file_name().map_or_else(|| path.to_string(), |n| n.to_string_lossy().into_owned());
        let (looks, asked) = channel::<(Vec<f64>, Sender<Frames>)>();
        let r = Reference { path: path.into(), name, state: Arc::default(), stop: Arc::default(), looks: Mutex::new(looks) };
        lock(&r.state).doing = "Watching it";
        let (state, stop, path) = (r.state.clone(), r.stop.clone(), path.to_string());
        let (services, prefs, transcriber) = (s.services.clone(), s.prefs.clone(), s.transcriber.clone());
        let run = move || {
            let mut own = Session { services, prefs, transcriber, ..Default::default() };
            let opened = open(&mut own, &path).map_err(|e| e.to_string());
            let doing = |what| lock(&state).doing = what;
            let done = opened.and_then(|()| study(&mut own, &stop, &doing));
            let ok = done.is_ok();
            lock(&state).done = Some(done.map(Arc::new));
            wake();
            while ok && let Ok((times, reply)) = asked.recv() {
                let _ = reply.send(frames(&own, &times));
                wake();
            }
        };
        if let Err(e) = std::thread::Builder::new().name("assistant-reference".into()).spawn(run) {
            lock(&r.state).done = Some(Err(e.to_string()));
        }
        r
    }
    pub fn doing(&self) -> &'static str {
        lock(&self.state).doing
    }
    pub fn study(&self) -> Option<std::result::Result<Arc<Study>, String>> {
        lock(&self.state).done.clone()
    }
    /// Ask for frames (PNG) at these seconds.
    pub fn look(&self, times: Vec<f64>) -> Receiver<Frames> {
        let (tx, rx) = channel();
        let _ = lock(&self.looks).send((times, tx));
        rx
    }
}

fn open(s: &mut Session, path: &str) -> Result<()> {
    const NOT: &str = "that file is not a video this app can open";
    s.execute("file.import", json!({"paths": [path]}))?;
    let item = s.project.items.values().find(|i| matches!(i.kind, ItemKind::Media(_))).map(|i| i.id).ok_or_else(|| no(NOT))?;
    if s.source(item).is_none_or(|m| m.info().video.is_none()) {
        return Err(no(NOT));
    }
    s.execute("file.newSequenceFromClip", json!({"items": [item.0]}))?;
    Ok(())
}

fn no(e: impl Into<String>) -> crate::EngineError {
    crate::EngineError::Other(e.into())
}

const STOPPED: &str = "Stopped.";

fn study(s: &mut Session, stop: &AtomicBool, doing: &dyn Fn(&'static str)) -> std::result::Result<Study, String> {
    let (id, q) = s.state.active_sequence.zip(s.active_sequence()).ok_or("it could not be opened")?;
    let clip = q.video_tracks.iter().flat_map(|t| &t.items).next().ok_or("there is no picture in it")?;
    let (item, rate, length) = (clip.item, q.settings.frame_rate, q.duration().seconds());
    let media = s.source(item).ok_or("it could not be opened")?;
    let wide = media.info().video.as_ref().map_or(1920, |v| v.width.max(v.height)).max(1);
    let scale = (DECODE_SIDE / f64::from(wide)).min(1.0) as f32;
    // 60 frames a second say no more about cuts than 30
    let step = if rate.as_f64() > 35.0 { 2 } else { 1 };
    let last = rate.frame_at(Tick::from_seconds_f64(length.min(LONGEST)));
    let (mut found, mut small, mut at) = (SceneDetector::new(), Vec::new(), Vec::new());
    for n in (0..last).step_by(step) {
        if stop.load(Ordering::Relaxed) {
            return Err(STOPPED.into());
        }
        let t = rate.tick_of(n);
        let f = media.video_frame(filmcraft_media::FrameRequest { time: clip.source_time_at(t), scale }).map_err(|e| e.to_string())?;
        let (px, w, h) = (f.to_rgba8(), f.width as usize, f.height as usize);
        found.push_rgba(&px, w, h);
        small.push(Small::of(&px, w, h));
        at.push(t.seconds());
    }
    if at.is_empty() {
        return Err("there is no picture in it".into());
    }
    // jumps within a picture are named first: those are on the very frame
    let mut edges = jumps(&small);
    for c in found.cuts(&SceneOptions { min_shot_frames: APART, ..Default::default() }) {
        if edges.iter().all(|e| e.abs_diff(c) >= APART) {
            edges.push(c);
        }
    }
    edges.push(0);
    edges.sort_unstable();
    edges.dedup();
    edges.push(at.len());
    let end = length.min(LONGEST);
    let mut shots: Vec<Shot> = Vec::new();
    for w in edges.windows(2) {
        let (a, b) = (w[0], w[1]);
        let follows = (a > 0).then(|| small[a].against(&small[a - 1]).map_or(Follows::New, Follows::Same));
        let grows = small[b - 1].against(&small[a]);
        shots.push(Shot { from: at[a], to: at.get(b).copied().unwrap_or(end), follows, grows });
    }
    drop(small);

    doing("Listening to it");
    let unheard = if s.active_sequence().is_none_or(|q| q.audio_tracks.iter().all(|t| t.items.is_empty())) {
        Some("it has no sound".to_string())
    } else {
        s.execute("transcript.generate", json!({"items": [item.0]})).err().map(|e| e.to_string())
    };
    if stop.load(Ordering::Relaxed) {
        return Err(STOPPED.into());
    }
    doing("Looking at its style");
    let provider = s.media.provider(s.project.clone(), s.services.clone());
    let words = words_of(s);
    let mut study = rest(&s.project, id, &provider, shots, words, stop)?;
    study.unheard = unheard.filter(|_| study.words.is_empty());
    study.sheets = sheets(&s.project, id, &provider, &study.shots)?;
    Ok(study)
}

fn words_of(s: &Session) -> Vec<(f64, f64, String)> {
    crate::assistant::heard_words(s).into_iter().map(|w| (w.start.seconds(), w.end.seconds(), w.text.trim().to_string())).collect()
}

/// Measures the open timeline on a thread of its own.
pub fn of_timeline(s: &Session) -> Result<Receiver<std::result::Result<Study, String>>> {
    let id = s.state.active_sequence.ok_or(crate::EngineError::NoSequence)?;
    let q = s.active_sequence().ok_or(crate::EngineError::NoSequence)?;
    let end = q.duration().seconds().min(LONGEST);
    if end <= 0.0 {
        return Err(no("the timeline is empty"));
    }
    // a change of footage is a cut; a title or graphic coming in is not
    let footage = |i: &&filmcraft_project::TrackItem| {
        i.enabled
            && motion::shown(&s.project, i.item).is_none()
            && (s.project.item(i.item).is_some_and(|x| x.as_sequence().is_some())
                || s.project.resolve_media(i.item).is_some_and(|m| matches!(m.1.media, filmcraft_project::MediaRef::File { .. })))
    };
    let mut cuts: Vec<f64> = vec![0.0];
    cuts.extend(q.video_tracks.iter().filter(|t| !t.muted).flat_map(|t| &t.items).filter(footage).flat_map(|i| [i.start.seconds(), i.end().seconds()]));
    cuts.retain(|t| *t < end - 0.04);
    cuts.sort_by(f64::total_cmp);
    cuts.dedup_by(|b, a| *b - *a < 0.04);
    let (project, words) = (s.project.clone(), words_of(s));
    let provider = s.media.provider(project.clone(), s.services.clone());
    let frame = q.settings.frame_rate.frame_duration().seconds();
    let (tx, rx) = channel();
    let run = move || {
        let side = DECODE_SIDE as f32 / project.sequence(id).map_or(1920, |q| q.settings.width.max(q.settings.height)).max(1) as f32;
        let look = |t: f64| {
            let i = render(&project, id, &provider, t, side, false);
            Small::of(&i.over_black_rgba8(), i.w, i.h)
        };
        let mut shots: Vec<Shot> = Vec::new();
        let mut before: Option<Small> = None;
        for (n, from) in cuts.iter().enumerate() {
            let to = cuts.get(n + 1).copied().unwrap_or(end);
            let (a, b) = (look(from + frame * 0.5), look((to - frame * 1.5).max(*from)));
            let follows = before.as_ref().map(|x| a.against(x).map_or(Follows::New, Follows::Same));
            shots.push(Shot { from: *from, to, follows, grows: b.against(&a) });
            before = Some(b);
        }
        let _ = tx.send(rest(&project, id, &provider, shots, words, &AtomicBool::new(false)));
    };
    std::thread::Builder::new().name("assistant-measure".into()).spawn(run).map_err(|e| no(e.to_string()))?;
    Ok(rx)
}

fn render(p: &Project, id: ItemId, media: &dyn SourceProvider, t: f64, scale: f32, captions: bool) -> Image {
    let opts = RenderOptions { scale: scale.min(1.0), captions, ..Default::default() };
    filmcraft_render::render_sequence(p, id, Tick::from_seconds_f64(t), opts, media)
}

/// Everything but the shots themselves.
fn rest(
    p: &Project,
    id: ItemId,
    media: &dyn SourceProvider,
    shots: Vec<Shot>,
    words: Vec<(f64, f64, String)>,
    stop: &AtomicBool,
) -> std::result::Result<Study, String> {
    let q = p.sequence(id).ok_or("the sequence is gone")?;
    let (width, height) = (q.settings.width, q.settings.height);
    let seconds = q.duration().seconds();
    let studied = seconds.min(LONGEST);
    let mut out = Study { seconds, studied, width, height, fps: q.settings.frame_rate.as_f64(), ..Default::default() };

    let side = SMALL as f32 / width.max(height).max(1) as f32;
    let picks = every(shots.len(), 40);
    let mut sum = [0.0; 4];
    for n in &picks {
        let i = render(p, id, media, (shots[*n].from + shots[*n].to) / 2.0, side, false);
        for (s, c) in sum.iter_mut().zip(colour(&i.over_black_rgba8())) {
            *s += c / picks.len() as f64;
        }
    }
    out.colour = sum;

    // the sound, a second at a time: loudness, its level 20 times a second, and the whole for the beat
    let sr = q.settings.sample_rate.max(8000);
    let mut meter = filmcraft_audio_dsp::LoudnessMeter::new(f64::from(sr), 2);
    let (mut levels, mut mono) = (Vec::new(), Vec::new());
    for s in 0..studied.ceil() as i64 {
        if stop.load(Ordering::Relaxed) {
            return Err(STOPPED.into());
        }
        let b = filmcraft_render::audio::mix_sequence(p, q, s * i64::from(sr), sr as usize, media);
        let (l, r) = (&b.channels[0], b.channels.get(1).unwrap_or(&b.channels[0]));
        meter.process(&[l, r]);
        let m: Vec<f32> = l.iter().zip(r).map(|(a, b)| 0.5 * (a + b)).collect();
        for w in m.chunks(sr as usize / 20) {
            levels.push(10.0 * (w.iter().map(|x| f64::from(*x) * f64::from(*x)).sum::<f64>() / w.len().max(1) as f64 + 1e-10).log10());
        }
        mono.extend(m);
    }
    out.loudness = Some(meter.integrated()).filter(|l| l.is_finite() && *l > -60.0);
    let level = |spans: &mut dyn Iterator<Item = (f64, f64)>| {
        let mut v: Vec<f64> =
            spans.flat_map(|(a, b)| ((a * 20.0).ceil() as usize)..((b * 20.0).floor().max(0.0) as usize)).filter_map(|n| levels.get(n).copied()).collect();
        (v.len() >= 4).then(|| median(&mut v))
    };
    let talk = level(&mut words.iter().map(|w| (w.0, w.1)));
    let gaps: Vec<(f64, f64)> = words.windows(2).map(|w| (w[0].1 + 0.1, w[1].0 - 0.1)).filter(|g| g.1 - g.0 > 0.1).collect();
    let between = level(&mut gaps.into_iter());
    out.bed = talk.zip(between).map(|(t, b)| t - b);
    // speech alone has a "beat" too, which says nothing
    let music = out.loudness.is_some() && (words.len() < 5 || out.bed.is_some_and(|b| b < 25.0));
    if music && let Ok(a) = filmcraft_audio_dsp::remix::analyze(&[&mono], sr) {
        const NEAR: f64 = 0.07;
        let lead = filmcraft_audio_dsp::remix::beat_lead(sr);
        let beats: Vec<f64> = a.beats.iter().map(|b| (b + lead) as f64 / f64::from(sr)).collect();
        let cuts: Vec<f64> = shots.iter().skip(1).map(|s| s.from).collect();
        if cuts.len() >= 4 {
            let on = cuts.iter().filter(|c| beats.iter().any(|b| (b - **c).abs() <= NEAR)).count();
            out.beat = Some((a.bpm, on as f64 / cuts.len() as f64, (2.0 * NEAR * a.bpm / 60.0).min(1.0)));
        } else {
            out.beat = Some((a.bpm, 0.0, 1.0));
        }
    }
    (out.shots, out.words) = (shots, words);
    Ok(out)
}

/// At most `most` numbers below `n`, spread evenly.
fn every(n: usize, most: usize) -> Vec<usize> {
    let k = n.min(most);
    (0..k).map(|i| if k < 2 { 0 } else { i * (n - 1) / (k - 1) }).collect()
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or_default()
}

fn colour(px: &[u8]) -> [f64; 4] {
    let (mut y, mut yy, mut sat, mut warm) = (0.0, 0.0, 0.0, 0.0);
    let px = px.as_chunks::<4>().0;
    for p in px {
        let [r, g, b] = [p[0], p[1], p[2]].map(|c| f64::from(c) / 255.0);
        let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
        y += l;
        yy += l * l;
        sat += if hi > 0.0 { (hi - lo) / hi } else { 0.0 };
        warm += r - b;
    }
    let n = px.len().max(1) as f64;
    [y / n, (yy / n - (y / n).powi(2)).max(0.0).sqrt(), sat / n, warm / n]
}

/// The frames a new shot starts on, also when it shows the same person a moment later: there the
/// picture jumps for one frame, where fast movement goes on for several. Tried on edits whose cuts
/// were known: 45 of 47 found, none made up.
fn jumps(frames: &[Small]) -> Vec<usize> {
    const AROUND: usize = 8;
    let mut d = vec![0.0f32];
    d.extend(frames.windows(2).map(|w| w[1].moved(&w[0])));
    let jump = |i: usize| {
        let mut near: Vec<f32> = (i.saturating_sub(AROUND).max(1)..(i + AROUND + 1).min(d.len())).filter(|j| *j != i).map(|j| d[j]).collect();
        near.sort_by(f32::total_cmp);
        let usual = near.get(near.len() / 2).copied().unwrap_or_default();
        d[i] > 4.0 && d[i] > 2.0 * (usual + 0.3) && d[i] > 1.5 * (d[i - 1].max(d[i + 1]) + 0.3)
    };
    let mut out: Vec<usize> = Vec::new();
    for i in 2..d.len().saturating_sub(1) {
        if jump(i) && out.last().is_none_or(|l| i - l >= APART) {
            out.push(i);
        }
    }
    out
}

/// A small grey picture, and the average colour it had.
struct Small {
    rgb: [f64; 3],
    w: usize,
    h: usize,
    px: Vec<f32>,
}

impl Small {
    fn of(rgba: &[u8], w: usize, h: usize) -> Small {
        let k = (SMALL as f64 / w.max(h).max(1) as f64).min(1.0);
        let (sw, sh) = (((w as f64 * k) as usize).max(1), ((h as f64 * k) as usize).max(1));
        let mut px = Vec::with_capacity(sw * sh);
        for y in 0..sh {
            let rows = y * h / sh..((y + 1) * h / sh).max(y * h / sh + 1);
            for x in 0..sw {
                let cols = x * w / sw..((x + 1) * w / sw).max(x * w / sw + 1);
                let (mut sum, mut n) = (0u32, 0u32);
                for yy in rows.clone() {
                    for p in rgba[(yy * w + cols.start) * 4..(yy * w + cols.end) * 4].as_chunks::<4>().0 {
                        sum += 2 * u32::from(p[0]) + 5 * u32::from(p[1]) + u32::from(p[2]);
                        n += 8;
                    }
                }
                px.push(sum as f32 / n.max(1) as f32);
            }
        }
        let all = rgba.as_chunks::<4>().0;
        let mut rgb = [0.0; 3];
        for p in all {
            rgb.iter_mut().zip(p).for_each(|(sum, c)| *sum += f64::from(*c) / all.len() as f64);
        }
        Small { rgb, w: sw, h: sh, px }
    }

    fn at(&self, x: f32, y: f32) -> Option<f32> {
        if x < 0.0 || y < 0.0 || x > (self.w - 1) as f32 || y > (self.h - 1) as f32 {
            return None;
        }
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let p = |x: usize, y: usize| self.px[y * self.w + x];
        Some((p(x0, y0) * (1.0 - fx) + p(x1, y0) * fx) * (1.0 - fy) + (p(x0, y1) * (1.0 - fx) + p(x1, y1) * fx) * fy)
    }

    /// How different it is from the frame `before`, leaving out that the camera moved (0 to 255).
    fn moved(&self, before: &Small) -> f32 {
        const BY: isize = 3;
        let (w, h) = (self.w as isize, self.h as isize);
        let mut best = f32::MAX;
        for dy in -BY..=BY {
            for dx in -BY..=BY {
                let (mut sum, mut n) = (0.0f32, 0.0f32);
                for y in dy.max(0)..h + dy.min(0) {
                    let (from, to) = (dx.max(0), w + dx.min(0));
                    if from >= to {
                        continue;
                    }
                    let a = &self.px[(y * w + from) as usize..(y * w + to) as usize];
                    let b = &before.px[((y - dy) * w + from - dx) as usize..((y - dy) * w + to - dx) as usize];
                    sum += a.iter().zip(b).map(|(a, b)| (a - b).abs()).sum::<f32>();
                    n += a.len() as f32;
                }
                if n > 0.0 {
                    best = best.min(sum / n);
                }
            }
        }
        if best == f32::MAX { 0.0 } else { best }
    }

    /// How alike `self` is to `from` enlarged by `zoom` and moved, -1 to 1.
    fn alike(&self, from: &Small, zoom: f32, dx: f32, dy: f32, step: usize) -> f64 {
        let (cx, cy) = ((self.w - 1) as f32 / 2.0, (self.h - 1) as f32 / 2.0);
        let (mut n, mut a, mut b, mut aa, mut bb, mut ab) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        for y in (0..self.h).step_by(step) {
            for x in (0..self.w).step_by(step) {
                let Some(q) = from.at(cx + (x as f32 - cx - dx) / zoom, cy + (y as f32 - cy - dy) / zoom) else { continue };
                let (p, q) = (f64::from(self.px[y * self.w + x]), f64::from(q));
                n += 1.0;
                a += p;
                b += q;
                aa += p * p;
                bb += q * q;
                ab += p * q;
            }
        }
        let all = (self.w.div_ceil(step) * self.h.div_ceil(step)) as f64;
        let (va, vb) = (aa - a * a / n, bb - b * b / n);
        if n < 0.3 * all || va < n * 4.0 || vb < n * 4.0 { -1.0 } else { (ab - a * b / n) / (va * vb).sqrt() }
    }

    /// When both show the same scene: how much larger it is here than in `from`.
    fn against(&self, from: &Small) -> Option<f64> {
        const SAME: f64 = 0.82;
        // shapes alone can be alike by chance
        const COLOUR: f64 = 24.0;
        let other_colour = self.rgb.iter().zip(from.rgb).any(|(a, b)| (a - b).abs() > COLOUR);
        if other_colour || (self.w, self.h) != (from.w, from.h) {
            return None;
        }
        let mut best = (self.alike(from, 1.0, 0.0, 0.0, 1), 1.0f32, 0.0f32, 0.0f32);
        let still = best.0;
        for z in -9..=9 {
            let zoom = 1.06f32.powi(z);
            for dy in -5..=5 {
                for dx in -5..=5 {
                    let (dx, dy) = (dx as f32 * 2.5, dy as f32 * 2.5);
                    let a = self.alike(from, zoom, dx, dy, 2);
                    if a > best.0 {
                        best = (a, zoom, dx, dy);
                    }
                }
            }
        }
        let (mut size, mut move_by) = (0.03, 1.2);
        for _ in 0..4 {
            let (_, z, x, y) = best;
            for dz in -1..=1 {
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        let c = (z * (1.0 + dz as f32 * size), x + dx as f32 * move_by, y + dy as f32 * move_by);
                        let a = self.alike(from, c.0, c.1, c.2, 1);
                        if a > best.0 {
                            best = (a, c.0, c.1, c.2);
                        }
                    }
                }
            }
            size /= 2.0;
            move_by /= 2.0;
        }
        if best.0 < SAME {
            return None;
        }
        // a gain this small is someone moving, not the picture
        Some(if best.0 - still < 0.01 { 1.0 } else { f64::from(best.1) })
    }
}

/// One frame from the middle of (up to 36) shots, on sheets.
fn sheets(p: &Project, id: ItemId, media: &dyn SourceProvider, shots: &[Shot]) -> std::result::Result<Vec<(Vec<u8>, String)>, String> {
    let mut times: Vec<f64> = every(shots.len(), CELLS).into_iter().map(|n| (shots[n].from + shots[n].to) / 2.0).collect();
    // a video of few, long shots is seen through its length
    if times.len() < PER_SHEET {
        let end = shots.last().map_or(0.0, |s| s.to);
        times = (0..PER_SHEET).map(|n| end * (n as f64 + 0.5) / PER_SHEET as f64).collect();
    }
    sheets_at(p, id, media, &times)
}

/// Frames at `times` (seconds) on sheets (PNG), each with the times on it, row by row.
pub(crate) fn sheets_at(p: &Project, id: ItemId, media: &dyn SourceProvider, times: &[f64]) -> std::result::Result<Vec<(Vec<u8>, String)>, String> {
    let q = p.sequence(id).ok_or("the sequence is gone")?;
    let (w, h) = (q.settings.width.max(1) as usize, q.settings.height.max(1) as usize);
    let scale = CELL as f32 / w.max(h) as f32;
    let cols = if h > w { 6 } else { 4 };
    let mut out = Vec::new();
    for part in times.chunks(PER_SHEET) {
        let cells: Vec<Image> = part.iter().map(|t| render(p, id, media, *t, scale, true)).collect();
        let (cw, ch) = (cells[0].w, cells[0].h);
        let (sw, sh) = (cols * (cw + 4), part.len().div_ceil(cols) * (ch + 4));
        let mut px = [40, 40, 40, 255].repeat(sw * sh);
        for (n, c) in cells.iter().enumerate() {
            let (x, y) = (n % cols * (cw + 4), n / cols * (ch + 4));
            for (row, line) in c.over_black_rgba8().chunks_exact(cw * 4).enumerate().take(ch) {
                px[((y + row) * sw + x) * 4..][..cw * 4].copy_from_slice(line);
            }
        }
        let label: Vec<String> = part.chunks(cols).map(|r| r.iter().map(|t| format!("{t:.1}")).collect::<Vec<_>>().join(" ")).collect();
        out.push((filmcraft_export::encode_png(px, sw as u32, sh as u32).map_err(|e| e.to_string())?, label.join(" / ")));
    }
    Ok(out)
}

fn frames(s: &Session, times: &[f64]) -> Frames {
    let (id, q) = s.state.active_sequence.zip(s.active_sequence()).ok_or("the reference could not be opened")?;
    let end = q.duration().seconds();
    let scale = 768.0 / q.settings.width.max(q.settings.height).max(1) as f32;
    let media = s.media.provider(s.project.clone(), s.services.clone());
    let one = |t: &f64| {
        if !(0.0..end).contains(t) {
            return Err(format!("the reference is {end:.1} s long"));
        }
        let i = render(&s.project, id, &media, *t, scale, true);
        filmcraft_export::encode_png(i.over_black_rgba8(), i.w as u32, i.h as u32).map_err(|e| e.to_string())
    };
    times.iter().map(one).collect()
}

impl Study {
    /// The numbers, a line each: what it is, and how it reads.
    fn lines(&self) -> Vec<(&'static str, String)> {
        let mut out = Vec::new();
        let pct = |x: f64| format!("{:.0}%", x * 100.0);
        out.push(("Length", format!("{:.1} s, {}x{}", self.seconds, self.width, self.height)));
        let mut d: Vec<f64> = self.shots.iter().map(|s| s.to - s.from).collect();
        let n = d.len();
        let mid = median(&mut d);
        out.push(("Shots", format!("{n}, {:.1} cuts a minute", (n.saturating_sub(1)) as f64 * 60.0 / self.studied.max(1.0))));
        out.push(("Shot length", format!("typical {mid:.1} s, shortest {:.1} s, longest {:.1} s", d.first().unwrap_or(&0.0), d.last().unwrap_or(&0.0))));
        let early = |a: f64, b: f64| self.shots.iter().skip(1).filter(|s| s.from >= a && s.from < b).count();
        out.push(("Cuts in the first 5 s / next 10 s", format!("{} / {}", early(0.0, 5.0), early(5.0, 15.0))));
        let kinds = |f: &dyn Fn(Follows) -> bool| self.shots.iter().filter_map(|s| s.follows).filter(|k| f(*k)).count();
        out.push((
            "Cuts to another picture / same picture / punch in / punch out",
            format!(
                "{} / {} / {} / {}",
                kinds(&|k| k == Follows::New),
                kinds(&|k| matches!(k, Follows::Same(z) if (0.95..1.06).contains(&z))),
                kinds(&|k| matches!(k, Follows::Same(z) if z >= 1.06)),
                kinds(&|k| matches!(k, Follows::Same(z) if z < 0.95))
            ),
        ));
        let slow = self.shots.iter().filter(|s| s.to - s.from > 0.8 && s.grows.is_some_and(|g| !(0.97..1.03).contains(&g))).count();
        out.push(("Shots that zoom while they run", slow.to_string()));
        if self.words.len() >= 5 {
            let mut gaps: Vec<f64> = self.words.windows(2).map(|w| w[1].0 - w[0].1).filter(|g| *g >= PAUSE).collect();
            let span = self.words.last().map_or(0.0, |l| l.1) - self.words[0].0;
            out.push(("Speech", format!("{:.0} words a minute, first word at {:.1} s", self.words.len() as f64 * 60.0 / span.max(1.0), self.words[0].0)));
            let count = gaps.len();
            let typical = median(&mut gaps);
            out.push((
                "Pauses of 0.3 s and more",
                if count == 0 { "none".into() } else { format!("{count}, typical {typical:.2} s, longest {:.2} s", gaps[count - 1]) },
            ));
            let cuts: Vec<f64> = self.shots.iter().skip(1).map(|s| s.from).collect();
            let inside = cuts.iter().filter(|c| self.words.iter().any(|w| **c > w.0 + 0.08 && **c < w.1 - 0.08)).count();
            if !cuts.is_empty() {
                out.push(("Cuts in the middle of a word", format!("{inside} of {}", cuts.len())));
            }
        } else {
            out.push(("Speech", self.unheard.clone().map_or("hardly any".into(), |u| format!("not heard: {u}"))));
        }
        out.push(("Loudness", self.loudness.map_or("silent".into(), |l| format!("{l:.0} LUFS"))));
        if let Some(b) = self.bed {
            let what = if b < 25.0 { "there is music or a noisy place under the speech" } else { "nothing audible under the speech" };
            out.push(("Sound in the pauses", format!("{b:.0} dB under the speech: {what}")));
        }
        if let Some((bpm, on, chance)) = self.beat {
            let cut = if on > chance + 0.25 { "cut to the beat" } else { "not cut to the beat" };
            out.push(("Beat", format!("about {bpm:.0} bpm, {} of cuts on a beat ({} by chance): {cut}", pct(on), pct(chance))));
        }
        let [y, c, s, w] = self.colour;
        out.push(("Brightness / contrast / saturation / warmth", format!("{} / {} / {} / {w:+.2}", pct(y), pct(c), pct(s))));
        out
    }

    /// Everything, for the assistant.
    pub fn report(&self) -> String {
        let mut out = String::new();
        for (what, value) in self.lines() {
            let _ = writeln!(out, "{what}: {value}");
        }
        if self.studied < self.seconds {
            let _ = writeln!(out, "(Only its first {:.0} s were studied.)", self.studied);
        }
        out.push_str("\nShot by shot (sizes are estimates):\n");
        for s in self.shots.iter().take(LISTED) {
            let _ = write!(out, "{:.1}-{:.1}", s.from, s.to);
            match s.follows {
                Some(Follows::Same(z)) if z >= 1.06 => {
                    let _ = write!(out, " punch in to {:.0}%", z * 100.0);
                }
                Some(Follows::Same(z)) if z < 0.95 => {
                    let _ = write!(out, " punch out to {:.0}%", z * 100.0);
                }
                Some(Follows::Same(_)) => out.push_str(" same picture goes on"),
                Some(Follows::New) => out.push_str(" another picture"),
                None => {}
            }
            if let Some(g) = s.grows.filter(|g| s.to - s.from > 0.8 && !(0.97..1.03).contains(g)) {
                let _ = write!(out, ", zooms to {:.0}% while it runs", g * 100.0);
            }
            let said: Vec<&str> = self.words.iter().filter(|w| (w.0 + w.1) / 2.0 >= s.from && (w.0 + w.1) / 2.0 < s.to).map(|w| w.2.as_str()).collect();
            if !said.is_empty() {
                let _ = write!(out, " \u{201c}{}\u{201d}", said.join(" "));
            }
            out.push('\n');
        }
        if self.shots.len() > LISTED {
            let _ = writeln!(out, "… and {} more", self.shots.len() - LISTED);
        }
        out
    }

    /// Seconds in all, number of shots, and the length of a typical one.
    pub fn pace(&self) -> (f64, usize, f64) {
        let mut d: Vec<f64> = self.shots.iter().map(|s| s.to - s.from).collect();
        (self.seconds, d.len(), median(&mut d))
    }

    /// The two side by side.
    pub fn beside(&self, mine: &Study) -> String {
        let (a, b) = (self.lines(), mine.lines());
        let mut seen = HashSet::new();
        let mut out = String::new();
        for (what, _) in a.iter().chain(&b).filter(|l| seen.insert(l.0)) {
            let of = |l: &[(&str, String)]| l.iter().find(|x| x.0 == *what).map_or("-".to_string(), |x| x.1.clone());
            let _ = writeln!(out, "{what}\n  reference: {}\n  timeline:  {}", of(&a), of(&b));
        }
        out
    }
}
