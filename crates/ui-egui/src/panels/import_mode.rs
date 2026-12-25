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

/// Compact AI Assistant & Motion Graphics readiness bar so new users immediately see what is ready
/// and get a one-click Download / Install prompt if Node.js or HyperFrames is missing.
#[cfg(not(target_arch = "wasm32"))]
fn ai_strip(app: &mut FilmcraftApp, ui: &mut egui::Ui, rect: Rect, pad: f32, y: f32) -> f32 {
    use filmcraft_assistant::{GraphicsStatus, NODE_DOWNLOAD_URL, Provider, Status};
    let ctx = ui.ctx().clone();
    app.assistant.chat.check_once(move || ctx.request_repaint());
    let ready: Vec<&str> = Provider::ALL.into_iter().filter(|&p| app.assistant.chat.status(p) == Some(Status::Ready)).map(Provider::label).collect();
    let checking = app.assistant.chat.checking();
    let gfx = app.assistant.chat.graphics_status();
    let installing = app.assistant.chat.graphics_installing();
    let gfx_err = app.assistant.chat.graphics_error().map(str::to_string);
    let gfx_ready = gfx == Some(GraphicsStatus::Ready);
    let (dot, msg) = if !ready.is_empty() {
        let suffix = if gfx_ready { " · Motion graphics ready" } else { "" };
        (Color32::from_rgb(0x4a, 0xc2, 0x6b), format!("AI Assistant ready ({}){suffix} — open the AI Assistant tab in Edit mode.", ready.join(", ")))
    } else if checking {
        (Color32::from_rgb(0xe0, 0xb0, 0x40), "Checking for Claude, ChatGPT, and Antigravity…".to_string())
    } else {
        let suffix = if gfx_ready { " · Motion graphics ready." } else { "." };
        (app.tokens.text_dim, format!("Connect Claude Code, Codex, or Antigravity in the AI Assistant tab to edit with AI{suffix}"))
    };
    let t = app.tokens;
    let w = (rect.width() - pad * 2.0).clamp(240.0, 820.0);
    let r = Rect::from_min_size(rect.min + vec2(pad, y), vec2(w, 36.0));
    ui.painter().rect_filled(r, 6.0, t.tl_header_bg);
    ui.painter().rect_stroke(r, 6.0, Stroke::new(1.0, t.field_border), StrokeKind::Inside);
    ui.painter().circle_filled(pos2(r.min.x + 16.0, r.center().y), 4.5, dot);
    let p = ui.painter().with_clip_rect(r.shrink(2.0));
    p.text(pos2(r.min.x + 30.0, r.center().y), Align2::LEFT_CENTER, msg, Tokens::ui(12.5), t.text);
    let mut next_y = y + 36.0 + 12.0;

    // One-click in-app prompt when Node.js 22+ or HyperFrames is missing.
    if installing || matches!(gfx, Some(GraphicsStatus::NeedsNode | GraphicsStatus::NeedsHyperFrames)) {
        let h = if gfx_err.is_some() { 60.0 } else { 42.0 };
        let gr = Rect::from_min_size(rect.min + vec2(pad, next_y), vec2(w, h));
        let accent = Color32::from_rgb(0xe8, 0x25, 0x2f);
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
            let mut bx = gr.max.x - 10.0;
            let chk_label = tl!("Check again");
            let chk_g = ui.painter().layout_no_wrap(chk_label.to_string(), Tokens::ui(12.0), t.text);
            let chk_w = chk_g.size().x + 20.0;
            let chk_r = Rect::from_min_size(pos2(bx - chk_w, gr.min.y + 7.0), vec2(chk_w, 28.0));
            let chk_resp = ui.interact(chk_r, egui::Id::unique("imp-gfx-check"), Sense::click());
            app.auto.add("import.graphics.check", chk_r, chk_label);
            ui.painter().rect_filled(chk_r, 5.0, if chk_resp.hovered() { t.hover } else { t.field_bg });
            ui.painter().galley(pos2(chk_r.min.x + 10.0, chk_r.center().y - chk_g.size().y / 2.0), chk_g, t.text);
            if chk_resp.clicked() {
                app.assistant.chat.check();
            }
            bx = chk_r.min.x - 8.0;

            let (btn_id, btn_label) = if gfx == Some(GraphicsStatus::NeedsNode) {
                ("import.graphics.downloadNode", tl!("Download Node.js"))
            } else {
                ("import.graphics.install", tl!("Install Motion Graphics"))
            };
            let btn_g = ui.painter().layout_no_wrap(btn_label.to_string(), Tokens::semibold(12.0), Color32::WHITE);
            let btn_w = btn_g.size().x + 22.0;
            let btn_r = Rect::from_min_size(pos2(bx - btn_w, gr.min.y + 7.0), vec2(btn_w, 28.0));
            let btn_resp = ui.interact(btn_r, egui::Id::unique(("imp-gfx", btn_id)), Sense::click());
            app.auto.add(btn_id, btn_r, btn_label);
            ui.painter().rect_filled(btn_r, 5.0, if btn_resp.hovered() { Color32::from_rgb(0xff, 0x3b, 0x45) } else { accent });
            ui.painter().galley(pos2(btn_r.min.x + 11.0, btn_r.center().y - btn_g.size().y / 2.0), btn_g, Color32::WHITE);
            if btn_resp.clicked() {
                if gfx == Some(GraphicsStatus::NeedsNode) {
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
