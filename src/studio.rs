use std::{path::PathBuf, sync::Arc, thread};

use eframe::egui::{self, *};
use image::RgbImage;
use winbind_skin::platinum;

use crate::app_studio::AppStudio;
use crate::theme::{self, CustomWallpaper, Draft, Mode, PRESETS, WallpaperPosition};

const BACKGROUND: Color32 = swatch(platinum::DESKTOP);
const SURFACE: Color32 = swatch(platinum::FACE);
const CONTROL: Color32 = swatch(platinum::CONTROL);
const LINE: Color32 = swatch(platinum::SHADOW);
const TEXT: Color32 = swatch(platinum::INK);
const MUTED: Color32 = swatch(platinum::MUTED);
const BRAND: Color32 = swatch(platinum::ACCENT);
const SELECTED: Color32 = swatch(platinum::SELECTION);
const HIGHLIGHT: Color32 = swatch(platinum::HIGHLIGHT);
pub(crate) const ERROR: Color32 = Color32::from_rgb(139, 31, 51);

const fn swatch([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}

pub struct Studio {
    selected: usize,
    draft: Draft,
    textures: Vec<TextureHandle>,
    custom_texture: Option<TextureHandle>,
    apply_job: Option<thread::JoinHandle<theme::Result<()>>>,
    status: Option<(String, bool)>,
    app_studio: AppStudio,
    applications_page: bool,
}

impl Studio {
    pub fn new(ctx: &Context) -> Self {
        configure(ctx);
        let textures = PRESETS
            .iter()
            .map(|preset| texture(ctx, preset.name, &theme::artwork(*preset, 640, 360)))
            .collect();
        Self {
            selected: 0,
            draft: Draft::new(PRESETS[0]),
            textures,
            custom_texture: None,
            apply_job: None,
            status: None,
            app_studio: AppStudio::new(ctx),
            applications_page: false,
        }
    }

    fn finish_apply(&mut self) {
        if self.apply_job.as_ref().is_some_and(|job| job.is_finished()) {
            match self.apply_job.take().unwrap().join() {
                Ok(result) => self.report(result, "已將主題交給 Windows 套用。"),
                Err(_) => {
                    self.status = Some(("產生主題時發生錯誤。".into(), true));
                }
            }
        }
    }

    fn report(&mut self, result: theme::Result<()>, success: &str) {
        self.status = Some(match result {
            Ok(()) => (success.into(), false),
            Err(error) => (error.to_string(), true),
        });
    }

    fn select(&mut self, index: usize) {
        self.selected = index;
        self.draft = Draft::new(PRESETS[index]);
        self.custom_texture = None;
        self.status = None;
    }

    fn import(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("開啟 Windows 主題")
            .add_filter("Windows 主題", &["theme", "themepack", "deskthemepack"])
            .pick_file()
        {
            self.report(theme::open_theme(&path), "已在 Windows 開啟所選主題。");
        }
    }

    fn choose_wallpaper(&mut self, ctx: &Context) {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("選擇桌布")
            .add_filter("圖片", &["png", "jpg", "jpeg", "bmp"])
            .pick_file()
        {
            match CustomWallpaper::load(&path) {
                Ok(wallpaper) => {
                    let (width, height) = wallpaper.pixels.dimensions();
                    let scale = (1000.0 / width.max(height) as f32).min(1.0);
                    let preview = image::imageops::thumbnail(
                        &wallpaper.pixels,
                        (width as f32 * scale).round().max(1.0) as u32,
                        (height as f32 * scale).round().max(1.0) as u32,
                    );
                    self.custom_texture = Some(texture(ctx, &wallpaper.name, &preview));
                    self.draft.wallpaper = Some(Arc::new(wallpaper));
                    self.status = None;
                }
                Err(error) => self.status = Some((format!("無法讀取桌布。{error}"), true)),
            }
        }
    }

    fn start_apply(&mut self, ctx: &Context) {
        let draft = self.draft.clone();
        let ctx = ctx.clone();
        self.status = Some(("正在產生 Windows 主題…".into(), false));
        self.apply_job = Some(thread::spawn(move || {
            let result = theme::apply(&draft);
            ctx.request_repaint();
            result
        }));
    }

    fn header(&mut self, ui: &mut Ui, enabled: bool) {
        card()
            .inner_margin(Margin::symmetric(12, 7))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
                    bevel(ui.painter(), rect, BRAND);
                    draw_windows(ui.painter(), rect.center(), 6.0, HIGHLIGHT);
                    ui.separator();
                    let previous_page = self.applications_page;
                    ui.selectable_value(&mut self.applications_page, false, "桌面外觀");
                    ui.selectable_value(&mut self.applications_page, true, "應用程式換膚");
                    if previous_page != self.applications_page {
                        self.app_studio.set_visible(self.applications_page);
                    }
                    if !self.applications_page {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add_enabled_ui(enabled, |ui| {
                                if ui.button("開啟 Windows 主題…").clicked() {
                                    self.import();
                                }
                                if ui.button("個人化設定").clicked() {
                                    self.report(
                                        theme::personalization(),
                                        "已開啟 Windows 個人化設定。",
                                    );
                                }
                            });
                        });
                    }
                });
            });
    }

    fn desktop(&self, ui: &mut Ui) {
        let title = format!("Windows 桌面預覽 · {}", PRESETS[self.selected].name);
        panel(ui, &title, |ui| {
            let width = ui.available_width();
            let height = (width * 0.59).clamp(235.0, 315.0);
            let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
            let wallpaper = self
                .custom_texture
                .as_ref()
                .unwrap_or(&self.textures[self.selected]);
            paint_desktop(ui.painter(), rect, wallpaper, &self.draft);
            ui.painter()
                .rect_stroke(rect, 0, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
        });
    }

    fn customize(&mut self, ui: &mut Ui, enabled: bool) {
        panel(ui, "調整外觀", |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            let mut choose = false;
            let mut reset = false;
            ui.add_enabled_ui(enabled, |ui| {
                let draft = &mut self.draft;
                mode_selector(ui, "Windows 模式", &mut draft.system);
                mode_selector(ui, "應用程式模式", &mut draft.apps);
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label("強調色");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.color_edit_button_srgb(&mut draft.accent);
                        let [r, g, b] = draft.accent;
                        ui.label(
                            RichText::new(format!("#{r:02X}{g:02X}{b:02X}"))
                                .monospace()
                                .color(MUTED),
                        );
                    });
                });
                ui.add_space(5.0);
                ui.separator();
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label("桌布");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        choose = ui.button("選擇圖片…").clicked();
                    });
                });
                if let Some(wallpaper) = &draft.wallpaper {
                    ui.horizontal(|ui| {
                        reset = ui.button("使用內建圖案").clicked();
                        ui.add(
                            egui::Label::new(RichText::new(&wallpaper.name).color(MUTED))
                                .truncate(),
                        )
                        .on_hover_text(&wallpaper.name);
                    });
                }
                ui.horizontal(|ui| {
                    ui.label("顯示方式");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ComboBox::from_id_salt("wallpaper_fit")
                            .selected_text(draft.fit.label())
                            .width(100.0)
                            .show_ui(ui, |ui| {
                                for fit in WallpaperPosition::ALL {
                                    ui.selectable_value(&mut draft.fit, fit, fit.label());
                                }
                            });
                    });
                });
            });
            if choose {
                self.choose_wallpaper(ui.ctx());
            }
            if reset {
                self.draft.wallpaper = None;
                self.custom_texture = None;
                self.status = None;
            }
            ui.add_space(12.0);
            ui.vertical_centered(|ui| {
                let apply = Button::new(RichText::new("套用至 Windows").strong())
                    .fill(SELECTED)
                    .stroke(Stroke::new(2.0_f32, BRAND))
                    .min_size(vec2(ui.available_width(), 40.0));
                if ui.add_enabled(enabled, apply).clicked() {
                    self.start_apply(ui.ctx());
                }
            });
        });
    }

    fn gallery(&mut self, ui: &mut Ui, enabled: bool) {
        panel(ui, "內建主題", |ui| {
            ui.add_enabled_ui(enabled, |ui| {
                ui.columns(PRESETS.len(), |columns| {
                    for (index, (ui, preset)) in columns.iter_mut().zip(PRESETS).enumerate() {
                        let selected = self.selected == index;
                        let width = ui.available_width();
                        let (rect, response) =
                            ui.allocate_exact_size(vec2(width, 105.0), Sense::click());
                        let response = response.on_hover_cursor(CursorIcon::PointingHand);
                        let fill = if selected {
                            SELECTED
                        } else if response.hovered() {
                            HIGHLIGHT
                        } else {
                            CONTROL
                        };
                        bevel(ui.painter(), rect, fill);
                        if selected || response.has_focus() {
                            ui.painter().rect_stroke(
                                rect,
                                0,
                                Stroke::new(2.0_f32, BRAND),
                                StrokeKind::Inside,
                            );
                        }
                        let image_rect = Rect::from_min_max(
                            rect.min + vec2(6.0, 6.0),
                            pos2(rect.right() - 6.0, rect.bottom() - 34.0),
                        );
                        paint_wallpaper(
                            ui.painter(),
                            image_rect,
                            &self.textures[index],
                            WallpaperPosition::Fill,
                            Vec2::ZERO,
                        );
                        ui.painter().text(
                            pos2(rect.left() + 12.0, rect.bottom() - 17.0),
                            Align2::LEFT_CENTER,
                            preset.name,
                            FontId::proportional(15.0),
                            TEXT,
                        );
                        bevel(
                            ui.painter(),
                            Rect::from_center_size(
                                pos2(rect.right() - 16.0, rect.bottom() - 17.0),
                                vec2(11.0, 11.0),
                            ),
                            Color32::from_rgb(preset.accent[0], preset.accent[1], preset.accent[2]),
                        );
                        response.widget_info(|| {
                            WidgetInfo::selected(
                                WidgetType::SelectableLabel,
                                enabled,
                                selected,
                                preset.name,
                            )
                        });
                        if response.clicked() && !selected {
                            self.select(index);
                        }
                    }
                });
            })
        });
    }
}

impl eframe::App for Studio {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.finish_apply();
        let enabled = self.apply_job.is_none();
        if !enabled {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }
        TopBottomPanel::top("window_title")
            .frame(Frame::new())
            .show(ctx, window_title);
        CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(BACKGROUND)
                    .inner_margin(Margin::symmetric(18, 11)),
            )
            .show(ctx, |ui| {
                self.header(ui, enabled);
                ui.add_space(8.0);
                ScrollArea::vertical()
                    .id_salt(self.applications_page)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if self.applications_page {
                            self.app_studio.show(ui);
                            return;
                        }
                        ui.horizontal_top(|ui| {
                            let gap = ui.spacing().item_spacing.x;
                            let editor_width = (ui.available_width() * 0.32).max(257.0);
                            let preview_width = ui.available_width() - editor_width - gap;
                            ui.allocate_ui_with_layout(
                                vec2(preview_width, 0.0),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_width(preview_width);
                                    self.desktop(ui);
                                },
                            );
                            ui.allocate_ui_with_layout(
                                vec2(editor_width, 0.0),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_width(editor_width);
                                    self.customize(ui, enabled);
                                },
                            );
                        });
                        ui.add_space(7.0);
                        self.gallery(ui, enabled);
                        ui.add_space(10.0);
                        if let Some((status, error)) = &self.status {
                            card()
                                .inner_margin(Margin::symmetric(11, 6))
                                .show(ui, |ui| {
                                    let color = if *error { ERROR } else { MUTED };
                                    ui.label(RichText::new(status).color(color));
                                });
                        }
                    });
            });
    }
}

fn configure(ctx: &Context) {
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

fn window_title(ui: &mut Ui) {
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

fn paint_title_band(painter: &Painter, rect: Rect, lane: Rect, title: &str, active: bool) {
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

fn title_button(painter: &Painter, rect: Rect, glyph: &str, fill: Color32) {
    bevel(painter, rect, fill);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        glyph,
        FontId::proportional(13.0),
        TEXT,
    );
}

fn card() -> Frame {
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

pub(crate) fn panel<R>(ui: &mut Ui, title: &str, body: impl FnOnce(&mut Ui) -> R) -> R {
    card()
        .show(ui, |ui| {
            let (rect, response) =
                ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
            response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, ui.is_enabled(), title));
            let painter = ui.painter();
            bevel(painter, rect, SELECTED);
            let label = painter.layout_no_wrap(title.into(), FontId::proportional(15.0), TEXT);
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

fn bevel(painter: &Painter, rect: Rect, fill: Color32) {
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

fn mode_selector(ui: &mut Ui, label: &str, current: &mut Mode) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            for mode in [Mode::Dark, Mode::Light] {
                ui.selectable_value(current, mode, mode.label());
            }
        });
    });
}

fn texture(ctx: &Context, name: &str, image: &RgbImage) -> TextureHandle {
    let size = [image.width() as usize, image.height() as usize];
    ctx.load_texture(
        name,
        ColorImage::from_rgb(size, image.as_raw()),
        TextureOptions::LINEAR,
    )
}

fn paint_wallpaper(
    painter: &Painter,
    rect: Rect,
    texture: &TextureHandle,
    fit: WallpaperPosition,
    original_size: Vec2,
) {
    let size = texture.size_vec2();
    let ratio = rect.size() / size;
    let image_size = match fit {
        WallpaperPosition::Fill => size * ratio.x.max(ratio.y),
        WallpaperPosition::Fit => size * ratio.x.min(ratio.y),
        WallpaperPosition::Stretch => rect.size(),
        WallpaperPosition::Center => original_size * (rect.width() / 1920.0),
    };
    painter.rect_filled(rect, 0, Color32::BLACK);
    painter.with_clip_rect(rect).image(
        texture.id(),
        Rect::from_center_size(rect.center(), image_size),
        Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
        Color32::WHITE,
    );
}

fn paint_desktop(painter: &Painter, rect: Rect, texture: &TextureHandle, draft: &Draft) {
    let original_size = draft
        .wallpaper
        .as_ref()
        .map_or(vec2(1920.0, 1080.0), |wallpaper| {
            vec2(
                wallpaper.pixels.width() as f32,
                wallpaper.pixels.height() as f32,
            )
        });
    paint_wallpaper(painter, rect, texture, draft.fit, original_size);
    let [r, g, b] = draft.accent;
    let accent = Color32::from_rgb(r, g, b);
    let platinum = draft.preset.platinum;
    let rounding = if platinum { 0 } else { 8 };
    let is_dark = draft.apps == Mode::Dark;
    let window_fill = if is_dark {
        Color32::from_rgb(29, 35, 49)
    } else if platinum {
        swatch(platinum::PAPER)
    } else {
        Color32::from_rgb(250, 251, 254)
    };
    let nav_fill = if is_dark {
        Color32::from_rgb(38, 45, 63)
    } else if platinum {
        CONTROL
    } else {
        Color32::from_rgb(230, 234, 245)
    };
    let ink = if is_dark {
        Color32::from_rgb(240, 243, 251)
    } else if platinum {
        TEXT
    } else {
        Color32::from_rgb(32, 43, 62)
    };
    let window = Rect::from_center_size(
        rect.center() - vec2(0.0, 10.0),
        vec2(rect.width() * 0.64, rect.height() * 0.62),
    );
    painter.rect_filled(
        window.translate(vec2(0.0, 5.0)).expand(3.0),
        rounding,
        Color32::from_black_alpha(58),
    );
    painter.rect_filled(window, rounding, window_fill);
    let title = Rect::from_min_size(window.min, vec2(window.width(), 30.0));
    painter.rect_filled(
        title,
        CornerRadius {
            nw: rounding,
            ne: rounding,
            sw: 0,
            se: 0,
        },
        nav_fill,
    );
    if platinum {
        let lane = title.shrink2(vec2(68.0, 0.0));
        paint_title_band(painter, title, lane, "檔案總管", true);
        for (offset, glyph) in [(54.0, "−"), (34.0, "□"), (14.0, "×")] {
            let button =
                Rect::from_center_size(title.right_center() - vec2(offset, 0.0), Vec2::splat(15.0));
            title_button(painter, button, glyph, CONTROL);
        }
    } else {
        painter.text(
            title.left_center() + vec2(12.0, 0.0),
            Align2::LEFT_CENTER,
            "檔案總管",
            FontId::proportional(13.0),
            ink,
        );
        for (offset, symbol) in [(46.0, "−"), (25.0, "□"), (7.0, "×")] {
            painter.text(
                title.right_center() - vec2(offset, 0.0),
                Align2::RIGHT_CENTER,
                symbol,
                FontId::proportional(13.0),
                ink,
            );
        }
    }
    let nav_width = (window.width() * 0.27).max(70.0);
    let nav = Rect::from_min_max(
        pos2(window.left(), title.bottom()),
        pos2(window.left() + nav_width, window.bottom()),
    );
    painter.rect_filled(
        nav,
        CornerRadius {
            nw: 0,
            ne: 0,
            sw: rounding,
            se: 0,
        },
        nav_fill,
    );
    painter.rect_filled(
        Rect::from_min_size(nav.min + vec2(6.0, 12.0), vec2(3.0, 18.0)),
        1,
        accent,
    );
    for (row, text) in ["首頁", "桌面", "圖片"].into_iter().enumerate() {
        painter.text(
            nav.min + vec2(14.0, 20.0 + 24.0 * row as f32),
            Align2::LEFT_CENTER,
            text,
            FontId::proportional(12.0),
            ink,
        );
    }
    painter.text(
        pos2(nav.right() + 15.0, title.bottom() + 20.0),
        Align2::LEFT_CENTER,
        "常用資料夾",
        FontId::proportional(13.0),
        ink,
    );
    let tile_width = ((window.width() - nav_width - 42.0) / 3.0).min(70.0);
    for (index, label) in ["桌面", "文件", "圖片"].into_iter().enumerate() {
        let tile = Rect::from_min_size(
            pos2(
                nav.right() + 15.0 + (tile_width + 6.0) * index as f32,
                title.bottom() + 38.0,
            ),
            vec2(tile_width, 47.0),
        );
        painter.rect_filled(tile, if platinum { 0 } else { 5 }, nav_fill);
        let icon = Rect::from_center_size(tile.center() - vec2(0.0, 7.0), vec2(19.0, 13.0));
        painter.rect_filled(
            icon.translate(vec2(-4.0, -3.0)).shrink2(vec2(4.0, 0.0)),
            2,
            accent,
        );
        painter.rect_filled(icon, 3, accent);
        painter.text(
            tile.center() + vec2(0.0, 13.0),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(10.0),
            ink,
        );
    }
    let bar = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 30.0), rect.right_bottom());
    let bar_fill = if draft.system == Mode::Dark {
        Color32::from_rgb(19, 23, 34)
    } else if platinum {
        SURFACE
    } else {
        Color32::from_rgb(231, 236, 248)
    };
    let bar_ink = if draft.system == Mode::Dark {
        Color32::from_rgb(165, 176, 201)
    } else {
        Color32::from_rgb(54, 68, 91)
    };
    painter.rect_filled(bar, 0, bar_fill);
    if platinum {
        painter.rect_stroke(window, 0, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
        painter.hline(bar.x_range(), bar.top(), Stroke::new(1.0_f32, LINE));
    }
    draw_windows(painter, bar.center() - vec2(27.0, 0.0), 6.0, accent);
    for offset in [0.0, 27.0] {
        painter.rect_filled(
            Rect::from_center_size(bar.center() + vec2(offset, 0.0), vec2(11.0, 10.0)),
            2,
            bar_ink,
        );
    }
}

fn draw_windows(painter: &Painter, center: Pos2, size: f32, color: Color32) {
    let gap = size * 0.21;
    for x in [-1.0, 1.0] {
        for y in [-1.0, 1.0] {
            let offset = (size + gap) / 2.0;
            painter.rect_filled(
                Rect::from_center_size(center + vec2(x * offset, y * offset), Vec2::splat(size)),
                1,
                color,
            );
        }
    }
}
