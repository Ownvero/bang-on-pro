use serde_json::json;

use crate::Session;
use crate::transcript::item_audio;
use filmcraft_project::{ItemId, TrackItem};
use filmcraft_rough_cut::sound::Sound;

/// The demo project's first spoken clip with words on its own sound: the first stretch of it only,
/// so everything after is left out.
fn session() -> (Session, ItemId) {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    let item = s.active_sequence().unwrap().audio_tracks[0].items[0].item;
    let sound = Sound::measure(&item_audio(&s, item).unwrap());
    let a = sound.spans[0];
    let tick = |t: f64| filmcraft_time::Tick::from_seconds_f64(t).0;
    s.execute("transcript.set", json!({"item": item.0, "transcript": {"language": "en", "speakers": [], "words": [{"text": "Hello", "start": tick(a.start + 0.01), "end": tick(a.end.min(a.start + 0.5))}]}})).unwrap();
    (s, item)
}

fn lanes(s: &Session) -> Vec<Vec<(i64, i64, i64)>> {
    let of = |i: &TrackItem| (i.start.0, i.end().0, i.source_in.0);
    s.active_sequence().unwrap().all_tracks().map(|t| t.items.iter().map(of).collect()).collect()
}

#[test]
fn makes_one_undoable_sequence_and_leaves_the_rest_alone() {
    let (mut s, item) = session();
    let (first, before) = (s.state.active_sequence, lanes(&s));
    let steps = s.history.undo.len();
    let r = s.execute("transcript.roughCut", json!({"item": item.0, "pacing": "natural"})).unwrap();
    assert_eq!(s.history.undo.len(), steps + 1, "one undo step");
    let q = s.active_sequence().unwrap();
    q.check().unwrap();
    assert_ne!(s.state.active_sequence, first);
    assert!((q.duration().seconds() - r["seconds"].as_f64().unwrap()).abs() < 1e-6, "{r}");
    for lane in lanes(&s).iter().filter(|l| !l.is_empty()) {
        assert_eq!(lane.len() as u64, r["clips"].as_u64().unwrap(), "picture and sound are cut together: {r}");
        assert_eq!(lane[0].0, 0);
        assert!(lane.windows(2).all(|w| w[0].1 == w[1].0), "no gaps are left");
    }
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.state.active_sequence, first);
    assert_eq!(lanes(&s), before);
}

#[test]
fn refuses_what_it_cannot_cut() {
    let (mut s, item) = session();
    assert!(s.execute("transcript.roughCut", json!({"item": item.0, "pacing": "fast"})).is_err());
    assert!(s.execute("transcript.roughCut", json!({"item": 999_999})).is_err());
    s.execute("transcript.set", json!({"item": item.0, "transcript": {"language": "en", "speakers": [], "words": []}})).unwrap();
    let (items, steps) = (s.project.items.len(), s.history.undo.len());
    let e = s.execute("transcript.roughCut", json!({"item": item.0})).unwrap_err().to_string();
    assert!(e.contains("no speech"), "{e}");
    assert_eq!((s.project.items.len(), s.history.undo.len()), (items, steps), "a refused cut leaves nothing behind");
}

/// Whisper heard one word and missed the four seconds after it; on their own it hears them.
#[test]
fn a_missed_stretch_is_listened_to_again() {
    use filmcraft_project::{Transcript, Word};
    use filmcraft_speech::{FixedTranscriber, Options};
    use filmcraft_time::Tick;
    let sec = Tick::from_seconds_f64;
    let tone = |i: usize| if (1.0..6.0).contains(&(i as f64 / 16000.0)) { 0.2 * (i as f32 * 0.2).sin() } else { 0.0001 };
    let audio: Vec<f32> = (0..16000 * 8).map(tone).collect();
    let heard = || Transcript { language: "en".into(), words: vec![Word::new("video", sec(1.0), sec(6.0))], ..Default::default() };
    let again = |n: usize| FixedTranscriber {
        transcript: Transcript {
            words: (0..n).map(|i| Word::new(format!("w{i}"), sec(0.4 + i as f64 * 0.5), sec(0.8 + i as f64 * 0.5))).collect(),
            ..Default::default()
        },
        id: "fixed".into(),
    };
    let mut t = heard();
    crate::rough_cut::relisten(&audio, &mut t, &again(5), &Options::default(), &mut |_, _| true).unwrap();
    assert_eq!(t.words.len(), 6);
    assert!(t.words[0].end <= t.words[1].start, "the stretched word gives way: {:?}", t.words);
    assert!((t.words[1].start.seconds() - 2.1).abs() < 0.06, "times are the clip's: {:?}", t.words);
    let mut t = heard();
    crate::rough_cut::relisten(&audio, &mut t, &again(2), &Options::default(), &mut |_, _| true).unwrap();
    assert_eq!(t, heard(), "a word or two over noise is not trusted");
}
