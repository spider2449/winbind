use std::{path::Path, time::Duration};

use eframe::egui::{Context, Ui};
use winbind_skin::app_rules::same_executable;

use crate::dock::{Dock, Preferences, taskbar_auto_hide};

use super::style::{ERROR, panel};

pub(super) struct TaskbarStudio {
    preferences: Option<Preferences>,
    dock: Option<Dock>,
    error: Option<String>,
}

impl TaskbarStudio {
    pub fn new(ctx: &Context) -> Self {
        let mut studio = Self {
            preferences: None,
            dock: None,
            error: None,
        };
        studio.load(ctx);
        studio
    }

    fn load(&mut self, ctx: &Context) {
        match Preferences::load() {
            Ok(preferences) => {
                self.error = None;
                if preferences.enabled {
                    match start(&preferences, ctx) {
                        Ok(dock) => self.dock = Some(dock),
                        Err(error) => self.error = Some(format!("無法啟動 Dock。{error}")),
                    }
                }
                self.preferences = Some(preferences);
            }
            Err(error) => self.error = Some(format!("無法讀取 Dock 設定。{error}")),
        }
    }

    pub fn show(&mut self, ui: &mut Ui) {
        if let Some(error) = self.dock.as_ref().and_then(Dock::take_error) {
            self.error = Some(error);
        }
        let mut draft = self.preferences.clone();
        let mut changed = false;
        panel(ui, "工作列外觀", |ui| {
            if let Some(draft) = &mut draft {
                changed |= ui.checkbox(&mut draft.enabled, "啟用 Dock 模式").changed();
                ui.label(
                    "Dock 會在主螢幕底部保留空間。點擊圖示可啟動程式或切換視窗，按右鍵可選擇個別視窗。",
                );
            } else if ui.button("重新讀取設定").clicked() {
                self.load(ui.ctx());
            }
            if let Ok(mut auto_hide) = taskbar_auto_hide(None) {
                if ui
                    .checkbox(&mut auto_hide, "自動隱藏 Windows 工作列")
                    .changed()
                    && let Err(error) = taskbar_auto_hide(Some(auto_hide))
                {
                    self.error = Some(format!("無法變更 Windows 工作列設定。{error}"));
                }
                ui.label("這是 Windows 的系統設定。開啟後，將游標移到螢幕邊緣即可叫回原生工作列。");
                ui.ctx().request_repaint_after(Duration::from_secs(1));
            }
            if let Some(error) = &self.error {
                ui.colored_label(ERROR, error);
            }
        });
        let Some(mut draft) = draft else { return };
        ui.add_space(8.0);
        panel(ui, "釘選的應用程式", |ui| {
            if ui.button("釘選執行檔…").clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .set_title("釘選應用程式")
                    .add_filter("應用程式", &["exe"])
                    .pick_file()
                && !draft.pins.iter().any(|pin| same_executable(pin, &path))
            {
                draft.pins.push(path);
                changed = true;
            }
            if draft.pins.is_empty() {
                ui.label("尚未釘選。開啟視窗的應用程式也會顯示在 Dock 上。");
            }
            let mut remove = None;
            for (index, path) in draft.pins.iter().enumerate() {
                ui.push_id(index, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("取消釘選").clicked() {
                            remove = Some(index);
                        }
                        ui.label(app_name(path))
                            .on_hover_text(path.display().to_string());
                    });
                });
            }
            if let Some(index) = remove {
                draft.pins.remove(index);
                changed = true;
            }
        });
        if changed {
            self.commit(draft, ui.ctx());
        }
    }

    fn commit(&mut self, draft: Preferences, ctx: &Context) {
        let starting = if draft.enabled && self.dock.is_none() {
            match start(&draft, ctx) {
                Ok(dock) => Some(dock),
                Err(error) => {
                    self.error = Some(format!("無法啟動 Dock。{error}"));
                    return;
                }
            }
        } else {
            None
        };
        if let Err(error) = draft.save() {
            self.error = Some(format!("無法儲存 Dock 設定。{error}"));
            return;
        }
        if !draft.enabled {
            self.dock = None;
        } else if let Some(dock) = starting {
            self.dock = Some(dock);
        } else if let Some(dock) = &self.dock {
            dock.set_pins(draft.pins.clone());
        }
        self.preferences = Some(draft);
        self.error = None;
    }
}

fn start(preferences: &Preferences, ctx: &Context) -> std::io::Result<Dock> {
    let ctx = ctx.clone();
    Dock::start(preferences.pins.clone(), move || ctx.request_repaint())
}

fn app_name(path: &Path) -> String {
    path.file_stem()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}
