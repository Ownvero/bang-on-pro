//! Sound effects for editing, made by code: nothing is recorded or taken from a library, so they
//! are free to ship and to use. Every sound is the same each time.

use std::f64::consts::TAU;

use crate::biquad::{Biquad, Coeffs, FilterType};

pub const RATE: u32 = 48_000;
const SR: f64 = RATE as f64;

/// One sound that can be made.
#[derive(Clone, Copy, Debug)]
pub struct Sound {
    pub name: &'static str,
    /// What it is for.
    pub about: &'static str,
    /// It builds up to its loudest moment, which is what goes on the picture's; others start there.
    builds: bool,
    make: fn() -> Stereo,
}

/// Left and right samples.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stereo {
    pub left: Vec<f32>,
    pub right: Vec<f32>,
}

pub const SOUNDS: &[Sound] = &[
    Sound {
        name: "Whoosh",
        about: "Something moves in or out quickly: a graphic flies in, a punch-in, a fast cut.",
        builds: true,
        make: || whoosh(0.55, 350.0, 3200.0, 0.45, 1.0),
    },
    Sound {
        name: "Whoosh soft",
        about: "A gentle slide: a label or caption card comes in, a calm transition.",
        builds: true,
        make: || whoosh(0.7, 220.0, 1300.0, 0.5, 0.5),
    },
    Sound {
        name: "Whoosh long",
        about: "A big move: a full-screen title, a change of place or chapter.",
        builds: true,
        make: || whoosh(1.5, 160.0, 4200.0, 0.62, 1.0),
    },
    Sound { name: "Pop", about: "Something small appears: a word, a sticker, one item of a list.", builds: false, make: pop },
    Sound { name: "Tick", about: "A counter runs or a list goes on by one. Short and quiet.", builds: false, make: tick },
    Sound { name: "Click", about: "A mouse click or a button on screen.", builds: false, make: click },
    Sound { name: "Hit", about: "A big word or number lands.", builds: false, make: || hit(0.9, 95.0, 42.0, 0.2) },
    Sound { name: "Hit deep", about: "A dramatic moment: the main title, a reveal. Long tail.", builds: false, make: || hit(2.6, 70.0, 28.0, 0.75) },
    Sound { name: "Bass drop", about: "The ground falls away: bad news, a twist, before silence.", builds: false, make: drop },
    Sound { name: "Riser", about: "Builds up for two seconds. Its end goes on the reveal.", builds: true, make: || riser(2.0) },
    Sound { name: "Riser long", about: "Builds up for four seconds. Its end goes on the reveal.", builds: true, make: || riser(4.0) },
    Sound { name: "Ding", about: "Right, done, a good idea.", builds: false, make: || bells(1.4, &[(0.0, 1318.5)]) },
    Sound {
        name: "Chime",
        about: "Success or a friendly notification. Two notes going up.",
        builds: false,
        make: || bells(1.8, &[(0.0, 987.8), (0.13, 1318.5)]),
    },
    Sound { name: "Sparkle", about: "Something shines, is new or magic.", builds: false, make: sparkle },
    Sound { name: "Wrong", about: "A mistake, a no, a crossed-out item.", builds: false, make: wrong },
    Sound { name: "Glitch", about: "A digital jump: a glitch effect or a hard, techy cut.", builds: false, make: glitch },
];

impl Sound {
    pub fn make(&self) -> Stereo {
        (self.make)()
    }
    /// The moment in it that belongs on the moment in the picture (seconds).
    pub fn lands(&self, made: &Stereo) -> f64 {
        if self.builds { made.loudest() } else { 0.0 }
    }
}

impl Stereo {
    fn new(seconds: f64) -> Self {
        let n = (seconds * SR) as usize;
        Stereo { left: vec![0.0; n], right: vec![0.0; n] }
    }
    /// Adds what `f` gives at each time (seconds from `from`).
    fn add(&mut self, from: f64, mut f: impl FnMut(f64) -> (f64, f64)) {
        let first = (from * SR) as usize;
        for (n, (l, r)) in self.left.iter_mut().zip(&mut self.right).skip(first).enumerate() {
            let (a, b) = f(n as f64 / SR);
            *l += a as f32;
            *r += b as f32;
        }
    }
    /// The loudest sample at 0.89 of full scale, and no click at either end.
    fn finish(mut self) -> Self {
        let peak = self.left.iter().chain(&self.right).fold(0.0f32, |m, x| m.max(x.abs())).max(1e-9);
        let (n, edge) = (self.left.len(), (SR * 0.004) as usize);
        for side in [&mut self.left, &mut self.right] {
            for (i, x) in side.iter_mut().enumerate() {
                let fade = ((i as f32 / 24.0).min((n - i) as f32 / edge as f32)).min(1.0);
                *x *= fade * 0.89 / peak;
            }
        }
        self
    }
    /// Its loudest 10 ms (seconds).
    fn loudest(&self) -> f64 {
        let win = (SR * 0.01) as usize;
        let loud = |a: &[f32]| a.iter().map(|x| x * x).sum::<f32>();
        let best = self.left.chunks(win).zip(self.right.chunks(win)).map(|(a, b)| loud(a) + loud(b)).enumerate().max_by(|a, b| a.1.total_cmp(&b.1));
        best.map_or(0.0, |(n, _)| (n * win) as f64 / SR)
    }
}

/// Noise from -1 to 1, the same every time.
struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        f64::from(self.0) / f64::from(u32::MAX) * 2.0 - 1.0
    }
    /// From `a` to `b`.
    fn between(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * (self.next() * 0.5 + 0.5)
    }
}

/// Noise through a filter that moves.
struct Band {
    noise: Noise,
    state: [Biquad; 2],
    coeffs: Coeffs,
    left: u32,
}

impl Band {
    fn new(seed: u32) -> Self {
        Band { noise: Noise(seed), state: Default::default(), coeffs: Coeffs::design(FilterType::BandPass, SR, 1000.0, 1.0, 0.0), left: 0 }
    }
    fn next(&mut self, freq: f64, q: f64) -> f64 {
        if self.left == 0 {
            self.coeffs = Coeffs::design(FilterType::BandPass, SR, freq.clamp(20.0, 18_000.0), q, 0.0);
            self.left = 32;
        }
        self.left -= 1;
        let x = self.noise.next();
        let x = self.state[0].tick(&self.coeffs, x);
        self.state[1].tick(&self.coeffs, x)
    }
}

/// Rises over `t` in 0 to `top`, falls until 1.
fn swell(t: f64, top: f64) -> f64 {
    let x = if t < top { t / top } else { (1.0 - t) / (1.0 - top) };
    (x.clamp(0.0, 1.0) * std::f64::consts::FRAC_PI_2).sin().powi(3)
}

fn whoosh(seconds: f64, low: f64, high: f64, top: f64, air: f64) -> Stereo {
    let mut out = Stereo::new(seconds);
    let (mut body, mut hiss, mut rumble) = (Band::new(0x1234_5677), Band::new(0x0bad_cafe), Band::new(0x51ab_77e1));
    out.add(0.0, |t| {
        let x = t / seconds;
        let e = swell(x, top);
        // goes up until it passes, then falls a little, as something does that flies by
        let f = low * (high / low).powf(if x < top { x / top } else { 1.0 - 0.55 * (x - top) / (1.0 - top) });
        let s = e * (body.next(f, 0.9) + 0.35 * air * e * hiss.next((f * 2.6).min(11_000.0), 0.6) + 0.5 * rumble.next(f * 0.4, 0.8));
        // passes from left to right
        let pan = 0.5 + 0.35 * ((x - top) * 3.0).tanh();
        (s * (1.0 - pan).sqrt(), s * pan.sqrt())
    });
    out.finish()
}

fn pop() -> Stereo {
    let mut out = Stereo::new(0.16);
    let (mut phase, mut air) = (0.0, Band::new(77_123));
    out.add(0.0, |t| {
        phase += TAU * (310.0 + 620.0 * (1.0 - (-t / 0.018).exp())) / SR;
        let s = phase.sin() * (-t / 0.028).exp() * (1.0 - (-t / 0.0012).exp()) + 0.22 * air.next(2400.0, 0.7) * (-t / 0.006).exp();
        (s, s)
    });
    out.finish()
}

/// A hard thing is struck: a short burst that rings at the given pitches.
fn knock(out: &mut Stereo, at: f64, level: f64, seed: u32, rings: &[(f64, f64, f64)]) {
    let mut air = Band::new(seed);
    out.add(at, |t| {
        if t > 0.25 {
            return (0.0, 0.0);
        }
        let ring: f64 = rings.iter().map(|(f, d, a)| a * (TAU * f * t).sin() * (-t / d).exp()).sum();
        let s = level * (ring + 0.9 * air.next(3600.0, 0.5) * (-t / 0.0025).exp());
        (s, s)
    });
}

fn tick() -> Stereo {
    let mut out = Stereo::new(0.08);
    knock(&mut out, 0.0, 1.0, 5_511, &[(2350.0, 0.006, 0.7), (3900.0, 0.004, 0.3)]);
    out.finish()
}

/// Plastic or metal parts meet: several tiny bursts of noise, each with its own colour, and no pitch.
fn clack(out: &mut Stereo, at: f64, level: f64, seed: u32, bursts: &[(f64, f64, f64, f64)]) {
    for (n, (after, freq, decay, loud)) in bursts.iter().enumerate() {
        let mut band = Band::new(seed.wrapping_add(n as u32 * 7_919));
        let mut other = Band::new(seed.wrapping_add(n as u32 * 104_729 + 1));
        out.add(at + after, |t| {
            if t > decay * 9.0 {
                return (0.0, 0.0);
            }
            let e = level * loud * (-t / decay).exp();
            let s = band.next(*freq, 0.55);
            (e * (s + 0.25 * other.next(freq * 1.4, 0.4)), e * (s - 0.25 * other.next(freq * 1.4, 0.4)))
        });
    }
}

fn click() -> Stereo {
    let mut out = Stereo::new(0.2);
    clack(&mut out, 0.0, 1.0, 9_973, &[(0.0, 5200.0, 0.0016, 1.0), (0.0035, 2600.0, 0.004, 0.6)]);
    clack(&mut out, 0.1, 0.6, 8_887, &[(0.0, 6400.0, 0.0012, 1.0), (0.002, 3300.0, 0.003, 0.5)]);
    out.finish()
}

/// Echoes of a large room, different on both sides: decaying dark noise.
fn room(out: &mut Stereo, seconds: f64, level: f64, freq: f64) {
    let (mut l, mut r) = (Band::new(0x00c0_ffee), Band::new(0x0007_1235));
    out.add(0.0, |t| {
        let e = level * (1.0 - (-t / 0.01).exp()) * (-t / (seconds * 0.22)).exp();
        let f = freq * (0.35 + 0.65 * (-t / (seconds * 0.3)).exp());
        (e * l.next(f, 0.45), e * r.next(f, 0.45))
    });
}

fn hit(seconds: f64, high: f64, low: f64, tail: f64) -> Stereo {
    let mut out = Stereo::new(seconds);
    let mut phase = 0.0;
    let mut slap = Band::new(99_991);
    out.add(0.0, |t| {
        phase += TAU * (low + (high * 2.2 - low) * (-t / 0.035).exp()) / SR;
        // driven a little, so that it is also heard on a phone
        let sub = (phase.sin() * 2.4).tanh() * (-t / (seconds * 0.2)).exp();
        let s = sub + 1.3 * slap.next(900.0, 0.5) * (-t / 0.02).exp() + 0.8 * slap.noise.next() * (-t / 0.0015).exp();
        (s, s)
    });
    room(&mut out, seconds, 1.6 * tail + 0.25, 1400.0);
    out.finish()
}

fn drop() -> Stereo {
    let mut out = Stereo::new(1.8);
    let mut phase = 0.0;
    out.add(0.0, |t| {
        phase += TAU * (34.0 + 130.0 * (-t / 0.32).exp()) / SR;
        let s = (phase.sin() * 1.9).tanh() * (1.0 - (-t / 0.008).exp()) * (1.0 - t / 1.8).powf(1.4);
        (s, s)
    });
    out.finish()
}

fn riser(seconds: f64) -> Stereo {
    let mut out = Stereo::new(seconds + 0.06);
    let (mut l, mut r) = (Band::new(0x7711_aa55), Band::new(0x1199_3377));
    let mut phase = [0.0f64; 4];
    out.add(0.0, |t| {
        let x = (t / seconds).min(1.0);
        let e = x.powf(2.2) * if t > seconds { (-(t - seconds) / 0.012).exp() } else { 1.0 };
        let f = 260.0 * 26f64.powf(x);
        let mut tone = 0.0;
        for (n, p) in phase.iter_mut().enumerate() {
            *p += 110.0 * 8f64.powf(x) * [1.0, 1.006, 1.5, 2.01][n] / SR;
            tone += 0.1 * (p.fract() * 2.0 - 1.0);
        }
        // flutters faster and faster
        let flutter = 1.0 - 0.35 * x * (0.5 + 0.5 * (TAU * (4.0 * t + 5.0 * t * x)).sin());
        (e * flutter * (1.6 * l.next(f, 0.8) + tone), e * flutter * (1.6 * r.next(f, 0.8) + tone))
    });
    out.finish()
}

/// Struck bells: start in seconds and pitch.
fn bells(seconds: f64, notes: &[(f64, f64)]) -> Stereo {
    let mut out = Stereo::new(seconds);
    for (from, f) in notes {
        out.add(*from, |t| {
            let part = |m: f64, a: f64, d: f64| a * (TAU * f * m * t).sin() * (-t / d).exp();
            let s = part(1.0, 1.0, 0.36) + part(2.003, 0.42, 0.2) + part(3.01, 0.2, 0.1) + part(5.41, 0.14, 0.04) + part(8.9, 0.07, 0.015);
            let wide = part(1.0017, 0.35, 0.4);
            let on = 1.0 - (-t / 0.0008).exp();
            (on * (s + wide), on * (s - wide))
        });
    }
    out.finish()
}

fn sparkle() -> Stereo {
    let mut out = Stereo::new(1.5);
    let mut by = Noise(777_421);
    // notes of one chord only, so that it never sounds wrong
    let notes = [2093.0, 2637.0, 3136.0, 4186.0, 5274.0, 6272.0];
    for n in 0..16 {
        let f = notes[(n * 5 + (by.between(0.0, 3.0) as usize)) % notes.len()];
        let (pan, level) = (by.between(0.15, 0.85), 1.0 - n as f64 * 0.045);
        out.add(n as f64 * 0.045 + by.between(0.0, 0.02), |t| {
            let s = level * ((TAU * f * t).sin() + 0.25 * (TAU * f * 2.76 * t).sin()) * (1.0 - (-t / 0.001).exp()) * (-t / 0.13).exp();
            (s * (1.0 - pan).sqrt(), s * pan.sqrt())
        });
    }
    out.finish()
}

fn wrong() -> Stereo {
    let mut out = Stereo::new(0.62);
    for (from, f, d) in [(0.0, 196.0, 0.16), (0.2, 147.0, 0.32)] {
        let mut soft = 0.0;
        out.add(from, |t| {
            if t > d + 0.06 {
                return (0.0, 0.0);
            }
            let raw = ((t * f).fract() * 2.0 - 1.0) + ((t * f * 1.01).fract() * 2.0 - 1.0);
            soft += 0.16 * (raw - soft);
            let e = (1.0 - (-t / 0.004).exp()) * if t > d { (-(t - d) / 0.012).exp() } else { 1.0 };
            (soft * e, soft * e)
        });
    }
    out.finish()
}

fn glitch() -> Stereo {
    let mut out = Stereo::new(0.5);
    let mut by = Noise(31_415_927);
    let mut at = 0.0;
    while at < 0.42 {
        let (long, f, kind) = (by.between(0.012, 0.05), by.between(90.0, 2600.0), by.next());
        let (pan, level) = (by.between(0.2, 0.8), by.between(0.4, 1.0));
        let mut held = (0usize, 0.0);
        let mut noise = Noise(1 + (at * 1e6) as u32);
        out.add(at, |t| {
            if t > long {
                return (0.0, 0.0);
            }
            // a few samples held, as from a broken file
            let n = (t * SR / 9.0) as usize;
            if n != held.0 || t == 0.0 {
                held = (
                    n,
                    if kind > 0.2 {
                        noise.next()
                    } else if (t * f).fract() < 0.5 {
                        1.0
                    } else {
                        -1.0
                    },
                );
            }
            (level * held.1 * (1.0 - pan), level * held.1 * pan)
        });
        at += long + if by.next() > 0.3 { by.between(0.01, 0.04) } else { 0.0 };
    }
    out.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sound_is_heard_ends_quietly_and_is_the_same_each_time() {
        for x in SOUNDS {
            let s = x.make();
            assert_eq!(s, x.make(), "{}", x.name);
            let peak = |v: &[f32]| v.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            let loud = peak(&s.left).max(peak(&s.right));
            assert!(s.left.iter().chain(&s.right).all(|x| x.is_finite()) && (0.5..1.0).contains(&loud), "{} {loud}", x.name);
            assert!(peak(&s.left[s.left.len() - 8..]) < 0.02 && s.left[0].abs() < 0.05, "{} clicks", x.name);
        }
    }

    #[test]
    fn a_riser_lands_at_its_end_and_a_hit_at_its_start() {
        let of = |name: &str| SOUNDS.iter().find(|s| s.name == name).unwrap();
        let r = of("Riser").make();
        assert!(of("Riser").lands(&r) > r.left.len() as f64 / SR * 0.8);
        assert!(of("Hit").make().loudest() < 0.1);
    }
}
