mod applications;
mod preview;
mod style;

use std::{
    fs,
    path::{Path, PathBuf},
    thread,
};

use eframe::egui::*;

use crate::theme::{
    self, CustomWallpaper, Draft, Mode, PRESETS, ThemeLibrary, WallpaperMode, WallpaperPosition,
};

use applications::AppStudio;
use preview::{draw_windows, paint_desktop, paint_wallpaper, picture_texture, texture};
use style::{
    BACKGROUND, BRAND, CONTROL, ERROR, HIGHLIGHT, LINE, MUTED, SELECTED, TEXT, bevel, card,
    configure, panel, window_title,
};

pub struct Studio {
    selected: usize,
    custom_path: Option<PathBuf>,
    custom_themes: ThemeLibrary,
    draft: Draft,
    textures: Vec<TextureHandle>,
    pattern_texture: Option<TextureHandle>,
    picture_texture: Option<TextureHandle>,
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
            .map(|preset| {
                texture(
                    ctx,
                    preset.name,
                    &theme::artwork(*preset, preset.colors[0], 640, 360),
                )
            })
            .collect();
        let mut studio = Self {
            selected: 0,
            custom_path: None,
            custom_themes: ThemeLibrary::default(),
            draft: Draft::new(PRESETS[0]),
            textures,
            pattern_texture: None,
            picture_texture: None,
            apply_job: None,
            status: None,
            app_studio: AppStudio::new(ctx),
            applications_page: false,
        };
        if let Err(error) = studio.refresh_custom_themes() {
            studio.report(Err(error), "");
        }
        studio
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
        self.custom_path = None;
        self.draft = Draft::new(PRESETS[index]);
        self.pattern_texture = None;
        self.picture_texture = None;
        self.status = None;
    }

    fn open_windows_theme(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("開啟 Windows 主題")
            .add_filter("Windows 主題", &["theme", "themepack", "deskthemepack"])
            .pick_file()
        {
            self.report(theme::open_theme(&path), "已在 Windows 開啟所選主題。");
        }
    }

    fn refresh_custom_themes(&mut self) -> theme::Result<()> {
        self.custom_themes = ThemeLibrary::scan(&theme::custom_directory()?)?;
        Ok(())
    }

    fn load_custom_theme(&mut self, ctx: &Context, path: &Path) {
        match theme::load_custom(path) {
            Ok(draft) => {
                self.selected = PRESETS
                    .iter()
                    .position(|preset| preset.id == draft.preset.id)
                    .expect("loaded themes use a built-in base");
                self.pattern_texture = (draft.wallpaper.pattern_color != draft.preset.colors[0])
                    .then(|| pattern_texture(ctx, &draft));
                self.picture_texture = draft
                    .wallpaper
                    .picture()
                    .map(|picture| picture_texture(ctx, picture));
                self.custom_path = Some(path.into());
                self.draft = draft;
                self.report(Ok(()), "已載入自訂主題。");
            }
            Err(error) => self.report(Err(error), ""),
        }
    }

    fn save_custom_theme(&mut self) {
        let Some(path) = custom_dialog()
            .set_title("儲存目前主題")
            .set_file_name("自訂主題.json")
            .save_file()
        else {
            return;
        };
        match theme::save_custom(&path, &self.draft) {
            Ok(name) => {
                self.draft.name = name;
                self.custom_path = Some(path);
                let result = self.refresh_custom_themes();
                self.report(result, "已儲存自訂主題。");
            }
            Err(error) => self.report(Err(error), ""),
        }
    }

    fn choose_wallpaper(&mut self, ctx: &Context) -> bool {
        let Some(path) = rfd::FileDialog::new()
            .set_title("選擇桌布")
            .add_filter("圖片", &["png", "jpg", "jpeg", "bmp"])
            .pick_file()
        else {
            return false;
        };
        match CustomWallpaper::load(&path) {
            Ok(wallpaper) => {
                self.picture_texture = Some(picture_texture(ctx, &wallpaper));
                self.draft.wallpaper.set_picture(wallpaper);
                true
            }
            Err(error) => {
                self.status = Some((format!("無法讀取桌布。{error}"), true));
                false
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
                                    self.open_windows_theme();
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
        let title = format!("Windows 桌面預覽 · {}", self.draft.name);
        panel(ui, &title, |ui| {
            let width = ui.available_width();
            let height = (width * 0.59).clamp(235.0, 315.0);
            let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
            let custom_texture = match self.draft.wallpaper.mode() {
                WallpaperMode::Pattern => self.pattern_texture.as_ref(),
                WallpaperMode::Picture => self.picture_texture.as_ref(),
                WallpaperMode::Solid => None,
            };
            let wallpaper = custom_texture.unwrap_or(&self.textures[self.selected]);
            paint_desktop(ui.painter(), rect, wallpaper, &self.draft);
            ui.painter()
                .rect_stroke(rect, 0, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
        });
    }

    fn customize(&mut self, ui: &mut Ui, enabled: bool) {
        panel(ui, "調整外觀", |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            ui.add_enabled_ui(enabled, |ui| {
                mode_selector(ui, "Windows 模式", &mut self.draft.system);
                mode_selector(ui, "應用程式模式", &mut self.draft.apps);
                ui.add_space(6.0);
                color_selector(ui, "強調色", &mut self.draft.accent);
                ui.add_space(5.0);
                ui.separator();
                ui.add_space(4.0);
                self.wallpaper_controls(ui);
            });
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

    fn wallpaper_controls(&mut self, ui: &mut Ui) {
        let mut changed = false;
        let mut choose_picture = false;
        ui.horizontal_wrapped(|ui| {
            for (mode, label) in [
                (WallpaperMode::Pattern, "內建圖案"),
                (WallpaperMode::Solid, "純色桌布"),
                (WallpaperMode::Picture, "圖片"),
            ] {
                if ui
                    .selectable_label(self.draft.wallpaper.mode() == mode, label)
                    .clicked()
                {
                    if mode == WallpaperMode::Picture && self.draft.wallpaper.picture().is_none() {
                        choose_picture = true;
                    } else {
                        changed |= self.draft.wallpaper.select(mode);
                    }
                }
            }
        });
        if choose_picture {
            changed |= self.choose_wallpaper(ui.ctx());
        }
        match self.draft.wallpaper.mode() {
            WallpaperMode::Pattern => {
                let color = &mut self.draft.wallpaper.pattern_color;
                if color_selector(ui, "圖案主色", color) {
                    self.pattern_texture = (*color != self.draft.preset.colors[0])
                        .then(|| pattern_texture(ui.ctx(), &self.draft));
                    changed = true;
                }
            }
            WallpaperMode::Solid => {
                changed |= color_selector(ui, "桌布顏色", &mut self.draft.wallpaper.solid_color);
            }
            WallpaperMode::Picture => {
                let picture = self
                    .draft
                    .wallpaper
                    .picture()
                    .expect("selected wallpaper picture");
                let replace = ui
                    .horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let replace = ui.button("更換圖片…").clicked();
                            ui.add(
                                Label::new(RichText::new(&picture.name).color(MUTED)).truncate(),
                            )
                            .on_hover_text(&picture.name);
                            replace
                        })
                        .inner
                    })
                    .inner;
                if replace {
                    changed |= self.choose_wallpaper(ui.ctx());
                }
            }
        }
        ui.add_enabled_ui(self.draft.wallpaper.mode() != WallpaperMode::Solid, |ui| {
            ui.horizontal(|ui| {
                ui.label("顯示方式");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ComboBox::from_id_salt("wallpaper_fit")
                        .selected_text(self.draft.fit.label())
                        .width(100.0)
                        .show_ui(ui, |ui| {
                            for fit in WallpaperPosition::ALL {
                                ui.selectable_value(&mut self.draft.fit, fit, fit.label());
                            }
                        });
                });
            });
        });
        if changed {
            self.status = None;
            ui.ctx().request_repaint();
        }
    }

    fn gallery(&mut self, ui: &mut Ui, enabled: bool) {
        panel(ui, "內建主題", |ui| {
            ui.add_enabled_ui(enabled, |ui| {
                ui.columns(PRESETS.len(), |columns| {
                    for (index, (ui, preset)) in columns.iter_mut().zip(PRESETS).enumerate() {
                        let selected = self.custom_path.is_none() && self.selected == index;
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

    fn custom_gallery(&mut self, ui: &mut Ui, enabled: bool) {
        panel(ui, "自訂主題", |ui| {
            ui.add_enabled_ui(enabled, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.button("開啟主題檔…").clicked()
                        && let Some(path) = custom_dialog().set_title("開啟自訂主題").pick_file()
                    {
                        self.load_custom_theme(ui.ctx(), &path);
                    }
                    if ui.button("儲存目前主題…").clicked() {
                        self.save_custom_theme();
                    }
                    if ui.button("開啟資料夾").clicked() {
                        self.report(theme::open_custom_directory(), "已開啟自訂主題資料夾。");
                    }
                    if ui.button("重新整理").clicked() {
                        let result = self.refresh_custom_themes();
                        self.report(result, "已重新整理自訂主題清單。");
                    }
                });
                if !self.custom_themes.entries.is_empty() {
                    let name = self.custom_path.as_ref().map(|_| self.draft.name.as_str());
                    let selection = ComboBox::from_id_salt("custom_themes")
                        .selected_text(name.unwrap_or("選擇自訂主題"))
                        .width(220.0)
                        .truncate()
                        .show_ui(ui, |ui| {
                            let mut selection = None;
                            for theme in &self.custom_themes.entries {
                                let selected = self.custom_path.as_ref() == Some(&theme.path);
                                let label = Button::selectable(selected, &theme.name).truncate();
                                if ui
                                    .add(label)
                                    .on_hover_text(theme.path.display().to_string())
                                    .clicked()
                                {
                                    selection = Some(theme.path.clone());
                                }
                            }
                            selection
                        });
                    if let Some(Some(path)) = selection.inner {
                        self.load_custom_theme(ui.ctx(), &path);
                    }
                }
                if !self.custom_themes.errors.is_empty() {
                    ui.collapsing(
                        format!("無法讀取的主題（{}）", self.custom_themes.errors.len()),
                        |ui| {
                            for error in &self.custom_themes.errors {
                                ui.label(RichText::new(error).color(ERROR));
                            }
                        },
                    );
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
                if !self.applications_page
                    && let Some((status, error)) = &self.status
                {
                    card()
                        .inner_margin(Margin::symmetric(11, 6))
                        .show(ui, |ui| {
                            let color = if *error { ERROR } else { MUTED };
                            ui.label(RichText::new(status).color(color));
                        });
                    ui.add_space(7.0);
                }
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
                        ui.add_space(7.0);
                        self.custom_gallery(ui, enabled);
                    });
            });
    }
}

fn custom_dialog() -> rfd::FileDialog {
    let dialog = rfd::FileDialog::new().add_filter("WinBind 主題", &["json"]);
    match theme::custom_directory() {
        Ok(directory) if fs::create_dir_all(&directory).is_ok() => dialog.set_directory(directory),
        _ => dialog,
    }
}

fn pattern_texture(ctx: &Context, draft: &Draft) -> TextureHandle {
    let pixels = theme::artwork(draft.preset, draft.wallpaper.pattern_color, 640, 360);
    texture(ctx, "wallpaper_pattern", &pixels)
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

fn color_selector(ui: &mut Ui, label: &str, color: &mut [u8; 3]) -> bool {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let changed = ui.color_edit_button_srgb(color).changed();
            let [r, g, b] = *color;
            ui.label(
                RichText::new(format!("#{r:02X}{g:02X}{b:02X}"))
                    .monospace()
                    .color(MUTED),
            );
            changed
        })
        .inner
    })
    .inner
}
