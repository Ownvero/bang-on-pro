use std::sync::Arc;

use filmcraft_media::DemoScene;
use serde_json::{Value, json};

use crate::assistant::{Answer, Call};
use crate::media_test_util::{make_movie, session_with, tmp_dir};
use crate::reference::{Follows, Reference, of_timeline};
use crate::{Session, UndoMark};

fn call(s: &mut Session, name: &str, args: Value) -> Result<Answer, String> {
    let mut c = Call::new(name, args);
    for _ in 0..12_000 {
        if let Some(r) = c.poll(s) {
            return r;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("{name} never answered");
}

#[test]
fn a_reference_is_studied_looked_at_and_compared_without_touching_the_project() {
    let dir = tmp_dir("reference");
    let (a, b, cut) = (dir.join("a.mov"), dir.join("b.mov"), dir.join("cut.mov"));
    make_movie(&a, DemoScene::ALL[0], 320, 180, 48);
    make_movie(&b, DemoScene::ALL[1], 320, 180, 36);
    // a finished video of two shots: 2 s and 1.5 s
    let (s, _, seq) = session_with(&[&a, &b]);
    let provider = s.media.provider(s.project.clone(), s.services.clone());
    let settings =
        filmcraft_export::ExportSettings { format: filmcraft_export::Format::ProRes, path: cut.to_string_lossy().into_owned(), ..Default::default() };
    filmcraft_export::export(&s.project, seq, &settings, &provider, &Default::default()).unwrap();

    let (mut s, _, _) = session_with(&[&a]);
    let none = call(&mut s, "study_reference", json!({})).unwrap_err();
    assert!(none.contains("no reference video is attached"), "{none}");
    let (before, items): (UndoMark, _) = (s.undo_mark(), s.project.items.len());
    s.reference = Some(Arc::new(Reference::open(&s, &cut.to_string_lossy(), || {})));
    let r = call(&mut s, "study_reference", json!({})).unwrap();
    let study = s.reference.as_ref().unwrap().study().unwrap().unwrap();
    assert_eq!(study.shots.len(), 2, "{}", r.text);
    assert!((study.shots[1].from - 2.0).abs() < 0.01 && study.shots[1].follows == Some(Follows::New), "{:?}", study.shots);
    assert_eq!(r.images.len(), 1, "a short video is one sheet");
    assert!(r.text.contains("Shots: 2") && r.text.contains("320x180"), "{}", r.text);

    assert_eq!(call(&mut s, "look_at_reference", json!({"seconds": [0.5, 3.0]})).unwrap().images.len(), 2);
    assert!(call(&mut s, "look_at_reference", json!({"seconds": [99.0]})).unwrap_err().contains("3.5 s long"));
    assert!(call(&mut s, "look_at_reference", json!({"seconds": []})).is_err());
    let c = call(&mut s, "compare", json!({})).unwrap().text;
    assert!(c.contains("reference: 2, ") && c.contains("timeline:  1, "), "{c}");
    assert!(s.undo_mark() == before && s.project.items.len() == items, "the project is as it was");

    s.reference = Some(Arc::new(Reference::open(&s, "/nowhere/gone.mp4", || {})));
    assert!(call(&mut s, "compare", json!({})).unwrap_err().contains("could not be studied"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_punch_in_on_the_timeline_is_measured() {
    let dir = tmp_dir("reference-zoom");
    let a = dir.join("a.mov");
    make_movie(&a, DemoScene::ALL[0], 320, 180, 48);
    let (mut s, _, seq) = session_with(&[&a]);
    let t = s.active_sequence().unwrap().settings.frame_rate.tick_of(24);
    s.execute("sequence.addEdit", json!({"time": t.0})).unwrap();
    let mut p = (*s.project).clone();
    let clip = p.sequence_mut(seq).unwrap().video_tracks[0].items.last_mut().unwrap();
    clip.effect_mut("motion").unwrap().param_mut("scale").unwrap().value = filmcraft_project::ParamValue::Float(130.0);
    s.project = Arc::new(p);
    let study = of_timeline(&s).unwrap().recv().unwrap().unwrap();
    assert!(matches!(study.shots[1].follows, Some(Follows::Same(z)) if (1.22..1.38).contains(&z)), "{:?}", study.shots);
    std::fs::remove_dir_all(dir).unwrap();
}
