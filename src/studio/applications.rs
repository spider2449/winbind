use std::path::Path;

use eframe::egui::{ComboBox, Context, RichText, Ui};
use winbind_skin::app_rules::{AppRules, Rule, Scope, Skin};

use crate::window_skin::Monitor;

use super::style::{ERROR, panel};

pub struct AppStudio {
    rules: Option<AppRules>,
    error: Option<String>,
    monitor: Monitor,
}

impl AppStudio {
    pub fn new(ctx: &Context) -> Self {
        let mut studio = Self {
            rules: None,
            error: None,
            monitor: Monitor::new({
                let ctx = ctx.clone();
                move || ctx.request_repaint()
            }),
        };
        studio.load();
        studio
    }

    fn load(&mut self) {
        match AppRules::load() {
            Ok(rules) => {
                self.monitor.set_rules(rules.clone());
                self.rules = Some(rules);
                self.error = None;
            }
            Err(error) => self.error = Some(format!("無法載入應用程式規則。{error}")),
        }
    }

    pub fn set_visible(&self, visible: bool) {
        self.monitor.set_visible(visible);
    }

    pub fn show(&mut self, ui: &mut Ui) {
        let mut changed = false;
        let mut add = None;
        let mut draft = self.rules.clone();
        panel(ui, "應用程式換膚", |ui| {
            if let Some(error) = &self.error {
                ui.colored_label(ERROR, error);
            }
            if let Some(draft) = &mut draft {
                ui.horizontal_wrapped(|ui| {
                    changed |= ui.checkbox(&mut draft.enabled, "啟用換膚").changed();
                    changed |= ui
                        .add_enabled_ui(draft.enabled, |ui| {
                            ui.checkbox(&mut draft.retro_captions, "全域白金外觀")
                                .on_hover_text("套用白金風格的外框、標題列按鈕及相容控制項。")
                                .changed()
                        })
                        .inner;
                    if ui.button("選擇執行檔…").clicked() {
                        add = rfd::FileDialog::new()
                            .add_filter("應用程式", &["exe"])
                            .pick_file();
                    }
                });
            } else if ui.button("重新載入規則").clicked() {
                self.load();
            }
        });
        let Some(mut draft) = draft else {
            return;
        };
        let mut remove = None;
        ui.add_space(12.0);
        if !draft.rules.is_empty() {
            panel(ui, "換膚規則", |ui| {
                for (index, rule) in draft.rules.iter_mut().enumerate() {
                    if index > 0 {
                        ui.separator();
                    }
                    ui.push_id(index, |ui| {
                        changed |= rule_editor(ui, rule);
                        if ui.button("移除規則").clicked() {
                            remove = Some(index);
                        }
                    });
                }
            });
            ui.add_space(12.0);
        }
        panel(ui, "開啟中的視窗", |ui| {
            let windows = self.monitor.windows();
            if windows.is_empty() {
                ui.label("尚未找到可列出的視窗。");
            }
            for (index, window) in windows.iter().enumerate() {
                if index > 0 {
                    ui.separator();
                }
                ui.label(RichText::new(&window.title).strong())
                    .on_hover_text(window.executable.display().to_string());
                ui.horizontal_wrapped(|ui| {
                    ui.label(executable_name(&window.executable));
                    ui.label(RichText::new(window.status).weak());
                    if draft.for_executable(&window.executable).is_none()
                        && ui.button("新增規則").clicked()
                    {
                        add = Some(window.executable.clone());
                    }
                });
            }
        });
        if let Some(index) = remove {
            draft.rules.remove(index);
            changed = true;
        }
        if let Some(executable) = add
            && draft.for_executable(&executable).is_none()
        {
            draft.rules.push(Rule {
                executable,
                scope: Scope::Controls,
                skin: Skin::default(),
            });
            changed = true;
        }
        if changed {
            match draft.save() {
                Ok(()) => {
                    self.monitor.set_rules(draft.clone());
                    self.rules = Some(draft);
                    self.error = None;
                }
                Err(error) => self.error = Some(format!("無法儲存應用程式規則。{error}")),
            }
        }
    }
}

fn rule_editor(ui: &mut Ui, rule: &mut Rule) -> bool {
    let mut changed = false;
    ui.label(RichText::new(executable_name(&rule.executable)).strong())
        .on_hover_text(rule.executable.display().to_string());
    ui.horizontal_wrapped(|ui| {
        ComboBox::from_id_salt("scope")
            .selected_text(rule.scope.label())
            .show_ui(ui, |ui| {
                for scope in Scope::ALL {
                    changed |= ui
                        .selectable_value(&mut rule.scope, scope, scope.label())
                        .changed();
                }
            });
        ui.add_enabled_ui(rule.scope != Scope::Excluded, |ui| {
            ComboBox::from_id_salt("skin")
                .selected_text(rule.skin.label())
                .show_ui(ui, |ui| {
                    for skin in Skin::ALL {
                        changed |= ui
                            .selectable_value(&mut rule.skin, skin, skin.label())
                            .changed();
                    }
                });
        });
    });
    changed
}

fn executable_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}
