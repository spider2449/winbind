use std::{
    sync::{Arc, Mutex, MutexGuard, mpsc},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use winbind_skin::app_rules::AppRules;

use super::{AppWindows, WindowInfo};

enum Request {
    Rules(AppRules),
    Visible(bool),
    Shutdown,
}

pub(crate) struct Monitor {
    commands: mpsc::Sender<Request>,
    windows: Arc<Mutex<Vec<WindowInfo>>>,
    thread: Option<JoinHandle<()>>,
}

impl Monitor {
    pub(crate) fn new(on_windows_changed: impl Fn() + Send + 'static) -> Self {
        let (commands, incoming) = mpsc::channel();
        let windows = Arc::new(Mutex::new(Vec::new()));
        let snapshot = windows.clone();
        let thread = thread::spawn(move || {
            let mut runtime = AppWindows::default();
            let mut rules = None::<AppRules>;
            let mut visible = false;
            let mut next_scan = Instant::now();
            loop {
                let retro = rules
                    .as_ref()
                    .is_some_and(|rules| rules.enabled && rules.retro_captions);
                let request = if retro {
                    let interval = if runtime.has_visible_captions() {
                        16
                    } else {
                        100
                    };
                    incoming.recv_timeout(Duration::from_millis(interval))
                } else if visible
                    || runtime.has_pending_lists()
                    || rules.as_ref().is_some_and(AppRules::has_active_skins)
                {
                    incoming.recv_timeout(Duration::from_secs(1))
                } else {
                    incoming
                        .recv()
                        .map_err(|_| mpsc::RecvTimeoutError::Disconnected)
                };
                match request {
                    Ok(Request::Rules(updated)) => {
                        rules = Some(updated);
                        next_scan = Instant::now();
                    }
                    Ok(Request::Visible(updated)) => {
                        visible = updated;
                        next_scan = Instant::now();
                    }
                    Ok(Request::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
                runtime.update_captions();
                let Some(rules) = &rules else { continue };
                if Instant::now() < next_scan {
                    continue;
                }
                next_scan = Instant::now() + Duration::from_secs(1);
                let windows = runtime.refresh(rules, visible);
                if visible {
                    let mut shown = snapshot.lock().unwrap();
                    if *shown != windows {
                        *shown = windows;
                        on_windows_changed();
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

    pub(crate) fn set_rules(&self, rules: AppRules) {
        self.send(Request::Rules(rules));
    }

    pub(crate) fn set_visible(&self, visible: bool) {
        self.send(Request::Visible(visible));
    }

    pub(crate) fn windows(&self) -> MutexGuard<'_, Vec<WindowInfo>> {
        self.windows.lock().unwrap()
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
