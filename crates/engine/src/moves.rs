//! Ready-made transitions, camera moves and graphic styles, so that good ones take one step.

use filmcraft_geom::Vec2;
use filmcraft_project::{ClipId, ParamValue, Project, TrackItem};
use filmcraft_time::Tick;
use serde_json::json;

use crate::sounds::Level;
use crate::{EngineError, Result, Session, motion_graphics, sounds};

/// A transition at a length that suits it.
#[derive(Clone, Copy, Debug)]
pub struct Change {
    pub name: &'static str,
    pub about: &'static str,
    effect: &'static str,
    seconds: f64,
    /// The sound that goes with it.
    sound: Option<&'static str>,
}

const fn change(name: &'static str, effect: &'static str, seconds: f64, sound: Option<&'static str>, about: &'static str) -> Change {
    Change { name, about, effect, seconds, sound }
}

pub const CHANGES: &[Change] = &[
    change("Whip", "whip", 0.4, Some("Whoosh"), "the camera whips sideways: energetic, to another place or topic"),
    change("Zoom", "cross_zoom", 0.45, Some("Whoosh"), "rushes into the picture and out of the next: energetic, to a big moment"),
    change("Push", "push", 0.4, Some("Whoosh soft"), "the next picture pushes the last one out: next step, next item"),
    change("Slide", "slide", 0.4, Some("Whoosh soft"), "the next picture slides over the last one"),
    change("Flash", "flash", 0.3, Some("Hit"), "a white flash: a photo, a hit, a sudden jump"),
    change("Glitch", "glitch", 0.4, Some("Glitch"), "a digital fault: tech, hacking, something goes wrong"),
    change("Shake", "earthquake", 0.4, Some("Hit deep"), "the picture quakes: something heavy or shocking"),
    change("VHS", "vhs_damage", 0.5, Some("Glitch"), "a worn video tape: the past, a memory, retro"),
    change("Light leak", "light_leak", 0.9, None, "warm light washes over: travel, weddings, good memories"),
    change("Flare", "flare", 0.8, None, "a bright sun flare passes"),
    change("Blur", "blur_dissolve", 0.5, None, "melts softly into the next picture: calm, dreamy"),
    change("Dissolve", "cross_dissolve", 0.6, None, "fades into the next picture: time passes, calm"),
    change("Dip to black", "dip_to_black", 0.9, None, "through black: the end of a chapter"),
    change("Dip to white", "dip_to_white", 0.7, None, "through white: a memory, a fresh start"),
];

/// How a graphic looks, in words for whoever designs it.
pub const STYLES: &[(&str, &str)] = &[
    (
        "Clean",
        "Modern and calm, like a good tech brand. One sans-serif (Inter or Helvetica Neue), big bold headline with tight letter spacing and a small regular second line. White or near-black text, one accent colour taken from the footage, lots of empty space, no outlines or glows. Things slide up 20 to 40 px while they fade in over 0.4 s with a strong ease-out, words 0.05 s apart.",
    ),
    (
        "Bold",
        "Loud social-media energy. Very heavy condensed capitals filling most of the width, tightly stacked lines, white with one word in a hot colour (yellow, red or electric blue) or on a solid colour bar. Words slam in one by one on the spoken word: scale from 1.25 to 1 in 0.15 s with no bounce, a tiny tilt allowed on one of them. Out with a hard cut.",
    ),
    (
        "Editorial",
        "A fashion or culture magazine. A large elegant high-contrast serif, partly in italics, with a tiny widely spaced sans-serif line above it. Off-white on the picture or ink on warm paper, thin hairlines, off-centre layout. Slow and confident: lines are revealed from behind a straight edge over 0.7 s, nothing bounces.",
    ),
    (
        "Tech",
        "A precise interface. Monospaced small labels, thin 1 px lines, corner brackets, a faint grid, dark translucent panels, one cold accent (cyan, lime or violet). Lines draw themselves, numbers count up, labels type on letter by letter. Exact and quick, never neon kitsch.",
    ),
    (
        "Handmade",
        "Cut paper and marker pen. Off-white paper scraps with slightly uneven edges and a soft short shadow, handwritten or typewriter letters, arrows, circles and underlines that are drawn on with a pen. Moves at 12 pictures a second with a little wobble, small turns of 1 to 3 degrees, pieces are put down one after the other.",
    ),
    (
        "Luxury",
        "Quiet wealth. Thin widely spaced capitals or a fine serif, ivory or soft gold on deep black or green, centred, small rather than big, a single hairline. Very slow: letters come out of the dark over 1.2 s with letter spacing closing by a few percent, and leave the same way.",
    ),
    (
        "Playful",
        "Friendly and round. A chunky rounded sans-serif in bright flat colours on blobs, pills or stickers with a thick white edge. Things pop in from 0.6 to 1 with one small overshoot and sit down, simple shapes or icons bounce in beside the words.",
    ),
];

/// How the camera can move.
pub const MOVES: &[(&str, &str)] = &[
    ("Punch in", "jumps closer at `from` and stays until `to`: a point that matters"),
    ("Push in", "moves closer slowly from `from` to `to`: builds tension, emotion"),
    ("Pull out", "starts close and opens up slowly: a calm ending, the whole picture"),
    ("Bump", "a quick jolt closer and back at `from`: a beat, a hit, a joke"),
    ("Shake", "the camera shakes for half a second at `from`: shock, a heavy hit"),
];

fn no(e: impl Into<String>) -> EngineError {
    EngineError::Other(e.into())
}

/// `what` with the words for the style called `name`.
pub fn in_style(what: &str, name: Option<&str>) -> Result<String> {
    let Some(name) = name else { return Ok(what.into()) };
    let (_, how) = STYLES.iter().find(|s| s.0.eq_ignore_ascii_case(name)).ok_or_else(|| no(format!("there is no style {name:?}")))?;
    Ok(format!("{}\nStyle \"{name}\": {how}", what.trim()))
}

fn footage(p: &Project, i: &TrackItem) -> bool {
    i.enabled && motion_graphics::shown(p, i.item).is_none()
}

/// Put a transition on the cut nearest to `at` (seconds), with its sound if wanted. One undo step.
/// Answers with the time of the cut and its length.
pub fn transition(s: &mut Session, name: &str, at: f64, sound: bool) -> Result<(f64, f64)> {
    let c = CHANGES.iter().find(|c| c.name.eq_ignore_ascii_case(name)).ok_or_else(|| no(format!("there is no transition {name:?}")))?;
    let q = s.active_sequence().ok_or(EngineError::NoSequence)?;
    let cuts = q.video_tracks.iter().filter(|t| !t.locked && !t.muted).flat_map(|t| {
        let items: Vec<&TrackItem> = t.items.iter().filter(|i| footage(&s.project, i)).collect();
        items.windows(2).filter(|w| w[0].end() == w[1].start).map(|w| (w[1].id, w[1].start)).collect::<Vec<_>>()
    });
    let away = |t: Tick| (t.seconds() - at).abs();
    let (clip, cut) = cuts.min_by(|a, b| away(a.1).total_cmp(&away(b.1))).ok_or_else(|| no("there is no cut between two clips to put it on"))?;
    if away(cut) > 1.0 {
        return Err(no(format!("there is no cut near {at:.2} s; the nearest is at {:.2} s", cut.seconds())));
    }
    let frames = s.sequence_rate().frame_at(Tick::from_seconds_f64(c.seconds)).max(2);
    let seconds = s.sequence_rate().tick_of(frames).seconds();
    s.edit_group(&format!("Transition: {}", c.name), |s| {
        s.execute("sequence.applyVideoTransition", json!({"clip": clip.0, "effect": c.effect, "edge": "in", "align": "center", "frames": frames}))?;
        if let Some(name) = c.sound.filter(|_| sound) {
            sounds::place(s, &[(name.into(), cut.seconds(), Level::Normal)])?;
        }
        Ok(())
    })?;
    Ok((cut.seconds(), seconds))
}

/// How a move changes the picture at one moment: the factor on the size, and how far it is moved,
/// as a part of the frame.
type Pose = (f64, [f64; 2]);

/// Moves the camera on the footage between `from` and `to` (seconds). `size` is how far it goes in,
/// 1 being no change; `focus` is the point that stays where it is, as parts of the frame.
/// Answers with the range it took, which a move that stays snaps to the cuts. One undo step.
pub fn camera(s: &mut Session, name: &str, from: f64, to: Option<f64>, size: Option<f64>, focus: [f64; 2]) -> Result<(f64, f64)> {
    camera_on(s, None, name, from, to, size, focus)
}

/// [`camera`], on one clip only when `only` is one.
pub fn camera_on(s: &mut Session, only: Option<ClipId>, name: &str, from: f64, to: Option<f64>, size: Option<f64>, focus: [f64; 2]) -> Result<(f64, f64)> {
    let (name, _) = MOVES.iter().find(|m| m.0.eq_ignore_ascii_case(name)).ok_or_else(|| no(format!("there is no camera move {name:?}")))?;
    let rate = s.sequence_rate();
    let frame = rate.frame_duration().seconds();
    let q = s.active_sequence().ok_or(EngineError::NoSequence)?;
    let (wide, high, end) = (f64::from(q.settings.width), f64::from(q.settings.height), q.duration().seconds());
    let quick = matches!(*name, "Bump" | "Shake");
    let size = size.unwrap_or(if matches!(*name, "Push in" | "Pull out") {
        1.12
    } else if quick {
        1.07
    } else {
        1.18
    });
    if !(1.02..=2.0).contains(&size) || !focus.iter().all(|f| (0.0..=1.0).contains(f)) {
        return Err(no("`size` is between 1.02 and 2, and `focus` two numbers between 0 and 1"));
    }
    let edges: Vec<f64> =
        q.video_tracks.iter().flat_map(|t| &t.items).filter(|i| footage(&s.project, i)).flat_map(|i| [i.start.seconds(), i.end().seconds()]).collect();
    let near = |t: f64| edges.iter().copied().filter(|e| (e - t).abs() < 0.35).min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs()));
    let (mut a, mut b) = (from, if quick { from + 0.5 } else { to.ok_or_else(|| no("this move needs `to`"))? }.min(end));
    let mut open = false;
    if !quick {
        // it starts and ends on cuts where there are any close by; otherwise the camera goes back by itself
        a = near(a).unwrap_or(a);
        match near(b) {
            Some(e) => b = e,
            None => open = true,
        }
    }
    if !(a.is_finite() && a >= 0.0 && b - a >= 0.3) {
        return Err(no(format!("a move needs at least 0.3 s of the {end:.2} s there are")));
    }
    let ease = |x: f64| x * x * (3.0 - 2.0 * x);
    let step = frame.max(1.0 / 60.0);
    // the moments that get a keyframe; what lies between is straight
    let (back, mut times) = (0.3f64.min((b - a) / 3.0), vec![a, b - frame]);
    let pose = |t: f64| -> Pose {
        let x = ((t - a) / (b - a)).clamp(0.0, 1.0);
        let home = if open { 1.0 - ease(((t - (b - back)) / (back - frame)).clamp(0.0, 1.0)) } else { 1.0 };
        match *name {
            "Punch in" => (1.0 + (size - 1.0) * home, [0.0; 2]),
            "Push in" => (1.0 + (size - 1.0) * x * home, [0.0; 2]),
            "Pull out" => (size + (1.0 - size) * x, [0.0; 2]),
            "Bump" => (1.0 + (size - 1.0) * if x < 0.2 { ease(x / 0.2) } else { (1.0 - ease((x - 0.2) / 0.8)).max(0.0) }, [0.0; 2]),
            _ => {
                let e = (1.0 - x).powi(2);
                let n = ((t - a) / step).round();
                (1.0 + (size - 1.0) * (e * 4.0).min(1.0), [0.022 * e * (n * 2.4).sin(), 0.016 * e * (n * 3.7 + 1.0).sin()])
            }
        }
    };
    let dense = |times: &mut Vec<f64>, x: f64, y: f64, n: usize| times.extend((0..=n).map(|k| x + (y - x) * k as f64 / n as f64));
    match *name {
        "Bump" => dense(&mut times, a, b - frame, 10),
        "Shake" => dense(&mut times, a, b - frame, ((b - a) / step) as usize),
        _ if open => dense(&mut times, b - back, b - frame, 6),
        _ => {}
    }
    let (start, stop) = (Tick::from_seconds_f64(a), Tick::from_seconds_f64(b));
    let taken = |i: &TrackItem| i.start < stop && i.end() > start && only.is_none_or(|c| c == i.id);
    let clips: Vec<ClipId> =
        q.video_tracks.iter().filter(|t| !t.locked).flat_map(|t| &t.items).filter(|i| footage(&s.project, i) && taken(i)).map(|i| i.id).collect();
    let moving = |c: &ClipId| q.find_item(*c).and_then(|(_, i)| i.effect("motion")).is_some_and(filmcraft_project::EffectInstance::is_animated);
    if clips.is_empty() {
        return Err(no("there is no footage there"));
    }
    if let Some(c) = clips.iter().find(|c| moving(c)) {
        return Err(no(format!("clip {} already moves; take its keyframes off first, or split it with sequence.addEdit", c.0)));
    }
    let f = Vec2::new(focus[0] * wide, focus[1] * high);
    s.edit_sequence(&format!("Camera: {name}"), move |q, _, _| {
        for c in clips {
            let Some((_, i)) = q.find_item_mut(c) else { continue };
            let last = (i.end() - rate.frame_duration()).max(i.start);
            let at = |t: f64| rate.snap_nearest(Tick::from_seconds_f64(t)).clamp(i.start, last);
            let (lo, hi) = (i.start.seconds().max(a), last.seconds().min(b - frame));
            let mut keys: Vec<(Tick, Pose)> = times.iter().filter(|t| (lo..=hi).contains(*t)).chain([&lo, &hi]).map(|t| (at(*t), pose(*t))).collect();
            // before and after the move the picture is as it was
            let still = (1.0, [0.0; 2]);
            if lo > i.start.seconds() + frame / 2.0 {
                keys.push((at(lo - frame), still));
            }
            if hi < last.seconds() - frame / 2.0 {
                keys.push((at(hi + frame), still));
            }
            keys.sort_by_key(|k| k.0);
            keys.dedup_by_key(|k| k.0);
            let keys: Vec<(Tick, Pose)> = keys.into_iter().map(|(t, p)| (i.source_time_at(t), p)).collect();
            let Some(m) = i.effect_mut("motion") else { continue };
            let base = m.f64_at("scale", Tick::ZERO);
            let was = m.vec2_at("position", Tick::ZERO);
            let was = if was.x.is_nan() { Vec2::new(wide / 2.0, high / 2.0) } else { was };
            for (t, (z, [x, y])) in keys {
                if let Some(p) = m.param_mut("scale") {
                    p.put_keyframe(t, ParamValue::Float(base * z));
                }
                if let Some(p) = m.param_mut("position") {
                    p.put_keyframe(t, ParamValue::Vec2(Vec2::new(f.x + (was.x - f.x) * z + x * wide, f.y + (was.y - f.y) * z + y * high)));
                }
            }
        }
        Ok(())
    })?;
    Ok((a, b))
}
