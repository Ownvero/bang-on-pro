use serde_json::{Value, json};

use crate::Session;
use crate::assistant::{Answer, Call, Ended, Turn, put_back, tools};
use filmcraft_project::{TrackItem, Transcript};
use filmcraft_speech::FixedTranscriber;
use filmcraft_time::Tick;

fn call(s: &mut Session, name: &str, args: Value) -> Result<Answer, String> {
    let mut c = Call::new(name, args);
    for _ in 0..2000 {
        if let Some(r) = c.poll(s) {
            return r;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
        s.poll_persistence();
    }
    panic!("{name} never answered");
}

/// The demo's first spoken clip in a sequence of its own, saying "one two three four five six", a
/// word every half second from 1 s of the timeline.
fn session() -> Session {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    let item = s.active_sequence().unwrap().audio_tracks[0].items[0].item;
    s.execute("file.newSequenceFromClip", json!({"items": [item.0]})).unwrap();
    let first = s.active_sequence().unwrap().all_tracks().flat_map(|t| &t.items).next().unwrap().source_in;
    let tick = |t: f64| (Tick::from_seconds_f64(t) + first).0;
    let words: Vec<Value> = ["one", "two", "three", "four", "five", "six"]
        .iter()
        .enumerate()
        .map(|(i, w)| json!({"text": w, "start": tick(1.0 + i as f64 * 0.5), "end": tick(1.4 + i as f64 * 0.5)}))
        .collect();
    s.execute("transcript.set", json!({"item": item.0, "transcript": {"language": "en", "speakers": [], "words": words}})).unwrap();
    s
}

#[test]
fn misheard_words_are_corrected_without_moving_anything() {
    let mut s = session();
    let fix = |at: f64, was: &str, now: &str| json!({"at": at, "was": was, "now": now});
    let bad = call(&mut s, "correct_words", json!({"corrections": [fix(1.0, "one", "won"), fix(3.0, "nine", "ten")]})).unwrap_err();
    assert!(bad.contains("nothing was corrected"), "{bad}");
    assert!(call(&mut s, "correct_words", json!({"corrections": [fix(1.0, "one two", "a"), fix(1.5, "two", "b")]})).is_err());
    let (before, steps) = (lanes(&s), s.history.undo.len());
    call(&mut s, "correct_words", json!({"corrections": [fix(1.1, "One", "Won,"), fix(1.5, "two three", "too"), fix(3.0, "five", "fi ve!")]})).unwrap();
    let words = call(&mut s, "words", json!({})).unwrap().text;
    assert!(words.contains("Won,(1.00-1.40) too(1.50-2.40) four(2.50-2.90) fi(3.00-3.16) ve!(3.16-3.40) six("), "{words}");
    assert_eq!((lanes(&s), s.history.undo.len()), (before, steps + 1));
}

fn lanes(s: &Session) -> Vec<Vec<(i64, i64, i64)>> {
    let of = |i: &TrackItem| (i.start.0, i.end().0, i.source_in.0);
    s.active_sequence().unwrap().all_tracks().map(|t| t.items.iter().map(of).collect()).collect()
}

/// What plays, ignoring cuts that go straight on (a part put back leaves its cut points).
fn played(s: &Session) -> Vec<Vec<(i64, i64, i64)>> {
    let join = |lane: Vec<(i64, i64, i64)>| {
        lane.into_iter().fold(Vec::<(i64, i64, i64)>::new(), |mut out, c| {
            match out.last_mut() {
                Some(l) if l.1 == c.0 && l.2 + (l.1 - l.0) == c.2 => l.1 = c.1,
                _ => out.push(c),
            }
            out
        })
    };
    lanes(s).into_iter().map(join).collect()
}

#[test]
fn a_request_is_one_undo_step_and_reports_what_it_cut() {
    let mut s = session();
    let (before, steps) = (lanes(&s), s.history.undo.len());
    let mut turn = Turn::begin(&s);
    turn.before(&s);
    // sent out of order, and times are those before any cut
    let a = call(&mut s, "cut", json!({"ranges": [{"from": 2.95, "to": 3.45, "why": "filler"}, {"from": 1.45, "to": 1.95, "why": "false start"}]})).unwrap();
    turn.after(&s);
    assert_eq!(a.removed.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(), ["two", "five"]);
    assert!(a.text.contains("No word was chopped"), "{}", a.text);
    turn.before(&s);
    call(&mut s, "edit", json!({"steps": [{"command": "markers.add", "params": {"time": "1.0s", "name": "here"}}]})).unwrap();
    turn.after(&s);
    let w = call(&mut s, "words", json!({})).unwrap().text;
    assert!(w.contains("one") && w.contains("three") && !w.contains("two") && !w.contains("five"), "{w}");
    let Ended::Changed(mark) = turn.end(&mut s, "AI: tidy up") else { panic!("one step") };
    assert_eq!(s.undo_mark(), mark);
    assert_eq!(s.history.undo.len(), steps + 1);
    assert_eq!(s.history.undo.last().unwrap().0, "AI: tidy up");
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(lanes(&s), before);
}

#[test]
fn the_users_own_edits_are_never_joined_into_the_assistants() {
    let mut s = session();
    let mut turn = Turn::begin(&s);
    turn.before(&s);
    call(&mut s, "cut", json!({"ranges": [{"from": 1.45, "to": 1.95, "why": "x"}]})).unwrap();
    turn.after(&s);
    s.execute("markers.add", json!({"name": "mine"})).unwrap();
    let steps = s.history.undo.len();
    assert_eq!(turn.end(&mut s, "AI"), Ended::Mixed);
    assert_eq!(s.history.undo.len(), steps);
    let turn = Turn::begin(&s);
    assert_eq!(turn.end(&mut s, "AI"), Ended::Nothing);
}

#[test]
fn speech_cut_clamps_out_of_kept_words_instead_of_chopping_them() {
    let mut s = session();
    // "one" is 1.00..1.40, "two" is 1.50..1.90, "three" is 2.00..2.40.
    // A sloppy AI cut starting at 1.20 (mid-"one") and ending at 2.10 (mid-"three") must clamp
    // out of both kept words and remove only "two".
    let a = call(&mut s, "cut", json!({"ranges": [{"from": 1.20, "to": 2.10, "why": "false start"}]})).unwrap();
    assert!(a.text.contains("No word was chopped"), "{}", a.text);
    assert_eq!(a.removed.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(), ["two"]);
    let w = call(&mut s, "words", json!({})).unwrap().text;
    assert!(w.contains("one") && !w.contains("two") && w.contains("three"), "{w}");
}

#[test]
fn a_chopped_word_is_reported_and_a_gap_is_left_when_asked() {
    let mut s = session();
    let long = s.active_sequence().unwrap().duration();
    let a = call(&mut s, "cut", json!({"ranges": [{"from": 1.2, "to": 1.95, "why": "x"}], "close_gaps": false})).unwrap();
    assert!(a.text.contains("CHOPPED") && a.text.contains("\"one\""), "{}", a.text);
    assert_eq!(s.active_sequence().unwrap().duration(), long, "the gap stays");
    for bad in [json!([]), json!([{"from": 3, "to": 2, "why": "x"}]), json!([{"from": 90000, "to": 90001, "why": "x"}]), json!([{"from": 1, "why": "x"}])] {
        assert!(call(&mut s, "cut", json!({"ranges": bad})).is_err());
    }
}

#[test]
fn removed_parts_go_back_exactly_where_they_were_in_any_order() {
    let mut s = session();
    let before = played(&s);
    let a = call(
        &mut s,
        "cut",
        json!({"ranges": [{"from": 0, "to": 0.9, "why": "start"}, {"from": 1.45, "to": 1.95, "why": "x"}, {"from": 2.95, "to": 3.45, "why": "y"}]}),
    )
    .unwrap();
    assert_ne!(played(&s), before);
    for i in [1, 2, 0] {
        put_back(&mut s, &a.removed[i]).unwrap();
        assert!(put_back(&mut s, &a.removed[i]).is_err(), "only once");
    }
    assert_eq!(played(&s), before);
}

#[test]
fn files_and_the_rest_of_the_app_are_out_of_reach() {
    let mut s = session();
    let steps = s.history.undo.len();
    for (command, params) in [
        ("file.exportMedia", json!({"path": "/tmp/x.mp4"})),
        ("file.import", json!({"paths": ["/etc/hosts"]})),
        ("file.saveAs", json!({"path": "/tmp/x"})),
        ("prefs.set", json!({"key": "x", "value": 1})),
        ("edit.undo", json!({})),
        ("captions.setStyle", json!({"path": "/tmp/x"})),
        ("graphics.template.apply", json!({"template": "/tmp/x.fcgt"})),
        ("effects.setParam", json!({"param": "x", "value": "/tmp/x.cube"})),
        ("effects.setParam", json!({"param": "x", "value": "\\\\host\\share"})),
        ("graphics.set", json!({"values": ["C:/x.png"]})),
        ("no.such", json!({})),
    ] {
        assert!(call(&mut s, "edit", json!({"steps": [{"command": command, "params": params}]})).is_err(), "{command}");
    }
    assert_eq!(s.history.undo.len(), steps);
    call(&mut s, "edit", json!({"steps": [{"command": "markers.add", "params": {"time": 0, "name": "/ new part"}}]})).unwrap();
    let all = call(&mut s, "find_commands", json!({})).unwrap().text;
    assert!(all.contains("timeline.move") && !all.contains("file.export") && !all.contains("file.import"));
    for id in super::assistant::ALLOWED {
        assert!(crate::commands::find(id).is_some(), "{id} is not a command");
        assert!(all.contains(id) || all.len() >= 24_000, "{id}");
    }
}

#[test]
fn looks_listens_and_rough_cuts() {
    let mut s = session();
    let t = call(&mut s, "timeline", json!({})).unwrap().text;
    assert!(t.contains("fps") && t.contains("clip ") && t.contains("listened to"), "{t}");
    let a = call(&mut s, "see", json!({"seconds": [0.5, 1.0]})).unwrap();
    assert!(a.images.len() == 2 && a.images[0].starts_with(b"\x89PNG"));
    assert!(call(&mut s, "see", json!({"seconds": [99999]})).is_err());
    // a clip nobody has listened to: the answer waits for the recogniser, and the window does not
    let item = s.active_sequence().unwrap().audio_tracks[0].items[0].item;
    let words = (*s.project.transcripts[&item]).clone();
    s.execute("transcript.delete", json!({"items": [item.0]})).unwrap();
    assert!(call(&mut s, "words", json!({})).unwrap_err().contains("listen"));
    s.transcriber = Some(std::sync::Arc::new(FixedTranscriber { transcript: Transcript { source: String::new(), ..words }, id: "fixed".into() }));
    assert!(Call::new("listen", json!({})).poll(&mut s).is_none());
    // undoing the request afterwards keeps the words heard
    let mut turn = Turn::begin(&s);
    assert!(call(&mut s, "listen", json!({})).unwrap().text.contains("three"));
    turn.before(&s);
    call(&mut s, "cut", json!({"ranges": [{"from": 1.45, "to": 1.95, "why": "x"}]})).unwrap();
    turn.after(&s);
    assert!(matches!(turn.end(&mut s, "AI"), Ended::Changed(_)));
    s.execute("edit.undo", json!({})).unwrap();
    assert!(s.project.transcripts.contains_key(&item));
    for t in tools() {
        assert_eq!(t.schema["additionalProperties"], false, "{}", t.name);
    }
    assert!(call(&mut s, "delete_everything", json!({})).is_err());
}
