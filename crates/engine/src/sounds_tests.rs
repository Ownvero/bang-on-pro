use std::path::Path;

use serde_json::json;

use crate::sounds::{self, Level};
use crate::{Session, previews};

/// Two notes a beat with a kick, so that there is something to refit to.
fn tune(path: &Path, seconds: f64) {
    let (ch, _) = filmcraft_audio_dsp::remix::test_music(48_000, 120.0, (seconds / 2.0).ceil() as usize, 3);
    let n = ((seconds * 48_000.0) as usize).min(ch[0].len());
    let both: Vec<f32> = (0..n).flat_map(|i| [ch[0][i] * 0.5, ch[ch.len() - 1][i] * 0.5]).collect();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, previews::write_wav_f32(&both, 48_000)).unwrap();
}

fn session(name: &str) -> (Session, std::path::PathBuf) {
    let dir = crate::media_test_util::tmp_dir(name);
    let mut s = Session::default();
    s.execute("file.newSequence", json!({"width": 320, "height": 180, "fps": 25})).unwrap();
    let item = s.execute("file.newColorMatte", json!({"color": "#0000ff", "seconds": 20})).unwrap()["item"].clone();
    s.execute("timeline.place", json!({"item": item, "track": "V1", "time": 0})).unwrap();
    s.execute("file.saveAs", json!({"path": dir.join("Film.fcproj").to_string_lossy()})).unwrap();
    (s, dir)
}

#[test]
fn sounds_land_on_their_moment_on_tracks_of_their_own() {
    let (mut s, dir) = session("sounds");
    let end = s.active_sequence().unwrap().duration();
    let at = |name: &str, t: f64| (name.to_string(), t, Level::Normal);
    let mark = s.undo_mark();
    let p = sounds::place(&mut s, &[at("Pop", 2.0), at("riser", 5.0), at("Hit deep", 5.0), at("Whoosh", 0.0), at("Hit deep", 4.5)]).unwrap();
    assert!((p[0].from - 2.0).abs() < 0.05, "a pop starts on its moment: {p:?}");
    assert!(p[1].from < 3.2 && (p[1].to - 5.0).abs() < 0.15, "a riser ends on it: {p:?}");
    assert!((p[2].from - 5.0).abs() < 0.05 && p[3].from == 0.0, "{p:?}");
    let q = s.active_sequence().unwrap();
    q.check().unwrap();
    assert_eq!(q.duration(), end);
    let track = |n: usize| q.find_item(filmcraft_project::ClipId(p[n].clip)).unwrap().0;
    assert!(track(2) != track(4), "two long hits overlap, so they need two tracks");
    assert!(s.project.items.values().filter(|i| i.name.contains("Hit deep")).count() == 1, "one file serves both");
    assert!(dir.join("Film sounds/Pop.wav").is_file());
    assert_eq!(s.steps_since(mark), Some(1));
    assert!(sounds::place(&mut s, &[at("Pop", 2.0), at("Nothing", 3.0)]).is_err());
    assert_eq!(s.steps_since(mark), Some(1), "nothing is added when one is wrong");
    std::fs::remove_dir_all(dir).unwrap();
}

/// The highest sample of the whole timeline from `from`, for `seconds`.
fn peak(s: &Session, from: f64, seconds: f64) -> f32 {
    let q = s.active_sequence().unwrap();
    let sr = f64::from(q.settings.sample_rate);
    let media = s.media.provider(s.project.clone(), s.services.clone());
    let b = filmcraft_render::audio::mix_sequence(&s.project, q, (from * sr) as i64, (seconds * sr) as usize, &media);
    b.channels[0].iter().fold(0.0, |m, x| m.max(x.abs()))
}

#[test]
fn sounds_are_heard_at_any_sample_rate() {
    for rate in [44_100, 48_000] {
        let (mut s, dir) = session(&format!("heard-{rate}"));
        s.execute("sequence.settings", json!({"sampleRate": rate})).unwrap();
        assert_eq!(s.active_sequence().unwrap().settings.sample_rate, rate);
        sounds::place(&mut s, &[("Hit deep".into(), 5.0, Level::Normal)]).unwrap();
        assert!(peak(&s, 5.0, 0.5) > 0.05 && peak(&s, 3.0, 1.0) == 0.0, "{rate}: {}", peak(&s, 5.0, 0.5));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn the_folder_of_the_user_is_offered_and_music_is_fitted() {
    let (mut s, dir) = session("music");
    tune(&dir.join("mine/Music/Calm.wav"), 40.0);
    std::fs::write(dir.join("mine/notes.txt"), "no sound").unwrap();
    assert!(sounds::all(sounds::folder(&s).as_deref()).iter().all(|c| c.built_in));
    s.prefs.sounds_folder = dir.join("mine").to_string_lossy().into_owned();
    let own: Vec<String> = sounds::all(sounds::folder(&s).as_deref()).into_iter().filter(|c| !c.built_in).map(|c| c.name).collect();
    assert_eq!(own, ["Music/Calm"]);
    let mark = s.undo_mark();
    let (p, how) = sounds::music(&mut s, "Music/Calm", 0.0, None, Level::Normal).unwrap();
    assert!(p.from == 0.0 && (p.to - 20.0).abs() < 0.6 && p.to <= 20.01, "{p:?} {how}");
    assert_eq!(s.steps_since(mark), Some(1));
    let q = s.active_sequence().unwrap();
    q.check().unwrap();
    assert!((q.duration().seconds() - 20.0).abs() < 0.01);
    assert!(sounds::music(&mut s, "Pop", 0.0, None, Level::Normal).is_err(), "an effect is no music");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn every_tune_of_the_app_is_there_and_is_kept_with_the_project() {
    let (mut s, dir) = session("tunes");
    let there: Vec<_> = sounds::all(None).into_iter().filter(|c| c.file.is_some()).collect();
    assert_eq!(there.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), sounds::TUNES.iter().map(|t| t.0).collect::<Vec<_>>());
    let mut refitted = 0;
    for name in there.iter().map(|c| &c.name) {
        let (p, how) = sounds::music(&mut s, name, 0.0, None, Level::Normal).unwrap();
        assert!(p.from == 0.0 && (p.to - 20.0).abs() < 0.6, "{p:?} {how}");
        assert!(dir.join(format!("Film sounds/{name}.mp3")).is_file(), "a copy of its own");
        let seq = s.active_sequence().unwrap();
        let i = seq.find_item(filmcraft_project::ClipId(p.clip)).unwrap().1;
        assert!((seq.duration().seconds() - 20.0).abs() < 0.01, "{name} makes the timeline longer");
        // some have no place to cut so short, and fade out
        if let Some(r) = filmcraft_render::remix::Remix::of(i) {
            assert!(r.original.seconds() > 100.0, "{name}: refitted from the whole tune, not from its start");
            refitted += 1;
        }
        let loud = sounds::alone(&s, p.clip).unwrap();
        assert!((-26.0..=-18.0).contains(&loud), "{name}: {loud}");
        assert!(peak(&s, 1.0, 3.0) > 0.02, "{name} opens too quietly to be heard");
        assert!(peak(&s, 14.0, 4.0) > 0.02, "{name} is over too early");
        s.execute("edit.undo", json!({})).unwrap();
    }
    assert!(refitted >= 8, "{refitted}");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_quiet_opening_and_a_silent_end_are_noticed() {
    let levels = |loud: &[(usize, f64)]| loud.iter().flat_map(|(s, l)| vec![*l; s * 100]).collect::<Vec<f64>>();
    assert_eq!(sounds::gets_going(&levels(&[(60, 1.0)])), 0.0);
    assert_eq!(sounds::gets_going(&levels(&[(8, 0.05), (60, 1.0)])), 8.0);
    assert_eq!(sounds::gets_going(&levels(&[(8, 0.5), (60, 1.0)])), 0.0, "a little quieter is how music starts");
    assert_eq!(sounds::gets_going(&levels(&[(2, 1.0), (6, 0.01), (60, 1.0)])), 8.0, "a single hit is no start");
    assert_eq!(sounds::gets_going(&[]), 0.0);
    assert_eq!(sounds::over(&levels(&[(60, 1.0), (9, 0.001)])), 61.0, "the silence at the end is left out");
    assert!(sounds::over(&levels(&[(60, 1.0)])) >= 60.0);
}
