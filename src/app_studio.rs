use std::{
    path::Path,
    sync::{Arc, Mutex, mpsc},
    thread::{self, JoinHandle},
    time::Duration,
};

use eframe::egui::{Color32, ComboBox, Context, RichText, Ui};
use winbind_skin::app_rules::{AppRules, Rule, Scope, Skin};

use crate::{
    app_windows::{AppWindows, WindowInfo},
    studio::card,
};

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
            monitor: Monitor::new(ctx.clone()),
        };
        studio.load();
        studio
    }

    fn load(&mut self) {
        match AppRules::load() {
            Ok(rules) => {
                self.monitor.send(Request::Rules(rules.clone()));
                self.rules = Some(rules);
                self.error = None;
            }
            Err(error) => self.error = Some(format!("無法載入應用程式規則。{error}")),
        }
    }

    pub fn set_visible(&self, visible: bool) {
        self.monitor.send(Request::Visible(visible));
    }

    pub fn show(&mut self, ui: &mut Ui) {
        ui.heading("應用程式換膚");
        ui.add_space(10.0);
        if let Some(error) = &self.error {
            ui.colored_label(Color32::LIGHT_RED, error);
        }
        let Some(mut draft) = self.rules.clone() else {
            if ui.button("重新載入規則").clicked() {
                self.load();
            }
            return;
        };
        let mut changed = false;
        let mut add = None;
        let mut remove = None;
        ui.horizontal(|ui| {
            changed |= ui.checkbox(&mut draft.enabled, "啟用換膚").changed();
            if ui.button("選擇執行檔…").clicked() {
                add = rfd::FileDialog::new()
                    .add_filter("應用程式", &["exe"])
                    .pick_file();
            }
        });
        ui.add_space(12.0);
        if !draft.rules.is_empty() {
            card().show(ui, |ui| {
                ui.heading("換膚規則");
                for (index, rule) in draft.rules.iter_mut().enumerate() {
                    ui.separator();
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
        card().show(ui, |ui| {
            ui.heading("開啟中的視窗");
            let windows = self.monitor.windows.lock().unwrap();
            if windows.is_empty() {
                ui.label("尚未找到可列出的視窗。");
            }
            for window in windows.iter() {
                ui.separator();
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
                    self.monitor.send(Request::Rules(draft.clone()));
                    self.rules = Some(draft);
                    self.error = None;
                }
                Err(error) => self.error = Some(format!("無法儲存應用程式規則。{error}")),
            }
        }
    }
}

enum Request {
    Rules(AppRules),
    Visible(bool),
    Shutdown,
}

struct Monitor {
    commands: mpsc::Sender<Request>,
    windows: Arc<Mutex<Vec<WindowInfo>>>,
    thread: Option<JoinHandle<()>>,
}

impl Monitor {
    fn new(ctx: Context) -> Self {
        let (commands, incoming) = mpsc::channel();
        let windows = Arc::new(Mutex::new(Vec::new()));
        let snapshot = windows.clone();
        let thread = thread::spawn(move || {
            let mut runtime = AppWindows::default();
            let mut rules = AppRules::default();
            let mut visible = false;
            loop {
                let active =
                    rules.enabled && rules.rules.iter().any(|rule| rule.scope != Scope::Excluded);
                let request = if active || visible || runtime.has_pending_lists() {
                    incoming.recv_timeout(Duration::from_secs(1))
                } else {
                    incoming
                        .recv()
                        .map_err(|_| mpsc::RecvTimeoutError::Disconnected)
                };
                match request {
                    Ok(Request::Rules(updated)) => rules = updated,
                    Ok(Request::Visible(updated)) => visible = updated,
                    Ok(Request::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
                let windows = runtime.refresh(&rules);
                if visible {
                    let mut shown = snapshot.lock().unwrap();
                    if *shown != windows {
                        *shown = windows;
                        ctx.request_repaint();
                    }
                }
            }
        });
        Self {
            commands,
            windows,
            thread: Some(thread),
        }
    }

    fn send(&self, request: Request) {
        let _ = self.commands.send(request);
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        self.send(Request::Shutdown);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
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
