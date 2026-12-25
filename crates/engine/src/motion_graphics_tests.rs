use std::path::Path;

use serde_json::json;

use crate::Session;
use crate::motion_graphics::{self as motion, Design, Order};
use filmcraft_project::ClipId;
use filmcraft_time::{FrameRate, Tick};

/// The movie of `version`: a half-clear square of `color` in the top left of a clear frame.
fn draw(o: &Order, version: usize, color: [u8; 3]) {
    let dir = o.folder.join("frames");
    std::fs::create_dir_all(&dir).unwrap();
    let (w, h) = (o.width as usize, o.height as usize);
    let mut px = vec![0u8; w * h * 4];
    for y in 0..h / 2 {
        for x in 0..w / 2 {
            px[(y * w + x) * 4..][..4].copy_from_slice(&[color[0], color[1], color[2], 255]);
        }
    }
    let png = filmcraft_export::encode_png(px, o.width, o.height).unwrap();
    for n in 1..=o.frames {
        std::fs::write(dir.join(format!("frame_{n:06}.png")), &png).unwrap();
    }
    motion::encode(&dir.join("frame_000001.png"), o.rate, o.width, o.height, &motion::movie(&o.folder, version)).unwrap();
    std::fs::write(motion::page(&o.folder, version), format!("page {version}")).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    Design { versions: version, ..o.design.clone() }.write(&o.folder).unwrap();
}

fn dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A small sequence of one 8 s clip, saved in `dir`.
fn session(dir: &Path) -> Session {
    let mut s = Session::default();
    s.execute("file.newSequence", json!({"width": 320, "height": 180, "fps": 25})).unwrap();
    let item = s.execute("file.newColorMatte", json!({"color": "#0000ff", "seconds": 8})).unwrap()["item"].clone();
    s.execute("timeline.place", json!({"item": item, "track": "V1", "time": 0, "duration": Tick::from_seconds_f64(8.0).0})).unwrap();
    s.execute("file.saveAs", json!({"path": dir.join("Film.fcproj").to_string_lossy()})).unwrap();
    s
}

fn pixel(s: &Session, t: f64, x: usize, y: usize) -> [u8; 3] {
    let i = s.try_render_program_at(1.0, Tick::from_seconds_f64(t)).unwrap();
    let px = i.over_black_rgba8();
    let at = (y * i.w + x) * 4;
    [px[at], px[at + 1], px[at + 2]]
}

fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 6)
}

#[test]
fn a_graphic_appears_only_when_finished_changes_and_goes_back() {
    let dir = self::dir("motion-graphics");
    let mut s = session(&dir);
    assert_eq!(s.active_sequence().unwrap().settings.frame_rate, FrameRate::FPS_25);
    let blue = pixel(&s, 3.0, 20, 20);
    let steps = s.history.undo.len();
    let o = motion::order(&mut s, "Lower/third", "Amina Yusuf", 2.0, 2.0, &[]).unwrap();
    assert_eq!(s.history.undo.len(), steps, "no placeholder edit on the timeline while designing");
    assert_eq!(o.clip, None);
    assert!(!s.project.items.values().any(|i| i.name.starts_with("Making")), "no placeholder item in the bin");
    assert!(s.active_sequence().unwrap().video_tracks.get(1).is_none_or(|t| t.items.is_empty()), "timeline stays clean while designing");
    assert_eq!(o.folder, dir.join("Film graphics").join("Lower third"));
    assert_eq!((o.frames, o.version(), o.stills.len(), o.from), (50, 1, 6, None));
    assert!(near([o.stills[0].rgba[0], o.stills[0].rgba[1], o.stills[0].rgba[2]], blue), "the designer sees the footage");
    assert!(near(pixel(&s, 3.0, 20, 20), blue), "nothing drawn until finished");
    draw(&o, 1, [255, 0, 0]);
    let clip = motion::finish(&mut s, &o).unwrap();
    assert_eq!(s.history.undo.len(), steps + 1, "one undo step when placed");
    let parts: Vec<_> = s.active_sequence().unwrap().video_tracks[1].items.iter().map(|i| (i.name.clone(), i.start.seconds(), i.end().seconds())).collect();
    assert_eq!(parts, [("Lower/third".into(), 2.0, 4.0)]);
    for t in [2.0, 3.96] {
        assert!(near(pixel(&s, t, 20, 20), [255, 0, 0]), "{t}: {:?}", pixel(&s, t, 20, 20));
        assert!(near(pixel(&s, t, 300, 170), blue), "clear where nothing is drawn");
    }
    assert!(near(pixel(&s, 4.04, 20, 20), blue));
    assert!(!s.project.items.values().any(|i| i.name.starts_with("Making")), "no placeholder in the project");
    s.execute("edit.undo", json!({})).unwrap();
    assert!(near(pixel(&s, 3.5, 20, 20), blue) && motion::wanted(&s, &o), "undone in one step");
    s.execute("edit.redo", json!({})).unwrap();

    // cut into two parts, then change only the first part; then go back to v1
    s.execute("timeline.razor", json!({"track": "V2", "time": Tick::from_seconds_f64(3.0).0})).unwrap();
    let c = motion::order_change(&s, clip, "green", None).unwrap();
    assert_eq!((c.from, c.version(), c.frames, c.design.asked.clone()), (Some(1), 2, 50, vec!["Amina Yusuf".to_string(), "green".into()]));
    assert!(near([c.stills[3].rgba[0], c.stills[3].rgba[1], c.stills[3].rgba[2]], blue), "without the graphic itself");
    draw(&c, 2, [0, 255, 0]);
    motion::finish(&mut s, &c).unwrap();
    assert!(near(pixel(&s, 2.5, 20, 20), [0, 255, 0]), "{:?}", pixel(&s, 2.5, 20, 20));
    assert!(near(pixel(&s, 3.5, 20, 20), [255, 0, 0]), "only the clip that was asked about");
    motion::use_version(&mut s, clip, 1).unwrap();
    assert!(near(pixel(&s, 2.5, 20, 20), [255, 0, 0]));
    assert!(motion::use_version(&mut s, clip, 3).unwrap_err().to_string().contains("there are 2"));
    s.active_sequence().unwrap().check().unwrap();

    // it is all there after opening the project again
    s.set_chat(Some(std::sync::Arc::new(json!(["talk"]))));
    s.execute("file.save", json!({})).unwrap();
    let path = s.path.clone().unwrap();
    let mut s = Session::default();
    s.execute("file.open", json!({"path": path})).unwrap();
    assert_eq!(s.chat().as_deref(), Some(&json!(["talk"])));
    motion::use_version(&mut s, clip, 2).unwrap();
    assert!(near(pixel(&s, 2.5, 20, 20), [0, 255, 0]));
    s.execute("file.newProject", json!({})).unwrap();
    assert_eq!(s.chat(), None, "another project has its own conversation");
}

#[test]
fn a_graphic_goes_over_everything_and_a_longer_one_takes_its_room() {
    let dir = self::dir("motion-graphics-room");
    let mut s = session(&dir);
    let a = motion::order(&mut s, "One", "a", 1.0, 1.0, &[]).unwrap();
    let b = motion::order(&mut s, "Two", "b", 1.5, 1.0, &[]).unwrap();
    let c = motion::order(&mut s, "One", "c", 4.0, 1.0, &[]).unwrap();
    assert!(c.folder.ends_with("One 2"));
    for (from, seconds) in [(9.0, 2.0), (-1.0, 2.0), (1.0, 0.1), (1.0, 90.0), (f64::NAN, 1.0)] {
        assert!(motion::order(&mut s, "x", "x", from, seconds, &[]).is_err(), "{from} {seconds}");
    }
    let matte = s.active_sequence().unwrap().video_tracks[0].items[0].item;
    assert!(motion::order(&mut s, "x", "x", 1.0, 1.0, &[matte]).is_err(), "not a picture file");
    draw(&a, 1, [255, 0, 0]);
    let clip_a = motion::finish(&mut s, &a).unwrap();
    draw(&b, 1, [255, 0, 0]);
    let clip_b = motion::finish(&mut s, &b).unwrap();
    draw(&c, 1, [255, 0, 0]);
    let clip_c = motion::finish(&mut s, &c).unwrap();
    let track = |s: &Session, c: ClipId| s.active_sequence().unwrap().video_tracks.iter().position(|t| t.item(c).is_some()).unwrap();
    assert_eq!((track(&s, clip_a), track(&s, clip_b), track(&s, clip_c)), (1, 2, 1), "lowest free track above the picture");
    // asked to last 2 s, and then 4 s, where another graphic is in the way
    for (n, (seconds, end)) in [(2.0, 3.0), (4.0, 4.0)].into_iter().enumerate() {
        let l = motion::order_change(&s, clip_a, "longer", Some(seconds)).unwrap();
        draw(&l, n + 2, [0, 255, 0]);
        motion::finish(&mut s, &l).unwrap();
        assert_eq!(s.active_sequence().unwrap().find_item(clip_a).unwrap().1.end().seconds(), end);
    }
    motion::use_version(&mut s, clip_a, 1).unwrap();
    s.active_sequence().unwrap().check().unwrap();
    // change whose clip was deleted before it finished
    let deleted = motion::order_change(&s, clip_b, "blue", None).unwrap();
    s.execute("timeline.delete", json!({"clips": [clip_b.0]})).unwrap();
    assert!(!motion::wanted(&s, &deleted) && motion::finish(&mut s, &deleted).is_err());
    // its look goes to the next one
    let d = motion::order(&mut s, "Three", "d", 6.0, 1.0, &[]).unwrap();
    assert_eq!(d.like.as_deref(), Some("page 3"));
}

#[test]
fn a_graphic_is_told_what_is_being_made_for_the_same_moment() {
    let dir = crate::media_test_util::tmp_dir("graphic-beside");
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    s.execute("file.saveAs", json!({"path": dir.join("Film.fcproj").to_string_lossy()})).unwrap();
    let captions = motion::order(&mut s, "Captions", "captions low in the frame", 0.0, 6.0, &[]).unwrap();
    let later = motion::order(&mut s, "End", "the end", 7.0, 1.0, &[]).unwrap();
    let mut title = motion::order(&mut s, "Title", "a title", 2.0, 5.0, &[]).unwrap();
    let same = title.clone();
    title.mind([&captions, &later, &same].into_iter());
    let [(a, b, what)] = &title.beside[..] else { panic!("{:?}", title.beside) };
    assert!(a.abs() < 0.05 && (b - 4.0).abs() < 0.05 && what == "captions low in the frame", "{a} {b} {what}");
    std::fs::remove_dir_all(dir).unwrap();
}
