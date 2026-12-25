//! Motion graphics the AI assistant designs: the timeline's side of them.
//!
//! Asking for one prepares its folder and footage stills ([`order`]) without cluttering the
//! timeline with empty placeholder clips. When the design is ready it is placed on the timeline
//! ([`finish`]) as one undo step. Revising an existing graphic keeps the old version on the
//! timeline until the new one replaces it. The design itself is made elsewhere
//! (`filmcraft-assistant`) from the [`Order`].
//!
//! A graphic is a folder: `graphic.json` ([`Design`]), and for every version `v<n>.mov` (ProRes 4444
//! with alpha) and `v<n>.html` (the page it was drawn from). Nothing is ever overwritten, so an older
//! version is a swap away ([`use_version`]). A clip is a graphic when its media is such a file.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::json;

use filmcraft_project::{ClipId, ItemId, ItemKind, MediaRef, Project, SequenceSettings, TrackItem};
use filmcraft_time::{FrameRate, Tick};

use crate::{EngineError, Result, Session};

/// Shortest and longest graphic, in seconds.
const LENGTH: std::ops::RangeInclusive<f64> = 0.5..=60.0;
/// Frames of the footage the designer sees, and their longest side.
const STILLS: usize = 6;
const STILL_SIDE: f32 = 960.0;
const ABOUT: &str = "graphic.json";
const PICTURES: &[&str] = &["png", "jpg", "jpeg", "webp", "svg", "gif"];

/// What is known of a graphic, beside its versions' files.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Design {
    pub name: String,
    /// What was asked for, first the graphic itself, then each change.
    pub asked: Vec<String>,
    /// How many versions there are.
    pub versions: usize,
    /// Pictures it may show, in its folder.
    #[serde(default)]
    pub pictures: Vec<String>,
}

impl Design {
    pub fn read(folder: &Path) -> Option<Design> {
        serde_json::from_slice(&std::fs::read(folder.join(ABOUT)).ok()?).ok()
    }
    pub fn write(&self, folder: &Path) -> std::io::Result<()> {
        filmcraft_format::atomic_write(&folder.join(ABOUT), &serde_json::to_vec_pretty(self).unwrap_or_default())
    }
}

pub fn movie(folder: &Path, version: usize) -> PathBuf {
    folder.join(format!("v{version}.mov"))
}
pub fn page(folder: &Path, version: usize) -> PathBuf {
    folder.join(format!("v{version}.html"))
}

/// A frame of the footage under the graphic, without it: opaque RGBA.
#[derive(Clone, Debug, PartialEq)]
pub struct Still {
    /// Seconds from the graphic's start.
    pub at: f64,
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

/// Everything the designer needs.
#[derive(Clone, Debug)]
pub struct Order {
    /// The sequence this graphic belongs to.
    pub sequence: ItemId,
    /// The existing clip being replaced (`None` for a new graphic, placed only when finished).
    pub clip: Option<ClipId>,
    /// What that existing clip shows until then (`None` for a new graphic).
    pub shows: Option<ItemId>,
    pub folder: PathBuf,
    pub design: Design,
    /// The version to change; `None` for a new graphic.
    pub from: Option<usize>,
    pub width: u32,
    pub height: u32,
    pub rate: FrameRate,
    pub frames: i64,
    /// What is said meanwhile: start and end in seconds from the graphic's start.
    pub words: Vec<(f64, f64, String)>,
    pub stills: Vec<Still>,
    /// The page of the newest other graphic, whose look this one should share.
    pub like: Option<String>,
    /// Frames (PNG) of a video the user likes, showing the kind of graphic to make.
    pub looks: Vec<Vec<u8>>,
    /// Where it starts on the timeline (seconds).
    pub start: f64,
    /// Graphics still being made that are on screen at the same time: start and end in seconds from
    /// this one's start, and what was asked for.
    pub beside: Vec<(f64, f64, String)>,
}

impl Order {
    /// Leave room for `others`, which the stills can't show yet.
    pub fn mind<'a>(&mut self, others: impl Iterator<Item = &'a Order>) {
        for o in others.filter(|o| o.folder != self.folder) {
            let (a, b) = ((o.start - self.start).max(0.0), (o.start + o.seconds() - self.start).min(self.seconds()));
            if b > a {
                self.beside.push((a, b, o.design.asked.join(" Then: ")));
            }
        }
    }
    pub fn seconds(&self) -> f64 {
        self.rate.tick_of(self.frames).seconds()
    }
    /// The number the finished version gets.
    pub fn version(&self) -> usize {
        self.design.versions + 1
    }
}

fn no(e: impl Into<String>) -> EngineError {
    EngineError::Other(e.into())
}

fn length(seconds: f64) -> Result<f64> {
    if LENGTH.contains(&seconds) { Ok(seconds) } else { Err(no("a graphic lasts between 0.5 and 60 seconds")) }
}

/// The folder of the graphic the project item `item` is, and which version.
pub fn shown(p: &Project, item: ItemId) -> Option<(PathBuf, usize)> {
    named(p, item).filter(|(f, _)| f.join(ABOUT).is_file())
}

/// The version a graphic's clip shows, going by its file's name only.
pub fn version_of(p: &Project, clip: ClipId) -> Option<usize> {
    Some(named(p, clip_in(p, clip)?.1.item)?.1)
}

/// Where a clip is: its sequence and its middle, where a graphic has come in.
pub fn place_of(p: &Project, clip: ClipId) -> Option<(ItemId, Tick)> {
    clip_in(p, clip).map(|(q, c)| (q, c.start + Tick(c.duration.0 / 2)))
}

fn named(p: &Project, item: ItemId) -> Option<(PathBuf, usize)> {
    let (_, m, _) = p.resolve_media(item)?;
    let MediaRef::File { path } = &m.media else { return None };
    let path = Path::new(path);
    let version = path.file_name()?.to_str()?.strip_prefix('v')?.strip_suffix(".mov")?.parse().ok()?;
    Some((path.parent()?.to_path_buf(), version))
}

fn clip_in(p: &Project, clip: ClipId) -> Option<(ItemId, &TrackItem)> {
    p.sequences().find_map(|q| Some((q.id, q.as_sequence()?.find_item(clip)?.1)))
}

/// Whether the target of an order is still valid: for a new graphic, its sequence still exists;
/// for a change, its clip is still on a timeline showing what it did.
pub fn wanted(s: &Session, o: &Order) -> bool {
    match (o.clip, o.shows) {
        (Some(clip), Some(shows)) => clip_in(&s.project, clip).is_some_and(|(_, c)| c.item == shows),
        _ => s.project.sequence(o.sequence).is_some(),
    }
}

fn home(s: &Session) -> Result<PathBuf> {
    beside(s, "graphics", "Motion Graphics")
}

/// A folder beside the project named after it and `kind`, or `own` among the app's own files while
/// the project was never saved.
pub fn beside(s: &Session, kind: &str, own: &str) -> Result<PathBuf> {
    let saved = s.path.as_deref().map(Path::new).and_then(|p| Some(p.parent()?.join(format!("{} {kind}", p.file_stem()?.to_string_lossy()))));
    let own = || s.persistence.as_ref().map(|p| p.data_dir.clone()).or_else(crate::autosave::default_data_dir).map(|d| d.join(own));
    let dir = saved.or_else(own).ok_or_else(|| no("there is no folder to keep files in: save the project first"))?;
    // the project stores where its files are, which must hold wherever the app is started next time
    std::path::absolute(&dir).map_err(|e| no(format!("{}: {e}", dir.display())))
}

fn new_folder(s: &Session, name: &str) -> Result<PathBuf> {
    let home = home(s)?;
    let safe: String = name.chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { ' ' }).collect();
    let safe = safe.split_whitespace().collect::<Vec<_>>().join(" ");
    let safe: String = if safe.is_empty() { "Graphic".into() } else { safe.chars().take(60).collect() };
    let fail = |e: std::io::Error| no(format!("{}: {e}", home.display()));
    std::fs::create_dir_all(&home).map_err(fail)?;
    for n in 1..10_000 {
        let dir = home.join(if n == 1 { safe.clone() } else { format!("{safe} {n}") });
        match std::fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(fail(e)),
        }
    }
    Err(no("there are too many graphics of that name"))
}

/// The lowest video track with nothing on it or above it between `a` and `b`, so that the graphic
/// shows over the picture.
fn free_track(s: &Session, seq: ItemId, a: Tick, b: Tick) -> Option<usize> {
    let q = s.project.sequence(seq)?;
    let mut free = None;
    for (n, t) in q.video_tracks.iter().enumerate().rev() {
        if t.items.iter().any(|i| i.start < b && i.end() > a) {
            break;
        }
        if !t.locked && !t.muted {
            free = Some(n);
        }
    }
    free
}

/// Prepare a new graphic and say what to design, without adding a placeholder to the timeline.
/// `pictures` are project items it may show.
pub fn order(s: &mut Session, name: &str, what: &str, from: f64, seconds: f64, pictures: &[ItemId]) -> Result<Order> {
    let seq = s.state.active_sequence.ok_or(EngineError::NoSequence)?;
    let end = s.project.sequence(seq).ok_or(EngineError::NoSequence)?.duration();
    let seconds = length(seconds)?;
    if !(from.is_finite() && from >= 0.0) || Tick::from_seconds_f64(from) > end {
        return Err(no(format!("the timeline is {:.2} s long; `from` lies outside it", end.seconds())));
    }
    let name = if name.trim().is_empty() { "Graphic" } else { name.trim() };
    let mut copies = Vec::new();
    for id in pictures {
        let found = s.project.resolve_media(*id).and_then(|(_, m, _)| if let MediaRef::File { path } = &m.media { Some(PathBuf::from(path)) } else { None });
        let ext = |p: &PathBuf| p.extension().map(|e| e.to_string_lossy().to_lowercase()).filter(|e| PICTURES.contains(&e.as_str()));
        let path = found.filter(|p| ext(p).is_some()).ok_or_else(|| no(format!("item {} is not a picture file (PNG, JPEG, WebP, SVG, GIF)", id.0)))?;
        copies.push((format!("picture-{}.{}", copies.len() + 1, ext(&path).unwrap_or_default()), path));
    }
    let folder = new_folder(s, name)?;
    for (to, path) in &copies {
        std::fs::copy(path, folder.join(to)).map_err(|e| no(format!("{}: {e}", path.display())))?;
    }
    let design = Design { name: name.into(), asked: vec![what.trim().into()], versions: 0, pictures: copies.into_iter().map(|c| c.0).collect() };
    design.write(&folder).map_err(|e| no(e.to_string()))?;

    let rate = s.sequence_rate();
    let (a, b) = (rate.snap_nearest(Tick::from_seconds_f64(from)), rate.snap_nearest(Tick::from_seconds_f64(from + seconds)));
    describe_at(s, seq, None, None, a, b - a, folder, design, None)
}

/// The same graphic with a change; `seconds` also changes its length.
pub fn order_change(s: &Session, clip: ClipId, change: &str, seconds: Option<f64>) -> Result<Order> {
    let (seq, c) = clip_in(&s.project, clip).ok_or_else(|| no(format!("there is no clip {}", clip.0)))?;
    let (folder, version) = shown(&s.project, c.item).ok_or_else(|| no(format!("clip {} is not a finished motion graphic made here", clip.0)))?;
    let mut design = Design::read(&folder).ok_or_else(|| no("the graphic's folder can't be read"))?;
    if !page(&folder, version).is_file() {
        return Err(no("the page this graphic was drawn from is gone, so it can't be changed; make a new one"));
    }
    design.asked.push(change.trim().into());
    let full = s.project.item(c.item).map(|i| i.duration());
    let length = seconds.map(length).transpose()?.map(Tick::from_seconds_f64).or(full).unwrap_or(c.duration);
    describe_at(s, seq, Some(clip), Some(c.item), c.start - c.source_in, length, folder, design, Some(version))
}

/// Retry a new graphic that failed before being placed on the timeline.
pub fn order_again(s: &Session, sequence: Option<ItemId>, folder: &Path, from: f64, seconds: f64) -> Result<Order> {
    let seq = sequence.or(s.state.active_sequence).ok_or(EngineError::NoSequence)?;
    let q = s.project.sequence(seq).ok_or(EngineError::NoSequence)?;
    let design = Design::read(folder).ok_or_else(|| no("the graphic's folder can't be read"))?;
    if design.versions > 0 {
        return Err(no("that graphic is already there"));
    }
    let seconds = length(seconds)?;
    let rate = q.settings.frame_rate;
    let (a, b) = (rate.snap_nearest(Tick::from_seconds_f64(from.max(0.0))), rate.snap_nearest(Tick::from_seconds_f64(from.max(0.0) + seconds)));
    describe_at(s, seq, None, None, a, b - a, folder.into(), design, None)
}

#[allow(clippy::too_many_arguments)]
fn describe_at(
    s: &Session,
    seq: ItemId,
    clip: Option<ClipId>,
    shows: Option<ItemId>,
    start: Tick,
    length: Tick,
    folder: PathBuf,
    design: Design,
    from: Option<usize>,
) -> Result<Order> {
    let q = s.project.sequence(seq).ok_or(EngineError::NoSequence)?;
    let (width, height, rate) = (q.settings.width, q.settings.height, q.settings.frame_rate);
    let frames = rate.frame_at(rate.snap_nearest(length)).max(1);
    let length = rate.tick_of(frames);

    let bare = if let Some(shows) = shows {
        let mut bare = (*s.project).clone();
        if let Some(q) = bare.sequence_mut(seq) {
            // all its parts, when it was cut
            q.all_tracks_mut().flat_map(|t| &mut t.items).filter(|i| i.item == shows).for_each(|i| i.enabled = false);
        }
        std::sync::Arc::new(bare)
    } else {
        s.project.clone()
    };
    let provider = s.media.provider(bare.clone(), s.services.clone());
    let opts = filmcraft_render::RenderOptions { scale: (STILL_SIDE / width.max(height) as f32).min(1.0), captions: true, ..Default::default() };
    let stills = (0..STILLS)
        .map(|n| {
            let at = rate.snap_nearest(Tick((length.0 as f64 * (n as f64 + 0.5) / STILLS as f64) as i64));
            let i = filmcraft_render::render_sequence(&bare, seq, (start + at).max(Tick::ZERO), opts, &provider);
            Still { at: at.seconds(), width: i.w, height: i.h, rgba: i.over_black_rgba8() }
        })
        .collect();

    // only what is open is heard; a clip elsewhere is designed without the words
    let heard = if s.state.active_sequence == Some(seq) { crate::assistant::heard_words(s) } else { Vec::new() };
    let words = heard
        .iter()
        .filter(|w| w.end > start && w.start < start + length)
        .map(|w| ((w.start - start).seconds().max(0.0), (w.end - start).min(length).seconds(), w.text.trim().to_string()))
        .collect();
    let like = if from.is_some() { None } else { newest_page(s, &folder) };
    Ok(Order {
        sequence: seq,
        clip,
        shows,
        folder,
        design,
        from,
        width,
        height,
        rate,
        frames,
        words,
        stills,
        like,
        looks: Vec::new(),
        start: start.seconds(),
        beside: Vec::new(),
    })
}

/// The page of the graphic made last in this project.
fn newest_page(s: &Session, but: &Path) -> Option<String> {
    let made = s.project.items.keys().rev().find_map(|i| shown(&s.project, *i).filter(|(f, _)| f != but))?;
    std::fs::read_to_string(page(&made.0, made.1)).ok()
}

/// The bin graphics are kept in, made when there is none.
fn bin(s: &mut Session) -> Result<u64> {
    const NAME: &str = "Motion graphics";
    let there = s.project.root.children.iter().find_map(|c| match c {
        filmcraft_project::BinEntry::Bin(b) if b.name == NAME => Some(b.id.0),
        _ => None,
    });
    match there {
        Some(b) => Ok(b),
        None => s.edit("New Bin", |p, _| Ok(p.add_bin(NAME, None).0)),
    }
}

/// The project's item for a version, imported when it is not there yet.
fn item_of(s: &mut Session, folder: &Path, version: usize, name: &str) -> Result<ItemId> {
    let there = s
        .project
        .items
        .iter()
        .find(|(id, i)| matches!(i.kind, ItemKind::Media(_)) && shown(&s.project, **id).is_some_and(|x| x == (folder.to_path_buf(), version)));
    if let Some((id, _)) = there {
        return Ok(*id);
    }
    let path = movie(folder, version).to_string_lossy().into_owned();
    let bin = bin(s)?;
    let id = crate::commands::import_streamed(s, &path, Some(filmcraft_project::BinId(bin)))?;
    let title = if version == 1 { name.to_string() } else { format!("{name} (version {version})") };
    s.edit("Name", |p, _| {
        if let Some(i) = p.item_mut(id) {
            i.name = title;
        }
        Ok(())
    })?;
    Ok(id)
}

/// Make the clips in `clips` show `item`. Their place, length, effects and keyframes stay.
fn swap(p: &mut Project, item: ItemId, name: &str, length: Option<Tick>, is: impl Fn(&TrackItem) -> bool) -> usize {
    let most = p.item(item).map(|i| i.duration()).unwrap_or_default();
    let sequences: Vec<ItemId> = p.sequences().map(|q| q.id).collect();
    let mut done = 0;
    for q in sequences {
        let Some(q) = p.sequence_mut(q) else { continue };
        for t in q.all_tracks_mut() {
            for n in 0..t.items.len() {
                if !is(&t.items[n]) {
                    continue;
                }
                let next = t.items.get(n + 1).map_or(Tick(i64::MAX), |i| i.start);
                let i = &mut t.items[n];
                i.item = item;
                i.name = name.to_string();
                if let Some(d) = length {
                    i.source_in = Tick::ZERO;
                    i.duration = d.min(next - i.start);
                }
                i.source_in = i.source_in.min((most - i.duration).max(Tick::ZERO));
                i.duration = i.duration.min(most - i.source_in);
                done += 1;
            }
        }
    }
    done
}

/// The design is ready: place it on the timeline (for a new graphic) or replace the existing
/// version in place. One undo step. Returns the timeline clip id.
pub fn finish(s: &mut Session, o: &Order) -> Result<ClipId> {
    let (name, version) = (o.design.name.clone(), o.version());
    let length = o.rate.tick_of(o.frames);
    if !wanted(s, o) {
        return Err(no(if o.clip.is_some() { "its clip is no longer on the timeline" } else { "its sequence is no longer in the project" }));
    }
    if let (Some(clip), Some(shows)) = (o.clip, o.shows) {
        s.edit_group(&format!("Motion graphic: {name}"), |s| {
            let item = item_of(s, &o.folder, version, &name)?;
            s.edit("Show", |p, _| {
                let changed = clip_in(p, clip).is_some_and(|(_, c)| p.item(shows).is_none_or(|i| i.duration() != length) && c.source_in == Tick::ZERO);
                swap(p, item, &name, changed.then_some(length), |i| i.id == clip);
                Ok(())
            })
        })?;
        return Ok(clip);
    }
    let a = o.rate.snap_nearest(Tick::from_seconds_f64(o.start.max(0.0)));
    let b = a + length;
    let track = free_track(s, o.sequence, a, b).map_or_else(|| json!("new"), |n| json!(format!("V{}", n + 1)));
    let selection = s.state.selection.clone();
    let prev_seq = s.state.active_sequence;
    s.state.active_sequence = Some(o.sequence);
    let placed = s.edit_group(&format!("Motion graphic: {name}"), |s| {
        let item = item_of(s, &o.folder, version, &name)?;
        let put = s.execute("timeline.place", json!({"item": item.0, "track": track, "time": a.0, "duration": length.0, "audio": false}))?;
        let clip = put["clips"].get(0).and_then(serde_json::Value::as_u64).ok_or_else(|| no("the graphic found no place on the timeline"))?;
        Ok(ClipId(clip))
    });
    s.state.active_sequence = prev_seq;
    s.state.selection = selection;
    placed
}

/// Show another version of the graphic `clip` shows.
pub fn use_version(s: &mut Session, clip: ClipId, version: usize) -> Result<()> {
    let (_, c) = clip_in(&s.project, clip).ok_or_else(|| no(format!("there is no clip {}", clip.0)))?;
    let (folder, now) = shown(&s.project, c.item).ok_or_else(|| no(format!("clip {} is not a finished motion graphic made here", clip.0)))?;
    let design = Design::read(&folder).ok_or_else(|| no("the graphic's folder can't be read"))?;
    if version == now {
        return Ok(());
    }
    if !movie(&folder, version).is_file() {
        return Err(no(format!("there is no version {version}; there are {}", design.versions)));
    }
    s.edit_group(&format!("{}: version {version}", design.name), |s| {
        let item = item_of(s, &folder, version, &design.name)?;
        let full = |p: &Project, i: ItemId| p.item(i).map(|i| i.duration()).unwrap_or_default();
        s.edit("Show", |p, _| {
            // untrimmed stays untrimmed when the versions differ in length
            let whole = clip_in(p, clip).is_some_and(|(_, c)| c.source_in == Tick::ZERO && c.duration == full(p, c.item));
            let length = whole.then(|| full(p, item));
            swap(p, item, &design.name, length, |i| i.id == clip);
            Ok(())
        })
    })
}

/// Turn rendered frames (`first` is the first of a numbered run of PNGs with alpha) into the movie of
/// a version. Takes a while: call it off the main thread.
pub fn encode(first: &Path, rate: FrameRate, width: u32, height: u32, to: &Path) -> Result<()> {
    let mut s = Session::default();
    let first = first.to_string_lossy().into_owned();
    let src = crate::media_pool::open_image_sequence(&first, &*s.services, rate, "Frames")?;
    let identity = crate::relink::identity_of(&*s.services, &first).map_err(|e| no(e.to_string()))?;
    let item = crate::commands::import_source(&mut s, &first, "Frames".into(), src, identity, None)?;
    let settings = SequenceSettings { width, height, frame_rate: rate, ..Default::default() };
    let seq = s.edit("Frames", |p, st| {
        let q = p.new_sequence("Frames", settings, 1, 0, None);
        st.active_sequence = Some(q);
        st.open_sequences = vec![q];
        Ok(q)
    })?;
    s.execute("timeline.place", json!({"item": item.0, "track": "V1", "time": 0, "audio": false}))?;
    let part = to.with_extension("part.mov");
    let made = s.execute(
        "file.exportMedia",
        json!({"path": part.to_string_lossy(), "format": "prores", "proresProfile": "4444", "alpha": true, "audio": false, "sequence": seq.0, "range": "entire", "wait": true}),
    );
    let made = made.and_then(|_| std::fs::rename(&part, to).map_err(|e| no(format!("{}: {e}", to.display()))));
    if made.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    made
}
