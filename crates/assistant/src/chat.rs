//! The conversation in the AI panel, without any drawing: the panel shows [`Chat::entries`] and calls
//! [`Chat::poll`] once per frame.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

use filmcraft_engine::assistant::{self as editor, Call, Removed, Turn};
use filmcraft_engine::motion_graphics::{self as motion, Order};
use filmcraft_engine::reference::Reference;
use filmcraft_engine::review::{self, Review};
use filmcraft_engine::{Session, UndoMark};
use filmcraft_project::{ClipId, ItemId};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::stock::{self, Found, Picture, Preview};
use crate::{Ai, Design, Event, Model, Provider, Run, Server, Status, ToolRequest, tool_list, tool_reply};

/// How much of the conversation goes along with a request (characters, newest first).
const MEMORY: usize = 8_000;
/// Entries stored with the project (the newest).
const KEPT: usize = 200;
/// Graphics waiting or being designed at most.
const MAX_DESIGNS: usize = 16;
/// Start of the name of the undo step a request becomes.
const UNDO_LABEL: &str = "AI: ";
/// What it is doing during the last look at an edit.
const CHECKING: &str = "Checking the finished edit";

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Entry {
    You(String),
    Assistant(String),
    /// Parts taken out, each with how putting it back went (`None`: not asked).
    Cuts(Vec<(Removed, Option<Result<(), String>>)>),
    /// The request changed the project; it can be undone as a whole while nothing came after it.
    Changed(Changed),
    /// The user and the assistant edited at the same time.
    Mixed,
    Problem(String),
    Graphic(Graphic),
    /// Pictures from the internet for the user to choose from.
    Pictures(Offer),
    /// The finished video (its path) to edit like. There is one at most.
    Reference(String),
}

#[derive(Serialize, Deserialize)]
pub struct Changed {
    /// `None` after the project was opened again: there is nothing left to undo.
    #[serde(skip)]
    mark: Option<UndoMark>,
    /// Undo steps to take back: the request, what was put back since, and graphics that came in.
    #[serde(skip)]
    steps: usize,
    pub undone: bool,
}

impl Changed {
    /// From before the project was opened.
    pub fn is_old(&self) -> bool {
        self.mark.is_none()
    }
}

/// A motion graphic, or a change to one.
#[derive(Serialize, Deserialize)]
pub struct Graphic {
    pub name: String,
    /// Its clip on the timeline (`None` until a new graphic finishes and is placed).
    #[serde(default)]
    pub clip: Option<ClipId>,
    /// Target sequence and timing for retrying a new graphic before it is placed.
    #[serde(default)]
    pub sequence: Option<ItemId>,
    #[serde(default)]
    pub start: f64,
    #[serde(default)]
    pub seconds: f64,
    folder: PathBuf,
    /// The change asked for, and the length in seconds it gives the graphic.
    change: Option<(String, f64)>,
    pub state: Making,
}

/// Pictures for one place in the edit.
#[derive(Serialize, Deserialize)]
pub struct Offer {
    pub why: String,
    pub from: f64,
    pub seconds: f64,
    pub pictures: Vec<Picture>,
    /// Gone after the project was opened again.
    #[serde(skip)]
    pub previews: Vec<Preview>,
    pub choice: Choice,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub enum Choice {
    Open,
    /// This one is being loaded.
    Loading(usize),
    Added(usize),
    None,
    Failed(String),
}

#[derive(Serialize, Deserialize, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub enum Making {
    Now,
    /// The number of this version, and what the designer said about it.
    Ready(usize, String),
    Failed(String),
}

struct Work {
    /// Dropped first: stops the AI app before its port closes.
    run: Run,
    _server: Server,
    requests: Receiver<ToolRequest>,
    waiting: VecDeque<ToolRequest>,
    call: Option<(Call, Sender<Value>)>,
    /// A picture search that is going on.
    search: Option<(Receiver<Result<Found, String>>, Sender<Value>)>,
    /// The last one's pictures.
    found: Found,
    turn: Turn,
    epoch: u64,
    ai: Ai,
    label: String,
    said: Option<String>,
    doing: &'static str,
    stopped: bool,
    /// This is the last look at an edit, not a request of the user. Holds the undo mark it began at.
    check: Option<UndoMark>,
}

/// An edit whose graphics are being made, to be looked over once they are in.
struct Unseen {
    ai: Ai,
    /// What the user asked for.
    asked: String,
    /// Worth asking the AI for in any case; a small edit only when something is measured to be wrong.
    surely: bool,
    /// The measuring, once all graphics are in.
    measuring: Option<Receiver<Result<Review, String>>>,
}

/// What the AI offers, checked against what it found. `Err(())` inside: it has to say how a
/// picture is cropped first.
fn offer(found: &Found, args: &Value, end: f64, frame: (u32, u32)) -> Result<Result<Offer, ()>, String> {
    let (from, seconds) = (args["from"].as_f64().unwrap_or(-1.0), args["seconds"].as_f64().unwrap_or(0.0));
    if !(from >= 0.0 && from < end && (0.5..=30.0).contains(&seconds)) {
        return Err(format!("`from` and `seconds` must lie on the timeline, which is {end:.2} s long"));
    }
    let (mut pictures, mut previews) = (Vec::new(), Vec::new());
    for p in args["pictures"].as_array().into_iter().flatten().take(stock::OFFERED) {
        let (mut picture, preview) = stock::numbered(found, p).cloned().ok_or("`number` is one from the last `find_pictures`")?;
        let crop = p["crop"].as_u64().filter(|c| (1..=5).contains(c));
        if crop.is_none() && stock::is_cut(&preview, frame) {
            return Ok(Err(()));
        }
        picture.subject = stock::subject(&preview, crop.unwrap_or(3), frame);
        previews.push(stock::cropped(&preview, picture.subject, frame));
        pictures.push(picture);
    }
    if pictures.is_empty() {
        return Err("`pictures` is empty".into());
    }
    let why = args["why"].as_str().unwrap_or_default().trim().to_string();
    Ok(Ok(Offer { why, from, seconds, pictures, previews, choice: Choice::Open }))
}

/// What the AI apps said about themselves; `None` while asking.
type Statuses = [Option<(Status, Vec<Model>)>; Provider::ALL.len()];

type Answer = (usize, Status, Vec<Model>);

pub struct Chat {
    pub entries: Vec<Entry>,
    statuses: Statuses,
    asked: bool,
    answers: (Sender<Answer>, Receiver<Answer>),
    graphics: Option<crate::studio::GraphicsStatus>,
    graphics_installing: bool,
    graphics_error: Option<String>,
    graphics_rx: (Sender<Result<crate::studio::GraphicsStatus, String>>, Receiver<Result<crate::studio::GraphicsStatus, String>>),
    work: Option<Work>,
    designs: Vec<Design>,
    unseen: Option<Unseen>,
    /// The picture being loaded, for the one offer that is [`Choice::Loading`].
    loading: Option<Receiver<Result<PathBuf, String>>>,
    /// [`Session::document_epoch`] of the project the conversation is about.
    epoch: Option<u64>,
    /// How many entries were stored with the project, unless something changed since.
    kept: Option<usize>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Default for Chat {
    fn default() -> Self {
        Chat {
            entries: Vec::new(),
            statuses: Default::default(),
            asked: false,
            answers: channel(),
            graphics: None,
            graphics_installing: false,
            graphics_error: None,
            graphics_rx: channel(),
            work: None,
            designs: Vec::new(),
            unseen: None,
            loading: None,
            epoch: None,
            kept: Some(0),
            wake: Arc::new(|| {}),
        }
    }
}

impl Chat {
    /// Ask every AI app whether it is there and signed in, the first time this is called. `wake` is
    /// called from other threads whenever [`Chat::poll`] has something to do.
    pub fn check_once(&mut self, wake: impl Fn() + Send + Sync + 'static) {
        if !std::mem::replace(&mut self.asked, true) {
            self.wake = Arc::new(wake);
            self.check();
        }
    }
    /// Ask again. The old answers stay until the new ones are in.
    pub fn check(&mut self) {
        for (i, p) in Provider::ALL.into_iter().enumerate() {
            let (tx, wake) = (self.answers.0.clone(), self.wake.clone());
            std::thread::spawn(move || {
                let _ = tx.send((i, p.status(), p.models()));
                wake();
            });
        }
        let (tx, wake) = (self.graphics_rx.0.clone(), self.wake.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Ok(crate::studio::graphics_status()));
            wake();
        });
    }
    pub fn graphics_status(&self) -> Option<crate::studio::GraphicsStatus> {
        self.graphics
    }
    pub fn graphics_installing(&self) -> bool {
        self.graphics_installing
    }
    pub fn graphics_error(&self) -> Option<&str> {
        self.graphics_error.as_deref()
    }
    /// Download and cache HyperFrames in the background so motion graphics work with zero terminal steps.
    pub fn install_graphics(&mut self) {
        if self.graphics_installing {
            return;
        }
        self.graphics_installing = true;
        self.graphics_error = None;
        let (tx, wake) = (self.graphics_rx.0.clone(), self.wake.clone());
        std::thread::spawn(move || {
            let r = crate::studio::install_hyperframes().map(|()| crate::studio::graphics_status());
            let _ = tx.send(r);
            wake();
        });
    }
    pub fn status(&self, p: Provider) -> Option<Status> {
        Provider::ALL.iter().position(|x| *x == p).and_then(|i| self.statuses[i].as_ref()).map(|s| s.0)
    }
    /// The models of `p` to choose from; none while it was not asked yet.
    pub fn models(&self, p: Provider) -> &[Model] {
        Provider::ALL.iter().position(|x| *x == p).and_then(|i| self.statuses[i].as_ref()).map_or(&[], |s| &s.1)
    }
    /// `p` with the model the user chose for it, unless that one is gone.
    pub fn ai(&self, p: Provider, model: Option<&str>) -> Ai {
        let there = |m: &&str| self.models(p).is_empty() || self.models(p).iter().any(|x| x.id == *m);
        Ai { provider: p, model: model.filter(there).map(str::to_string) }
    }

    pub fn working(&self) -> bool {
        self.work.is_some()
    }
    /// What it is doing now, for the line under the conversation.
    pub fn doing(&self) -> Option<&'static str> {
        self.work.as_ref().map(|w| if w.stopped { "Stopping" } else { w.doing }).or(self.checking().then_some(CHECKING))
    }

    /// The video to edit like.
    pub fn reference(&self) -> Option<&str> {
        self.entries.iter().rev().find_map(|e| if let Entry::Reference(path) = e { Some(path.as_str()) } else { None })
    }
    /// Edit like the video at `path` from now on (`None`: like none). Studying it starts right away.
    pub fn set_reference(&mut self, s: &mut Session, path: Option<String>) {
        if self.working() {
            return;
        }
        self.entries.retain(|e| !matches!(e, Entry::Reference(_)));
        self.entries.extend(path.map(Entry::Reference));
        self.kept = None;
        s.reference = None;
        self.open_reference(s);
    }
    fn open_reference(&self, s: &mut Session) {
        let Some(path) = self.reference() else { return };
        // a study that failed is tried again: the file may be back
        if s.reference.as_ref().is_none_or(|r| r.path != path || matches!(r.study(), Some(Err(_)))) {
            let wake = self.wake.clone();
            s.reference = Some(Arc::new(Reference::open(s, path, move || wake())));
        }
    }

    pub fn send(&mut self, s: &mut Session, ai: &Ai, text: &str) {
        let text = text.trim();
        if text.is_empty() || self.working() {
            return;
        }
        // the edit before is looked over together with this one, if that makes graphics
        let request = self.request(text);
        self.entries.push(Entry::You(text.into()));
        self.begin(s, ai, text, &request, None);
    }

    fn begin(&mut self, s: &mut Session, ai: &Ai, text: &str, request: &str, check: Option<UndoMark>) {
        // after opening a project its reference is studied only once it is needed
        self.open_reference(s);
        let mut instructions = editor::INSTRUCTIONS.to_string();
        if check.is_some() {
            instructions = format!("{instructions}\n\n{}", editor::CHECKING);
        } else if self.reference().is_some() {
            instructions = format!("{instructions}\n\n{}", editor::WITH_REFERENCE);
        }
        self.kept = None;
        let wake = self.wake.clone();
        let started = Server::start(move || wake()).map_err(|e| e.to_string()).and_then(|(server, requests)| {
            let wake = self.wake.clone();
            let run = Run::start(ai, &server, &instructions, request, false, move || wake())?;
            Ok((server, requests, run))
        });
        match started {
            Ok((server, requests, run)) => {
                let short: String = text.chars().take(40).collect();
                self.work = Some(Work {
                    run,
                    _server: server,
                    requests,
                    waiting: VecDeque::new(),
                    call: None,
                    search: None,
                    found: Vec::new(),
                    turn: Turn::begin(s),
                    epoch: s.document_epoch,
                    ai: ai.clone(),
                    label: format!("{UNDO_LABEL}{short}{}", if short.len() < text.len() { "…" } else { "" }),
                    said: None,
                    doing: if check.is_some() { CHECKING } else { "Thinking" },
                    stopped: false,
                    check,
                });
            }
            Err(e) => self.entries.push(Entry::Problem(e)),
        }
    }

    /// Whether a chosen picture is being loaded.
    pub fn loading(&self) -> bool {
        self.loading.is_some()
    }
    /// The user chose picture `n` of the offer `entry` (`None`: none of them).
    pub fn choose(&mut self, s: &Session, entry: usize, n: Option<usize>) {
        let busy = self.loading.is_some();
        let Some(Entry::Pictures(o)) = self.entries.get_mut(entry) else { return };
        if matches!(o.choice, Choice::Loading(_) | Choice::Added(_)) {
            return;
        }
        let Some(n) = n else {
            o.choice = Choice::None;
            self.kept = None;
            return;
        };
        let Some(p) = o.pictures.get(n).cloned().filter(|_| !busy) else { return };
        match motion::beside(s, "pictures", "Pictures") {
            Ok(folder) => {
                let (tx, rx) = channel();
                let wake = self.wake.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(stock::load(&p, &folder));
                    wake();
                });
                o.choice = Choice::Loading(n);
                self.loading = Some(rx);
            }
            Err(e) => o.choice = Choice::Failed(e.to_string()),
        }
        self.kept = None;
    }
    /// Puts a picture that has been loaded in its place, between the steps of the AI.
    fn add_picture(&mut self, s: &mut Session) {
        if self.work.as_ref().is_some_and(|w| w.call.is_some()) {
            return;
        }
        let offer = self.entries.iter_mut().find_map(|e| match e {
            Entry::Pictures(o) => {
                if let Choice::Loading(n) = o.choice {
                    Some((n, o))
                } else {
                    None
                }
            }
            _ => None,
        });
        let Some(rx) = &self.loading else {
            // the project was closed while it was being loaded
            if let Some((_, o)) = offer {
                o.choice = Choice::Open;
            }
            return;
        };
        let Ok(r) = rx.try_recv() else { return };
        self.loading = None;
        self.kept = None;
        let Some((n, o)) = offer else { return };
        o.choice =
            match r.and_then(|path| stock::place(s, &path, o.pictures.get(n).map_or([0.5; 2], |p| p.subject), o.from, o.seconds).map_err(|e| e.to_string())) {
                Ok(_) => Choice::Added(n),
                Err(e) => Choice::Failed(e),
            };
    }

    /// Looks the edit over once all its graphics are in and nothing else is going on.
    fn look_over(&mut self, s: &mut Session) {
        if self.work.is_some() || !self.designs.is_empty() {
            return;
        }
        let Some(mut u) = self.unseen.take() else { return };
        let Some(rx) = &u.measuring else {
            // graphics that all failed leave nothing to look over
            let wake = self.wake.clone();
            if self.made_since(&u.asked)
                && let Ok(rx) = review::start(s, false, move || wake())
            {
                u.measuring = Some(rx);
                self.unseen = Some(u);
            }
            return;
        };
        match rx.try_recv() {
            Err(TryRecvError::Empty) => self.unseen = Some(u),
            Ok(Ok(found)) if u.surely || found.faulty() => self.check_edit(s, &u.ai, &u.asked),
            _ => {}
        }
    }
    /// Has the AI look over the finished edit made for the request `asked` and put right what is wrong.
    pub fn check_edit(&mut self, s: &mut Session, ai: &Ai, asked: &str) {
        if self.working() {
            return;
        }
        let request = self.request(&format!("Do the final check of the edit you made for this request of the user: {asked}"));
        self.begin(s, ai, asked, &request, Some(s.undo_mark()));
    }
    /// Whether a graphic came in after the request `asked`.
    fn made_since(&self, asked: &str) -> bool {
        let from = self.entries.iter().rposition(|e| matches!(e, Entry::You(t) if t == asked)).unwrap_or(0);
        self.entries.iter().skip(from).any(|e| matches!(e, Entry::Graphic(Graphic { state: Making::Ready(..), .. })))
    }
    /// Whether the finished edit is being measured before the check.
    pub fn checking(&self) -> bool {
        self.unseen.as_ref().is_some_and(|u| u.measuring.is_some())
    }

    /// The conversation so far and the new request. Each request is a fresh start for the AI app, so
    /// nothing is kept on its side.
    fn request(&self, text: &str) -> String {
        let mut before = Vec::new();
        let mut left = MEMORY;
        for e in self.entries.iter().rev() {
            let line = match e {
                Entry::You(t) => format!("User: {t}"),
                Entry::Assistant(t) => format!("You: {t}"),
                Entry::Changed(Changed { undone: true, .. }) => "(The user undid those changes.)".into(),
                Entry::Problem(_) => "(That request was not finished.)".into(),
                Entry::Graphic(g) => {
                    let state = match &g.state {
                        Making::Now => "is still being made",
                        Making::Ready(..) => "was made and is on the timeline",
                        Making::Failed(_) => "was not finished",
                    };
                    match g.clip {
                        Some(clip) => format!("(The motion graphic {:?}, clip {}, {state}.)", g.name, clip.0),
                        None => format!("(The motion graphic {:?} {state}.)", g.name),
                    }
                }
                Entry::Pictures(o) => match &o.choice {
                    Choice::Added(n) => {
                        format!("(The user chose {:?} for {:.1} s; it is on the timeline.)", o.pictures.get(*n).map_or("", |p| &p.title), o.from)
                    }
                    Choice::None => format!("(The user wanted none of the pictures for {:.1} s.)", o.from),
                    _ => format!("(Pictures were offered for {:.1} s; the user has not chosen yet.)", o.from),
                },
                Entry::Reference(path) => {
                    let name = std::path::Path::new(path).file_name().unwrap_or_default().to_string_lossy();
                    format!("(The user attached the reference video {name:?}.)")
                }
                _ => continue,
            };
            let Some(rest) = left.checked_sub(line.len()) else { break };
            left = rest;
            before.push(line);
        }
        before.reverse();
        if before.is_empty() {
            return text.into();
        }
        format!("<earlier>\n{}\n</earlier>\n\nThe timeline may have changed since. The user now asks:\n{text}", before.join("\n"))
    }

    /// Stop the request. What it already changed stays, with its undo.
    pub fn stop(&mut self) {
        if let Some(w) = &mut self.work {
            w.stopped = true;
            w.run.stop();
            self.unseen = None;
        }
    }

    /// Stop everything, also the graphics being made: the app is closing.
    pub fn stop_all(&mut self) {
        self.stop();
        self.designs.clear();
        self.unseen = None;
    }

    pub fn clear(&mut self) {
        if !self.working() {
            self.unseen = None;
            self.loading = None;
            self.entries.clear();
            self.kept = None;
        }
    }

    /// The conversation is stored with its project and goes when another is opened.
    fn follow(&mut self, s: &mut Session) {
        if self.epoch != Some(s.document_epoch) {
            if self.epoch.is_some() {
                self.stop_all();
                self.work = None;
                self.entries.clear();
            }
            self.epoch = Some(s.document_epoch);
            if self.entries.is_empty() {
                // an entry of a newer version of the app is left out
                let stored = s.chat();
                let stored = stored.as_deref().and_then(Value::as_array).into_iter().flatten();
                self.entries = stored.filter_map(|e| serde_json::from_value(e.clone()).ok()).collect();
                for e in &mut self.entries {
                    if let Entry::Graphic(g) = e
                        && g.state == Making::Now
                    {
                        g.state = Making::Failed("Not finished, because the project was closed.".into());
                    }
                }
                self.kept = Some(self.entries.len());
            }
        }
        if s.reference.as_ref().is_some_and(|r| self.reference() != Some(r.path.as_str())) {
            s.reference = None;
        }
        if self.kept != Some(self.entries.len()) {
            self.kept = Some(self.entries.len());
            let from = self.entries.len().saturating_sub(KEPT);
            s.set_chat((!self.entries.is_empty()).then(|| Arc::new(serde_json::to_value(&self.entries[from..]).unwrap_or_default())));
        }
    }

    fn design(&mut self, ai: &Ai, mut o: Order) -> Result<(), String> {
        if self.designs.iter().any(|d| d.order.folder == o.folder) {
            return Err("that graphic is still being made; ask again when it is ready".into());
        }
        if self.designs.len() >= MAX_DESIGNS {
            return Err(format!("{MAX_DESIGNS} graphics are being made already; ask for the rest later"));
        }
        o.mind(self.designs.iter().map(|d| &d.order));
        let change = o.from.and_then(|_| Some((o.design.asked.last()?.clone(), o.seconds())));
        self.entries.push(Entry::Graphic(Graphic {
            name: o.design.name.clone(),
            clip: o.clip,
            sequence: Some(o.sequence),
            start: o.start,
            seconds: o.seconds(),
            folder: o.folder.clone(),
            change,
            state: Making::Now,
        }));
        self.designs.push(Design::start(ai.clone(), o, self.wake.clone()));
        self.kept = None;
        Ok(())
    }

    /// How many graphics are being made.
    pub fn designing(&self) -> usize {
        self.designs.len()
    }
    /// What happens with the graphic at `entry` now.
    pub fn design_doing(&self, entry: usize) -> Option<&'static str> {
        let Some(Entry::Graphic(g)) = self.entries.get(entry) else { return None };
        self.designs.iter().find(|d| g.state == Making::Now && d.order.folder == g.folder).map(Design::doing)
    }
    pub fn stop_design(&mut self, entry: usize) {
        if let Some(Entry::Graphic(g)) = self.entries.get(entry)
            && let Some(d) = self.designs.iter().find(|d| d.order.folder == g.folder)
        {
            d.stop();
        }
    }
    /// Make the graphic at `entry`, which failed, after all.
    pub fn retry_design(&mut self, s: &Session, ai: &Ai, entry: usize) {
        let Some(Entry::Graphic(g)) = self.entries.get(entry) else { return };
        let order = match (&g.change, g.clip) {
            (Some((change, seconds)), Some(clip)) => motion::order_change(s, clip, change, Some(*seconds)),
            _ => motion::order_again(s, g.sequence, &g.folder, g.start, g.seconds),
        };
        match order.map_err(|e| e.to_string()).and_then(|o| self.design(ai, o)) {
            Ok(()) => {
                self.entries.remove(entry);
            }
            Err(e) => {
                if let Some(Entry::Graphic(g)) = self.entries.get_mut(entry) {
                    g.state = Making::Failed(e);
                }
            }
        }
        self.kept = None;
    }
    /// The number of versions of the graphic at `entry`, when this is the last word about it.
    pub fn versions(&self, entry: usize) -> Option<usize> {
        let Some(Entry::Graphic(g)) = self.entries.get(entry) else { return None };
        let Making::Ready(n, _) = g.state else { return None };
        let later = self.entries.iter().skip(entry + 1).any(|e| matches!(e, Entry::Graphic(l) if l.folder == g.folder && matches!(l.state, Making::Ready(..))));
        (!later).then_some(n)
    }

    /// Takes finished graphics in. Not while a request runs: its edits are one undo step.
    fn place(&mut self, s: &mut Session) {
        for d in std::mem::take(&mut self.designs) {
            let (placed_clip, state) = if !motion::wanted(s, &d.order) {
                let why = if d.order.clip.is_some() {
                    "Stopped, because its clip was taken off the timeline or changed."
                } else {
                    "Stopped, because its sequence was closed."
                };
                (None, Making::Failed(why.into()))
            } else {
                match d.done().filter(|r| r.is_err() || self.work.is_none()) {
                    None => {
                        self.designs.push(d);
                        continue;
                    }
                    Some(Err(e)) => (None, Making::Failed(e)),
                    Some(Ok(said)) => {
                        let before = s.undo_mark();
                        match motion::finish(s, &d.order) {
                            Ok(clip) => {
                                self.grown(before, s.undo_mark());
                                filmcraft_engine::previews::render_clip(s, d.order.sequence, clip);
                                (Some(clip), Making::Ready(d.order.version(), said))
                            }
                            Err(e) => (None, Making::Failed(e.to_string())),
                        }
                    }
                }
            };
            let entry = self.entries.iter_mut().rev().find_map(|e| match e {
                Entry::Graphic(g) if g.folder == d.order.folder && g.state == Making::Now => Some(g),
                _ => None,
            });
            if let Some(g) = entry {
                if let Some(clip) = placed_clip {
                    g.clip = Some(clip);
                }
                g.state = state;
            }
            self.kept = None;
        }
    }

    /// An edit that belongs to the request that was the last thing done: undoing that takes it back too.
    fn grown(&mut self, before: UndoMark, now: UndoMark) -> bool {
        if let Some(Entry::Changed(c)) = self.entries.iter_mut().find(|e| matches!(e, Entry::Changed(c) if c.mark == Some(before))) {
            c.mark = Some(now);
            c.steps += 1;
            return true;
        }
        false
    }

    /// Answer the AI app's tool calls and take in what it said. Call once per frame.
    pub fn poll(&mut self, s: &mut Session) {
        self.take_in(s);
        self.follow(s);
    }

    fn take_in(&mut self, s: &mut Session) {
        if self.epoch.is_none_or(|e| e == s.document_epoch) {
            self.place(s);
            self.add_picture(s);
            self.look_over(s);
        }
        while let Ok((i, status, models)) = self.answers.1.try_recv() {
            if let Some(slot) = self.statuses.get_mut(i) {
                *slot = Some((status, models));
            }
        }
        while let Ok(r) = self.graphics_rx.1.try_recv() {
            self.graphics_installing = false;
            match r {
                Ok(g) => {
                    self.graphics = Some(g);
                    self.graphics_error = None;
                }
                Err(e) => {
                    self.graphics_error = Some(e);
                }
            }
        }
        let mut orders = Vec::new();
        let Some(w) = &mut self.work else { return };
        // another project was opened: its timeline is not what this request was about
        if w.epoch != s.document_epoch {
            self.work = None;
            return;
        }
        let ai = w.ai.clone();
        w.waiting.extend(w.requests.try_iter());
        while !w.stopped {
            if let Some((rx, _)) = &w.search {
                let Ok(found) = rx.try_recv() else { break };
                let frame = s.active_sequence().map_or((1920, 1080), |q| (q.settings.width, q.settings.height));
                let answer = found.and_then(|f| {
                    w.found = f;
                    stock::report(&w.found, frame)
                });
                if let Some((_, reply)) = w.search.take() {
                    let _ = reply.send(tool_reply(answer));
                }
            }
            if w.call.is_none() {
                let Some(r) = w.waiting.pop_front() else { break };
                let Some((name, args)) = r.call else {
                    let _ = r
                        .reply
                        .send(tool_list(editor::tools().into_iter().chain(stock::tools()).map(|t| (t.name, t.title, t.description, t.schema, t.read_only))));
                    continue;
                };
                w.doing = editor::tools().iter().chain(&stock::tools()).find(|t| t.name == name).map_or("Working", |t| t.title);
                if name == stock::FIND {
                    let (tx, rx) = channel();
                    let (words, wake) = (args["search"].as_str().unwrap_or_default().to_string(), self.wake.clone());
                    std::thread::spawn(move || {
                        let _ = tx.send(stock::search(&words));
                        wake();
                    });
                    w.search = Some((rx, r.reply));
                    continue;
                }
                if name == stock::OFFER {
                    let (end, frame) = s.active_sequence().map_or((0.0, (16, 9)), |q| (q.duration().seconds(), (q.settings.width, q.settings.height)));
                    let answer = offer(&w.found, &args, end, frame).and_then(|o| {
                        let Ok(o) = o else {
                            let said = "Not shown to the user yet: the frame cuts these pictures. Each row is one picture cut in five ways, marked with one to five squares. Call again with the `crop` of each that shows all of what matters, well inside the frame. Leave out a picture that has none.";
                            return Ok((said.into(), vec![stock::crops(&args["pictures"], &w.found, frame)?]));
                        };
                        // a better one for the same place
                        self.entries.retain(|e| !matches!(e, Entry::Pictures(p) if p.choice == Choice::Open && (p.from - o.from).abs() < 0.5));
                        self.entries.push(Entry::Pictures(o));
                        Ok(("Shown to the user, who chooses one or none; do not say that it was added.".into(), Vec::new()))
                    });
                    let _ = r.reply.send(tool_reply(answer));
                    continue;
                }
                w.call = Some((Call::new(name, args), r.reply));
            }
            let Some((call, reply)) = &mut w.call else { break };
            w.turn.before(s);
            let answer = call.poll(s);
            w.turn.after(s);
            let Some(answer) = answer else { break };
            let answer = answer.and_then(|mut a| {
                if let Some(o) = a.order.take() {
                    let mut making = self.designs.iter().map(|d| &d.order.folder).chain(orders.iter().map(|o: &Order| &o.folder));
                    if making.any(|f| *f == o.folder) {
                        return Err("that graphic is still being made; tell the user to ask again when it is ready".to_string());
                    }
                    orders.push(*o);
                }
                Ok(a)
            });
            let answer = answer.map(|a| {
                if !a.removed.is_empty() {
                    self.entries.push(Entry::Cuts(a.removed.into_iter().map(|r| (r, None)).collect()));
                }
                (a.text, a.images)
            });
            let _ = reply.send(tool_reply(answer));
            w.call = None;
        }
        let end = loop {
            match w.run.events.try_recv() {
                Ok(Event::Said(t)) => w.said = Some(t),
                Ok(Event::Done) => break Some(None),
                _ if w.stopped => break Some(Some("Stopped.".to_string())),
                Ok(Event::Failed(e)) => break Some(Some(e)),
                Ok(Event::Strayed(what)) => {
                    break Some(Some(format!("Stopped for safety: the AI app tried to use something outside the editor ({what}).")));
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break None,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => break Some(Some("The AI app ended without an answer.".into())),
            }
        };
        if let Some(w) = self.work.as_ref().filter(|w| w.check.is_none() && !orders.is_empty()) {
            let asked = self.entries.iter().rev().find_map(|e| if let Entry::You(t) = e { Some(t.clone()) } else { None }).unwrap_or_default();
            let before = self.unseen.take().is_some_and(|u| u.surely);
            let surely = before || orders.len() > 1 || !self.designs.is_empty() || self.reference().is_some();
            self.unseen = Some(Unseen { ai: w.ai.clone(), asked, surely, measuring: None });
        }
        for o in orders {
            let name = o.design.name.clone();
            if let Err(e) = self.design(&ai, o) {
                self.entries.push(Entry::Problem(format!("{name}: {e}")));
            }
        }
        let Some(problem) = end else { return };
        let Some(w) = self.work.take() else { return };
        match (problem, w.said) {
            (Some(p), _) => {
                // the same would stop the final check
                self.unseen = None;
                self.entries.push(Entry::Problem(p));
            }
            // the panel shows plain text
            (None, Some(t)) => self.entries.push(Entry::Assistant(t.replace("**", ""))),
            (None, None) => self.entries.push(Entry::Problem("The AI app finished without saying anything.".into())),
        }
        self.over(s, w.turn, &w.label, w.check);
    }

    /// Joins the edits of a request into one undo step and says so in the conversation.
    pub fn ended(&mut self, s: &mut Session, turn: Turn, label: &str) {
        self.over(s, turn, label, None);
    }
    fn over(&mut self, s: &mut Session, turn: Turn, label: &str, check: Option<UndoMark>) {
        match turn.end(s, label) {
            editor::Ended::Nothing => {}
            // what the check put right goes back together with the edit
            editor::Ended::Changed(mark) if check.is_some_and(|before| self.grown(before, mark)) => {}
            editor::Ended::Mixed => self.entries.push(Entry::Mixed),
            editor::Ended::Changed(mark) => self.entries.push(Entry::Changed(Changed { mark: Some(mark), steps: 1, undone: false })),
        }
    }

    /// Whether the whole request at `entry` can be undone: it is the last thing that happened.
    pub fn can_undo(&self, s: &Session, entry: usize) -> bool {
        !self.working() && matches!(self.entries.get(entry), Some(Entry::Changed(c)) if !c.undone && c.mark == Some(s.undo_mark()))
    }
    pub fn undo(&mut self, s: &mut Session, entry: usize) {
        if !self.can_undo(s, entry) {
            return;
        }
        self.unseen = None;
        if let Some(Entry::Changed(c)) = self.entries.get_mut(entry) {
            for _ in 0..c.steps {
                let _ = s.execute("edit.undo", serde_json::json!({}));
            }
            c.undone = true;
        }
        self.kept = None;
    }

    /// Put part `part` of the cuts at `entry` back.
    pub fn put_back(&mut self, s: &mut Session, entry: usize, part: usize) {
        if self.working() {
            return;
        }
        let before = s.undo_mark();
        let Some(Entry::Cuts(parts)) = self.entries.get_mut(entry) else { return };
        let Some((removed, state)) = parts.get_mut(part) else { return };
        let r = editor::put_back(s, removed).map_err(|e| e.to_string());
        let done = r.is_ok();
        *state = Some(r);
        // undoing the request then also takes this back
        if done {
            self.grown(before, s.undo_mark());
        }
        self.kept = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_conversation_goes_along_newest_first_within_bounds() {
        let mut c = Chat::default();
        assert_eq!(c.request("hi"), "hi");
        c.entries.push(Entry::You("x".repeat(MEMORY)));
        c.entries.push(Entry::You("cut the start".into()));
        c.entries.push(Entry::Assistant("Done.".into()));
        let r = c.request("now the end");
        assert!(r.contains("User: cut the start\nYou: Done.") && r.ends_with("now the end") && !r.contains("xxx"), "{r}");
    }

    fn graphic(state: Making) -> Entry {
        Entry::Graphic(Graphic {
            name: "Title".into(),
            clip: Some(ClipId(7)),
            sequence: None,
            start: 0.0,
            seconds: 1.0,
            folder: "/nowhere/Title".into(),
            change: None,
            state,
        })
    }

    #[test]
    fn the_conversation_belongs_to_its_project() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.fcproj").to_string_lossy().into_owned();
        let mut s = Session::default();
        let mut c = Chat::default();
        c.poll(&mut s);
        assert_eq!(s.chat(), None);
        c.entries.push(Entry::You("make a title".into()));
        c.entries.push(Entry::Changed(Changed { mark: Some(s.undo_mark()), steps: 1, undone: false }));
        c.entries.push(graphic(Making::Ready(1, "A title.".into())));
        c.entries.push(graphic(Making::Now));
        c.poll(&mut s);
        s.execute("file.saveAs", serde_json::json!({"path": path})).unwrap();
        c.poll(&mut s);
        assert_eq!(c.entries.len(), 4, "saving keeps it");

        s.execute("file.newProject", serde_json::json!({})).unwrap();
        c.poll(&mut s);
        assert!(c.entries.is_empty(), "a new project starts a new conversation");
        c.entries.push(Entry::You("something else".into()));
        c.poll(&mut s);

        s.execute("file.open", serde_json::json!({"path": path})).unwrap();
        c.poll(&mut s);
        assert!(matches!(&c.entries[..], [Entry::You(t), Entry::Changed(m), Entry::Graphic(a), Entry::Graphic(b)]
            if t == "make a title" && m.is_old() && a.state == Making::Ready(1, "A title.".into()) && matches!(&b.state, Making::Failed(w) if w.contains("closed"))));
        assert!(!c.can_undo(&s, 1), "there is nothing left to undo after opening it");
        assert!(c.request("smaller").contains("\"Title\", clip 7, was made"));
        c.clear();
        c.poll(&mut s);
        assert_eq!(s.chat(), None);
    }

    #[test]
    fn one_reference_stays_with_the_conversation() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.fcproj").to_string_lossy().into_owned();
        let mut s = Session::default();
        let mut c = Chat::default();
        c.poll(&mut s);
        c.set_reference(&mut s, Some("/nowhere/old.mp4".into()));
        c.entries.push(Entry::You("edit it like this".into()));
        c.set_reference(&mut s, Some("/nowhere/new.mp4".into()));
        c.poll(&mut s);
        assert_eq!((c.reference(), c.entries.len()), (Some("/nowhere/new.mp4"), 2), "the new one takes the place of the old one");
        assert!(s.reference.as_ref().is_some_and(|r| r.path == "/nowhere/new.mp4"));
        assert!(c.request("go").contains("reference video \"new.mp4\""));
        s.execute("file.saveAs", serde_json::json!({"path": path})).unwrap();
        s.execute("file.newProject", serde_json::json!({})).unwrap();
        c.poll(&mut s);
        assert!(c.reference().is_none() && s.reference.is_none(), "another project knows nothing of it");
        s.execute("file.open", serde_json::json!({"path": path})).unwrap();
        c.poll(&mut s);
        assert!(c.reference() == Some("/nowhere/new.mp4") && s.reference.is_none(), "known again, but studied only when needed");
        c.set_reference(&mut s, None);
        c.poll(&mut s);
        assert!(c.reference().is_none() && s.reference.is_none());
    }

    #[test]
    fn a_model_that_is_gone_is_not_asked_for() {
        let mut c = Chat::default();
        let p = Provider::ChatGpt;
        assert_eq!(c.ai(p, Some("a")).model.as_deref(), Some("a"), "the list is not in yet");
        c.statuses[1] = Some((Status::Ready, vec![Model { id: "b".into(), name: "B".into(), about: String::new() }]));
        assert_eq!((c.ai(p, Some("a")).model, c.ai(p, Some("b")).model.as_deref(), c.ai(p, None).model), (None, Some("b"), None));
    }

    #[test]
    fn only_the_newest_card_of_a_graphic_has_its_versions() {
        let mut c = Chat::default();
        c.entries.extend([graphic(Making::Ready(1, String::new())), graphic(Making::Ready(2, String::new())), graphic(Making::Failed("x".into()))]);
        assert_eq!((c.versions(0), c.versions(1), c.versions(2)), (None, Some(2), None));
    }
}
