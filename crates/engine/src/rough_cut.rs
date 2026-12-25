//! `transcript.roughCut`: a raw take in, a first cut on the timeline out (Bang On Pro's engine,
//! [`filmcraft_rough_cut`]).
//!
//! The cut goes into a sequence of its own, so the clip and any sequence it is already in stay as
//! they were. It is ordinary clips: every edit can be trimmed back out to what was removed.

use serde_json::{Value, json};

use filmcraft_edit::transcript as tx;
use filmcraft_project::{ItemId, Transcript};
use filmcraft_rough_cut::{
    Pacing, Span, Word,
    check::{check, unheard},
    plan,
    sound::Sound,
    speech,
};
use filmcraft_speech::{Options, SpeechError, Transcriber};
use filmcraft_time::{Tick, TimeRange};

use crate::commands::{CommandSpec, bad, str_p};
use crate::transcript::{can_transcribe, generate, item_audio, spec, targets};
use crate::{EngineError, Result, Session};

const CMD: &str = "transcript.roughCut";

/// The clip to cut: `item`, else the one selected in the Project panel.
fn target(s: &Session, p: &Value) -> std::result::Result<ItemId, String> {
    if p.get("item").is_none() && s.state.project_selection.is_empty() {
        return Err("select a clip in the Project panel".into());
    }
    match targets(s, p)[..] {
        [item] if s.project.item(item).is_some_and(|i| i.has_audio()) => Ok(item),
        [_] => Err("the clip has no sound to cut by".into()),
        [] => Err("select a clip in the Project panel".into()),
        _ => Err("select one clip at a time".into()),
    }
}

fn enabled(s: &Session) -> std::result::Result<(), String> {
    // callers that name `item` are checked when it runs
    match target(s, &Value::Null) {
        Ok(item) if !s.project.transcripts.contains_key(&item) => can_transcribe(s),
        _ => Ok(()),
    }
}

/// What a rough cut of the selected clip needs first, for the host to show before it runs: the
/// clip, and the speech model to download when its words are not known yet.
pub fn requirements(s: &Session) -> std::result::Result<Value, String> {
    requirements_of(s, target(s, &Value::Null)?)
}

/// [`requirements`] of a named clip.
pub fn requirements_of(s: &Session, item: ItemId) -> std::result::Result<Value, String> {
    let model = filmcraft_speech::models::find(&s.prefs.media_analysis.whisper_model).ok_or("the speech model in Settings is not known")?;
    let installed = || crate::transcript::models_dir().is_some_and(|d| filmcraft_speech::models::installed(&d, model));
    let heard = s.project.transcripts.contains_key(&item);
    let ready = heard || s.transcriber.is_some() || installed();
    Ok(json!({
        "item": item.0,
        "name": s.project.item(item).map(|i| i.name.as_str()),
        "heard": heard,
        "ready": ready,
        "model": {"id": model.id, "name": model.name, "license": model.license, "source": model.source, "size": model.size()},
    }))
}

fn to_words(t: &Transcript) -> Vec<Word> {
    t.words.iter().map(|w| Word { text: w.text.clone(), start: w.start.seconds(), end: w.end.seconds() }).collect()
}

/// How much sound around a missed stretch is given to the recogniser with it.
const CONTEXT: f64 = 0.3;
/// Missed stretches listened to again in one clip; past this the sound is not a spoken take.
const MAX_RELISTENS: usize = 40;

/// Listens again, on their own, to the stretches the recogniser gave no words for, and puts what it
/// hears into the transcript. A recogniser working through a long clip can skip a whole repeated
/// take and stretch one word over it. What it still can't hear stays reported by [`check`].
pub(crate) fn relisten(
    audio: &[f32],
    t: &mut Transcript,
    by: &dyn Transcriber,
    opts: &Options,
    progress: filmcraft_speech::ProgressFn,
) -> std::result::Result<(), SpeechError> {
    let sound = Sound::measure(audio);
    let missed = unheard(&sound, &speech::align(&to_words(t), &sound.spans));
    if missed.is_empty() || missed.len() > MAX_RELISTENS {
        return Ok(());
    }
    let opts = Options { language: Some(t.language.clone()).filter(|l| !l.is_empty()), diarize: false, ..opts.clone() };
    let rate = filmcraft_speech::SAMPLE_RATE as f64;
    for (n, gap) in missed.iter().enumerate() {
        if !progress(n as f32 / missed.len() as f32, "Listening again to parts with no words") {
            return Err(SpeechError::Cancelled);
        }
        let from = ((gap.start - CONTEXT).max(0.0) * rate) as usize;
        let to = (((gap.end + CONTEXT) * rate) as usize).min(audio.len());
        let Some(part) = audio.get(from..to) else { continue };
        let offset = filmcraft_speech::sample_tick(from as i64);
        let (a, b) = (Tick::from_seconds_f64(gap.start), Tick::from_seconds_f64(gap.end));
        let mut found = by.transcribe(part, &opts, &mut |_, _| true)?.words;
        for w in &mut found {
            w.start += offset;
            w.end += offset;
        }
        found.retain(|w| {
            let mid = Tick((w.start.0 + w.end.0) / 2);
            mid >= a && mid < b
        });
        // One or two words over noise are usually made up ("Thank you.").
        if found.len() < 3 {
            continue;
        }
        let first = found[0].start;
        // the neighbour the recogniser had stretched over this stretch gives way
        for w in t.words.iter_mut().filter(|w| w.start < first && w.end > first) {
            w.end = first;
        }
        t.words.extend(found);
        t.normalize();
    }
    Ok(())
}

fn rough_cut(s: &mut Session, p: &Value) -> Result<Value> {
    let pacing_name = str_p(p, "pacing").unwrap_or("tight").to_string();
    let pacing = Pacing::from_name(&pacing_name).ok_or_else(|| bad(CMD, "`pacing` is natural, tight or punchy"))?;
    let item = target(s, p).map_err(|e| bad(CMD, e))?;
    let audio = item_audio(s, item).ok_or_else(|| EngineError::Other("the clip's sound can't be read (is the file missing?)".into()))?;
    s.edit_group("Rough Cut", |s| {
        if !s.project.transcripts.contains_key(&item) {
            generate(s, &json!({"items": [item.0], "relisten": true, "model": p.get("model"), "language": p.get("language")}))?;
        }
        cut(s, item, &audio, pacing, &pacing_name)
    })
}

fn cut(s: &mut Session, item: ItemId, audio: &[f32], pacing: Pacing, pacing_name: &str) -> Result<Value> {
    let sound = Sound::measure(audio);
    let words = speech::align(&s.project.transcripts.get(&item).map(|t| to_words(t)).unwrap_or_default(), &sound.spans);
    if words.is_empty() {
        return Err(EngineError::Other("no speech was found in this clip, so there is nothing to cut by".into()));
    }
    let Some(media) = s.project.item(item) else { return Err(bad(CMD, "no such item")) };
    let (name, rate, duration) = (media.name.clone(), media.frame_rate(), media.duration());
    let clip = plan::Clip { duration: duration.seconds(), frame: rate.frame_duration().seconds() };
    let cut = plan::plan(clip, &sound, &words, &speech::repeated_takes(&words), pacing);
    if cut.keep.is_empty() {
        return Err(EngineError::Other("none of the words match the clip's sound; transcribe it again".into()));
    }
    let report = check(&cut.keep, &sound, &words, clip.duration);

    let made = s.execute("file.newSequenceFromClip", json!({"items": [item.0]}))?;
    let seq = made["sequence"].as_u64().map(ItemId).ok_or(EngineError::NoSequence)?;
    s.edit("Rough Cut", |pr, _| {
        if let Some(i) = pr.item_mut(seq) {
            i.name = format!("{name} Rough Cut");
        }
        Ok(())
    })?;
    // The sequence starts at the clip's In point when it has marks, and runs at the clip's rate.
    let placed = s.active_sequence().and_then(|q| q.all_tracks().flat_map(|t| &t.items).next()).map(|c| c.source_in).unwrap_or_default();
    let grid = s.sequence_rate();
    let end = s.active_sequence().map(|q| q.duration()).unwrap_or_default();
    let at = |t: f64| grid.snap_nearest(Tick::from_seconds_f64(t) - placed).clamp(Tick::ZERO, end);
    let mut gaps = Vec::new();
    let mut from = Tick::ZERO;
    for k in &cut.keep {
        gaps.push(TimeRange::from_bounds(from, at(k.start).max(from)));
        from = at(k.end).max(from);
    }
    gaps.push(TimeRange::from_bounds(from, end.max(from)));
    let removed: Tick = gaps.iter().fold(Tick::ZERO, |a, g| a + g.duration);
    if removed >= end {
        return Err(EngineError::Other("nothing between the clip's In and Out points would be kept".into()));
    }
    s.edit_sequence("Rough Cut", |q, ctx, st| {
        tx::ripple_delete_ranges(q, gaps, ctx);
        st.selection.clear();
        Ok(())
    })?;
    s.execute("playhead.set", json!({"frame": 0}))?;
    let secs = |x: &Span| json!([x.start, x.end]);
    Ok(json!({
        "sequence": seq.0,
        "pacing": pacing_name,
        "clips": s.active_sequence().and_then(|q| q.all_tracks().map(|t| t.items.len()).max()),
        "seconds": (end - removed).seconds(),
        "sourceSeconds": clip.duration,
        "keep": cut.keep.iter().map(secs).collect::<Vec<_>>(),
        "removed": cut.removed.iter().map(|r| json!({"span": secs(&r.span), "reason": r.reason.id(), "note": r.note, "text": r.text})).collect::<Vec<_>>(),
        "check": {
            "loudCuts": report.loud,
            "clippedWords": report.clipped.iter().map(|w| json!({"text": w.text, "start": w.start})).collect::<Vec<_>>(),
            // too little of the sound is clear speech for a cut by the words to be trusted
            "mostlyUnheard": report.unheard.iter().map(Span::duration).sum::<f64>() * 5.0 > sound.spans.iter().map(Span::duration).sum::<f64>(),
            "unheard": report.unheard.iter().map(secs).collect::<Vec<_>>(),
            "longestPause": report.longest_pause,
        },
    }))
}

pub fn commands() -> Vec<CommandSpec> {
    vec![spec(
        CMD,
        "Rough Cut…",
        &["Clip"],
        r#"{"item":id?,"pacing":"natural|tight|punchy"?,"model":"whisper-base"?,"language":"en|auto"?}"#,
        enabled,
        rough_cut,
        true,
    )]
}
