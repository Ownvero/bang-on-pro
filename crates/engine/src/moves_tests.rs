use filmcraft_time::Tick;
use serde_json::json;

use crate::{Session, moves};

/// Two clips of one gradient, cut at 4 s, the second one starting late in its media.
fn session() -> Session {
    let dir = crate::media_test_util::tmp_dir(&format!("moves-{:?}", std::thread::current().id()));
    let png: Vec<u8> = (0..180u32).flat_map(|y| (0..320u32).flat_map(move |x| [(x * 255 / 319) as u8, (y * 255 / 179) as u8, 0, 255])).collect();
    let path = dir.join("g.png");
    std::fs::write(&path, filmcraft_export::encode_png(png, 320, 180).unwrap()).unwrap();
    let mut s = Session::default();
    s.execute("file.newSequence", json!({"width": 320, "height": 180, "fps": 25})).unwrap();
    s.execute("file.saveAs", json!({"path": dir.join("Film.fcproj").to_string_lossy()})).unwrap();
    s.execute("file.import", json!({"paths": [path.to_string_lossy()]})).unwrap();
    let item = s.project.items.values().find(|i| matches!(i.kind, filmcraft_project::ItemKind::Media(_))).unwrap().id;
    let sec = |t: f64| Tick::from_seconds_f64(t).0;
    for (at, from) in [(0.0, 0.0), (4.0, 10.0)] {
        s.execute("timeline.place", json!({"item": item.0, "track": "V1", "time": sec(at), "duration": sec(4.0), "sourceIn": sec(from)})).unwrap();
    }
    s
}

/// The red of the pixel at `x` (0 to 1) of the middle row: where in the gradient the frame looks.
fn red(s: &Session, t: f64, x: f64) -> i32 {
    let i = s.try_render_program_at(1.0, Tick::from_seconds_f64(t)).unwrap();
    i32::from(i.over_black_rgba8()[(i.h / 2 * i.w + (x * (i.w - 1) as f64) as usize) * 4])
}

#[test]
fn a_punch_in_keeps_the_focus_in_place_and_ends_on_the_cut() {
    let mut s = session();
    let plain = [red(&s, 3.0, 0.25), red(&s, 3.0, 0.9), red(&s, 5.0, 0.9)];
    let (a, b) = moves::camera(&mut s, "Punch in", 2.0, Some(3.9), Some(1.5), [0.25, 0.5]).unwrap();
    assert_eq!((a, b), (2.0, 4.0));
    assert!((red(&s, 1.9, 0.9) - plain[1]).abs() <= 3, "not before");
    assert!((red(&s, 3.0, 0.25) - plain[0]).abs() <= 4, "the focus stays");
    assert!(red(&s, 3.0, 0.9) < plain[1] - 30 && red(&s, 3.9, 0.9) < plain[1] - 30, "closer until the cut");
    assert!((red(&s, 5.0, 0.9) - plain[2]).abs() <= 3, "the next shot is as it was");
    assert!(moves::camera(&mut s, "Shake", 2.5, None, None, [0.5, 0.5]).is_err(), "it already moves");
}

#[test]
fn every_move_leaves_the_frame_filled_and_the_rest_alone() {
    for (name, _) in moves::MOVES {
        let mut s = session();
        let plain = red(&s, 7.8, 0.9);
        // across the cut, and ending where there is none
        moves::camera(&mut s, name, 3.0, Some(6.0), None, [0.5, 0.4]).unwrap();
        for n in 0..40 {
            let i = s.try_render_program_at(0.5, Tick::from_seconds_f64(2.9 + n as f64 * 0.08)).unwrap();
            assert!(i.px.as_chunks::<4>().0.iter().all(|p| p[3] > 0.99), "{name} shows an edge at {}", 2.9 + n as f64 * 0.08);
        }
        assert!((red(&s, 7.8, 0.9) - plain).abs() <= 3, "{name}");
        s.active_sequence().unwrap().check().unwrap();
    }
}

#[test]
fn every_transition_goes_on_the_nearest_cut_with_its_sound() {
    for c in moves::CHANGES {
        let mut s = session();
        let mark = s.undo_mark();
        let (at, _) = moves::transition(&mut s, c.name, 3.6, true).unwrap();
        assert_eq!(at, 4.0);
        assert_eq!(s.steps_since(mark), Some(1), "{}", c.name);
        assert_eq!(s.active_sequence().unwrap().video_tracks.iter().map(|t| t.transitions.len()).sum::<usize>(), 1);
    }
    assert!(moves::transition(&mut session(), "Whip", 1.0, false).is_err(), "no cut there");
}
