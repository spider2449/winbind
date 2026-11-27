mod displays;
mod store;
mod windows;

use std::{collections::HashSet, path::PathBuf};

use serde::{Deserialize, Serialize};
use winbind_skin::app_rules::same_executable;

pub(crate) use store::{Library, Saved};
pub(crate) use windows::{apply, inventory, save, undo};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    fn width(self) -> i32 {
        self.right.saturating_sub(self.left)
    }

    fn height(self) -> i32 {
        self.bottom.saturating_sub(self.top)
    }

    fn valid(self) -> bool {
        self.width() > 0 && self.height() > 0
    }

    fn translate(self, x: i32, y: i32) -> Self {
        Self {
            left: self.left.saturating_add(x),
            top: self.top.saturating_add(y),
            right: self.right.saturating_add(x),
            bottom: self.bottom.saturating_add(y),
        }
    }

    pub fn description(self) -> String {
        format!(
            "({}，{}) · {} × {}",
            self.left,
            self.top,
            self.width(),
            self.height()
        )
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct Display {
    ids: Vec<String>,
    device: String,
    pub name: String,
    pub bounds: Rect,
    pub work: Rect,
    primary: bool,
    dpi: u32,
}

impl Display {
    fn matches(&self, live: &Self) -> bool {
        if !self.ids.is_empty() && !live.ids.is_empty() {
            return self.ids.iter().any(|id| live.ids.contains(id));
        }
        self.device == live.device && self.bounds == live.bounds && self.primary == live.primary
    }

    fn workspace_offset(&self) -> (i32, i32) {
        (
            self.work.left - self.bounds.left,
            self.work.top - self.bounds.top,
        )
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum State {
    Normal,
    Maximized,
    Minimized,
}

impl State {
    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => "一般",
            Self::Maximized => "最大化",
            Self::Minimized => "最小化",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Placement {
    pub bounds: Rect,
    pub state: State,
    pub display: usize,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct WindowLabel {
    executable: PathBuf,
    class: String,
    title: String,
}

impl WindowLabel {
    pub fn description(&self) -> String {
        let executable = self
            .executable
            .file_name()
            .unwrap_or(self.executable.as_os_str())
            .to_string_lossy();
        if self.title.is_empty() {
            format!("{executable} · {}", self.class)
        } else {
            format!("{executable} · {}", self.title)
        }
    }

    fn score(&self, live: &Self) -> u8 {
        if !same_executable(&self.executable, &live.executable) {
            0
        } else if self.class != live.class {
            1
        } else if self.title.is_empty() || self.title != live.title {
            2
        } else {
            3
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Slot {
    pub label: WindowLabel,
    relative: Rect,
    state: State,
    pub display: usize,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Snapshot {
    version: u32,
    pub name: String,
    pub displays: Vec<Display>,
    pub windows: Vec<Slot>,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) struct Identity {
    handle: usize,
    pid: u32,
    thread: u32,
    process_created: u64,
    class: String,
}

#[derive(Clone, Debug)]
pub(crate) struct LiveWindow {
    pub id: Identity,
    pub label: WindowLabel,
    pub placement: Placement,
}

#[derive(Clone, Debug)]
pub(crate) struct Inventory {
    pub displays: Vec<Display>,
    pub windows: Vec<LiveWindow>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Choice {
    Auto,
    Skip,
    Window(Identity),
}

#[derive(Clone)]
pub(crate) struct Row {
    pub candidates: Vec<usize>,
    pub selected: Option<usize>,
    pub target: Placement,
    pub fallback: bool,
}

#[derive(Clone)]
pub(crate) struct Preview {
    pub snapshot: Snapshot,
    pub live: Inventory,
    pub choices: Vec<Choice>,
    pub rows: Vec<Row>,
}

impl Preview {
    pub fn new(snapshot: Snapshot, live: Inventory) -> Self {
        let choices = vec![Choice::Auto; snapshot.windows.len()];
        let mut preview = Self {
            snapshot,
            live,
            choices,
            rows: Vec::new(),
        };
        preview.rebuild();
        preview
    }

    pub fn rebuild(&mut self) {
        let live = &self.live;
        let candidates: Vec<Vec<(usize, u8)>> = self
            .snapshot
            .windows
            .iter()
            .map(|slot| {
                live.windows
                    .iter()
                    .enumerate()
                    .filter_map(|(index, window)| {
                        let score = slot.label.score(&window.label);
                        (score > 0).then_some((index, score))
                    })
                    .collect()
            })
            .collect();
        let mut selected = vec![None; candidates.len()];
        let mut used = HashSet::new();
        for (row, choice) in self.choices.iter().enumerate() {
            if let Choice::Window(id) = choice
                && let Some(index) = candidates[row]
                    .iter()
                    .find_map(|&(index, _)| (live.windows[index].id == *id).then_some(index))
                && used.insert(index)
            {
                selected[row] = Some(index);
            }
        }

        let mut best = vec![Vec::new(); candidates.len()];
        let mut claims = vec![0; live.windows.len()];
        // Resolve exact titles first. A class match cannot displace an exact title claim.
        for score in [3, 2] {
            claims.fill(0);
            for (row, options) in candidates.iter().enumerate() {
                if self.choices[row] != Choice::Auto
                    || selected[row].is_some()
                    || !best[row].is_empty()
                {
                    continue;
                }
                for &(index, strength) in options {
                    if strength == score && !used.contains(&index) {
                        best[row].push(index);
                    }
                }
                for &index in &best[row] {
                    claims[index] += 1;
                }
            }
            for (row, options) in best.iter().enumerate() {
                if let [index] = options.as_slice()
                    && claims[*index] == 1
                    && used.insert(*index)
                {
                    selected[row] = Some(*index);
                }
            }
            // Keep unresolved exact matches reserved for explicit selection.
            used.extend(best.iter().flatten().copied());
        }

        self.rows = self
            .snapshot
            .windows
            .iter()
            .zip(candidates)
            .zip(selected)
            .map(|((slot, candidates), selected)| {
                let (target, fallback) = destination(slot, &self.snapshot.displays, &live.displays);
                Row {
                    candidates: candidates.into_iter().map(|(index, _)| index).collect(),
                    selected,
                    target,
                    fallback,
                }
            })
            .collect();
    }

    fn with_inventory(&self, live: Inventory) -> Self {
        let mut preview = Self {
            snapshot: self.snapshot.clone(),
            choices: self.choices.clone(),
            live,
            rows: Vec::new(),
        };
        preview.rebuild();
        preview
    }

    fn same_assignments(&self, other: &Self) -> bool {
        fn window_key(inventory: &Inventory, index: usize) -> (&Identity, &WindowLabel) {
            let window = &inventory.windows[index];
            (&window.id, &window.label)
        }
        self.rows.iter().zip(&other.rows).all(|(before, after)| {
            before.selected.map(|index| window_key(&self.live, index))
                == after.selected.map(|index| window_key(&other.live, index))
                && before
                    .candidates
                    .iter()
                    .copied()
                    .map(|index| window_key(&self.live, index))
                    .eq(after
                        .candidates
                        .iter()
                        .copied()
                        .map(|index| window_key(&other.live, index)))
        })
    }
}

fn destination(slot: &Slot, saved: &[Display], current: &[Display]) -> (Placement, bool) {
    let source = &saved[slot.display];
    let mut matches = current
        .iter()
        .enumerate()
        .filter(|(_, live)| source.matches(live));
    let matched = matches.next().filter(|_| matches.next().is_none());
    let (display, monitor) = matched.unwrap_or_else(|| {
        current
            .iter()
            .enumerate()
            .find(|(_, monitor)| monitor.primary)
            .unwrap_or((0, &current[0]))
    });
    let work = monitor.work;
    let scale =
        |value, from, to| (f64::from(value) * f64::from(to) / f64::from(from)).round() as i32;
    let same_size = source.work.width() == work.width() && source.work.height() == work.height();
    let left =
        work.left
            .saturating_add(scale(slot.relative.left, source.work.width(), work.width()));
    let top = work.top.saturating_add(scale(
        slot.relative.top,
        source.work.height(),
        work.height(),
    ));
    let width = scale(slot.relative.width(), source.work.width(), work.width()).max(1);
    let height = scale(slot.relative.height(), source.work.height(), work.height()).max(1);
    let (left, top, width, height) = if same_size && matched.is_some() {
        // Preserve overhanging windows and the invisible resize frame on unchanged displays.
        let grip = ((i64::from(monitor.dpi) * 48) / 96) as i32;
        let x = grip.min(width).min(work.width());
        let y = (grip / 2).max(1).min(height).min(work.height());
        (
            left.clamp(
                work.left.saturating_add(x).saturating_sub(width),
                work.right - x,
            ),
            top.clamp(work.top.saturating_sub(8), work.bottom - y),
            width,
            height,
        )
    } else {
        let width = width.min(work.width());
        let height = height.min(work.height());
        (
            left.clamp(work.left, work.right - width),
            top.clamp(work.top, work.bottom - height),
            width,
            height,
        )
    };
    let bounds = Rect {
        left,
        top,
        right: left.saturating_add(width),
        bottom: top.saturating_add(height),
    };
    (
        Placement {
            bounds,
            state: slot.state,
            display,
        },
        matched.is_none(),
    )
}

pub(crate) struct Report {
    pub label: WindowLabel,
    pub result: String,
    pub problem: bool,
}

#[derive(Clone)]
pub(crate) struct Undo {
    entries: Vec<UndoEntry>,
    displays: Vec<Display>,
}

#[derive(Clone)]
struct UndoEntry {
    id: Identity,
    label: WindowLabel,
    before: Placement,
    after: Placement,
}

pub(crate) enum ApplyOutcome {
    Stale(Preview),
    Done {
        reports: Vec<Report>,
        undo: Option<Undo>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, width: i32, height: i32) -> Rect {
        Rect {
            left,
            top,
            right: left + width,
            bottom: top + height,
        }
    }

    fn display(id: &str, bounds: Rect, work: Rect, primary: bool) -> Display {
        Display {
            ids: vec![id.into()],
            device: id.into(),
            name: id.into(),
            bounds,
            work,
            primary,
            dpi: 96,
        }
    }

    fn slot(class: &str, title: &str, relative: Rect, display: usize) -> Slot {
        Slot {
            label: WindowLabel {
                executable: PathBuf::from(r"C:\Apps\Editor.exe"),
                class: class.into(),
                title: title.into(),
            },
            relative,
            state: State::Normal,
            display,
        }
    }

    fn window(handle: usize, class: &str, title: &str) -> LiveWindow {
        LiveWindow {
            id: Identity {
                handle,
                pid: 123,
                thread: 456,
                process_created: 789,
                class: class.into(),
            },
            label: slot(class, title, rect(0, 0, 1, 1), 0).label,
            placement: Placement {
                bounds: rect(100, 100, 700, 500),
                state: State::Normal,
                display: 0,
            },
        }
    }

    #[test]
    fn preserves_layout_on_same_display_and_projects_onto_resized_or_missing_displays() {
        let saved = display(
            "external",
            rect(-1920, 0, 1920, 1080),
            rect(-1920, 40, 1920, 1000),
            false,
        );
        let mut slot = slot("Editor", "Log", rect(240, 100, 960, 500), 0);
        slot.state = State::Maximized;
        let saved = [saved];
        let (same, fallback) = destination(&slot, &saved, &saved);
        assert_eq!(same.bounds, rect(-1680, 140, 960, 500));
        assert_eq!(same.state, State::Maximized);
        assert!(!fallback);
        let mut changed = display(
            "external",
            rect(-1280, -100, 1280, 800),
            rect(-1280, -100, 1280, 800),
            false,
        );
        changed.dpi = 144;
        let primary = display(
            "internal",
            rect(0, 0, 1920, 1080),
            rect(40, 0, 1880, 1000),
            true,
        );
        let (moved, fallback) = destination(&slot, &saved, &[primary.clone(), changed.clone()]);
        assert_eq!(moved.display, 1);
        assert_eq!(moved.bounds, rect(-1120, -20, 640, 400));
        assert!(!fallback);
        let (missing, fallback) = destination(&slot, &saved, std::slice::from_ref(&primary));
        assert_eq!(missing.bounds, rect(275, 100, 940, 500));
        assert!(fallback);
        let (_, fallback) = destination(&slot, &saved, &[primary, changed.clone(), changed]);
        assert!(
            fallback,
            "Ambiguous display identities must use the previewed primary fallback"
        );
    }

    #[test]
    fn unmatched_title_cannot_displace_exact_match() {
        let preview = matching_preview(
            &[("Editor", "Recent"), ("Editor", "Older")],
            vec![window(0, "Editor", "Older"), window(1, "Editor", "Renamed")],
        );
        assert_eq!(
            preview
                .rows
                .iter()
                .map(|row| row.selected)
                .collect::<Vec<_>>(),
            [Some(1), Some(0)]
        );
    }

    #[test]
    fn ambiguous_titles_require_selection_and_cannot_claim_a_window_twice() {
        let mut preview = matching_preview(
            &[
                ("Editor", "Untitled"),
                ("Editor", "Untitled"),
                ("Other", "Special"),
            ],
            vec![
                window(0, "Editor", "Untitled"),
                window(1, "Editor", "Untitled"),
                window(2, "Replacement", "Special"),
            ],
        );
        assert!(preview.rows.iter().all(|row| row.selected.is_none()));
        assert_eq!(preview.rows[0].candidates, [0, 1, 2]);
        preview.choices[0] = Choice::Window(preview.live.windows[1].id.clone());
        preview.rebuild();
        assert_eq!(preview.rows[0].selected, Some(1));
        assert_eq!(preview.rows[1].selected, Some(0));
        preview.choices[1] = preview.choices[0].clone();
        preview.rebuild();
        assert!(preview.rows[1].selected.is_none());
        let mut fresh = preview.clone();
        fresh.live.windows[1].label.title = "Renamed".into();
        fresh.rebuild();
        assert!(!preview.same_assignments(&fresh));
    }

    fn matching_preview(slots: &[(&str, &str)], windows: Vec<LiveWindow>) -> Preview {
        let monitor = display(
            "internal",
            rect(0, 0, 1920, 1080),
            rect(0, 0, 1920, 1000),
            true,
        );
        let snapshot = Snapshot {
            version: store::VERSION,
            name: "Workspace".into(),
            displays: vec![monitor.clone()],
            windows: slots
                .iter()
                .map(|&(class, title)| slot(class, title, rect(40, 40, 500, 400), 0))
                .collect(),
        };
        Preview::new(
            snapshot,
            Inventory {
                displays: vec![monitor],
                windows,
            },
        )
    }
}
