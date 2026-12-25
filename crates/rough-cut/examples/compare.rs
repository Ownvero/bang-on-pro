//! `compare <clip.json> <mono16k.s16le>`: checks a cut against one made by Bang On Pro on the same
//! sound and words. The JSON holds `duration`, `frame`, `raw` / `words` (`[text, start, end]`),
//! `spans`, `findings` (`[from, to]`) and `keep` by pacing.

use filmcraft_rough_cut::{Pacing, Span, Word, plan, sound::Sound, speech};
use serde_json::Value;

fn words(v: &Value) -> Vec<Word> {
    v.as_array().unwrap().iter().map(|w| Word { text: w[0].as_str().unwrap().into(), start: w[1].as_f64().unwrap(), end: w[2].as_f64().unwrap() }).collect()
}
fn worst(a: &[(f64, f64)], b: &[(f64, f64)]) -> f64 {
    if a.len() != b.len() {
        return f64::INFINITY;
    }
    a.iter().zip(b).map(|(x, y)| (x.0 - y.0).abs().max((x.1 - y.1).abs())).fold(0.0, f64::max)
}
fn pairs(v: &Value) -> Vec<(f64, f64)> {
    v.as_array().unwrap().iter().map(|p| (p[0].as_f64().unwrap(), p[1].as_f64().unwrap())).collect()
}

fn main() {
    let mut args = std::env::args().skip(1);
    let v: Value = serde_json::from_slice(&std::fs::read(args.next().unwrap()).unwrap()).unwrap();
    let pcm = std::fs::read(args.next().unwrap()).unwrap();
    let samples: Vec<f32> = pcm.as_chunks::<2>().0.iter().map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0).collect();
    let sound = Sound::measure(&samples);
    let spans = |s: &[Span]| s.iter().map(|s| (s.start, s.end)).collect::<Vec<_>>();
    let w = speech::align(&words(&v["raw"]), &sound.spans);
    let times = |w: &[Word]| w.iter().map(|w| (w.start, w.end)).collect::<Vec<_>>();
    let found = speech::repeated_takes(&w);
    let f: Vec<(f64, f64)> = found.iter().map(|f| (f.from as f64, f.to as f64)).collect();
    let clip = plan::Clip { duration: v["duration"].as_f64().unwrap(), frame: v["frame"].as_f64().unwrap() };
    print!(
        "{} words, worst difference in s: sound {:.6}, words {:.6}, repeats {:.0}",
        w.len(),
        worst(&spans(&sound.spans), &pairs(&v["spans"])),
        worst(&times(&w), &times(&words(&v["words"]))),
        worst(&f, &pairs(&v["findings"]))
    );
    for (name, p) in [("natural", Pacing::NATURAL), ("tight", Pacing::TIGHT), ("punchy", Pacing::PUNCHY)] {
        let keep = plan::plan(clip, &sound, &w, &found, p).keep;
        print!(", {name} {} cuts {:.6}", keep.len(), worst(&spans(&keep), &pairs(&v["keep"][name])));
        let r = filmcraft_rough_cut::check::check(&keep, &sound, &w, clip.duration);
        print!(" (loud/chopped {}/{} was {})", r.loud.len(), r.clipped.len(), v["check"][name]);
    }
    println!();
}
