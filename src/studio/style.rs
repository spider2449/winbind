use std::path::PathBuf;

use eframe::egui::*;
use winbind_skin::platinum;

pub(super) const BACKGROUND: Color32 = swatch(platinum::DESKTOP);
pub(super) const SURFACE: Color32 = swatch(platinum::FACE);
pub(super) const CONTROL: Color32 = swatch(platinum::CONTROL);
pub(super) const LINE: Color32 = swatch(platinum::SHADOW);
pub(super) const TEXT: Color32 = swatch(platinum::INK);
pub(super) const MUTED: Color32 = swatch(platinum::MUTED);
pub(super) const BRAND: Color32 = swatch(platinum::ACCENT);
pub(super) const SELECTED: Color32 = swatch(platinum::SELECTION);
pub(super) const HIGHLIGHT: Color32 = swatch(platinum::HIGHLIGHT);
pub(super) const ERROR: Color32 = Color32::from_rgb(139, 31, 51);

pub(super) const fn swatch([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}

pub(super) fn configure(ctx: &Context) {
    ctx.set_theme(Theme::Light);
    ctx.send_viewport_cmd(ViewportCommand::SetTheme(SystemTheme::Light));
    let mut fonts = FontDefinitions::default();
    if let Some(path) = std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .map(|path| path.join("Fonts"))
    {
        for filename in ["msjh.ttc", "msjh.ttf", "mingliu.ttc", "msyh.ttc"] {
            if let Ok(data) = std::fs::read(path.join(filename)) {
                fonts
                    .font_data
                    .insert("cjk".into(), FontData::from_owned(data).into());
                fonts
                    .families
                    .entry(FontFamily::Proportional)
                    .or_default()
                    .push("cjk".into());
                break;
            }
        }
    }
    ctx.set_fonts(fonts);
    let mut style = (*ctx.style()).clone();
    style.visuals = Visuals::light();
    style.visuals.weak_text_color = Some(MUTED);
    style.visuals.panel_fill = SURFACE;
    style.visuals.window_fill = SURFACE;
    style.visuals.extreme_bg_color = HIGHLIGHT;
    style.visuals.faint_bg_color = CONTROL;
    style.visuals.window_corner_radius = 0.into();
    style.visuals.menu_corner_radius = 0.into();
    style.visuals.window_stroke = Stroke::new(1.0_f32, LINE);
    style.visuals.error_fg_color = ERROR;
    style.visuals.selection.bg_fill = SELECTED;
    style.visuals.selection.stroke = Stroke::new(1.0_f32, BRAND);
    let widgets = &mut style.visuals.widgets;
    for (visuals, fill, edge) in [
        (&mut widgets.noninteractive, SURFACE, LINE),
        (&mut widgets.inactive, CONTROL, LINE),
        (&mut widgets.hovered, HIGHLIGHT, BRAND),
        (&mut widgets.active, SELECTED, BRAND),
        (&mut widgets.open, SELECTED, BRAND),
    ] {
        visuals.bg_fill = fill;
        visuals.weak_bg_fill = fill;
        visuals.bg_stroke = Stroke::new(1.0_f32, edge);
        visuals.fg_stroke.color = TEXT;
        visuals.corner_radius = 2.into();
        visuals.expansion = 0.0;
    }
    style.spacing.item_spacing = vec2(8.0, 9.0);
    style.spacing.button_padding = vec2(9.0, 5.0);
    style.spacing.interact_size.y = 27.0;
    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(15.0));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::proportional(14.0));
    style
        .text_styles
        .insert(TextStyle::Heading, FontId::proportional(19.0));
    ctx.set_style_of(Theme::Light, style);
}

pub(super) fn window_title(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
    let (focused, maximized) = ui.input(|input| {
        let viewport = input.viewport();
        (
            viewport.focused.unwrap_or(true),
            viewport.maximized.unwrap_or(false),
        )
    });
    let controls = 72.0;
    let caption = Rect::from_min_max(
        rect.min + vec2(controls, 1.0),
        rect.max - vec2(controls, 1.0),
    );
    let drag = ui.interact(
        caption,
        ui.id().with("drag_window"),
        Sense::click_and_drag(),
    );
    if drag.double_clicked() {
        ui.ctx()
            .send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    } else if drag.drag_started() {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
    paint_title_band(ui.painter(), rect, caption, "WinBind", focused);
    for (x, glyph, description, command) in [
        (rect.left() + 17.0, "×", "關閉", ViewportCommand::Close),
        (
            rect.right() - 41.0,
            "−",
            "最小化",
            ViewportCommand::Minimized(true),
        ),
        (
            rect.right() - 17.0,
            if maximized { "❐" } else { "□" },
            if maximized { "還原" } else { "最大化" },
            ViewportCommand::Maximized(!maximized),
        ),
    ] {
        let button = Rect::from_center_size(pos2(x, rect.center().y), Vec2::splat(18.0));
        let response = ui.interact(button, ui.id().with(description), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, description));
        let fill = if response.is_pointer_button_down_on() {
            SELECTED
        } else if response.hovered() {
            HIGHLIGHT
        } else {
            CONTROL
        };
        title_button(ui.painter(), button, glyph, fill);
        if response.has_focus() {
            ui.painter().rect_stroke(
                button.expand(1.0),
                0,
                Stroke::new(1.0_f32, BRAND),
                StrokeKind::Inside,
            );
        }
        if response.on_hover_text(description).clicked() {
            ui.ctx().send_viewport_cmd(command);
        }
    }
}

pub(super) fn paint_title_band(
    painter: &Painter,
    rect: Rect,
    lane: Rect,
    title: &str,
    active: bool,
) {
    bevel(painter, rect, if active { SURFACE } else { CONTROL });
    let label = painter.layout_no_wrap(
        title.into(),
        FontId::proportional(14.0),
        if active { TEXT } else { MUTED },
    );
    let position = rect.center() - label.size() / 2.0;
    if active {
        for y in [-6.0, -2.0, 2.0, 6.0] {
            let start = lane.left() + 2.0;
            let end = lane.right() - 2.0;
            for (left, right) in [
                (start, position.x - 9.0),
                (position.x + label.size().x + 9.0, end),
            ] {
                if left < right {
                    painter.hline(
                        left..=right,
                        rect.center().y + y,
                        Stroke::new(1.0_f32, LINE),
                    );
                    painter.hline(
                        left..=right,
                        rect.center().y + y + 1.0,
                        Stroke::new(1.0_f32, HIGHLIGHT),
                    );
                }
            }
        }
    }
    painter.galley(position, label, TEXT);
}

pub(super) fn title_button(painter: &Painter, rect: Rect, glyph: &str, fill: Color32) {
    bevel(painter, rect, fill);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        glyph,
        FontId::proportional(13.0),
        TEXT,
    );
}

pub(super) fn card() -> Frame {
    Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0_f32, LINE))
        .shadow(Shadow {
            offset: [2, 2],
            color: Color32::from_black_alpha(75),
            ..Default::default()
        })
        .inner_margin(5)
}

pub(super) fn panel<R>(ui: &mut Ui, title: &str, body: impl FnOnce(&mut Ui) -> R) -> R {
    card()
        .show(ui, |ui| {
            let (rect, response) =
                ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
            response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, ui.is_enabled(), title));
            let painter = ui.painter();
            bevel(painter, rect, SELECTED);
            let mut job = text::LayoutJob::simple(
                title.into(),
                FontId::proportional(15.0),
                TEXT,
                (rect.width() - 40.0).max(0.0),
            );
            job.wrap.max_rows = 1;
            let label = painter.layout_job(job);
            if label.elided {
                response.on_hover_text(title);
            }
            let position = rect.center() - label.size() / 2.0;
            for y in [-6.0, -3.0, 0.0, 3.0, 6.0] {
                let y = rect.center().y + y;
                painter.hline(
                    rect.left() + 8.0..=position.x - 12.0,
                    y,
                    Stroke::new(1.0_f32, LINE),
                );
                painter.hline(
                    position.x + label.size().x + 12.0..=rect.right() - 8.0,
                    y,
                    Stroke::new(1.0_f32, LINE),
                );
            }
            painter.galley(position, label, TEXT);
            Frame::new()
                .inner_margin(Margin::symmetric(8, 5))
                .show(ui, body)
                .inner
        })
        .inner
}

pub(super) fn bevel(painter: &Painter, rect: Rect, fill: Color32) {
    painter.rect(
        rect,
        0,
        fill,
        Stroke::new(1.0_f32, LINE),
        StrokeKind::Inside,
    );
    let inner = rect.shrink(1.5);
    let light = Stroke::new(1.0_f32, HIGHLIGHT);
    painter.hline(inner.x_range(), inner.top(), light);
    painter.vline(inner.left(), inner.y_range(), light);
}
