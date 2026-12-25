use filmcraft_rough_cut::plan::{Clip, plan};
use filmcraft_rough_cut::sound::{SAMPLE_RATE, Sound};
use filmcraft_rough_cut::speech::{Finding, align, repeated_takes};
use filmcraft_rough_cut::{Pacing, Reason, Span, Word, check::check};

const CLIP: Clip = Clip { duration: 20.0, frame: 1001.0 / 60000.0 };

/// Phrases of tone over faint room tone, one word each.
fn take(phrases: &[(f64, f64)]) -> (Sound, Vec<Word>) {
    let samples: Vec<f32> = (0..SAMPLE_RATE * 20)
        .map(|i| {
            let t = i as f64 / SAMPLE_RATE as f64;
            let level = if phrases.iter().any(|(a, b)| t >= *a && t < *b) { 0.1 } else { 0.0002 };
            (level * (t * 440.0 * std::f64::consts::TAU).sin()) as f32
        })
        .collect();
    let words = phrases.iter().enumerate().map(|(i, p)| Word { text: format!("w{i}"), start: p.0, end: p.1 }).collect();
    (Sound::measure(&samples), words)
}

fn spoken(text: &str) -> Vec<Word> {
    text.split(' ').enumerate().map(|(i, w)| Word { text: w.into(), start: i as f64 * 0.4, end: i as f64 * 0.4 + 0.3 }).collect()
}

#[test]
fn long_pauses_shrink_and_short_ones_stay() {
    let (sound, words) = take(&[(1.0, 3.0), (3.3, 5.0), (6.5, 8.0)]);
    let p = plan(CLIP, &sound, &words, &[], Pacing::TIGHT);
    assert_eq!(p.keep.len(), 2, "{:?}", p.keep);
    let r = check(&p.keep, &sound, &words, CLIP.duration);
    assert!(r.loud.is_empty() && r.clipped.is_empty(), "{r:?}");
    for k in &p.keep {
        for t in [k.start, k.end] {
            let f = t / CLIP.frame;
            assert!((f - f.round()).abs() < 1e-6, "{t} is off the frame grid");
        }
    }
    let total = |p: Pacing| plan(CLIP, &sound, &words, &[], p).keep.iter().map(Span::duration).sum::<f64>();
    assert!(total(Pacing::PUNCHY) < total(Pacing::TIGHT) && total(Pacing::TIGHT) < total(Pacing::NATURAL));
}

#[test]
fn a_finding_goes_with_its_pause_and_says_why() {
    let (sound, words) = take(&[(1.0, 2.0), (2.6, 3.5), (4.0, 6.0)]);
    let f = Finding { from: 1, to: 1, reason: Reason::FalseStart, note: "test".into() };
    let p = plan(CLIP, &sound, &words, &[f], Pacing::NATURAL);
    assert!(!p.keep.iter().any(|k| k.contains(3.0)));
    let r = p.removed.iter().find(|r| r.reason == Reason::FalseStart).expect("the false start is listed");
    assert_eq!(r.text, "w1");
}

/// The words cover one unbroken sound: the cut has to fall inside it, with no room added that
/// would bring the removed words back.
#[test]
fn a_finding_inside_continuous_speech_is_cut_at_the_join() {
    let (sound, _) = take(&[(1.0, 4.0)]);
    let words: Vec<Word> = (0..3).map(|i| Word { text: format!("w{i}"), start: 1.0 + i as f64, end: 2.0 + i as f64 }).collect();
    let f = Finding { from: 0, to: 0, reason: Reason::FalseStart, note: String::new() };
    let p = plan(CLIP, &sound, &words, &[f], Pacing::NATURAL);
    assert_eq!(p.keep.len(), 1);
    assert!((p.keep[0].start - 2.0).abs() <= 0.08 + CLIP.frame, "{:?}", p.keep);
}

#[test]
fn a_clip_with_no_words_is_kept_whole() {
    let (sound, _) = take(&[(1.0, 2.0), (9.0, 11.0)]);
    let p = plan(CLIP, &sound, &[], &[], Pacing::TIGHT);
    assert_eq!(p.keep, [Span::new(0.0, CLIP.duration)]);
    assert!(plan(CLIP, &Sound::measure(&[]), &[], &[], Pacing::TIGHT).removed.is_empty());
}

#[test]
fn a_line_said_again_is_found_but_a_scripted_phrase_is_not() {
    let found = repeated_takes(&spoken("YouTube now gets twice as much as Netflix . YouTube now gets twice as much as Netflix and nobody"));
    assert_eq!(found.iter().map(|f| (f.from, f.to)).collect::<Vec<_>>(), [(0, 8)]);
    assert!(repeated_takes(&spoken("nobody is making TV for it let me say that again because it is wild")).is_empty());
}

#[test]
fn a_word_put_in_silence_moves_to_the_next_sound() {
    let sound = [Span::new(1.0, 2.0), Span::new(3.5, 4.2)];
    let w = align(&[Word { text: "on".into(), start: 2.6, end: 2.8 }, Word { text: "run".into(), start: 1.5, end: 3.2 }], &sound);
    assert_eq!(w[0].start, 3.5);
    assert_eq!(w[1].end, 2.0, "an end that runs through the silence comes back to the sound");
}

/// Whisper wrote one word over four seconds that held a whole extra take.
#[test]
fn speech_the_transcript_missed_is_reported() {
    let (sound, mut words) = take(&[(1.0, 2.0), (3.0, 7.0), (9.0, 10.0)]);
    let full = check(&[], &sound, &words, CLIP.duration).unheard;
    assert_eq!(full.len(), 1, "a word is not four seconds long: {full:?}");
    assert!((full[0].start - 4.0).abs() < 0.05 && (full[0].end - 7.0).abs() < 0.05, "{full:?}");
    words[1].end = 3.5;
    words.extend([4.0, 5.0, 6.0].map(|t| Word { text: "more".into(), start: t, end: t + 0.9 }));
    words.sort_by(|a, b| a.start.total_cmp(&b.start));
    assert!(check(&[], &sound, &words, CLIP.duration).unheard.is_empty());
}

/// Three goes at a line, the middle one broken off early: the longest match is first against third,
/// but the first go was redone by the second.
#[test]
fn every_go_before_the_last_is_removed() {
    let words = spoken("hey guys welcome to the big masterclass and in this video hey guys welcome to hey guys welcome to the big masterclass in this video");
    let found = repeated_takes(&words);
    assert_eq!(found.iter().map(|f| (f.from, f.to)).collect::<Vec<_>>(), [(0, 10), (11, 14)]);
}
