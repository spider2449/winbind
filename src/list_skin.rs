use std::{
    collections::{HashMap, HashSet},
    ptr::null_mut,
};

use winbind_skin::app_rules::Skin;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM},
    Graphics::Gdi::InvalidateRect,
    UI::{
        Controls::{
            LVM_GETBKCOLOR, LVM_GETTEXTBKCOLOR, LVM_GETTEXTCOLOR, LVM_SETBKCOLOR,
            LVM_SETTEXTBKCOLOR, LVM_SETTEXTCOLOR, LVS_OWNERDRAWFIXED,
        },
        WindowsAndMessaging::{
            EnumChildWindows, GWL_STYLE, GetClassNameW, GetWindowLongW, GetWindowThreadProcessId,
            IsWindowVisible, SMTO_ABORTIFHUNG, SMTO_BLOCK, SMTO_ERRORONEXIT, SendMessageTimeoutW,
        },
    },
};

const MESSAGES: [(u32, u32); 3] = [
    (LVM_GETBKCOLOR, LVM_SETBKCOLOR),
    (LVM_GETTEXTBKCOLOR, LVM_SETTEXTBKCOLOR),
    (LVM_GETTEXTCOLOR, LVM_SETTEXTCOLOR),
];

#[derive(Default)]
pub struct ListSkins {
    applied: HashMap<HWND, ListSkin>,
}

struct ListSkin {
    pid: u32,
    skin: Skin,
    original: [Option<u32>; 3],
}

impl ListSkins {
    pub fn has_applied(&self) -> bool {
        !self.applied.is_empty()
    }

    pub fn apply(
        &mut self,
        window: HWND,
        pid: u32,
        skin: Skin,
        active: &mut HashSet<HWND>,
    ) -> bool {
        let mut lists = Vec::new();
        unsafe {
            EnumChildWindows(
                window,
                Some(collect),
                (&mut lists as *mut Vec<HWND>) as LPARAM,
            );
        }
        let mut applied = false;
        for list in lists.into_iter().filter(|&list| matches_process(list, pid)) {
            active.insert(list);
            if let Some(current) = self.applied.get(&list) {
                if current.pid == pid && current.skin == skin {
                    applied |= current.original.iter().any(Option::is_some);
                    continue;
                }
                if !current.restore(list) {
                    continue;
                }
                self.applied.remove(&list);
            }
            if let Some(snapshot) = ListSkin::apply(list, pid, skin) {
                applied = true;
                self.applied.insert(list, snapshot);
            }
        }
        applied
    }

    pub fn restore_inactive(&mut self, active: &HashSet<HWND>) {
        self.applied
            .retain(|&list, snapshot| active.contains(&list) || !snapshot.restore(list));
    }
}

impl Drop for ListSkins {
    fn drop(&mut self) {
        self.restore_inactive(&HashSet::new());
    }
}

impl ListSkin {
    fn apply(list: HWND, pid: u32, skin: Skin) -> Option<Self> {
        let mut original = [None; 3];
        for (index, (get, set)) in MESSAGES.into_iter().enumerate() {
            let Some(before) = color_message(list, get, 0) else {
                break;
            };
            if color_message(list, set, list_colors(skin)[index]).is_some_and(|result| result != 0)
            {
                original[index] = Some(before);
            }
        }
        original.iter().any(Option::is_some).then(|| {
            unsafe {
                InvalidateRect(list, null_mut(), 1);
            }
            Self {
                pid,
                skin,
                original,
            }
        })
    }

    fn restore(&self, list: HWND) -> bool {
        if !matches_process(list, self.pid) || !is_list(list) {
            return true;
        }
        let mut complete = true;
        for (index, (get, set)) in MESSAGES.into_iter().enumerate() {
            if let Some(original) = self.original[index] {
                match color_message(list, get, 0) {
                    Some(current) if current == list_colors(self.skin)[index] => {
                        complete &=
                            color_message(list, set, original).is_some_and(|result| result != 0);
                    }
                    Some(_) => {}
                    None => {
                        complete = false;
                    }
                }
            }
        }
        unsafe {
            InvalidateRect(list, null_mut(), 1);
        }
        complete
    }
}

fn list_colors(skin: Skin) -> [u32; 3] {
    if skin == Skin::Platinum {
        use winbind_skin::platinum::{INK, PAPER, colorref};
        return [colorref(PAPER), colorref(PAPER), colorref(INK)];
    }
    let [background, _, text] = skin.colors();
    [background, background, text]
}

fn color_message(list: HWND, message: u32, color: u32) -> Option<u32> {
    // These specific list-view messages carry only integer colors. No pointers cross processes.
    let mut value = 0;
    let sent = unsafe {
        SendMessageTimeoutW(
            list,
            message,
            0,
            color as LPARAM,
            SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT,
            30,
            &mut value,
        )
    };
    (sent != 0).then_some(value as u32)
}

unsafe extern "system" fn collect(window: HWND, context: LPARAM) -> i32 {
    if unsafe { IsWindowVisible(window) != 0 } && is_list(window) {
        unsafe {
            (*(context as *mut Vec<HWND>)).push(window);
        }
    }
    1
}

fn is_list(window: HWND) -> bool {
    let mut class = [0; 32];
    let len = unsafe { GetClassNameW(window, class.as_mut_ptr(), class.len() as i32) };
    class[..len as usize]
        .iter()
        .copied()
        .eq("SysListView32".encode_utf16())
        && (unsafe { GetWindowLongW(window, GWL_STYLE) } as u32 & LVS_OWNERDRAWFIXED) == 0
}

fn matches_process(window: HWND, pid: u32) -> bool {
    let mut owner = 0;
    unsafe { GetWindowThreadProcessId(window, &mut owner) != 0 && owner == pid }
}
