//! Measures the real audio: where there is sound and where there is room tone.

use crate::Span;

pub const SAMPLE_RATE: usize = 16_000;
/// Seconds per envelope value.
pub const HOP: f64 = 0.01;
const WINDOW: f64 = 0.02;
const HOP_N: usize = 160;
const WINDOW_N: usize = 320;

/// The loudness of a clip and the spans that hold sound.
#[derive(Clone, Debug)]
pub struct Sound {
    /// Loudness in dBFS, one value per [`HOP`].
    pub envelope: Vec<f32>,
    pub noise_floor_db: f32,
    pub speech_level_db: f32,
    pub threshold_db: f32,
    pub spans: Vec<Span>,
}

impl Sound {
    /// Measures mono [`SAMPLE_RATE`] samples.
    pub fn measure(samples: &[f32]) -> Sound {
        let envelope: Vec<f32> = samples
            .windows(WINDOW_N)
            .step_by(HOP_N)
            .map(|w| {
                let rms = (w.iter().map(|s| s * s).sum::<f32>() / WINDOW_N as f32).sqrt();
                if rms > 1e-7 { 20.0 * rms.log10() } else { -140.0 }
            })
            .collect();
        let mut sorted = envelope.clone();
        sorted.sort_by(f32::total_cmp);
        let pct = |p: f64| sorted.get(((sorted.len() as f64 * p) as usize).min(sorted.len().saturating_sub(1))).copied().unwrap_or(-100.0);
        let (floor, level) = (pct(0.10), pct(0.90));
        // 40% of the way from room tone to speech, at least 8 dB above room tone. The room kept
        // around every cut protects soft word endings that dip below it.
        let threshold = floor + (0.40 * (level - floor)).max(8.0);

        let mut spans: Vec<Span> = Vec::new();
        let mut run: Option<usize> = None;
        for f in 0..=envelope.len() {
            let loud = envelope.get(f).is_some_and(|&db| db >= threshold);
            match run {
                None if loud => run = Some(f),
                Some(s) if !loud => {
                    let sp = Span::new(s as f64 * HOP, f as f64 * HOP + WINDOW);
                    // Bridge tiny dips inside words (stop consonants).
                    match spans.last_mut() {
                        Some(last) if sp.start - last.end < 0.12 => last.end = last.end.max(sp.end),
                        _ => spans.push(sp),
                    }
                    run = None;
                }
                _ => {}
            }
        }
        // Drop isolated clicks.
        spans.retain(|s| s.duration() >= 0.07);
        Sound { envelope, noise_floor_db: floor, speech_level_db: level, threshold_db: threshold, spans }
    }

    /// The loudest point inside a span.
    pub fn peak_db(&self, span: Span) -> f32 {
        let a = (span.start / HOP).max(0.0) as usize;
        let b = ((span.end / HOP).ceil().max(0.0) as usize).min(self.envelope.len());
        self.envelope.get(a..b).unwrap_or_default().iter().copied().fold(-140.0, f32::max)
    }

    /// The time of the quietest point within `radius` of `t`.
    pub(crate) fn quietest(&self, t: f64, radius: f64) -> f64 {
        let lo = ((t - radius) / HOP).max(0.0) as usize;
        let hi = (((t + radius) / HOP).max(0.0) as usize + 1).min(self.envelope.len());
        let mut best: Option<(usize, f32)> = None;
        for (i, &db) in self.envelope.get(lo..hi).unwrap_or_default().iter().enumerate() {
            if best.is_none_or(|(_, b)| db < b) {
                best = Some((lo + i, db));
            }
        }
        best.map_or(t, |(i, _)| i as f64 * HOP + HOP / 2.0)
    }
}
