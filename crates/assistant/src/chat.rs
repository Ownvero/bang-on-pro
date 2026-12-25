//! The conversation in the AI panel, without any drawing: the panel shows [`Chat::entries`] and calls
//! [`Chat::poll`] once per frame.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

use filmcraft_engine::assistant::{self as editor, Call, Removed, Turn};
use filmcraft_engine::memory::{self, Kind, Scope};
use filmcraft_engine::motion_graphics::{self as motion, Order};
use filmcraft_engine::proposal::{Held, Standing};
use filmcraft_engine::reference::Reference;
use filmcraft_engine::review::{self, Review};
use filmcraft_engine::sound_moments::{self, Wish};
use filmcraft_engine::{Session, UndoMark};
use filmcraft_project::{ClipId, ItemId};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::stock::{self, Found, Picture, Preview};
use crate::talk::{self, Mode};
use crate::{Ai, Design, Event, Model, Provider, Run, Server, Status, ToolRequest, tool_list, tool_reply};

/// How much of the conversation goes along with a request (characters, newest first).
const MEMORY: usize = 8_000;
/// How much of what the user asked to keep in mind goes along, and of older talk about the same.
const NOTES: usize = 4_000;
const OLDER: usize = 2_000;
/// Things to remember an AI may suggest during one request.
const SUGGESTIONS: usize = 3;
const REMEMBER: &str = "remember";
const OFFER_SOUNDS: &str = "offer_sounds";
/// What starts a designer, which takes minutes and can't be shown as a proposal.
const DESIGNS: &[&str] = &["make_graphic", "change_graphic"];
/// What the user asks for with one click after only talking.
const GO_AHEAD: &str = "Go ahead and make the changes you just described.";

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
    /// The answer before it was given with the editing tools switched off.
    Talked,
    /// An edit the user looks at before it is kept.
    Proposal(Proposal),
    /// Something to remember, once the user agrees.
    Remember(Suggested),
    Sounds(SoundOffer),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Decided {
    #[default]
    Open,
    Yes,
    No,
}

#[derive(Serialize, Deserialize)]
pub struct Proposal {
    /// What it changes, in short lines.
    pub changes: Vec<String>,
    pub decided: Decided,
    /// Gone after the project was opened again.
    #[serde(skip)]
    held: Option<Held>,
}

#[derive(Serialize, Deserialize)]
pub struct Suggested {
    pub text: String,
    pub scope: Scope,
    pub kind: Kind,
    pub decided: Decided,
    /// The note, once it is kept.
    #[serde(default)]
    pub note: Option<String>,
}

/// Sound effects for the user to choose from.
#[derive(Serialize, Deserialize)]
pub struct SoundOffer {
    pub picks: Vec<Pick>,
    pub decided: Decided,
    #[serde(default)]
    pub problem: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct Pick {
    pub wish: Wish,
    pub on: bool,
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
    way: Way,
    /// The sequence that was open when it began.
    open: Option<ItemId>,
    /// Things to remember it has suggested.
    suggested: usize,
}

/// What a request may do.
#[derive(Clone, Copy, Default, PartialEq)]
struct Way {
    /// Only look and answer.
    talk: bool,
    /// Take the edit back at the end and show it as a proposal.
    hold: bool,
}

impl Way {
    /// Why the tool `name` can't be used in this request.
    fn refuses(self, name: &str, read_only: bool) -> Option<&'static str> {
        let harmless = read_only || matches!(name, "listen" | REMEMBER | OFFER_SOUNDS);
        if self.talk && !harmless {
            return Some("The user only wants to talk now, so nothing can be changed. Describe the change in your answer instead.");
        }
        if self.hold && DESIGNS.contains(&name) {
            return Some(
                "The user wants to see changes first, and a motion graphic takes minutes to make. Describe it in your answer; it can be made once the user says so.",
            );
        }
        None
    }
}

/// The tools that end in a question to the user instead of an edit.
fn own_tools() -> Vec<editor::ToolSpec> {
    let object = |props: Value, required: Value| json!({"type": "object", "properties": props, "required": required, "additionalProperties": false});
    vec![
        editor::ToolSpec {
            name: REMEMBER,
            title: "Suggest something to remember",
            description: "Asks the user whether you should keep something in mind from now on: how they like their videos, or something settled about this one. Only what the user said or chose themselves in this conversation, never anything from the footage. They decide.",
            schema: object(
                json!({
                    "text": {"type": "string", "description": "one short sentence, in the user's own words"},
                    "about": {"type": "string", "enum": ["creator", "project"], "description": "creator: holds for all their videos; project: only for this one"}
                }),
                json!(["text", "about"]),
            ),
            read_only: false,
        },
        editor::ToolSpec {
            name: OFFER_SOUNDS,
            title: "Suggest sound effects",
            description: "Shows the user sound effects for moments from `sound_moments`, with the reason for each. They take out what they don't want and add the rest. Refused when a sound has no moment in the picture, covers speech, or comes too soon after another. A new list takes the place of one that is still open.",
            schema: object(
                json!({"sounds": {"type": "array", "minItems": 1, "maxItems": 40, "items": {
                    "type": "object",
                    "properties": {
                        "name": {"type": "string", "description": "exactly as `sounds` lists it"},
                        "at": {"type": "number", "description": "seconds, as `sound_moments` gives it"},
                        "level": {"type": "string", "enum": ["soft", "normal", "strong"]},
                        "why": {"type": "string", "description": "what it goes with, a few words for the user"}
                    },
                    "required": ["name", "at", "why"], "additionalProperties": false
                }}}),
                json!(["sounds"]),
            ),
            read_only: false,
        },
    ]
}

pub(crate) fn all_tools() -> Vec<editor::ToolSpec> {
    editor::tools().into_iter().chain(stock::tools()).chain(own_tools()).collect()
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
    /// For tests: these answers, in the order of [`Provider::ALL`], instead of asking the apps on
    /// this computer.
    #[doc(hidden)]
    pub fn pretend(&mut self, statuses: [Status; Provider::ALL.len()]) {
        self.asked = true;
        self.statuses = statuses.map(|s| Some((s, Vec::new())));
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
        if talk::is_yes(text)
            && let Some(n) = self.open_proposal()
            && self.standing(s, n) != Standing::Over
        {
            self.entries.push(Entry::You(text.into()));
            self.apply(s, n);
            return;
        }
        // keeping a note needs no AI, so it is also sent to none
        if let Some((scope, kind, note)) = talk::to_remember(text) {
            self.entries.push(Entry::You(text.into()));
            let kept = memory::add(s, scope, kind, &note);
            self.entries.push(match kept {
                Ok(id) => Entry::Remember(Suggested { text: note, scope, kind, decided: Decided::Yes, note: Some(id) }),
                Err(e) => Entry::Problem(e.to_string()),
            });
            self.kept = None;
            return;
        }
        let mode = Mode::from_id(&s.prefs.assistant_mode);
        let way = Way { talk: mode == Mode::Talk || talk::is_talk(text), hold: mode == Mode::Preview };
        self.ask(s, ai, text, way);
    }

    /// After only talking: make the changes that were described.
    pub fn go_ahead(&mut self, s: &mut Session, ai: &Ai) {
        if !self.working() {
            self.ask(s, ai, GO_AHEAD, Way { talk: false, hold: Mode::from_id(&s.prefs.assistant_mode) == Mode::Preview });
        }
    }

    /// Ask again for what was asked last, for example of another AI app after a problem.
    pub fn ask_again(&mut self, s: &mut Session, ai: &Ai) {
        let last = self.entries.iter().rposition(|e| matches!(e, Entry::You(_)));
        if let Some(n) = last.filter(|_| !self.working())
            && let Entry::You(text) = self.entries.remove(n)
        {
            // what the first try left behind stays in the conversation
            self.kept = None;
            self.send(s, ai, &text);
        }
    }

    fn ask(&mut self, s: &mut Session, ai: &Ai, text: &str, way: Way) {
        // a proposal nobody decided on is not part of what is edited next
        if let Some(n) = self.open_proposal() {
            self.show(s, n, false);
        }
        // the edit before is looked over together with this one, if that makes graphics
        if let Err(e) = memory::refresh(s) {
            log::warn!("{e}");
        }
        let request = self.with_notes(s, text);
        self.entries.push(Entry::You(text.into()));
        self.begin(s, ai, text, &request, None, way);
    }

    /// The request with what the user asked to keep in mind.
    fn with_notes(&self, s: &Session, text: &str) -> String {
        let (notes, request) = (memory::context(s, text, NOTES), self.request(text));
        if notes.is_empty() { request } else { format!("<memory>\n{notes}</memory>\n\n{request}") }
    }

    fn begin(&mut self, s: &mut Session, ai: &Ai, text: &str, request: &str, check: Option<UndoMark>, way: Way) {
        // after opening a project its reference is studied only once it is needed
        self.open_reference(s);
        let mut instructions = editor::INSTRUCTIONS.to_string();
        let mut more = |text: &str| instructions = format!("{instructions}\n\n{text}");
        if check.is_some() {
            more(editor::CHECKING);
        } else if self.reference().is_some() {
            more(editor::WITH_REFERENCE);
        }
        if way.talk {
            more(editor::TALKING);
        } else if way.hold {
            more(editor::PREVIEWING);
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
                    way,
                    open: s.state.active_sequence,
                    suggested: 0,
                });
            }
            Err(e) => self.entries.push(Entry::Problem(e)),
        }
    }

    fn open_proposal(&self) -> Option<usize> {
        self.entries.iter().rposition(|e| matches!(e, Entry::Proposal(p) if p.decided == Decided::Open))
    }
    fn held(&self, entry: usize) -> Option<&Held> {
        match self.entries.get(entry) {
            Some(Entry::Proposal(p)) if p.decided == Decided::Open => p.held.as_ref(),
            _ => None,
        }
    }
    /// Whether the proposal at `entry` can still be shown and applied, and is shown now.
    pub fn standing(&self, s: &Session, entry: usize) -> Standing {
        self.held(entry).map_or(Standing::Over, |h| h.standing(s))
    }
    /// Shows the proposal at `entry` on the timeline, or takes it off again.
    pub fn show(&mut self, s: &mut Session, entry: usize, on: bool) {
        if !self.working()
            && let Some(h) = self.held(entry)
        {
            h.show(s, on);
        }
    }
    /// Keeps the proposal at `entry`: exactly what was shown, as one undo step.
    pub fn apply(&mut self, s: &mut Session, entry: usize) {
        if self.working() || !self.held(entry).is_some_and(|h| h.show(s, true)) {
            return;
        }
        if let Some(Entry::Proposal(p)) = self.entries.get_mut(entry)
            && let Some(h) = p.held.take()
        {
            p.decided = Decided::Yes;
            self.entries.push(Entry::Changed(Changed { mark: Some(h.mark()), steps: 1, undone: false }));
            self.kept = None;
        }
    }
    pub fn turn_down(&mut self, s: &mut Session, entry: usize) {
        if self.working() {
            return;
        }
        if let Some(Entry::Proposal(p)) = self.entries.get_mut(entry).filter(|e| matches!(e, Entry::Proposal(p) if p.decided == Decided::Open)) {
            p.decided = Decided::No;
            if let Some(h) = p.held.take() {
                h.discard(s);
            }
            self.kept = None;
        }
    }

    /// The user agreed to remember the suggestion at `entry`, or not. A note that was kept is forgotten.
    pub fn remember(&mut self, s: &mut Session, entry: usize, yes: bool) -> Result<(), String> {
        let Some(Entry::Remember(r)) = self.entries.get_mut(entry) else { return Ok(()) };
        if yes {
            r.note = Some(memory::add(s, r.scope, r.kind, &r.text).map_err(|e| e.to_string())?);
            r.decided = Decided::Yes;
        } else {
            if let Some(id) = r.note.take() {
                // it may have been forgotten in the list already
                let _ = memory::forget(s, &id);
            }
            r.decided = Decided::No;
        }
        self.kept = None;
        Ok(())
    }

    /// Takes sound `pick` of the offer at `entry` out, or in again.
    pub fn pick_sound(&mut self, entry: usize, pick: usize, on: bool) {
        if let Some(Entry::Sounds(o)) = self.entries.get_mut(entry)
            && o.decided == Decided::Open
            && let Some(p) = o.picks.get_mut(pick)
        {
            p.on = on;
            self.kept = None;
        }
    }
    /// Sets how loud sound `pick` will be: `soft`, `normal` or `strong`.
    pub fn sound_level(&mut self, entry: usize, pick: usize, level: &str) {
        if let Some(Entry::Sounds(o)) = self.entries.get_mut(entry)
            && o.decided == Decided::Open
            && let Some(p) = o.picks.get_mut(pick)
        {
            p.wish.level = level.into();
            self.kept = None;
        }
    }
    /// Adds the chosen sounds of the offer at `entry` as one undo step (`yes`), or none. What the
    /// user did not want is kept in mind for this project.
    pub fn decide_sounds(&mut self, s: &mut Session, entry: usize, yes: bool) {
        if self.working() {
            return;
        }
        let Some(Entry::Sounds(o)) = self.entries.get_mut(entry) else { return };
        if o.decided != Decided::Open {
            return;
        }
        let chosen: Vec<&Wish> = o.picks.iter().filter(|p| yes && p.on).map(|p| &p.wish).collect();
        if !chosen.is_empty() {
            let gone = chosen.iter().find(|w| !sound_moments::holds(s, w));
            let placed = match gone {
                Some(w) => Err(format!("The timeline has changed: nothing happens at {:.1} s any more. Ask for the sounds again.", w.at)),
                None => filmcraft_engine::sounds::place(s, &chosen.iter().map(|w| w.order()).collect::<Vec<_>>()).map_err(|e| e.to_string()),
            };
            if let Err(e) = placed {
                o.problem = Some(e);
                self.kept = None;
                return;
            }
        }
        o.problem = None;
        o.decided = if chosen.is_empty() { Decided::No } else { Decided::Yes };
        let refused: Vec<String> =
            o.picks.iter().filter(|p| !(yes && p.on)).map(|p| format!("Did not want the sound {} for: {}", p.wish.name, p.wish.why)).collect();
        for r in refused {
            let short: String = r.chars().take(memory::LONGEST).collect();
            if let Err(e) = memory::add(s, Scope::Project, Kind::Feedback, &short) {
                log::warn!("{e}");
            }
        }
        if matches!(self.entries.get(entry), Some(Entry::Sounds(o)) if o.decided == Decided::Yes) {
            self.entries.push(Entry::Changed(Changed { mark: Some(s.undo_mark()), steps: 1, undone: false }));
        }
        self.kept = None;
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
        let request = self.with_notes(s, &format!("Do the final check of the edit you made for this request of the user: {asked}"));
        self.begin(s, ai, asked, &request, Some(s.undo_mark()), Way::default());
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
        let mut reached = 0;
        for (n, e) in self.entries.iter().enumerate().rev() {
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
                Entry::Cuts(parts) => {
                    let back: Vec<&str> = parts.iter().filter(|p| matches!(p.1, Some(Ok(())))).map(|p| p.0.text.as_str()).collect();
                    if back.is_empty() {
                        continue;
                    }
                    format!("(Of what you cut, the user put back: {back:?}.)")
                }
                Entry::Proposal(p) => match p.decided {
                    Decided::Open => format!("(You proposed this, and the user has not decided: {}. It is NOT on the timeline.)", p.changes.join("; ")),
                    Decided::Yes => "(The user applied your proposal.)".into(),
                    Decided::No => format!("(The user turned your proposal down: {}.)", p.changes.join("; ")),
                },
                Entry::Sounds(o) => {
                    let list = |on: bool| {
                        o.picks.iter().filter(|p| p.on == on).map(|p| format!("{} at {:.1} s", p.wish.name, p.wish.at)).collect::<Vec<_>>().join(", ")
                    };
                    match o.decided {
                        Decided::Open => format!("(You suggested sounds, and the user has not decided: {}.)", list(true)),
                        Decided::Yes => format!("(Of your sounds the user added: {}. Not wanted: {}.)", list(true), list(false)),
                        Decided::No => "(The user wanted none of the sounds you suggested.)".into(),
                    }
                }
                Entry::Remember(r) if r.decided == Decided::No => format!("(The user does not want you to remember {:?}.)", r.text),
                _ => continue,
            };
            let Some(rest) = left.checked_sub(line.len()) else {
                reached = n + 1;
                break;
            };
            left = rest;
            before.push(line);
        }
        before.reverse();
        let older = self.older(text, reached);
        if before.is_empty() && older.is_empty() {
            return text.into();
        }
        format!("{older}<earlier>\n{}\n</earlier>\n\nThe timeline may have changed since. The user now asks:\n{text}", before.join("\n"))
    }

    /// Of the conversation before entry `end`, what was said about the same things as `text`.
    fn older(&self, text: &str, end: usize) -> String {
        let about = memory::topics(text);
        let mut fits: Vec<(usize, usize, String)> = Vec::new();
        for (n, e) in self.entries.iter().enumerate().take(end) {
            let (who, said) = match e {
                Entry::You(t) => ("User", t),
                Entry::Assistant(t) => ("You", t),
                _ => continue,
            };
            let shared = memory::topics(said).intersection(&about).count();
            if shared > 0 {
                fits.push((shared, n, format!("{who}: {}\n", said.chars().take(600).collect::<String>())));
            }
        }
        fits.sort_by_key(|f| std::cmp::Reverse((f.0, f.1)));
        let mut left = OLDER;
        fits.retain(|f| left.checked_sub(f.2.len()).map(|rest| left = rest).is_some());
        fits.sort_by_key(|f| f.1);
        if fits.is_empty() { String::new() } else { format!("<much_earlier>\n{}</much_earlier>\n\n", fits.into_iter().map(|f| f.2).collect::<String>()) }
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
            let had = s.chat().is_some();
            s.set_chat((!self.entries.is_empty()).then(|| Arc::new(serde_json::to_value(&self.entries[from..]).unwrap_or_default())));
            // closing the project must not lose what was said
            if had || !self.entries.is_empty() {
                s.touch();
            }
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
                    let _ = r.reply.send(tool_list(
                        all_tools()
                            .into_iter()
                            .filter(|t| w.way.refuses(t.name, t.read_only).is_none())
                            .map(|t| (t.name, t.title, t.description, t.schema, t.read_only)),
                    ));
                    continue;
                };
                let known = all_tools().into_iter().find(|t| t.name == name);
                w.doing = known.as_ref().map_or("Working", |t| t.title);
                // not only left out of the list: a model may call it all the same
                if let Some(why) = w.way.refuses(&name, known.is_some_and(|t| t.read_only)) {
                    let _ = r.reply.send(tool_reply(Err(why.into())));
                    continue;
                }
                if name == REMEMBER {
                    let answer = if w.suggested >= SUGGESTIONS {
                        Err("That is enough to remember for one request.".to_string())
                    } else {
                        let text: String =
                            args["text"].as_str().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ").chars().take(memory::LONGEST).collect();
                        let scope = Scope::from_name(args["about"].as_str());
                        let known = memory::notes(s, scope).iter().any(|n| n.text.eq_ignore_ascii_case(&text));
                        if text.is_empty() || known {
                            Err("That is empty, or kept already.".to_string())
                        } else {
                            w.suggested += 1;
                            let kind = if scope == Scope::Project { Kind::Decision } else { Kind::Preference };
                            self.entries.push(Entry::Remember(Suggested { text, scope, kind, decided: Decided::Open, note: None }));
                            Ok(("The user is asked; do not say that you will remember it.".to_string(), Vec::new()))
                        }
                    };
                    let _ = r.reply.send(tool_reply(answer));
                    continue;
                }
                if name == OFFER_SOUNDS {
                    let mut wishes: Vec<Wish> = args["sounds"].as_array().into_iter().flatten().filter_map(Wish::read).collect();
                    let answer = match sound_moments::settle(s, &mut wishes).and_then(|()| sound_moments::faults(s, &wishes)) {
                        _ if wishes.is_empty() => Err("`sounds` is a list of names, times and reasons".to_string()),
                        Err(e) => Err(e.to_string()),
                        Ok(f) if !f.is_empty() => Err(format!("Not shown to the user yet:\n- {}", f.join("\n- "))),
                        Ok(_) => {
                            self.entries.retain(|e| !matches!(e, Entry::Sounds(o) if o.decided == Decided::Open));
                            let picks = wishes.into_iter().map(|wish| Pick { wish, on: true }).collect();
                            self.entries.push(Entry::Sounds(SoundOffer { picks, decided: Decided::Open, problem: None }));
                            Ok(("Shown to the user, who decides; do not say that they were added.".to_string(), Vec::new()))
                        }
                    };
                    let _ = r.reply.send(tool_reply(answer));
                    continue;
                }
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
        if w.way.talk && matches!(self.entries.last(), Some(Entry::Assistant(_))) {
            self.entries.push(Entry::Talked);
        }
        self.over(s, w.turn, &w.label, w.check, w.way.hold.then_some(w.open));
    }

    /// Joins the edits of a request into one undo step and says so in the conversation.
    pub fn ended(&mut self, s: &mut Session, turn: Turn, label: &str) {
        self.over(s, turn, label, None, None);
    }
    fn over(&mut self, s: &mut Session, turn: Turn, label: &str, check: Option<UndoMark>, hold: Option<Option<ItemId>>) {
        match turn.end(s, label) {
            editor::Ended::Nothing => {}
            // what the check put right goes back together with the edit
            editor::Ended::Changed(mark) if check.is_some_and(|before| self.grown(before, mark)) => {}
            editor::Ended::Mixed => self.entries.push(Entry::Mixed),
            editor::Ended::Changed(_) if hold.is_some() => {
                if let Some((held, changes)) = Held::hold(s, hold.flatten()) {
                    self.entries.push(Entry::Proposal(Proposal { changes, decided: Decided::Open, held: Some(held) }));
                }
            }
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

    /// Whether the edit that `entry` belongs to is on the timeline: not undone, and no proposal that
    /// was not applied.
    pub fn stands(&self, entry: usize) -> bool {
        let end = self.entries.iter().skip(entry).find_map(|e| match e {
            Entry::Changed(c) => Some(!c.undone),
            // one that was applied has its `Changed` after it
            Entry::Proposal(p) if p.decided != Decided::Yes => Some(false),
            _ => None,
        });
        end.unwrap_or(true)
    }

    /// Put part `part` of the cuts at `entry` back.
    pub fn put_back(&mut self, s: &mut Session, entry: usize, part: usize) {
        if self.working() || !self.stands(entry) {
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
        c.statuses[1] = Some((Status::Ready, vec![Model { id: "b".into(), name: "B".into(), ..Default::default() }]));
        assert_eq!((c.ai(p, Some("a")).model, c.ai(p, Some("b")).model.as_deref(), c.ai(p, None).model), (None, Some("b"), None));
    }

    #[test]
    fn only_the_newest_card_of_a_graphic_has_its_versions() {
        let mut c = Chat::default();
        c.entries.extend([graphic(Making::Ready(1, String::new())), graphic(Making::Ready(2, String::new())), graphic(Making::Failed("x".into()))]);
        assert_eq!((c.versions(0), c.versions(1), c.versions(2)), (None, Some(2), None));
    }

    fn film() -> Session {
        let mut s = Session::default();
        s.execute("file.newSequence", json!({"width": 320, "height": 180, "fps": 25})).unwrap();
        for (n, color) in ["#0000ff", "#00ff00"].iter().enumerate() {
            let item = s.execute("file.newColorMatte", json!({"color": color, "seconds": 10})).unwrap()["item"].clone();
            s.execute("timeline.place", json!({"item": item, "track": "V1", "time": n as i64 * 10 * filmcraft_time::TICKS_PER_SECOND})).unwrap();
        }
        s
    }
    /// A request that adds a marker, as it ends in the mode `Show me first`.
    fn proposed(c: &mut Chat, s: &mut Session) -> usize {
        let (mut turn, open) = (Turn::begin(s), s.state.active_sequence);
        turn.before(s);
        s.execute("markers.add", json!({"time": 0, "name": "AI"})).unwrap();
        turn.after(s);
        c.over(s, turn, "AI: x", None, Some(open));
        c.open_proposal().unwrap()
    }

    #[test]
    fn a_proposal_changes_nothing_until_it_is_applied_and_is_undone_as_one() {
        let (mut s, mut c) = (film(), Chat::default());
        c.poll(&mut s);
        let was = s.project.clone();
        let n = proposed(&mut c, &mut s);
        assert_eq!(*s.project, *was);
        assert!(c.request("next").contains("NOT on the timeline"));
        // a plain yes needs no AI app
        c.send(&mut s, &Provider::Claude.into(), "Yes!");
        assert!(!c.working() && s.active_sequence().unwrap().markers.len() == 1);
        assert_eq!(c.standing(&s, n), Standing::Over, "decided");
        let last = c.entries.len() - 1;
        assert!(c.can_undo(&s, last));
        c.undo(&mut s, last);
        assert_eq!(*s.project, *was);

        let n = proposed(&mut c, &mut s);
        c.show(&mut s, n, true);
        c.turn_down(&mut s, n);
        assert_eq!(*s.project, *was);
        assert!(c.request("next").contains("turned your proposal down"));
    }

    #[test]
    fn a_proposal_can_not_be_applied_over_later_edits() {
        let (mut s, mut c) = (film(), Chat::default());
        c.poll(&mut s);
        let n = proposed(&mut c, &mut s);
        s.execute("markers.add", json!({"time": 0, "name": "mine"})).unwrap();
        c.apply(&mut s, n);
        assert_eq!(s.active_sequence().unwrap().markers.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["mine"]);
    }

    #[test]
    fn while_talking_no_tool_can_change_anything() {
        let (talk, hold) = (Way { talk: true, hold: false }, Way { talk: false, hold: true });
        let open: Vec<&str> = all_tools().iter().filter(|t| talk.refuses(t.name, t.read_only).is_none()).map(|t| t.name).collect();
        for t in ["cut", "edit", "grade", "add_sounds", "add_music", "rough_cut", "make_graphic", "camera_move", "correct_words"] {
            assert!(!open.contains(&t), "{t}");
        }
        assert!(open.contains(&"timeline") && open.contains(&"see"));
        assert!(talk.refuses("made_up", false).is_some());
        assert!(hold.refuses("make_graphic", false).is_some() && hold.refuses("cut", false).is_none());
    }

    #[test]
    fn what_to_remember_is_kept_at_once_corrected_and_sent_along() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = film();
        s.prefs_path = Some(dir.path().join("preferences.json"));
        let mut c = Chat::default();
        c.poll(&mut s);
        c.send(&mut s, &Provider::Claude.into(), "Remember that captions are yellow");
        assert!(!c.working(), "no AI app is asked");
        assert!(c.with_notes(&s, "add captions").starts_with("<memory>") && c.with_notes(&s, "x").contains("Captions are yellow"));
        let id = memory::notes(&s, Scope::Creator)[0].id.clone();
        memory::correct(&mut s, &id, "Captions are white").unwrap();
        assert!(!c.with_notes(&s, "x").split("<earlier>").next().unwrap().contains("yellow"));
        let n = c.entries.len() - 1;
        c.remember(&mut s, n, false).unwrap();
        assert!(!c.with_notes(&s, "x").contains("<memory>"));
    }

    #[test]
    fn old_talk_about_the_same_comes_back() {
        let mut c = Chat::default();
        c.entries.push(Entry::You("The sponsor logo goes top left".into()));
        c.entries.push(Entry::You("Trim the ending".into()));
        c.entries.push(Entry::You("x".repeat(MEMORY)));
        let r = c.request("where does the logo go");
        assert!(r.contains("sponsor logo") && !r.contains("Trim"), "{r}");
    }

    #[test]
    fn talk_is_not_lost_when_the_project_is_closed() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = film();
        let mut c = Chat::default();
        c.poll(&mut s);
        s.execute("file.saveAs", json!({"path": dir.path().join("a.fcproj").to_string_lossy()})).unwrap();
        c.poll(&mut s);
        assert!(!s.is_dirty());
        c.entries.push(Entry::You("Is it too long?".into()));
        c.poll(&mut s);
        assert!(s.is_dirty(), "so closing asks");
    }

    #[test]
    fn only_the_chosen_sounds_are_added_and_the_others_are_kept_in_mind() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = film();
        s.execute("file.saveAs", json!({"path": dir.path().join("a.fcproj").to_string_lossy()})).unwrap();
        let mut c = Chat::default();
        c.poll(&mut s);
        let was = s.project.clone();
        let pick = |name: &str, at: f64| Pick { wish: Wish { name: name.into(), at, level: "normal".into(), why: "the scene changes".into() }, on: true };
        c.entries.push(Entry::Sounds(SoundOffer { picks: vec![pick("Whoosh", 10.0), pick("Hit", 10.0)], decided: Decided::Open, problem: None }));
        c.pick_sound(0, 1, false);
        c.sound_level(0, 0, "soft");
        c.decide_sounds(&mut s, 0, true);
        let names: Vec<&str> = s.active_sequence().unwrap().audio_tracks.iter().flat_map(|t| &t.items).map(|i| i.name.as_str()).collect();
        assert!(names.len() == 1 && names[0].contains("Whoosh"), "{names:?}");
        assert!(memory::context(&s, "", 1000).contains("Did not want the sound Hit"));
        c.undo(&mut s, 1);
        assert_eq!(*s.project, *was);
    }
}
