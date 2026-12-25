//! Colour grading by name and number, for the AI assistant and scripts (`color.grade`,
//! `color.measure`). It sets the controls of the Color Grading effect the Color workspace shows, so a
//! grade stays editable there and the footage is never touched.

use filmcraft_project::{ClipId, Param, ParamValue, TrackKind};
use filmcraft_project::{EffectDef, ParamKind};
use filmcraft_time::Tick;
use serde_json::{Value, json};

use crate::commands::{CommandSpec, NamedKeys, bad, bool_p, has_seq};
use crate::{EngineError, Result, Session};

const EFFECT: &str = "lumetri";
/// Most clips measured in one call: each is a rendered frame.
const MOST: usize = 24;

fn effect() -> Result<&'static EffectDef> {
    filmcraft_project::find_effect(EFFECT).ok_or_else(|| EngineError::Other("there is no Color Grading".into()))
}

/// The number controls and their ranges, as one line each, for instructions.
pub fn controls() -> String {
    let one = |p: &filmcraft_project::ParamDef| match (&p.kind, &p.default) {
        (ParamKind::Float { min, max, .. }, ParamValue::Float(d)) => Some(format!("{} {min}..{max} (neutral {d})", p.id)),
        _ => None,
    };
    let usual = |p: &&filmcraft_project::ParamDef| matches!(p.group, Some("Basic Correction" | "Creative" | "Vignette")) && !p.id.starts_with("hdr");
    effect().map(|e| e.params.iter().filter(usual).filter_map(one).collect::<Vec<_>>().join(", ")).unwrap_or_default()
}

pub fn looks() -> &'static [&'static str] {
    effect().ok().and_then(|e| e.param("look")).map_or(&[], |p| if let ParamKind::Choice(c) = p.kind { c } else { &[] })
}

/// The clips named, or with `all` the footage on the main (lowest) video track.
fn clips(s: &Session, p: &Value, cmd: &str) -> Result<Vec<ClipId>> {
    let q = s.active_sequence().ok_or(EngineError::NoSequence)?;
    let on_video = |c: &ClipId| q.find_item(*c).and_then(|(t, _)| q.track(t)).filter(|t| t.kind == TrackKind::Video);
    let named: Vec<ClipId> = p["clips"].as_array().into_iter().flatten().filter_map(Value::as_u64).map(ClipId).collect();
    if named.is_empty() {
        if bool_p(p, "all") != Some(true) {
            return Err(bad(cmd, "need `clips`, or `all`: true"));
        }
        // what lies above is mostly graphics and titles, which have their own colours
        let main = q.video_tracks.first().filter(|t| !t.locked);
        let footage = |i: &&filmcraft_project::TrackItem| {
            i.enabled && s.project.resolve_media(i.item).is_some() && crate::motion_graphics::shown(&s.project, i.item).is_none()
        };
        let all: Vec<ClipId> = main.into_iter().flat_map(|t| t.items.iter().filter(footage).map(|i| i.id)).collect();
        return if all.is_empty() { Err(bad(cmd, "there is no footage on the main video track, or it is locked")) } else { Ok(all) };
    }
    for c in &named {
        let t = on_video(c).ok_or_else(|| bad(cmd, format!("{} is not a video clip of the open sequence", c.0)))?;
        if t.locked {
            return Err(bad(cmd, format!("track {} is locked", t.name)));
        }
    }
    Ok(named)
}

/// The settings asked for, each checked: nothing is changed when one is wrong.
fn wanted(p: &Value) -> Result<Vec<(&'static str, ParamValue)>> {
    const CMD: &str = "color.grade";
    let e = effect()?;
    let mut out = Vec::new();
    for (k, v) in p["set"].as_object().into_iter().flatten() {
        let def = e.param(k).ok_or_else(|| bad(CMD, format!("there is no control `{k}`; there are {}", controls())))?;
        let ParamKind::Float { min, max, .. } = def.kind else {
            return Err(bad(CMD, format!("`{k}` is not a number; set it with effects.setParam")));
        };
        let n = v.as_f64().filter(|n| (min..=max).contains(n)).ok_or_else(|| bad(CMD, format!("`{k}` is a number from {min} to {max}")))?;
        out.push((def.id, ParamValue::Float(n)));
        let switch = match def.group {
            Some("Basic Correction") => "basic_on",
            Some("Creative") => "creative_on",
            Some("Vignette") => "vignette_on",
            Some("HSL Secondary") => "hsl_on",
            Some("Curves") => "curves_on",
            _ => "wheels_on",
        };
        if !out.iter().any(|o| o.0 == switch) {
            out.push((switch, ParamValue::Bool(true)));
        }
    }
    if let Some(look) = p["look"].as_str() {
        let n = looks()
            .iter()
            .position(|l| l.eq_ignore_ascii_case(look))
            .ok_or_else(|| bad(CMD, format!("there is no look {look:?}; there are {}", looks().join(", "))))?;
        out.push(("look", ParamValue::Choice(n as u32)));
        out.push(("creative_on", ParamValue::Bool(true)));
    }
    Ok(out)
}

fn grade(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "color.grade";
    let (clips, set, reset) = (clips(s, p, CMD)?, wanted(p)?, bool_p(p, "reset").unwrap_or(false));
    if set.is_empty() && !reset {
        return Err(bad(CMD, "need `set`, `look` or `reset`"));
    }
    let fresh = effect()?.instance();
    let before = figures(s, &clips);
    s.edit_sequence("Grade colour", |q, _, _| {
        for c in &clips {
            let (_, it) = q.find_item_mut(*c).ok_or(filmcraft_edit::EditError::NoItem(*c))?;
            if reset {
                it.effects.retain(|e| e.effect != EFFECT);
                if set.is_empty() {
                    continue;
                }
            }
            let at = match it.effects.iter().position(|e| e.effect == EFFECT) {
                Some(n) => n,
                None => {
                    it.effects.push(fresh.clone());
                    it.effects.len() - 1
                }
            };
            let e = &mut it.effects[at];
            if let Some((k, _)) = set.iter().find(|(k, _)| e.params.get(*k).is_some_and(Param::is_animated)) {
                return Err(bad(CMD, format!("`{k}` of clip {} has keyframes; change those with effects.setKeyframe", c.0)));
            }
            for (k, v) in &set {
                e.params.insert((*k).to_string(), Param::new(v.clone()));
            }
            e.enabled = true;
        }
        Ok(())
    })?;
    Ok(json!({"clips": clips.iter().map(|c| c.0).collect::<Vec<_>>(), "before": before, "after": figures(s, &clips)}))
}

/// How a picture measures: 0 to 100, on what the monitor shows.
fn figures_of(rgba: &[u8]) -> Option<Value> {
    let mut light = [0u64; 256];
    let (mut n, mut sum, mut colourful) = (0u64, [0.0f64; 3], 0.0f64);
    for p in rgba.as_chunks::<4>().0 {
        // what the clip does not cover says nothing about it
        if p[3] < 128 {
            continue;
        }
        let [r, g, b] = [p[0], p[1], p[2]].map(f64::from);
        light[(0.2126 * r + 0.7152 * g + 0.0722 * b).round().clamp(0.0, 255.0) as usize] += 1;
        [r, g, b].iter().zip(&mut sum).for_each(|(x, s)| *s += x);
        let most = r.max(g).max(b);
        colourful += if most > 0.0 { (most - r.min(g).min(b)) / most } else { 0.0 };
        n += 1;
    }
    if n == 0 {
        return None;
    }
    let part = |share: f64| {
        let mut left = (n as f64 * share).ceil().max(1.0) as u64;
        light
            .iter()
            .position(|c| {
                let over = *c >= left;
                left = left.saturating_sub(*c);
                over
            })
            .unwrap_or(255) as f64
            / 2.55
    };
    let count = n as f64;
    let mean = sum.map(|x| x / count / 2.55);
    let round = |x: f64| (x * 10.0).round() / 10.0;
    let brightness = 0.2126 * mean[0] + 0.7152 * mean[1] + 0.0722 * mean[2];
    let clipped = |r: std::ops::Range<usize>| round(light[r].iter().sum::<u64>() as f64 / count * 100.0);
    Some(json!({
        "brightness": round(brightness), "darkest": round(part(0.02)), "middle": round(part(0.5)), "brightest": round(part(0.98)),
        "saturation": round(colourful / count * 100.0),
        "warmth": round(mean[0] - mean[2]), "green": round(mean[1] - (mean[0] + mean[2]) / 2.0),
        "crushedPercent": clipped(0..2), "blownPercent": clipped(254..256),
    }))
}

/// Each clip in the middle of its time, alone, with its effects.
fn figures(s: &Session, clips: &[ClipId]) -> Vec<Value> {
    let (Some(id), Some(q)) = (s.state.active_sequence, s.active_sequence()) else { return Vec::new() };
    let provider = s.media.provider(s.project.clone(), s.services.clone());
    let opts = filmcraft_render::RenderOptions { scale: 0.25, ..Default::default() };
    let one = |c: &ClipId| {
        let (_, i) = q.find_item(*c)?;
        let t = i.start + Tick(i.duration.0 / 2);
        let picture = filmcraft_render::render_clip(&s.project, id, *c, t, opts, &provider)?;
        let mut v = figures_of(&picture.to_rgba8())?;
        v["clip"] = json!(c.0);
        v["at"] = json!((t.seconds() * 100.0).round() / 100.0);
        Some(v)
    };
    clips.iter().take(MOST).filter_map(one).collect()
}

fn measure(s: &mut Session, p: &Value) -> Result<Value> {
    let clips = clips(s, p, "color.measure")?;
    Ok(json!({"clips": figures(s, &clips), "notMeasured": clips.len().saturating_sub(MOST)}))
}

pub(crate) fn commands() -> Vec<CommandSpec> {
    let spec =
        |id, label, params, journal, run| CommandSpec { id, label, menu: &[], shortcut: None, params, enabled: has_seq, run, journal, named: NamedKeys::NONE };
    vec![
        spec(
            "color.grade",
            "Grade Colour",
            r#"{"clips":[id]?,"all":bool?,"set":{"<control>":n}?,"look":str?,"reset":bool?}"#,
            true,
            grade as crate::commands::Run,
        ),
        spec("color.measure", "Measure Colour", r#"{"clips":[id]?,"all":bool?}"#, false, measure),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn film() -> (Session, u64) {
        let mut s = Session::default();
        s.execute("file.newSequence", json!({"width": 320, "height": 180, "fps": 25})).unwrap();
        let item = s.execute("file.newColorMatte", json!({"color": "#806040", "seconds": 4})).unwrap()["item"].clone();
        s.execute("timeline.place", json!({"item": item, "track": "V1", "time": 0})).unwrap();
        let clip = s.active_sequence().unwrap().video_tracks[0].items[0].id.0;
        (s, clip)
    }

    #[test]
    fn a_grade_changes_the_picture_is_editable_and_is_undone_as_one() {
        let (mut s, clip) = film();
        let plain = s.project.clone();
        let r = s.execute("color.grade", json!({"clips": [clip], "set": {"exposure": 1.0, "temperature": -40}})).unwrap();
        let (a, b) = (&r["before"][0], &r["after"][0]);
        let n = |v: &Value, k: &str| v[k].as_f64().unwrap();
        assert!(n(b, "brightness") > n(a, "brightness") && n(b, "warmth") / n(b, "brightness") < n(a, "warmth") / n(a, "brightness"), "{r}");
        s.execute("color.grade", json!({"clips": [clip], "set": {"saturation": 0}})).unwrap();
        let q = s.active_sequence().unwrap();
        let on: Vec<_> = q.video_tracks[0].items[0].effects.iter().filter(|e| e.effect == EFFECT).collect();
        assert_eq!(on.len(), 1, "one grade, changed again");
        assert_eq!(on[0].param("exposure").unwrap().value, ParamValue::Float(1.0));
        s.undo();
        s.undo();
        assert_eq!(*s.project, *plain);
        s.redo();
        s.execute("color.grade", json!({"clips": [clip], "reset": true})).unwrap();
        assert!(s.active_sequence().unwrap().video_tracks[0].items[0].effects.iter().all(|e| e.effect != EFFECT));
    }

    #[test]
    fn a_wrong_grade_changes_nothing() {
        let (mut s, clip) = film();
        let was = s.project.clone();
        for p in [
            json!({"clips": [clip], "set": {"exposure": 1, "sparkle": 1}}),
            json!({"clips": [clip], "set": {"exposure": 99}}),
            json!({"clips": [clip], "look": "Nope"}),
            json!({"clips": [clip, 999_999], "set": {"exposure": 1}}),
            json!({"set": {"exposure": 1}}),
            json!({"clips": [clip]}),
        ] {
            assert!(s.execute("color.grade", p.clone()).is_err(), "{p}");
        }
        assert_eq!(*s.project, *was);
    }
}
