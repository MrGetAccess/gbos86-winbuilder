use crate::{check_overlay_status, BuildMsg, Step, WinBuilderApp};
use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontData, FontDefinitions, FontFamily, FontId, Id, Order,
    Pos2, Rect, RichText, Rounding, Sense, Stroke, UiBuilder, Vec2, ViewportCommand,
};
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

// Material You Lavender & Periwinkle Palette
const LAVENDER_CANVAS: Color32 = Color32::from_rgb(243, 238, 250);
const SIDEBAR_LAV_TOP: Color32 = Color32::from_rgb(225, 215, 245);
const SIDEBAR_LAV_BOT: Color32 = Color32::from_rgb(206, 192, 234);
const PILL_WHITE: Color32 = Color32::WHITE;
const PILL_TRANSLUCENT: Color32 = Color32::from_rgba_premultiplied(255, 255, 255, 135);
const SEARCH_BAR_BG: Color32 = Color32::from_rgb(233, 226, 246);
const CARD_TINT: Color32 = Color32::from_rgb(235, 229, 247);

// Deep Plum & Violet Ink Tokens
const INK_PRIMARY: Color32 = Color32::from_rgb(36, 27, 53);
const INK_SECONDARY: Color32 = Color32::from_rgb(94, 83, 117);
const INK_MUTED: Color32 = Color32::from_rgb(138, 126, 163);
const ACCENT_PLUM: Color32 = Color32::from_rgb(107, 82, 148);
const ACCENT_PLUM_HOVER: Color32 = Color32::from_rgb(89, 66, 128);
const ACCENT_SOFT: Color32 = Color32::from_rgb(222, 211, 244);
const BTN_SECONDARY_BG: Color32 = Color32::from_rgb(230, 222, 245);
const BTN_SECONDARY_HOVER: Color32 = Color32::from_rgb(218, 208, 238);

// Semantic Status Tokens
const OK_BG: Color32 = Color32::from_rgb(232, 244, 236);
const OK_BORDER: Color32 = Color32::from_rgb(184, 219, 195);
const OK_FG: Color32 = Color32::from_rgb(46, 111, 68);
const ERR_BG: Color32 = Color32::from_rgb(252, 233, 236);
const ERR_BORDER: Color32 = Color32::from_rgb(242, 189, 198);
const ERR_FG: Color32 = Color32::from_rgb(179, 48, 72);

// Material 3 Expressive Deep Curves
const WINDOW_RADIUS: f32 = 30.0;
const SIDEBAR_RADIUS: f32 = 24.0;
const CARD_RADIUS: f32 = 22.0;
const PILL_RADIUS: f32 = 20.0;

#[derive(Clone)]
struct UiPrefs {
    show_logs_continuously: bool,
    copied_feedback_until: f64,
    copied_line_feedback: Option<(usize, f64)>,
    build_started_at: Option<f64>,
    last_activity_at: f64,
}

impl Default for UiPrefs {
    fn default() -> Self {
        Self {
            show_logs_continuously: true,
            copied_feedback_until: 0.0,
            copied_line_feedback: None,
            build_started_at: None,
            last_activity_at: 0.0,
        }
    }
}

fn find_custom_font_bytes() -> Option<Vec<u8>> {
    if let Ok(exe) = std::env::current_exe() {
        for ancestor in exe.ancestors().skip(1) {
            let cand = ancestor.join("assets").join("font.ttf");
            if let Ok(bytes) = fs::read(&cand) {
                return Some(bytes);
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        for ancestor in cwd.ancestors() {
            let cand = ancestor.join("assets").join("font.ttf");
            if let Ok(bytes) = fs::read(&cand) {
                return Some(bytes);
            }
        }
    }

    let win_fonts = [
        r"C:\Windows\Fonts\segoeui.ttf",
        r"C:\Windows\Fonts\calibri.ttf",
    ];
    for path in win_fonts {
        if let Ok(bytes) = fs::read(PathBuf::from(path)) {
            return Some(bytes);
        }
    }
    None
}

fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    if let Some(ui_bytes) = find_custom_font_bytes() {
        fonts
            .font_data
            .insert("google_ui".to_owned(), FontData::from_owned(ui_bytes));
        if let Some(vec) = fonts.families.get_mut(&FontFamily::Proportional) {
            vec.insert(0, "google_ui".to_owned());
        }
    }

    if let Ok(mono_bytes) = fs::read(r"C:\Windows\Fonts\consola.ttf") {
        fonts
            .font_data
            .insert("google_mono".to_owned(), FontData::from_owned(mono_bytes));
        if let Some(vec) = fonts.families.get_mut(&FontFamily::Monospace) {
            vec.insert(0, "google_mono".to_owned());
        }
    }

    ctx.set_fonts(fonts);
}

fn create_window_icon() -> egui::IconData {
    let size = 64usize;
    let mut rgba = vec![0u8; size * size * 4];
    let center = (size as f32 - 1.0) * 0.5;
    let outer_r = 30.5f32;

    let grid_span = 34.0f32;
    let grid_min = center - grid_span * 0.5;
    let step = grid_span / 3.0;
    let dot_r = 3.8f32;

    for y in 0..size {
        for x in 0..size {
            let fx = x as f32;
            let fy = y as f32;
            let dx = fx - center;
            let dy = fy - center;
            let dist = (dx * dx + dy * dy).sqrt();

            if dist <= outer_r {
                let mut r = 255u8;
                let mut g = 255u8;
                let mut b = 255u8;
                let mut a = 255u8;

                for row in 0..3 {
                    for col in 0..3 {
                        let cx = grid_min + step * (col as f32 + 0.5);
                        let cy = grid_min + step * (row as f32 + 0.5);
                        let d_dot = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();

                        if d_dot <= dot_r + 0.8 {
                            let (dr, dg, db) = match (row, col) {
                                (0, 2) => (232u8, 121u8, 160u8),
                                (1, 1) => (139u8, 92u8, 246u8),
                                (2, 0) => (99u8, 102u8, 241u8),
                                (0, 1) => (206u8, 192u8, 234u8),
                                _ => (107u8, 82u8, 148u8),
                            };

                            let cov = (dot_r + 0.8 - d_dot).clamp(0.0, 1.0);
                            r = (255.0 + (dr as f32 - 255.0) * cov) as u8;
                            g = (255.0 + (dg as f32 - 255.0) * cov) as u8;
                            b = (255.0 + (db as f32 - 255.0) * cov) as u8;
                        }
                    }
                }

                if dist > outer_r - 1.0 {
                    a = ((outer_r - dist).clamp(0.0, 1.0) * 255.0) as u8;
                }

                let idx = (y * size + x) * 4;
                rgba[idx] = r;
                rgba[idx + 1] = g;
                rgba[idx + 2] = b;
                rgba[idx + 3] = a;
            }
        }
    }

    egui::IconData {
        rgba,
        width: size as u32,
        height: size as u32,
    }
}

pub fn run_app() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_decorations(false)
            .with_transparent(true)
            .with_icon(create_window_icon())
            .with_inner_size([860.0, 580.0])
            .with_min_inner_size([800.0, 540.0]),
        ..Default::default()
    };
    eframe::run_native(
        "GBOS X86 Windows Builder",
        options,
        Box::new(|cc| {
            setup_fonts(&cc.egui_ctx);
            Ok(Box::new(WinBuilderApp::default()))
        }),
    )
}

impl eframe::App for WinBuilderApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = ctx.input(|i| i.time);
        let mut prefs = ctx.data_mut(|d| {
            d.get_temp::<UiPrefs>(Id::new("ui_prefs"))
                .unwrap_or_default()
        });

        if matches!(self.step, Step::Building) {
            if prefs.build_started_at.is_none() {
                prefs.build_started_at = Some(now);
            }
        } else {
            prefs.build_started_at = None;
        }

        if let Some(rx) = &self.rx {
            while let Ok(msg) = rx.try_recv() {
                prefs.last_activity_at = now;
                match msg {
                    BuildMsg::Progress(text) => {
                        if let Some(rest) = text.strip_prefix("[Step ") {
                            if let Some(num_ch) = rest.chars().next() {
                                if let Some(n) = num_ch.to_digit(10) {
                                    self.current_step_num = n as usize;
                                }
                            }
                        }
                        self.current_status = text.clone();

                        if text.starts_with("Downloading ") {
                            if let Some(last) = self.status_log.last_mut() {
                                if last.starts_with("Downloading ") {
                                    *last = text;
                                } else {
                                    self.status_log.push(text);
                                }
                            } else {
                                self.status_log.push(text);
                            }
                        } else if self.status_log.last() != Some(&text) {
                            self.status_log.push(text);
                        }
                    }
                    BuildMsg::Completed(path) => {
                        self.current_step_num = 7;
                        self.status_log
                            .push(format!("[DONE] Image ready: {}", path.display()));
                        self.finished_image = Some(path);
                        self.step = Step::Done;
                    }
                    BuildMsg::Failed(err) => {
                        if !self.status_log.iter().any(|l| l.contains(&err)) {
                            self.status_log.push(format!("[ERROR] {}", err));
                        }
                        self.step = Step::Error(err);
                    }
                }
            }
        }

        if matches!(self.step, Step::Building) {
            ctx.request_repaint_after(Duration::from_millis(80));
        }

        let mut visuals = egui::Visuals::light();
        visuals.panel_fill = Color32::TRANSPARENT;
        visuals.window_fill = Color32::TRANSPARENT;
        visuals.selection.bg_fill = ACCENT_SOFT;
        visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT_PLUM);
        ctx.set_visuals(visuals);

        let screen_rect = ctx.screen_rect();

        egui::Area::new(Id::new("lavender_root_window"))
            .order(Order::Background)
            .fixed_pos(screen_rect.min)
            .show(ctx, |ui| {
                ui.set_min_size(screen_rect.size());
                ui.set_max_size(screen_rect.size());

                let full_rect = screen_rect;

                ui.painter().rect_filled(
                    full_rect,
                    Rounding::same(WINDOW_RADIUS),
                    LAVENDER_CANVAS,
                );

                let sidebar_w = 282.0;
                let sidebar_rect = Rect::from_min_max(
                    full_rect.min,
                    Pos2::new(full_rect.min.x + sidebar_w, full_rect.max.y),
                );
                let main_rect = Rect::from_min_max(
                    Pos2::new(full_rect.min.x + sidebar_w, full_rect.min.y),
                    full_rect.max,
                );

                let mut side_ui = ui.new_child(
                    UiBuilder::new()
                        .max_rect(sidebar_rect)
                        .layout(egui::Layout::top_down(egui::Align::LEFT)),
                );
                render_sidebar(self, ctx, &mut side_ui);

                let mut main_ui = ui.new_child(
                    UiBuilder::new()
                        .max_rect(main_rect)
                        .layout(egui::Layout::top_down(egui::Align::LEFT)),
                );
                render_launcher_top_bar(self, ctx, &prefs, &mut main_ui);

                let content_rect = Rect::from_min_max(
                    Pos2::new(main_rect.min.x + 28.0, main_rect.min.y + 64.0),
                    Pos2::new(main_rect.max.x - 28.0, full_rect.max.y - 60.0),
                );
                let mut content_ui = main_ui.new_child(
                    UiBuilder::new()
                        .max_rect(content_rect)
                        .layout(egui::Layout::top_down(egui::Align::LEFT)),
                );
                render_main_content(self, ctx, &mut prefs, &mut content_ui);

                // Cancel & Continue buttons on the bottom right aligned with the sidebar footer
                let footer_y = full_rect.max.y - 46.0;
                let p = ui.painter();

                let btn_h = 36.0;
                let next_w = 126.0;
                let cancel_w = 118.0;
                let gap = 10.0;
                let right_edge = main_rect.max.x - 28.0;
                let next_rect = Rect::from_min_size(
                    Pos2::new(right_edge - next_w, footer_y - 2.0),
                    Vec2::new(next_w, btn_h),
                );
                let cancel_rect = Rect::from_min_size(
                    Pos2::new(next_rect.min.x - gap - cancel_w, footer_y - 2.0),
                    Vec2::new(cancel_w, btn_h),
                );

                let (next_label, next_enabled) = match self.step {
                    Step::Confirm => ("Continue", true),
                    Step::Building => ("Building...", false),
                    Step::Done => ("Build Again", true),
                    Step::Error(_) => ("Retry Build", true),
                };

                let next_resp =
                    ui.interact(next_rect, Id::new("footer_next_btn"), Sense::click());
                if next_enabled && next_resp.hovered() {
                    ctx.set_cursor_icon(CursorIcon::PointingHand);
                }
                let next_fill = if !next_enabled {
                    PILL_WHITE
                } else if next_resp.hovered() {
                    ACCENT_PLUM_HOVER
                } else {
                    ACCENT_PLUM
                };
                p.rect_filled(next_rect, Rounding::same(PILL_RADIUS), next_fill);
                p.text(
                    next_rect.center(),
                    Align2::CENTER_CENTER,
                    next_label,
                    FontId::proportional(12.5),
                    if next_enabled {
                        Color32::WHITE
                    } else {
                        INK_MUTED
                    },
                );
                if next_enabled && next_resp.clicked() {
                    match self.step {
                        Step::Confirm | Step::Error(_) => self.start_build(),
                        Step::Done => self.step = Step::Confirm,
                        Step::Building => {}
                    }
                }

                let cancel_label = match self.step {
                    Step::Done => "Close installer",
                    _ => "Cancel",
                };
                let cancel_resp =
                    ui.interact(cancel_rect, Id::new("footer_cancel_btn"), Sense::click());
                if cancel_resp.hovered() {
                    ctx.set_cursor_icon(CursorIcon::PointingHand);
                }
                let cancel_fill = if cancel_resp.hovered() {
                    BTN_SECONDARY_HOVER
                } else {
                    BTN_SECONDARY_BG
                };
                p.rect_filled(cancel_rect, Rounding::same(PILL_RADIUS), cancel_fill);
                p.text(
                    cancel_rect.center(),
                    Align2::CENTER_CENTER,
                    cancel_label,
                    FontId::proportional(12.5),
                    INK_PRIMARY,
                );
                if cancel_resp.clicked() {
                    std::process::exit(0);
                }
            });

        ctx.data_mut(|d| d.insert_temp(Id::new("ui_prefs"), prefs));
    }
}

fn draw_dot_matrix_logo(p: &egui::Painter, rect: Rect) {
    let cols = 3;
    let rows = 3;
    let step_x = rect.width() / (cols as f32 + 1.0);
    let step_y = rect.height() / (rows as f32 + 1.0);
    let r = (step_x.min(step_y) * 0.34).max(1.6);

    for row in 0..rows {
        for col in 0..cols {
            let cx = rect.min.x + step_x * (col as f32 + 1.0);
            let cy = rect.min.y + step_y * (row as f32 + 1.0);
            let center = Pos2::new(cx, cy);

            let col_fill = match (row, col) {
                (0, 2) => Color32::from_rgb(232, 121, 160),
                (1, 1) => Color32::from_rgb(139, 92, 246),
                (2, 0) => Color32::from_rgb(99, 102, 241),
                (0, 1) => Color32::from_rgba_unmultiplied(107, 82, 148, 110),
                _ => ACCENT_PLUM,
            };
            p.circle_filled(center, r, col_fill);
        }
    }
}

fn render_launcher_top_bar(
    app: &WinBuilderApp,
    ctx: &egui::Context,
    prefs: &UiPrefs,
    ui: &mut egui::Ui,
) {
    let bar_rect = Rect::from_min_size(
        Pos2::new(ui.max_rect().min.x + 28.0, ui.max_rect().min.y + 14.0),
        Vec2::new(ui.max_rect().width() - 56.0, 38.0),
    );

    let p = ui.painter();

    p.rect_filled(bar_rect, Rounding::same(19.0), SEARCH_BAR_BG);

    let drag_rect = Rect::from_min_max(
        bar_rect.min,
        Pos2::new(bar_rect.max.x - 82.0, bar_rect.max.y),
    );
    let drag_resp = ui.interact(drag_rect, Id::new("titlebar_drag"), Sense::drag());
    if drag_resp.drag_started() {
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }

    let logo_center = Pos2::new(bar_rect.min.x + 20.0, bar_rect.center().y);
    p.circle_filled(logo_center, 13.0, PILL_WHITE);
    let logo_rect = Rect::from_center_size(logo_center, Vec2::new(18.0, 18.0));
    draw_dot_matrix_logo(p, logo_rect);

    let now = ctx.input(|i| i.time);
    let subtitle = match app.step {
        Step::Confirm => "GBOS X86 Windows Builder  •  gbOS86 Ready".to_owned(),
        Step::Building => {
            let elapsed = prefs
                .build_started_at
                .map(|t| (now - t).max(0.0) as u64)
                .unwrap_or(0);
            format!(
                "GBOS X86 Windows Builder  •  Step {}/7  ({}s elapsed)",
                app.current_step_num.max(1),
                elapsed
            )
        }
        Step::Done => "GBOS X86 Windows Builder  •  Completed".to_owned(),
        Step::Error(_) => "GBOS X86 Windows Builder  •  Attention Needed".to_owned(),
    };

    p.text(
        Pos2::new(bar_rect.min.x + 41.0, bar_rect.center().y),
        Align2::LEFT_CENTER,
        subtitle,
        FontId::proportional(12.5),
        INK_SECONDARY,
    );

    let min_center = Pos2::new(bar_rect.max.x - 54.0, bar_rect.center().y);
    let min_rect = Rect::from_center_size(min_center, Vec2::new(26.0, 26.0));
    let min_resp = ui.interact(min_rect, Id::new("win_minimize"), Sense::click());
    let min_hover_t = ctx.animate_bool_with_time(min_resp.id, min_resp.hovered(), 0.14);
    if min_hover_t > 0.01 {
        let alpha = (min_hover_t * 255.0) as u8;
        p.circle_filled(
            min_center,
            13.0,
            Color32::from_rgba_unmultiplied(255, 255, 255, alpha),
        );
    }
    p.line_segment(
        [
            Pos2::new(min_center.x - 4.5, min_center.y),
            Pos2::new(min_center.x + 4.5, min_center.y),
        ],
        Stroke::new(1.4_f32, INK_PRIMARY),
    );
    if min_resp.hovered() {
        ctx.set_cursor_icon(CursorIcon::PointingHand);
    }
    if min_resp.clicked() {
        ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
    }

    let close_center = Pos2::new(bar_rect.max.x - 22.0, bar_rect.center().y);
    let close_rect = Rect::from_center_size(close_center, Vec2::new(26.0, 26.0));
    let close_resp = ui.interact(close_rect, Id::new("win_close"), Sense::click());
    let close_hover_t = ctx.animate_bool_with_time(close_resp.id, close_resp.hovered(), 0.14);
    if close_hover_t > 0.01 {
        let alpha = (close_hover_t * 255.0) as u8;
        p.circle_filled(
            close_center,
            13.0,
            Color32::from_rgba_unmultiplied(225, 29, 72, alpha),
        );
    }
    let close_fg = if close_hover_t > 0.5 {
        Color32::WHITE
    } else {
        INK_PRIMARY
    };
    p.line_segment(
        [
            Pos2::new(close_center.x - 4.2, close_center.y - 4.2),
            Pos2::new(close_center.x + 4.2, close_center.y + 4.2),
        ],
        Stroke::new(1.4_f32, close_fg),
    );
    p.line_segment(
        [
            Pos2::new(close_center.x + 4.2, close_center.y - 4.2),
            Pos2::new(close_center.x - 4.2, close_center.y + 4.2),
        ],
        Stroke::new(1.4_f32, close_fg),
    );
    if close_resp.hovered() {
        ctx.set_cursor_icon(CursorIcon::PointingHand);
    }
    if close_resp.clicked() {
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }
}

fn draw_vertical_gradient_card(
    p: &egui::Painter,
    rect: Rect,
    radius: f32,
    top: Color32,
    bottom: Color32,
) {
    let h = rect.height();
    if h <= 0.0 {
        return;
    }

    let mid_y = rect.center().y;
    let top_half = Rect::from_min_max(rect.min, Pos2::new(rect.max.x, mid_y + radius));
    let bot_half = Rect::from_min_max(Pos2::new(rect.min.x, mid_y - radius), rect.max);

    p.rect_filled(
        top_half,
        Rounding {
            nw: radius,
            ne: radius,
            sw: 0.0,
            se: 0.0,
        },
        top,
    );
    p.rect_filled(
        bot_half,
        Rounding {
            nw: 0.0,
            ne: 0.0,
            sw: radius,
            se: radius,
        },
        bottom,
    );

    let r = radius.max(0.0);
    let mut mesh = egui::Mesh::default();
    let steps = 64usize;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let smooth_t = t * t * (3.0 - 2.0 * t);
        let y = rect.min.y + h * t;

        let dy_top = y - rect.min.y;
        let dy_bot = rect.max.y - y;
        let inset_x = if dy_top < r {
            let d = r - dy_top;
            r - (r * r - d * d).max(0.0).sqrt()
        } else if dy_bot < r {
            let d = r - dy_bot;
            r - (r * r - d * d).max(0.0).sqrt()
        } else {
            0.0
        };

        let col = Color32::from_rgb(
            (top.r() as f32 + (bottom.r() as f32 - top.r() as f32) * smooth_t) as u8,
            (top.g() as f32 + (bottom.g() as f32 - top.g() as f32) * smooth_t) as u8,
            (top.b() as f32 + (bottom.b() as f32 - top.b() as f32) * smooth_t) as u8,
        );
        mesh.colored_vertex(Pos2::new(rect.min.x + inset_x, y), col);
        mesh.colored_vertex(Pos2::new(rect.max.x - inset_x, y), col);
    }

    for i in 0..steps {
        let idx = (i * 2) as u32;
        mesh.add_triangle(idx, idx + 1, idx + 2);
        mesh.add_triangle(idx + 1, idx + 3, idx + 2);
    }

    p.add(egui::Shape::mesh(mesh));
}

fn render_sidebar(app: &WinBuilderApp, ctx: &egui::Context, ui: &mut egui::Ui) {
    let full_rect = ui.max_rect();
    let p = ui.painter();

    let card_rect = full_rect.shrink2(Vec2::new(12.0, 12.0));
    draw_vertical_gradient_card(
        p,
        card_rect,
        SIDEBAR_RADIUS,
        SIDEBAR_LAV_TOP,
        SIDEBAR_LAV_BOT,
    );

    let drag_resp = ui.interact(full_rect, Id::new("sidebar_drag"), Sense::drag());
    if drag_resp.drag_started() {
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }

    ui.add_space(28.0);

    ui.horizontal(|ui| {
        ui.add_space(28.0);
        ui.label(
            RichText::new("Build Pipeline")
                .font(FontId::proportional(13.0))
                .strong()
                .color(INK_SECONDARY),
        );
    });
    ui.add_space(10.0);

    let active_idx: usize = match app.step {
        Step::Confirm => 0,
        Step::Building => match app.current_step_num {
            0 | 1 => 1,
            2 | 3 => 2,
            4 => 3,
            5 | 6 => 4,
            _ => 5,
        },
        Step::Done => 6,
        Step::Error(_) => 4,
    };

    let steps = [
        ("Build Setup", "Verify overlay files and output path"),
        ("Sync Repo & Overlay", "Pull upstream repo & inject custom files"),
        ("Download Payloads", "Fetch recovery, r7 modules, firmware & APKs"),
        ("Unpack & Stage", "Extract archives and prepare USB tree"),
        ("Building Image", "Pack super.img & format GPT/FAT32 image"),
        ("Build Complete", "Verify output .img integrity"),
        ("Flashing Guide", "Ready to write to USB drive"),
    ];

    let time = ctx.input(|i| i.time);
    let pulse = ((time * 3.5).sin() * 0.5 + 0.5) as f32;

    for (idx, (label, tip)) in steps.iter().enumerate() {
        let row_rect = Rect::from_min_size(
            Pos2::new(card_rect.min.x + 14.0, ui.cursor().min.y),
            Vec2::new(card_rect.width() - 28.0, 38.0),
        );
        let row_resp = ui.interact(row_rect, Id::new(("side_step", idx)), Sense::hover());
        let hover_t = ctx.animate_bool_with_time(row_resp.id, row_resp.hovered(), 0.16);

        let p = ui.painter();

        let row_fill = if idx == active_idx {
            PILL_WHITE
        } else if idx < active_idx {
            Color32::from_rgba_unmultiplied(255, 255, 255, (150.0 + hover_t * 50.0) as u8)
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, (85.0 + hover_t * 60.0) as u8)
        };

        p.rect_filled(row_rect, Rounding::same(19.0), row_fill);

        let center = Pos2::new(row_rect.min.x + 20.0, row_rect.center().y);

        if idx < active_idx {
            p.circle_filled(center, 10.0, OK_BG);
            p.line_segment(
                [
                    Pos2::new(center.x - 4.0, center.y + 0.5),
                    Pos2::new(center.x - 1.0, center.y + 3.5),
                ],
                Stroke::new(1.7_f32, OK_FG),
            );
            p.line_segment(
                [
                    Pos2::new(center.x - 1.0, center.y + 3.5),
                    Pos2::new(center.x + 4.5, center.y - 3.0),
                ],
                Stroke::new(1.7_f32, OK_FG),
            );
        } else if idx == active_idx {
            if matches!(app.step, Step::Building) {
                let halo_r = 10.5 + pulse * 4.0;
                let halo_alpha = ((1.0 - pulse) * 85.0) as u8;
                p.circle_filled(
                    center,
                    halo_r,
                    Color32::from_rgba_unmultiplied(107, 82, 148, halo_alpha),
                );
            }
            p.circle_filled(center, 10.0, ACCENT_PLUM);
            p.circle_filled(center, 3.4, Color32::WHITE);
        } else {
            p.circle_filled(center, 10.0, SEARCH_BAR_BG);
            p.circle_filled(center, 2.3, INK_MUTED);
        }

        let text_x = center.x + 16.0 + hover_t * 2.5;
        let font = if idx == active_idx {
            FontId::proportional(13.5)
        } else {
            FontId::proportional(13.0)
        };
        let text_col = if idx == active_idx {
            INK_PRIMARY
        } else if idx < active_idx {
            INK_SECONDARY
        } else {
            Color32::from_rgb(88, 76, 112)
        };
        p.text(
            Pos2::new(text_x, row_rect.center().y),
            Align2::LEFT_CENTER,
            *label,
            font,
            text_col,
        );

        row_resp.on_hover_text(*tip);
        ui.advance_cursor_after_rect(row_rect);
        ui.add_space(7.0);
    }

    // Place @MrGetAccess right above "I need help" in the sidebar
    let help_y = card_rect.max.y - 46.0;
    let handle_rect = Rect::from_min_size(
        Pos2::new(card_rect.min.x + 18.0, help_y - 26.0),
        Vec2::new(124.0, 20.0),
    );
    let handle_resp = ui.interact(handle_rect, Id::new("sidebar_github_link"), Sense::click());
    if handle_resp.hovered() {
        ctx.set_cursor_icon(CursorIcon::PointingHand);
    }
    if handle_resp.clicked() {
        ctx.open_url(egui::OpenUrl::new_tab("https://github.com/MrGetAccess"));
    }

    let p = ui.painter();
    p.text(
        Pos2::new(handle_rect.min.x, handle_rect.center().y),
        Align2::LEFT_CENTER,
        "@MrGetAccess",
        FontId::proportional(12.0),
        if handle_resp.hovered() {
            ACCENT_PLUM
        } else {
            INK_SECONDARY
        },
    );

    let help_rect = Rect::from_min_size(
        Pos2::new(card_rect.min.x + 14.0, help_y),
        Vec2::new(136.0, 32.0),
    );
    let help_resp = ui.interact(help_rect, Id::new("help_btn"), Sense::click());
    let help_hover = ctx.animate_bool_with_time(help_resp.id, help_resp.hovered(), 0.15);
    let help_bg = if help_hover > 0.01 {
        PILL_WHITE
    } else {
        PILL_TRANSLUCENT
    };

    p.rect_filled(help_rect, Rounding::same(16.0), help_bg);

    let icon_c = Pos2::new(help_rect.min.x + 16.0, help_rect.center().y);
    p.circle_filled(icon_c, 8.5, ACCENT_PLUM);
    p.circle_filled(Pos2::new(icon_c.x, icon_c.y - 3.0), 1.2, Color32::WHITE);
    p.circle_filled(Pos2::new(icon_c.x, icon_c.y), 1.2, Color32::WHITE);
    p.circle_filled(Pos2::new(icon_c.x, icon_c.y + 3.0), 1.2, Color32::WHITE);

    p.text(
        Pos2::new(icon_c.x + 14.0, help_rect.center().y),
        Align2::LEFT_CENTER,
        "I need help",
        FontId::proportional(12.5),
        INK_PRIMARY,
    );

    if help_resp.hovered() {
        ctx.set_cursor_icon(CursorIcon::PointingHand);
    }
    if help_resp.clicked() {
        let _ = std::process::Command::new("cmd")
            .args([
                "/C",
                "start",
                "https://github.com/MrGetAccess/gbos86-winbuilder/issues",
            ])
            .spawn();
    }
}

fn render_main_content(
    app: &mut WinBuilderApp,
    ctx: &egui::Context,
    prefs: &mut UiPrefs,
    ui: &mut egui::Ui,
) {
    ui.add_space(4.0);

    let (heading, target_fraction) = match &app.step {
        Step::Confirm => ("Welcome to GBOS X86 Windows Builder", 0.14_f32),
        Step::Building => (
            "Building gbOS86 USB image",
            (app.current_step_num as f32 / 7.0).clamp(0.18, 0.95),
        ),
        Step::Done => ("gbOS86 image build completed", 1.0_f32),
        Step::Error(_) => ("Build interrupted with an error", 0.55_f32),
    };

    let smooth_fraction =
        ctx.animate_value_with_time(Id::new("smooth_progress_bar"), target_fraction, 0.35);

    ui.label(
        RichText::new(heading)
            .font(FontId::proportional(19.5))
            .strong()
            .color(INK_PRIMARY),
    );
    ui.add_space(10.0);

    draw_curved_progress_bar(ui, smooth_fraction, matches!(app.step, Step::Error(_)));
    ui.add_space(14.0);

    match &app.step {
        Step::Confirm => {
            let (overlay_ok, overlay_msg) = check_overlay_status();

            ui.label(
                RichText::new(
                    "Pulls upstream gbOS86 (r7 modules), injects your custom libhoudini.so, hook.sh, and Wi-Fi firmware, and packs a bootable GPT + FAT32 USB image.",
                )
                .font(FontId::proportional(12.5))
                .color(INK_SECONDARY),
            );
            ui.add_space(12.0);

            let (badge_bg, badge_border, badge_fg) = if overlay_ok {
                (OK_BG, OK_BORDER, OK_FG)
            } else {
                (ERR_BG, ERR_BORDER, ERR_FG)
            };

            egui::Frame::none()
                .fill(badge_bg)
                .stroke(Stroke::new(1.0_f32, badge_border))
                .rounding(Rounding::same(PILL_RADIUS))
                .inner_margin(Vec2::new(14.0, 8.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (dot_rect, _) =
                            ui.allocate_exact_size(Vec2::new(10.0, 14.0), Sense::hover());
                        ui.painter()
                            .circle_filled(dot_rect.center(), 4.2, badge_fg);
                        ui.label(
                            RichText::new(&overlay_msg)
                                .font(FontId::proportional(12.0))
                                .strong()
                                .color(badge_fg),
                        );
                    });
                });

            ui.add_space(12.0);

            egui::Frame::none()
                .fill(PILL_WHITE)
                .rounding(Rounding::same(CARD_RADIUS))
                .inner_margin(Vec2::new(16.0, 11.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new("OUTPUT & CACHE DIRECTORY")
                            .font(FontId::proportional(10.5))
                            .strong()
                            .color(INK_MUTED),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(app.output_dir.display().to_string())
                            .monospace()
                            .size(12.0)
                            .color(INK_PRIMARY),
                    );
                    ui.add_space(4.0);
                    if plum_underlined_link(ctx, ui, "Change output & cache directory").clicked() {
                        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                            app.output_dir = folder;
                        }
                    }
                });

            ui.add_space(11.0);

            egui::Frame::none()
                .fill(CARD_TINT)
                .rounding(Rounding::same(CARD_RADIUS))
                .inner_margin(Vec2::new(16.0, 11.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (d_rect, _) =
                            ui.allocate_exact_size(Vec2::new(10.0, 14.0), Sense::hover());
                        ui.painter()
                            .circle_filled(d_rect.center(), 3.4, ACCENT_PLUM);
                        ui.label(
                            RichText::new("OPTIONS")
                                .font(FontId::proportional(10.5))
                                .strong()
                                .color(INK_PRIMARY),
                        );
                    });
                    ui.add_space(4.0);
                    ui.checkbox(
                        &mut prefs.show_logs_continuously,
                        RichText::new("Show live activity logs continuously during build")
                            .size(12.0)
                            .color(INK_PRIMARY),
                    );
                    ui.add_space(2.0);
                    ui.checkbox(
                        &mut app.delete_cache_after_build,
                        RichText::new(
                            "Delete gbos86-cache folder after build completes (frees ~15 GB, requires re-download next time)",
                        )
                        .size(12.0)
                        .color(INK_PRIMARY),
                    );
                });
        }

        Step::Building => {
            let now = ctx.input(|i| i.time);
            let pulse = ((now * 4.0).sin() * 0.5 + 0.5) as f32;

            egui::Frame::none()
                .fill(PILL_WHITE)
                .rounding(Rounding::same(PILL_RADIUS))
                .inner_margin(Vec2::new(14.0, 9.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.add_space(6.0);
                        let (dot_r, _) =
                            ui.allocate_exact_size(Vec2::new(10.0, 14.0), Sense::hover());
                        let alpha = (130.0 + pulse * 125.0) as u8;
                        ui.painter().circle_filled(
                            dot_r.center(),
                            4.0,
                            Color32::from_rgba_unmultiplied(46, 111, 68, alpha),
                        );
                        ui.label(
                            RichText::new(&app.current_status)
                                .font(FontId::proportional(12.5))
                                .strong()
                                .color(INK_PRIMARY),
                        );
                    });
                });

            ui.add_space(8.0);

            ui.horizontal(|ui| {
                ui.checkbox(
                    &mut prefs.show_logs_continuously,
                    RichText::new(format!("Live log stream ({} lines)", app.status_log.len()))
                        .size(11.5)
                        .color(INK_SECONDARY),
                );
                ui.add_space(12.0);
                render_copy_log_button(app, ctx, prefs, ui);
            });

            ui.add_space(8.0);

            if prefs.show_logs_continuously {
                render_log_console(app, ctx, prefs, ui, 200.0, true);
            } else {
                ui.label(
                    RichText::new(
                        "Live log view is paused. Enable 'Live log stream' above to watch progress.",
                    )
                    .size(12.0)
                    .color(INK_SECONDARY),
                );
            }
        }

        Step::Done => {
            ui.label(
                RichText::new(
                    "Your bootable gbOS86 USB installer image has been generated with your custom patches and updater APK.",
                )
                .font(FontId::proportional(12.5))
                .color(INK_SECONDARY),
            );
            ui.add_space(8.0);

            if let Some(img) = &app.finished_image {
                egui::Frame::none()
                    .fill(OK_BG)
                    .stroke(Stroke::new(1.0_f32, OK_BORDER))
                    .rounding(Rounding::same(PILL_RADIUS))
                    .inner_margin(Vec2::new(14.0, 8.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (d_rect, _) =
                                ui.allocate_exact_size(Vec2::new(10.0, 16.0), Sense::hover());
                            ui.painter().circle_filled(d_rect.center(), 4.2, OK_FG);
                            ui.label(
                                RichText::new(format!("Image: {}", img.display()))
                                    .font(FontId::proportional(12.0))
                                    .strong()
                                    .color(OK_FG),
                            );
                        });
                    });
            }
            ui.add_space(8.0);

            ui.horizontal(|ui| {
                if plum_underlined_link(ctx, ui, "Open output folder").clicked() {
                    let _ = std::process::Command::new("explorer")
                        .arg(&app.output_dir)
                        .spawn();
                }
                ui.add_space(14.0);
                render_copy_log_button(app, ctx, prefs, ui);

                let cache_dir = app.output_dir.join("gbos86-cache");
                if cache_dir.exists() {
                    ui.add_space(10.0);
                    let del_btn = egui::Button::new(
                        RichText::new("Delete cache (~15 GB)")
                            .size(11.5)
                            .strong()
                            .color(ERR_FG),
                    )
                    .fill(ERR_BG)
                    .stroke(Stroke::new(1.0_f32, ERR_BORDER))
                    .rounding(Rounding::same(14.0));

                    let del_resp = ui.add_sized([148.0, 26.0], del_btn);
                    if del_resp.hovered() {
                        ctx.set_cursor_icon(CursorIcon::PointingHand);
                    }
                    if del_resp.clicked() {
                        match fs::remove_dir_all(&cache_dir) {
                            Ok(_) => app
                                .status_log
                                .push("Deleted gbos86-cache folder.".into()),
                            Err(e) => app
                                .status_log
                                .push(format!("Failed to delete gbos86-cache: {e}")),
                        }
                    }
                }
            });

            ui.add_space(10.0);
            if prefs.show_logs_continuously && !app.status_log.is_empty() {
                render_log_console(app, ctx, prefs, ui, 140.0, false);
            }
        }

        Step::Error(err) => {
            let err_msg = err.clone();
            ui.horizontal(|ui| {
                let (d_rect, _) = ui.allocate_exact_size(Vec2::new(10.0, 16.0), Sense::hover());
                ui.painter().circle_filled(d_rect.center(), 4.2, ERR_FG);
                ui.label(
                    RichText::new("Build failed. Full log (before & after error) is ready to copy:")
                        .font(FontId::proportional(12.0))
                        .color(ERR_FG),
                );
                ui.add_space(8.0);
                render_copy_log_button(app, ctx, prefs, ui);
            });
            ui.add_space(8.0);

            egui::Frame::none()
                .fill(ERR_BG)
                .stroke(Stroke::new(1.0_f32, ERR_BORDER))
                .rounding(Rounding::same(CARD_RADIUS))
                .inner_margin(Vec2::new(14.0, 10.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(&err_msg)
                            .monospace()
                            .size(11.5)
                            .color(ERR_FG),
                    );
                });

            ui.add_space(8.0);
            render_log_console(app, ctx, prefs, ui, 130.0, false);
        }
    }
}

fn render_copy_log_button(
    app: &WinBuilderApp,
    ctx: &egui::Context,
    prefs: &mut UiPrefs,
    ui: &mut egui::Ui,
) {
    let now = ctx.input(|i| i.time);
    let recently_copied = now < prefs.copied_feedback_until;
    let label = if recently_copied {
        "• Copied!"
    } else {
        "Copy Full Log"
    };

    let btn = egui::Button::new(
        RichText::new(label)
            .size(11.5)
            .strong()
            .color(if recently_copied { OK_FG } else { ACCENT_PLUM }),
    )
    .fill(if recently_copied { OK_BG } else { PILL_WHITE })
    .stroke(Stroke::new(
        1.0_f32,
        if recently_copied {
            OK_BORDER
        } else {
            ACCENT_SOFT
        },
    ))
    .rounding(Rounding::same(14.0));

    let resp = ui.add_sized([108.0, 26.0], btn);
    if resp.hovered() {
        ctx.set_cursor_icon(CursorIcon::PointingHand);
    }
    if resp.clicked() {
        let mut full_text = app.status_log.join("\n");
        if let Step::Error(err) = &app.step {
            if !full_text.contains(err) {
                full_text.push_str(&format!("\n[ERROR] {}", err));
            }
        }
        if full_text.is_empty() {
            full_text = app.current_status.clone();
        }
        ctx.copy_text(full_text);
        prefs.copied_feedback_until = now + 2.0;
    }
}

fn render_log_console(
    app: &WinBuilderApp,
    ctx: &egui::Context,
    prefs: &mut UiPrefs,
    ui: &mut egui::Ui,
    max_h: f32,
    is_building: bool,
) {
    let now = ctx.input(|i| i.time);
    let total_lines = app.status_log.len();

    egui::Frame::none()
        .fill(PILL_WHITE)
        .rounding(Rounding::same(CARD_RADIUS))
        .inner_margin(Vec2::new(14.0, 10.0))
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .max_height(max_h)
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());

                    if app.status_log.is_empty() {
                        ui.label(
                            RichText::new("Waiting for build worker output...")
                                .monospace()
                                .size(11.0)
                                .color(INK_MUTED),
                        );
                    }

                    for (idx, line) in app.status_log.iter().enumerate() {
                        let is_latest = is_building && idx + 1 == total_lines;
                        let col = if line.starts_with("[ERROR]") {
                            ERR_FG
                        } else if line.starts_with("[Step ") {
                            ACCENT_PLUM
                        } else if line.starts_with("Downloading ") {
                            Color32::from_rgb(79, 70, 229)
                        } else if line.starts_with("Applied custom overlay")
                            || line.starts_with("[DONE]")
                        {
                            OK_FG
                        } else {
                            INK_PRIMARY
                        };

                        let line_copied = prefs
                            .copied_line_feedback
                            .map(|(i, t)| i == idx && now < t)
                            .unwrap_or(false);

                        let display_text = if line_copied {
                            format!("• [Copied] {}", line)
                        } else if is_latest {
                            let dots = match ((now * 3.0) as usize) % 4 {
                                0 => "",
                                1 => ".",
                                2 => "..",
                                _ => "...",
                            };
                            format!("▶ {}{}", line, dots)
                        } else {
                            line.clone()
                        };

                        let resp = ui.add(
                            egui::Label::new(
                                RichText::new(display_text)
                                    .monospace()
                                    .size(11.0)
                                    .color(if line_copied { OK_FG } else { col }),
                            )
                            .sense(Sense::click()),
                        );
                        if resp.hovered() {
                            ctx.set_cursor_icon(CursorIcon::PointingHand);
                            ui.painter().rect_filled(
                                resp.rect.expand2(Vec2::new(4.0, 1.5)),
                                Rounding::same(8.0),
                                Color32::from_rgba_unmultiplied(107, 82, 148, 22),
                            );
                        }
                        if resp.clicked() {
                            ctx.copy_text(line.clone());
                            prefs.copied_line_feedback = Some((idx, now + 1.5));
                        }
                        resp.on_hover_text("Click to copy this log line");
                    }
                });
        });
}

fn draw_curved_progress_bar(ui: &mut egui::Ui, fraction: f32, is_error: bool) {
    let width = ui.available_width();
    let height = 11.0;
    let radius = height * 0.5;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let p = ui.painter();

    let fill_col = if is_error { ERR_FG } else { ACCENT_PLUM };
    let track_bg = SEARCH_BAR_BG;

    p.rect_filled(rect, Rounding::same(radius), track_bg);

    let f = fraction.clamp(0.0, 1.0);
    if f > 0.01 {
        let fill_w = (width * f).max(height);
        let fill_rect = Rect::from_min_size(rect.min, Vec2::new(fill_w, height));
        p.rect_filled(fill_rect, Rounding::same(radius), fill_col);
    }
}

fn plum_underlined_link(ctx: &egui::Context, ui: &mut egui::Ui, label: &str) -> egui::Response {
    let text = RichText::new(label)
        .font(FontId::proportional(12.0))
        .color(ACCENT_PLUM)
        .underline();
    let resp = ui.add(egui::Label::new(text).sense(Sense::click()));
    if resp.hovered() {
        ctx.set_cursor_icon(CursorIcon::PointingHand);
    }
    resp
}
