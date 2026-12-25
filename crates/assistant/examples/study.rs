//! Print what is measured of a finished video, or of a project's open timeline:
//! `study <video or .fcproj> [folder for the overview pictures]`, or look a project's edit over as the
//! final check does: `study --review <.fcproj> <folder>`.

use filmcraft_engine::{Session, reference};
use serde_json::json;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    filmcraft_platform::register();
    let mut s = Session::default();
    let t = std::time::Instant::now();
    if args[0] == "--review" {
        s.execute("file.open", json!({"path": args[1]})).unwrap();
        let r = filmcraft_engine::review::start(&s, true, || {}).unwrap().recv().unwrap().unwrap();
        println!("{}{:.1} s", r.report(), t.elapsed().as_secs_f64());
        for (n, (png, _)) in r.sheets.iter().enumerate() {
            std::fs::write(format!("{}/sheet{n}.png", args[2]), png).unwrap();
        }
        return;
    }
    let study = if args[0].ends_with("proj") {
        s.execute("file.open", json!({"path": args[0]})).unwrap();
        std::sync::Arc::new(reference::of_timeline(&s).unwrap().recv().unwrap().unwrap())
    } else {
        let r = reference::Reference::open(&s, &args[0], || {});
        loop {
            if let Some(d) = r.study() {
                break d.unwrap();
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    };
    println!("{}{:.1} s to study: {}", study.report(), t.elapsed().as_secs_f64(), format_args!("{:?}", study.pace()));
    if let Some(folder) = args.get(1) {
        for (n, (png, times)) in study.sheets.iter().enumerate() {
            println!("sheet {n}: {times}");
            std::fs::write(format!("{folder}/sheet{n}.png"), png).unwrap();
        }
    }
}
