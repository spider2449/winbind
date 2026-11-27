use std::{path::PathBuf, sync::Arc, thread};

use eframe::egui::{self, *};
use image::RgbImage;

use crate::app_studio::AppStudio;
use crate::theme::{self, CustomWallpaper, Draft, Mode, PRESETS, WallpaperPosition};

const BACKGROUND: Color32 = Color32::from_rgb(14, 17, 26);
const SURFACE: Color32 = Color32::from_rgb(23, 28, 41);
const CONTROL: Color32 = Color32::from_rgb(31, 38, 55);
const LINE: Color32 = Color32::from_rgb(49, 60, 82);
const TEXT: Color32 = Color32::from_rgb(240, 243, 251);
const MUTED: Color32 = Color32::from_rgb(165, 176, 201);
const BRAND: Color32 = Color32::from_rgb(166, 182, 255);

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
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(43.0, 43.0), Sense::hover());
            ui.painter()
                .rect_filled(rect, 12, Color32::from_rgb(47, 55, 94));
            draw_windows(ui.painter(), rect.center(), 9.0, BRAND);
            ui.vertical(|ui| {
                ui.heading(RichText::new("WinBind").size(25.0).strong());
                ui.label(RichText::new("Windows 外觀工作室").color(MUTED));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.applications_page {
                    if ui.button("桌面外觀").clicked() {
                        self.applications_page = false;
                        self.app_studio.set_visible(false);
                    }
                    return;
                }
                if ui.button("應用程式換膚").clicked() {
                    self.applications_page = true;
                    self.app_studio.set_visible(true);
                }
                ui.add_enabled_ui(enabled, |ui| {
                    if ui.button("開啟 Windows 主題…").clicked() {
                        self.import();
                    }
                    if ui.button("個人化設定").clicked() {
                        self.report(theme::personalization(), "已開啟 Windows 個人化設定。");
                    }
                });
            });
        });
    }

    fn desktop(&self, ui: &mut Ui) {
        card().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading("桌面預覽");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(PRESETS[self.selected].name).color(BRAND));
                });
            });
            ui.add_space(10.0);
            let width = ui.available_width();
            let height = (width * 0.59).clamp(235.0, 315.0);
            let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
            let wallpaper = self
                .custom_texture
                .as_ref()
                .unwrap_or(&self.textures[self.selected]);
            paint_desktop(ui.painter(), rect, wallpaper, &self.draft);
        });
    }

    fn customize(&mut self, ui: &mut Ui, enabled: bool) {
        card().show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            ui.heading("調整外觀");
            ui.add_space(6.0);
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
                let apply = Button::new(RichText::new("套用至 Windows").strong().color(BACKGROUND))
                    .fill(BRAND)
                    .min_size(vec2(ui.available_width(), 40.0));
                if ui.add_enabled(enabled, apply).clicked() {
                    self.start_apply(ui.ctx());
                }
            });
        });
    }

    fn gallery(&mut self, ui: &mut Ui, enabled: bool) {
        ui.heading("內建主題");
        ui.add_space(8.0);
        ui.add_enabled_ui(enabled, |ui| {
            ui.columns(PRESETS.len(), |columns| {
                for (index, (ui, preset)) in columns.iter_mut().zip(PRESETS).enumerate() {
                    let selected = self.selected == index;
                    let border = if selected { BRAND } else { LINE };
                    let width = ui.available_width();
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(width, 105.0), Sense::click());
                    let response = response.on_hover_cursor(CursorIcon::PointingHand);
                    let fill = if response.hovered() { CONTROL } else { SURFACE };
                    ui.painter().rect(
                        rect,
                        9,
                        fill,
                        Stroke::new(if selected { 2.0_f32 } else { 1.0_f32 }, border),
                        StrokeKind::Inside,
                    );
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
                    ui.painter().circle_filled(
                        pos2(rect.right() - 16.0, rect.bottom() - 17.0),
                        5.0,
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
        CentralPanel::default()
            .frame(Frame::new().fill(BACKGROUND).inner_margin(24))
            .show(ctx, |ui| {
                self.header(ui, enabled);
                ui.add_space(18.0);
                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if self.applications_page {
                            self.app_studio.show(ui);
                            return;
                        }
                        ui.horizontal_top(|ui| {
                            let gap = 14.0;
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
                            ui.add_space((gap - ui.spacing().item_spacing.x * 2.0).max(0.0));
                            ui.allocate_ui_with_layout(
                                vec2(editor_width, 0.0),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_width(editor_width);
                                    self.customize(ui, enabled);
                                },
                            );
                        });
                        ui.add_space(17.0);
                        self.gallery(ui, enabled);
                        ui.add_space(10.0);
                        if let Some((status, error)) = &self.status {
                            let color = if *error { Color32::LIGHT_RED } else { MUTED };
                            ui.label(RichText::new(status).color(color));
                        }
                    });
            });
    }
}

fn configure(ctx: &Context) {
    ctx.set_theme(Theme::Dark);
    ctx.send_viewport_cmd(ViewportCommand::SetTheme(SystemTheme::Dark));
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
    style.visuals = Visuals::dark();
    style.visuals.override_text_color = Some(TEXT);
    style.visuals.panel_fill = BACKGROUND;
    style.visuals.window_fill = SURFACE;
    style.visuals.extreme_bg_color = BACKGROUND;
    style.visuals.widgets.inactive.bg_fill = CONTROL;
    style.visuals.widgets.inactive.weak_bg_fill = CONTROL;
    style.visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(47, 57, 79);
    style.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, LINE);
    style.visuals.selection.bg_fill = Color32::from_rgb(62, 77, 136);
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
    ctx.set_style_of(Theme::Dark, style);
}

pub(crate) fn card() -> Frame {
    Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0_f32, LINE))
        .corner_radius(12)
        .inner_margin(15)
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
    let is_dark = draft.apps == Mode::Dark;
    let window_fill = if is_dark {
        Color32::from_rgb(29, 35, 49)
    } else {
        Color32::from_rgb(250, 251, 254)
    };
    let nav_fill = if is_dark {
        Color32::from_rgb(38, 45, 63)
    } else {
        Color32::from_rgb(230, 234, 245)
    };
    let ink = if is_dark {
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
        11,
        Color32::from_black_alpha(58),
    );
    painter.rect_filled(window, 8, window_fill);
    let title = Rect::from_min_size(window.min, vec2(window.width(), 30.0));
    painter.rect_filled(
        title,
        CornerRadius {
            nw: 8,
            ne: 8,
            sw: 0,
            se: 0,
        },
        nav_fill,
    );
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
            sw: 8,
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
        painter.rect_filled(tile, 5, nav_fill);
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
    } else {
        Color32::from_rgb(231, 236, 248)
    };
    let bar_ink = if draft.system == Mode::Dark {
        MUTED
    } else {
        Color32::from_rgb(54, 68, 91)
    };
    painter.rect_filled(bar, 0, bar_fill);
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
