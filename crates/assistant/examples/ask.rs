//! Ask an AI app to edit without opening the editor, for trying real requests:
//! `ask <claude|chatgpt|antigravity> <media or project file> <save as.fcproj> <request>...`
//! With `BANG_LIKE=<video>` that video is the reference.
//! `BANG_MODEL=<id>` chooses the model, `BANG_SOUNDS=<folder>` is the user's sound folder.
//! A request that starts with `CHECK ` only does the final check, for what follows.
//! `PICK` takes the first of the pictures offered for each place.
//! Each request is one turn of the same conversation. Uses the signed-in plan of that AI app.

use filmcraft_assistant::{Ai, Chat, Entry, Provider, TOOLS_ARG, serve_tools};
use filmcraft_engine::Session;
use serde_json::json;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == TOOLS_ARG) {
        std::process::exit(serve_tools());
    }
    let [provider, media, save, requests @ ..] = &args[..] else { panic!("ask <claude|chatgpt|antigravity> <file> <save as> <request>...") };
    let provider = Provider::from_id(provider).expect("claude, chatgpt or antigravity");
    let ai = Ai { provider, model: std::env::var("BANG_MODEL").ok() };
    filmcraft_platform::register();
    let mut s = Session::default();
    if media.ends_with("proj") {
        s.execute("file.open", json!({"path": media})).unwrap();
    } else {
        s.execute("file.import", json!({"paths": [media]})).unwrap();
        let item = s.project.items.values().find(|i| matches!(i.kind, filmcraft_project::ItemKind::Media(_))).unwrap().id;
        s.execute("file.newSequenceFromClip", json!({"items": [item.0]})).unwrap();
    }
    s.prefs.sounds_folder = std::env::var("BANG_SOUNDS").unwrap_or_default();
    let mut chat = Chat::default();
    if let Ok(path) = std::env::var("BANG_LIKE") {
        chat.poll(&mut s);
        chat.set_reference(&mut s, Some(path));
    }
    for request in requests {
        let (t0, steps) = (std::time::Instant::now(), s.history.undo.len());
        let mut doing = "";
        println!("\n=== {request}");
        let shown = chat.entries.len() + 1;
        if request == "PICK" {
            chat.poll(&mut s);
            for n in 0..chat.entries.len() {
                chat.choose(&s, n, Some(0));
                while chat.loading() {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    chat.poll(&mut s);
                }
                if let Entry::Pictures(o) = &chat.entries[n] {
                    println!("{:.1} s: {:?}", o.from, o.choice);
                }
            }
            continue;
        }
        match request.strip_prefix("CHECK ") {
            Some(asked) => chat.check_edit(&mut s, &ai, asked),
            None => chat.send(&mut s, &ai, request),
        }
        while chat.working() || chat.designing() > 0 || chat.checking() {
            s.poll_persistence();
            chat.poll(&mut s);
            if let Some(d) = chat.doing().or_else(|| (0..chat.entries.len()).find_map(|n| chat.design_doing(n))).filter(|d| *d != doing) {
                doing = d;
                println!("{:6.1} {d}", t0.elapsed().as_secs_f64());
            }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        println!("{:6.1} over", t0.elapsed().as_secs_f64());
        for (i, e) in chat.entries.iter().enumerate().skip(shown) {
            match e {
                Entry::You(t) => println!("YOU {t}"),
                Entry::Assistant(t) => println!("AI  {t}"),
                Entry::Problem(t) => println!("!!  {t}"),
                Entry::Graphic(g) => println!("GRAPHIC {:?} clip {:?} {:?}", g.name, g.clip.map(|c| c.0), g.state),
                Entry::Pictures(o) => {
                    println!("PICTURES {:.2} s for {:.2} s: {}", o.from, o.seconds, o.why);
                    o.pictures.iter().for_each(|p| println!("    {}x{} at {:?} {}", p.width, p.height, p.subject, p.credit()));
                }
                Entry::Reference(p) => println!("LIKE {p}"),
                Entry::Mixed => println!("MIXED"),
                Entry::Changed(_) => println!("CHANGED undoable={}", chat.can_undo(&s, i)),
                Entry::Cuts(c) => c.iter().for_each(|(r, _)| println!("CUT {:.2}s [{}] {}", r.seconds, r.why, r.text)),
            }
        }
        println!(
            "undo steps +{} , {:.1} s, sequence {:.2} s",
            s.history.undo.len() - steps,
            t0.elapsed().as_secs_f64(),
            s.active_sequence().map_or(0.0, |q| q.duration().seconds())
        );
    }
    s.active_sequence().unwrap().check().unwrap();
    s.execute("file.saveAs", json!({"path": save})).unwrap();
}
