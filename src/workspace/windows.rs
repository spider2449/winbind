use std::{
    collections::HashMap,
    io,
    mem::size_of,
    thread,
    time::{Duration, Instant},
};

use windows_sys::Win32::{
    Foundation::{CloseHandle, FILETIME, HWND, POINT, RECT},
    Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromWindow},
    System::Threading::{
        GetCurrentProcessId, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    },
    UI::{
        HiDpi::{
            DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE,
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext,
        },
        WindowsAndMessaging::*,
    },
};

use crate::window_inventory;

use super::{
    ApplyOutcome, Display, Identity, Inventory, LiveWindow, Placement, Preview, Rect, Report, Slot,
    Snapshot, State, Undo, UndoEntry, WindowLabel,
    displays::{self, Monitor},
    store::{self, Saved},
};

struct DpiContext(DPI_AWARENESS_CONTEXT);

impl DpiContext {
    fn enter() -> io::Result<Self> {
        let mut previous =
            unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        if previous.is_null() {
            previous =
                unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE) };
        }
        if previous.is_null() {
            Err(io::Error::last_os_error())
        } else {
            Ok(Self(previous))
        }
    }
}

impl Drop for DpiContext {
    fn drop(&mut self) {
        unsafe { SetThreadDpiAwarenessContext(self.0) };
    }
}

pub(crate) fn inventory() -> io::Result<Inventory> {
    let _dpi = DpiContext::enter()?;
    let monitors = displays::read()?;
    snapshot(&monitors)
}

fn snapshot(monitors: &[Monitor]) -> io::Result<Inventory> {
    let mut processes = HashMap::new();
    let process = unsafe { GetCurrentProcessId() };
    let mut windows = Vec::new();
    for window in window_inventory::scan(true)? {
        if window.pid == process
            || !window.executable.is_absolute()
            || window.executable.to_str().is_none()
        {
            continue;
        }
        let Some(process_created) = *processes
            .entry(window.pid)
            .or_insert_with(|| process_created(window.pid))
        else {
            continue;
        };
        let Some(class) = class(window.handle) else {
            continue;
        };
        let Some(placement) = placement(window.handle, monitors) else {
            continue;
        };
        if !window_thread_matches(window.handle, window.pid, window.thread) {
            continue;
        }
        windows.push(LiveWindow {
            id: Identity {
                handle: window.handle as usize,
                pid: window.pid,
                thread: window.thread,
                class: class.clone(),
                process_created,
            },
            label: WindowLabel {
                executable: window.executable,
                class,
                title: window.title,
            },
            placement,
        });
    }
    windows.sort_unstable_by(|a, b| {
        a.label
            .executable
            .cmp(&b.label.executable)
            .then_with(|| a.label.title.cmp(&b.label.title))
            .then_with(|| a.id.handle.cmp(&b.id.handle))
    });
    Ok(Inventory {
        displays: monitors
            .iter()
            .map(|monitor| monitor.display.clone())
            .collect(),
        windows,
    })
}

pub(crate) fn save(name: String, selected: Vec<Identity>) -> io::Result<Saved> {
    store::write(capture(name, &selected)?)
}

fn capture(name: String, selected: &[Identity]) -> io::Result<Snapshot> {
    let name = name.trim();
    if name.is_empty() || selected.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "請輸入快照名稱並選取視窗。",
        ));
    }
    let inventory = inventory()?;
    let mut windows = Vec::with_capacity(selected.len());
    for id in selected {
        let window = inventory
            .windows
            .iter()
            .find(|window| window.id == *id)
            .ok_or_else(|| io::Error::other("選取的視窗已變更。請擷取目前視窗後再儲存。"))?;
        let placement = window.placement;
        let work = inventory.displays[placement.display].work;
        windows.push(Slot {
            label: window.label.clone(),
            relative: placement.bounds.translate(-work.left, -work.top),
            state: placement.state,
            display: placement.display,
        });
    }
    Ok(Snapshot {
        version: store::VERSION,
        name: name.into(),
        displays: inventory.displays,
        windows,
    })
}

pub(crate) fn apply(preview: Preview) -> io::Result<ApplyOutcome> {
    let _dpi = DpiContext::enter()?;
    let monitors = displays::read()?;
    let fresh = preview.with_inventory(snapshot(&monitors)?);
    if preview.live.displays != fresh.live.displays || !preview.same_assignments(&fresh) {
        return Ok(ApplyOutcome::Stale(fresh));
    }

    let mut reports = Vec::new();
    let mut entries = Vec::new();
    let mut started = false;
    for (index, row) in fresh.rows.iter().enumerate() {
        let Some(selected) = row.selected else {
            let result = match fresh.choices[index] {
                super::Choice::Skip => "已略過",
                super::Choice::Window(_) => "已略過，選定的視窗無法使用",
                super::Choice::Auto if row.candidates.is_empty() => "已略過，找不到開啟的視窗",
                super::Choice::Auto => "已略過，請指定視窗",
            };
            reports.push(Report {
                label: fresh.snapshot.windows[index].label.clone(),
                result: result.into(),
                problem: fresh.choices[index] != super::Choice::Skip,
            });
            continue;
        };
        let window = &fresh.live.windows[selected];
        let label = window.label.clone();
        let result = match displays::read() {
            Ok(current)
                if current
                    .iter()
                    .map(|monitor| &monitor.display)
                    .eq(&fresh.live.displays) =>
            {
                if window_inventory::title(window.id.handle as HWND) == window.label.title {
                    started = true;
                    move_window(&window.id, row.target, &current, None)
                } else {
                    Err("視窗已關閉或標題已變更，請重新預覽".into())
                }
            }
            Ok(current) if !started => {
                return Ok(ApplyOutcome::Stale(
                    fresh.with_inventory(snapshot(&current)?),
                ));
            }
            Ok(_) => Err("螢幕或工作區已變更".into()),
            Err(error) if !started => return Err(error),
            Err(error) => Err(format!("無法確認目前工作區。{error}")),
        };
        match result {
            Ok((before, after)) => {
                if before != after {
                    entries.push(UndoEntry {
                        id: window.id.clone(),
                        label: label.clone(),
                        before,
                        after,
                    });
                }
                let result = if after == row.target && before == after {
                    "已在指定位置".into()
                } else if after == row.target {
                    "已還原".into()
                } else if before == after {
                    "未能確認視窗已移動".into()
                } else {
                    format!(
                        "位置或狀態有調整 · {} · {} · {}",
                        fresh.live.displays[after.display].name,
                        after.bounds.description(),
                        after.state.label()
                    )
                };
                reports.push(Report {
                    label,
                    result,
                    problem: after != row.target,
                });
            }
            Err(reason) => reports.push(Report {
                label,
                result: format!("已略過，{reason}"),
                problem: true,
            }),
        }
    }
    let undo = (!entries.is_empty()).then_some(Undo {
        entries,
        displays: fresh.live.displays,
    });
    Ok(ApplyOutcome::Done { reports, undo })
}

pub(crate) fn undo(undo: &Undo) -> io::Result<Vec<Report>> {
    let _dpi = DpiContext::enter()?;
    let mut reports = Vec::new();
    for entry in undo.entries.iter().rev() {
        let (result, problem) = match undo_window(entry, &undo.displays) {
            Ok(true) => ("已撤銷".into(), false),
            Ok(false) => ("未能確認視窗已回到原位".into(), true),
            Err(reason) => (format!("已略過，{reason}"), true),
        };
        reports.push(Report {
            label: entry.label.clone(),
            result,
            problem,
        });
    }
    Ok(reports)
}

fn undo_window(entry: &UndoEntry, original_displays: &[Display]) -> Result<bool, String> {
    let monitors = displays::read().map_err(|error| format!("無法確認目前工作區。{error}"))?;
    let remap = |mut placement: Placement| {
        let original = &original_displays[placement.display];
        placement.display = monitors
            .iter()
            .position(|monitor| monitor.display == *original)
            .ok_or("螢幕或工作區已變更")?;
        Ok::<_, &str>(placement)
    };
    let before = remap(entry.before)?;
    let after = remap(entry.after)?;
    let (_, result) = move_window(&entry.id, before, &monitors, Some(after))?;
    Ok(result == before)
}

fn move_window(
    id: &Identity,
    target: Placement,
    monitors: &[Monitor],
    expected: Option<Placement>,
) -> Result<(Placement, Placement), String> {
    let window = id.handle as HWND;
    if !id.is_current() {
        return Err("視窗已關閉或已變更".into());
    }
    let before = placement(window, monitors).ok_or("無法讀取目前位置")?;
    if expected.is_some_and(|expected| expected != before) {
        return Err("套用後的位置或狀態已有變更".into());
    }
    if before == target {
        return Ok((before, before));
    }
    let mut current = before;
    if before.display != target.display && target.state != State::Normal {
        // An already maximized window can keep its old monitor after its normal bounds change.
        let normal = Placement {
            state: State::Normal,
            ..target
        };
        current = request_placement(id, normal, before, monitors)?;
        if current.display != target.display || current.state != State::Normal {
            return Ok((before, current));
        }
    }
    match request_placement(id, target, current, monitors) {
        Ok(after) => Ok((before, after)),
        Err(_) if current != before && id.is_current() => {
            let after = placement(window, monitors).unwrap_or(current);
            Ok((before, after))
        }
        Err(error) => Err(error),
    }
}

fn request_placement(
    id: &Identity,
    target: Placement,
    current: Placement,
    monitors: &[Monitor],
) -> Result<Placement, String> {
    let window = id.handle as HWND;
    if !id.is_current() {
        return Err("視窗已關閉或已變更".into());
    }
    let offset = workspace_offset(window, &monitors[target.display].display);
    let request = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        flags: WPF_ASYNCWINDOWPLACEMENT,
        showCmd: match target.state {
            State::Normal => SW_SHOWNOACTIVATE,
            State::Maximized => SW_SHOWMAXIMIZED,
            State::Minimized => SW_SHOWMINNOACTIVE,
        } as u32,
        ptMinPosition: POINT { x: -1, y: -1 },
        ptMaxPosition: POINT { x: -1, y: -1 },
        rcNormalPosition: target.bounds.translate(-offset.0, -offset.1).into(),
    };
    if unsafe { SetWindowPlacement(window, &request) } == 0 {
        return Err(format!(
            "Windows 拒絕設定位置。{}",
            io::Error::last_os_error()
        ));
    }

    let mut after = current;
    let deadline = Instant::now() + Duration::from_millis(500);
    loop {
        thread::sleep(Duration::from_millis(20));
        if !id.is_current() {
            return Err("視窗已關閉或已變更".into());
        }
        if let Some(current) = placement(window, monitors) {
            after = current;
        }
        if after == target || Instant::now() >= deadline {
            return Ok(after);
        }
    }
}

fn placement(window: HWND, monitors: &[Monitor]) -> Option<Placement> {
    let mut data = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    if unsafe { GetWindowPlacement(window, &mut data) } == 0 {
        return None;
    }
    let handle = unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) };
    let display = monitors
        .iter()
        .position(|monitor| monitor.handle == handle)?;
    let state = match data.showCmd as i32 {
        SW_SHOWMAXIMIZED => State::Maximized,
        SW_SHOWMINIMIZED => State::Minimized,
        _ => State::Normal,
    };
    let bounds = if state == State::Normal {
        let mut bounds = RECT::default();
        if unsafe { GetWindowRect(window, &mut bounds) } == 0 {
            return None;
        }
        Rect::from(bounds)
    } else {
        let (x, y) = workspace_offset(window, &monitors[display].display);
        Rect::from(data.rcNormalPosition).translate(x, y)
    };
    bounds.valid().then_some(Placement {
        bounds,
        state,
        display,
    })
}

fn workspace_offset(window: HWND, display: &Display) -> (i32, i32) {
    if unsafe { GetWindowLongW(window, GWL_EXSTYLE) } as u32 & WS_EX_TOOLWINDOW != 0 {
        (0, 0)
    } else {
        display.workspace_offset()
    }
}

impl Identity {
    fn is_current(&self) -> bool {
        let window = self.handle as HWND;
        window_thread_matches(window, self.pid, self.thread)
            && process_created(self.pid) == Some(self.process_created)
            && class(window).as_ref() == Some(&self.class)
            && window_inventory::eligible(window)
    }
}

fn window_thread_matches(window: HWND, pid: u32, thread: u32) -> bool {
    let mut current_pid = 0;
    let current_thread = unsafe { GetWindowThreadProcessId(window, &mut current_pid) };
    current_thread != 0 && current_thread == thread && current_pid == pid
}

fn class(window: HWND) -> Option<String> {
    let mut class = [0; 256];
    let length = unsafe { GetClassNameW(window, class.as_mut_ptr(), class.len() as i32) };
    (length > 0).then(|| String::from_utf16_lossy(&class[..length as usize]))
}

fn process_created(pid: u32) -> Option<u64> {
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return None;
    }
    let (mut created, mut exit, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    let success = unsafe {
        let success = GetProcessTimes(process, &mut created, &mut exit, &mut kernel, &mut user);
        CloseHandle(process);
        success != 0
    };
    success.then_some((u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime))
}

#[cfg(test)]
mod tests {
    use std::{
        env,
        process::{Child, Command, Stdio},
        ptr,
    };

    use windows_sys::w;

    use super::*;

    const CHILD_FLAG: &str = "WINBIND_TEST_WORKSPACE_CHILD";

    fn fixture_windows() {
        let _dpi = DpiContext::enter().unwrap();
        unsafe {
            for title in [
                w!("WinBind workspace test A"),
                w!("WinBind workspace test B"),
            ] {
                let window = CreateWindowExW(
                    0,
                    w!("STATIC"),
                    title,
                    WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                    80,
                    80,
                    640,
                    480,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null(),
                );
                assert!(!window.is_null(), "Could not create the native test window");
            }
            let mut message = MSG::default();
            while GetMessageW(&mut message, ptr::null_mut(), 0, 0) > 0 {
                DispatchMessageW(&message);
            }
        }
    }

    struct Fixture(Child);

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[test]
    #[ignore = "moves a temporary window on the interactive Windows desktop"]
    fn native_placement_round_trip() {
        if env::var_os(CHILD_FLAG).is_some() {
            fixture_windows();
            return;
        }
        let _dpi = DpiContext::enter().unwrap();
        let monitors = displays::read().unwrap();
        let fixture = Fixture(
            Command::new(env::current_exe().unwrap())
                .args([
                    "--ignored",
                    "--exact",
                    "workspace::windows::tests::native_placement_round_trip",
                ])
                .env(CHILD_FLAG, "1")
                .stdout(Stdio::null())
                .spawn()
                .unwrap(),
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        let ids = loop {
            let windows: Vec<_> = snapshot(&monitors)
                .unwrap()
                .windows
                .into_iter()
                .filter(|window| window.id.pid == fixture.0.id())
                .map(|window| window.id)
                .collect();
            if windows.len() == 2 {
                break windows;
            }
            assert!(
                Instant::now() < deadline,
                "Could not enumerate the two cross-process windows"
            );
            thread::sleep(Duration::from_millis(40));
        };
        let primary = monitors
            .iter()
            .position(|monitor| monitor.display.primary)
            .unwrap();
        let target = |display: usize, state| {
            let work = monitors[display].display.work;
            Placement {
                display,
                state,
                bounds: Rect {
                    left: 120,
                    top: 120,
                    right: 720,
                    bottom: 520,
                }
                .translate(work.left, work.top),
            }
        };
        let placement_of = |id: &Identity| placement(id.handle as HWND, &monitors).unwrap();
        let move_to = |id: &Identity, destination| {
            assert_eq!(
                move_window(id, destination, &monitors, None).unwrap().1,
                destination
            );
        };
        for monitor in &monitors {
            eprintln!(
                "{} · {} DPI · {}",
                monitor.display.name,
                monitor.display.dpi,
                monitor.display.work.description()
            );
        }
        for state in [State::Normal, State::Maximized, State::Minimized] {
            let first = target(primary, state);
            move_to(&ids[0], first);
            for display in 0..monitors.len() {
                let destination = target(display, state);
                let (before, after) = move_window(&ids[0], destination, &monitors, None).unwrap();
                assert_eq!(after, destination);
                assert_eq!(
                    move_window(&ids[0], destination, &monitors, None).unwrap(),
                    (destination, destination)
                );
                assert_eq!(
                    move_window(&ids[0], before, &monitors, Some(after))
                        .unwrap()
                        .1,
                    before
                );
            }
        }

        let secondary = if monitors.len() > 1 {
            (primary + 1) % monitors.len()
        } else {
            primary
        };
        let saved = [
            target(secondary, State::Maximized),
            target(primary, State::Normal),
        ];
        move_to(&ids[0], saved[0]);
        move_to(&ids[1], saved[1]);
        let directory = tempfile::tempdir().unwrap();
        let path = store::write_to(
            capture("Test workspace".into(), &ids).unwrap(),
            directory.path(),
        )
        .unwrap()
        .path;
        let bytes = std::fs::read_to_string(path).unwrap();
        assert!(!bytes.contains("\"handle\"") && !bytes.contains("\"pid\""));
        let snapshot = store::Library::load_from(directory.path())
            .unwrap()
            .entries
            .remove(0)
            .snapshot;
        let before = [
            target(primary, State::Minimized),
            target(secondary, State::Maximized),
        ];
        move_to(&ids[0], before[0]);
        move_to(&ids[1], before[1]);
        let preview = Preview::new(snapshot.clone(), inventory().unwrap());
        {
            let _dock = crate::dock::Dock::start(Vec::new(), || {}).unwrap();
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                let live = inventory().unwrap();
                if live.displays[primary].work.bottom < preview.live.displays[primary].work.bottom {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "The Dock did not reserve its work area"
                );
                thread::sleep(Duration::from_millis(40));
            }
            assert!(matches!(
                apply(preview.clone()).unwrap(),
                ApplyOutcome::Stale(_)
            ));
        }
        assert_eq!(inventory().unwrap().displays, preview.live.displays);
        assert_eq!(placement_of(&ids[0]), before[0]);
        let ApplyOutcome::Done {
            reports,
            undo: Some(last),
        } = apply(preview).unwrap()
        else {
            panic!("A fresh preview should move both windows");
        };
        assert!(reports.iter().all(|report| !report.problem));
        assert_eq!([placement_of(&ids[0]), placement_of(&ids[1])], saved);
        let repeated = apply(Preview::new(snapshot, inventory().unwrap())).unwrap();
        assert!(matches!(repeated, ApplyOutcome::Done { undo: None, .. }));
        let user_move = target(primary, State::Minimized);
        move_to(&ids[1], user_move);
        let reports = undo(&last).unwrap();
        assert!(reports[0].problem);
        assert!(!reports[1].problem);
        assert_eq!(
            [placement_of(&ids[0]), placement_of(&ids[1])],
            [before[0], user_move]
        );
    }
}
