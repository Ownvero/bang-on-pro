//! Turns the sound, the words and the findings into a cut.

use crate::sound::Sound;
use crate::speech::Finding;
use crate::{Pacing, Reason, Span, Word};

/// A clip to cut: its length and the length of one frame, in seconds.
#[derive(Clone, Copy, Debug)]
pub struct Clip {
    pub duration: f64,
    pub frame: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Removed {
    pub span: Span,
    pub reason: Reason,
    pub note: String,
    /// What was being said.
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub struct Plan {
    /// In order, apart, and on frame boundaries (the last may end with the clip).
    pub keep: Vec<Span>,
    pub removed: Vec<Removed>,
}

/// A stretch of sound, kept or removed.
struct Piece {
    span: Span,
    keep: bool,
    finding: Option<usize>,
    has_words: bool,
    /// The start or end is a cut made inside continuous speech, so no room is added there.
    hard_start: bool,
    hard_end: bool,
}

/// Plans the cut. A clip with no words is kept whole: there is no performance to find in it.
pub fn plan(clip: Clip, sound: &Sound, words: &[Word], findings: &[Finding], pacing: Pacing) -> Plan {
    if words.is_empty() {
        return Plan { keep: vec![Span::new(0.0, clip.duration)], removed: Vec::new() };
    }
    let mut pieces = split_sound(sound, words, findings);
    keep_breaths(&mut pieces, pacing);
    let keep = on_frames(&regions(&pieces, clip, pacing), clip);
    let removed = describe(clip, &keep, &pieces, findings, words);
    Plan { keep, removed }
}

/// Splits the sound where speech turns from kept to removed.
fn split_sound(sound: &Sound, words: &[Word], findings: &[Finding]) -> Vec<Piece> {
    let mut removed_by: Vec<Option<usize>> = vec![None; words.len()];
    for (fi, f) in findings.iter().enumerate() {
        for r in removed_by.iter_mut().take(f.to + 1).skip(f.from) {
            *r = Some(fi);
        }
    }
    let mut pieces = Vec::new();
    for &span in &sound.spans {
        let inside: Vec<(&Word, Option<usize>)> = words.iter().zip(removed_by.iter().copied()).filter(|(w, _)| span.contains(w.mid())).collect();
        let Some(&(_, first)) = inside.first() else {
            pieces.push(Piece { span, keep: true, finding: None, has_words: false, hard_start: false, hard_end: false });
            continue;
        };
        let (mut start, mut finding, mut hard_start) = (span.start, first, false);
        for pair in inside.windows(2) {
            let [(a, _), (b, next)] = pair else { continue };
            if *next != finding {
                let at = sound.quietest((a.end + b.start) / 2.0, 0.08);
                pieces.push(Piece { span: Span::new(start, at), keep: finding.is_none(), finding, has_words: true, hard_start, hard_end: true });
                (start, finding, hard_start) = (at, *next, true);
            }
        }
        pieces.push(Piece { span: Span::new(start, span.end), keep: finding.is_none(), finding, has_words: true, hard_start, hard_end: false });
    }
    pieces
}

/// Sounds with no words (breaths, lip smacks, room noise) stay only inside kept speech.
fn keep_breaths(pieces: &mut [Piece], pacing: Pacing) {
    for i in 0..pieces.len() {
        if pieces[i].has_words {
            continue;
        }
        let span = pieces[i].span;
        let before = pieces[..i].iter().rfind(|p| p.has_words).is_some_and(|p| p.keep && span.start - p.span.end <= pacing.max_pause);
        let after = pieces[i + 1..].iter().find(|p| p.has_words).is_some_and(|p| p.keep && p.span.start - span.end <= pacing.max_pause);
        pieces[i].keep = before && after;
    }
}

/// Joins kept sound into regions, cutting long pauses down and dropping removed sound.
fn regions(pieces: &[Piece], clip: Clip, pacing: Pacing) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    let mut prev: Option<&Piece> = None;
    let mut removed_between = false;
    for p in pieces {
        if !p.keep {
            removed_between |= p.finding.is_some();
            continue;
        }
        match (prev, out.last_mut()) {
            (Some(q), Some(r)) => {
                let cut_start = if q.hard_end { q.span.end } else { q.span.end + pacing.tail };
                let cut_end = if p.hard_start { p.span.start } else { p.span.start - pacing.lead };
                let short = p.span.start - q.span.end <= pacing.max_pause || cut_end - cut_start < 0.10;
                if short && !removed_between {
                    r.end = p.span.end;
                } else {
                    r.end = cut_start.min(p.span.start);
                    let start = cut_end.max(r.end);
                    out.push(Span::new(start, p.span.end));
                }
            }
            _ => out.push(Span::new(if p.hard_start { p.span.start } else { (p.span.start - pacing.lead).max(0.0) }, p.span.end)),
        }
        prev = Some(p);
        removed_between = false;
    }
    if let (Some(q), Some(r)) = (prev, out.last_mut())
        && !q.hard_end
    {
        r.end = (r.end + pacing.tail).min(clip.duration);
    }
    out
}

/// Lands every edit on a frame boundary, never shrinking kept sound.
fn on_frames(regions: &[Span], clip: Clip) -> Vec<Span> {
    let fd = clip.frame;
    let mut out: Vec<Span> = Vec::new();
    for r in regions {
        let s = Span::new((r.start / fd + 1e-6).floor() * fd, ((r.end / fd - 1e-6).ceil() * fd).min(clip.duration));
        if s.duration() < fd {
            continue;
        }
        match out.last_mut() {
            Some(last) if s.start <= last.end => last.end = last.end.max(s.end),
            _ => out.push(s),
        }
    }
    out
}

/// Every removed span with its reason; a gap that holds several findings reads as several decisions.
fn describe(clip: Clip, keep: &[Span], pieces: &[Piece], findings: &[Finding], words: &[Word]) -> Vec<Removed> {
    let mut gaps = Vec::new();
    let mut t = 0.0;
    for k in keep {
        if k.start - t > 1e-4 {
            gaps.push(Span::new(t, k.start));
        }
        t = k.end;
    }
    if clip.duration - t > 1e-4 {
        gaps.push(Span::new(t, clip.duration));
    }
    let mut out = Vec::new();
    for gap in gaps {
        let found: Vec<(&Piece, usize)> = pieces.iter().filter(|p| !p.keep && p.span.overlaps(&gap)).filter_map(|p| p.finding.map(|f| (p, f))).collect();
        let mut parts = Vec::new();
        let (mut start, mut finding) = (gap.start, found.first().map(|(_, f)| *f));
        for pair in found.windows(2) {
            let [(a, fa), (b, fb)] = pair else { continue };
            if fa != fb {
                let at = (a.span.end + b.span.start) / 2.0;
                parts.push((Span::new(start, at), finding));
                (start, finding) = (at, Some(*fb));
            }
        }
        parts.push((Span::new(start, gap.end), finding));
        for (span, finding) in parts {
            let text = words.iter().filter(|w| span.contains(w.mid())).map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
            let (reason, note) = match finding.and_then(|f| findings.get(f)) {
                Some(f) => (f.reason, f.note.clone()),
                None if span.start < 0.001 || span.end > clip.duration - 0.001 => (Reason::Lead, String::new()),
                None => (Reason::Silence, String::new()),
            };
            out.push(Removed { span, reason, note, text });
        }
    }
    out
}
