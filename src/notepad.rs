//! Notepad++ plugin entry points. Notepad++ loads this DLL through its plugin manager.
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    path::PathBuf,
    ptr::null_mut,
};

use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        Graphics::Gdi::*,
        UI::{
            Controls::*,
            Input::KeyboardAndMouse::{GetFocus, IsWindowEnabled},
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::*,
        },
    },
    w,
};

use crate::app_rules::{AppRules, CONTROL_STATUS, Scope, Skin};

const NPPN_READY: u32 = 1001;
const NPPN_SHUTDOWN: u32 = 1009;
const SUBCLASS_ID: usize = 0x5742;
const BUTTON_PROPERTY: *const u16 = w!("WinBind.ButtonDrawn");

thread_local! {
    static HOST: Cell<HWND> = const { Cell::new(null_mut()) };
    static MENU: Cell<FuncItem> = const { Cell::new(FuncItem::new()) };
    static SESSION: RefCell<Option<Session>> = const { RefCell::new(None) };
}

#[repr(C)]
struct NppData {
    main: HWND,
    editor: HWND,
    second_editor: HWND,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FuncItem {
    name: [u16; 64],
    command: extern "C" fn(),
    id: i32,
    checked: bool,
    shortcut: *mut (),
}

impl FuncItem {
    const fn new() -> Self {
        let mut name = [0; 64];
        let label = b"Refresh WinBind skin";
        let mut index = 0;
        while index < label.len() {
            name[index] = label[index] as u16;
            index += 1;
        }
        Self {
            name,
            command: refresh,
            id: 0,
            checked: false,
            shortcut: null_mut(),
        }
    }
}

#[unsafe(no_mangle)]
extern "C" fn setInfo(data: NppData) {
    HOST.set(data.main);
}

#[unsafe(no_mangle)]
extern "C" fn isUnicode() -> i32 {
    1
}

#[unsafe(no_mangle)]
extern "C" fn getName() -> *const u16 {
    w!("WinBind")
}

#[unsafe(no_mangle)]
unsafe extern "C" fn getFuncsArray(count: *mut i32) -> *mut FuncItem {
    if let Some(count) = unsafe { count.as_mut() } {
        *count = 1;
    }
    MENU.with(Cell::as_ptr)
}

#[unsafe(no_mangle)]
extern "C" fn messageProc(_: u32, _: WPARAM, _: LPARAM) -> LRESULT {
    1
}

#[unsafe(no_mangle)]
unsafe extern "C" fn beNotified(notification: *const NMHDR) {
    let Some(header) = (unsafe { notification.as_ref() }) else {
        return;
    };
    match header.code {
        NPPN_READY => {
            if let Ok(executable) = std::env::current_exe() {
                SESSION.replace(Some(Session::new(HOST.get(), executable)));
                refresh();
            }
        }
        NPPN_SHUTDOWN => {
            SESSION.replace(None);
        }
        _ => {}
    }
}

extern "C" fn refresh() {
    SESSION.with(|slot| {
        if let Ok(mut slot) = slot.try_borrow_mut()
            && let Some(session) = slot.as_mut()
        {
            session.refresh();
        }
    });
}

unsafe extern "system" fn on_timer(_: HWND, _: u32, _: usize, _: u32) {
    refresh();
}

struct Session {
    host: HWND,
    executable: PathBuf,
    timer: usize,
    skin: Option<Skin>,
    buttons: HashMap<HWND, HWND>,
}

impl Session {
    fn new(host: HWND, executable: PathBuf) -> Self {
        Self {
            host,
            executable,
            timer: unsafe { SetTimer(null_mut(), 0, 1000, Some(on_timer)) },
            skin: None,
            buttons: HashMap::new(),
        }
    }

    fn refresh(&mut self) {
        let skin = AppRules::load()
            .ok()
            .filter(|rules| rules.enabled && !crate::app_rules::high_contrast())
            .and_then(|rules| {
                rules
                    .for_executable(&self.executable)
                    .filter(|rule| rule.scope == Scope::Controls)
                    .map(|rule| rule.skin)
            });
        if self.skin != skin {
            self.restore();
            self.skin = skin;
        }
        let Some(skin) = skin else {
            unsafe {
                SetPropW(self.host, CONTROL_STATUS, 1 as _);
            }
            return;
        };

        self.buttons.retain(|&window, parent| unsafe {
            GetParent(window) == *parent && IsWindow(window) != 0
        });
        let mut windows = Vec::new();
        unsafe {
            EnumThreadWindows(
                GetWindowThreadProcessId(self.host, null_mut()),
                Some(collect_window),
                &mut windows as *mut Vec<HWND> as LPARAM,
            );
        }
        for child in windows {
            if unsafe { IsWindowVisible(child) } == 0 {
                continue;
            }
            if is_push_button(child) && !self.buttons.contains_key(&child) {
                let parent = unsafe { GetParent(child) };
                if !parent.is_null()
                    && unsafe {
                        SetWindowSubclass(parent, Some(draw_button), SUBCLASS_ID, skin as usize)
                    } != 0
                {
                    self.buttons.insert(child, parent);
                    unsafe {
                        InvalidateRect(child, null_mut(), 0);
                    }
                }
            }
        }
        let button = usize::from(self.buttons.keys().any(|&child| unsafe {
            IsWindowVisible(child) != 0 && !GetPropW(child, BUTTON_PROPERTY).is_null()
        })) << 2;
        unsafe {
            SetPropW(self.host, CONTROL_STATUS, (1 | button) as _);
        }
    }

    fn restore(&mut self) {
        let parents: HashSet<_> = self.buttons.values().copied().collect();
        for parent in parents {
            unsafe {
                RemoveWindowSubclass(parent, Some(draw_button), SUBCLASS_ID);
            }
        }
        for (child, parent) in self.buttons.drain() {
            unsafe {
                if GetParent(child) == parent {
                    RemovePropW(child, BUTTON_PROPERTY);
                    InvalidateRect(child, null_mut(), 1);
                }
            }
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.restore();
        unsafe {
            if self.timer != 0 {
                KillTimer(null_mut(), self.timer);
            }
            RemovePropW(self.host, CONTROL_STATUS);
        }
    }
}

unsafe extern "system" fn collect_window(window: HWND, context: LPARAM) -> i32 {
    unsafe {
        if IsWindowVisible(window) != 0 {
            EnumChildWindows(window, Some(collect_child), context);
        }
    }
    1
}

unsafe extern "system" fn collect_child(window: HWND, context: LPARAM) -> i32 {
    unsafe {
        (*(context as *mut Vec<HWND>)).push(window);
    }
    1
}

fn has_class(window: HWND, class: &str) -> bool {
    let mut buffer = [0; 32];
    let len = unsafe { GetClassNameW(window, buffer.as_mut_ptr(), buffer.len() as i32) };
    buffer[..len as usize]
        .iter()
        .copied()
        .eq(class.encode_utf16())
}

fn is_push_button(window: HWND) -> bool {
    if !has_class(window, "Button") {
        return false;
    }
    let style = unsafe { GetWindowLongW(window, GWL_STYLE) };
    matches!(style & BS_TYPEMASK, BS_PUSHBUTTON | BS_DEFPUSHBUTTON)
        && style & (BS_ICON | BS_BITMAP | BS_MULTILINE) == 0
}

unsafe extern "system" fn draw_button(
    parent: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    if msg == WM_NCDESTROY {
        unsafe {
            RemoveWindowSubclass(parent, Some(draw_button), id);
        }
    }
    if msg == WM_NOTIFY
        && let Some(header) = unsafe { (lp as *const NMHDR).as_ref() }
        && header.code == NM_CUSTOMDRAW
        && is_push_button(header.hwndFrom)
    {
        let draw = unsafe { &*(lp as *const NMCUSTOMDRAW) };
        if draw.dwDrawStage == CDDS_PREPAINT
            && let Some(skin) = Skin::ALL.get(data)
            && paint_button(draw, *skin)
        {
            unsafe {
                SetPropW(header.hwndFrom, BUTTON_PROPERTY, 1 as _);
            }
            return CDRF_SKIPDEFAULT as LRESULT;
        }
    }
    unsafe { DefSubclassProc(parent, msg, wp, lp) }
}

fn paint_button(draw: &NMCUSTOMDRAW, skin: Skin) -> bool {
    let button = draw.hdr.hwndFrom;
    let [background, border, text] = skin.colors();
    unsafe {
        let hdc = draw.hdc;
        let saved = SaveDC(hdc);
        if saved == 0 {
            return false;
        }
        let state = SendMessageW(button, BM_GETSTATE, 0, 0) as u32;
        let disabled = IsWindowEnabled(button) == 0;
        let fill = if !disabled && state & BST_PUSHED != 0 {
            border
        } else if !disabled && draw.uItemState & CDIS_HOT != 0 {
            mix_color(background, border, 1, 3)
        } else {
            background
        };
        SetDCBrushColor(hdc, fill);
        let brush = GetStockObject(DC_BRUSH);
        FillRect(hdc, &draw.rc, brush);
        SetDCBrushColor(hdc, border);
        FrameRect(hdc, &draw.rc, brush);
        SetBkMode(hdc, TRANSPARENT as i32);
        let foreground = if disabled {
            mix_color(text, background, 1, 3)
        } else if state & BST_PUSHED != 0 {
            background
        } else {
            text
        };
        SetTextColor(hdc, foreground);
        let font = SendMessageW(button, WM_GETFONT, 0, 0);
        if font != 0 {
            SelectObject(hdc, font as _);
        }
        let mut label = [0; 256];
        let len = GetWindowTextW(button, label.as_mut_ptr(), label.len() as i32);
        let mut rect = draw.rc;
        InflateRect(&mut rect, -4, -2);
        let ui_state = SendMessageW(button, WM_QUERYUISTATE, 0, 0) as u32;
        let mut format = DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS;
        if ui_state & UISF_HIDEACCEL != 0 {
            format |= DT_HIDEPREFIX;
        }
        DrawTextW(hdc, label.as_ptr(), len, &mut rect, format);
        if GetFocus() == button && ui_state & UISF_HIDEFOCUS == 0 {
            DrawFocusRect(hdc, &rect);
        }
        RestoreDC(hdc, saved);
    }
    true
}

fn mix_color(base: u32, other: u32, weight: u32, scale: u32) -> u32 {
    [0, 8, 16]
        .into_iter()
        .map(|shift| {
            let base = (base >> shift) & 255;
            let other = (other >> shift) & 255;
            ((base * (scale - weight) + other * weight) / scale) << shift
        })
        .sum()
}
