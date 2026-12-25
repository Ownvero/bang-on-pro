//! Save frames of a project's open timeline as PNGs, to look at what an assistant made:
//! `frames <project.fcproj> <folder> <scale> <seconds>...`
//! or the whole of it as a video: `frames <project.fcproj> <video.mp4>`.

use filmcraft_engine::Session;
use filmcraft_time::Tick;
use serde_json::json;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [project, video] = &args[..] {
        filmcraft_platform::register();
        let mut s = Session::default();
        s.execute("file.open", json!({"path": project})).unwrap();
        s.execute("file.exportMedia", json!({"path": video, "format": "h264", "range": "entire", "burnCaptions": true, "wait": true})).unwrap();
        return;
    }
    let [project, folder, scale, times @ ..] = &args[..] else { panic!("frames <project> <folder> <scale> <seconds>...") };
    filmcraft_platform::register();
    let mut s = Session::default();
    s.execute("file.open", json!({"path": project})).unwrap();
    for (n, t) in times.iter().enumerate() {
        let i = s.try_render_program_at(scale.parse().unwrap(), Tick::from_seconds_f64(t.parse().unwrap())).unwrap();
        let file = std::fs::File::create(format!("{folder}/{n:03}.png")).unwrap();
        let mut e = png::Encoder::new(file, i.w as u32, i.h as u32);
        e.set_color(png::ColorType::Rgba);
        e.write_header().unwrap().write_image_data(&i.over_black_rgba8()).unwrap();
    }
}
