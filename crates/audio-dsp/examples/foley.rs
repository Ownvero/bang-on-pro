//! Writes every sound effect as raw 32-bit float stereo at 48 kHz into a folder, to listen to them.
fn main() {
    let dir = std::env::args().nth(1).expect("a folder");
    for s in filmcraft_audio_dsp::foley::SOUNDS {
        let x = s.make();
        let raw: Vec<u8> = x.left.iter().zip(&x.right).flat_map(|(l, r)| [l.to_le_bytes(), r.to_le_bytes()].concat()).collect();
        std::fs::write(format!("{dir}/{}.f32", s.name), raw).expect("write");
        println!("{:14} {:.2} s, lands at {:.2} s", s.name, x.left.len() as f64 / 48_000.0, s.lands(&x));
    }
}
