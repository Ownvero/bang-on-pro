//! An AI edit that is shown before it is kept. The edit is really made, as one undo step, and taken
//! back at once; what the user then looks at and applies is that very step, never a second try.

use std::collections::BTreeMap;
use std::sync::Arc;

use filmcraft_project::{ClipId, ItemId, Project, Sequence, TrackItem};

use crate::{Session, UndoMark};

/// An edit that is held back. It holds as long as nothing else is edited.
pub struct Held {
    /// The top of the history without and with the edit.
    without: UndoMark,
    with: UndoMark,
    /// The project with the edit.
    after: Arc<Project>,
    /// The sequence open without and with it: a rough cut opens a new one, which history does not keep.
    open: [Option<ItemId>; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// The timeline is as it was before.
    Hidden,
    /// The timeline shows the edit.
    Shown,
    /// Something else was edited since: it can't be shown or applied any more.
    Over,
}

impl Held {
    /// Takes the last undo step back and holds it, with what it changes in words. `was` is the
    /// sequence that was open before the edit.
    pub fn hold(s: &mut Session, was: Option<ItemId>) -> Option<(Held, Vec<String>)> {
        let with = s.undo_mark();
        let (after, sequence) = (s.project.clone(), s.state.active_sequence);
        s.undo()?;
        open(s, was);
        let changes = differences(&s.project, &after, sequence);
        Some((Held { without: s.undo_mark(), with, after, open: [was, sequence] }, changes))
    }
    pub fn standing(&self, s: &Session) -> Standing {
        if s.undo_mark() == self.with && Arc::ptr_eq(&s.project, &self.after) {
            Standing::Shown
        } else if s.undo_mark() == self.without && s.history.redo.last().is_some_and(|r| Arc::ptr_eq(&r.1, &self.after)) {
            Standing::Hidden
        } else {
            Standing::Over
        }
    }
    /// Shows the edit on the timeline or takes it off again. False when it is over.
    pub fn show(&self, s: &mut Session, on: bool) -> bool {
        match (self.standing(s), on) {
            (Standing::Over, _) => return false,
            (Standing::Hidden, true) => {
                s.redo();
                open(s, self.open[1]);
            }
            (Standing::Shown, false) => {
                s.undo();
                open(s, self.open[0]);
            }
            _ => {}
        }
        true
    }
    /// Takes it off the timeline for good: Redo does not bring it back.
    pub fn discard(self, s: &mut Session) {
        if self.show(s, false) {
            s.history.redo.pop();
        }
    }
    /// The mark of the edit once it is applied, for undoing it.
    pub fn mark(&self) -> UndoMark {
        self.with
    }
}

fn open(s: &mut Session, sequence: Option<ItemId>) {
    if let Some(id) = sequence.filter(|i| s.project.sequence(*i).is_some()) {
        s.state.active_sequence = Some(id);
        if !s.state.open_sequences.contains(&id) {
            s.state.open_sequences.push(id);
        }
    }
}

fn time(seconds: f64) -> String {
    format!("{}:{:04.1}", (seconds / 60.0) as u64, seconds % 60.0)
}

/// What differs between two states of a sequence, in short lines for the user.
pub fn differences(before: &Project, after: &Project, sequence: Option<ItemId>) -> Vec<String> {
    let mut out = Vec::new();
    let Some(now) = sequence.and_then(|i| after.sequence(i)) else { return out };
    let Some(was) = sequence.and_then(|i| before.sequence(i)) else {
        let clips = now.all_tracks().map(|t| t.items.len()).sum::<usize>();
        out.push(format!("A new sequence: {clips} clips, {}", time(now.duration().seconds())));
        return out;
    };
    let (a, b) = (was.duration().seconds(), now.duration().seconds());
    if (a - b).abs() > 0.001 {
        out.push(format!("Length: {} → {}", time(a), time(b)));
    }
    let clips = |q: &Sequence| -> BTreeMap<ClipId, (String, TrackItem)> {
        q.all_tracks().flat_map(|t| t.items.iter().map(|i| (i.id, (t.name.clone(), i.clone())))).collect()
    };
    let (old, new) = (clips(was), clips(now));
    let list = |out: &mut Vec<String>, what: &str, clips: Vec<&(String, TrackItem)>| {
        const FEW: usize = 6;
        for (track, i) in clips.iter().take(FEW) {
            out.push(format!("{what}: {} on {track}, {}–{}", i.name, time(i.start.seconds()), time(i.end().seconds())));
        }
        if clips.len() > FEW {
            out.push(format!("{what}: {} more", clips.len() - FEW));
        }
    };
    // the second half of a clip that was split has a new id, but nothing new was put in
    let half = |i: &TrackItem| old.values().any(|(_, o)| o.item == i.item && o.source_in <= i.source_in && i.source_out() <= o.source_out());
    let (split, added): (Vec<_>, Vec<_>) = new.iter().filter(|(id, _)| !old.contains_key(id)).map(|x| x.1).partition(|(_, i)| half(i));
    if !split.is_empty() {
        out.push(format!("Pieces that clips were split into: {}", split.len()));
    }
    list(&mut out, "Added", added);
    list(&mut out, "Removed", old.iter().filter(|(id, _)| !new.contains_key(id)).map(|x| x.1).collect());
    let both: Vec<_> = new.iter().filter_map(|(id, n)| Some((old.get(id)?, n))).collect();
    let same_place = |o: &TrackItem, n: &TrackItem| (o.start, o.duration, o.source_in) == (n.start, n.duration, n.source_in);
    let moved = both.iter().filter(|(o, n)| o.0 != n.0 || !same_place(&o.1, &n.1)).count();
    if moved > 0 {
        out.push(format!("Moved or trimmed: {moved} clips"));
    }
    let looks: Vec<_> = both.iter().filter(|(o, n)| o.1.effects != n.1.effects).map(|(_, n)| *n).collect();
    list(&mut out, "Effects or colour changed", looks);
    let captions = |q: &Sequence| q.caption_tracks.iter().map(|t| t.captions.len()).sum::<usize>();
    if was.caption_tracks != now.caption_tracks {
        out.push(format!("Captions: {} → {}", captions(was), captions(now)));
    }
    if was.markers != now.markers {
        out.push(format!("Markers: {} → {}", was.markers.len(), now.markers.len()));
    }
    let transitions = |q: &Sequence| q.all_tracks().map(|t| t.transitions.len()).sum::<usize>();
    if transitions(was) != transitions(now) {
        out.push(format!("Transitions: {} → {}", transitions(was), transitions(now)));
    }
    if out.is_empty() {
        out.push("A change to settings, sound levels or the project's contents".into());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn film() -> Session {
        let mut s = Session::default();
        s.execute("file.newSequence", json!({"width": 320, "height": 180, "fps": 25})).unwrap();
        let item = s.execute("file.newColorMatte", json!({"color": "#0000ff", "seconds": 4})).unwrap()["item"].clone();
        s.execute("timeline.place", json!({"item": item, "track": "V1", "time": 0})).unwrap();
        s
    }

    #[test]
    fn what_is_shown_is_what_is_applied() {
        let mut s = film();
        let was = s.project.clone();
        let was_open = s.state.active_sequence;
        let clip = s.active_sequence().unwrap().video_tracks[0].items[0].id.0;
        s.execute("timeline.delete", json!({"clips": [clip]})).unwrap();
        let edited = s.project.clone();
        let (h, changes) = Held::hold(&mut s, was_open).unwrap();
        assert_eq!(*s.project, *was, "nothing is changed yet");
        assert!(changes.iter().any(|c| c.starts_with("Removed")), "{changes:?}");
        assert!(h.show(&mut s, true) && *s.project == *edited && h.standing(&s) == Standing::Shown);
        assert!(h.show(&mut s, false) && *s.project == *was);
        h.discard(&mut s);
        assert!(s.redo().is_none(), "discarded for good");
    }

    #[test]
    fn a_new_sequence_is_open_only_while_it_is_shown() {
        let mut s = film();
        let was = s.state.active_sequence;
        s.execute("file.newSequence", json!({"width": 320, "height": 180, "fps": 25})).unwrap();
        let new = s.state.active_sequence;
        assert_ne!(was, new);
        let (h, changes) = Held::hold(&mut s, was).unwrap();
        assert!(changes[0].starts_with("A new sequence"), "{changes:?}");
        assert_eq!(s.state.active_sequence, was);
        h.show(&mut s, true);
        assert_eq!(s.state.active_sequence, new);
        h.show(&mut s, false);
        assert_eq!(s.state.active_sequence, was);
    }

    #[test]
    fn an_edit_of_the_user_ends_it() {
        let mut s = film();
        s.execute("markers.add", json!({"time": 0})).unwrap();
        let open = s.state.active_sequence;
        let (h, _) = Held::hold(&mut s, open).unwrap();
        s.execute("markers.add", json!({"time": 0, "name": "mine"})).unwrap();
        let mine = s.project.clone();
        assert!(h.standing(&s) == Standing::Over && !h.show(&mut s, true));
        h.discard(&mut s);
        assert_eq!(*s.project, *mine);
    }
}
