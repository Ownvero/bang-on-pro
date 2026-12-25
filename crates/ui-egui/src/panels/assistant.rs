//! AI Assistant panel: ask for an edit in plain words and the user's own AI app (Claude Code,
//! Codex, or Antigravity CLI, on their own plan) makes it on the open timeline. What was taken out is listed with Put
//! back, and a whole request is one Undo. The work is in `filmcraft-assistant`; this only draws it.
//!
//! Automation ids: `assistant.use.<id>`, `assistant.signIn.<id>`, `assistant.install.<id>`,
//! `assistant.check`, `assistant.change`, `assistant.clear`, `assistant.input`, `assistant.send`,
//! `assistant.stop`, `assistant.status`, `assistant.say.<n>`, `assistant.undo.<n>`,
//! `assistant.putBack.<n>.<part>`, `assistant.more.<n>`, `assistant.graphic.<n>`,
//! `assistant.show.<n>`, `assistant.version.<n>.<version>`, `assistant.retry.<n>`,
//! `assistant.stopGraphic.<n>`, `assistant.reference`, `assistant.noReference`, `assistant.model`,
//! `assistant.model.auto`, `assistant.model.<id>`.

use std::collections::HashSet;

use egui::{Rect, RichText, vec2};
use filmcraft_assistant::{Ai, Chat, Choice, Entry, Graphic, Making, Offer, Provider, Status};
use filmcraft_engine::motion_graphics as motion;
use filmcraft_project::ClipId;
use serde_json::json;

use crate::FilmcraftApp;
use crate::automation::Registry;
use crate::native_dialogs::FileDialog;
use crate::theme::Tokens;

const PAD: f32 = 12.0;
/// Removed parts listed before "Show all".
const FEW: usize = 8;

#[derive(Default)]
pub struct Assistant {
    pub chat: Chat,
    pub input: String,
    /// The connect view is open to change AI apps.
    choosing: bool,
    /// Signing in: ask the app again at this time, until that one.
    signing_in: Option<(f64, f64)>,
    /// Lists of removed parts shown in full.
    open: HashSet<usize>,
}

/// Runs every frame, also while the panel is hidden, so that work goes on.
pub fn tick(app: &mut FilmcraftApp, ctx: &egui::Context, now: f64) {
    app.assistant.chat.poll(&mut app.session);
    let studying = app.session.reference.as_ref().is_some_and(|r| r.study().is_none());
    if studying || app.assistant.chat.working() || app.assistant.chat.designing() > 0 || app.assistant.chat.graphics_installing() {
        // listening to a clip ends without a wake-up
        ctx.request_repaint_after(std::time::Duration::from_millis(150));
    }
    if let Some((next, until)) = app.assistant.signing_in {
        if now > until {
            app.assistant.signing_in = None;
        } else {
            if now >= next {
                app.assistant.chat.check();
                app.assistant.signing_in = Some((now + 4.0, until));
            }
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        }
    }
}

enum Action {
    Use(Provider),
    Model(Provider, Option<String>),
    SignIn(Provider),
    Open(&'static str),
    Check,
    Change,
    Clear,
    Send,
    Stop,
    Undo(usize),
    PutBack(usize, usize),
    Show(ClipId),
    Version(ClipId, usize),
    Retry(usize),
    StopGraphic(usize),
    Reference,
    NoReference,
    Sounds,
    NoSounds,
    Choose(usize, Option<usize>),
    InstallGraphics,
}

pub fn show(app: &mut FilmcraftApp, ui: &mut egui::Ui, rect: Rect) {
    let t = app.tokens;
    ui.painter().rect_filled(rect, 0.0, t.panel_bg);
    let a = &mut app.assistant;
    let ctx = ui.ctx().clone();
    a.chat.check_once(move || ctx.request_repaint());
    let chosen = Provider::from_id(&app.session.prefs.assistant);
    // "still asking" counts as fine: a request then says itself what is wrong
    let ready = chosen.filter(|p| !a.choosing && a.chat.status(*p).is_none_or(|s| s == Status::Ready));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(PAD, 8.0))).id_salt("assistant"));
    let mut actions = Vec::new();
    match ready {
        Some(p) => chat(a, &app.session, &mut child, &t, &mut app.auto, p, &mut actions),
        None if a.chat.working() => chat(a, &app.session, &mut child, &t, &mut app.auto, chosen.unwrap_or(Provider::Claude), &mut actions),
        None => connect(a, &mut child, &t, &mut app.auto, &mut actions),
    }
    for action in actions {
        match action {
            Action::Use(p) => {
                app.assistant.choosing = false;
                let mut prefs = app.session.prefs.clone();
                prefs.assistant = p.id().into();
                if let Err(e) = app.session.set_prefs(prefs) {
                    app.ui.status = e.to_string();
                }
            }
            Action::Model(p, model) => {
                let mut prefs = app.session.prefs.clone();
                match model {
                    Some(m) => prefs.assistant_models.insert(p.id().into(), m),
                    None => prefs.assistant_models.remove(p.id()),
                };
                if let Err(e) = app.session.set_prefs(prefs) {
                    app.ui.status = e.to_string();
                }
            }
            Action::SignIn(p) => match p.sign_in() {
                Ok(()) => {
                    let now = app.now();
                    app.assistant.signing_in = Some((now + 4.0, now + 300.0));
                }
                Err(e) => app.ui.status = e.to_string(),
            },
            Action::Open(url) => {
                let ctx = ui.ctx().clone();
                crate::links::open(app, &ctx, url);
            }
            Action::Check => app.assistant.chat.check(),
            Action::Change => {
                app.assistant.choosing = true;
                app.assistant.chat.check();
            }
            Action::Clear => {
                app.assistant.chat.clear();
                app.assistant.open.clear();
            }
            Action::Send => {
                if let Some(p) = chosen {
                    let text = std::mem::take(&mut app.assistant.input);
                    let ai = ai(&app.assistant.chat, &app.session, p);
                    app.assistant.chat.send(&mut app.session, &ai, &text);
                }
            }
            Action::Stop => app.assistant.chat.stop(),
            Action::Undo(n) => app.assistant.chat.undo(&mut app.session, n),
            Action::Show(clip) => {
                if let Some((sequence, middle)) = motion::place_of(&app.session.project, clip) {
                    for (command, args) in [
                        ("sequence.open", json!({"item": sequence.0})),
                        ("playhead.set", json!({"time": middle.0})),
                        ("timeline.select", json!({"clips": [clip.0]})),
                    ] {
                        if let Err(e) = app.session.execute(command, args) {
                            app.ui.status = e.to_string();
                            break;
                        }
                    }
                }
            }
            Action::Version(clip, version) => {
                if let Err(e) = motion::use_version(&mut app.session, clip, version) {
                    app.ui.status = e.to_string();
                }
            }
            Action::Retry(n) => {
                if let Some(p) = chosen {
                    let ai = ai(&app.assistant.chat, &app.session, p);
                    app.assistant.chat.retry_design(&app.session, &ai, n);
                }
            }
            Action::Reference => {
                app.pick_ui(FileDialog::open_file(tl!("Video"), filmcraft_media::VIDEO_EXTENSIONS), |app, paths| {
                    if let Some(path) = paths.into_iter().next() {
                        app.assistant.chat.set_reference(&mut app.session, Some(path));
                        if app.assistant.input.trim().is_empty() {
                            app.assistant.input = tl!("Edit it like this video").into();
                        }
                    }
                });
            }
            Action::Sounds => {
                app.pick_ui(FileDialog::Folder { at: None }, |app, paths| {
                    if let Some(path) = paths.into_iter().next() {
                        sounds_folder(app, path);
                    }
                });
            }
            Action::Choose(n, picture) => app.assistant.chat.choose(&app.session, n, picture),
            Action::NoSounds => sounds_folder(app, String::new()),
            Action::NoReference => app.assistant.chat.set_reference(&mut app.session, None),
            Action::StopGraphic(n) => app.assistant.chat.stop_design(n),
            Action::PutBack(n, part) => app.assistant.chat.put_back(&mut app.session, n, part),
            Action::InstallGraphics => app.assistant.chat.install_graphics(),
        }
    }
}

fn sounds_folder(app: &mut FilmcraftApp, path: String) {
    let mut prefs = app.session.prefs.clone();
    prefs.sounds_folder = path;
    if let Err(e) = app.session.set_prefs(prefs) {
        app.ui.status = e.to_string();
    }
}

/// The user's own sound effects and music.
fn sounds(s: &filmcraft_engine::Session, ui: &mut egui::Ui, t: &Tokens, auto: &mut Registry, actions: &mut Vec<Action>) {
    let folder = &s.prefs.sounds_folder;
    let hint = tl!("Sound effects and some music are built in. To use your own as well, choose the folder you keep them in.");
    if folder.is_empty() {
        let b = ui.small_button(tl!("Sounds…")).on_hover_text(hint);
        auto.add("assistant.sounds", visible(ui, b.rect), "Sounds…");
        if b.clicked() {
            actions.push(Action::Sounds);
        }
        return;
    }
    let name = std::path::Path::new(folder).file_name().map_or(folder.as_str().into(), |n| n.to_string_lossy());
    let b = ui.menu_button(RichText::new(tl!("Sounds")).size(11.5), |ui| {
        text(ui, tlf!("Using “{name}”", name = name), 11.0, t.text_dim);
        for (id, label, action) in [("change", tl!("Choose another folder…"), Action::Sounds), ("none", tl!("Stop using it"), Action::NoSounds)] {
            let b = ui.button(label);
            auto.add(&format!("assistant.sounds.{id}"), visible(ui, b.rect), label);
            if b.clicked() {
                actions.push(action);
                ui.close();
            }
        }
    });
    auto.add("assistant.sounds", visible(ui, b.response.rect), "Sounds");
    b.response.on_hover_text(hint);
}

/// `p` with the model chosen for it.
fn ai(chat: &Chat, s: &filmcraft_engine::Session, p: Provider) -> Ai {
    chat.ai(p, s.prefs.assistant_models.get(p.id()).map(String::as_str))
}

/// Which model does the work, also of the graphics.
fn model(a: &Assistant, s: &filmcraft_engine::Session, ui: &mut egui::Ui, t: &Tokens, auto: &mut Registry, p: Provider, actions: &mut Vec<Action>) {
    let models = a.chat.models(p);
    let now = ai(&a.chat, s, p).model;
    let name = now.as_ref().map(|id| models.iter().find(|m| m.id == *id).map_or(id.as_str(), |m| &m.name));
    let b = crate::legacy_dropdown::Dropdown::from_id_salt("assistant-model")
        .selected_text(RichText::new(name.unwrap_or(tl!("Automatic"))).size(11.5))
        .width(110.0)
        .height(420.0)
        .show_ui(ui, |ui| {
            ui.set_min_width(230.0);
            let mut entry = |id: Option<&str>, name: &str, about: &str| {
                let b = ui.selectable_label(now.as_deref() == id, RichText::new(name).size(12.5).color(t.text));
                auto.add(&format!("assistant.model.{}", id.unwrap_or("auto")), visible(ui, b.rect), name);
                text(ui, about, 11.0, t.text_dim);
                ui.add_space(4.0);
                if b.clicked() {
                    actions.push(Action::Model(p, id.map(str::to_string)));
                }
            };
            entry(None, tl!("Automatic"), &tlf!("{app} picks the model.", app = p.app()));
            for m in models {
                entry(Some(&m.id), &m.name, &m.about);
            }
        })
        .response
        .on_hover_text(tl!("The AI model that edits and makes graphics. Lighter models are faster and use less of your plan."));
    auto.add("assistant.model", visible(ui, b.rect), name.unwrap_or("Automatic"));
}

fn visible(ui: &egui::Ui, r: Rect) -> Rect {
    r.intersect(ui.clip_rect())
}

fn text(ui: &mut egui::Ui, s: impl Into<String>, size: f32, color: egui::Color32) -> egui::Response {
    ui.add(egui::Label::new(RichText::new(s).size(size).color(color)).wrap())
}

fn card<R>(ui: &mut egui::Ui, t: &Tokens, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let w = ui.available_width();
    egui::Frame::new()
        .fill(t.field_bg)
        .stroke(egui::Stroke::new(1.0, t.field_border))
        .corner_radius(6.0)
        .inner_margin(10.0)
        .show(ui, |ui| {
            ui.set_width((w - 22.0).max(40.0));
            add(ui)
        })
        .inner
}

fn connect(a: &mut Assistant, ui: &mut egui::Ui, t: &Tokens, auto: &mut Registry, actions: &mut Vec<Action>) {
    egui::ScrollArea::vertical().id_salt("assistant-connect").auto_shrink([false, false]).show(ui, |ui| {
        text(ui, tl!("Connect your AI"), 15.0, t.text);
        ui.add_space(2.0);
        text(ui, tl!("Ask for an edit in plain words and watch it happen. It runs on your own AI plan; there is nothing else to pay."), 12.0, t.text_dim);
        for p in Provider::ALL {
            ui.add_space(10.0);
            let status = a.chat.status(p);
            card(ui, t, |ui| {
                text(ui, p.label(), 13.5, t.text);
                let line = match status {
                    None => tl!("Checking…").to_string(),
                    Some(Status::Ready) => tlf!("Signed in through {app}.", app = p.app()),
                    Some(Status::SignedOut) => tlf!("{app} is installed. Sign in once with your {plan} account.", app = p.app(), plan = p.label()),
                    Some(Status::Old) => tlf!("This version of {app} is too old. Please update it.", app = p.app()),
                    Some(Status::Missing) => tlf!("Needs the free {app} app from {company}.", app = p.app(), company = p.company()),
                };
                text(ui, line, 12.0, t.text_dim);
                ui.add_space(4.0);
                match status {
                    Some(Status::Ready) => {
                        let b = ui.button(tlf!("Use {name}", name = p.label()));
                        auto.add(&format!("assistant.use.{}", p.id()), visible(ui, b.rect), p.label());
                        if b.clicked() {
                            actions.push(Action::Use(p));
                        }
                    }
                    Some(Status::SignedOut) => {
                        let b = ui.button(tl!("Sign in…"));
                        auto.add(&format!("assistant.signIn.{}", p.id()), visible(ui, b.rect), "Sign in");
                        if b.clicked() {
                            actions.push(Action::SignIn(p));
                        }
                        ui.add_space(2.0);
                        text(ui, tlf!("Your browser opens. If it doesn't, type this in a terminal: {command}", command = p.sign_in_command()), 11.0, t.text_faint);
                    }
                    Some(Status::Missing | Status::Old) => {
                        let b = ui.button(tlf!("How to get {app}", app = p.app()));
                        auto.add(&format!("assistant.install.{}", p.id()), visible(ui, b.rect), p.app());
                        if b.clicked() {
                            actions.push(Action::Open(p.install_url()));
                        }
                    }
                    None => {}
                }
            });
        }
        ui.add_space(10.0);
        let b = ui.small_button(tl!("Check again"));
        auto.add("assistant.check", visible(ui, b.rect), "Check again");
        if b.clicked() {
            actions.push(Action::Check);
        }
        ui.add_space(10.0);
        text(
            ui,
            tl!(
                "What it can do: edit the open project, nothing else. It can't open, save, export or delete files, and every request can be undone."
            ),
            11.5,
            t.text_dim,
        );
        ui.add_space(4.0);
        text(
            ui,
            tl!(
                "What is sent: your request, clip names, the words spoken, and still pictures of frames it looks at, also of a video you want yours to be like, go to Anthropic (Claude), OpenAI (ChatGPT) or Google (Antigravity) under your own account. If you ask for pictures, the words searched for go to Openverse. Your video files stay on this computer."
            ),
            11.5,
            t.text_dim,
        );
    });
}

/// A motion graphic: what is happening with it, and its versions once it is there.
#[allow(clippy::too_many_arguments)]
fn graphic(a: &Assistant, s: &filmcraft_engine::Session, ui: &mut egui::Ui, t: &Tokens, auto: &mut Registry, n: usize, g: &Graphic, actions: &mut Vec<Action>) {
    let there = g.clip.is_some_and(|c| motion::place_of(&s.project, c).is_some());
    let r = card(ui, t, |ui| {
        let title = text(ui, &g.name, 13.0, t.text);
        match &g.state {
            Making::Now => {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(13.0));
                    let doing = a.chat.design_doing(n).unwrap_or("Designing");
                    ui.label(RichText::new(format!("{}…", crate::i18n::t(doing))).size(11.5).color(t.text_dim));
                });
                text(ui, tl!("It takes a few minutes and will appear on the timeline once finished. You can go on editing."), 11.5, t.text_dim);
            }
            Making::Ready(_, said) => {
                if !said.is_empty() {
                    text(ui, said, 12.0, t.text_dim);
                }
                if !there {
                    text(ui, tl!("No longer on the timeline."), 11.5, t.text_dim);
                }
            }
            Making::Failed(why) => {
                text(ui, why, 12.0, t.danger);
            }
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            let mut button = |ui: &mut egui::Ui, id: String, label: String, on: bool| {
                let b = ui.add(egui::Button::new(RichText::new(&label).size(11.5)).small().selected(on));
                auto.add(&id, visible(ui, b.rect), &label);
                b.clicked()
            };
            if let Some(clip) = g.clip
                && there
                && button(ui, format!("assistant.show.{n}"), tl!("Show").to_string(), false)
            {
                actions.push(Action::Show(clip));
            }
            match &g.state {
                Making::Now => {
                    if button(ui, format!("assistant.stopGraphic.{n}"), tl!("Stop").to_string(), false) {
                        actions.push(Action::StopGraphic(n));
                    }
                }
                Making::Failed(_) => {
                    let can_retry = there || (g.clip.is_none() && g.sequence.is_none_or(|q| s.project.sequence(q).is_some()));
                    if can_retry && button(ui, format!("assistant.retry.{n}"), tl!("Try again").to_string(), false) {
                        actions.push(Action::Retry(n));
                    }
                }
                Making::Ready(..) => {
                    if let Some(clip) = g.clip {
                        let now = motion::version_of(&s.project, clip);
                        if let (Some(now), Some(versions @ 2..)) = (now, a.chat.versions(n)) {
                            for v in 1..=versions {
                                if button(ui, format!("assistant.version.{n}.{v}"), tlf!("Version {number}", number = v), v == now) && v != now {
                                    actions.push(Action::Version(clip, v));
                                }
                            }
                        }
                    }
                }
            }
        });
        title
    });
    auto.add(&format!("assistant.graphic.{n}"), visible(ui, r.rect), &g.name);
}

/// Pictures from the internet, to choose one of.
fn pictures(ui: &mut egui::Ui, t: &Tokens, auto: &mut Registry, n: usize, o: &Offer, busy: bool, actions: &mut Vec<Action>) {
    card(ui, t, |ui| {
        let at = format!("{}:{:02}", o.from as i64 / 60, o.from as i64 % 60);
        text(ui, tlf!("Pictures for {time}", time = at), 13.0, t.text);
        if !o.why.is_empty() {
            text(ui, &o.why, 12.0, t.text_dim);
        }
        ui.add_space(4.0);
        let open = matches!(o.choice, Choice::Open | Choice::None | Choice::Failed(_));
        for (k, p) in o.pictures.iter().enumerate() {
            let chosen = matches!(o.choice, Choice::Loading(x) | Choice::Added(x) if x == k);
            if !open && !chosen {
                continue;
            }
            ui.horizontal(|ui| {
                if let Some(v) = o.previews.get(k).filter(|v| v.width > 0 && v.rgba.len() == v.width * v.height * 4) {
                    // kept as long as it is drawn, made again after that
                    let id = egui::Id::unique(("assistant-picture", n, k, &p.page));
                    let image = ui.data(|d| d.get_temp::<egui::TextureHandle>(id)).unwrap_or_else(|| {
                        let px = egui::ColorImage::from_rgba_unmultiplied([v.width, v.height], &v.rgba);
                        let h = ui.ctx().load_texture("assistant-picture", px, egui::TextureOptions::LINEAR);
                        ui.data_mut(|d| d.insert_temp(id, h.clone()));
                        h
                    });
                    ui.add(egui::Image::new(&image).max_size(egui::vec2(116.0, 92.0)).corner_radius(4.0).alt_text(&p.title));
                }
                ui.vertical(|ui| {
                    text(ui, &p.title, 11.5, t.text);
                    let by = if p.by.is_empty() { p.licence.clone() } else { format!("{} · {}", p.by, p.licence) };
                    text(ui, by, 10.5, t.text_dim);
                    if open {
                        let b = ui.add_enabled(!busy, egui::Button::new(RichText::new(tl!("Use this")).size(11.5)).small());
                        auto.add(&format!("assistant.picture.{n}.{k}"), visible(ui, b.rect), "Use this");
                        if b.clicked() {
                            actions.push(Action::Choose(n, Some(k)));
                        }
                    }
                });
            });
            ui.add_space(5.0);
        }
        match &o.choice {
            Choice::Open => {
                let b = ui.add(egui::Button::new(RichText::new(tl!("None of these")).size(11.5)).small());
                auto.add(&format!("assistant.picture.{n}.none"), visible(ui, b.rect), "None of these");
                if b.clicked() {
                    actions.push(Action::Choose(n, None));
                }
                text(
                    ui,
                    tl!("Nothing is added until you choose. Check that the picture shows what you mean, and that people in it would not mind."),
                    10.5,
                    t.text_faint,
                );
            }
            Choice::Loading(_) => {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(13.0));
                    text(ui, tl!("Getting the picture…"), 11.5, t.text_dim);
                });
            }
            Choice::Added(k) => {
                text(ui, tl!("Added to your timeline."), 11.5, t.text_dim);
                if let Some(p) = o.pictures.get(*k).filter(|p| p.needs_credit()) {
                    text(ui, tl!("Its licence asks you to name the author where you post the video:"), 11.0, t.text_dim);
                    let b = ui.small_button(tl!("Copy credit"));
                    auto.add(&format!("assistant.credit.{n}"), visible(ui, b.rect), "Copy credit");
                    if b.clicked() {
                        ui.ctx().copy_text(p.credit());
                    }
                }
            }
            Choice::None => {
                text(ui, tl!("You chose none of these."), 11.5, t.text_dim);
            }
            Choice::Failed(why) => {
                text(ui, why, 11.5, t.danger);
            }
        }
    });
}

/// The video to edit like, and what was measured of it.
fn reference(s: &filmcraft_engine::Session, ui: &mut egui::Ui, t: &Tokens, auto: &mut Registry, path: &str, working: bool, actions: &mut Vec<Action>) {
    card(ui, t, |ui| {
        let name = std::path::Path::new(path).file_name().map_or(path.into(), |n| n.to_string_lossy());
        text(ui, tlf!("Edit like: {name}", name = name), 13.0, t.text);
        match s.reference.as_ref().map(|r| (r.doing(), r.study())) {
            Some((doing, None)) => {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(13.0));
                    ui.label(RichText::new(format!("{}…", crate::i18n::t(doing))).size(11.5).color(t.text_dim));
                });
            }
            Some((_, Some(Ok(study)))) => {
                let (seconds, shots, typical) = study.pace();
                text(
                    ui,
                    tlf!(
                        "{seconds} s, {shots} shots, typically {typical} s each",
                        seconds = format!("{seconds:.0}"),
                        shots = shots,
                        typical = format!("{typical:.1}")
                    ),
                    12.0,
                    t.text_dim,
                );
            }
            Some((_, Some(Err(why)))) => {
                text(ui, why, 12.0, t.danger);
            }
            None => {}
        }
        ui.add_space(4.0);
        let b = ui.add_enabled(!working, egui::Button::new(RichText::new(tl!("Remove")).size(11.5)).small());
        auto.add("assistant.noReference", visible(ui, b.rect), "Remove");
        if b.clicked() {
            actions.push(Action::NoReference);
        }
    });
}

fn chat(a: &mut Assistant, s: &filmcraft_engine::Session, ui: &mut egui::Ui, t: &Tokens, auto: &mut Registry, provider: Provider, actions: &mut Vec<Action>) {
    let working = a.chat.working();
    ui.horizontal(|ui| {
        ui.label(RichText::new(tlf!("Using your {name} plan", name = provider.label())).size(11.5).color(t.text_dim));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_enabled_ui(!working, |ui| {
                let b = ui.small_button(tl!("Change"));
                auto.add("assistant.change", visible(ui, b.rect), "Change");
                if b.clicked() {
                    actions.push(Action::Change);
                }
                if !a.chat.entries.is_empty() {
                    let b = ui.small_button(tl!("New chat"));
                    auto.add("assistant.clear", visible(ui, b.rect), "New chat");
                    if b.clicked() {
                        actions.push(Action::Clear);
                    }
                }
            });
        });
    });
    ui.add_space(6.0);
    let designing = a.chat.designing();
    let footer = if designing > 0 { 120.0 } else { 98.0 };
    let h = (ui.available_height() - footer).max(30.0);
    egui::ScrollArea::vertical().id_salt("assistant-talk").max_height(h).min_scrolled_height(h).auto_shrink([false, false]).stick_to_bottom(true).show(
        ui,
        |ui| {
            if a.chat.entries.is_empty() {
                text(ui, tl!("What should I change? For example:"), 12.0, t.text_dim);
                for example in [
                    tl!("Cut out the pauses, mistakes and repeated lines"),
                    tl!("Add captions"),
                    tl!("Make an animated title for the start"),
                    tl!("Make the first 10 seconds punchier"),
                ] {
                    ui.add_space(4.0);
                    if ui.button(RichText::new(example).size(12.0)).clicked() {
                        a.input = example.to_string();
                    }
                }
            }
            let undone =
                |from: usize| a.chat.entries.iter().skip(from).find_map(|e| if let Entry::Changed(c) = e { Some(c.undone) } else { None }) == Some(true);
            for (n, e) in a.chat.entries.iter().enumerate() {
                match e {
                    Entry::You(m) => {
                        ui.add_space(8.0);
                        card(ui, t, |ui| text(ui, m, 12.5, t.text));
                        ui.add_space(6.0);
                    }
                    Entry::Assistant(m) => {
                        let r = text(ui, m, 12.5, t.text);
                        auto.add(&format!("assistant.say.{n}"), visible(ui, r.rect), m);
                        ui.add_space(4.0);
                    }
                    Entry::Problem(m) => {
                        let r = text(ui, m, 12.0, t.danger);
                        auto.add(&format!("assistant.say.{n}"), visible(ui, r.rect), m);
                        ui.add_space(4.0);
                    }
                    Entry::Mixed => {
                        text(ui, tl!("You edited at the same time, so undo its changes one by one with Edit > Undo."), 11.5, t.text_dim);
                    }
                    Entry::Changed(c) => {
                        if c.undone {
                            text(ui, tl!("Undone."), 11.5, t.text_dim);
                        } else if !working && !c.is_old() {
                            let can = a.chat.can_undo(s, n);
                            let b = ui
                                .add_enabled(can, egui::Button::new(RichText::new(tl!("Undo all of this")).size(12.0)))
                                .on_disabled_hover_text(tl!("You made other edits since. Undo those first with Edit > Undo."));
                            auto.add(&format!("assistant.undo.{n}"), visible(ui, b.rect), "Undo all of this");
                            if b.clicked() {
                                actions.push(Action::Undo(n));
                            }
                        }
                        ui.add_space(4.0);
                    }
                    Entry::Graphic(g) => {
                        ui.add_space(4.0);
                        graphic(a, s, ui, t, auto, n, g, actions);
                        ui.add_space(6.0);
                    }
                    Entry::Pictures(o) => pictures(ui, t, auto, n, o, a.chat.loading(), actions),
                    Entry::Reference(path) => {
                        ui.add_space(4.0);
                        reference(s, ui, t, auto, path, working, actions);
                        ui.add_space(6.0);
                    }
                    Entry::Cuts(parts) => {
                        let seconds: f64 = parts.iter().map(|p| p.0.seconds).sum();
                        text(ui, tlf!("Taken out: {count} parts, {seconds} s", count = parts.len(), seconds = format!("{seconds:.1}")), 11.5, t.text_dim);
                        let all = a.open.contains(&n);
                        let gone = undone(n);
                        for (i, (part, state)) in parts.iter().enumerate().take(if all { usize::MAX } else { FEW }) {
                            ui.horizontal(|ui| {
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                                    match state {
                                        Some(Ok(())) => {
                                            ui.label(RichText::new(tl!("Back")).size(11.5).color(t.text_dim));
                                        }
                                        Some(Err(why)) => {
                                            ui.label(RichText::new(tl!("Can't")).size(11.5).color(t.danger)).on_hover_text(why);
                                        }
                                        None if !gone => {
                                            let b = ui.add_enabled(!working, egui::Button::new(RichText::new(tl!("Put back")).size(11.5)).small());
                                            auto.add(&format!("assistant.putBack.{n}.{i}"), visible(ui, b.rect), "Put back");
                                            if b.clicked() {
                                                actions.push(Action::PutBack(n, i));
                                            }
                                        }
                                        None => {}
                                    }
                                    ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                                        let words = if part.text.is_empty() { tl!("(no words)").to_string() } else { format!("“{}”", part.text) };
                                        text(ui, words, 12.0, t.text);
                                        text(ui, format!("{} · {:.1} s", part.why, part.seconds), 11.0, t.text_faint);
                                    });
                                });
                            });
                            ui.add_space(3.0);
                        }
                        if !all && parts.len() > FEW {
                            let b = ui.small_button(tlf!("Show all {count}", count = parts.len()));
                            auto.add(&format!("assistant.more.{n}"), visible(ui, b.rect), "Show all");
                            if b.clicked() {
                                a.open.insert(n);
                            }
                        }
                        ui.add_space(6.0);
                    }
                }
            }
        },
    );
    if designing > 0 {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(12.0));
            let msg = if designing == 1 {
                tl!("Designing 1 motion graphic — it will appear on the timeline when ready.").to_string()
            } else {
                tlf!("Designing {count} motion graphics — they will appear on the timeline when ready.", count = designing)
            };
            ui.label(RichText::new(msg).size(11.0).color(t.text_dim));
        });
    }
    graphics_setup_banner(a, ui, t, actions);
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.set_height(20.0);
        if let Some(doing) = a.chat.doing() {
            ui.add(egui::Spinner::new().size(13.0));
            let r = ui.label(RichText::new(format!("{}…", crate::i18n::t(doing))).size(11.5).color(t.text_dim));
            auto.add("assistant.status", visible(ui, r.rect), doing);
        } else {
            let b = ui.small_button(tl!("Edit like a video…")).on_hover_text(tl!(
                "Choose a finished video you like. Its cuts, pace, captions, graphics and sound are studied, and your footage is edited in that style."
            ));
            auto.add("assistant.reference", visible(ui, b.rect), "Edit like a video…");
            if b.clicked() {
                actions.push(Action::Reference);
            }
            sounds(s, ui, t, auto, actions);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| model(a, s, ui, t, auto, provider, actions));
        }
    });
    ui.horizontal(|ui| {
        let w = (ui.available_width() - 62.0).max(40.0);
        // Return sends, Shift+Return starts a new line
        let focused = ui.memory(|m| m.has_focus(egui::Id::unique("assistant-input")));
        let enter = focused && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
        let r = egui::ScrollArea::vertical()
            .id_salt("assistant-input-scroll")
            .max_height(60.0)
            .max_width(w)
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut a.input)
                        .id(egui::Id::unique("assistant-input"))
                        .hint_text(tl!("Say what to change"))
                        .text_color(t.text)
                        .char_limit(4000)
                        .desired_rows(3)
                        .desired_width(w),
                )
            })
            .inner;
        auto.add("assistant.input", visible(ui, r.rect), &a.input);
        if working {
            let b = ui.button(tl!("Stop"));
            auto.add("assistant.stop", visible(ui, b.rect), "Stop");
            if b.clicked() {
                actions.push(Action::Stop);
            }
        } else {
            let can = !a.input.trim().is_empty();
            let b = ui.add_enabled(can, egui::Button::new(tl!("Send")));
            auto.add("assistant.send", visible(ui, b.rect), "Send");
            if can && (b.clicked() || enter) {
                actions.push(Action::Send);
            }
        }
    });
}

fn graphics_setup_banner(a: &Assistant, ui: &mut egui::Ui, t: &Tokens, actions: &mut Vec<Action>) {
    use filmcraft_assistant::{GraphicsStatus, NODE_DOWNLOAD_URL};
    if a.chat.graphics_installing() {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(12.0));
            ui.label(RichText::new(tl!("Installing AI Motion Graphics (HyperFrames)…")).size(11.0).color(t.text_dim));
        });
        return;
    }
    match a.chat.graphics_status() {
        Some(GraphicsStatus::NeedsNode) => {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tl!("Motion graphics need Node.js 22+.")).size(11.0).color(t.text_dim));
                if ui.small_button(tl!("Download Node.js")).clicked() {
                    actions.push(Action::Open(NODE_DOWNLOAD_URL));
                }
                if ui.small_button(tl!("Check")).clicked() {
                    actions.push(Action::Check);
                }
            });
        }
        Some(GraphicsStatus::NeedsHyperFrames) => {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tl!("Set up AI Motion Graphics:")).size(11.0).color(t.text_dim));
                if ui.small_button(tl!("Install HyperFrames")).clicked() {
                    actions.push(Action::InstallGraphics);
                }
            });
        }
        _ => {}
    }
    if let Some(err) = a.chat.graphics_error() {
        text(ui, err, 10.5, t.danger);
    }
}
