use std::{
    collections::HashSet,
    io,
    path::PathBuf,
    thread::{self, JoinHandle},
    time::Duration,
};

use eframe::egui::*;

use crate::workspace::{
    self, ApplyOutcome, Choice, Identity, Inventory, Library, LiveWindow, Preview, Report, Saved,
    Undo,
};

use super::style::{BRAND, CONTROL, ERROR, LINE, MUTED, SELECTED, TEXT, panel};

enum JobResult {
    Library(io::Result<Library>),
    Capture(io::Result<Inventory>),
    Save(io::Result<Saved>),
    Preview(io::Result<Preview>),
    Apply(io::Result<ApplyOutcome>),
    Undo(io::Result<Vec<Report>>),
}

#[derive(Default)]
pub(super) struct WorkspaceStudio {
    library: Option<Library>,
    selected: Option<PathBuf>,
    capture: Option<Inventory>,
    included: HashSet<Identity>,
    name: String,
    preview: Option<Preview>,
    undo: Option<Undo>,
    reports: Vec<Report>,
    status: Option<(&'static str, bool)>,
    error: Option<String>,
    job: Option<JoinHandle<JobResult>>,
}

impl WorkspaceStudio {
    pub fn open(&mut self, ctx: &Context) {
        if self.library.is_none() && self.job.is_none() {
            self.start(ctx, "正在讀取快照…", || {
                JobResult::Library(Library::load())
            });
        }
    }

    fn busy(&self) -> bool {
        self.job.is_some()
    }

    fn start(
        &mut self,
        ctx: &Context,
        message: &'static str,
        work: impl FnOnce() -> JobResult + Send + 'static,
    ) {
        if self.busy() {
            return;
        }
        let ctx = ctx.clone();
        self.error = None;
        match thread::Builder::new()
            .name("winbind-workspace".into())
            .spawn(move || {
                let result = work();
                ctx.request_repaint();
                result
            }) {
            Ok(job) => {
                self.job = Some(job);
                self.status = Some((message, false));
            }
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    pub fn finish(&mut self, ctx: &Context) {
        let Some(job) = &self.job else { return };
        if !job.is_finished() {
            ctx.request_repaint_after(Duration::from_millis(40));
            return;
        }
        self.status = None;
        match self.job.take().expect("workspace job exists").join() {
            Ok(JobResult::Library(Ok(library))) => {
                let keep_selection = library
                    .entries
                    .iter()
                    .any(|entry| self.selected.as_ref() == Some(&entry.path));
                if !keep_selection {
                    self.selected = library.entries.first().map(|entry| entry.path.clone());
                }
                self.preview = None;
                self.library = Some(library);
            }
            Ok(JobResult::Capture(Ok(capture))) => {
                self.included.clear();
                self.capture = Some(capture);
            }
            Ok(JobResult::Save(Ok(saved))) => {
                self.selected = Some(saved.path.clone());
                let library = self.library.get_or_insert_with(Library::default);
                library.entries.push(saved);
                library.entries.sort_by(|a, b| {
                    a.snapshot
                        .name
                        .cmp(&b.snapshot.name)
                        .then_with(|| a.path.cmp(&b.path))
                });
                self.capture = None;
                self.included.clear();
                self.name.clear();
                self.preview = None;
                self.status = Some(("已儲存工作區快照。", false));
            }
            Ok(JobResult::Preview(Ok(preview))) => self.preview = Some(preview),
            Ok(JobResult::Apply(Ok(ApplyOutcome::Stale(preview)))) => {
                self.preview = Some(preview);
                self.status = Some(("視窗、螢幕或工作區已變更。請確認更新後的預覽再套用。", true));
            }
            Ok(JobResult::Apply(Ok(ApplyOutcome::Done { reports, undo }))) => {
                if undo.is_some() {
                    self.undo = undo;
                }
                self.preview = None;
                self.reports = reports;
            }
            Ok(JobResult::Undo(Ok(reports))) => {
                self.undo = None;
                self.reports = reports;
            }
            Ok(
                JobResult::Library(Err(error))
                | JobResult::Capture(Err(error))
                | JobResult::Save(Err(error))
                | JobResult::Preview(Err(error))
                | JobResult::Apply(Err(error))
                | JobResult::Undo(Err(error)),
            ) => self.error = Some(error.to_string()),
            Err(_) => self.error = Some("工作區作業發生錯誤。".into()),
        }
    }

    pub fn show(&mut self, ui: &mut Ui) {
        if let Some((status, attention)) = self.status {
            ui.colored_label(if attention { ERROR } else { MUTED }, status);
        }
        if let Some(error) = &self.error {
            ui.colored_label(ERROR, error);
        }
        ui.add_enabled_ui(!self.busy(), |ui| {
            self.actions(ui);
            if self.capture.is_some() {
                ui.add_space(8.0);
                self.capture_panel(ui);
            }
            if let Some(preview) = &mut self.preview {
                ui.add_space(8.0);
                if preview_panel(preview, ui) {
                    let preview = preview.clone();
                    self.reports.clear();
                    self.start(ui.ctx(), "正在還原視窗…", move || {
                        JobResult::Apply(workspace::apply(preview))
                    });
                }
            }
        });
        if !self.reports.is_empty() {
            ui.add_space(8.0);
            panel(ui, "作業結果", |ui| {
                for report in &self.reports {
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(
                            if report.problem { ERROR } else { MUTED },
                            &report.result,
                        );
                        ui.label(report.label.description());
                    });
                }
            });
        }
    }

    fn actions(&mut self, ui: &mut Ui) {
        panel(ui, "工作區快照", |ui| {
            let previous = self.selected.clone();
            ui.horizontal_wrapped(|ui| {
                let snapshot = self.library.as_ref().and_then(|library| {
                    library
                        .entries
                        .iter()
                        .find(|entry| self.selected.as_ref() == Some(&entry.path))
                });
                if let Some(library) = &self.library {
                    ComboBox::from_id_salt("workspace_snapshots")
                        .width(190.0)
                        .truncate()
                        .selected_text(
                            snapshot
                                .map_or("尚無已儲存的快照", |entry| &entry.snapshot.name),
                        )
                        .show_ui(ui, |ui| {
                            for entry in &library.entries {
                                let label = format!(
                                    "{}（{} 個視窗）",
                                    entry.snapshot.name,
                                    entry.snapshot.windows.len()
                                );
                                ui.selectable_value(
                                    &mut self.selected,
                                    Some(entry.path.clone()),
                                    label,
                                )
                                .on_hover_text(entry.path.display().to_string());
                            }
                        });
                    if !library.errors.is_empty() {
                        ui.colored_label(
                            ERROR,
                            format!("無法讀取 {} 個檔案", library.errors.len()),
                        )
                        .on_hover_text(library.errors.join("\n"));
                    }
                }
                if ui
                    .add_enabled(snapshot.is_some(), Button::new("預覽還原"))
                    .clicked()
                    && let Some(entry) = snapshot
                {
                    let snapshot = entry.snapshot.clone();
                    self.capture = None;
                    self.preview = None;
                    self.reports.clear();
                    self.start(ui.ctx(), "正在比對視窗與螢幕…", move || {
                        JobResult::Preview(
                            workspace::inventory().map(|live| Preview::new(snapshot, live)),
                        )
                    });
                }
                if ui.button("重新讀取快照").clicked() {
                    self.start(ui.ctx(), "正在讀取快照…", || {
                        JobResult::Library(Library::load())
                    });
                }
                if ui.button("擷取目前視窗").clicked() {
                    self.preview = None;
                    self.reports.clear();
                    self.start(ui.ctx(), "正在擷取目前視窗…", || {
                        JobResult::Capture(workspace::inventory())
                    });
                }
                if ui
                    .add_enabled(self.undo.is_some(), Button::new("撤銷上次還原"))
                    .clicked()
                    && let Some(undo) = self.undo.clone()
                {
                    self.preview = None;
                    self.reports.clear();
                    self.start(ui.ctx(), "正在撤銷上次還原…", move || {
                        JobResult::Undo(workspace::undo(&undo))
                    });
                }
            });
            if self.selected != previous && self.job.is_none() {
                self.preview = None;
                self.status = None;
            }
        });
    }

    fn capture_panel(&mut self, ui: &mut Ui) {
        let capture = self.capture.as_ref().expect("workspace capture exists");
        let mut save = false;
        panel(ui, "儲存目前配置", |ui| {
            if capture.windows.is_empty() {
                ui.label("沒有可擷取的應用程式視窗。");
                return;
            }
            ui.horizontal_wrapped(|ui| {
                ui.label("快照名稱");
                ui.add(
                    TextEdit::singleline(&mut self.name)
                        .desired_width(200.0)
                        .char_limit(100),
                );
                save = ui
                    .add_enabled(
                        !self.name.trim().is_empty() && !self.included.is_empty(),
                        Button::new("儲存快照"),
                    )
                    .clicked();
                if ui.button("全選").clicked() {
                    self.included
                        .extend(capture.windows.iter().map(|window| window.id.clone()));
                }
                if ui.button("清除選取").clicked() {
                    self.included.clear();
                }
            });
            for window in &capture.windows {
                let mut included = self.included.contains(&window.id);
                if ui
                    .checkbox(&mut included, window_description(window, capture))
                    .changed()
                {
                    if included {
                        self.included.insert(window.id.clone());
                    } else {
                        self.included.remove(&window.id);
                    }
                }
            }
        });
        if save {
            let ids = capture
                .windows
                .iter()
                .filter(|window| self.included.contains(&window.id))
                .map(|window| window.id.clone())
                .collect();
            let name = self.name.clone();
            self.start(ui.ctx(), "正在儲存快照…", move || {
                JobResult::Save(workspace::save(name, ids))
            });
        }
    }
}

impl Drop for WorkspaceStudio {
    fn drop(&mut self) {
        if let Some(job) = self.job.take() {
            let _ = job.join();
        }
    }
}

fn preview_panel(preview: &mut Preview, ui: &mut Ui) -> bool {
    let mut apply = false;
    let mut changed = false;
    let manually_assigned: HashSet<_> = preview
        .choices
        .iter()
        .filter_map(|choice| match choice {
            Choice::Window(id) => Some(id.clone()),
            _ => None,
        })
        .collect();
    panel(
        ui,
        &format!("還原預覽 · {}", preview.snapshot.name),
        |ui| {
            let count = preview
                .rows
                .iter()
                .filter(|row| row.selected.is_some())
                .count();
            apply = ui
                .add_enabled(count > 0, Button::new(format!("還原 {count} 個視窗")))
                .clicked();
            draw_layout(preview, ui);
            for (index, row) in preview.rows.iter().enumerate() {
                let slot = &preview.snapshot.windows[index];
                let live = &preview.live;
                ui.push_id(index, |ui| {
                    ui.separator();
                    ui.label(RichText::new(slot.label.description()).strong());
                    ui.horizontal_wrapped(|ui| {
                        let target = &live.displays[row.target.display].name;
                        ui.label(format!(
                            "{target} · {} · {}",
                            row.target.bounds.description(),
                            row.target.state.label()
                        ));
                        if row.fallback {
                            ui.colored_label(
                                ERROR,
                                format!(
                                    "無法辨識「{}」，改用主螢幕",
                                    preview.snapshot.displays[slot.display].name
                                ),
                            );
                        }
                    });
                    let choice = &mut preview.choices[index];
                    let previous = choice.clone();
                    let choice_label = match choice {
                        Choice::Auto if row.selected.is_some() => "自動比對",
                        Choice::Auto if row.candidates.is_empty() => "找不到開啟的視窗",
                        Choice::Auto => "請指定視窗",
                        Choice::Skip => "略過",
                        Choice::Window(_) if row.selected.is_some() => "手動指定",
                        Choice::Window(_) => "選定的視窗無法使用",
                    };
                    ui.horizontal_wrapped(|ui| {
                        ComboBox::from_id_salt("match")
                            .selected_text(choice_label)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(choice, Choice::Auto, "自動比對");
                                ui.selectable_value(choice, Choice::Skip, "略過");
                                for &candidate in &row.candidates {
                                    let window = &live.windows[candidate];
                                    let candidate = Choice::Window(window.id.clone());
                                    let reserved = *choice != candidate
                                        && manually_assigned.contains(&window.id);
                                    ui.add_enabled_ui(!reserved, |ui| {
                                        ui.selectable_value(
                                            choice,
                                            candidate,
                                            window_description(window, live),
                                        );
                                    });
                                }
                            });
                        if let Some(index) = row.selected {
                            ui.label(window_description(&live.windows[index], live));
                        }
                    });
                    changed |= *choice != previous;
                });
            }
        },
    );
    if changed {
        preview.rebuild();
        ui.ctx().request_repaint();
    }
    apply
}

fn window_description(window: &LiveWindow, inventory: &Inventory) -> String {
    let placement = window.placement;
    format!(
        "{} · {} · {} · {}",
        window.label.description(),
        inventory.displays[placement.display].name,
        placement.bounds.description(),
        placement.state.label()
    )
}

fn draw_layout(preview: &Preview, ui: &mut Ui) {
    let displays = &preview.live.displays;
    let to_rect = |rect: workspace::Rect| {
        Rect::from_min_max(
            pos2(rect.left as f32, rect.top as f32),
            pos2(rect.right as f32, rect.bottom as f32),
        )
    };
    let bounds = displays.iter().fold(Rect::NOTHING, |bounds, display| {
        bounds.union(to_rect(display.bounds))
    });
    let width = ui.available_width().max(32.0);
    let scale = ((width - 16.0) / bounds.width()).min(190.0 / bounds.height());
    let (canvas, _) =
        ui.allocate_exact_size(vec2(width, bounds.height() * scale + 16.0), Sense::hover());
    let offset = canvas.center() - bounds.center() * scale;
    let map = |rect: Rect| Rect::from_min_max(rect.min * scale + offset, rect.max * scale + offset);
    let painter = ui.painter_at(canvas);
    for display in displays {
        let screen = map(to_rect(display.bounds));
        painter.rect_filled(screen, 0, CONTROL);
        painter.rect_filled(map(to_rect(display.work)), 0, SELECTED);
        painter.rect_stroke(screen, 0, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
    }
    for (index, row) in preview.rows.iter().enumerate() {
        if row.selected.is_none() || row.target.state == workspace::State::Minimized {
            continue;
        }
        let display = &displays[row.target.display];
        let bounds = if row.target.state == workspace::State::Maximized {
            display.work
        } else {
            row.target.bounds
        };
        let rect = map(to_rect(bounds)).intersect(canvas);
        if rect.is_positive() {
            let color = if row.fallback { ERROR } else { BRAND };
            painter.rect_stroke(rect, 0, Stroke::new(2.0_f32, color), StrokeKind::Inside);
            if rect.width() > 24.0 && rect.height() > 16.0 {
                let title = preview.snapshot.windows[index].label.description();
                painter.with_clip_rect(rect).text(
                    rect.left_top() + vec2(4.0, 3.0),
                    Align2::LEFT_TOP,
                    title,
                    FontId::proportional(11.0),
                    TEXT,
                );
            }
        }
    }
}
