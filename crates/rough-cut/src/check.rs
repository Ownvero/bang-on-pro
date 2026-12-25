//! Tests a cut against the sound: every edit should sit in quiet, and no word may be clipped.

use crate::sound::Sound;
use crate::{Span, Word};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// Edit points where the sound is above the silence threshold.
    pub loud: Vec<f64>,
    /// Words partly, but not wholly, kept.
    pub clipped: Vec<Word>,
    /// Speech-loud stretches the transcript has no words for. The plan can't know what is said there
    /// (it may be a whole missed take), so someone has to listen.
    pub unheard: Vec<Span>,
    /// Longest silence left inside the cut, in seconds.
    pub longest_pause: f64,
}

pub fn check(keep: &[Span], sound: &Sound, words: &[Word], duration: f64) -> Report {
    let mut r = Report::default();
    for k in keep {
        for (t, inside) in [(k.start, Span::new(k.start, k.start + 0.02)), (k.end, Span::new(k.end - 0.02, k.end))] {
            if t > 0.001 && t < duration - 0.001 && sound.peak_db(inside) >= sound.threshold_db {
                r.loud.push(t);
            }
        }
        let inner: Vec<&Span> = sound.spans.iter().filter(|s| s.overlaps(k)).collect();
        for pair in inner.windows(2) {
            if let [a, b] = pair {
                r.longest_pause = r.longest_pause.max(b.start.min(k.end) - a.end.max(k.start));
            }
        }
    }
    r.unheard = unheard(sound, words);
    let shared = |a: &Span, b: &Span| (a.end.min(b.end) - a.start.max(b.start)).max(0.0);
    for w in words {
        let span = Span::new(w.start, w.end);
        let sounding: Vec<Span> = sound.spans.iter().filter(|s| s.overlaps(&span)).map(|s| Span::new(s.start.max(span.start), s.end.min(span.end))).collect();
        let total: f64 = sounding.iter().map(Span::duration).sum();
        if total <= 0.02 {
            continue;
        }
        let kept: f64 = sounding.iter().flat_map(|s| keep.iter().map(move |k| shared(s, k))).sum();
        if (0.05..0.95).contains(&(kept / total)) {
            r.clipped.push(w.clone());
        }
    }
    r
}

/// The longest a single word is believed to last. Recognisers stretch one word over speech they missed.
const LONGEST_WORD: f64 = 1.0;
/// The shortest wordless stretch worth reporting.
const UNHEARD: f64 = 1.0;

/// See [`Report::unheard`].
pub fn unheard(sound: &Sound, words: &[Word]) -> Vec<Span> {
    let mut out = Vec::new();
    let mut report = |from: f64, to: f64| {
        let s = Span::new(from, to);
        if s.duration() >= UNHEARD && sound.peak_db(s) >= sound.speech_level_db - 6.0 {
            out.push(s);
        }
    };
    for s in &sound.spans {
        let mut from = s.start;
        for w in words.iter().filter(|w| w.end > s.start && w.start < s.end) {
            report(from, w.start);
            from = from.max(w.end.min(w.start + LONGEST_WORD));
        }
        report(from, s.end);
    }
    out
}
