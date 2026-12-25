//! Home / Import mode (header Home icon & "Import"): clean welcome start screen with New Project,
//! Open Project, Import Media, optional Demo Project, recent projects, and AI Assistant readiness.

use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use serde_json::json;

use crate::FilmcraftApp;
use crate::icons::Icon;
use crate::theme::Tokens;

pub fn show(app: &mut FilmcraftApp, ui: &mut egui::Ui, rect: Rect) {
    let t = app.tokens;
    ui.painter().rect_filled(rect, t.radius, t.panel_bg);
    let pad = 28.0;
    ui.painter().text(rect.min + vec2(pad, 34.0), Align2::LEFT_CENTER, tl!("Welcome to Bang On Pro"), Tokens::semibold(22.0), t.text);
    ui.painter().text(
        rect.min + vec2(pad, 62.0),
        Align2::LEFT_CENTER,
        tl!("Start a new project, open an existing one, or drop videos, audio, and images anywhere in the window."),
        Tokens::ui(13.0),
        t.text_dim,
    );
    let ctx = ui.ctx().clone();
    let cards = [
        (tl!("New Project"), "file.newProject", tl!("Start with a clean, empty project"), Icon::Plus, false),
        (tl!("Open Project…"), "file.open", tl!("Open an existing .fcproj project"), Icon::Folder, true),
        (tl!("Import Media…"), "file.import", tl!("Movies, audio, and stills from disk"), Icon::Film, true),
        (tl!("Demo Project"), "file.openDemoProject", tl!("Explore a sample edit with effects and music"), Icon::Sequence, false),
    ];
    let gap = 16.0;
    let avail = (rect.width() - pad * 2.0).max(260.0);
    let cw = ((avail - gap * 3.0) / 4.0).clamp(210.0, 270.0);
    let ch = 148.0;
    let accent = Color32::from_rgb(0xe8, 0x25, 0x2f);
    for (i, (title, cmd, sub, icon, async_dialog)) in cards.iter().enumerate() {
        let r = Rect::from_min_size(rect.min + vec2(pad + i as f32 * (cw + gap), 92.0), vec2(cw, ch));
        let resp = ui.interact(r, egui::Id::unique(("imp", *cmd)), Sense::click());
        app.auto.add(&format!("import.{cmd}"), r, title);
        let fill = if resp.hovered() { t.hover } else { t.tl_header_bg };
        ui.painter().rect_filled(r, 8.0, fill);
        let border = if resp.hovered() { accent } else { t.field_border };
        ui.painter().rect_stroke(r, 8.0, Stroke::new(1.0, border), StrokeKind::Inside);
        let p = ui.painter().with_clip_rect(r.shrink(2.0));
        crate::icons::paint(&p, Rect::from_min_size(r.min + vec2(16.0, 18.0), vec2(48.0, 48.0)), *icon, accent);
        p.text(r.min + vec2(16.0, 102.0), Align2::LEFT_CENTER, *title, Tokens::semibold(14.5), t.text);
        p.text(r.min + vec2(16.0, 124.0), Align2::LEFT_CENTER, *sub, Tokens::ui(11.5), t.text_dim);
        if resp.clicked() {
            let r = crate::menus::invoke(app, &ctx, cmd, json!({}));
            // Async OS pickers (`file.open`, `file.import`) switch to Edit only after a file is
            // chosen; dirty-project prompts keep Home visible until confirmed.
            if !async_dialog && r.is_ok() && app.ui.clip_dialog.is_none() {
                app.ui.mode = crate::state::Mode::Edit;
            }
        }
    }
    let y = secondary_generators(app, ui, rect, pad, 92.0 + ch + 18.0);
    let y = ai_strip(app, ui, rect, pad, y);
    let y = recent(app, ui, rect, pad, y);
    // The wordmark, then the links.
    crate::brand::paint_wordmark(ui, rect.min + vec2(pad, y), 18.0, app.ui.dark);
    let mut x = rect.min.x + pad;
    for (i, (id, label, url)) in crate::links::ALL.iter().enumerate() {
        let label = crate::i18n::t(label);
        let g = ui.painter().layout_no_wrap(label.to_string(), Tokens::ui(13.0), t.text);
        let r = Rect::from_min_size(pos2(x, rect.min.y + y + 18.0), vec2(g.size().x + 44.0, 34.0));
        let resp = ui.interact(r, egui::Id::unique(("imp-link", *id)), Sense::click()).on_hover_text(*url);
        app.auto.add(&format!("import.link.{}", id.trim_start_matches("help.")), r, label);
        let (bg, fg) = (if resp.hovered() { t.hover } else { t.tl_header_bg }, t.text);
        ui.painter().rect_filled(r, 8.0, bg);
        let icon = [Icon::Chat, Icon::Code][i];
        crate::icons::paint(ui.painter(), Rect::from_center_size(pos2(r.min.x + 20.0, r.center().y), vec2(16.0, 16.0)), icon, fg);
        ui.painter().galley(pos2(r.min.x + 34.0, r.center().y - g.size().y / 2.0), g, fg);
        if resp.clicked() {
            crate::links::open(app, &ctx, url);
        }
        x = r.max.x + 12.0;
    }
}

/// Secondary starter generators kept accessible below the main project actions.
fn secondary_generators(app: &mut FilmcraftApp, ui: &mut egui::Ui, rect: Rect, pad: f32, y: f32) -> f32 {
    let t = app.tokens;
    let ctx = ui.ctx().clone();
    let label = tl!("Or generate sample clips:");
    let lg = ui.painter().layout_no_wrap(label.to_string(), Tokens::ui(12.0), t.text_dim);
    let pill_h = 30.0;
    ui.painter().galley(pos2(rect.min.x + pad, rect.min.y + y + (pill_h - lg.size().y) / 2.0), lg.clone(), t.text_dim);
    let mut x = rect.min.x + pad + lg.size().x + 12.0;
    let items = [
        (tl!("Demo footage"), "file.importDemoFootage", tl!("Six procedural 1080p clips with sound"), Icon::Film),
        (tl!("Bars and Tone"), "file.newBarsAndTone", tl!("SMPTE HD bars with 1 kHz reference tone"), Icon::Grid),
    ];
    for (title, cmd, tip, icon) in items {
        let g = ui.painter().layout_no_wrap(title.to_string(), Tokens::ui(12.5), t.text);
        let r = Rect::from_min_size(pos2(x, rect.min.y + y), vec2(g.size().x + 38.0, pill_h));
        let resp = ui.interact(r, egui::Id::unique(("imp", cmd)), Sense::click()).on_hover_text(tip);
        app.auto.add(&format!("import.{cmd}"), r, title);
        ui.painter().rect_filled(r, 6.0, if resp.hovered() { t.hover } else { t.tl_header_bg });
        crate::icons::paint(ui.painter(), Rect::from_center_size(pos2(r.min.x + 16.0, r.center().y), vec2(14.0, 14.0)), icon, t.text_dim);
        ui.painter().galley(pos2(r.min.x + 28.0, r.center().y - g.size().y / 2.0), g, t.text);
        if resp.clicked() {
            let _ = crate::menus::invoke(app, &ctx, cmd, json!({}));
            app.ui.mode = crate::state::Mode::Edit;
        }
        x = r.max.x + 10.0;
    }
    y + pill_h + 24.0
}

/// A small button whose right edge is at `right`. Returns its rect and whether it was clicked.
#[cfg(not(target_arch = "wasm32"))]
fn button(app: &mut FilmcraftApp, ui: &egui::Ui, right: f32, top: f32, id: &str, label: &str, primary: bool) -> (Rect, egui::Response) {
    let t = app.tokens;
    let (font, color) = if primary { (Tokens::semibold(12.0), Color32::WHITE) } else { (Tokens::ui(12.0), t.text) };
    let g = ui.painter().layout_no_wrap(label.to_string(), font, color);
    let w = g.size().x + 22.0;
    let r = Rect::from_min_size(pos2(right - w, top), vec2(w, 28.0));
    let resp = ui.interact(r, egui::Id::unique(("imp-btn", id)), Sense::click());
    app.auto.add(id, r, label);
    let fill = match (primary, resp.hovered()) {
        (true, false) => Color32::from_rgb(0xe8, 0x25, 0x2f),
        (true, true) => Color32::from_rgb(0xff, 0x3b, 0x45),
        (false, true) => t.hover,
        (false, false) => t.field_bg,
    };
    ui.painter().rect_filled(r, 5.0, fill);
    ui.painter().galley(pos2(r.min.x + 11.0, r.center().y - g.size().y / 2.0), g, color);
    (r, resp)
}

/// The AI the user works with, or a card for each one to connect, so that a new user can sign in
/// without looking for the AI Assistant tab first. Then a one-click Download / Install prompt if
/// Node.js or HyperFrames is missing.
#[cfg(not(target_arch = "wasm32"))]
fn ai_strip(app: &mut FilmcraftApp, ui: &mut egui::Ui, rect: Rect, pad: f32, y: f32) -> f32 {
    use filmcraft_assistant::{GraphicsStatus, NODE_DOWNLOAD_URL, Provider, Status};
    let ctx = ui.ctx().clone();
    app.assistant.chat.check_once(move || ctx.request_repaint());
    let gfx = app.assistant.chat.graphics_status();
    let installing = app.assistant.chat.graphics_installing();
    let gfx_err = app.assistant.chat.graphics_error().map(str::to_string);
    let t = app.tokens;
    let w = (rect.width() - pad * 2.0).clamp(240.0, 820.0);
    // "still asking" counts as fine, so that the cards don't flash by at every start
    let chosen =
        Provider::from_id(&app.session.prefs.assistant).filter(|&p| !app.assistant.choosing && matches!(app.assistant.chat.status(p), None | Some(Status::Ready)));
    let mut next_y = match chosen {
        Some(p) => connected(app, ui, Rect::from_min_size(rect.min + vec2(pad, y), vec2(w, 42.0)), p) - rect.min.y + 12.0,
        None => connect(app, ui, rect, pad, y),
    };

    // One-click in-app prompt when Node.js 22+ or HyperFrames is missing.
    if installing || matches!(gfx, Some(GraphicsStatus::NeedsNode | GraphicsStatus::NeedsHyperFrames)) {
        let h = if gfx_err.is_some() { 60.0 } else { 42.0 };
        let gr = Rect::from_min_size(rect.min + vec2(pad, next_y), vec2(w, h));
        let warn = Color32::from_rgb(0xe0, 0xb0, 0x40);
        ui.painter().rect_filled(gr, 6.0, t.tl_header_bg);
        ui.painter().rect_stroke(gr, 6.0, Stroke::new(1.0, warn), StrokeKind::Inside);
        ui.painter().circle_filled(pos2(gr.min.x + 16.0, gr.min.y + 21.0), 4.5, warn);
        let title = if installing {
            "Installing AI Motion Graphics (HyperFrames)… this takes about 30 seconds."
        } else if gfx == Some(GraphicsStatus::NeedsNode) {
            "AI Motion Graphics need Node.js 22+ (free one-time install)."
        } else {
            "AI Motion Graphics (HyperFrames) can be installed right here with one click."
        };
        let gp = ui.painter().with_clip_rect(gr.shrink(2.0));
        gp.text(pos2(gr.min.x + 30.0, gr.min.y + 21.0), Align2::LEFT_CENTER, title, Tokens::ui(12.5), t.text);
        if let Some(err) = &gfx_err {
            gp.text(pos2(gr.min.x + 30.0, gr.min.y + 44.0), Align2::LEFT_CENTER, err, Tokens::ui(11.0), t.danger);
        }
        if !installing {
            let (check, clicked) = button(app, ui, gr.max.x - 10.0, gr.min.y + 7.0, "import.graphics.check", tl!("Check again"), false);
            if clicked.clicked() {
                app.assistant.chat.check();
            }
            let node = gfx == Some(GraphicsStatus::NeedsNode);
            let (id, label) = if node { ("import.graphics.downloadNode", tl!("Download Node.js")) } else { ("import.graphics.install", tl!("Install Motion Graphics")) };
            if button(app, ui, check.min.x - 8.0, gr.min.y + 7.0, id, label, true).1.clicked() {
                if node {
                    let ctx = ui.ctx().clone();
                    crate::links::open(app, &ctx, NODE_DOWNLOAD_URL);
                } else {
                    app.assistant.chat.install_graphics();
                }
            }
        }
        next_y += h + 14.0;
    } else {
        next_y += 14.0;
    }
    next_y
}

/// One line for the AI in use, with the way to it. Returns where it ends.
#[cfg(not(target_arch = "wasm32"))]
fn connected(app: &mut FilmcraftApp, ui: &egui::Ui, r: Rect, p: filmcraft_assistant::Provider) -> f32 {
    let t = app.tokens;
    let ready = app.assistant.chat.status(p).is_some();
    let (dot, msg) = if ready {
        (Color32::from_rgb(0x4a, 0xc2, 0x6b), tlf!("AI Assistant ready ({name})", name = p.label()))
    } else {
        (Color32::from_rgb(0xe0, 0xb0, 0x40), tlf!("Checking {name}…", name = p.label()))
    };
    ui.painter().rect_filled(r, 6.0, t.tl_header_bg);
    ui.painter().rect_stroke(r, 6.0, Stroke::new(1.0, t.field_border), StrokeKind::Inside);
    ui.painter().circle_filled(pos2(r.min.x + 16.0, r.center().y), 4.5, dot);
    ui.painter().with_clip_rect(r.shrink(2.0)).text(pos2(r.min.x + 30.0, r.center().y), Align2::LEFT_CENTER, msg, Tokens::ui(12.5), t.text);
    let (change, clicked) = button(app, ui, r.max.x - 10.0, r.min.y + 7.0, "import.ai.change", tl!("Change AI"), false);
    if clicked.clicked() {
        super::assistant::change_ai(app);
    }
    if button(app, ui, change.min.x - 8.0, r.min.y + 7.0, "import.ai.open", tl!("Open AI Assistant"), true).1.clicked() {
        app.ui.mode = crate::state::Mode::Edit;
        app.show_panel(crate::dock::PanelKind::Assistant);
    }
    r.max.y
}

/// A card for each AI app with the one thing to do next: use it, sign in, or get it. Returns where
/// the next section starts, from the top of `rect`.
#[cfg(not(target_arch = "wasm32"))]
fn connect(app: &mut FilmcraftApp, ui: &egui::Ui, rect: Rect, pad: f32, y: f32) -> f32 {
    use filmcraft_assistant::{Provider, Status};
    let t = app.tokens;
    let left = rect.min.x + pad;
    let avail = (rect.width() - pad * 2.0).clamp(240.0, 1128.0);
    let top = rect.min.y + y;
    ui.painter().text(pos2(left, top + 8.0), Align2::LEFT_CENTER, tl!("Connect your AI"), Tokens::semibold(15.0), t.text);
    let (gap, h) = (16.0, 108.0);
    let columns = if avail < 700.0 { 2 } else { Provider::ALL.len() };
    let w = (avail - gap * (columns - 1) as f32) / columns as f32;
    let mut bottom = top;
    for (i, p) in Provider::ALL.into_iter().enumerate() {
        let r = Rect::from_min_size(pos2(left + (i % columns) as f32 * (w + gap), top + 26.0 + (i / columns) as f32 * (h + gap)), vec2(w, h));
        bottom = r.max.y;
        let status = app.assistant.chat.status(p);
        ui.painter().rect_filled(r, 8.0, t.tl_header_bg);
        ui.painter().rect_stroke(r, 8.0, Stroke::new(1.0, t.field_border), StrokeKind::Inside);
        let line = match status {
            None => tl!("Checking…").to_string(),
            Some(Status::Ready) if p == Provider::OpenCode => tl!("Ready. You choose the model.").to_string(),
            Some(Status::Ready) => tlf!("Signed in through {app}.", app = p.app()),
            Some(Status::SignedOut) => tlf!("{app} is installed. Sign in once with your {plan} account.", app = p.app(), plan = p.label()),
            Some(Status::New) => tlf!("This version of {app} is newer than Bang On Pro can work with safely.", app = p.app()),
            Some(Status::Old) => tlf!("This version of {app} is too old. Please update it.", app = p.app()),
            Some(Status::Missing) => tlf!("Needs the free {app} app from {company}.", app = p.app(), company = p.company()),
        };
        let clip = ui.painter().with_clip_rect(r.shrink(2.0));
        clip.text(r.min + vec2(14.0, 18.0), Align2::LEFT_CENTER, p.label(), Tokens::semibold(14.0), t.text);
        let g = clip.layout(line, Tokens::ui(11.5), t.text_dim, w - 28.0);
        clip.galley(r.min + vec2(14.0, 31.0), g, t.text_dim);
        let (right, by) = (r.max.x - 10.0, r.max.y - 36.0);
        match status {
            None => {}
            Some(Status::Ready) => {
                if button(app, ui, right, by, &format!("import.ai.use.{}", p.id()), &tlf!("Use {name}", name = p.label()), true).1.clicked() {
                    super::assistant::use_ai(app, p);
                }
            }
            Some(Status::SignedOut) => {
                let tip = tlf!("Your browser opens. If it doesn't, type this in a terminal: {command}", command = p.sign_in_command());
                let resp = button(app, ui, right, by, &format!("import.ai.signIn.{}", p.id()), tl!("Sign in…"), true).1;
                if resp.on_hover_text(tip).clicked() {
                    super::assistant::sign_in(app, p);
                }
            }
            Some(Status::Missing | Status::Old | Status::New) => {
                if button(app, ui, right, by, &format!("import.ai.install.{}", p.id()), &tlf!("How to get {app}", app = p.app()), false).1.clicked() {
                    let ctx = ui.ctx().clone();
                    crate::links::open(app, &ctx, p.install_url());
                }
            }
        }
    }
    // Picking an AI here skips the longer note in the AI Assistant tab, so say it in short.
    let (check, clicked) = button(app, ui, left + avail, bottom + 8.0, "import.ai.check", tl!("Check again"), false);
    if clicked.clicked() {
        app.assistant.chat.check();
    }
    let note = tl!(
        "Runs on your own AI plan. Your requests, clip names, the words spoken and still pictures go to the AI you pick, unless it runs on this computer. Your video files stay here."
    );
    let g = ui.painter().layout(note.to_string(), Tokens::ui(11.5), t.text_dim, check.min.x - 16.0 - left);
    let end = (bottom + 12.0 + g.size().y).max(check.max.y);
    ui.painter().galley(pos2(left, bottom + 12.0), g, t.text_dim);
    end - rect.min.y + 14.0
}

#[cfg(target_arch = "wasm32")]
fn ai_strip(_app: &mut FilmcraftApp, _ui: &mut egui::Ui, _rect: Rect, _pad: f32, y: f32) -> f32 {
    y
}

/// Recent projects listed on Home, as in File ▸ Open Recent.
const RECENT_ROWS: usize = 6;
const RECENT_ROW_H: f32 = 28.0;

/// Home's Recent list at `y`: the recent projects (newest first, file name with its folder beside
/// it), a click opens one. Returns where the next section starts.
fn recent(app: &mut FilmcraftApp, ui: &mut egui::Ui, rect: Rect, pad: f32, y: f32) -> f32 {
    let paths: Vec<String> = app.session.prefs.general.recent_projects.iter().take(RECENT_ROWS).cloned().collect();
    if paths.is_empty() {
        return y;
    }
    let t = app.tokens;
    ui.painter().text(rect.min + vec2(pad, y), Align2::LEFT_CENTER, tl!("Recent Projects"), Tokens::semibold(15.0), t.text);
    let mut open = None;
    for (i, path) in paths.iter().enumerate() {
        let row = Rect::from_min_size(
            rect.min + vec2(pad - 8.0, y + 16.0 + i as f32 * RECENT_ROW_H),
            vec2(620.0_f32.min(rect.width() - pad * 2.0 + 16.0).max(0.0), RECENT_ROW_H),
        );
        let name = crate::menus::recent_name(path);
        let resp = ui.interact(row, egui::Id::unique(("imp-recent", i)), Sense::click()).on_hover_text(path.as_str());
        app.auto.add(&format!("import.recent.{i}"), row, &name);
        if resp.hovered() {
            ui.painter().rect_filled(row, 4.0, t.hover);
        }
        let p = ui.painter().with_clip_rect(row);
        crate::icons::paint(&p, Rect::from_center_size(pos2(row.min.x + 16.0, row.center().y), vec2(14.0, 14.0)), Icon::Sequence, t.text_dim);
        let name_r = p.text(pos2(row.min.x + 32.0, row.center().y), Align2::LEFT_CENTER, &name, Tokens::ui(13.0), t.text);
        if let Some(folder) = std::path::Path::new(path).parent() {
            p.text(pos2(name_r.max.x + 12.0, row.center().y), Align2::LEFT_CENTER, folder.to_string_lossy(), Tokens::ui(11.5), t.text_dim);
        }
        if resp.clicked() {
            open = Some(path.clone());
        }
    }
    if let Some(path) = open {
        let ctx = ui.ctx().clone();
        // unsaved changes: Save / Don't Save / Cancel first, asked over the project they were made in;
        // Home switches to Edit once the chosen project opens, and stays after Cancel
        if crate::panels::clip_dialogs::ask_before_open(app, &path).is_some() {
            if let Some(info) = app.ui.clip_dialog.as_mut().and_then(|d| d.info.as_object_mut()) {
                info.insert("editAfterOpen".into(), json!(true));
            }
        } else if crate::menus::invoke(app, &ctx, "file.open", json!({"path": path})).is_ok() {
            app.ui.mode = crate::state::Mode::Edit;
        }
    }
    y + 16.0 + paths.len() as f32 * RECENT_ROW_H + 30.0
}
