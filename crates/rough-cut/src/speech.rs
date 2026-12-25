//! Words: pulled onto the sound they belong to, and the lines that were said twice.

use crate::{Reason, Span, Word, clock};

/// Pulls each word onto the sound the clip actually contains. Recognisers stretch a word's end
/// across the silence after it, and sometimes start a word early.
pub fn align(words: &[Word], sound: &[Span]) -> Vec<Word> {
    words.iter().map(|w| align_word(w, sound)).collect()
}

fn align_word(word: &Word, sound: &[Span]) -> Word {
    let mut w = word.clone();
    let mut spans = sound.iter().skip_while(|s| s.end <= w.start - 0.03);
    let Some(&first) = spans.next() else { return w };
    if first.start >= w.end {
        // The whole word was put in silence. It was said at the next sound, if that's close.
        if first.start - w.end < 2.0 {
            let len = (w.end - w.start).min(first.duration());
            w.start = first.start;
            w.end = w.start + len.max(0.05);
        }
        return w;
    }
    // Its sound: this span plus those that follow with only stop-consonant gaps.
    let mut last = first;
    for &s in spans {
        if s.start >= w.end || s.start - last.end >= 0.25 {
            break;
        }
        last = s;
    }
    if !first.contains(w.start) {
        w.start = first.start.min(w.end - 0.05);
    }
    if w.end > last.end {
        w.end = last.end.max(w.start + 0.05);
    }
    w
}

/// A run of words that is not the performance.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    /// First and last word removed.
    pub from: usize,
    pub to: usize,
    pub reason: Reason,
    pub note: String,
}

/// Lines said again: a run of 4+ words repeated within 25 s, where the first delivery was abandoned
/// or redone. The earlier delivery, and anything between it and the redo, goes.
///
/// Runs until nothing more is found: with a broken-off second go out of the way, the first go and
/// the third are neighbours.
pub fn repeated_takes(words: &[Word]) -> Vec<Finding> {
    let said: Vec<String> = words.iter().map(|w| w.text.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()).collect();
    let mut left: Vec<usize> = (0..words.len()).collect();
    let mut out: Vec<Finding> = Vec::new();
    loop {
        let found = redone(words, &said, &left);
        if found.is_empty() {
            break;
        }
        for &(i, j) in &found {
            let note = format!("Line said again at {}", clock(words[left[j]].start));
            // words of `left` that follow on from each other, so a go already taken out keeps its own reason
            for run in left[i..j].chunk_by(|a, b| a + 1 == *b) {
                if let (Some(&from), Some(&to)) = (run.first(), run.last()) {
                    out.push(Finding { from, to, reason: Reason::RepeatedTake, note: note.clone() });
                }
            }
        }
        left = (0..left.len()).filter(|k| !found.iter().any(|(i, j)| (i..j).contains(&k))).map(|k| left[k]).collect();
    }
    out.sort_by_key(|f| f.from);
    out
}

/// One pass over the words still `left`: where each abandoned delivery starts, and its redo.
fn redone(words: &[Word], said: &[String], left: &[usize]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < left.len() {
        let mut best: Option<(usize, usize)> = None;
        for j in i + 1..left.len() {
            if words[left[j]].start - words[left[i]].start >= 25.0 {
                break;
            }
            let len = left[i..j].iter().zip(&left[j..]).take_while(|(a, b)| !said[**a].is_empty() && said[**a] == said[**b]).count();
            // Only a redo that follows on counts, so a longer match further off can't hide a near one.
            if len >= 4 && j <= i + len + 4 && best.is_none_or(|(_, l)| len > l) {
                best = Some((j, len));
            }
        }
        match best {
            Some((j, _)) => {
                out.push((i, j));
                i = j;
            }
            None => i += 1,
        }
    }
    out
}
