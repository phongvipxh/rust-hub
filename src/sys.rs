#![allow(non_snake_case, non_upper_case_globals, dead_code)]

use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use windows::core::{GUID, PCWSTR, PROPVARIANT, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, BOOL, FILETIME, HANDLE, HWND, LPARAM, LRESULT, MAX_PATH, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWINDOWATTRIBUTE, DWMWA_BORDER_COLOR,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MonitorFromRect, MonitorFromWindow, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL,
};
use windows::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_NODEFAULT};
use windows::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI,
};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::Win32::System::Com::{
    CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectCpuRateControlInformation,
    JobObjectExtendedLimitInformation, SetInformationJobObject,
    JOBOBJECT_CPU_RATE_CONTROL_INFORMATION, JOBOBJECT_CPU_RATE_CONTROL_INFORMATION_0,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_CPU_RATE_CONTROL_ENABLE,
    JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::ProcessStatus::{
    K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetProcessTimes, OpenProcess, ProcessMemoryPriority,
    ProcessPowerThrottling, QueryFullProcessImageNameW, SetPriorityClass, SetProcessInformation,
    SetProcessWorkingSetSize, TerminateProcess, WaitForSingleObject, BELOW_NORMAL_PRIORITY_CLASS,
    MEMORY_PRIORITY_INFORMATION, MEMORY_PRIORITY_LOW, MEMORY_PRIORITY_NORMAL,
    NORMAL_PRIORITY_CLASS, PROCESS_NAME_FORMAT, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
    PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION, PROCESS_SET_QUOTA,
    PROCESS_SUSPEND_RESUME, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK,
};
use windows::Win32::UI::Shell::PropertiesSystem::{
    IPropertyStore, SHGetPropertyStoreForWindow, PROPERTYKEY,
};
use windows::Win32::UI::Shell::{
    IShellLinkW, SHAppBarMessage, SHQueryUserNotificationState,
    SetCurrentProcessExplicitAppUserModelID, ShellLink, ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP,
    ABM_GETSTATE, ABM_GETTASKBARPOS, ABS_AUTOHIDE, APPBARDATA, QUNS_PRESENTATION_MODE,
    QUNS_QUIET_TIME, QUNS_RUNNING_D3D_FULL_SCREEN, SLGP_UNCPRIORITY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, FlashWindowEx, GetAncestor, GetClassNameW,
    GetClientRect, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW,
    GetWindowTextW, GetWindowThreadProcessId, IsChild, IsHungAppWindow, IsIconic, IsWindow,
    IsWindowVisible, IsZoomed, PostMessageW, SendMessageTimeoutW, SetWindowLongPtrW, FLASHWINFO,
    FLASHW_TIMERNOFG, FLASHW_TRAY, GA_ROOTOWNER, GWL_EXSTYLE, GWL_STYLE, SMTO_ABORTIFHUNG,
    WINDOW_EX_STYLE, WINDOW_LONG_PTR_INDEX, WINDOW_STYLE, WM_CLOSE, WM_MOUSEMOVE, WM_NULL,
};

pub const DWMWCP_DEFAULT: u32 = 0;
pub const DWMWCP_DONOTROUND: u32 = 1;
pub const DWMWCP_ROUND: u32 = 2;

pub const APP_USER_MODEL_ID: &str = "RustHub.App";

static HUB_JOB_HANDLE: AtomicIsize = AtomicIsize::new(0);
static GAME_MODE_NOTIF_SUPPRESS: AtomicBool = AtomicBool::new(false);
static LAST_DND_CHIME_MS: AtomicU64 = AtomicU64::new(0);

pub fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Returns true iff `hwnd` is a valid window whose message loop responds within `timeout_ms`
/// (`< 0.05 ms` on healthy windows; caps UI-thread stall from busy/GPU-stalled native children at `timeout_ms`
/// instead of waiting 5,000 ms for Windows' `IsHungAppWindow` threshold!).
pub fn is_window_responsive_fast(hwnd: HWND, timeout_ms: u32) -> bool {
    if hwnd.0.is_null() {
        return false;
    }
    unsafe {
        if !IsWindow(hwnd).as_bool() || IsHungAppWindow(hwnd).as_bool() {
            return false;
        }
        let mut res: usize = 0;
        // Use SMTO_ABORTIFHUNG WITHOUT SMTO_BLOCK so incoming inter-thread SendMessages from an owned
        // child window (`GW_OWNER == hub_hwnd`) are serviced cleanly instead of mutually deadlocking for timeout_ms!
        SendMessageTimeoutW(
            hwnd,
            WM_NULL,
            WPARAM(0),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            timeout_ms,
            Some(&mut res),
        ) != LRESULT(0)
    }
}

/// Ultra-fast (`< 0.05 ms`) synchronous NORMAL priority & EcoQoS-off restore for a single PID
/// (called immediately before synchronous COM / Win32 show/focus IPC so a waking SharedWebView2 broker
/// or native child app is NEVER throttled on E-cores while answering RustHub!).
pub fn restore_pid_normal_fast(pid: u32) {
    if pid == 0 || pid == std::process::id() {
        return;
    }
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_SET_INFORMATION, false, pid) else {
            return;
        };
        let mem = MEMORY_PRIORITY_INFORMATION {
            MemoryPriority: MEMORY_PRIORITY_NORMAL,
        };
        let _ = SetProcessInformation(
            h,
            ProcessMemoryPriority,
            &mem as *const _ as *const c_void,
            size_of::<MEMORY_PRIORITY_INFORMATION>() as u32,
        );
        let pwr = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            StateMask: 0,
        };
        let _ = SetProcessInformation(
            h,
            ProcessPowerThrottling,
            &pwr as *const _ as *const c_void,
            size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        );
        let _ = SetPriorityClass(h, NORMAL_PRIORITY_CLASS);
        let _ = CloseHandle(h);
    }
}

/// Returns true iff the current process has permission to control `pid` (false for elevated Admin processes under UIPI).
pub fn can_control_process(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    unsafe {
        match OpenProcess(PROCESS_SET_INFORMATION, false, pid) {
            Ok(h) if !h.is_invalid() => {
                let _ = CloseHandle(h);
                true
            }
            _ => false,
        }
    }
}

pub fn window_dpi(hwnd: HWND) -> f32 {
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi >= 96 {
        (dpi as f32).clamp(96.0, 288.0)
    } else {
        96.0
    }
}

pub fn window_dpi_scale(hwnd: HWND) -> f32 {
    window_dpi(hwnd) / 96.0
}

pub fn monitor_dpi_scale_for_point(x: i32, y: i32) -> f32 {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut dx = 96u32;
        let mut dy = 96u32;
        if GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_ok() && dx >= 96 {
            return (dx as f32).clamp(96.0, 288.0) / 96.0;
        }
    }
    1.0
}

pub fn adjust_window_rect_for_dpi(
    rect: &mut RECT,
    style: WINDOW_STYLE,
    ex_style: WINDOW_EX_STYLE,
    dpi: u32,
) {
    let d = dpi.clamp(96, 288);
    unsafe {
        let _ = AdjustWindowRectExForDpi(rect, style, false, ex_style, d);
    }
}

pub fn monitor_work_area_for_window(hwnd: HWND) -> RECT {
    unsafe {
        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            return mi.rcWork;
        }
    }
    RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1040,
    }
}

pub fn monitor_full_rect_for_window(hwnd: HWND) -> RECT {
    unsafe {
        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            return mi.rcMonitor;
        }
    }
    RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    }
}

pub fn monitor_work_area_for_rect(r: RECT) -> RECT {
    unsafe {
        let hmon = MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            return mi.rcWork;
        }
    }
    RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1040,
    }
}

/// Insets a maximized frameless window by 1px on the auto-hide taskbar edge (when `rcWork == rcMonitor`)
/// so Windows Explorer still pops up the auto-hide taskbar when hovering that screen edge!
pub fn adjust_maximized_rect_for_autohide_taskbar(mon_rect: RECT, mut work_rect: RECT) -> RECT {
    if work_rect.left != mon_rect.left
        || work_rect.top != mon_rect.top
        || work_rect.right != mon_rect.right
        || work_rect.bottom != mon_rect.bottom
    {
        return work_rect;
    }
    unsafe {
        let mut abd = APPBARDATA {
            cbSize: size_of::<APPBARDATA>() as u32,
            ..Default::default()
        };
        let state = SHAppBarMessage(ABM_GETSTATE, &mut abd);
        if (state & (ABS_AUTOHIDE as usize)) != 0 {
            let mut pos = APPBARDATA {
                cbSize: size_of::<APPBARDATA>() as u32,
                ..Default::default()
            };
            let edge = if SHAppBarMessage(ABM_GETTASKBARPOS, &mut pos) != 0 {
                pos.uEdge
            } else {
                ABE_BOTTOM
            };
            match edge {
                ABE_TOP => work_rect.top += 1,
                ABE_LEFT => work_rect.left += 1,
                ABE_RIGHT => work_rect.right -= 1,
                _ => work_rect.bottom -= 1,
            }
        }
    }
    work_rect
}

/// Clamps a saved window rectangle cleanly into the nearest monitor's work area so titlebar & controls are always reachable.
pub fn clamp_window_rect_to_work_area(r: RECT, min_w: i32, min_h: i32) -> RECT {
    let wa = monitor_work_area_for_rect(r);
    let wa_w = (wa.right - wa.left).max(480);
    let wa_h = (wa.bottom - wa.top).max(360);
    let w = (r.right - r.left).max(min_w).min(wa_w);
    let h = (r.bottom - r.top).max(min_h).min(wa_h);
    let max_x = (wa.right - w).max(wa.left);
    let max_y = (wa.bottom - h).max(wa.top);
    let x = r.left.clamp(wa.left, max_x);
    let y = r.top.clamp(wa.top, max_y);
    RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}

pub fn monitor_work_area_for_point(x: i32, y: i32) -> RECT {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            return mi.rcWork;
        }
    }
    RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1040,
    }
}

pub fn rect_visible_on_any_monitor(r: RECT) -> bool {
    unsafe {
        let hmon = MonitorFromRect(&r, MONITOR_DEFAULTTONULL);
        if hmon.0.is_null() {
            return false;
        }
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(hmon, &mut mi).as_bool() {
            return false;
        }
        // Require a usable titlebar area (>=120x38 px) intersecting monitor rcWork so disconnected monitors never strand windows!
        let inter_l = r.left.max(mi.rcWork.left);
        let inter_t = r.top.max(mi.rcWork.top);
        let inter_r = r.right.min(mi.rcWork.right);
        let inter_b = (r.top + 60).min(r.bottom).min(mi.rcWork.bottom);
        (inter_r - inter_l) >= 120 && (inter_b - inter_t) >= 32
    }
}

pub fn from_wide_slice(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

/// Enables native Windows 10/11 dark mode for Win32 popup menus & scrollbars via uxtheme ordinals 135/136.
pub fn enable_dark_mode_menus() {
    unsafe {
        let dll = to_wide("uxtheme.dll");
        let hmod = match LoadLibraryW(PCWSTR(dll.as_ptr())) {
            Ok(h) => h,
            Err(_) => return,
        };
        // Ordinal 135: SetPreferredAppMode(PreferredAppMode::AllowDark = 1)
        if let Some(p) = GetProcAddress(hmod, windows::core::PCSTR(135usize as *const u8)) {
            let f: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(p);
            f(2); // ForceDark = 2 (ensures menus stay dark regardless of Windows theme)
        }
        // Ordinal 136: FlushMenuThemes()
        if let Some(p) = GetProcAddress(hmod, windows::core::PCSTR(136usize as *const u8)) {
            let f: unsafe extern "system" fn() = std::mem::transmute(p);
            f();
        }
    }
}

pub fn set_process_aumid(aumid: &str) {
    let w = to_wide(aumid);
    unsafe {
        let _ = SetCurrentProcessExplicitAppUserModelID(PCWSTR(w.as_ptr()));
    }
}

pub fn set_window_aumid(hwnd: HWND, aumid: Option<&str>) {
    if hwnd.0.is_null() {
        return;
    }
    unsafe {
        let store: IPropertyStore = match SHGetPropertyStoreForWindow(hwnd) {
            Ok(s) => s,
            Err(_) => return,
        };
        let key = PROPERTYKEY {
            fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3),
            pid: 5,
        };
        if let Some(id) = aumid {
            if !id.is_empty() {
                let pv = PROPVARIANT::from(id);
                let _ = store.SetValue(&key, &pv);
                let _ = store.Commit();
                return;
            }
        }
        let pv = PROPVARIANT::default();
        let _ = store.SetValue(&key, &pv);
        let _ = store.Commit();
    }
}

pub fn apply_dwm_dark_chrome(hwnd: HWND, corner_pref: u32, border_color_bgr: Option<u32>) {
    if hwnd.0.is_null() {
        return;
    }
    unsafe {
        let dark: BOOL = BOOL(1);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const _ as *const c_void,
            size_of::<BOOL>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner_pref as *const _ as *const c_void,
            size_of::<u32>() as u32,
        );
        if let Some(col) = border_color_bgr {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                &col as *const _ as *const c_void,
                size_of::<u32>() as u32,
            );
        }
    }
}

pub fn set_dwm_corner_pref(hwnd: HWND, corner_pref: u32) {
    if hwnd.0.is_null() {
        return;
    }
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner_pref as *const _ as *const c_void,
            size_of::<u32>() as u32,
        );
    }
}

pub fn dwm_set_window_attr_u32(hwnd: HWND, attr: DWMWINDOWATTRIBUTE, val: u32) {
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, attr, &val as *const _ as *const c_void, 4);
    }
}

/// Ensures a shared Win32 Job Object exists for Task Manager grouping & guaranteed child cleanup.
pub fn ensure_hub_job_object(kill_on_close: bool) {
    unsafe {
        let mut h_raw = HUB_JOB_HANDLE.load(Ordering::Relaxed);
        if h_raw == 0 {
            if let Ok(h) = CreateJobObjectW(None, PCWSTR::null()) {
                h_raw = h.0 as isize;
                if HUB_JOB_HANDLE
                    .compare_exchange(0, h_raw, Ordering::SeqCst, Ordering::SeqCst)
                    .is_err()
                {
                    let _ = CloseHandle(h);
                    h_raw = HUB_JOB_HANDLE.load(Ordering::Relaxed);
                }
            }
        }
        if h_raw == 0 {
            return;
        }
        let h = HANDLE(h_raw as *mut c_void);
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
        if kill_on_close {
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        }
        let _ = SetInformationJobObject(
            h,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const c_void,
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
    }
}

pub fn assign_pid_to_hub_job(pid: u32) {
    let h_raw = HUB_JOB_HANDLE.load(Ordering::Relaxed);
    if h_raw == 0 || pid == 0 {
        return;
    }
    unsafe {
        if let Ok(proc_h) = OpenProcess(
            PROCESS_SET_QUOTA | PROCESS_TERMINATE | PROCESS_SET_INFORMATION,
            false,
            pid,
        ) {
            let _ = AssignProcessToJobObject(HANDLE(h_raw as *mut c_void), proc_h);
            let _ = CloseHandle(proc_h);
        }
    }
}

/// Per-tab nested Win32 Job Object for BOTH:
/// 1. Zero-overhead OS kernel CPU rate capping on background tabs (0% polling CPU, <0.1ms toggle).
/// 2. Crash-safe child termination (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`) that is cleanly cleared
///    before closing on `detach()` or when `close_children_on_quit == false`, so detached standalone
///    apps NEVER get killed when RustHub closes!
pub struct TabCpuCapJob {
    handle: HANDLE,
    capped: bool,
    kill_on_close: bool,
}

impl TabCpuCapJob {
    pub fn create_for_pid(pid: u32, kill_on_close: bool) -> Option<Self> {
        if pid == 0 {
            return None;
        }
        unsafe {
            let job = CreateJobObjectW(None, PCWSTR::null()).ok()?;
            if let Ok(proc_h) = OpenProcess(
                PROCESS_SET_QUOTA | PROCESS_TERMINATE | PROCESS_SET_INFORMATION,
                false,
                pid,
            ) {
                let assigned = AssignProcessToJobObject(job, proc_h).is_ok();
                let _ = CloseHandle(proc_h);
                if assigned {
                    let mut s = Self {
                        handle: job,
                        capped: false,
                        kill_on_close: false,
                    };
                    if kill_on_close {
                        s.set_kill_on_close(true);
                    }
                    return Some(s);
                }
            }
            let _ = CloseHandle(job);
            None
        }
    }

    pub fn set_kill_on_close(&mut self, enable: bool) {
        if enable == self.kill_on_close || self.handle.0.is_null() {
            return;
        }
        unsafe {
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
            if enable {
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            }
            if SetInformationJobObject(
                self.handle,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const c_void,
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
            .is_ok()
            {
                self.kill_on_close = enable;
            }
        }
    }

    /// Sets hard CPU rate limit (in hundredths of a percent, e.g. 1500 = 15% max CPU) or disables cap (`None`).
    pub fn set_cpu_cap(&mut self, cap_percent_x100: Option<u32>) {
        let want_cap = cap_percent_x100.is_some();
        if want_cap == self.capped {
            return;
        }
        unsafe {
            let info = if let Some(rate) = cap_percent_x100 {
                JOBOBJECT_CPU_RATE_CONTROL_INFORMATION {
                    ControlFlags: JOB_OBJECT_CPU_RATE_CONTROL_ENABLE
                        | JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP,
                    Anonymous: JOBOBJECT_CPU_RATE_CONTROL_INFORMATION_0 {
                        CpuRate: rate.clamp(100, 10_000),
                    },
                }
            } else {
                JOBOBJECT_CPU_RATE_CONTROL_INFORMATION {
                    ControlFlags: Default::default(),
                    Anonymous: JOBOBJECT_CPU_RATE_CONTROL_INFORMATION_0 { CpuRate: 0 },
                }
            };
            if SetInformationJobObject(
                self.handle,
                JobObjectCpuRateControlInformation,
                &info as *const _ as *const c_void,
                size_of::<JOBOBJECT_CPU_RATE_CONTROL_INFORMATION>() as u32,
            )
            .is_ok()
            {
                self.capped = want_cap;
            }
        }
    }
}

impl Drop for TabCpuCapJob {
    fn drop(&mut self) {
        self.set_cpu_cap(None);
        // Clear KILL_ON_JOB_CLOSE before CloseHandle so explicit detach/close_child/drop never
        // unexpectedly kills a detached standalone app (abnormal process crashes skip Drop and
        // let the OS kernel enforce KILL_ON_JOB_CLOSE for docked tabs!).
        self.set_kill_on_close(false);
        unsafe {
            if !self.handle.0.is_null() {
                let _ = CloseHandle(self.handle);
                self.handle = HANDLE::default();
            }
        }
    }
}

/// Single-pass OS process tree snapshot to avoid redundant `CreateToolhelp32Snapshot` kernel calls.
pub struct ProcessTreeMap {
    children: HashMap<u32, Vec<u32>>,
}

impl ProcessTreeMap {
    pub fn capture() -> Self {
        let mut children: HashMap<u32, Vec<u32>> = HashMap::with_capacity(256);
        unsafe {
            if let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
                let mut pe: PROCESSENTRY32W = zeroed();
                pe.dwSize = size_of::<PROCESSENTRY32W>() as u32;
                if Process32FirstW(snap, &mut pe).is_ok() {
                    loop {
                        children
                            .entry(pe.th32ParentProcessID)
                            .or_default()
                            .push(pe.th32ProcessID);
                        if Process32NextW(snap, &mut pe).is_err() {
                            break;
                        }
                    }
                }
                let _ = CloseHandle(snap);
            }
        }
        Self { children }
    }

    pub fn pids_under(&self, root_pid: u32) -> Vec<u32> {
        self.pids_under_filtered(root_pid, false)
    }

    /// Returns root_pid plus verified descendant PIDs; validates `GetProcessTimes` creation timestamps
    /// (`child_creation >= parent_creation`) to prevent Windows PID-reuse collisions on long-running sessions,
    /// and when `exclude_webview2` is true stops before `msedgewebview2.exe` subtrees.
    pub fn pids_under_filtered(&self, root_pid: u32, exclude_webview2: bool) -> Vec<u32> {
        if root_pid == 0 {
            return Vec::new();
        }
        let mut ct_cache: HashMap<u32, Option<u64>> = HashMap::new();
        let mut get_ct = |pid: u32| -> Option<u64> {
            *ct_cache
                .entry(pid)
                .or_insert_with(|| get_process_creation_time(pid))
        };
        let mut out = Vec::new();
        let mut stack = vec![root_pid];
        while let Some(pid) = stack.pop() {
            if exclude_webview2 && pid != root_pid {
                if let Some(img) = get_process_image_path(pid) {
                    if img.to_ascii_lowercase().ends_with("msedgewebview2.exe") {
                        continue;
                    }
                }
            }
            if !out.contains(&pid) {
                out.push(pid);
                if let Some(kids) = self.children.get(&pid) {
                    let parent_ct = get_ct(pid);
                    for &k in kids {
                        if let (Some(pct), Some(cct)) = (parent_ct, get_ct(k)) {
                            // A true child process can never have been created earlier than its parent -> recycled PID!
                            if cct < pct {
                                continue;
                            }
                        }
                        stack.push(k);
                    }
                }
            }
        }
        out
    }

    pub fn working_set_under(&self, root_pid: u32) -> u64 {
        self.pids_under(root_pid)
            .into_iter()
            .map(get_pid_working_set_bytes)
            .sum()
    }
}

/// Returns root_pid plus all live descendant PIDs in a single Toolhelp32 snapshot.
pub fn get_process_tree_pids(root_pid: u32) -> Vec<u32> {
    if root_pid == 0 {
        return Vec::new();
    }
    ProcessTreeMap::capture().pids_under(root_pid)
}

/// Applies Windows 11 EcoQoS Efficiency Mode + MEMORY_PRIORITY_LOW + Working Set Trim
/// for background tabs with zero feature loss, restoring NORMAL immediately on foreground.
/// When `guard` is provided, aborts cleanly if a newer tab-switch generation superseded this call.
pub fn set_process_tree_background_efficiency_guarded(
    root_pid: u32,
    background: bool,
    apply_eco_cpu: bool,
    guard: Option<(&std::sync::atomic::AtomicU32, u32)>,
) {
    set_process_tree_background_efficiency_filtered(
        root_pid,
        background,
        apply_eco_cpu,
        false,
        guard,
        None,
    );
}

pub fn set_process_tree_background_efficiency_filtered(
    root_pid: u32,
    background: bool,
    apply_eco_cpu: bool,
    exclude_webview2: bool,
    guard: Option<(&std::sync::atomic::AtomicU32, u32)>,
    eff_lock: Option<&std::sync::Mutex<()>>,
) {
    if root_pid == 0 {
        return;
    }
    if let Some((atom, expected)) = guard {
        if atom.load(Ordering::SeqCst) != expected {
            return;
        }
    }
    // Serialize priority/EcoQoS/working-set mutations per tab so rapid tab switches or detach()
    // can NEVER be overwritten out-of-order by an older background worker thread!
    let _serial = eff_lock.map(|m| m.lock().unwrap_or_else(|e| e.into_inner()));
    if let Some((atom, expected)) = guard {
        if atom.load(Ordering::SeqCst) != expected {
            return;
        }
    }
    let pids = ProcessTreeMap::capture().pids_under_filtered(root_pid, exclude_webview2);
    for pid in pids {
        if let Some((atom, expected)) = guard {
            if atom.load(Ordering::SeqCst) != expected {
                return;
            }
        }
        unsafe {
            let Ok(h) = OpenProcess(PROCESS_SET_INFORMATION | PROCESS_SET_QUOTA, false, pid) else {
                continue;
            };
            // Never evict working set or lower memory priority of active Music / audio-playing tabs -> zero tab-switch stutter!
            let eco_on = background && apply_eco_cpu;
            let mem = MEMORY_PRIORITY_INFORMATION {
                MemoryPriority: if eco_on {
                    MEMORY_PRIORITY_LOW
                } else {
                    MEMORY_PRIORITY_NORMAL
                },
            };
            let _ = SetProcessInformation(
                h,
                ProcessMemoryPriority,
                &mem as *const _ as *const c_void,
                size_of::<MEMORY_PRIORITY_INFORMATION>() as u32,
            );

            let pwr = PROCESS_POWER_THROTTLING_STATE {
                Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
                ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
                StateMask: if eco_on {
                    PROCESS_POWER_THROTTLING_EXECUTION_SPEED
                } else {
                    0
                },
            };
            let _ = SetProcessInformation(
                h,
                ProcessPowerThrottling,
                &pwr as *const _ as *const c_void,
                size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
            );

            let _ = SetPriorityClass(
                h,
                if eco_on {
                    BELOW_NORMAL_PRIORITY_CLASS
                } else {
                    NORMAL_PRIORITY_CLASS
                },
            );

            if eco_on {
                let _ = SetProcessWorkingSetSize(h, usize::MAX, usize::MAX);
            }
            let _ = CloseHandle(h);
        }
    }
}

pub fn set_process_tree_background_efficiency(root_pid: u32, background: bool, apply_eco_cpu: bool) {
    set_process_tree_background_efficiency_guarded(root_pid, background, apply_eco_cpu, None);
}

/// Applies Windows 11 EcoQoS + MEMORY_PRIORITY_LOW + Working Set Trim to explicit PID sets
/// (used by SharedWebEngine's per-renderer `GetProcessExtendedInfos` scheduler so active video/tabs
/// stay 100% NORMAL while inactive background renderers shed 150-400 MB RAM immediately!).
pub fn apply_pids_efficiency(
    normal_pids: &[u32],
    bg_eco_pids: &[u32],
    gentle_bg_only: bool,
    guard: Option<(&std::sync::atomic::AtomicU32, u32)>,
    eff_lock: Option<&std::sync::Mutex<()>>,
) {
    if normal_pids.is_empty() && bg_eco_pids.is_empty() {
        return;
    }
    if let Some((atom, expected)) = guard {
        if atom.load(Ordering::SeqCst) != expected {
            return;
        }
    }
    let _serial = eff_lock.map(|m| m.lock().unwrap_or_else(|e| e.into_inner()));
    if let Some((atom, expected)) = guard {
        if atom.load(Ordering::SeqCst) != expected {
            return;
        }
    }
    let self_pid = std::process::id();
    let apply_one = |pid: u32, bg: bool, gentle: bool| {
        if pid == 0 || pid == self_pid {
            return;
        }
        unsafe {
            let Ok(h) = OpenProcess(PROCESS_SET_INFORMATION | PROCESS_SET_QUOTA, false, pid) else {
                return;
            };
            let mem = MEMORY_PRIORITY_INFORMATION {
                MemoryPriority: if bg {
                    MEMORY_PRIORITY_LOW
                } else {
                    MEMORY_PRIORITY_NORMAL
                },
            };
            let _ = SetProcessInformation(
                h,
                ProcessMemoryPriority,
                &mem as *const _ as *const c_void,
                size_of::<MEMORY_PRIORITY_INFORMATION>() as u32,
            );
            let pwr = PROCESS_POWER_THROTTLING_STATE {
                Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
                ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
                StateMask: if bg {
                    PROCESS_POWER_THROTTLING_EXECUTION_SPEED
                } else {
                    0
                },
            };
            let _ = SetProcessInformation(
                h,
                ProcessPowerThrottling,
                &pwr as *const _ as *const c_void,
                size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
            );
            let _ = SetPriorityClass(
                h,
                if bg && !gentle {
                    BELOW_NORMAL_PRIORITY_CLASS
                } else {
                    NORMAL_PRIORITY_CLASS
                },
            );
            if bg {
                let _ = SetProcessWorkingSetSize(h, usize::MAX, usize::MAX);
            }
            let _ = CloseHandle(h);
        }
    };

    for &pid in normal_pids {
        if let Some((atom, expected)) = guard {
            if atom.load(Ordering::SeqCst) != expected {
                return;
            }
        }
        apply_one(pid, false, false);
    }
    for &pid in bg_eco_pids {
        if normal_pids.contains(&pid) {
            continue;
        }
        if let Some((atom, expected)) = guard {
            if atom.load(Ordering::SeqCst) != expected {
                return;
            }
        }
        apply_one(pid, true, gentle_bg_only);
    }
}

/// Gentle background RAM + Windows 11 EcoQoS trim for always-awake chat apps (e.g. fMess):
/// preserves `NORMAL_PRIORITY_CLASS` (no 15% CPU cap, no suspend) so push messages wake instantly
/// while trimming unused Working Set pages cleanly.
pub fn apply_process_tree_gentle_bg_trim(
    root_pid: u32,
    background: bool,
    exclude_webview2: bool,
    guard: Option<(&std::sync::atomic::AtomicU32, u32)>,
    eff_lock: Option<&std::sync::Mutex<()>>,
) {
    if root_pid == 0 {
        return;
    }
    let pids = ProcessTreeMap::capture().pids_under_filtered(root_pid, exclude_webview2);
    if background {
        apply_pids_efficiency(&[], &pids, true, guard, eff_lock);
    } else {
        apply_pids_efficiency(&pids, &[], true, guard, eff_lock);
    }
}

/// Remembers top-level `msedgewebview2.exe` browser roots `(pid, creation_time)` spawned by
/// shared-UDF child apps (`ChildSharedWebView2`) so surviving sibling apps can still restore NORMAL
/// priority / apply background trimming even after the original spawner app exits!
static CHILD_SHARED_WV2_ROOTS: OnceLock<Mutex<Vec<(u32, u64)>>> = OnceLock::new();

fn is_msedgewebview2_image(pid: u32) -> bool {
    get_process_image_path(pid)
        .map(|img| img.to_ascii_lowercase().ends_with("msedgewebview2.exe"))
        .unwrap_or(false)
}

fn discover_and_sync_shared_child_wv2_roots(
    map: &ProcessTreeMap,
    child_root_pids: &[u32],
    excluded: &[u32],
) -> Vec<u32> {
    let mut newly_found: Vec<(u32, u64)> = Vec::new();
    let mut ct_cache: HashMap<u32, Option<u64>> = HashMap::new();
    let mut get_ct = |pid: u32| -> Option<u64> {
        *ct_cache
            .entry(pid)
            .or_insert_with(|| get_process_creation_time(pid))
    };

    for &root in child_root_pids {
        if root == 0 {
            continue;
        }
        let mut visited: Vec<u32> = Vec::new();
        let mut stack = vec![root];
        while let Some(pid) = stack.pop() {
            if visited.contains(&pid) {
                continue;
            }
            visited.push(pid);
            if pid != root && !excluded.contains(&pid) && is_msedgewebview2_image(pid) {
                if let Some(ct) = get_ct(pid) {
                    if !newly_found.iter().any(|&(p, _)| p == pid) {
                        newly_found.push((pid, ct));
                    }
                }
                // Stop descending below the top-level browser root; `pids_under(root)` walks its children later.
                continue;
            }
            if let Some(kids) = map.children.get(&pid) {
                let parent_ct = get_ct(pid);
                for &k in kids {
                    if let (Some(pct), Some(cct)) = (parent_ct, get_ct(k)) {
                        if cct < pct {
                            continue;
                        }
                    }
                    stack.push(k);
                }
            }
        }
    }

    let store = CHILD_SHARED_WV2_ROOTS.get_or_init(|| Mutex::new(Vec::new()));
    let mut live_roots: Vec<u32> = Vec::new();
    if let Ok(mut guard) = store.lock() {
        for &(pid, ct) in &newly_found {
            if let Some(slot) = guard.iter_mut().find(|(p, _)| *p == pid) {
                slot.1 = ct;
            } else {
                guard.push((pid, ct));
            }
        }
        // Prune exited, excluded, or PID-reused entries (exact creation-time + image match).
        guard.retain(|&(pid, ct)| {
            !excluded.contains(&pid)
                && get_ct(pid) == Some(ct)
                && is_msedgewebview2_image(pid)
        });
        live_roots.extend(guard.iter().map(|&(p, _)| p));
    } else {
        live_roots.extend(newly_found.into_iter().map(|(p, _)| p));
    }
    live_roots
}

/// Captures any top-level `msedgewebview2.exe` browser roots currently parented under `child_root_pid`
/// right before a shared-UDF child app closes so surviving sibling apps retain EcoQoS/NORMAL control.
pub fn register_shared_child_wv2_roots(child_root_pid: u32) {
    if child_root_pid == 0 {
        return;
    }
    let map = ProcessTreeMap::capture();
    let _ = discover_and_sync_shared_child_wv2_roots(&map, &[child_root_pid], &[]);
}

/// Returns all live `msedgewebview2.exe` PIDs belonging to shared-UDF child apps (`ChildSharedWebView2`),
/// discovering roots under `child_root_pids` and retaining cached live roots whose original spawner exited,
/// while strictly excluding RustHub's own `SharedWebView2` browser tree (`exclude_root_pid`).
pub fn collect_shared_child_wv2_pids_with_map(
    map: &ProcessTreeMap,
    child_root_pids: &[u32],
    exclude_root_pid: u32,
) -> Vec<u32> {
    if child_root_pids.is_empty() {
        return Vec::new();
    }
    let excluded: Vec<u32> = if exclude_root_pid != 0 {
        map.pids_under(exclude_root_pid)
    } else {
        Vec::new()
    };
    let live_wv2_roots = discover_and_sync_shared_child_wv2_roots(map, child_root_pids, &excluded);
    let mut wv2_pids: Vec<u32> = Vec::new();
    for root in live_wv2_roots {
        for pid in map.pids_under(root) {
            if excluded.contains(&pid) || wv2_pids.contains(&pid) {
                continue;
            }
            if is_msedgewebview2_image(pid) {
                wv2_pids.push(pid);
            }
        }
    }
    wv2_pids
}

/// Applies gentle EcoQoS + Working Set trim (or restores NORMAL) specifically to `msedgewebview2.exe`
/// processes spawned by shared-child native apps (e.g. `ChildSharedWebView2` used by Tauri/Pake apps),
/// strictly excluding RustHub's own `SharedWebView2` browser tree (`exclude_root_pid`).
pub fn apply_shared_child_wv2_efficiency(
    child_root_pids: &[u32],
    exclude_root_pid: u32,
    background: bool,
    guard: Option<(&std::sync::atomic::AtomicU32, u32)>,
    eff_lock: Option<&std::sync::Mutex<()>>,
) {
    if child_root_pids.is_empty() {
        return;
    }
    let map = ProcessTreeMap::capture();
    let wv2_pids = collect_shared_child_wv2_pids_with_map(&map, child_root_pids, exclude_root_pid);
    if wv2_pids.is_empty() {
        return;
    }
    if background {
        apply_pids_efficiency(&[], &wv2_pids, true, guard, eff_lock);
    } else {
        apply_pids_efficiency(&wv2_pids, &[], true, guard, eff_lock);
    }
}

pub fn trim_self_memory() {
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

fn get_process_creation_time(pid: u32) -> Option<u64> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut creation = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        let ok = GetProcessTimes(h, &mut creation, &mut exit, &mut kernel, &mut user).is_ok();
        let _ = CloseHandle(h);
        if ok {
            Some(((creation.dwHighDateTime as u64) << 32) | (creation.dwLowDateTime as u64))
        } else {
            None
        }
    }
}

pub fn get_pid_working_set_bytes(pid: u32) -> u64 {
    if pid == 0 {
        return 0;
    }
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return 0;
        };
        let mut pmc: PROCESS_MEMORY_COUNTERS = zeroed();
        pmc.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        let ok = K32GetProcessMemoryInfo(h, &mut pmc, pmc.cb).as_bool();
        let _ = CloseHandle(h);
        if ok {
            pmc.WorkingSetSize as u64
        } else {
            0
        }
    }
}

/// Returns `(working_set_bytes, private_bytes, cpu_time_100ns)` for `pid` in a single `OpenProcess` call.
pub fn get_pid_memory_and_cpu(pid: u32) -> Option<(u64, u64, u64)> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut pmc: PROCESS_MEMORY_COUNTERS_EX = zeroed();
        pmc.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        let mem_ok = K32GetProcessMemoryInfo(
            h,
            &mut pmc as *mut PROCESS_MEMORY_COUNTERS_EX as *mut PROCESS_MEMORY_COUNTERS,
            pmc.cb,
        )
        .as_bool();
        let mut c = FILETIME::default();
        let mut e = FILETIME::default();
        let mut k = FILETIME::default();
        let mut u = FILETIME::default();
        let time_ok = GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u).is_ok();
        let _ = CloseHandle(h);
        if !mem_ok {
            return None;
        }
        let cpu_100ns = if time_ok {
            let kt = ((k.dwHighDateTime as u64) << 32) | (k.dwLowDateTime as u64);
            let ut = ((u.dwHighDateTime as u64) << 32) | (u.dwLowDateTime as u64);
            kt.saturating_add(ut)
        } else {
            0
        };
        Some((
            pmc.WorkingSetSize as u64,
            pmc.PrivateUsage as u64,
            cpu_100ns,
        ))
    }
}

/// Gently trims working-set pages for a list of PIDs (used by Resource Monitor "Giải phóng RAM ngay").
pub fn trim_pids_working_set(pids: &[u32]) {
    for &pid in pids {
        if pid == 0 {
            continue;
        }
        unsafe {
            if let Ok(h) = OpenProcess(
                PROCESS_SET_QUOTA | PROCESS_QUERY_LIMITED_INFORMATION,
                false,
                pid,
            ) {
                let _ = SetProcessWorkingSetSize(h, usize::MAX, usize::MAX);
                let _ = CloseHandle(h);
            }
        }
    }
}

pub fn get_process_tree_working_set_bytes(root_pid: u32) -> u64 {
    get_process_tree_pids(root_pid)
        .into_iter()
        .map(get_pid_working_set_bytes)
        .sum()
}

pub fn get_self_tree_working_set_bytes() -> u64 {
    unsafe { get_process_tree_working_set_bytes(GetCurrentProcessId()) }
}

type NtSuspendResumeFn = unsafe extern "system" fn(HANDLE) -> i32;

fn resolve_ntdll_fn(name: &[u8]) -> Option<NtSuspendResumeFn> {
    unsafe {
        let ntdll = to_wide("ntdll.dll");
        let h = GetModuleHandleW(PCWSTR(ntdll.as_ptr())).ok()?;
        let p = GetProcAddress(h, windows::core::PCSTR(name.as_ptr()))?;
        Some(std::mem::transmute(p))
    }
}

pub fn suspend_process_tree_filtered(root_pid: u32, exclude_webview2: bool) -> bool {
    let Some(nt_suspend) = resolve_ntdll_fn(b"NtSuspendProcess\0") else {
        return false;
    };
    let pids = ProcessTreeMap::capture().pids_under_filtered(root_pid, exclude_webview2);
    let mut any = false;
    for &pid in pids.iter().rev() {
        unsafe {
            if let Ok(h) = OpenProcess(PROCESS_SUSPEND_RESUME | PROCESS_SET_QUOTA, false, pid) {
                if nt_suspend(h) == 0 {
                    any = true;
                }
                let _ = SetProcessWorkingSetSize(h, usize::MAX, usize::MAX);
                let _ = CloseHandle(h);
            }
        }
    }
    any
}

pub fn suspend_process_tree(root_pid: u32) -> bool {
    suspend_process_tree_filtered(root_pid, false)
}

pub fn resume_process_tree_filtered(root_pid: u32, exclude_webview2: bool) {
    let Some(nt_resume) = resolve_ntdll_fn(b"NtResumeProcess\0") else {
        return;
    };
    for pid in ProcessTreeMap::capture().pids_under_filtered(root_pid, exclude_webview2) {
        unsafe {
            if let Ok(h) = OpenProcess(PROCESS_SUSPEND_RESUME, false, pid) {
                let _ = nt_resume(h);
                let _ = CloseHandle(h);
            }
        }
    }
}

pub fn resume_process_tree(root_pid: u32) {
    resume_process_tree_filtered(root_pid, false);
}

pub fn wait_pid_exit(pid: u32, timeout_ms: u32) -> bool {
    if pid == 0 {
        return true;
    }
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else {
            return true;
        };
        let res = WaitForSingleObject(h, timeout_ms);
        let _ = CloseHandle(h);
        res.0 == 0
    }
}

pub fn kill_process_tree_filtered(root_pid: u32, exclude_webview2: bool) {
    if root_pid == 0 {
        return;
    }
    let pids = ProcessTreeMap::capture().pids_under_filtered(root_pid, exclude_webview2);
    for &pid in pids.iter().rev() {
        unsafe {
            if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, pid) {
                let _ = TerminateProcess(h, 0);
                let _ = CloseHandle(h);
            }
        }
    }
}

pub fn kill_process_tree(root_pid: u32) {
    kill_process_tree_filtered(root_pid, false);
}

pub fn get_process_image_path(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            h,
            PROCESS_NAME_FORMAT(0),
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(h);
        if ok && len > 0 {
            Some(String::from_utf16_lossy(&buf[..len as usize]))
        } else {
            None
        }
    }
}

pub fn get_window_title(hwnd: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len as usize) + 2];
        let copied = GetWindowTextW(hwnd, &mut buf);
        if copied > 0 {
            String::from_utf16_lossy(&buf[..copied as usize])
        } else {
            String::new()
        }
    }
}

pub fn get_window_class(hwnd: HWND) -> String {
    unsafe {
        let mut buf = [0u16; 256];
        let n = GetClassNameW(hwnd, &mut buf);
        if n > 0 {
            String::from_utf16_lossy(&buf[..n as usize])
        } else {
            String::new()
        }
    }
}

pub fn get_window_pid(hwnd: HWND) -> u32 {
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        pid
    }
}

pub fn get_window_style(hwnd: HWND) -> isize {
    unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) }
}

pub fn get_window_exstyle(hwnd: HWND) -> isize {
    unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) }
}

pub fn set_window_long(hwnd: HWND, idx: WINDOW_LONG_PTR_INDEX, val: isize) -> isize {
    unsafe { SetWindowLongPtrW(hwnd, idx, val) }
}

pub fn suppress_child_tray_icons(child_pid: u32) -> bool {
    if child_pid == 0 {
        return false;
    }
    struct Ctx {
        target_pid: u32,
        suppressed: bool,
    }
    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut Ctx);
        if get_window_pid(hwnd) == ctx.target_pid {
            let cls = get_window_class(hwnd);
            if cls.eq_ignore_ascii_case("tray_icon_app") {
                let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                ctx.suppressed = true;
            }
        }
        BOOL(1)
    }
    let mut ctx = Ctx {
        target_pid: child_pid,
        suppressed: false,
    };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut _ as isize));
    }
    if ctx.suppressed {
        refresh_notification_area();
    }
    ctx.suppressed
}

pub fn refresh_notification_area() {
    unsafe {
        let tray_cls = to_wide("Shell_TrayWnd");
        if let Ok(tray) = FindWindowW(PCWSTR(tray_cls.as_ptr()), PCWSTR::null()) {
            let tn = to_wide("TrayNotifyWnd");
            if let Ok(notify) = FindWindowExW(tray, HWND::default(), PCWSTR(tn.as_ptr()), PCWSTR::null()) {
                let sp = to_wide("SysPager");
                let parent = FindWindowExW(notify, HWND::default(), PCWSTR(sp.as_ptr()), PCWSTR::null())
                    .unwrap_or(notify);
                let tb_cls = to_wide("ToolbarWindow32");
                if let Ok(tb) = FindWindowExW(parent, HWND::default(), PCWSTR(tb_cls.as_ptr()), PCWSTR::null()) {
                    sweep_toolbar(tb);
                }
            }
        }
        let ov_cls = to_wide("NotifyIconOverflowWindow");
        if let Ok(ov) = FindWindowW(PCWSTR(ov_cls.as_ptr()), PCWSTR::null()) {
            let tb_cls = to_wide("ToolbarWindow32");
            if let Ok(tb) = FindWindowExW(ov, HWND::default(), PCWSTR(tb_cls.as_ptr()), PCWSTR::null()) {
                sweep_toolbar(tb);
            }
        }
    }
}

unsafe fn sweep_toolbar(tb: HWND) {
    let mut r = RECT::default();
    if GetClientRect(tb, &mut r).is_err() {
        return;
    }
    let mut y = 0;
    while y < r.bottom {
        let mut x = 0;
        while x < r.right {
            let lp = ((y as isize) << 16) | ((x as isize) & 0xFFFF);
            let _ = PostMessageW(tb, WM_MOUSEMOVE, WPARAM(0), LPARAM(lp));
            x += 8;
        }
        y += 8;
    }
}

pub fn send_media_key(vk: VIRTUAL_KEY) {
    unsafe {
        let inputs = [
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: vk,
                        wScan: 0,
                        dwFlags: KEYEVENTF_EXTENDEDKEY,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: vk,
                        wScan: 0,
                        dwFlags: KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
        ];
        let _ = SendInput(&inputs, size_of::<INPUT>() as i32);
    }
}

pub fn send_media_play_pause() {
    send_media_key(VK_MEDIA_PLAY_PAUSE);
}
pub fn send_media_next() {
    send_media_key(VK_MEDIA_NEXT_TRACK);
}
pub fn send_media_prev() {
    send_media_key(VK_MEDIA_PREV_TRACK);
}

pub fn get_file_version(path: &str) -> Option<String> {
    let w = to_wide(path);
    unsafe {
        let mut handle = 0u32;
        let sz = GetFileVersionInfoSizeW(PCWSTR(w.as_ptr()), Some(&mut handle));
        if sz == 0 {
            return None;
        }
        let mut buf = vec![0u32; ((sz as usize) + 3) / 4];
        if GetFileVersionInfoW(
            PCWSTR(w.as_ptr()),
            0,
            sz,
            buf.as_mut_ptr() as *mut c_void,
        )
        .is_err()
        {
            return None;
        }
        // Query VS_FIXEDFILEINFO at root "\"
        let root = to_wide("\\");
        let mut ptr: *mut c_void = std::ptr::null_mut();
        let mut len = 0u32;
        if VerQueryValueW(
            buf.as_ptr() as *const c_void,
            PCWSTR(root.as_ptr()),
            &mut ptr,
            &mut len,
        )
        .as_bool()
            && !ptr.is_null()
            && len >= 52
        {
            // VS_FIXEDFILEINFO offsets (read_unaligned avoids any alignment UB regardless of VerQueryValueW pointer alignment):
            // dwFileVersionMS = u32[2], dwFileVersionLS = u32[3], dwProductVersionMS = u32[4], dwProductVersionLS = u32[5]
            let p = ptr as *const u32;
            let file_ms = std::ptr::read_unaligned(p.add(2));
            let file_ls = std::ptr::read_unaligned(p.add(3));
            let prod_ms = std::ptr::read_unaligned(p.add(4));
            let prod_ls = std::ptr::read_unaligned(p.add(5));
            let (ms, ls) = if prod_ms != 0 || prod_ls != 0 {
                (prod_ms, prod_ls)
            } else {
                (file_ms, file_ls)
            };
            let major = (ms >> 16) & 0xFFFF;
            let minor = ms & 0xFFFF;
            let build = (ls >> 16) & 0xFFFF;
            let rev = ls & 0xFFFF;
            if rev > 0 {
                return Some(format!("{major}.{minor}.{build}.{rev}"));
            } else if major > 0 || minor > 0 || build > 0 {
                return Some(format!("{major}.{minor}.{build}"));
            }
        }
    }
    None
}

/// Resolves a dropped `.exe` or `.lnk` file into `(exe_path, args, suggested_name)`.
pub fn resolve_shortcut_or_exe(file_path: &str) -> Option<(String, String, String)> {
    let p = Path::new(file_path);
    let ext = p.extension()?.to_string_lossy().to_lowercase();
    if ext == "exe" {
        if !p.is_file() {
            return None;
        }
        let name = p
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "App".into());
        return Some((file_path.to_string(), String::new(), name));
    }
    if ext == "lnk" {
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            let persist: IPersistFile = windows::core::Interface::cast(&link).ok()?;
            let w = to_wide(file_path);
            persist.Load(PCWSTR(w.as_ptr()), STGM_READ).ok()?;
            let mut target = vec![0u16; MAX_PATH as usize * 2];
            let mut fd = zeroed();
            link.GetPath(&mut target, &mut fd, SLGP_UNCPRIORITY.0 as u32).ok()?;
            let exe = from_wide_slice(&target);
            if exe.is_empty() || !exe.to_lowercase().ends_with(".exe") || !Path::new(&exe).is_file() {
                return None;
            }
            let mut args_buf = vec![0u16; 1024];
            let _ = link.GetArguments(&mut args_buf);
            let args = from_wide_slice(&args_buf);
            let name = p
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "App".into());
            return Some((exe, args, name));
        }
    }
    None
}

pub fn format_ram_mb(bytes: u64) -> String {
    let mb = (bytes as f64) / (1024.0 * 1024.0);
    if mb >= 1024.0 {
        format!("{:.2} GB", mb / 1024.0)
    } else {
        format!("{:.1} MB", mb)
    }
}

pub fn cleanup_old_hotswap_binaries() {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for name in ["RustHub.old.exe", "RustHub.old2.exe", "RustHub.old3.exe"] {
                let p = dir.join(name);
                if p.exists() {
                    let _ = std::fs::remove_file(p);
                }
            }
        }
    }
}

/// Converts a canonicalized Windows path into lowercase Win32 form matching `QueryFullProcessImageNameW`:
/// `\\?\UNC\server\share\app.exe` -> `\\server\share\app.exe`, `\\?\C:\dir\app.exe` -> `c:\dir\app.exe`.
pub fn strip_extended_path_prefix_lower(raw: &str) -> String {
    let lower = raw.to_lowercase();
    if let Some(unc_rest) = lower.strip_prefix(r"\\?\unc\") {
        format!(r"\\{unc_rest}")
    } else if let Some(local_rest) = lower.strip_prefix(r"\\?\") {
        local_rest.to_string()
    } else {
        lower
    }
}

pub fn normalize_exe_path_for_match(exe_path: &str) -> String {
    match std::fs::canonicalize(exe_path) {
        Ok(p) => strip_extended_path_prefix_lower(&p.to_string_lossy()),
        Err(_) => strip_extended_path_prefix_lower(exe_path),
    }
}

pub fn is_process_running_by_exe(exe_path: &str) -> bool {
    let target_clean = normalize_exe_path_for_match(exe_path);
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return false;
        };
        let mut pe: PROCESSENTRY32W = zeroed();
        pe.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut found = false;
        if Process32FirstW(snap, &mut pe).is_ok() {
            loop {
                if let Some(img) = get_process_image_path(pe.th32ProcessID) {
                    if strip_extended_path_prefix_lower(&img) == target_clean {
                        found = true;
                        break;
                    }
                }
                if Process32NextW(snap, &mut pe).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
        found
    }
}

pub fn kill_processes_by_exe(exe_path: &str) {
    let target = normalize_exe_path_for_match(exe_path);
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return;
        };
        let mut pe: PROCESSENTRY32W = zeroed();
        pe.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut pids = Vec::new();
        if Process32FirstW(snap, &mut pe).is_ok() {
            loop {
                if let Some(img) = get_process_image_path(pe.th32ProcessID) {
                    if strip_extended_path_prefix_lower(&img) == target {
                        pids.push(pe.th32ProcessID);
                    }
                }
                if Process32NextW(snap, &mut pe).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
        for pid in pids {
            kill_process_tree(pid);
        }
    }
}

/// Subtle non-intrusive Windows taskbar glow when a background chat/social tab (fMess, Messenger, etc.)
/// receives a new unread notification while RustHub is not in the foreground.
pub fn flash_taskbar_subtle(hwnd: HWND) {
    if hwnd.0.is_null() {
        return;
    }
    unsafe {
        let fwi = FLASHWINFO {
            cbSize: size_of::<FLASHWINFO>() as u32,
            hwnd,
            dwFlags: FLASHW_TRAY | FLASHW_TIMERNOFG,
            uCount: 3,
            dwTimeout: 0,
        };
        let _ = FlashWindowEx(&fwi);
    }
}

#[repr(C)]
struct WnfStateName {
    data: [u32; 2],
}

type NtQueryWnfStateDataFn = unsafe extern "system" fn(
    state_name: *const WnfStateName,
    type_id: *const c_void,
    explicit_scope: *const c_void,
    change_stamp: *mut u32,
    buffer: *mut c_void,
    buffer_size: *mut u32,
) -> i32;

fn query_wnf_quiet_hours_profile() -> Option<u32> {
    static NT_QUERY_WNF: OnceLock<Option<NtQueryWnfStateDataFn>> = OnceLock::new();
    let func = (*NT_QUERY_WNF.get_or_init(|| unsafe {
        let ntdll = to_wide("ntdll.dll");
        let Ok(h_ntdll) = GetModuleHandleW(PCWSTR(ntdll.as_ptr())) else {
            return None;
        };
        let proc = GetProcAddress(h_ntdll, windows::core::PCSTR(b"NtQueryWnfStateData\0".as_ptr()))?;
        Some(std::mem::transmute::<_, NtQueryWnfStateDataFn>(proc))
    }))?;

    // WNF_SHEL_QUIETHOURS_ACTIVE_PROFILE_CHANGED (0 = Off, 1 = Priority Only / DND ON, 2 = Alarms Only)
    let state_name = WnfStateName {
        data: [0xA3BF_1C75, 0x0D83_063E],
    };
    let mut change_stamp: u32 = 0;
    let mut buffer: u32 = 0;
    let mut buffer_size: u32 = size_of::<u32>() as u32;
    let status = unsafe {
        func(
            &state_name,
            std::ptr::null(),
            std::ptr::null(),
            &mut change_stamp,
            (&mut buffer as *mut u32).cast(),
            &mut buffer_size,
        )
    };
    if status >= 0 && buffer_size >= size_of::<u32>() as u32 {
        Some(buffer)
    } else {
        None
    }
}

fn read_hkcu_dword(subkey: &str, value_name: &str) -> Option<u32> {
    unsafe {
        let subkey_w = to_wide(subkey);
        let value_w = to_wide(value_name);
        let mut data: u32 = 0;
        let mut data_size: u32 = size_of::<u32>() as u32;
        let err = RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            PCWSTR(value_w.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut data as *mut u32).cast()),
            Some(&mut data_size),
        );
        if err.is_ok() && data_size == size_of::<u32>() as u32 {
            Some(data)
        } else {
            None
        }
    }
}

/// Evaluates whether Windows Do Not Disturb / Quiet Hours / global toast suppression is active.
/// Explicitly ignores `QUNS_BUSY` (2) because Windows 11 reports it transiently on desktop overlays/snips.
pub(crate) fn evaluate_dnd_signals(
    wnf_quiet_profile: Option<u32>,
    quns: i32,
    toast_enabled: Option<u32>,
    noc_global_toasts: Option<u32>,
) -> bool {
    if wnf_quiet_profile.is_some_and(|v| v != 0) {
        return true;
    }
    if quns == QUNS_RUNNING_D3D_FULL_SCREEN.0
        || quns == QUNS_PRESENTATION_MODE.0
        || quns == QUNS_QUIET_TIME.0
    {
        return true;
    }
    toast_enabled == Some(0) || noc_global_toasts == Some(0)
}

/// Returns `true` when Windows Do Not Disturb (Focus Assist / Quiet Hours / disabled toasts) is currently active.
pub fn is_windows_dnd_active() -> bool {
    let wnf = query_wnf_quiet_hours_profile();
    let quns = unsafe { SHQueryUserNotificationState().map(|s| s.0).unwrap_or(-1) };
    let toast_enabled = read_hkcu_dword(
        r"Software\Microsoft\Windows\CurrentVersion\PushNotifications",
        "ToastEnabled",
    );
    let noc_global = read_hkcu_dword(
        r"Software\Microsoft\Windows\CurrentVersion\Notifications\Settings",
        "NOC_GLOBAL_SETTING_TOASTS_ENABLED",
    );
    evaluate_dnd_signals(wnf, quns, toast_enabled, noc_global)
}

pub fn set_game_mode_notif_suppressed(suppressed: bool) {
    GAME_MODE_NOTIF_SUPPRESS.store(suppressed, Ordering::Relaxed);
}

/// Returns `true` when floating notification popups must be suppressed (Windows DND active OR fullscreen game active).
pub fn should_suppress_toast_popups() -> bool {
    is_windows_dnd_active() || GAME_MODE_NOTIF_SUPPRESS.load(Ordering::Relaxed)
}

/// Plays the standard non-blocking Windows notification sound alias asynchronously (zero floating UI).
/// Debounced by 1500 ms so notification bursts do not stack chimes.
pub fn play_notification_sound_async() {
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let prev = LAST_DND_CHIME_MS.load(Ordering::Relaxed);
    if now_ms.saturating_sub(prev) < 1500 {
        return;
    }
    if LAST_DND_CHIME_MS
        .compare_exchange(prev, now_ms, Ordering::Relaxed, Ordering::Relaxed)
        .is_err()
    {
        return;
    }
    std::thread::spawn(|| unsafe {
        let alias = to_wide("Notification.Default");
        let _ = PlaySoundW(
            PCWSTR(alias.as_ptr()),
            None,
            SND_ALIAS | SND_ASYNC | SND_NODEFAULT,
        );
    });
}

#[allow(unused_variables)]
pub fn lresult_zero() -> LRESULT {
    LRESULT(0)
}

/// Detects whether a third-party fullscreen or borderless-fullscreen game/application currently occupies
/// the user's screen so RustHub can immediately yield GPU VRAM, CPU, and RAM during gaming.
/// Explicitly ignores RustHub itself, docked/owned windows, and standard Windows desktop/shell hosts.
pub(crate) fn is_non_game_fullscreen_candidate(
    exe_name_lower: &str,
    class_name: &str,
    ex_style: u32,
) -> bool {
    const WS_EX_TOOLWINDOW_BIT: u32 = 0x0000_0080;
    const WS_EX_TRANSPARENT_BIT: u32 = 0x0000_0020;
    const WS_EX_LAYERED_BIT: u32 = 0x0008_0000;
    if (ex_style & (WS_EX_TOOLWINDOW_BIT | WS_EX_TRANSPARENT_BIT | WS_EX_LAYERED_BIT)) != 0 {
        return true;
    }
    if matches!(
        class_name,
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Windows.UI.Core.CoreWindow"
            | "NotifyIconOverflowWindow"
            | "MultitaskingViewFrame"
            | "Xaml_WindowedPopupClass"
            | "Microsoft.UI.Content.PopupWindowSiteBridge"
            | "PopupWindowSiteBridge"
            | "ForegroundStaging"
            | "SysShadow"
            | "CEF-OSC-WIDGET"
    ) || class_name.contains("ScreenClipping")
        || class_name.contains("Snipping")
    {
        return true;
    }
    matches!(
        exe_name_lower,
        "screenclippinghost.exe"
            | "snippingtool.exe"
            | "shellexperiencehost.exe"
            | "startmenuexperiencehost.exe"
            | "searchhost.exe"
            | "lockapp.exe"
            | "textinputhost.exe"
            | "applicationframehost.exe"
            | "gamebar.exe"
            | "explorer.exe"
            | "dwm.exe"
            | "sharex.exe"
            | "lightshot.exe"
            | "greenshot.exe"
            | "flameshot.exe"
            | "picpick.exe"
            | "fscapture.exe"
            | "snagit32.exe"
            | "snagit64.exe"
            | "obs64.exe"
            | "obs32.exe"
            | "nvidia overlay.exe"
            | "nvsphelper64.exe"
            | "zalo.exe"
            | "rusthub.exe"
    )
}

pub fn is_fullscreen_game_active(hub_hwnd: HWND, own_pids: &[u32]) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() || !IsWindow(fg).as_bool() || IsIconic(fg).as_bool() || !IsWindowVisible(fg).as_bool() {
            return false;
        }
        if !hub_hwnd.0.is_null()
            && (fg == hub_hwnd
                || IsChild(hub_hwnd, fg).as_bool()
                || GetAncestor(fg, GA_ROOTOWNER) == hub_hwnd)
        {
            return false;
        }
        let mut fg_pid = 0u32;
        let _ = GetWindowThreadProcessId(fg, Some(&mut fg_pid));
        if fg_pid != 0 && (fg_pid == GetCurrentProcessId() || own_pids.contains(&fg_pid)) {
            return false;
        }

        let mut cls_buf = [0u16; 128];
        let clen = GetClassNameW(fg, &mut cls_buf);
        let cls = if clen > 0 {
            String::from_utf16_lossy(&cls_buf[..clen as usize])
        } else {
            String::new()
        };
        let exe_lower = if fg_pid != 0 {
            get_process_image_path(fg_pid)
                .and_then(|p| {
                    Path::new(&p)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_ascii_lowercase())
                })
                .unwrap_or_default()
        } else {
            String::new()
        };
        let ex_style = GetWindowLongPtrW(fg, GWL_EXSTYLE) as u32;
        if is_non_game_fullscreen_candidate(&exe_lower, &cls, ex_style) {
            return false;
        }

        // Only trust exclusive D3D fullscreen from SHQueryUserNotificationState — NEVER QUNS_BUSY
        // or QUNS_PRESENTATION_MODE, which fire on Win+Shift+S screenshot snips and overlays!
        if let Ok(state) = SHQueryUserNotificationState() {
            if state == QUNS_RUNNING_D3D_FULL_SCREEN {
                return true;
            }
        }

        // Borderless-fullscreen games often leave QUNS_ACCEPTS_NOTIFICATIONS while covering >=98% of rcMonitor.
        let mut wr = RECT::default();
        if GetWindowRect(fg, &mut wr).is_err() {
            return false;
        }
        let hmon = MonitorFromWindow(fg, MONITOR_DEFAULTTONULL);
        if hmon.0.is_null() {
            return false;
        }
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(hmon, &mut mi).as_bool() {
            return false;
        }
        let mw = (mi.rcMonitor.right - mi.rcMonitor.left).max(1);
        let mh = (mi.rcMonitor.bottom - mi.rcMonitor.top).max(1);
        let ww = wr.right - wr.left;
        let wh = wr.bottom - wr.top;
        if ww >= (mw * 98) / 100
            && wh >= (mh * 98) / 100
            && wr.left <= mi.rcMonitor.left + 8
            && wr.top <= mi.rcMonitor.top + 8
            && !IsZoomed(fg).as_bool()
        {
            // Exclude normal maximized desktop windows that have a standard caption bar
            let style = GetWindowLongPtrW(fg, GWL_STYLE) as u32;
            const WS_CAPTION_BITS: u32 = 0x00C0_0000; // WS_BORDER | WS_DLGFRAME
            if (style & WS_CAPTION_BITS) != WS_CAPTION_BITS {
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    #[test]
    fn extended_and_unc_path_normalization_matches_win32_image_paths() {
        assert_eq!(
            strip_extended_path_prefix_lower(r"\\?\UNC\FileServer\Apps\fMess.exe"),
            r"\\fileserver\apps\fmess.exe"
        );
        assert_eq!(
            strip_extended_path_prefix_lower(r"\\?\C:\Users\nctvi\RustHub\RustHub.exe"),
            r"c:\users\nctvi\rusthub\rusthub.exe"
        );
        assert_eq!(
            strip_extended_path_prefix_lower(r"\\FileServer\Apps\fMess.exe"),
            r"\\fileserver\apps\fmess.exe"
        );
    }

    #[test]
    fn tab_job_drop_clears_kill_on_close_so_detached_child_survives() {
        let mut child = Command::new("cmd.exe")
            .args(["/C", "ping -n 4 127.0.0.1 >nul"])
            .creation_flags(0x0800_0000)
            .spawn()
            .expect("spawn helper child");
        let pid = child.id();
        {
            let job = TabCpuCapJob::create_for_pid(pid, true).expect("create job");
            drop(job); // Drop clears KILL_ON_JOB_CLOSE before CloseHandle!
        }
        std::thread::sleep(std::time::Duration::from_millis(120));
        let still_running = child.try_wait().expect("try_wait").is_none();
        let _ = child.kill();
        let _ = child.wait();
        assert!(still_running, "detached child must survive TabCpuCapJob drop");
    }

    #[test]
    fn screenshot_and_overlay_windows_never_trigger_game_mode() {
        assert!(is_non_game_fullscreen_candidate("screenclippinghost.exe", "Microsoft.UI.Content.PopupWindowSiteBridge", 0));
        assert!(is_non_game_fullscreen_candidate("snippingtool.exe", "SnippingWindow", 0));
        assert!(is_non_game_fullscreen_candidate("lightshot.exe", "Lightshot", 0));
        assert!(is_non_game_fullscreen_candidate("unknownoverlay.exe", "CustomOverlay", 0x0000_0080)); // WS_EX_TOOLWINDOW
        assert!(is_non_game_fullscreen_candidate("unknownoverlay.exe", "CustomOverlay", 0x0008_0000)); // WS_EX_LAYERED
        assert!(!is_non_game_fullscreen_candidate("valorant-win64-shipping.exe", "UnrealWindow", 0x0004_0000));
    }

    #[test]
    fn dnd_detection_respects_wnf_quns_and_registry_without_quns_busy_false_positives() {
        // Windows 11 Do Not Disturb (Priority Only = 1, Alarms Only = 2) -> active even when QUNS is normal or QUNS_BUSY
        assert!(evaluate_dnd_signals(Some(1), 5, Some(1), None));
        assert!(evaluate_dnd_signals(Some(2), 2, Some(1), Some(1)));

        // Desktop normal (WNF = 0, QUNS_ACCEPTS_NOTIFICATIONS = 5, or QUNS_BUSY = 2) -> NOT DND
        assert!(!evaluate_dnd_signals(Some(0), 5, Some(1), Some(1)));
        assert!(!evaluate_dnd_signals(Some(0), 2, Some(1), None));
        assert!(!evaluate_dnd_signals(None, 2, None, None));

        // Legacy/FullScreen/QuietTime QUNS signals -> active
        assert!(evaluate_dnd_signals(Some(0), QUNS_QUIET_TIME.0, Some(1), None));
        assert!(evaluate_dnd_signals(Some(0), QUNS_PRESENTATION_MODE.0, Some(1), None));
        assert!(evaluate_dnd_signals(Some(0), QUNS_RUNNING_D3D_FULL_SCREEN.0, Some(1), None));

        // Windows Settings global Toast disabled -> active
        assert!(evaluate_dnd_signals(Some(0), 5, Some(0), None));
        assert!(evaluate_dnd_signals(Some(0), 5, Some(1), Some(0)));
    }
}
