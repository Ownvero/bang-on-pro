//! Ask an AI app to edit without opening the editor, for trying real requests:
//! `ask <claude|chatgpt|antigravity|opencode> <media or project file> <save as.fcproj> <request>...`
//! With `BANG_LIKE=<video>` that video is the reference.
//! `BANG_MODEL=<id>` chooses the model, `BANG_SOUNDS=<folder>` is the user's sound folder.
//! A request that starts with `CHECK ` only does the final check, for what follows.
//! `BANG_MODE=<edit|preview|talk>` is what the assistant may do, `BANG_MEMORY=<folder>` keeps what it
//! remembers of the creator. `APPLY` applies the open proposal, `SOUNDS` adds the suggested sounds,
//! `YES` agrees to everything it wants to remember, `UNDO` takes the last request back, `GO` has it
//! make what it only talked about, and `MODELS` lists the models.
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
    let [provider, media, save, requests @ ..] = &args[..] else { panic!("ask <claude|chatgpt|antigravity|opencode> <file> <save as> <request>...") };
    let provider = Provider::from_id(provider).expect("claude, chatgpt, antigravity or opencode");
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
    s.prefs.assistant_mode = std::env::var("BANG_MODE").unwrap_or_default();
    if let Ok(dir) = std::env::var("BANG_MEMORY") {
        s.prefs_path = Some(std::path::Path::new(&dir).join("preferences.json"));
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
        chat.poll(&mut s);
        let all = 0..chat.entries.len();
        match (request.as_str(), request.strip_prefix("CHECK ")) {
            (_, Some(asked)) => chat.check_edit(&mut s, &ai, asked),
            ("APPLY", _) => all.for_each(|n| chat.apply(&mut s, n)),
            ("SOUNDS", _) => all.for_each(|n| chat.decide_sounds(&mut s, n, true)),
            ("YES", _) => all.for_each(|n| drop(chat.remember(&mut s, n, true))),
            ("UNDO", _) => all.rev().for_each(|n| chat.undo(&mut s, n)),
            ("GO", _) => chat.go_ahead(&mut s, &ai),
            ("MODELS", _) => provider.models().iter().for_each(|m| println!("{} local={} {}", m.id, m.local, m.about)),
            _ => chat.send(&mut s, &ai, request),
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
        for (i, e) in chat.entries.iter().enumerate().skip(shown.saturating_sub(1)) {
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
                Entry::Talked => println!("TALKED, nothing changed"),
                Entry::Proposal(p) => println!("PROPOSAL {:?} {:?} {}", p.decided, chat.standing(&s, i), p.changes.join(" | ")),
                Entry::Remember(r) => println!("REMEMBER? {:?} {:?} {}", r.decided, r.scope, r.text),
                Entry::Sounds(o) => {
                    println!("SOUNDS {:?} {:?} {:?}", o.decided, o.problem, o.picks.iter().map(|p| (&p.wish.name, p.wish.at, p.on)).collect::<Vec<_>>())
                }
                Entry::Changed(_) => println!("CHANGED undoable={}", chat.can_undo(&s, i)),
                Entry::Cuts(c) => c.iter().for_each(|(r, _)| println!("CUT {:.2}s [{}] {}", r.seconds, r.why, r.text)),
            }
        }
        println!(
            "undo steps {:+} , {:.1} s, sequence {:.2} s",
            s.history.undo.len() as i64 - steps as i64,
            t0.elapsed().as_secs_f64(),
            s.active_sequence().map_or(0.0, |q| q.duration().seconds())
        );
    }
    chat.poll(&mut s);
    s.active_sequence().unwrap().check().unwrap();
    s.execute("file.saveAs", json!({"path": save})).unwrap();
}
