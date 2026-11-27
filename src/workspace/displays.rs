use std::{collections::HashMap, io, mem::size_of, ptr};

use windows_sys::Win32::{
    Devices::Display::*,
    Foundation::{ERROR_INSUFFICIENT_BUFFER, LPARAM, RECT},
    Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW},
    UI::{
        Shell::{Common::SCALE_100_PERCENT, GetScaleFactorForMonitor},
        WindowsAndMessaging::MONITORINFOF_PRIMARY,
    },
};

use super::{Display, Rect};

pub(super) struct Monitor {
    pub handle: HMONITOR,
    pub display: Display,
}

pub(super) fn read() -> io::Result<Vec<Monitor>> {
    let mut monitors = Vec::<Monitor>::new();
    let enumerated = unsafe {
        EnumDisplayMonitors(
            ptr::null_mut(),
            ptr::null(),
            Some(collect),
            (&mut monitors as *mut Vec<Monitor>) as LPARAM,
        )
    };
    if enumerated == 0 {
        return Err(io::Error::last_os_error());
    }
    if monitors.is_empty() {
        return Err(io::Error::other("找不到可用的螢幕。"));
    }
    let mut paths = device_paths();
    for monitor in &mut monitors {
        if let Some(mut targets) = paths.remove(&monitor.display.device) {
            targets.sort_unstable();
            targets.dedup();
            let names: Vec<_> = targets
                .iter()
                .map(|(_, name)| name.as_str())
                .filter(|name| !name.is_empty())
                .collect();
            if !names.is_empty() {
                monitor.display.name =
                    format!("{} ({})", names.join(" / "), monitor.display.device);
            }
            monitor.display.ids = targets
                .into_iter()
                .map(|(id, _)| id)
                .filter(|id| !id.is_empty())
                .collect();
            monitor.display.ids.dedup();
        }
    }
    monitors.sort_unstable_by(|a, b| a.display.device.cmp(&b.display.device));
    Ok(monitors)
}

unsafe extern "system" fn collect(handle: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> i32 {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    if unsafe { GetMonitorInfoW(handle, &mut info.monitorInfo) } == 0 {
        return 1;
    }
    let bounds = Rect::from(info.monitorInfo.rcMonitor);
    let work = Rect::from(info.monitorInfo.rcWork);
    if !bounds.valid() || !work.valid() {
        return 1;
    }
    let mut scale = SCALE_100_PERCENT;
    unsafe { GetScaleFactorForMonitor(handle, &mut scale) };
    let device = wide_string(&info.szDevice);
    let display = Display {
        ids: Vec::new(),
        name: device.clone(),
        device,
        bounds,
        work,
        primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
        dpi: (96 * scale.max(SCALE_100_PERCENT) / 100) as u32,
    };
    unsafe { &mut *(data as *mut Vec<Monitor>) }.push(Monitor { handle, display });
    1
}

fn device_paths() -> HashMap<String, Vec<(String, String)>> {
    let mut devices = HashMap::<_, Vec<_>>::new();
    for _ in 0..3 {
        let (mut path_count, mut mode_count) = (0, 0);
        if unsafe {
            GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count)
        } != 0
        {
            return devices;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
        match unsafe {
            QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut path_count,
                paths.as_mut_ptr(),
                &mut mode_count,
                modes.as_mut_ptr(),
                ptr::null_mut(),
            )
        } {
            0 => {
                for path in &paths[..path_count as usize] {
                    if let Some((source, id, name)) = device_names(path) {
                        devices.entry(source).or_default().push((id, name));
                    }
                }
                return devices;
            }
            ERROR_INSUFFICIENT_BUFFER => continue,
            _ => return devices,
        }
    }
    devices
}

fn device_names(path: &DISPLAYCONFIG_PATH_INFO) -> Option<(String, String, String)> {
    let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
            size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
            adapterId: path.sourceInfo.adapterId,
            id: path.sourceInfo.id,
        },
        ..Default::default()
    };
    let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
            size: size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
            adapterId: path.targetInfo.adapterId,
            id: path.targetInfo.id,
        },
        ..Default::default()
    };
    if unsafe { DisplayConfigGetDeviceInfo(&mut source.header) } != 0
        || unsafe { DisplayConfigGetDeviceInfo(&mut target.header) } != 0
    {
        return None;
    }
    Some((
        wide_string(&source.viewGdiDeviceName),
        wide_string(&target.monitorDevicePath).to_ascii_lowercase(),
        wide_string(&target.monitorFriendlyDeviceName),
    ))
}

pub(super) fn wide_string(units: &[u16]) -> String {
    let length = units
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(units.len());
    String::from_utf16_lossy(&units[..length])
}

impl From<RECT> for Rect {
    fn from(rect: RECT) -> Self {
        Self {
            left: rect.left,
            top: rect.top,
            right: rect.right,
            bottom: rect.bottom,
        }
    }
}

impl From<Rect> for RECT {
    fn from(rect: Rect) -> Self {
        Self {
            left: rect.left,
            top: rect.top,
            right: rect.right,
            bottom: rect.bottom,
        }
    }
}
