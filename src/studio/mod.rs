mod applications;
mod editor;
mod preview;
mod style;
mod taskbar;
mod workspace;

use std::{fs, thread};

use eframe::egui::*;

use crate::theme::{
    self, Draft, PRESETS, SavedTheme, ThemeLibrary, WallpaperMode, WallpaperPosition,
};

use applications::AppStudio;
use editor::DraftAction;
use preview::{draw_windows, paint_desktop, paint_wallpaper, texture};
use style::{
    BACKGROUND, BRAND, CONTROL, ERROR, HIGHLIGHT, LINE, MUTED, SELECTED, TEXT, bevel, card,
    configure, panel, window_title,
};
use taskbar::TaskbarStudio;
use workspace::WorkspaceStudio;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Desktop,
    ThemeEditor,
    Applications,
    Taskbar,
    Workspace,
}

pub struct Studio {
    saved_theme: Option<SavedTheme>,
    custom_themes: ThemeLibrary,
    draft: Draft,
    pending_action: Option<DraftAction>,
    allow_close: bool,
    textures: Vec<TextureHandle>,
    pattern_texture: Option<TextureHandle>,
    picture_texture: Option<TextureHandle>,
    apply_job: Option<thread::JoinHandle<theme::Result<()>>>,
    status: Option<(String, bool)>,
    app_studio: AppStudio,
    workspace_studio: WorkspaceStudio,
    taskbar_studio: TaskbarStudio,
    page: Page,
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
            saved_theme: None,
            custom_themes: ThemeLibrary::default(),
            draft: Draft::new(PRESETS[0]),
            pending_action: None,
            allow_close: false,
            textures,
            pattern_texture: None,
            picture_texture: None,
            apply_job: None,
            status: None,
            app_studio: AppStudio::new(ctx),
            taskbar_studio: TaskbarStudio::new(ctx),
            workspace_studio: WorkspaceStudio::default(),
            page: Page::Desktop,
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

    fn start_apply(&mut self, ctx: &Context) {
        let mut draft = self.draft.clone();
        draft.name = draft.name.trim().into();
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
                    let previous_page = self.page;
                    ui.selectable_value(&mut self.page, Page::Desktop, "桌面外觀");
                    ui.selectable_value(&mut self.page, Page::ThemeEditor, "主題編輯器");
                    ui.selectable_value(&mut self.page, Page::Applications, "應用程式換膚");
                    ui.selectable_value(&mut self.page, Page::Taskbar, "工作列");
                    ui.selectable_value(&mut self.page, Page::Workspace, "工作區");
                    if previous_page != self.page {
                        self.app_studio.set_visible(self.page == Page::Applications);
                        if self.page == Page::Workspace {
                            self.workspace_studio.open(ui.ctx());
                        }
                    }
                    if self.page == Page::Desktop {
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
        let name = self.draft.name.trim();
        let title = if name.is_empty() {
            "Windows 桌面預覽".into()
        } else {
            format!("Windows 桌面預覽 · {name}")
        };
        panel(ui, &title, |ui| {
            let width = ui.available_width();
            let height = (width * 0.59).clamp(235.0, 315.0);
            let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
            let custom_texture = match self.draft.wallpaper.mode() {
                WallpaperMode::Pattern => self.pattern_texture.as_ref(),
                WallpaperMode::Picture => self.picture_texture.as_ref(),
                WallpaperMode::Solid => None,
            };
            let wallpaper = custom_texture.unwrap_or_else(|| {
                let index = PRESETS
                    .iter()
                    .position(|preset| preset.id == self.draft.preset.id)
                    .expect("drafts use a built-in base");
                &self.textures[index]
            });
            paint_desktop(ui.painter(), rect, wallpaper, &self.draft);
            ui.painter()
                .rect_stroke(rect, 0, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
        });
    }

    fn gallery(&mut self, ui: &mut Ui, enabled: bool) {
        panel(ui, "內建主題", |ui| {
            ui.add_enabled_ui(enabled, |ui| {
                ui.columns(PRESETS.len(), |columns| {
                    for (index, (ui, preset)) in columns.iter_mut().zip(PRESETS).enumerate() {
                        let selected =
                            self.saved_theme.is_none() && self.draft.preset.id == preset.id;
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
                        if response.clicked() && (!selected || self.has_unsaved_changes()) {
                            self.request_action(ui.ctx(), DraftAction::Preset(preset));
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
                    if ui.button("開啟主題檔…").clicked() {
                        self.pick_theme(ui.ctx());
                    }
                    if ui
                        .add_enabled(
                            theme::checked_name(&self.draft.name).is_ok(),
                            Button::new("儲存目前主題…"),
                        )
                        .clicked()
                    {
                        self.save_theme(true);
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
                    let name = self
                        .saved_theme
                        .as_ref()
                        .map(|saved| saved.draft.name.as_str());
                    let selection = ComboBox::from_id_salt("custom_themes")
                        .selected_text(name.unwrap_or("選擇自訂主題"))
                        .width(220.0)
                        .truncate()
                        .show_ui(ui, |ui| {
                            let mut selection = None;
                            for theme in &self.custom_themes.entries {
                                let selected = self.saved_path() == Some(theme.path.as_path());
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
                        self.request_action(ui.ctx(), DraftAction::Open(path));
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

    fn preview_and_controls(&mut self, ui: &mut Ui, enabled: bool) {
        ui.horizontal_top(|ui| {
            let gap = ui.spacing().item_spacing.x;
            let editor_width = (ui.available_width() * 0.36).max(287.0);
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
    }
}

impl eframe::App for Studio {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.finish_apply();
        self.workspace_studio.finish(ctx);
        self.check_close(ctx);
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
                if matches!(self.page, Page::Desktop | Page::ThemeEditor)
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
                    .id_salt(self.page as u8)
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.page {
                        Page::Desktop => {
                            self.preview_and_controls(ui, enabled);
                            ui.add_space(7.0);
                            self.gallery(ui, enabled);
                            ui.add_space(7.0);
                            self.custom_gallery(ui, enabled);
                        }
                        Page::ThemeEditor => {
                            self.editor_toolbar(ui, enabled);
                            ui.add_space(7.0);
                            self.preview_and_controls(ui, enabled);
                        }
                        Page::Applications => self.app_studio.show(ui),
                        Page::Taskbar => self.taskbar_studio.show(ui),
                        Page::Workspace => self.workspace_studio.show(ui),
                    });
            });
        self.confirm_unsaved_changes(ctx);
    }
}

fn custom_dialog() -> rfd::FileDialog {
    let dialog = rfd::FileDialog::new().add_filter("WinBind 主題", &["json"]);
    match theme::custom_directory() {
        Ok(directory) if fs::create_dir_all(&directory).is_ok() => dialog.set_directory(directory),
        _ => dialog,
    }
}
