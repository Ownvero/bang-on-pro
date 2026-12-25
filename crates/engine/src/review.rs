//! Looks over the finished edit: graphics and captions that cover each other, moments with nothing
//! on screen, and frames to look at. Nothing is changed. It runs on a thread of its own.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use filmcraft_project::{ClipId, ItemId, Project, Sequence, TrackItem};
use filmcraft_render::{Image, RenderOptions, SourceProvider};
use filmcraft_time::Tick;

use crate::{EngineError, Result, Session, motion_graphics as motion};

/// Longest side of the pictures overlaps are measured on.
const SIDE: f32 = 256.0;
/// Seconds between two looks at a pair, and the most looks at one.
const EVERY: f64 = 0.35;
const LOOKS: usize = 40;
/// A pixel that is mostly covered. Soft shades behind text stay below.
const INK: u8 = 128;
/// Part of the lower one that may be covered: edges touch for a moment when things move.
const FINE: f64 = 0.04;
/// Frames to look at: the most in all, and seconds between two where nothing else is of interest.
const FRAMES: usize = 36;
const CALM: f64 = 3.0;

/// One graphic, or the captions, lying over another.
#[derive(Clone, Debug, PartialEq)]
pub struct Overlap {
    pub over: String,
    pub under: String,
    /// Seconds on the timeline.
    pub from: f64,
    pub to: f64,
    /// The largest part of the lower one that is covered, 0 to 1.
    pub covered: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Review {
    pub overlaps: Vec<Overlap>,
    /// Parts of the timeline without any picture.
    pub empty: Vec<(f64, f64)>,
    /// How far the loudest moment goes over what a file can hold (dB), where it does, and when (seconds).
    pub distorts: Option<(f64, f64)>,
    /// Overview pictures (PNG) with the times on each.
    pub sheets: Vec<(Vec<u8>, String)>,
}

/// A layer of the picture that is drawn over the footage.
struct Layer {
    /// `None`: the captions.
    clip: Option<ClipId>,
    name: String,
    from: Tick,
    to: Tick,
}

/// Starts looking over the open sequence; `sheets` also makes the pictures to look at.
pub fn start(s: &Session, sheets: bool, wake: impl Fn() + Send + 'static) -> Result<Receiver<std::result::Result<Review, String>>> {
    let id = s.state.active_sequence.ok_or(EngineError::NoSequence)?;
    let project = s.project.clone();
    if project.sequence(id).is_none_or(|q| q.duration() <= Tick::ZERO) {
        return Err(EngineError::Other("the timeline is empty".into()));
    }
    let (media, services) = (s.media.clone(), s.services.clone());
    let (tx, rx) = channel();
    let run = move || {
        // each layer is drawn alone, so it needs a project, and with it a provider, of its own
        let provider = |p: &Arc<Project>| media.provider(p.clone(), services.clone());
        let _ = tx.send(look_over(&project, id, &provider, sheets));
        wake();
    };
    std::thread::Builder::new().name("assistant-review".into()).spawn(run).map_err(|e| EngineError::Other(e.to_string()))?;
    Ok(rx)
}

fn look_over<P: SourceProvider>(
    project: &Arc<Project>,
    id: ItemId,
    provider: &dyn Fn(&Arc<Project>) -> P,
    sheets: bool,
) -> std::result::Result<Review, String> {
    let q = project.sequence(id).ok_or("the sequence is gone")?;
    let layers = layers(project, q);
    let alone: Vec<(Arc<Project>, P)> = layers
        .iter()
        .map(|l| {
            let mut p = (**project).clone();
            if let Some(q) = p.sequence_mut(id) {
                q.all_tracks_mut().flat_map(|t| &mut t.items).filter(|i| Some(i.id) != l.clip).for_each(|i| i.enabled = false);
            }
            let p = Arc::new(p);
            let media = provider(&p);
            (p, media)
        })
        .collect();
    let scale = (SIDE / q.settings.width.max(q.settings.height).max(1) as f32).min(1.0);
    let draw = |n: usize, t: Tick| -> Image {
        let opts = RenderOptions { scale, captions: layers[n].clip.is_none(), ..Default::default() };
        filmcraft_render::render_sequence(&alone[n].0, id, t, opts, &alone[n].1)
    };
    let mut out = Review { empty: empty(project, q), distorts: distorts(project, q, &provider(project)), ..Default::default() };
    for over in 0..layers.len() {
        for under in 0..over {
            let (a, b) = (layers[over].from.max(layers[under].from), layers[over].to.min(layers[under].to));
            if b <= a {
                continue;
            }
            let long = (b - a).seconds();
            let looks = ((long / EVERY).ceil() as usize).clamp(1, LOOKS);
            let step = long / looks as f64;
            for n in 0..looks {
                let from = a.seconds() + step * n as f64;
                let t = Tick::from_seconds_f64(from + step / 2.0);
                let covered = covered(&draw(over, t), &draw(under, t));
                if covered <= FINE {
                    continue;
                }
                let to = from + step;
                let (o, u) = (&layers[over].name, &layers[under].name);
                match out.overlaps.iter_mut().find(|x| x.over == *o && x.under == *u && from - x.to < EVERY * 2.0 && from >= x.from) {
                    Some(x) => {
                        x.to = to;
                        x.covered = x.covered.max(covered);
                    }
                    None => out.overlaps.push(Overlap { over: o.clone(), under: u.clone(), from, to, covered }),
                }
            }
        }
    }
    if sheets {
        out.sheets = crate::reference::sheets_at(project, id, &provider(project), &times(q, &layers, &out.overlaps))?;
    }
    Ok(out)
}

/// What lies over the footage, from the bottom up; captions are drawn last.
fn layers(p: &Project, q: &Sequence) -> Vec<Layer> {
    let graphic = |i: &&TrackItem| i.enabled && motion::shown(p, i.item).is_some();
    let mut out: Vec<Layer> = q
        .video_tracks
        .iter()
        .filter(|t| !t.muted)
        .flat_map(|t| t.items.iter().filter(graphic))
        .map(|i| Layer { clip: Some(i.id), name: format!("graphic {:?} (clip {})", i.name, i.id.0), from: i.start, to: i.end() })
        .collect();
    if q.caption_tracks.iter().any(|t| !t.captions.is_empty()) {
        out.push(Layer { clip: None, name: "the captions".into(), from: Tick::ZERO, to: q.duration() });
    }
    out
}

/// The part of `under` that `over` lies on. A card that fills the frame hides what is below on purpose.
fn covered(over: &Image, under: &Image) -> f64 {
    let (a, b) = (over.to_rgba8(), under.to_rgba8());
    let filled = a.as_chunks::<4>().0.iter().filter(|p| p[3] >= INK).count();
    if filled * 4 > a.len() / 10 * 9 {
        return 0.0;
    }
    let (mut ink, mut both) = (0usize, 0usize);
    for (a, b) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0) {
        if b[3] >= INK {
            ink += 1;
            both += usize::from(a[3] >= INK);
        }
    }
    // a speck says nothing
    if ink < 24 { 0.0 } else { both as f64 / ink as f64 }
}

/// The loudest moment of the whole mix, when it is too loud to be stored without distortion.
fn distorts(p: &Project, q: &Sequence, media: &dyn SourceProvider) -> Option<(f64, f64)> {
    let sr = q.settings.sample_rate.max(8000);
    let mut top = (0.0f32, 0.0);
    for s in 0..q.duration().seconds().min(1800.0).ceil() as i64 {
        let b = filmcraft_render::audio::mix_sequence(p, q, s * i64::from(sr), sr as usize, media);
        for (n, x) in b.channels.iter().flat_map(|c| c.iter().enumerate()) {
            if x.abs() > top.0 {
                top = (x.abs(), s as f64 + n as f64 / f64::from(sr));
            }
        }
    }
    (top.0 > 1.0).then(|| (20.0 * f64::from(top.0).log10(), top.1))
}

/// Where no clip with a picture is on the timeline.
fn empty(p: &Project, q: &Sequence) -> Vec<(f64, f64)> {
    let footage = |i: &&TrackItem| i.enabled && motion::shown(p, i.item).is_none();
    let mut parts: Vec<(Tick, Tick)> =
        q.video_tracks.iter().filter(|t| !t.muted).flat_map(|t| t.items.iter().filter(footage)).map(|i| (i.start, i.end())).collect();
    parts.sort();
    let frame = q.settings.frame_rate.frame_duration();
    let (mut out, mut at) = (Vec::new(), Tick::ZERO);
    for (a, b) in parts.into_iter().chain([(q.duration(), q.duration())]) {
        if a - at >= frame {
            out.push((at.seconds(), a.seconds()));
        }
        at = at.max(b);
    }
    out
}

/// The moments worth looking at: every graphic as it comes, stands and leaves, every overlap, and
/// something from each quiet stretch.
fn times(q: &Sequence, layers: &[Layer], overlaps: &[Overlap]) -> Vec<f64> {
    let end = q.duration().seconds();
    let mut must: Vec<f64> = overlaps.iter().map(|o| (o.from + o.to) / 2.0).collect();
    for l in layers.iter().filter(|l| l.clip.is_some()) {
        let (a, d) = (l.from.seconds(), (l.to - l.from).seconds());
        must.extend([(0.6f64).min(d * 0.25), d * 0.5, (d - 0.5).max(d * 0.75)].map(|x| a + x));
    }
    must.retain(|t| (0.0..end).contains(t));
    must.truncate(FRAMES);
    let calm = CALM.max(end / (FRAMES - must.len() + 1) as f64);
    let mut t = calm / 2.0;
    while t < end && must.len() < FRAMES {
        if must.iter().all(|m| (m - t).abs() > calm / 2.0) {
            must.push(t);
        }
        t += calm;
    }
    must.sort_by(f64::total_cmp);
    must.dedup_by(|b, a| *b - *a < 0.1);
    must
}

impl Review {
    /// Whether something was found without looking.
    pub fn faulty(&self) -> bool {
        !self.overlaps.is_empty()
    }
    /// For the assistant.
    pub fn report(&self) -> String {
        let mut out = String::from("Measured:\n");
        if self.overlaps.is_empty() {
            out.push_str("No graphic or caption covers another.\n");
        }
        let mut seen = HashSet::new();
        for o in &self.overlaps {
            let _ = write!(out, "{:.1}-{:.1} s: {} covers up to {:.0}% of {}", o.from, o.to, o.over, o.covered * 100.0, o.under);
            out.push_str(if seen.insert((&o.over, &o.under)) { ".\n" } else { ", again.\n" });
        }
        for (a, b) in &self.empty {
            let _ = writeln!(out, "{a:.2}-{b:.2} s: no footage, so black behind any graphics. The user may have left that gap on purpose.");
        }
        if let Some((over, at)) = self.distorts {
            let _ = writeln!(
                out,
                "The sound is {over:.1} dB too loud at {at:.1} s and will distort. Turn all of it down together by {:.1} dB on the Mix track with mixer.setStrip, so that the balance stays.",
                over + 1.0
            );
        }
        if !self.sheets.is_empty() {
            out.push_str("Frames of the finished edit, their times row by row:\n");
            for (n, x) in self.sheets.iter().enumerate() {
                let _ = writeln!(out, "picture {}: {}", n + 1, x.1);
            }
        }
        out
    }
}
