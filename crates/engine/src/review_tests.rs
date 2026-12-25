use serde_json::json;

use crate::motion_graphics::{self as motion, Order};
use crate::{Session, review};

/// A graphic that fills the part `x0..x1` of the frame's width, on the timeline.
fn graphic(s: &mut Session, name: &str, from: f64, seconds: f64, (x0, x1): (f64, f64)) {
    let o: Order = motion::order(s, name, name, from, seconds, &[]).unwrap();
    let (w, h) = (o.width as usize, o.height as usize);
    let mut px = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in (w as f64 * x0) as usize..(w as f64 * x1) as usize {
            px[(y * w + x) * 4..][..4].copy_from_slice(&[255, 255, 255, 255]);
        }
    }
    let dir = o.folder.join("frames");
    std::fs::create_dir_all(&dir).unwrap();
    let png = filmcraft_export::encode_png(px, o.width, o.height).unwrap();
    for n in 1..=o.frames {
        std::fs::write(dir.join(format!("f_{n:04}.png")), &png).unwrap();
    }
    motion::encode(&dir.join("f_0001.png"), o.rate, o.width, o.height, &motion::movie(&o.folder, 1)).unwrap();
    motion::Design { versions: 1, ..o.design.clone() }.write(&o.folder).unwrap();
    motion::finish(s, &o).unwrap();
}

#[test]
fn what_covers_what_is_measured_and_every_graphic_is_shown() {
    let dir = crate::media_test_util::tmp_dir("review");
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    s.execute("file.saveAs", json!({"path": dir.join("Film.fcproj").to_string_lossy()})).unwrap();
    let look = |s: &Session, sheets| review::start(s, sheets, || {}).unwrap().recv().unwrap().unwrap();
    graphic(&mut s, "Captions", 1.0, 3.0, (0.0, 0.5));
    graphic(&mut s, "Beside", 1.0, 1.0, (0.6, 0.9));
    let fine = look(&s, false);
    assert!(!fine.faulty() && fine.sheets.is_empty(), "{:?}", fine.overlaps);
    graphic(&mut s, "Label", 3.0, 2.0, (0.4, 0.7));
    graphic(&mut s, "Card", 1.0, 1.0, (0.0, 1.0));
    let before = s.undo_mark();
    let r = look(&s, true);
    let [o] = &r.overlaps[..] else { panic!("{:?}", r.overlaps) };
    assert!(o.over.contains("Label") && o.under.contains("Captions") && (o.covered - 0.2).abs() < 0.03, "{o:?}");
    assert!((o.from - 3.0).abs() < 0.1 && (o.to - 4.0).abs() < 0.1, "{o:?}");
    assert!(!r.sheets.is_empty() && r.report().contains("covers up to"), "{}", r.report());
    assert!(s.undo_mark() == before, "nothing was changed");
    assert!(r.distorts.is_none());
    let sound = s.active_sequence().unwrap().audio_tracks.iter().find_map(|t| t.items.first()).unwrap().id;
    s.execute("clip.audioGain", json!({"clips": [sound.0], "mode": "set", "db": 60.0})).unwrap();
    assert!(look(&s, false).distorts.is_some_and(|d| d.0 > 1.0));
    std::fs::remove_dir_all(dir).unwrap();
}
