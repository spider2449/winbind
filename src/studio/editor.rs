use std::path::{Path, PathBuf};

use eframe::egui::*;

use crate::theme::{
    self, CustomWallpaper, Draft, Mode, PRESETS, Preset, WallpaperMode, WallpaperPosition,
};

use super::{
    Page, Studio, custom_dialog,
    preview::{picture_texture, texture},
    style::{BRAND, ERROR, MUTED, SELECTED, card, panel},
};

pub(super) enum DraftAction {
    New,
    Open(PathBuf),
    Preset(Preset),
    Close,
}

enum ConfirmChoice {
    Save,
    Discard,
    Cancel,
}

impl Studio {
    pub(super) fn saved_path(&self) -> Option<&Path> {
        self.saved_theme.as_ref().map(|saved| saved.path.as_path())
    }

    pub(super) fn has_unsaved_changes(&self) -> bool {
        if let Some(saved) = &self.saved_theme {
            !self.draft.same_settings(&saved.draft)
        } else {
            !self.draft.same_settings(&Draft::new(self.draft.preset))
        }
    }

    fn set_draft(&mut self, ctx: &Context, draft: Draft) {
        self.draft = draft;
        self.update_pattern_texture(ctx);
        self.picture_texture = self
            .draft
            .wallpaper
            .picture()
            .map(|picture| picture_texture(ctx, picture));
        ctx.request_repaint();
    }

    fn update_pattern_texture(&mut self, ctx: &Context) {
        self.pattern_texture = (self.draft.wallpaper.pattern_color != self.draft.preset.colors[0])
            .then(|| {
                let pixels = theme::artwork(
                    self.draft.preset,
                    self.draft.wallpaper.pattern_color,
                    640,
                    360,
                );
                texture(ctx, "wallpaper_pattern", &pixels)
            });
    }

    pub(super) fn pick_theme(&mut self, ctx: &Context) {
        if let Some(path) = custom_dialog().set_title("開啟自訂主題").pick_file() {
            self.request_action(ctx, DraftAction::Open(path));
        }
    }

    pub(super) fn save_theme(&mut self, save_as: bool) -> bool {
        let path = match self.saved_path() {
            Some(path) if !save_as => path.to_owned(),
            _ => {
                let name = self.draft.name.trim();
                let filename = if name.contains(['<', '>', ':', '"', '/', '\\', '|', '?', '*']) {
                    "自訂主題.json".into()
                } else {
                    format!("{name}.json")
                };
                let mut dialog = custom_dialog()
                    .set_title(if save_as {
                        "另存主題"
                    } else {
                        "儲存主題"
                    })
                    .set_file_name(filename);
                if let Some(directory) = self.saved_path().and_then(Path::parent)
                    && directory.is_dir()
                {
                    dialog = dialog.set_directory(directory);
                }
                let Some(mut path) = dialog.save_file() else {
                    return false;
                };
                if path
                    .extension()
                    .is_none_or(|extension| extension.is_empty())
                {
                    path.set_extension("json");
                }
                path
            }
        };
        match theme::save_custom(&path, &self.draft, self.saved_theme.as_ref()) {
            Ok(saved) => {
                self.draft.name.clone_from(&saved.draft.name);
                self.saved_theme = Some(saved);
                match self.refresh_custom_themes() {
                    Ok(()) => self.report(Ok(()), "已儲存自訂主題。"),
                    Err(error) => {
                        self.status = Some((
                            format!("主題已儲存。無法重新整理自訂主題清單。{error}"),
                            true,
                        ));
                    }
                }
                true
            }
            Err(error) => {
                self.report(Err(error), "");
                false
            }
        }
    }

    pub(super) fn request_action(&mut self, ctx: &Context, action: DraftAction) {
        if self.has_unsaved_changes() {
            self.status = None;
            self.pending_action = Some(action);
        } else {
            self.run_action(ctx, action);
        }
    }

    fn run_action(&mut self, ctx: &Context, action: DraftAction) {
        match action {
            DraftAction::New => {
                let mut draft = Draft::new(self.draft.preset);
                draft.name = "未命名主題".into();
                self.saved_theme = None;
                self.set_draft(ctx, draft);
                self.status = None;
                ctx.memory_mut(|memory| memory.request_focus(name_field_id()));
            }
            DraftAction::Open(path) => match theme::load_custom(&path) {
                Ok(saved) => {
                    self.set_draft(ctx, saved.draft.clone());
                    self.saved_theme = Some(saved);
                    self.report(Ok(()), "已載入自訂主題。");
                }
                Err(error) => self.report(Err(error), ""),
            },
            DraftAction::Preset(preset) => {
                self.saved_theme = None;
                self.set_draft(ctx, Draft::new(preset));
                self.status = None;
            }
            DraftAction::Close => {
                self.allow_close = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    pub(super) fn check_close(&mut self, ctx: &Context) {
        if !self.allow_close
            && ctx.input(|input| input.viewport().close_requested())
            && self.has_unsaved_changes()
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.request_action(ctx, DraftAction::Close);
        }
    }

    pub(super) fn confirm_unsaved_changes(&mut self, ctx: &Context) {
        if self.pending_action.is_none() {
            return;
        }
        let dialog = Modal::new(Id::new("unsaved_theme")).show(ctx, |ui| {
            ui.heading("主題有未儲存的變更");
            ui.label("要在繼續前儲存目前的主題嗎？");
            let valid = theme::checked_name(&self.draft.name).is_ok();
            if !valid {
                ui.label(RichText::new("請先取消並輸入有效的主題名稱。").color(ERROR));
            }
            if let Some((message, true)) = &self.status {
                ui.label(RichText::new(message).color(ERROR));
            }
            ui.horizontal(|ui| {
                if ui.add_enabled(valid, Button::new("儲存")).clicked() {
                    Some(ConfirmChoice::Save)
                } else if ui.button("捨棄變更").clicked() {
                    Some(ConfirmChoice::Discard)
                } else if ui.button("取消").clicked() {
                    Some(ConfirmChoice::Cancel)
                } else {
                    None
                }
            })
            .inner
        });
        let proceed = match dialog.inner {
            Some(ConfirmChoice::Save) => self.save_theme(false),
            Some(ConfirmChoice::Discard) => true,
            Some(ConfirmChoice::Cancel) => {
                self.pending_action = None;
                false
            }
            None => {
                if dialog.should_close() {
                    self.pending_action = None;
                }
                false
            }
        };
        if proceed && let Some(action) = self.pending_action.take() {
            self.run_action(ctx, action);
        }
    }

    pub(super) fn editor_toolbar(&mut self, ui: &mut Ui, enabled: bool) {
        card()
            .inner_margin(Margin::symmetric(12, 7))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                let dirty = self.has_unsaved_changes();
                ui.add_enabled_ui(enabled, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("新增主題").clicked() {
                            self.request_action(ui.ctx(), DraftAction::New);
                        }
                        if ui.button("開啟主題檔…").clicked() {
                            self.pick_theme(ui.ctx());
                        }
                        ui.separator();
                        let valid = theme::checked_name(&self.draft.name).is_ok();
                        if ui
                            .add_enabled(
                                valid && (dirty || self.saved_theme.is_none()),
                                Button::new(RichText::new("儲存").strong()).fill(SELECTED),
                            )
                            .clicked()
                        {
                            self.save_theme(false);
                        }
                        if ui.add_enabled(valid, Button::new("另存新檔…")).clicked() {
                            self.save_theme(true);
                        }
                        if self.has_unsaved_changes() {
                            ui.label(RichText::new("未儲存").color(MUTED));
                        }
                    });
                });
                if let Some(path) = self.saved_path() {
                    let path = path.display().to_string();
                    ui.add(Label::new(RichText::new(&path).color(MUTED)).truncate())
                        .on_hover_text(path);
                }
            });
    }

    fn identity_controls(&mut self, ui: &mut Ui) -> bool {
        let name_changed = ui
            .horizontal(|ui| {
                let label = ui.label("主題名稱");
                ui.add(
                    TextEdit::singleline(&mut self.draft.name)
                        .id(name_field_id())
                        .desired_width(ui.available_width()),
                )
                .labelled_by(label.id)
                .changed()
            })
            .inner;
        if let Err(error) = theme::checked_name(&self.draft.name) {
            ui.label(RichText::new(error.to_string()).color(ERROR));
        }
        let mut base = self.draft.preset.id;
        ui.horizontal(|ui| {
            ui.label("基底主題");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ComboBox::from_id_salt("base_preset")
                    .selected_text(self.draft.preset.name)
                    .width(100.0)
                    .show_ui(ui, |ui| {
                        for preset in PRESETS {
                            ui.selectable_value(&mut base, preset.id, preset.name);
                        }
                    });
            });
        });
        let base_changed = base != self.draft.preset.id;
        if base_changed && let Some(preset) = PRESETS.into_iter().find(|preset| preset.id == base) {
            self.draft.change_base(preset);
            self.update_pattern_texture(ui.ctx());
        }
        name_changed || base_changed
    }

    pub(super) fn customize(&mut self, ui: &mut Ui, enabled: bool) {
        let editor = self.page == Page::ThemeEditor;
        panel(
            ui,
            if editor {
                "主題設定"
            } else {
                "調整外觀"
            },
            |ui| {
                ui.spacing_mut().item_spacing.y = 12.0;
                ui.add_enabled_ui(enabled, |ui| {
                    let mut changed = false;
                    if editor {
                        changed |= self.identity_controls(ui);
                        ui.separator();
                    }
                    changed |= mode_selector(ui, "Windows 模式", &mut self.draft.system);
                    changed |= mode_selector(ui, "應用程式模式", &mut self.draft.apps);
                    ui.add_space(6.0);
                    changed |= color_selector(ui, "強調色", &mut self.draft.accent);
                    ui.add_space(5.0);
                    ui.separator();
                    ui.add_space(4.0);
                    if changed {
                        self.status = None;
                        ui.ctx().request_repaint();
                    }
                    self.wallpaper_controls(ui);
                });
                ui.add_space(12.0);
                ui.vertical_centered(|ui| {
                    let apply = Button::new(RichText::new("套用至 Windows").strong())
                        .fill(SELECTED)
                        .stroke(Stroke::new(2.0_f32, BRAND))
                        .min_size(vec2(ui.available_width(), 40.0));
                    if ui
                        .add_enabled(
                            enabled && theme::checked_name(&self.draft.name).is_ok(),
                            apply,
                        )
                        .on_disabled_hover_text("請確認主題名稱有效，且沒有正在套用的主題。")
                        .clicked()
                    {
                        self.start_apply(ui.ctx());
                    }
                });
            },
        );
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
                if color_selector(ui, "圖案主色", &mut self.draft.wallpaper.pattern_color) {
                    self.update_pattern_texture(ui.ctx());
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
        let previous_fit = self.draft.fit;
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
        if changed || self.draft.fit != previous_fit {
            self.status = None;
            ui.ctx().request_repaint();
        }
    }
}

fn name_field_id() -> Id {
    Id::new("theme_name")
}

fn mode_selector(ui: &mut Ui, label: &str, current: &mut Mode) -> bool {
    let previous = *current;
    ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            for mode in [Mode::Dark, Mode::Light] {
                ui.selectable_value(current, mode, mode.label());
            }
        });
    });
    *current != previous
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
