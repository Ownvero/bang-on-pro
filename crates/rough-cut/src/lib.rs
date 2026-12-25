//! Bang On rough cut, ported from Bang On Pro's Swift `CutEngine`.
//!
//! Pure logic, no project or media types: sound ([`sound`]) and words ([`speech`]) go in, the spans
//! to keep and a reason for every span removed ([`plan`]) come out. [`check`] then tests the cut
//! against the sound it was made from. Times are seconds in the clip.
//!
//! Cut points come from the measured sound, never from transcript timings alone: a recogniser's
//! word ends often run on through the silence after them.

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable))]

pub mod check;
pub mod plan;
pub mod sound;
pub mod speech;

/// A stretch of a clip, in seconds; the end is not part of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub start: f64,
    pub end: f64,
}

impl Span {
    pub fn new(start: f64, end: f64) -> Self {
        Self { start, end }
    }
    pub fn duration(&self) -> f64 {
        self.end - self.start
    }
    pub fn contains(&self, t: f64) -> bool {
        t >= self.start && t < self.end
    }
    pub fn overlaps(&self, o: &Span) -> bool {
        self.start < o.end && o.start < self.end
    }
}

/// A spoken word.
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub text: String,
    pub start: f64,
    pub end: f64,
}

impl Word {
    fn mid(&self) -> f64 {
        (self.start + self.end) / 2.0
    }
}

/// Why a span was left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// Dead air between phrases.
    Silence,
    /// Before the first kept word or after the last.
    Lead,
    FalseStart,
    /// An earlier delivery of a line said again later.
    RepeatedTake,
    /// Chatter that is not part of the piece.
    OffScript,
    Filler,
}

impl Reason {
    pub fn id(self) -> &'static str {
        match self {
            Reason::Silence => "silence",
            Reason::Lead => "lead",
            Reason::FalseStart => "falseStart",
            Reason::RepeatedTake => "repeatedTake",
            Reason::OffScript => "offScript",
            Reason::Filler => "filler",
        }
    }
}

/// How tight the cut is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pacing {
    /// Pauses longer than this get cut down.
    pub max_pause: f64,
    /// Room kept after the last sound of a phrase.
    pub tail: f64,
    /// Room kept before the first sound of the next phrase.
    pub lead: f64,
}

impl Pacing {
    pub const NATURAL: Pacing = Pacing { max_pause: 0.70, tail: 0.20, lead: 0.16 };
    pub const TIGHT: Pacing = Pacing { max_pause: 0.42, tail: 0.13, lead: 0.10 };
    pub const PUNCHY: Pacing = Pacing { max_pause: 0.28, tail: 0.09, lead: 0.07 };

    pub fn from_name(name: &str) -> Option<Pacing> {
        match name {
            "natural" => Some(Self::NATURAL),
            "tight" => Some(Self::TIGHT),
            "punchy" => Some(Self::PUNCHY),
            _ => None,
        }
    }
}

/// `m:ss.t`, for notes.
pub(crate) fn clock(t: f64) -> String {
    let tenths = (t.max(0.0) * 10.0).round() as u64;
    format!("{}:{:02}.{}", tenths / 600, tenths / 10 % 60, tenths % 10)
}
