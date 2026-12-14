use crate::adblock;
use crate::audio;
use crate::config::{HubAppEntry, HubConfig};
use crate::d2d::{
    pt_in_rect, AppCardVisual, CatalogCardVisual, D2dTheme, HubLayoutRects, HubRenderState,
    Renderer, TabVisualItem,
};
use crate::dialogs;
use crate::dock::{enum_attachable_windows, LaunchResultMsg, TabInstance, TabState, WM_LAUNCH_RESULT};
use crate::favicon::WM_FAVICON_READY;
use crate::history::{BrowsingHistory, HistoryEntry, HistoryPopup, WM_HISTORY_POPUP_CMD};
use crate::monitor::{
    MonitorController, MonitorNativeTabTarget, MonitorTargets, MonitorWebTabTarget,
    MONITOR_ACT_SLEEP_BG, MONITOR_ACT_TRIM_RAM, WM_MONITOR_ACTION, WM_MONITOR_CLOSED,
    WM_MONITOR_REFRESH_TARGETS,
};
use crate::preview::{FloatingTooltip, TabPreviewPopup};
use crate::store::{
    self, CatalogAppItem, GitHubReleaseInfo, UpdateCheckResult,
};
use crate::sys::{
    adjust_maximized_rect_for_autohide_taskbar, apply_dwm_dark_chrome,
    clamp_window_rect_to_work_area, ensure_hub_job_object, flash_taskbar_subtle, format_ram_mb,
    kill_process_tree_filtered, monitor_dpi_scale_for_point, monitor_full_rect_for_window,
    monitor_work_area_for_point, monitor_work_area_for_rect, monitor_work_area_for_window,
    rect_visible_on_any_monitor, refresh_notification_area, resolve_shortcut_or_exe,
    restore_pid_normal_fast, send_media_next, send_media_play_pause, send_media_prev,
    set_dwm_corner_pref, to_wide, trim_self_memory, wait_pid_exit, window_dpi_scale,
    ProcessTreeMap, DWMWCP_DONOTROUND, DWMWCP_ROUND,
};
use crate::tray::{
    load_hub_icons, show_tray_context_menu, TrayHost, CMD_TRAY_EXIT, CMD_TRAY_MEDIA_NEXT,
    CMD_TRAY_MEDIA_PLAY, CMD_TRAY_MEDIA_PREV, CMD_TRAY_MUTE_AUDIO, CMD_TRAY_OPEN_HUB,
    CMD_TRAY_SETTINGS, WM_TRAY_ICON,
};
use crate::webview::{
    NewWebTabRequest, SharedWebEngine, WebTabSlot, WM_ADBLOCK_ENGINE_READY,
    WM_WEBVIEW_BROWSER_EXITED, WM_WEBVIEW_COSMETIC_PICKED, WM_WEBVIEW_DRAIN_NOTIFS,
    WM_WEBVIEW_ENV_READY, WM_WEBVIEW_FOCUS_TAB, WM_WEBVIEW_FULLSCREEN, WM_WEBVIEW_NEW_TAB,
    WM_WEBVIEW_PREV_EXITED, WM_WEBVIEW_SB_RESULT, WM_WEBVIEW_TAB_READY, WM_WEBVIEW_TAB_STATE,
    WM_WEBVIEW_TAB_SUSPEND_DONE, WM_WEBVIEW_TAB_SUSPEND_RETRY,
};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::mem::ManuallyDrop;
use std::ops::{Deref, DerefMut};
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, ClientToScreen, CreateFontW, CreateSolidBrush, DeleteObject, EndPaint,
    GetMonitorInfoW, InvalidateRect, MonitorFromRect, MonitorFromWindow, ScreenToClient,
    SetBkColor, SetTextColor, CLEARTYPE_QUALITY, DEFAULT_CHARSET, DEFAULT_PITCH, FF_DONTCARE,
    FW_NORMAL, HBRUSH, HDC, HFONT, MONITORINFO, MONITOR_DEFAULTTONEAREST, PAINTSTRUCT,
};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetAsyncKeyState, GetCapture, GetFocus, GetKeyState, RegisterHotKey,
    ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, UnregisterHotKey, HOT_KEY_MODIFIERS,
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE,
    VK_LBUTTON, VK_RBUTTON, VK_RETURN,
};
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GetAncestor, GetClientRect, GetDlgCtrlID, GetForegroundWindow, GetLastActivePopup,
    GetMessageW, GetParent, GetSystemMetrics, GetWindow, GetWindowLongPtrW, GetWindowPlacement,
    GetWindowRect, GetWindowTextLengthW, GetWindowTextW, IsChild, IsHungAppWindow, IsIconic,
    IsWindow, IsWindowVisible, IsZoomed, KillTimer, LoadCursorW, PostMessageW, PostQuitMessage,
    RegisterClassExW, RegisterWindowMessageW, SendMessageW, SetForegroundWindow, SetTimer,
    SetWindowLongPtrW, SetWindowPlacement, SetWindowPos, SetWindowTextW, ShowWindow,
    TranslateMessage, CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, ES_AUTOHSCROLL,
    EVENT_SYSTEM_FOREGROUND, GA_ROOT, GA_ROOTOWNER, GWLP_USERDATA, GWLP_WNDPROC, GWL_STYLE,
    GW_OWNER, HMENU, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT, HTRIGHT,
    HTTOP, HTTOPLEFT, HTTOPRIGHT, HWND_TOP, IDC_ARROW, MINMAXINFO, MSG, NCCALCSIZE_PARAMS,
    SC_MAXIMIZE, SC_MINIMIZE, SC_RESTORE, SM_SWAPBUTTON, SWP_FRAMECHANGED, SWP_HIDEWINDOW,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW,
    SW_HIDE, SW_MAXIMIZE,
    SW_RESTORE, SW_SHOW, SW_SHOWMAXIMIZED, SW_SHOWMINNOACTIVE, WINDOWPLACEMENT, WINDOWPOS,
    WINEVENT_OUTOFCONTEXT, WM_ACTIVATE, WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE, WM_COMMAND,
    WM_COPYDATA, WM_CTLCOLOREDIT, WM_DESTROY, WM_DPICHANGED, WM_DROPFILES, WM_ENDSESSION,
    WM_ERASEBKGND, WM_EXITSIZEMOVE, WM_GETMINMAXINFO, WM_HOTKEY, WM_INPUT, WM_KEYDOWN,
    WM_KILLFOCUS, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_MOVE, WM_NCCALCSIZE, WM_NCHITTEST, WM_NCLBUTTONDOWN, WM_NCMBUTTONDOWN,
    WM_NCRBUTTONDOWN, WM_PAINT, WM_QUERYENDSESSION, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETFONT,
    WM_SETICON, WM_SIZE, WM_SYSCHAR, WM_SYSCOMMAND, WM_SYSKEYDOWN, WM_TIMER, WM_USER,
    WM_WINDOWPOSCHANGED,
    WM_WINDOWPOSCHANGING, WNDCLASSEXW, WPF_RESTORETOMAXIMIZED, WS_CHILD, WS_CLIPCHILDREN,
    WS_CLIPSIBLINGS, WS_MAXIMIZE, WS_MINIMIZE, WS_OVERLAPPEDWINDOW, WS_POPUP, WS_TABSTOP,
    WS_VISIBLE,
};

pub const HUB_CLASS_NAME: &str = "RustHubMainWindowV6";
const RESIZE_BORDER: i32 = 6;
const MIN_WIN_W: i32 = 860;
const MIN_WIN_H: i32 = 560;

const TIMER_HEALTH: usize = 1;
const TIMER_TRIM: usize = 2;
const TIMER_PREVIEW: usize = 3;
const TIMER_WEB_ENV_IDLE: usize = 4;
const TIMER_ADBLOCK_BADGE: usize = 5;
const TIMER_WEB_EFF: usize = 6;
const TIMER_DEFERRED_DRAIN: usize = 7;
const WM_STORE_EVENT: u32 = WM_USER + 230;
const WM_FG_CHANGED: u32 = WM_USER + 231;
const WM_RUN_MODAL: u32 = WM_USER + 232;
const WM_AUDIO_SNAPSHOT: u32 = WM_USER + 233;
const WM_SYNC_PROCESS_EFFICIENCY: u32 = WM_USER + 237;
const WM_DEFERRED_FOCUS_ACTIVE: u32 = WM_USER + 245;
const WM_DRAIN_DEFERRED: u32 = WM_USER + 246;
const WM_DEFERRED_LAYOUT_SYNC: u32 = WM_USER + 247;
const WM_ADDR_BAR_ACTION: u32 = WM_USER + 248;

const IDC_ADDR_EDIT: isize = 3101;
const IDC_HIST_EDIT: isize = 3102;
const EM_SETSEL_MSG: u32 = 0x00B1;
const EM_SETCUEBANNER_MSG: u32 = 0x1501;
const EN_SETFOCUS_CODE: u32 = 0x0100;
const EN_KILLFOCUS_CODE: u32 = 0x0200;
const EN_CHANGE_CODE: u32 = 0x0300;
const ADDR_EDIT_BG_BGR: u32 = 0x002B_2B2B; // #2B2B2B (Edge Dark URL & Search Pill)
const ADDR_EDIT_FG_BGR: u32 = 0x00F5_F5F7; // #F5F5F7

thread_local! {
    /// Cached `(addr_edit_hwnd, hist_edit_hwnd, dark_edit_bg_brush)` so synchronous `WM_CTLCOLOREDIT`
    /// during `SetWindowTextW` under an active `RefCell<HubApp>` mutable borrow never flashes white!
    static ADDR_EDIT_COLOR: Cell<(isize, isize, isize)> = const { Cell::new((0, 0, 0)) };
}

struct HubMutGuard<'a> {
    guard: ManuallyDrop<std::cell::RefMut<'a, HubApp>>,
    _com: crate::webview::ComBorrowGuard,
}

impl Deref for HubMutGuard<'_> {
    type Target = HubApp;
    fn deref(&self) -> &Self::Target {
        &self.guard
    }
}

impl DerefMut for HubMutGuard<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.guard
    }
}

impl Drop for HubMutGuard<'_> {
    fn drop(&mut self) {
        // Drop RefMut<HubApp> BEFORE ComBorrowGuard so COM STA flush runs completely unborrowed!
        unsafe {
            ManuallyDrop::drop(&mut self.guard);
        }
    }
}

struct HubCell<'a>(&'a RefCell<HubApp>);

impl<'a> HubCell<'a> {
    fn try_borrow(&self) -> Result<std::cell::Ref<'a, HubApp>, std::cell::BorrowError> {
        self.0.try_borrow()
    }
    fn borrow(&self) -> std::cell::Ref<'a, HubApp> {
        self.0.borrow()
    }
    fn try_borrow_mut(&self) -> Result<HubMutGuard<'a>, std::cell::BorrowMutError> {
        self.0.try_borrow_mut().map(|g| HubMutGuard {
            guard: ManuallyDrop::new(g),
            _com: crate::webview::ComBorrowGuard::enter(),
        })
    }
    fn borrow_mut(&self) -> HubMutGuard<'a> {
        HubMutGuard {
            guard: ManuallyDrop::new(self.0.borrow_mut()),
            _com: crate::webview::ComBorrowGuard::enter(),
        }
    }
}
const MAX_OPEN_TABS: usize = 40;
static FG_SYNC_PENDING: AtomicBool = AtomicBool::new(false);
/// `0` = idle, `1` = focus only if `GetFocus() == hub_hwnd` (WA_CLICKACTIVE), `2` = force focus active tab.
static FOCUS_DEFER_MODE: AtomicU8 = AtomicU8::new(0);
/// Monotonic generation guarding `WM_SYNC_PROCESS_EFFICIENCY` against stale COM re-entrancy inversions.
static WEB_EFF_DISPATCH_GEN: AtomicU64 = AtomicU64::new(0);

fn is_primary_mouse_button_down() -> bool {
    unsafe {
        let vk = if GetSystemMetrics(SM_SWAPBUTTON) != 0 {
            VK_RBUTTON
        } else {
            VK_LBUTTON
        };
        GetAsyncKeyState(vk.0 as i32) < 0
    }
}

thread_local! {
    /// Non-spinning thread-local queue for messages arriving while `RefCell<HubApp>` is mutably borrowed
    /// during an out-of-process WebView2 COM STA nested message pump (`CCliModalLoop`).
    /// Eliminates the `PostMessageW` -> `PeekMessageW` 100% CPU livelock completely!
    static DEFERRED_MSGS: RefCell<VecDeque<(u32, WPARAM, LPARAM)>> = const { RefCell::new(VecDeque::new()) };
    static DEFERRED_DRAIN_POSTED: Cell<bool> = const { Cell::new(false) };
}

fn is_idempotent_deferred_msg(msg: u32) -> bool {
    matches!(
        msg,
        WM_FG_CHANGED
            | WM_FAVICON_READY
            | WM_RUN_MODAL
            | WM_WEBVIEW_ENV_READY
            | WM_WEBVIEW_NEW_TAB
            | WM_WEBVIEW_SB_RESULT
            | WM_WEBVIEW_COSMETIC_PICKED
            | WM_STORE_EVENT
            | WM_CLOSE
            | WM_MONITOR_REFRESH_TARGETS
            | WM_DEFERRED_LAYOUT_SYNC
    )
}

fn enqueue_deferred_msg(q: &mut VecDeque<(u32, WPARAM, LPARAM)>, msg: u32, wparam: WPARAM, lparam: LPARAM) {
    if msg == WM_SYNC_PROCESS_EFFICIENCY {
        if let Some((_, wp, _)) = q.iter_mut().find(|(m, _, _)| *m == WM_SYNC_PROCESS_EFFICIENCY) {
            wp.0 |= wparam.0;
            return;
        }
    } else if msg == WM_DEFERRED_FOCUS_ACTIVE {
        if let Some((_, wp, _)) = q.iter_mut().find(|(m, _, _)| *m == WM_DEFERRED_FOCUS_ACTIVE) {
            wp.0 = wp.0.max(wparam.0);
            return;
        }
    } else if is_idempotent_deferred_msg(msg) {
        if q.iter().any(|&(m, _, _)| m == msg) {
            return;
        }
    }
    let has_owned_ptr = msg == WM_LAUNCH_RESULT || msg == WM_AUDIO_SNAPSHOT;
    if !has_owned_ptr && q.len() >= 64 {
        return;
    }
    q.push_back((msg, wparam, lparam));
}

/// Buffers a re-entrant message WITHOUT calling `PostMessageW` immediately (preventing COM STA
/// `CCliModalLoop` `PeekMessageW` infinite spin!), arming only a 16ms fallback timer until the
/// outermost `HubApp` borrow drops and triggers `schedule_deferred_drain_if_needed`.
fn defer_reentrant_msg(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) {
    DEFERRED_MSGS.with(|cell| {
        enqueue_deferred_msg(&mut cell.borrow_mut(), msg, wparam, lparam);
    });
    let already_posted = DEFERRED_DRAIN_POSTED.with(|f| f.get());
    if !already_posted && !hwnd.0.is_null() {
        unsafe {
            let _ = SetTimer(hwnd, TIMER_DEFERRED_DRAIN, 16, None);
        }
    }
}

/// Called right after `hub_wnd_proc_inner` returns when `RefCell<HubApp>` is unborrowed:
/// posts ONE `WM_DRAIN_DEFERRED` so buffered messages replay on the next main-loop tick (< 0.1 ms).
fn schedule_deferred_drain_if_needed(hwnd: HWND) {
    let has_any = DEFERRED_MSGS.with(|q| !q.borrow().is_empty());
    if !has_any || hwnd.0.is_null() {
        return;
    }
    let should_post = DEFERRED_DRAIN_POSTED.with(|f| {
        if f.get() {
            false
        } else {
            f.set(true);
            true
        }
    });
    if should_post {
        unsafe {
            let _ = KillTimer(hwnd, TIMER_DEFERRED_DRAIN);
            if PostMessageW(hwnd, WM_DRAIN_DEFERRED, WPARAM(0), LPARAM(0)).is_err() {
                DEFERRED_DRAIN_POSTED.with(|f| f.set(false));
            }
        }
    }
}

unsafe fn discard_deferred_msgs_on_destroy() {
    let items = DEFERRED_MSGS.with(|q| std::mem::take(&mut *q.borrow_mut()));
    DEFERRED_DRAIN_POSTED.with(|f| f.set(false));
    FG_SYNC_PENDING.store(false, Ordering::Release);
    FOCUS_DEFER_MODE.store(0, Ordering::Release);
    for (m, _, lp) in items {
        if lp.0 != 0 {
            if m == WM_LAUNCH_RESULT {
                let _ = Box::from_raw(lp.0 as *mut LaunchResultMsg);
            } else if m == WM_AUDIO_SNAPSHOT {
                let _ = Box::from_raw(lp.0 as *mut AudioScanResult);
            }
        }
    }
}
static NEXT_EPHEMERAL_WEB_TAB_SEQ: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(1);

fn next_ephemeral_web_tab_id() -> String {
    let seq = NEXT_EPHEMERAL_WEB_TAB_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("webtab-{seq}")
}

fn friendly_web_tab_label_and_category(url: &str, apps: &[HubAppEntry]) -> (String, String) {
    if crate::messenger::is_messenger_url(url) {
        return ("Messenger".to_string(), "Social".to_string());
    }
    let lower = url.trim().to_ascii_lowercase();
    let raw_host = adblock::extract_host(&lower);
    let norm = HubConfig::normalize_host_key(raw_host);
    if !norm.is_empty() {
        for a in apps {
            if !a.is_web_app() || crate::messenger::is_messenger_url(&a.web_url) {
                continue;
            }
            let a_lower = a.web_url.trim().to_ascii_lowercase();
            let a_norm = HubConfig::normalize_host_key(adblock::extract_host(&a_lower));
            if !a_norm.is_empty() && a_norm == norm {
                let name = if a.name.trim().is_empty() {
                    norm.clone()
                } else {
                    a.name.clone()
                };
                return (name, a.category.clone());
            }
        }
        let known = match norm.as_str() {
            "youtube.com" | "m.youtube.com" | "youtu.be" => Some(("YouTube", "Media")),
            "music.youtube.com" => Some(("YouTube Music", "Music")),
            "open.spotify.com" | "spotify.com" => Some(("Spotify", "Music")),
            "facebook.com" | "m.facebook.com" | "web.facebook.com" => Some(("Facebook", "Social")),
            "instagram.com" => Some(("Instagram", "Social")),
            "threads.net" | "threads.com" => Some(("Threads", "Social")),
            "tiktok.com" => Some(("TikTok", "Media")),
            "github.com" => Some(("GitHub", "Tools")),
            "google.com" | "google.com.vn" => Some(("Google", "Tools")),
            "chatgpt.com" => Some(("ChatGPT", "Tools")),
            _ => None,
        };
        if let Some((n, c)) = known {
            return (n.to_string(), c.to_string());
        }
        return (norm, "Web".to_string());
    }
    ("Tab mới".to_string(), "Web".to_string())
}

struct AudioScanResult {
    gen: u64,
    sessions: HashMap<u32, audio::AudioState>,
    proc_map: Option<ProcessTreeMap>,
}

/// Single persistent parked WASAPI + Toolhelp32 worker thread (zero per-tick thread creation / DLL_THREAD_ATTACH churn!).
struct PersistentAudioWorker {
    state: Arc<(Mutex<(Option<u64>, bool)>, Condvar)>, // (pending_gen, stop)
}

impl PersistentAudioWorker {
    fn spawn(hub_hwnd: HWND) -> Self {
        let state = Arc::new((Mutex::new((None, false)), Condvar::new()));
        let st_bg = state.clone();
        let hub_raw = hub_hwnd.0 as isize;
        std::thread::spawn(move || {
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(
                    None,
                    windows::Win32::System::Com::COINIT_MULTITHREADED,
                );
            }
            let mut enumerator = audio::create_device_enumerator();
            loop {
                let gen = {
                    let (lock, cv) = &*st_bg;
                    let Ok(mut guard) = lock.lock() else {
                        break;
                    };
                    while guard.0.is_none() && !guard.1 {
                        guard = match cv.wait(guard) {
                            Ok(g) => g,
                            Err(_) => return,
                        };
                    }
                    if guard.1 {
                        break;
                    }
                    guard.0.take().unwrap_or(0)
                };
                if enumerator.is_none() {
                    enumerator = audio::create_device_enumerator();
                }
                let sessions = enumerator
                    .as_ref()
                    .map(audio::scan_sessions_with_enumerator)
                    .unwrap_or_default();
                let proc_map = if !sessions.is_empty() {
                    Some(ProcessTreeMap::capture())
                } else {
                    None
                };
                let payload = Box::into_raw(Box::new(AudioScanResult {
                    gen,
                    sessions,
                    proc_map,
                }));
                unsafe {
                    if PostMessageW(
                        HWND(hub_raw as *mut _),
                        WM_AUDIO_SNAPSHOT,
                        WPARAM(0),
                        LPARAM(payload as isize),
                    )
                    .is_err()
                    {
                        let _ = Box::from_raw(payload);
                    }
                }
            }
            drop(enumerator);
            unsafe {
                windows::Win32::System::Com::CoUninitialize();
            }
        });
        Self { state }
    }

    fn request_scan(&self, gen: u64) {
        let (lock, cv) = &*self.state;
        if let Ok(mut g) = lock.lock() {
            if g.1 {
                return;
            }
            g.0 = Some(g.0.map_or(gen, |prev| prev.max(gen)));
            cv.notify_one();
        }
    }

    fn shutdown(&self) {
        let (lock, cv) = &*self.state;
        if let Ok(mut g) = lock.lock() {
            g.1 = true;
            cv.notify_one();
        }
    }
}

impl Drop for PersistentAudioWorker {
    fn drop(&mut self) {
        self.shutdown();
    }
}

static TASKBAR_CREATED_MSG: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

#[derive(Debug, Clone)]
enum PendingModal {
    OpenSettings,
    ShowAdblockPanel,
    ShowCustomAdblockFilters(u64, String, bool), // (tab_uid, host, defer_reload_tab)
    AddApp,
    EditApp(String),        // stable app.id (immune to background Vec mutations)
    AttachWindow,
    InstallGitHub,
    ShowNewTabMenu,
    ShowTabMenu(u64),       // stable tab.uid
    ShowAppCardMenu(String), // stable app.id
    ShowTrayMenu,
}

const HK_NEW_TAB: i32 = 100;
const HK_NEXT_TAB: i32 = 101;
const HK_PREV_TAB: i32 = 102;
const HK_DETACH: i32 = 103;
const HK_CLOSE_TAB: i32 = 104;
const HK_ADDR_BAR: i32 = 105;
const HK_WEB_BACK: i32 = 106;
const HK_WEB_FWD: i32 = 107;
const HK_WEB_RELOAD: i32 = 108;
const HK_MONITOR: i32 = 109;
const HK_TAB_BASE: i32 = 110;
const HK_FULLSCREEN: i32 = 120;
const HK_HISTORY: i32 = 121;

pub enum StoreEvent {
    UpdateCheckDone {
        results: Vec<UpdateCheckResult>,
        summary: String,
    },
    BusyProgress {
        key: String,
        text: String,
    },
    AppInstallFinished {
        key: String,
        app_id: Option<String>,
        catalog_item: Option<CatalogAppItem>,
        custom_repo: Option<String>,
        version: String,
        installed_exe: Result<String, String>,
    },
}

static mut GLOBAL_HUB_HWND: HWND = HWND(std::ptr::null_mut());

unsafe extern "system" fn fg_win_event_proc(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    _id_obj: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if !GLOBAL_HUB_HWND.0.is_null() && !FG_SYNC_PENDING.swap(true, Ordering::AcqRel) {
        if PostMessageW(GLOBAL_HUB_HWND, WM_FG_CHANGED, WPARAM(0), LPARAM(0)).is_err() {
            FG_SYNC_PENDING.store(false, Ordering::Release);
        }
    }
}

pub struct HubApp {
    pub hwnd: HWND,
    pub config: HubConfig,
    pub tabs: Vec<TabInstance>,
    pub active_tab: Option<usize>,
    last_spawn_parent_uid: Option<u64>,
    last_spawn_child_uid: Option<u64>,
    pub web_engine: SharedWebEngine,
    pub tray: Option<TrayHost>,
    pub preview: TabPreviewPopup,
    pub tooltip: FloatingTooltip,
    pub preview_pending_tab: Option<usize>,
    pub renderer: Option<Renderer>,
    pub layout: HubLayoutRects,
    pending_modal: Option<PendingModal>,
    modal_open: bool,
    dialog_open: bool,

    // HTML5 WebView2 & Native App Fullscreen state
    is_web_fullscreen: bool,
    is_native_fullscreen: bool,
    fs_slot_id: Option<u32>,
    pre_fs_style: isize,
    pre_fs_wp: WINDOWPLACEMENT,

    // Dashboard, Discover & Integrated Edge History state
    pub page_index: usize, // 0 = My Apps, 1 = Discover, 2 = History Page
    pub discover_filter: String,
    pub scroll_y: i32,
    pub scroll_wheel_rem: i32,
    pub tab_wheel_rem: i32,
    pub tab_scroll_offset: usize,
    pub tab_scroll_follow_active: bool,
    pub banner_notice: String,
    pub is_checking_updates: bool,
    pub catalog_all: Vec<CatalogAppItem>,
    pub update_results: HashMap<String, UpdateCheckResult>,
    pub busy_status: HashMap<String, String>,

    // Hover & drag UI state
    pub tracking_mouse: bool,
    pub hover_home: bool,
    pub hover_toolbar_home: bool,
    pub hover_nav_back: bool,
    pub hover_nav_reload: bool,
    pub hover_addr_fwd: bool,
    pub hover_addr_clear: bool,
    pub hover_addr_go: bool,
    pub addr_focused: bool,
    pub address_bar_text: String,
    addr_edit_hwnd: HWND,
    hist_edit_hwnd: HWND,
    addr_edit_font: HFONT,
    addr_edit_font_dpi: f32,
    addr_edit_bg_brush: HBRUSH,
    addr_edit_syncing: bool,
    hist_edit_syncing: bool,
    history: BrowsingHistory,
    history_popup: HistoryPopup,
    addr_suggestions: Vec<HistoryEntry>,
    addr_sugg_idx: Option<usize>,
    addr_user_filtered: bool,
    pub hist_query: String,
    pub hist_sort_freq: bool,
    hist_page_cache: (u64, String, bool, Vec<HistoryEntry>),
    pub hover_new_tab: bool,
    pub hover_tab: Option<usize>,
    pub hover_tab_close: Option<usize>,
    pub hover_tab_audio: Option<usize>,
    pub hover_right_btn: Option<usize>,
    pub hover_adblock_btn: bool,
    pub hover_ext_puzzle: bool,
    pub hover_monitor_btn: bool,
    pub hover_history_btn: bool,
    pub hover_seg: Option<usize>,
    pub hover_hist_filter: Option<usize>,
    pub hover_hist_clear: bool,
    pub hover_hist_row: Option<usize>,
    pub hover_hist_del: Option<usize>,
    pub hover_top_btn: Option<usize>,
    pub hover_filter: Option<usize>,
    pub hover_card: Option<usize>,
    pub hover_more: Option<usize>,
    pub hover_card_update: Option<usize>,
    pub hover_add_card: bool,
    pub hover_cat_btn: Option<usize>,
    pub hover_retry: bool,
    pub drag_tab_idx: Option<usize>,
    pub drag_start_x: i32,
    pub is_dragging_tab: bool,
    pub tooltip_text: Option<String>,
    pub tooltip_pos: (i32, i32),
    pub cached_ram_text: String,
    pub last_ram_refresh: Option<Instant>,
    pub version_cache: RefCell<HashMap<String, String>>,
    pub exists_cache: RefCell<HashMap<String, bool>>,
    pub health_tick_count: u32,
    last_unread_total: u32,
    last_hide_or_switch: Option<Instant>,
    was_minimized: bool,
    is_game_mode: bool,
    game_mode_first_seen: Option<Instant>,

    // Worker events
    tx: Sender<StoreEvent>,
    rx: Receiver<StoreEvent>,

    // System hooks & teardown
    fg_hook: HWINEVENTHOOK,
    hotkeys_active: bool,
    web_hotkeys_active: bool,
    force_exit: bool,
    torn_down: bool,
    health_timer_ms: u32,
    audio_worker: Option<PersistentAudioWorker>,
    audio_scan_gen: u64,
    cached_audio_snap: HashMap<u32, audio::AudioState>,
    cached_proc_map: Option<ProcessTreeMap>,
    shared_wv2_audio_active: bool,
    child_wv2_eff_gen: Arc<std::sync::atomic::AtomicU32>,
    child_wv2_eff_lock: Arc<Mutex<()>>,
    monitor: MonitorController,
}

impl HubApp {
    pub fn run(startup_args: Vec<String>) {
        let config = HubConfig::load();
        // Shared HUB_JOB_HANDLE is dedicated exclusively to WebView2 processes (always closes with Hub);
        // docked native apps use per-tab TabCpuCapJob so detached standalone windows survive quit!
        ensure_hub_job_object(true);

        unsafe {
            let Ok(hinst) = GetModuleHandleW(PCWSTR::null()) else {
                return;
            };
            let cls_w = to_wide(HUB_CLASS_NAME);
            let (cls_icon_big, cls_icon_small) = load_hub_icons();
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
                lpfnWndProc: Some(hub_wnd_proc),
                hInstance: hinst.into(),
                hIcon: cls_icon_big,
                hIconSm: cls_icon_small,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                hbrBackground: CreateSolidBrush(windows::Win32::Foundation::COLORREF(0x001B_1818)),
                lpszClassName: PCWSTR(cls_w.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassExW(&wc);

            let is_first_launch = config.window_x == i32::MIN
                || config.window_y == i32::MIN
                || (config.window_x == -1 && config.window_y == -1);
            let mut w = config.window_width.max(MIN_WIN_W);
            let mut h = config.window_height.max(MIN_WIN_H);
            let saved_rect = RECT {
                left: config.window_x,
                top: config.window_y,
                right: config.window_x.saturating_add(w),
                bottom: config.window_y.saturating_add(h),
            };
            let saved_visible = !is_first_launch && rect_visible_on_any_monitor(saved_rect);
            let (x, y) = if saved_visible {
                let clamped = clamp_window_rect_to_work_area(saved_rect, MIN_WIN_W, MIN_WIN_H);
                w = clamped.right - clamped.left;
                h = clamped.bottom - clamped.top;
                (clamped.left, clamped.top)
            } else {
                let scale = monitor_dpi_scale_for_point(0, 0);
                let wa = monitor_work_area_for_point(0, 0);
                let wa_w = (wa.right - wa.left).max(640);
                let wa_h = (wa.bottom - wa.top).max(480);
                let min_w = ((MIN_WIN_W as f32 * scale).round() as i32).min(wa_w);
                let min_h = ((MIN_WIN_H as f32 * scale).round() as i32).min(wa_h);
                if is_first_launch {
                    // True first launch: scale default DIP dimensions to primary monitor DPI
                    w = ((w as f32 * scale).round() as i32).clamp(min_w, wa_w);
                    h = ((h as f32 * scale).round() as i32).clamp(min_h, wa_h);
                } else {
                    // Disconnected monitor recovery: saved w/h are ALREADY physical pixels -> clamp without double-scaling DPI!
                    w = w.clamp(min_w, wa_w);
                    h = h.clamp(min_h, wa_h);
                }
                (
                    wa.left + ((wa_w - w) / 2).max(0),
                    wa.top + ((wa_h - h) / 2).max(0),
                )
            };
            let tbc = to_wide("TaskbarCreated");
            TASKBAR_CREATED_MSG.store(
                RegisterWindowMessageW(PCWSTR(tbc.as_ptr())),
                std::sync::atomic::Ordering::Relaxed,
            );

            let title_w = to_wide("RustHub");
            let Ok(hwnd) = CreateWindowExW(
                Default::default(),
                PCWSTR(cls_w.as_ptr()),
                PCWSTR(title_w.as_ptr()),
                WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                x,
                y,
                w,
                h,
                None,
                None,
                hinst,
                None,
            ) else {
                return;
            };

            GLOBAL_HUB_HWND = hwnd;
            apply_dwm_dark_chrome(hwnd, DWMWCP_ROUND, Some(D2dTheme::BORDER_BGR));
            DragAcceptFiles(hwnd, true);

            let (tx, rx) = mpsc::channel();
            let tray = TrayHost::new(hwnd);
            let icon_small = tray.icon_small();
            let icon_big = tray.icon_big();
            if !icon_small.0.is_null() {
                let _ = SendMessageW(hwnd, WM_SETICON, WPARAM(0), LPARAM(icon_small.0 as isize));
            }
            if !icon_big.0.is_null() {
                let _ = SendMessageW(hwnd, WM_SETICON, WPARAM(1), LPARAM(icon_big.0 as isize));
            }

            let fg_hook = SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(fg_win_event_proc),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );

            let start_max = config.window_maximized;
            let web_engine = SharedWebEngine::new(hwnd, &config);
            let app = Rc::new(RefCell::new(HubApp {
                hwnd,
                config,
                tabs: Vec::new(),
                active_tab: None,
                last_spawn_parent_uid: None,
                last_spawn_child_uid: None,
                web_engine,
                tray: Some(tray),
                preview: TabPreviewPopup::new(),
                tooltip: FloatingTooltip::new(),
                preview_pending_tab: None,
                renderer: None,
                layout: HubLayoutRects::default(),
                pending_modal: None,
                modal_open: false,
                dialog_open: false,
                is_web_fullscreen: false,
                is_native_fullscreen: false,
                fs_slot_id: None,
                pre_fs_style: 0,
                pre_fs_wp: WINDOWPLACEMENT::default(),
                page_index: 0,
                discover_filter: "All".into(),
                scroll_y: 0,
                scroll_wheel_rem: 0,
                tab_wheel_rem: 0,
                tab_scroll_offset: 0,
                tab_scroll_follow_active: true,
                banner_notice: String::new(),
                is_checking_updates: false,
                catalog_all: store::get_curated_catalog(),
                update_results: HashMap::new(),
                busy_status: HashMap::new(),
                tracking_mouse: false,
                hover_home: false,
                hover_toolbar_home: false,
                hover_nav_back: false,
                hover_nav_reload: false,
                hover_addr_fwd: false,
                hover_addr_clear: false,
                hover_addr_go: false,
                addr_focused: false,
                address_bar_text: String::new(),
                addr_edit_hwnd: HWND::default(),
                hist_edit_hwnd: HWND::default(),
                addr_edit_font: HFONT::default(),
                addr_edit_font_dpi: 0.0,
                addr_edit_bg_brush: HBRUSH::default(),
                addr_edit_syncing: false,
                hist_edit_syncing: false,
                history: BrowsingHistory::load(),
                history_popup: HistoryPopup::new(hwnd),
                addr_suggestions: Vec::new(),
                addr_sugg_idx: None,
                addr_user_filtered: false,
                hist_query: String::new(),
                hist_sort_freq: false,
                hist_page_cache: (0, String::new(), false, Vec::new()),
                hover_new_tab: false,
                hover_tab: None,
                hover_tab_close: None,
                hover_tab_audio: None,
                hover_right_btn: None,
                hover_adblock_btn: false,
                hover_ext_puzzle: false,
                hover_monitor_btn: false,
                hover_history_btn: false,
                hover_seg: None,
                hover_hist_filter: None,
                hover_hist_clear: false,
                hover_hist_row: None,
                hover_hist_del: None,
                hover_top_btn: None,
                hover_filter: None,
                hover_card: None,
                hover_more: None,
                hover_card_update: None,
                hover_add_card: false,
                hover_cat_btn: None,
                hover_retry: false,
                drag_tab_idx: None,
                drag_start_x: 0,
                is_dragging_tab: false,
                tooltip_text: None,
                tooltip_pos: (0, 0),
                cached_ram_text: String::new(),
                last_ram_refresh: None,
                version_cache: RefCell::new(HashMap::new()),
                exists_cache: RefCell::new(HashMap::new()),
                health_tick_count: 0,
                last_unread_total: 0,
                last_hide_or_switch: None,
                was_minimized: false,
                is_game_mode: false,
                game_mode_first_seen: None,
                tx,
                rx,
                fg_hook,
                hotkeys_active: false,
                web_hotkeys_active: false,
                force_exit: false,
                torn_down: false,
                health_timer_ms: 0,
                audio_worker: None,
                audio_scan_gen: 0,
                cached_audio_snap: HashMap::new(),
                cached_proc_map: None,
                shared_wv2_audio_active: false,
                child_wv2_eff_gen: Arc::new(std::sync::atomic::AtomicU32::new(0)),
                child_wv2_eff_lock: Arc::new(Mutex::new(())),
                monitor: MonitorController::new(),
            }));

            let raw = Rc::into_raw(app.clone()) as isize;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw);

            // Force WM_NCCALCSIZE frame update before showing
            let _ = SetWindowPos(
                hwnd,
                HWND::default(),
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
            );
            let _ = ShowWindow(hwnd, if start_max { SW_SHOWMAXIMIZED } else { SW_SHOW });

            {
                let mut a = HubCell(&app).borrow_mut();
                if (!a.config.adblock_custom_rules.is_empty() && !adblock::custom_rules_path().is_file())
                    || (!a.config.adblock_custom_lists.is_empty() && !adblock::custom_lists_manifest_path().is_file())
                {
                    adblock::write_custom_filters_to_disk(
                        &a.config.adblock_custom_rules,
                        &a.config.adblock_custom_lists,
                    );
                }
                a.refresh_ram_text();
                a.ensure_addr_edit();
                a.sync_addr_edit_bounds();
                let isolated_multi_udf = HubConfig::multi_udf_override().is_some();
                if !isolated_multi_udf {
                    let startup_apps: Vec<HubAppEntry> = a
                        .config
                        .apps
                        .iter()
                        .filter(|x| x.open_on_startup)
                        .cloned()
                        .collect();
                    for entry in startup_apps {
                        a.open_or_focus_app(&entry);
                    }
                }
                if !startup_args.is_empty() {
                    a.handle_dropped_paths(&startup_args);
                }
                a.sync_hotkeys_for_foreground();
                a.schedule_trim();
                a.invalidate();
            }

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            let ptr = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            if ptr != 0 {
                let _ = Rc::from_raw(ptr as *const RefCell<HubApp>);
            }
            GLOBAL_HUB_HWND = HWND::default();
        }
    }

    pub fn invalidate(&self) {
        unsafe {
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }

    fn dpi_scale(&self) -> f32 {
        window_dpi_scale(self.hwnd)
    }

    fn is_any_fullscreen(&self) -> bool {
        self.is_web_fullscreen || self.is_native_fullscreen
    }

    fn chrome_top_dip(&self) -> i32 {
        if self.is_any_fullscreen() {
            0
        } else {
            D2dTheme::CHROME_H
        }
    }

    fn chrome_top_phys_h(&self) -> i32 {
        if self.is_any_fullscreen() {
            0
        } else {
            ((D2dTheme::CHROME_H as f32) * self.dpi_scale()).round() as i32
        }
    }

    fn client_size(&self) -> (i32, i32) {
        unsafe {
            let mut r = RECT::default();
            let _ = GetClientRect(self.hwnd, &mut r);
            ((r.right - r.left).max(1), (r.bottom - r.top).max(1))
        }
    }

    fn client_size_dip(&self) -> (i32, i32) {
        let (pw, ph) = self.client_size();
        let s = self.dpi_scale();
        (
            ((pw as f32) / s).round().max(1.0) as i32,
            ((ph as f32) / s).round().max(1.0) as i32,
        )
    }

    fn phys_to_dip(&self, px: i32, py: i32) -> (i32, i32) {
        let s = self.dpi_scale();
        (
            ((px as f32) / s).round() as i32,
            ((py as f32) / s).round() as i32,
        )
    }

    fn is_maximized(&self) -> bool {
        unsafe { IsZoomed(self.hwnd).as_bool() }
    }

    fn is_hub_visible_and_unminimized(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd).as_bool() && !IsIconic(self.hwnd).as_bool() }
    }

    fn content_border_pad(&self) -> i32 {
        if self.is_maximized() || self.is_any_fullscreen() {
            0
        } else {
            // DPI-scaled 4 DIP frame keeps left/right/bottom/corner frameless resize grips comfortable at 100-200% DPI
            ((4.0 * self.dpi_scale()).round() as i32).max(4)
        }
    }

    fn content_client_rect(&self) -> RECT {
        let (w, h) = self.client_size();
        if self.is_any_fullscreen() {
            return RECT {
                left: 0,
                top: 0,
                right: w.max(1),
                bottom: h.max(1),
            };
        }
        let bar_h = self.chrome_top_phys_h();
        let pad = self.content_border_pad();
        RECT {
            left: pad,
            top: bar_h,
            right: (w - pad).max(pad + 1),
            bottom: (h - pad).max(bar_h + 1),
        }
    }

    fn enter_fullscreen_chrome(&mut self) {
        self.unfocus_address_bar(false);
        self.hide_tab_preview();
        self.tooltip.hide();
        self.hide_addr_suggestions();
        self.monitor.close_async();
        unsafe {
            if self.pre_fs_style == 0 {
                self.pre_fs_style = GetWindowLongPtrW(self.hwnd, GWL_STYLE);
                let mut wp = WINDOWPLACEMENT {
                    length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                    ..Default::default()
                };
                let _ = GetWindowPlacement(self.hwnd, &mut wp);
                self.pre_fs_wp = wp;
            }
            let mon = monitor_full_rect_for_window(self.hwnd);
            set_dwm_corner_pref(self.hwnd, DWMWCP_DONOTROUND);
            // Strip WS_OVERLAPPEDWINDOW / WS_MAXIMIZE so Windows Shell treats this popup as monitor fullscreen
            // and raise to HWND_TOP (without SWP_NOZORDER) so it covers Shell_TrayWnd (Taskbar) cleanly.
            let fs_style =
                (WS_POPUP.0 | WS_VISIBLE.0 | WS_CLIPCHILDREN.0 | WS_CLIPSIBLINGS.0) as isize;
            SetWindowLongPtrW(self.hwnd, GWL_STYLE, fs_style);
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOP,
                mon.left,
                mon.top,
                (mon.right - mon.left).max(1),
                (mon.bottom - mon.top).max(1),
                SWP_NOOWNERZORDER | SWP_FRAMECHANGED,
            );
        }
    }

    fn exit_fullscreen_chrome(&mut self) {
        self.hide_tab_preview();
        self.tooltip.hide();
        self.hide_addr_suggestions();
        unsafe {
            // Snapshot visibility/minimized state BEFORE restoring GWL_STYLE (which otherwise overwrites WS_VISIBLE/WS_MINIMIZE)!
            let was_visible = IsWindowVisible(self.hwnd).as_bool();
            let was_iconic = IsIconic(self.hwnd).as_bool();
            let base_style = if self.pre_fs_style != 0 {
                self.pre_fs_style
            } else {
                (WS_OVERLAPPEDWINDOW.0 | WS_CLIPCHILDREN.0 | WS_CLIPSIBLINGS.0) as isize
            };
            // Strip WS_MAXIMIZE before SetWindowPlacement so Windows restores rcNormalPosition + maximize state cleanly!
            let mut restore_style = base_style & !(WS_MAXIMIZE.0 as isize);
            if !was_visible {
                restore_style &= !(WS_VISIBLE.0 as isize);
            }
            if was_iconic {
                restore_style |= WS_MINIMIZE.0 as isize;
            }
            SetWindowLongPtrW(self.hwnd, GWL_STYLE, restore_style);
            if self.pre_fs_wp.length == std::mem::size_of::<WINDOWPLACEMENT>() as u32 {
                let mut wp = self.pre_fs_wp;
                // Never un-hide a tray-hidden or minimized window if fullscreen exits in background!
                if !was_visible {
                    if self.pre_fs_wp.showCmd == SW_SHOWMAXIMIZED.0 as u32 {
                        wp.flags |= WPF_RESTORETOMAXIMIZED;
                    }
                    wp.showCmd = SW_HIDE.0 as u32;
                } else if was_iconic {
                    if self.pre_fs_wp.showCmd == SW_SHOWMAXIMIZED.0 as u32 {
                        wp.flags |= WPF_RESTORETOMAXIMIZED;
                    }
                    wp.showCmd = SW_SHOWMINNOACTIVE.0 as u32;
                }
                let _ = SetWindowPlacement(self.hwnd, &wp);
            }
            let mut swp_flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED;
            if !was_visible || was_iconic {
                swp_flags |= SWP_NOACTIVATE;
            }
            let _ = SetWindowPos(self.hwnd, HWND::default(), 0, 0, 0, 0, swp_flags);
            set_dwm_corner_pref(self.hwnd, DWMWCP_ROUND);
            self.pre_fs_style = 0;
            self.pre_fs_wp = WINDOWPLACEMENT::default();
        }
    }

    fn set_native_fullscreen(&mut self, enter: bool, by_hotkey: bool) {
        if enter {
            if !self.is_hub_visible_and_unminimized() {
                return;
            }
            let cs = self.content_screen_rect();
            let Some(idx) = self.active_tab else {
                return;
            };
            if idx >= self.tabs.len() || self.tabs[idx].is_web() {
                return;
            }
            if self.is_web_fullscreen {
                self.set_web_fullscreen(None, false, true);
            }
            self.is_native_fullscreen = true;
            self.enter_fullscreen_chrome();
            if by_hotkey {
                self.tabs[idx].set_native_fullscreen_hotkey(true, cs);
            } else {
                let mon_cs = self.content_screen_rect();
                self.tabs[idx].sync_bounds_only(mon_cs, mon_cs);
            }
            self.invalidate();
        } else {
            if !self.is_native_fullscreen {
                return;
            }
            self.is_native_fullscreen = false;
            self.exit_fullscreen_chrome();
            let cs = self.content_screen_rect();
            for t in &mut self.tabs {
                if !t.is_web() && t.native_fullscreen {
                    t.set_native_fullscreen_hotkey(false, cs);
                }
            }
            self.sync_all_tabs_visibility_and_bounds();
            self.invalidate();
        }
    }

    fn toggle_active_fullscreen(&mut self) {
        if self.is_web_fullscreen {
            self.set_web_fullscreen(None, false, true);
            return;
        }
        if self.is_native_fullscreen {
            self.set_native_fullscreen(false, false);
            return;
        }
        let Some(idx) = self.active_tab else {
            return;
        };
        if idx >= self.tabs.len() {
            return;
        }
        if self.tabs[idx].is_web() {
            let sid = self.tabs[idx].web_slot_id();
            self.set_web_fullscreen(sid, true, false);
        } else {
            self.set_native_fullscreen(true, true);
        }
    }

    fn set_web_fullscreen(&mut self, slot_id: Option<u32>, enter: bool, notify_dom: bool) {
        if enter {
            // Only the currently active tab may put a visible, unminimized Hub window into fullscreen
            let active_sid = self.active_tab.and_then(|i| self.tabs.get(i)).and_then(|t| t.web_slot_id());
            if slot_id.is_some() && slot_id != active_sid {
                return;
            }
            if !self.is_hub_visible_and_unminimized() {
                // Reject queued fullscreen entry if Hub was hidden to tray or minimized -> exit DOM fullscreen cleanly
                if let Some(sid) = slot_id.or(active_sid) {
                    if let Some(t) = self.tabs.iter().find(|t| t.web_slot_id() == Some(sid)) {
                        if let Some(ref slot) = t.web_slot {
                            WebTabSlot::exit_dom_fullscreen_rc(slot);
                        }
                    }
                }
                return;
            }
            if self.is_web_fullscreen {
                self.fs_slot_id = slot_id.or(active_sid);
                return;
            }
            if self.is_native_fullscreen {
                self.is_native_fullscreen = false;
            }
            self.is_web_fullscreen = true;
            self.fs_slot_id = slot_id.or(active_sid);
            self.enter_fullscreen_chrome();
        } else {
            // Ignore exit signals emitted by non-fullscreen background tabs (e.g. background renderer crash)
            if slot_id.is_some() && self.fs_slot_id.is_some() && slot_id != self.fs_slot_id {
                return;
            }
            if !self.is_web_fullscreen {
                return;
            }
            let prev_sid = self.fs_slot_id.take();
            self.is_web_fullscreen = false;
            self.exit_fullscreen_chrome();
            if notify_dom {
                if let Some(sid) = prev_sid {
                    if let Some(t) = self.tabs.iter().find(|t| t.web_slot_id() == Some(sid)) {
                        if let Some(ref slot) = t.web_slot {
                            WebTabSlot::exit_dom_fullscreen_rc(slot);
                        }
                    }
                }
            }
        }
        self.sync_all_tabs_visibility_and_bounds();
        self.invalidate();
    }

    fn schedule_modal(&mut self, action: PendingModal) {
        self.unfocus_address_bar(false);
        self.hide_tab_preview();
        self.tooltip.hide();
        self.hide_addr_suggestions();
        self.pending_modal = Some(action);
        unsafe {
            let _ = PostMessageW(self.hwnd, WM_RUN_MODAL, WPARAM(0), LPARAM(0));
        }
    }

    fn suspend_all_hotkeys(&mut self) {
        if !self.hotkeys_active && !self.web_hotkeys_active {
            return;
        }
        let had_web = self.web_hotkeys_active;
        self.hotkeys_active = false;
        self.web_hotkeys_active = false;
        if had_web {
            crate::webview::set_raw_mouse_tracking(self.hwnd, false);
        }
        unsafe {
            for id in [
                HK_NEW_TAB,
                HK_CLOSE_TAB,
                HK_ADDR_BAR,
                HK_NEXT_TAB,
                HK_PREV_TAB,
                HK_DETACH,
                HK_WEB_BACK,
                HK_WEB_FWD,
                HK_WEB_RELOAD,
                HK_MONITOR,
                HK_FULLSCREEN,
                HK_HISTORY,
            ] {
                let _ = UnregisterHotKey(self.hwnd, id);
            }
            for n in 1..=9 {
                let _ = UnregisterHotKey(self.hwnd, HK_TAB_BASE + n);
            }
        }
    }

    fn content_screen_rect(&self) -> RECT {
        let cr = self.content_client_rect();
        let mut tl = POINT {
            x: cr.left,
            y: cr.top,
        };
        unsafe {
            let _ = ClientToScreen(self.hwnd, &mut tl);
        }
        RECT {
            left: tl.x,
            top: tl.y,
            right: tl.x + (cr.right - cr.left),
            bottom: tl.y + (cr.bottom - cr.top),
        }
    }

    fn schedule_trim(&self) {
        unsafe {
            let _ = SetTimer(self.hwnd, TIMER_TRIM, 1400, None);
        }
    }

    fn schedule_web_env_idle_release(&self) {
        if self.web_engine.is_env_language_stale() {
            // Language changed while web tabs were open: release stale-locale env immediately once the last
            // web tab closes so reopening within 12s boots with the new --lang flags and synced Preferences.
            self.cancel_web_env_idle_release();
            self.web_engine.shutdown_release_env();
            return;
        }
        unsafe {
            // 12s idle grace period lets quick close-and-reopen reuse the warm WebView2 environment in 0ms
            // while still releasing msedgewebview2.exe cleanly to ~0 MB RAM once idle!
            let _ = SetTimer(self.hwnd, TIMER_WEB_ENV_IDLE, 12_000, None);
        }
    }

    fn cancel_web_env_idle_release(&self) {
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_WEB_ENV_IDLE);
        }
    }

    fn update_health_timer(&mut self) {
        let want_ms = if self.tabs.is_empty() {
            0u32
        } else if self.is_game_mode {
            // Game-Mode ultra-low wakeup cadence -> near-zero Hub overhead while gaming!
            6000u32
        } else if self.is_hub_visible_and_unminimized() {
            1600u32
        } else {
            // Adaptive tray/minimized cadence cuts idle wakeups ~65% while keeping auto-sleep & audio tracking responsive!
            4500u32
        };
        if want_ms == self.health_timer_ms {
            return;
        }
        unsafe {
            if want_ms == 0 {
                self.hide_tab_preview();
                let _ = KillTimer(self.hwnd, TIMER_HEALTH);
            } else {
                let _ = SetTimer(self.hwnd, TIMER_HEALTH, want_ms, None);
            }
        }
        self.health_timer_ms = want_ms;
    }

    fn invalidate_app_file_caches(&mut self) {
        self.version_cache.borrow_mut().clear();
        self.exists_cache.borrow_mut().clear();
        if let Some(ref mut r) = self.renderer {
            r.clear_exe_icon_cache();
        }
    }

    fn cached_app_exists(&self, app: &HubAppEntry) -> bool {
        if app.is_web_app() {
            return true;
        }
        let key = app.resolved_executable_path().to_ascii_lowercase();
        if key.is_empty() {
            return false;
        }
        if let Some(&ok) = self.exists_cache.borrow().get(&key) {
            return ok;
        }
        let ok = app.exists_or_web();
        self.exists_cache.borrow_mut().insert(key, ok);
        ok
    }

    fn cached_installed_version(&self, app: &HubAppEntry) -> String {
        if app.is_web_app() {
            return "Web".to_string();
        }
        let key = format!("{}|{}|{}", app.id, app.executable_path, app.installed_version);
        if let Some(v) = self.version_cache.borrow().get(&key) {
            return v.clone();
        }
        let v = app.detect_installed_version();
        self.version_cache.borrow_mut().insert(key, v.clone());
        v
    }

    fn build_combined_ram_bytes(&self) -> u64 {
        // Single OS Toolhelp32 snapshot for the entire Hub + child + WebView2 process trees!
        let pm = ProcessTreeMap::capture();
        let self_pid = unsafe { windows::Win32::System::Threading::GetCurrentProcessId() };
        let self_pids = pm.pids_under(self_pid);
        let mut total: u64 = self_pids
            .iter()
            .copied()
            .map(crate::sys::get_pid_working_set_bytes)
            .sum();

        let mut web_counted = false;
        for t in &self.tabs {
            if t.is_web() {
                if !web_counted {
                    if let Some(ref s) = t.web_slot {
                        let bpid = WebTabSlot::browser_pid_rc(s);
                        if bpid != 0 {
                            if !self_pids.contains(&bpid) {
                                total += pm.working_set_under(bpid);
                            }
                            web_counted = true;
                        }
                    }
                }
            } else if t.child_pid != 0 && !self_pids.contains(&t.child_pid) {
                total += pm.working_set_under(t.child_pid);
            }
        }
        total
    }

    fn refresh_ram_text(&mut self) -> bool {
        if let Some(last) = self.last_ram_refresh {
            if last.elapsed() < Duration::from_secs(2) && !self.cached_ram_text.is_empty() {
                return false;
            }
        }
        self.last_ram_refresh = Some(Instant::now());
        let total = self.build_combined_ram_bytes();
        let n = self.tabs.len();
        let next = if n == 0 {
            format!("RustHub RAM: {}", format_ram_mb(total))
        } else {
            format!("Tổng RAM ({n} tab): {}", format_ram_mb(total))
        };
        if next != self.cached_ram_text {
            self.cached_ram_text = next;
            true
        } else {
            false
        }
    }

    fn build_home_tooltip(&self) -> String {
        if self.cached_ram_text.is_empty() {
            "Trang chủ".into()
        } else {
            format!("Trang chủ  ·  {}", self.cached_ram_text)
        }
    }

    fn filtered_catalog(&self) -> Vec<CatalogCardVisual> {
        let mut out = Vec::new();
        for item in &self.catalog_all {
            let is_web = !item.web_url.is_empty();
            let keep = if self.discover_filter.eq_ignore_ascii_case("All") {
                true
            } else if self.discover_filter.eq_ignore_ascii_case("WebView2") {
                is_web
            } else if self.discover_filter.eq_ignore_ascii_case("Native") {
                !is_web
            } else {
                item.category.eq_ignore_ascii_case(&self.discover_filter)
            };
            if !keep {
                continue;
            }
            let installed = self.config.apps.iter().find(|a| {
                a.id.eq_ignore_ascii_case(&item.id)
                    || (!item.git_hub_repo.is_empty()
                        && a.git_hub_repo.eq_ignore_ascii_case(&item.git_hub_repo)
                        && (item.asset_pattern.is_empty()
                            || a.asset_pattern.eq_ignore_ascii_case(&item.asset_pattern)))
                    || (!item.web_url.is_empty()
                        && same_catalog_web_url(&a.web_url, &item.web_url))
            });
            let (is_inst, inst_exe, inst_ver, upd_ver, busy) = if let Some(a) = installed {
                let installed_ok = self.cached_app_exists(a);
                let u = if installed_ok && !a.is_web_app() && !a.git_hub_repo.is_empty() {
                    self.update_results
                        .get(&a.id)
                        .filter(|r| r.has_update)
                        .map(|r| r.latest_version.clone())
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                let b = self
                    .busy_status
                    .get(&a.id)
                    .or_else(|| self.busy_status.get(&item.id))
                    .cloned()
                    .unwrap_or_default();
                (
                    installed_ok,
                    a.resolved_executable_path(),
                    self.cached_installed_version(a),
                    u,
                    b,
                )
            } else {
                let b = self.busy_status.get(&item.id).cloned().unwrap_or_default();
                (false, String::new(), String::new(), String::new(), b)
            };
            out.push(CatalogCardVisual {
                item: item.clone(),
                is_installed: is_inst,
                installed_exe_path: inst_exe,
                installed_ver: inst_ver,
                update_ver: upd_ver,
                busy_text: busy,
            });
        }
        // Keep stable visual section order (0=WebView2 Video/Music, 1=WebView2 Social, 2=Native) matching d2d::compute_layout 1-to-1!
        out.sort_by_key(|c| crate::d2d::discover_card_group(&c.item));
        out
    }

    fn build_app_cards(&self) -> Vec<AppCardVisual> {
        let mut out = Vec::new();
        for app in &self.config.apps {
            let tab = self.tabs.iter().find(|t| t.app.id == app.id);
            let exists = self.cached_app_exists(app);
            let (status_label, is_live, is_sleeping) = if let Some(t) = tab {
                match t.state {
                    TabState::Embedded if t.is_sleeping => ("Đang ngủ · 0% CPU".into(), false, true),
                    TabState::Embedded => ("Đang chạy".into(), true, false),
                    TabState::Launching => ("Đang khởi động...".into(), false, false),
                    TabState::Error => ("Lỗi khởi chạy".into(), false, false),
                    TabState::Detached => ("Đang mở riêng".into(), false, false),
                    TabState::Idle => ("Sẵn sàng".into(), false, false),
                }
            } else if !exists {
                ("Thiếu file .exe".into(), false, false)
            } else if app.is_web_app() {
                if !self.config.sleep_enabled {
                    ("WebView2 gộp".into(), false, false)
                } else if app.is_sleep_exempt() {
                    ("WebView2 · Không ngủ".into(), false, false)
                } else {
                    (
                        format!(
                            "WebView2 · Ngủ {}p",
                            app.effective_sleep_minutes(self.config.sleep_default_minutes)
                        ),
                        false,
                        false,
                    )
                }
            } else if !self.config.sleep_enabled {
                ("Sẵn sàng".into(), false, false)
            } else if app.is_sleep_exempt() {
                ("Sẵn sàng · Không ngủ".into(), false, false)
            } else {
                (
                    format!(
                        "Sẵn sàng · Ngủ {}p",
                        app.effective_sleep_minutes(self.config.sleep_default_minutes)
                    ),
                    false,
                    false,
                )
            };

            let upd_ver = if exists && !app.is_web_app() && !app.git_hub_repo.is_empty() {
                self.update_results
                    .get(&app.id)
                    .filter(|r| r.has_update)
                    .map(|r| r.latest_version.clone())
                    .unwrap_or_default()
            } else {
                String::new()
            };
            let busy_text = self.busy_status.get(&app.id).cloned().unwrap_or_default();

            out.push(AppCardVisual {
                app: app.clone(),
                status_label,
                is_live,
                is_sleeping,
                exists,
                installed_ver: self.cached_installed_version(app),
                update_ver: upd_ver,
                busy_text,
            });
        }
        out
    }

    pub fn paint(&mut self) {
        let (phys_w, phys_h) = self.client_size();
        let (w, h) = self.client_size_dip();
        let tab_vis: Vec<TabVisualItem> = self
            .tabs
            .iter()
            .map(|t| TabVisualItem {
                id: t.app.id.clone(),
                name: t.app.name.clone(),
                live_title: t.live_title.clone(),
                exe_path: t.app.resolved_executable_path(),
                web_url: if t.is_ephemeral {
                    t.web_slot
                        .as_ref()
                        .map(WebTabSlot::live_favicon_url_rc)
                        .unwrap_or_else(|| t.app.web_url.clone())
                } else {
                    t.app.web_url.clone()
                },
                is_web: t.is_web(),
                state: Some(t.state),
                is_sleeping: t.is_sleeping,
                has_active_audio: t.has_active_audio,
                is_audio_muted: t.is_audio_muted,
                unread_count: t.unread_count,
                has_unread_dot: t.has_unread_dot,
            })
            .collect();

        let app_cards = if self.active_tab.is_none() && self.page_index == 0 {
            self.build_app_cards()
        } else {
            Vec::new()
        };
        let cat_cards = if self.active_tab.is_none() && self.page_index == 1 {
            self.filtered_catalog()
        } else {
            Vec::new()
        };
        let hist_rows = if self.active_tab.is_none() && self.page_index == 2 {
            self.cached_hist_rows().to_vec()
        } else {
            Vec::new()
        };
        let hist_total_count = self.history.total_count();

        let mut ov_title: Option<String> = None;
        let mut ov_sub: Option<String> = None;
        let mut ov_retry = false;
        if let Some(idx) = self.active_tab {
            if let Some(t) = self.tabs.get(idx) {
                match t.state {
                    TabState::Launching => {
                        ov_title = Some(format!("Đang mở {}...", t.app.name));
                        ov_sub = Some(t.status_message.clone());
                    }
                    TabState::Error => {
                        ov_title = Some(format!("Không thể mở {}", t.app.name));
                        ov_sub = Some(t.status_message.clone());
                        ov_retry = true;
                    }
                    TabState::Detached => {
                        ov_title = Some(format!("{} đang chạy ở cửa sổ riêng", t.app.name));
                        ov_sub = Some("Bấm nút gắn lại trên thanh công cụ để đưa vào RustHub.".into());
                        ov_retry = true;
                    }
                    TabState::Idle => {
                        ov_title = Some(format!("{} đã đóng", t.app.name));
                        ov_sub = Some("Ứng dụng con đã thoát — bấm Thử lại để mở lại trong tab này.".into());
                        ov_retry = true;
                    }
                    _ => {}
                }
            }
        }

        let (active_web_adblock_on, active_web_blocked_count) = self
            .active_tab
            .and_then(|i| self.tabs.get(i))
            .filter(|t| t.is_web())
            .map(|t| {
                let (on, cnt, _) = t.web_adblock_badge(&self.config);
                (on, cnt)
            })
            .unwrap_or((false, 0));

        let pill_url_buf: String;
        let addr_display_text: &str = if self.addr_focused {
            &self.address_bar_text
        } else {
            pill_url_buf = self.active_web_url();
            &pill_url_buf
        };
        let mut state = HubRenderState {
            width: w,
            height: h,
            is_maximized: self.is_maximized(),
            active_tab_idx: self.active_tab,
            tab_scroll_offset: self.tab_scroll_offset,
            tab_scroll_follow_active: self.tab_scroll_follow_active,
            tabs: &tab_vis,
            hover_home: self.hover_home,
            hover_toolbar_home: self.hover_toolbar_home,
            hover_nav_back: self.hover_nav_back,
            hover_nav_reload: self.hover_nav_reload,
            hover_addr_fwd: self.hover_addr_fwd,
            hover_addr_clear: self.hover_addr_clear,
            hover_addr_go: self.hover_addr_go,
            addr_focused: self.addr_focused,
            address_bar_text: addr_display_text,
            hover_new_tab: self.hover_new_tab,
            hover_tab: self.hover_tab,
            hover_tab_close: self.hover_tab_close,
            hover_tab_audio: self.hover_tab_audio,
            hover_right_btn: self.hover_right_btn,
            hover_adblock_btn: self.hover_adblock_btn,
            hover_ext_puzzle: self.hover_ext_puzzle,
            hover_monitor_btn: self.hover_monitor_btn,
            hover_history_btn: self.hover_history_btn,
            monitor_open: self.monitor.is_open(),
            active_web_adblock_on,
            active_web_blocked_count,
            global_adblock_on: self.config.web_adblock_enabled,
            page_index: self.page_index,
            discover_filter: &self.discover_filter,
            scroll_y: self.scroll_y,
            banner_notice: &self.banner_notice,
            is_checking_updates: self.is_checking_updates,
            app_cards: &app_cards,
            catalog_cards: &cat_cards,
            hist_rows: &hist_rows,
            hist_total_count,
            hist_sort_freq: self.hist_sort_freq,
            hover_seg: self.hover_seg,
            hover_hist_filter: self.hover_hist_filter,
            hover_hist_clear: self.hover_hist_clear,
            hover_hist_row: self.hover_hist_row,
            hover_hist_del: self.hover_hist_del,
            hover_top_btn: self.hover_top_btn,
            hover_filter: self.hover_filter,
            hover_card: self.hover_card,
            hover_more: self.hover_more,
            hover_card_update: self.hover_card_update,
            hover_add_card: self.hover_add_card,
            hover_cat_btn: self.hover_cat_btn,
            hover_retry: self.hover_retry,
            overlay_title: ov_title.as_deref(),
            overlay_subtitle: ov_sub.as_deref(),
            overlay_show_retry: ov_retry,
            total_ram_text: &self.cached_ram_text,
            tooltip_text: self.tooltip_text.as_deref(),
            tooltip_pos: self.tooltip_pos,
        };

        let mut lo = Renderer::compute_layout(&state);
        // Always re-clamp scroll_y against live viewport height (fixes stranded header after maximize/resize/delete!)
        if self.active_tab.is_none() {
            let max_scroll = (lo.total_content_height - h).max(0);
            if self.scroll_y > max_scroll {
                self.scroll_y = max_scroll;
                state.scroll_y = max_scroll;
                lo = Renderer::compute_layout(&state);
            }
        }
        self.tab_scroll_offset = lo.tab_start_idx;
        self.tab_scroll_follow_active = false;
        self.layout = lo.clone();

        if self.renderer.is_none() {
            self.renderer = Renderer::new(self.hwnd).ok();
        }
        let mut painted = false;
        if let Some(ref mut r) = self.renderer {
            if r.render_hub(&state, &lo, phys_w, phys_h).is_ok() {
                painted = true;
            } else {
                self.renderer = None;
            }
        }
        if !painted {
            // Always validate update region when Direct2D creation/render fails so Windows never enters a 100% CPU WM_PAINT loop!
            unsafe {
                let mut ps = PAINTSTRUCT::default();
                let _ = BeginPaint(self.hwnd, &mut ps);
                let _ = EndPaint(self.hwnd, &ps);
            }
        }
    }

    // --- Tab Management ---

    pub fn open_or_focus_app(&mut self, entry: &HubAppEntry) {
        // Never launch an app while its GitHub download/update is actively replacing files on disk!
        if self.busy_status.contains_key(&entry.id) {
            return;
        }
        if entry.is_web_app() {
            self.cancel_web_env_idle_release();
        }
        if let Some(idx) = self.tabs.iter().position(|t| t.app.id == entry.id) {
            self.select_tab(Some(idx));
            if self.tabs[idx].state != TabState::Embedded && self.tabs[idx].state != TabState::Launching {
                self.tabs[idx].app = entry.clone();
                let cc = self.content_client_rect();
                let cs = self.content_screen_rect();
                let vis = self.is_hub_visible_and_unminimized();
                let share = self.config.share_child_webview2_data;
                self.tabs[idx].launch_or_attach(self.hwnd, cc, cs, vis, share, &self.web_engine);
                if self.tabs[idx].state == TabState::Error {
                    self.invalidate_app_file_caches();
                }
            }
            return;
        }

        let mut tab = TabInstance::new(entry.clone(), self.hwnd);
        tab.set_cap_bg_cpu_enabled(self.config.cap_background_cpu);
        tab.set_close_children_on_quit(self.config.close_children_on_quit);
        self.tabs.push(tab);
        let idx = self.tabs.len() - 1;
        self.select_tab(Some(idx));
        let cc = self.content_client_rect();
        let cs = self.content_screen_rect();
        let vis = self.is_hub_visible_and_unminimized();
        let share = self.config.share_child_webview2_data;
        self.tabs[idx].launch_or_attach(self.hwnd, cc, cs, vis, share, &self.web_engine);
        if self.tabs[idx].state == TabState::Error {
            self.invalidate_app_file_caches();
        }
        self.update_health_timer();
        self.invalidate();
    }

    /// Shifts all cached tab-index fields cleanly after `self.tabs.insert(insert_idx, ...)`.
    fn adjust_indices_after_tab_insert(&mut self, insert_idx: usize) {
        if let Some(act) = self.active_tab {
            if insert_idx <= act {
                self.active_tab = Some(act + 1);
            }
        }
        if let Some(di) = self.drag_tab_idx {
            if insert_idx <= di {
                self.drag_tab_idx = Some(di + 1);
            }
        }
        if let Some(hi) = self.hover_tab {
            if insert_idx <= hi {
                self.hover_tab = Some(hi + 1);
            }
        }
        if let Some(hc) = self.hover_tab_close {
            if insert_idx <= hc {
                self.hover_tab_close = Some(hc + 1);
            }
        }
        if let Some(ha) = self.hover_tab_audio {
            if insert_idx <= ha {
                self.hover_tab_audio = Some(ha + 1);
            }
        }
        if insert_idx < self.tab_scroll_offset {
            self.tab_scroll_offset += 1;
        }
        self.hide_tab_preview();
    }

    /// Opens a link middle-clicked / Ctrl+Clicked inside any Shared-WebView2 tab as a new tab
    /// right next to the source tab (reading-order chain like Chrome/Edge, sharing cookies/AdBlock/EcoQoS).
    fn open_web_tab_from_request(&mut self, req: NewWebTabRequest) {
        let url = req.url.trim().to_string();
        let lower = url.to_ascii_lowercase();
        if url.len() > 8192 || (!lower.starts_with("http://") && !lower.starts_with("https://")) {
            return;
        }
        if self.tabs.len() >= MAX_OPEN_TABS {
            return;
        }
        self.cancel_web_env_idle_release();

        let source_idx = self
            .tabs
            .iter()
            .position(|t| t.web_slot_id() == Some(req.source_slot_id));
        let source_uid = source_idx.map(|i| self.tabs[i].uid);
        let insert_idx = if let (Some(si), Some(suid)) = (source_idx, source_uid) {
            if self.last_spawn_parent_uid == Some(suid) {
                if let Some(ci) = self
                    .last_spawn_child_uid
                    .and_then(|cuid| self.tabs.iter().position(|t| t.uid == cuid))
                    .filter(|&ci| ci > si)
                {
                    (ci + 1).min(self.tabs.len())
                } else {
                    (si + 1).min(self.tabs.len())
                }
            } else {
                (si + 1).min(self.tabs.len())
            }
        } else {
            self.tabs.len()
        };

        let (label, category) = friendly_web_tab_label_and_category(&url, &self.config.apps);
        let entry = HubAppEntry {
            id: next_ephemeral_web_tab_id(),
            name: label,
            subtitle: String::new(),
            executable_path: String::new(),
            web_url: url,
            arguments: String::new(),
            wake_arguments: String::new(),
            open_on_startup: false,
            top_crop_px: 0,
            category,
            sleep_policy: "WhenSilent".to_string(),
            sleep_after_minutes: 0,
            git_hub_repo: String::new(),
            asset_pattern: String::new(),
            installed_version: String::new(),
            environment: Vec::new(),
        };

        let mut tab = TabInstance::new_ephemeral_web(entry, self.hwnd);
        tab.set_cap_bg_cpu_enabled(self.config.cap_background_cpu);
        tab.set_close_children_on_quit(self.config.close_children_on_quit);
        let child_uid = tab.uid;

        self.tabs.insert(insert_idx, tab);
        self.adjust_indices_after_tab_insert(insert_idx);

        if let Some(suid) = source_uid {
            self.last_spawn_parent_uid = Some(suid);
            self.last_spawn_child_uid = Some(child_uid);
        }

        let activate = req.activate && !self.modal_open;
        if activate {
            self.select_tab(Some(insert_idx));
        } else if self.layout.max_visible_tabs > 0 {
            let vis_end = self
                .tab_scroll_offset
                .saturating_add(self.layout.max_visible_tabs);
            if insert_idx >= vis_end {
                let new_off = (insert_idx + 1).saturating_sub(self.layout.max_visible_tabs);
                if self.active_tab.map(|act| act >= new_off).unwrap_or(true) {
                    self.tab_scroll_offset = new_off;
                }
            }
        }
        let cc = self.content_client_rect();
        let cs = self.content_screen_rect();
        let vis = self.is_hub_visible_and_unminimized();
        let share = self.config.share_child_webview2_data;
        self.tabs[insert_idx].launch_or_attach(self.hwnd, cc, cs, vis, share, &self.web_engine);
        self.update_health_timer();
        self.invalidate();
    }

    /// Middle-clicking a Shared-WebView2 card on Home opens a new tab in the background
    /// (creates the primary tab if not open yet, or opens an extra tab of that app if already running).
    fn open_web_app_in_background(&mut self, entry: &HubAppEntry) {
        if !entry.is_web_app()
            || self.busy_status.contains_key(&entry.id)
            || self.tabs.len() >= MAX_OPEN_TABS
        {
            return;
        }
        self.cancel_web_env_idle_release();
        let already_open = self.tabs.iter().any(|t| t.app.id == entry.id);
        let mut tab = if already_open {
            let mut extra = entry.clone();
            extra.id = next_ephemeral_web_tab_id();
            extra.sleep_policy = "WhenSilent".to_string();
            extra.sleep_after_minutes = 0;
            TabInstance::new_ephemeral_web(extra, self.hwnd)
        } else {
            TabInstance::new(entry.clone(), self.hwnd)
        };
        tab.set_cap_bg_cpu_enabled(self.config.cap_background_cpu);
        tab.set_close_children_on_quit(self.config.close_children_on_quit);
        self.tabs.push(tab);
        let idx = self.tabs.len() - 1;
        if self.layout.max_visible_tabs > 0 {
            let vis_end = self
                .tab_scroll_offset
                .saturating_add(self.layout.max_visible_tabs);
            if idx >= vis_end {
                self.tab_scroll_offset = (idx + 1).saturating_sub(self.layout.max_visible_tabs);
            }
        }
        let cc = self.content_client_rect();
        let cs = self.content_screen_rect();
        let vis = self.is_hub_visible_and_unminimized();
        let share = self.config.share_child_webview2_data;
        self.tabs[idx].launch_or_attach(self.hwnd, cc, cs, vis, share, &self.web_engine);
        self.update_health_timer();
        self.invalidate();
    }

    pub fn select_tab(&mut self, index: Option<usize>) {
        self.select_tab_internal(index, true);
    }

    fn select_tab_internal(&mut self, index: Option<usize>, focus_now: bool) {
        if index != self.active_tab {
            if self.is_web_fullscreen {
                self.set_web_fullscreen(None, false, true);
            }
            if self.is_native_fullscreen {
                self.set_native_fullscreen(false, false);
            }
        }
        if let Some(idx) = index {
            if idx >= self.tabs.len() {
                return;
            }
        }
        if index != self.active_tab {
            self.last_hide_or_switch = Some(Instant::now());
            self.last_spawn_parent_uid = None;
            self.last_spawn_child_uid = None;
            crate::webview::clear_new_tab_intent();
            self.hide_tab_preview();
            self.tooltip.hide();
            self.tooltip_text = None;
            if self.addr_focused {
                self.unfocus_address_bar(false);
            }
        }
        self.active_tab = index;
        if index.is_none() && self.page_index == 2 {
            self.ensure_hist_edit();
        }
        if !self.addr_focused {
            let live = self.active_web_url();
            self.address_bar_text = live.clone();
            self.set_addr_edit_text(&live);
        }
        if index.is_some() {
            self.tab_scroll_follow_active = true;
        }
        // Synchronously restore SharedWebView2 browser broker to NORMAL priority (< 0.05 ms) BEFORE
        // sending COM SetBounds/SetIsVisible/Resume so switching back from Stream Tube/Home never stalls!
        if index
            .and_then(|i| self.tabs.get(i))
            .map(|t| t.is_web())
            .unwrap_or(false)
        {
            restore_pid_normal_fast(self.web_engine.browser_pid());
        }
        let cc = self.content_client_rect();
        let cs = self.content_screen_rect();
        let vis = self.is_hub_visible_and_unminimized();
        for (i, t) in self.tabs.iter_mut().enumerate() {
            let active = index == Some(i);
            t.set_active(active);
            t.sync_visibility_and_bounds(cc, cs, vis);
        }
        if index.is_some() {
            if focus_now {
                self.request_deferred_focus();
            }
        } else {
            if focus_now && vis && !self.modal_open {
                unsafe {
                    if GetForegroundWindow() != self.hwnd {
                        let _ = SetForegroundWindow(self.hwnd);
                    }
                }
            }
            self.refresh_ram_text();
        }
        self.sync_hotkeys_for_foreground();
        self.schedule_web_and_child_efficiency();
        self.invalidate();
    }

    /// Posts a coalesced, unborrowed focus transfer (`WM_DEFERRED_FOCUS_ACTIVE`) so cross-process
    /// `ICoreWebView2Controller::MoveFocus` and `SetForegroundWindow(child_hwnd)` NEVER execute inside
    /// `WM_ACTIVATE` or while `RefCell<HubApp>` is mutably borrowed!
    fn request_deferred_focus(&self) {
        self.request_deferred_focus_mode(true);
    }

    fn request_deferred_focus_if_hub_focused(&self) {
        self.request_deferred_focus_mode(false);
    }

    fn request_deferred_focus_mode(&self, force: bool) {
        if self.torn_down || self.modal_open {
            return;
        }
        let desired: u8 = if force { 2 } else { 1 };
        let prev = FOCUS_DEFER_MODE.fetch_max(desired, Ordering::AcqRel);
        if prev == 0 {
            unsafe {
                if PostMessageW(self.hwnd, WM_DEFERRED_FOCUS_ACTIVE, WPARAM(desired as usize), LPARAM(0)).is_err() {
                    FOCUS_DEFER_MODE.store(0, Ordering::Release);
                }
            }
        }
    }

    /// Immediately restores NORMAL priority for any newly active WebView2 / ChildSharedWebView2 tab,
    /// then arms a 4s debounced background EcoQoS + Working Set trim for inactive renderers / background native apps
    /// (fast RAM release without Working Set thrashing on rapid tab switches!).
    fn schedule_web_and_child_efficiency(&self) {
        if self.torn_down {
            return;
        }
        unsafe {
            let _ = PostMessageW(self.hwnd, WM_SYNC_PROCESS_EFFICIENCY, WPARAM(0), LPARAM(0));
            let _ = SetTimer(self.hwnd, TIMER_WEB_EFF, 4_000, None);
        }
    }

    fn schedule_web_and_child_efficiency_now(&self) {
        if self.torn_down {
            return;
        }
        unsafe {
            let _ = PostMessageW(self.hwnd, WM_SYNC_PROCESS_EFFICIENCY, WPARAM(1), LPARAM(0));
        }
    }

    /// Snapshots MonitorTargets WITHOUT calling WebView2 COM `FrameId()` while `HubApp` is borrowed,
    /// returning `(targets, pending_web_slots)` so callers can resolve `frame_id` after dropping the borrow!
    fn snapshot_monitor_targets_no_com(&self) -> (MonitorTargets, Vec<(usize, Rc<RefCell<WebTabSlot>>)>) {
        let hub_pid = unsafe { windows::Win32::System::Threading::GetCurrentProcessId() };
        let mut web_tabs = Vec::new();
        let mut web_slots = Vec::new();
        let mut native_tabs = Vec::new();
        for t in &self.tabs {
            if t.is_web() {
                if let Some(ref slot) = t.web_slot {
                    web_slots.push((web_tabs.len(), slot.clone()));
                }
                web_tabs.push(MonitorWebTabTarget {
                    name: t.app.name.clone(),
                    frame_id: 0,
                    is_active: t.is_active,
                    is_playing_audio: t.has_active_audio,
                    is_sleeping: t.is_sleeping,
                });
            } else if t.state == TabState::Embedded && t.child_pid != 0 {
                native_tabs.push(MonitorNativeTabTarget {
                    name: t.app.name.clone(),
                    child_pid: t.child_pid,
                    is_active: t.is_active,
                    is_playing_audio: t.has_active_audio,
                    is_sleeping: t.is_sleeping,
                    uses_shared_wv2: t.uses_shared_child_wv2,
                });
            }
        }
        let targets = MonitorTargets {
            hub_pid,
            shared_wv2_bpid: self.web_engine.browser_pid(),
            wv2_procs: Vec::new(),
            web_tabs,
            native_tabs,
            yt_codec_mode: self.config.yt_codec_mode.clone(),
            optimize_media: self.config.web_optimize_media,
        };
        (targets, web_slots)
    }

    fn toggle_resource_monitor(&mut self) {
        self.hide_tab_preview();
        self.tooltip.hide();
        self.hide_addr_suggestions();
        // Seed initial targets with zero COM calls under RefMut<HubApp>; WM_MONITOR_REFRESH_TARGETS
        // immediately populates live FrameIds & GetProcessExtendedInfos with ZERO HubApp borrow held!
        let (init, _) = self.snapshot_monitor_targets_no_com();
        if self.monitor.toggle(self.hwnd, init) {
            unsafe {
                let _ = PostMessageW(self.hwnd, WM_MONITOR_REFRESH_TARGETS, WPARAM(0), LPARAM(0));
            }
        }
        self.invalidate();
    }

    pub fn close_tab_at(&mut self, idx: usize, immediate_kill: bool) {
        if idx >= self.tabs.len() {
            return;
        }
        // Clear any active tab drag/hover state immediately so stale layout.tab_rects can never index out of bounds!
        if self.drag_tab_idx.is_some() {
            self.drag_tab_idx = None;
            self.is_dragging_tab = false;
            unsafe {
                let _ = ReleaseCapture();
            }
        }
        self.hover_tab = None;
        self.hover_tab_close = None;
        self.hover_tab_audio = None;
        self.hide_tab_preview();
        self.tooltip.hide();
        self.hide_addr_suggestions();
        if self.active_tab == Some(idx) {
            if self.is_web_fullscreen {
                self.set_web_fullscreen(None, false, true);
            }
            if self.is_native_fullscreen {
                self.set_native_fullscreen(false, false);
            }
        }
        let was_fg = self.is_hub_or_child_foreground();
        let mut tab = self.tabs.remove(idx);
        let was_web = tab.is_web();
        tab.close_child(immediate_kill);

        // Keep shared ICoreWebView2Environment warm for 12s grace period before releasing so fast close+reopen
        // never hits WebView2's async UDF shutdown lock race (0x8007139F), while idle still drops to ~0 MB RAM!
        if was_web && !self.tabs.iter().any(|t| t.is_web()) {
            self.schedule_web_env_idle_release();
        }

        if self.active_tab == Some(idx) && self.addr_focused {
            self.unfocus_address_bar(false);
        }
        let next = if self.tabs.is_empty() {
            None
        } else if let Some(cur) = self.active_tab {
            if cur == idx {
                Some(idx.min(self.tabs.len() - 1))
            } else if cur > idx {
                Some(cur - 1)
            } else {
                Some(cur)
            }
        } else {
            None
        };
        if self.active_tab == Some(idx) {
            self.address_bar_text.clear();
        }
        self.select_tab_internal(next, was_fg);
        if !self.addr_focused {
            let live = self.active_web_url();
            self.address_bar_text = live.clone();
            self.set_addr_edit_text(&live);
        }
        self.sync_unread_tray_and_flash(false);
        self.update_health_timer();
        self.schedule_trim();
    }

    fn reload_web_tab(&mut self, idx: usize) {
        if idx >= self.tabs.len() || !self.tabs[idx].is_web() {
            return;
        }
        let needs_recreate = self.tabs[idx].state == TabState::Error
            || self.tabs[idx]
                .web_slot
                .as_ref()
                .map(|s| s.borrow().error.is_some() || s.borrow().closed)
                .unwrap_or(true);
        if needs_recreate {
            let cc = self.content_client_rect();
            let cs = self.content_screen_rect();
            let vis = self.is_hub_visible_and_unminimized();
            let share = self.config.share_child_webview2_data;
            self.tabs[idx].launch_or_attach(self.hwnd, cc, cs, vis, share, &self.web_engine);
            self.invalidate();
        } else {
            // Wake suspended tab BEFORE Reload so is_sleeping/is_suspended never desync!
            self.tabs[idx].wake_now();
            if let Some(ref s) = self.tabs[idx].web_slot {
                WebTabSlot::reload_rc(s);
            }
            self.invalidate();
        }
    }

    pub fn sync_all_tabs_visibility_and_bounds(&mut self) {
        self.sync_addr_edit_bounds();
        self.sync_hist_edit_bounds();
        let cc = self.content_client_rect();
        let cs = self.content_screen_rect();
        let vis = self.is_hub_visible_and_unminimized();
        for t in &mut self.tabs {
            t.sync_visibility_and_bounds(cc, cs, vis);
        }
    }

    pub fn sync_active_tab_bounds(&mut self) {
        self.sync_addr_edit_bounds();
        self.sync_hist_edit_bounds();
        let cc = self.content_client_rect();
        let cs = self.content_screen_rect();
        for t in &mut self.tabs {
            if t.is_active {
                t.sync_bounds_only(cc, cs);
            }
        }
    }

    /// Lockstep pre-commit sync during WM_WINDOWPOSCHANGING so owned native children
    /// move on the exact same DWM compositor frame with 0-pixel trailing lag (0 IPC on pure WebView2 moves).
    pub fn sync_active_for_outer_rect(&mut self, outer: RECT) {
        // When maximized, WM_NCCALCSIZE clips the invisible WS_THICKFRAME overhang (-8..-16px) to rcWork!
        let eff = if self.is_maximized() && !self.is_any_fullscreen() {
            unsafe {
                let hmon = MonitorFromRect(&outer, MONITOR_DEFAULTTONEAREST);
                let mut mi = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if GetMonitorInfoW(hmon, &mut mi).as_bool() {
                    mi.rcWork
                } else {
                    outer
                }
            }
        } else {
            outer
        };
        let bar_h = self.chrome_top_phys_h();
        let pad = self.content_border_pad();
        let cs = RECT {
            left: eff.left + pad,
            top: eff.top + bar_h,
            right: (eff.right - pad).max(eff.left + pad + 1),
            bottom: (eff.bottom - pad).max(eff.top + bar_h + 1),
        };
        let cc = RECT {
            left: pad,
            top: bar_h,
            right: (eff.right - eff.left - pad).max(pad + 1),
            bottom: (eff.bottom - eff.top - pad).max(bar_h + 1),
        };
        for t in &mut self.tabs {
            if t.is_active {
                t.sync_bounds_pre_commit(cc, cs);
            }
        }
    }

    /// Returns true when `(x, y)` lies on empty draggable chrome in the top tab bar (WM_NCHITTEST HTCAPTION).
    pub fn is_caption_drag_area(&self, x: i32, y: i32) -> bool {
        if y < 0 || y >= D2dTheme::TAB_BAR_H {
            return false;
        }
        let lo = &self.layout;
        if pt_in_rect(lo.home_rect, x, y) || pt_in_rect(lo.new_tab_rect, x, y) {
            return false;
        }
        for i in 3..6 {
            if pt_in_rect(lo.right_btn_rects[i], x, y) {
                return false;
            }
        }
        for &r in &lo.tab_rects {
            if pt_in_rect(r, x, y) {
                return false;
            }
        }
        true
    }

    pub fn handle_dropped_paths(&mut self, paths: &[String]) {
        let mut last_entry: Option<HubAppEntry> = None;
        for p in paths {
            if p.starts_with("http://") || p.starts_with("https://") {
                let mut entry = HubAppEntry::default();
                entry.id = format!(
                    "cli-web-{}-{}",
                    self.tabs.len(),
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_nanos())
                        .unwrap_or(0)
                );
                entry.name = p.replace("https://", "").replace("http://", "").replace("www.", "");
                entry.web_url = p.clone();
                entry.category = "Social".into();
                self.open_or_focus_app(&entry);
                continue;
            }
            if let Some((exe, args, name)) = resolve_shortcut_or_exe(p) {
                if let Some(existing) = self
                    .config
                    .apps
                    .iter()
                    .find(|a| !a.is_web_app() && a.resolved_executable_path().eq_ignore_ascii_case(&exe))
                    .cloned()
                {
                    last_entry = Some(existing);
                } else {
                    let mut entry = HubAppEntry::default();
                    entry.name = name;
                    entry.executable_path = exe;
                    entry.arguments = args;
                    entry.subtitle = "Kéo thả vào RustHub".into();
                    self.config.apps.push(entry.clone());
                    self.config.save();
                    last_entry = Some(entry);
                }
            }
        }
        if let Some(entry) = last_entry {
            self.invalidate_app_file_caches();
            self.open_or_focus_app(&entry);
        }
        self.invalidate();
    }

    // --- Manual GitHub Update Checker & Installer ---

    fn run_manual_update_check(&mut self) {
        if self.is_checking_updates {
            return;
        }
        self.invalidate_app_file_caches();
        let targets: Vec<HubAppEntry> = self
            .config
            .apps
            .iter()
            .filter(|a| !a.is_web_app() && a.exists_or_web() && !a.git_hub_repo.is_empty())
            .cloned()
            .collect();
        if targets.is_empty() {
            self.banner_notice = "Chưa có ứng dụng nào gắn GitHub repo để kiểm tra cập nhật.".into();
            self.invalidate();
            return;
        }
        self.is_checking_updates = true;
        self.banner_notice = format!("Đang kiểm tra cập nhật trên GitHub ({} ứng dụng)...", targets.len());
        self.invalidate();

        let tx = self.tx.clone();
        let hub = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            let mut results = Vec::new();
            let mut updates = 0usize;
            let mut errs = 0usize;
            let mut parts = Vec::new();
            for app in &targets {
                let res = store::check_single_app_update(app);
                if !res.error.is_empty() {
                    errs += 1;
                    parts.push(format!("{} (lỗi)", app.name));
                } else if res.has_update {
                    updates += 1;
                    parts.push(format!("{} có v{}", app.name, res.latest_version));
                } else {
                    let v = if res.current_version.is_empty() {
                        &res.latest_version
                    } else {
                        &res.current_version
                    };
                    parts.push(format!("{} v{}", app.name, v));
                }
                results.push(res);
            }
            let summary = if updates > 0 {
                format!("Có {updates} bản cập nhật mới · {}", parts.join("  ·  "))
            } else if errs > 0 {
                format!("Kiểm tra xong ({errs} lỗi mạng/API) · {}", parts.join("  ·  "))
            } else {
                format!("Tất cả đã ở bản mới nhất · {}", parts.join("  ·  "))
            };
            let _ = tx.send(StoreEvent::UpdateCheckDone { results, summary });
            unsafe {
                let _ = PostMessageW(HWND(hub as *mut _), WM_STORE_EVENT, WPARAM(0), LPARAM(0));
            }
        });
    }

    fn check_single_app_update_async(&mut self, app_id: &str) {
        if self.is_checking_updates {
            return;
        }
        let Some(app) = self
            .config
            .apps
            .iter()
            .find(|a| a.id == app_id && !a.is_web_app() && !a.git_hub_repo.is_empty())
            .cloned()
        else {
            return;
        };
        self.invalidate_app_file_caches();
        self.is_checking_updates = true;
        self.banner_notice = format!("Đang kiểm tra bản mới cho {} trên GitHub...", app.name);
        self.invalidate();

        let tx = self.tx.clone();
        let hub = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            let res = store::check_single_app_update(&app);
            let summary = if !res.error.is_empty() {
                format!("{}: lỗi kiểm tra cập nhật ({})", app.name, res.error)
            } else if res.has_update {
                format!(
                    "{} có bản mới v{} (hiện tại v{}) — bấm nút cập nhật trên thẻ hoặc dùng updater trong app.",
                    app.name,
                    res.latest_version,
                    if res.current_version.is_empty() { "?" } else { &res.current_version }
                )
            } else {
                let v = if res.current_version.is_empty() {
                    &res.latest_version
                } else {
                    &res.current_version
                };
                format!("{} đã ở bản mới nhất v{v}.", app.name)
            };
            let _ = tx.send(StoreEvent::UpdateCheckDone {
                results: vec![res],
                summary,
            });
            unsafe {
                let _ = PostMessageW(HWND(hub as *mut _), WM_STORE_EVENT, WPARAM(0), LPARAM(0));
            }
        });
    }

    fn update_single_app(&mut self, app_id: &str) {
        let Some(app) = self.config.apps.iter().find(|a| a.id == app_id).cloned() else {
            return;
        };
        if app.git_hub_repo.is_empty() || self.busy_status.contains_key(&app.id) {
            return;
        }
        let mut closing_pid = 0u32;
        let mut exclude_wv2 = false;
        if let Some(ti) = self.tabs.iter().position(|t| t.app.id == app.id) {
            closing_pid = self.tabs[ti].child_pid;
            exclude_wv2 = self.tabs[ti].uses_shared_child_wv2;
            self.close_tab_at(ti, false);
        }
        let exe_path = app.resolved_executable_path();
        let existing_dir = Path::new(&exe_path).parent().map(|p| p.to_path_buf());
        let folder = existing_dir
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| app.name.clone());
        let pref_exe = Path::new(&exe_path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();

        let cached_rel = self.update_results.get(&app.id).map(|r| r.release.clone());
        self.busy_status.insert(app.id.clone(), "Kiểm tra...".into());
        self.invalidate();

        let tx = self.tx.clone();
        let hub = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            // Wait deterministically for the closed app process to release its .exe file lock (fixes 650ms vs 1100ms race!)
            if closing_pid != 0 {
                if !wait_pid_exit(closing_pid, 2200) {
                    kill_process_tree_filtered(closing_pid, exclude_wv2);
                    let _ = wait_pid_exit(closing_pid, 800);
                }
            }
            let rel: GitHubReleaseInfo = cached_rel
                .filter(|r| !r.download_url.is_empty())
                .unwrap_or_else(|| store::fetch_latest_release(&app.git_hub_repo, &app.asset_pattern));
            if !rel.error.is_empty() {
                let _ = tx.send(StoreEvent::AppInstallFinished {
                    key: app.id.clone(),
                    app_id: Some(app.id),
                    catalog_item: None,
                    custom_repo: None,
                    version: String::new(),
                    installed_exe: Err(rel.error),
                });
                unsafe {
                    let _ = PostMessageW(HWND(hub as *mut _), WM_STORE_EVENT, WPARAM(0), LPARAM(0));
                }
                return;
            }
            let key_p = app.id.clone();
            let tx_p = tx.clone();
            let installed = store::download_and_install(
                &rel,
                &folder,
                &pref_exe,
                existing_dir.as_deref(),
                |msg| {
                    let _ = tx_p.send(StoreEvent::BusyProgress {
                        key: key_p.clone(),
                        text: msg.to_string(),
                    });
                    unsafe {
                        let _ = PostMessageW(HWND(hub as *mut _), WM_STORE_EVENT, WPARAM(0), LPARAM(0));
                    }
                },
            );
            let _ = tx.send(StoreEvent::AppInstallFinished {
                key: app.id.clone(),
                app_id: Some(app.id),
                catalog_item: None,
                custom_repo: None,
                version: rel.normalized_version,
                installed_exe: installed,
            });
            unsafe {
                let _ = PostMessageW(HWND(hub as *mut _), WM_STORE_EVENT, WPARAM(0), LPARAM(0));
            }
        });
    }

    fn handle_catalog_action(&mut self, item: CatalogAppItem) {
        // Check if already installed
        if let Some(existing) = self
            .config
            .apps
            .iter()
            .find(|a| {
                a.id.eq_ignore_ascii_case(&item.id)
                    || (!item.web_url.is_empty() && same_catalog_web_url(&a.web_url, &item.web_url))
                    || (!item.git_hub_repo.is_empty()
                        && a.git_hub_repo.eq_ignore_ascii_case(&item.git_hub_repo)
                        && (item.asset_pattern.is_empty()
                            || a.asset_pattern.eq_ignore_ascii_case(&item.asset_pattern)))
            })
            .cloned()
        {
            if let Some(u) = self.update_results.get(&existing.id) {
                if u.has_update {
                    self.update_single_app(&existing.id);
                    return;
                }
            }
            if existing.exists_or_web() {
                self.open_or_focus_app(&existing);
                return;
            }
        }

        // Instant Shared-WebView2 Web App -> add & open immediately (0 download!)
        if !item.web_url.is_empty() {
            let entry = HubAppEntry {
                id: item.id.clone(),
                name: item.name.clone(),
                subtitle: item.description.clone(),
                executable_path: String::new(),
                web_url: item.web_url.clone(),
                arguments: String::new(),
                wake_arguments: String::new(),
                open_on_startup: false,
                top_crop_px: 0,
                category: item.category.clone(),
                sleep_policy: item.sleep_policy.clone(),
                sleep_after_minutes: item.sleep_after_minutes,
                git_hub_repo: String::new(),
                asset_pattern: String::new(),
                installed_version: String::new(),
                environment: Vec::new(),
            };
            self.config.apps.push(entry.clone());
            self.config.save();
            self.banner_notice = format!("Đã thêm {} (WebView2 gộp nhân).", entry.name);
            self.open_or_focus_app(&entry);
            return;
        }

        // GitHub Release download & install
        if self.busy_status.contains_key(&item.id) {
            return;
        }
        self.busy_status.insert(item.id.clone(), "Đang tìm bản mới...".into());
        self.invalidate();

        let tx = self.tx.clone();
        let hub = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            let rel = store::fetch_latest_release(&item.git_hub_repo, &item.asset_pattern);
            if !rel.error.is_empty() {
                let _ = tx.send(StoreEvent::AppInstallFinished {
                    key: item.id.clone(),
                    app_id: None,
                    catalog_item: Some(item),
                    custom_repo: None,
                    version: String::new(),
                    installed_exe: Err(rel.error),
                });
                unsafe {
                    let _ = PostMessageW(HWND(hub as *mut _), WM_STORE_EVENT, WPARAM(0), LPARAM(0));
                }
                return;
            }
            let key_p = item.id.clone();
            let tx_p = tx.clone();
            let installed = store::download_and_install(
                &rel,
                &item.install_folder,
                &item.preferred_exe,
                None,
                |msg| {
                    let _ = tx_p.send(StoreEvent::BusyProgress {
                        key: key_p.clone(),
                        text: msg.to_string(),
                    });
                    unsafe {
                        let _ = PostMessageW(HWND(hub as *mut _), WM_STORE_EVENT, WPARAM(0), LPARAM(0));
                    }
                },
            );
            let _ = tx.send(StoreEvent::AppInstallFinished {
                key: item.id.clone(),
                app_id: None,
                catalog_item: Some(item),
                custom_repo: None,
                version: rel.normalized_version,
                installed_exe: installed,
            });
            unsafe {
                let _ = PostMessageW(HWND(hub as *mut _), WM_STORE_EVENT, WPARAM(0), LPARAM(0));
            }
        });
    }

    fn install_custom_github_repo(&mut self, raw_input: &str) {
        let repo = store::normalize_github_repo(raw_input);
        if repo.is_empty() {
            self.banner_notice = "Định dạng GitHub repo không hợp lệ (dùng owner/repo).".into();
            self.invalidate();
            return;
        }
        let repo_name = repo.split('/').nth(1).unwrap_or("App").to_string();
        let key = format!("custom-{repo}");
        if self.busy_status.contains_key(&key) {
            return;
        }
        self.busy_status.insert(key.clone(), format!("Đang tải {repo}..."));
        self.banner_notice = format!("Đang tải bản phát hành mới nhất của {repo}...");
        self.invalidate();

        let tx = self.tx.clone();
        let hub = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            let rel = store::fetch_latest_release(&repo, "");
            if !rel.error.is_empty() {
                let _ = tx.send(StoreEvent::AppInstallFinished {
                    key,
                    app_id: None,
                    catalog_item: None,
                    custom_repo: Some(repo),
                    version: String::new(),
                    installed_exe: Err(rel.error),
                });
                unsafe {
                    let _ = PostMessageW(HWND(hub as *mut _), WM_STORE_EVENT, WPARAM(0), LPARAM(0));
                }
                return;
            }
            let key_p = key.clone();
            let tx_p = tx.clone();
            let installed = store::download_and_install(&rel, &repo_name, "", None, |msg| {
                let _ = tx_p.send(StoreEvent::BusyProgress {
                    key: key_p.clone(),
                    text: msg.to_string(),
                });
                unsafe {
                    let _ = PostMessageW(HWND(hub as *mut _), WM_STORE_EVENT, WPARAM(0), LPARAM(0));
                }
            });
            let _ = tx.send(StoreEvent::AppInstallFinished {
                key,
                app_id: None,
                catalog_item: None,
                custom_repo: Some(repo),
                version: rel.normalized_version,
                installed_exe: installed,
            });
            unsafe {
                let _ = PostMessageW(HWND(hub as *mut _), WM_STORE_EVENT, WPARAM(0), LPARAM(0));
            }
        });
    }

    fn drain_store_events(&mut self) {
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                StoreEvent::UpdateCheckDone { results, summary } => {
                    self.is_checking_updates = false;
                    for r in results {
                        self.update_results.insert(r.app_id.clone(), r);
                    }
                    self.banner_notice = summary;
                }
                StoreEvent::BusyProgress { key, text } => {
                    if key.starts_with("custom-") {
                        self.banner_notice = format!("{}: {text}", key.trim_start_matches("custom-"));
                    }
                    self.busy_status.insert(key, text);
                }
                StoreEvent::AppInstallFinished {
                    key,
                    app_id,
                    catalog_item,
                    custom_repo,
                    version,
                    installed_exe,
                } => {
                    self.invalidate_app_file_caches();
                    self.busy_status.remove(&key);
                    match installed_exe {
                        Ok(exe) => {
                            if let Some(id) = app_id {
                                let mut updated_entry = None;
                                if let Some(a) = self.config.apps.iter_mut().find(|x| x.id == id) {
                                    a.executable_path = exe;
                                    a.installed_version = version.clone();
                                    updated_entry = Some(a.clone());
                                    self.banner_notice =
                                        format!("Đã cập nhật {} lên v{} thành công.", a.name, version);
                                }
                                if let Some(ref updated) = updated_entry {
                                    if let Some(t) = self.tabs.iter_mut().find(|t| {
                                        t.app.id == updated.id
                                            && t.state != TabState::Embedded
                                            && t.state != TabState::Launching
                                    }) {
                                        t.app = updated.clone();
                                    }
                                }
                                self.update_results.remove(&id);
                                self.config.save();
                            } else if let Some(cat) = catalog_item {
                                let entry = HubAppEntry {
                                    id: cat.id.clone(),
                                    name: cat.name.clone(),
                                    subtitle: format!("{} · {}", cat.stack_tag, cat.git_hub_repo),
                                    executable_path: exe,
                                    web_url: String::new(),
                                    arguments: String::new(),
                                    wake_arguments: cat.wake_arguments,
                                    open_on_startup: false,
                                    top_crop_px: 0,
                                    category: cat.category,
                                    sleep_policy: cat.sleep_policy,
                                    sleep_after_minutes: cat.sleep_after_minutes,
                                    git_hub_repo: cat.git_hub_repo,
                                    asset_pattern: cat.asset_pattern,
                                    installed_version: version.clone(),
                                    environment: cat.default_env,
                                };
                                self.config.apps.retain(|a| a.id != entry.id);
                                self.config.apps.push(entry.clone());
                                if let Some(t) = self.tabs.iter_mut().find(|t| {
                                    t.app.id == entry.id
                                        && t.state != TabState::Embedded
                                        && t.state != TabState::Launching
                                }) {
                                    t.app = entry.clone();
                                }
                                self.config.save();
                                self.banner_notice =
                                    format!("Đã cài xong {} v{}. Bấm để mở!", entry.name, version);
                            } else if let Some(repo) = custom_repo {
                                let name = repo.split('/').nth(1).unwrap_or("App").to_string();
                                let mut entry = HubAppEntry::default();
                                entry.name = name.clone();
                                entry.subtitle = format!("GitHub · {repo}");
                                entry.executable_path = exe;
                                entry.git_hub_repo = repo;
                                entry.installed_version = version.clone();
                                self.config.apps.push(entry);
                                self.config.save();
                                self.banner_notice = format!("Đã cài xong {name} v{version}.");
                            }
                        }
                        Err(e) => {
                            self.banner_notice = format!("Cài đặt / cập nhật thất bại: {e}");
                        }
                    }
                }
            }
        }
        self.invalidate();
    }

    // --- Health, Audio, Smart Sleep & Hotkeys ---

    fn sleep_global_config(&self) -> crate::dock::SleepGlobalConfig {
        crate::dock::SleepGlobalConfig {
            enabled: self.config.sleep_enabled,
            never_with_media: self.config.sleep_never_with_media,
            when_hub_hidden: self.config.sleep_when_hub_hidden,
            default_minutes: self.config.sleep_default_minutes,
        }
    }

    fn detect_game_mode(&self) -> bool {
        if self.is_any_fullscreen() {
            return false;
        }
        let mut own_pids: Vec<u32> = Vec::with_capacity(self.tabs.len() * 2 + 4);
        let bpid = self.web_engine.browser_pid();
        if bpid != 0 {
            own_pids.push(bpid);
        }
        for t in &self.tabs {
            if !t.is_web() && t.child_pid != 0 {
                if let Some(ref pmap) = self.cached_proc_map {
                    own_pids.extend(pmap.pids_under(t.child_pid));
                } else {
                    own_pids.push(t.child_pid);
                }
            }
        }
        crate::sys::is_fullscreen_game_active(self.hwnd, &own_pids)
    }

    fn leave_game_mode_if_active(&mut self, _defer_sync: bool) {
        self.game_mode_first_seen = None;
        if !self.is_game_mode {
            return;
        }
        self.is_game_mode = false;
        crate::sys::set_game_mode_notif_suppressed(false);
        restore_pid_normal_fast(self.web_engine.browser_pid());
        if let Some(i) = self.active_tab {
            if let Some(t) = self.tabs.get(i) {
                if !t.is_web() && t.child_pid != 0 {
                    restore_pid_normal_fast(t.child_pid);
                }
            }
        }
        self.update_health_timer();
        self.schedule_web_and_child_efficiency();
        self.invalidate();
    }

    fn on_health_tick(&mut self) {
        self.health_tick_count = self.health_tick_count.wrapping_add(1);
        let cs = self.content_screen_rect();
        let vis = self.is_hub_visible_and_unminimized();
        let raw_game = if self.modal_open || (vis && self.is_hub_or_child_foreground()) {
            false
        } else {
            self.detect_game_mode()
        };
        // Require 8s of sustained fullscreen game activity before entering Game-Mode so screenshots,
        // Alt+Tab peeks, and transient system overlays NEVER freeze or sleep user tabs!
        let game_now = if raw_game {
            if self.is_game_mode {
                true
            } else {
                let first = *self.game_mode_first_seen.get_or_insert_with(Instant::now);
                first.elapsed() >= Duration::from_secs(8)
            }
        } else {
            self.game_mode_first_seen = None;
            false
        };
        let entered_game = !self.is_game_mode && game_now;
        if entered_game {
            self.is_game_mode = true;
            crate::sys::set_game_mode_notif_suppressed(true);
            self.unfocus_address_bar(false);
            if let Some(ref mut r) = self.renderer {
                r.release_backbuffer();
            }
            trim_self_memory();
        } else if self.is_game_mode && !game_now {
            self.leave_game_mode_if_active(false);
        }
        self.update_health_timer();
        let eff_vis = vis;

        // Offload WASAPI audio enumeration & Toolhelp32 snapshot to ONE persistent parked worker thread
        // (zero per-tick OS thread creation / DLL_THREAD_ATTACH churn and zero UI-thread audio endpoint stalls!)
        let has_live_native = self
            .tabs
            .iter()
            .any(|t| !t.is_web() && t.state == TabState::Embedded && !t.is_sleeping && t.child_pid != 0);
        if has_live_native {
            let gen = self.audio_scan_gen;
            let worker = self
                .audio_worker
                .get_or_insert_with(|| PersistentAudioWorker::spawn(self.hwnd));
            worker.request_scan(gen);
        } else {
            self.cached_audio_snap.clear();
            self.cached_proc_map = None;
            self.shared_wv2_audio_active = false;
        }

        let mut changed = false;
        let mut shared_child_sleep_changed = false;
        let mut newly_audio_idx: Option<usize> = None;

        let allow_auto_sleep = !self.modal_open;
        let shared_wv2_audio = self.shared_wv2_audio_active;
        let sleep_cfg = self.sleep_global_config();
        self.history.save_if_dirty_due();
        let mut unhidden_tab_idx: Option<usize> = None;
        for (i, t) in self.tabs.iter_mut().enumerate() {
            if unhidden_tab_idx.is_none() && t.check_self_unhidden(vis) {
                unhidden_tab_idx = Some(i);
            }
            if t.poll_health(cs, eff_vis) {
                changed = true;
            }
            let was_sleeping = t.is_sleeping;
            let (ac, started) = t.update_audio_and_sleep(
                &self.cached_audio_snap,
                self.cached_proc_map.as_ref(),
                false,
                allow_auto_sleep,
                eff_vis,
                &[],
                shared_wv2_audio,
                sleep_cfg,
            );
            if t.uses_shared_child_wv2 && t.is_sleeping != was_sleeping {
                shared_child_sleep_changed = true;
            }
            if ac {
                changed = true;
            }
            if started {
                newly_audio_idx = Some(i);
            }
        }
        // Game-Mode sheds CPU/RAM silently via EcoQoS + Working Set trim + 6s health cadence
        // WITHOUT suspending or hiding tabs so Alt+Tabbing back & forth while gaming stays instant!
        if entered_game {
            self.schedule_web_and_child_efficiency_now();
        } else if shared_child_sleep_changed {
            self.schedule_web_and_child_efficiency();
        }

        let active_native_fs = self
            .active_tab
            .and_then(|i| self.tabs.get(i))
            .map(|t| !t.is_web() && t.native_fullscreen)
            .unwrap_or(false);
        if active_native_fs && !self.is_native_fullscreen && !entered_game {
            self.set_native_fullscreen(true, false);
            changed = true;
        } else if !active_native_fs && self.is_native_fullscreen {
            self.set_native_fullscreen(false, false);
            changed = true;
        }

        // If an inactive docked app (e.g. fMess) un-hid itself when user clicked a Windows Toast notification,
        // restore RustHub and switch cleanly to that tab!
        if let Some(wake_idx) = unhidden_tab_idx {
            if !self.modal_open {
                self.activate_tab_from_notification(wake_idx);
                changed = true;
            }
        }

        if self.config.auto_mute_other_audio {
            if let Some(winner) = newly_audio_idx {
                self.mute_other_audio_tabs(winner);
                changed = true;
            }
        }

        if changed {
            self.sync_unread_tray_and_flash(true);
        }

        // Only refresh footer RAM every ~5s when Home is actually visible, and only repaint if text changed!
        if self.active_tab.is_none() && vis && (self.health_tick_count % 3 == 0) {
            if self.refresh_ram_text() {
                changed = true;
            }
        }
        if changed {
            self.invalidate();
        }
    }

    fn sync_unread_tray_and_flash(&mut self, notify_flash: bool) {
        let total_unread: u32 = self
            .tabs
            .iter()
            .map(|t| {
                if t.unread_count > 0 {
                    t.unread_count
                } else if t.has_unread_dot {
                    1
                } else {
                    0
                }
            })
            .sum();
        if let Some(ref mut tray) = self.tray {
            if total_unread > 0 {
                tray.set_tooltip(&format!("RustHub · {total_unread} thông báo mới"));
            } else {
                tray.set_tooltip("RustHub — Native Application Hub");
            }
        }
        if notify_flash
            && total_unread > self.last_unread_total
            && !self.is_hub_or_child_foreground()
            && !self.is_game_mode
            && !crate::sys::is_windows_dnd_active()
        {
            flash_taskbar_subtle(self.hwnd);
        }
        self.last_unread_total = total_unread;
    }

    fn activate_tab_from_notification(&mut self, idx: usize) {
        if idx >= self.tabs.len() {
            return;
        }
        if !self.is_hub_visible_and_unminimized() {
            // Update active_tab flags BEFORE restore_from_tray() WITHOUT calling sync_visibility_and_bounds(..., false)
            // so the waking native app (e.g. fMess) NEVER gets a spurious SW_HIDE or background EcoQoS!
            if self.active_tab != Some(idx) {
                if self.is_web_fullscreen {
                    self.set_web_fullscreen(None, false, true);
                }
                if self.is_native_fullscreen {
                    self.set_native_fullscreen(false, false);
                }
            }
            self.active_tab = Some(idx);
            self.tab_scroll_follow_active = true;
            for (i, t) in self.tabs.iter_mut().enumerate() {
                t.set_active(i == idx);
            }
            self.restore_from_tray();
            return;
        }
        self.select_tab(Some(idx));
        if !self.is_hub_or_child_foreground() {
            self.restore_from_tray();
        } else {
            self.request_deferred_focus();
            self.invalidate();
        }
    }

    fn bump_native_audio_scan(&mut self) {
        self.audio_scan_gen = self.audio_scan_gen.wrapping_add(1);
        let gen = self.audio_scan_gen;
        let worker = self
            .audio_worker
            .get_or_insert_with(|| PersistentAudioWorker::spawn(self.hwnd));
        worker.request_scan(gen);
    }

    /// Computes mute/audio isolation for `uses_shared_child_wv2` native tabs:
    /// - When >1 embedded shared-WV2 native tabs exist, returns `(true, [])` so one tab never cross-mutes
    ///   or steals speaker attribution from its sibling on the shared Chromium Audio Service.
    /// - When ==1 exists, returns `(false, live_shared_wv2_pids)` so audio & mute keep working even if the
    ///   original spawner tab already closed.
    fn shared_child_wv2_mute_context(&self) -> (bool, Vec<u32>) {
        let shared_roots: Vec<u32> = self
            .tabs
            .iter()
            .filter(|t| {
                !t.is_web()
                    && t.uses_shared_child_wv2
                    && t.state == TabState::Embedded
                    && t.child_pid != 0
            })
            .map(|t| t.child_pid)
            .collect();
        if shared_roots.len() > 1 {
            return (true, Vec::new());
        }
        if shared_roots.len() == 1 {
            let pm = ProcessTreeMap::capture();
            let pids = crate::sys::collect_shared_child_wv2_pids_with_map(
                &pm,
                &shared_roots,
                self.web_engine.browser_pid(),
            );
            return (false, pids);
        }
        (false, Vec::new())
    }

    fn mute_other_audio_tabs(&mut self, winner: usize) {
        let (excl_wv2, sole_wv2_pids) = self.shared_child_wv2_mute_context();
        let mut muted_native = false;
        for (i, t) in self.tabs.iter_mut().enumerate() {
            if i != winner && t.has_active_audio && !t.is_audio_muted {
                if t.set_muted(true, excl_wv2, &sole_wv2_pids) && !t.is_web() {
                    muted_native = true;
                }
            }
        }
        if muted_native {
            self.bump_native_audio_scan();
        }
    }

    fn active_web_url(&self) -> String {
        self.active_tab
            .and_then(|i| self.tabs.get(i))
            .filter(|t| t.is_web())
            .map(|t| t.live_web_url())
            .unwrap_or_default()
    }

    fn make_addr_font_for_dpi(scale: f32) -> HFONT {
        let face = to_wide("Segoe UI");
        let h = -((13.0 * scale).round() as i32).max(11);
        unsafe {
            CreateFontW(
                h,
                0,
                0,
                0,
                FW_NORMAL.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET.0 as u32,
                0,
                0,
                CLEARTYPE_QUALITY.0 as u32,
                (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
                PCWSTR(face.as_ptr()),
            )
        }
    }

    fn sync_dark_edit_color_cell(&self) {
        ADDR_EDIT_COLOR.with(|c| {
            c.set((
                self.addr_edit_hwnd.0 as isize,
                self.hist_edit_hwnd.0 as isize,
                self.addr_edit_bg_brush.0 as isize,
            ));
        });
    }

    fn set_edit_cue_banner(edit: HWND, cue: &str) {
        let w = to_wide(cue);
        unsafe {
            let _ = SendMessageW(edit, EM_SETCUEBANNER_MSG, WPARAM(1), LPARAM(w.as_ptr() as isize));
        }
    }

    fn ensure_addr_edit(&mut self) {
        if self.torn_down {
            return;
        }
        let scale = self.dpi_scale();
        unsafe {
            if self.addr_edit_bg_brush.0.is_null() {
                self.addr_edit_bg_brush = CreateSolidBrush(COLORREF(ADDR_EDIT_BG_BGR));
            }
            if !self.addr_edit_hwnd.0.is_null() && IsWindow(self.addr_edit_hwnd).as_bool() {
                if (self.addr_edit_font_dpi - scale).abs() > 0.01 {
                    self.refresh_addr_edit_font();
                }
                self.sync_dark_edit_color_cell();
                return;
            }
            let Ok(hinst) = GetModuleHandleW(PCWSTR::null()) else {
                return;
            };
            let cls = to_wide("EDIT");
            let empty = to_wide("");
            let style = windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(
                WS_CHILD.0 | WS_TABSTOP.0 | ES_AUTOHSCROLL as u32,
            );
            let Ok(edit) = CreateWindowExW(
                Default::default(),
                PCWSTR(cls.as_ptr()),
                PCWSTR(empty.as_ptr()),
                style,
                0,
                0,
                160,
                22,
                self.hwnd,
                HMENU(IDC_ADDR_EDIT as *mut _),
                hinst,
                None,
            ) else {
                return;
            };
            if self.addr_edit_font.0.is_null() {
                self.addr_edit_font = Self::make_addr_font_for_dpi(scale);
                self.addr_edit_font_dpi = scale;
            }
            if !self.addr_edit_font.0.is_null() {
                let _ = SendMessageW(
                    edit,
                    WM_SETFONT,
                    WPARAM(self.addr_edit_font.0 as usize),
                    LPARAM(0),
                );
            }
            Self::set_edit_cue_banner(edit, "Tìm kiếm với Google hoặc nhập địa chỉ web");
            let orig_proc = SetWindowLongPtrW(
                edit,
                GWLP_WNDPROC,
                addr_edit_subclass_proc as *const () as isize,
            );
            SetWindowLongPtrW(edit, GWLP_USERDATA, orig_proc);
            self.addr_edit_hwnd = edit;
            self.sync_dark_edit_color_cell();
        }
    }

    fn ensure_hist_edit(&mut self) {
        if self.torn_down {
            return;
        }
        let scale = self.dpi_scale();
        unsafe {
            if self.addr_edit_bg_brush.0.is_null() {
                self.addr_edit_bg_brush = CreateSolidBrush(COLORREF(ADDR_EDIT_BG_BGR));
            }
            if !self.hist_edit_hwnd.0.is_null() && IsWindow(self.hist_edit_hwnd).as_bool() {
                self.sync_dark_edit_color_cell();
                return;
            }
            let Ok(hinst) = GetModuleHandleW(PCWSTR::null()) else {
                return;
            };
            let cls = to_wide("EDIT");
            let empty = to_wide("");
            let style = windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(
                WS_CHILD.0 | WS_TABSTOP.0 | ES_AUTOHSCROLL as u32,
            );
            let Ok(edit) = CreateWindowExW(
                Default::default(),
                PCWSTR(cls.as_ptr()),
                PCWSTR(empty.as_ptr()),
                style,
                0,
                0,
                160,
                22,
                self.hwnd,
                HMENU(IDC_HIST_EDIT as *mut _),
                hinst,
                None,
            ) else {
                return;
            };
            if self.addr_edit_font.0.is_null() {
                self.addr_edit_font = Self::make_addr_font_for_dpi(scale);
                self.addr_edit_font_dpi = scale;
            }
            if !self.addr_edit_font.0.is_null() {
                let _ = SendMessageW(
                    edit,
                    WM_SETFONT,
                    WPARAM(self.addr_edit_font.0 as usize),
                    LPARAM(0),
                );
            }
            Self::set_edit_cue_banner(edit, "Tìm kiếm lịch sử duyệt web...");
            let orig_proc = SetWindowLongPtrW(
                edit,
                GWLP_WNDPROC,
                addr_edit_subclass_proc as *const () as isize,
            );
            SetWindowLongPtrW(edit, GWLP_USERDATA, orig_proc);
            self.hist_edit_hwnd = edit;
            self.sync_dark_edit_color_cell();
        }
        let q = self.hist_query.clone();
        self.set_hist_edit_text(&q);
    }

    fn refresh_addr_edit_font(&mut self) {
        let scale = self.dpi_scale();
        if self.addr_edit_hwnd.0.is_null() && self.hist_edit_hwnd.0.is_null() {
            return;
        }
        unsafe {
            let new_f = Self::make_addr_font_for_dpi(scale);
            if !new_f.0.is_null() {
                if !self.addr_edit_hwnd.0.is_null() {
                    let _ = SendMessageW(
                        self.addr_edit_hwnd,
                        WM_SETFONT,
                        WPARAM(new_f.0 as usize),
                        LPARAM(1),
                    );
                }
                if !self.hist_edit_hwnd.0.is_null() {
                    let _ = SendMessageW(
                        self.hist_edit_hwnd,
                        WM_SETFONT,
                        WPARAM(new_f.0 as usize),
                        LPARAM(1),
                    );
                }
                if !self.addr_edit_font.0.is_null() {
                    let _ = DeleteObject(self.addr_edit_font);
                }
                self.addr_edit_font = new_f;
                self.addr_edit_font_dpi = scale;
            }
        }
    }

    fn set_addr_edit_text(&mut self, text: &str) {
        if self.addr_edit_hwnd.0.is_null() {
            return;
        }
        self.addr_edit_syncing = true;
        let w = to_wide(text);
        unsafe {
            let _ = SetWindowTextW(self.addr_edit_hwnd, PCWSTR(w.as_ptr()));
        }
        self.addr_edit_syncing = false;
    }

    fn set_hist_edit_text(&mut self, text: &str) {
        if self.hist_edit_hwnd.0.is_null() {
            return;
        }
        self.hist_edit_syncing = true;
        let w = to_wide(text);
        unsafe {
            let _ = SetWindowTextW(self.hist_edit_hwnd, PCWSTR(w.as_ptr()));
        }
        self.hist_edit_syncing = false;
    }

    fn read_edit_text(edit: HWND) -> Option<String> {
        if edit.0.is_null() {
            return None;
        }
        unsafe {
            let len = GetWindowTextLengthW(edit);
            if len <= 0 {
                return Some(String::new());
            }
            let mut buf = vec![0u16; (len as usize) + 1];
            let got = GetWindowTextW(edit, &mut buf);
            Some(if got > 0 {
                String::from_utf16_lossy(&buf[..got as usize])
            } else {
                String::new()
            })
        }
    }

    fn read_addr_edit_text(&self) -> String {
        Self::read_edit_text(self.addr_edit_hwnd).unwrap_or_else(|| self.address_bar_text.clone())
    }

    fn read_hist_edit_text(&self) -> String {
        Self::read_edit_text(self.hist_edit_hwnd).unwrap_or_else(|| self.hist_query.clone())
    }

    fn sync_addr_edit_bounds(&mut self) {
        if self.addr_edit_hwnd.0.is_null() {
            return;
        }
        unsafe {
            if self.is_any_fullscreen() || !self.is_hub_visible_and_unminimized() {
                let _ = ShowWindow(self.addr_edit_hwnd, SW_HIDE);
                return;
            }
            let (w_dip, _) = self.client_size_dip();
            let has_active = self.active_tab.is_some();
            let active_is_web = self
                .active_tab
                .and_then(|i| self.tabs.get(i))
                .map(|t| t.is_web())
                .unwrap_or(false);
            let (_, _, _, er) = Renderer::compute_addr_bar_rects_ctx(w_dip, has_active, active_is_web);
            let s = self.dpi_scale();
            let pl = (er.left as f32 * s).round() as i32;
            let pt = (er.top as f32 * s).round() as i32;
            let pw = ((er.right - er.left) as f32 * s).round().max(16.0) as i32;
            let ph = ((er.bottom - er.top) as f32 * s).round().max(14.0) as i32;
            let _ = SetWindowPos(
                self.addr_edit_hwnd,
                HWND_TOP,
                pl,
                pt,
                pw,
                ph,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }

    fn sync_hist_edit_bounds(&mut self) {
        if self.hist_edit_hwnd.0.is_null() {
            return;
        }
        unsafe {
            if self.active_tab.is_some()
                || self.page_index != 2
                || self.is_any_fullscreen()
                || !self.is_hub_visible_and_unminimized()
                || self.modal_open
            {
                let _ = ShowWindow(self.hist_edit_hwnd, SW_HIDE);
                return;
            }
            let (w_dip, _) = self.client_size_dip();
            let w = w_dip.max(360);
            let pad_x = ((w - 1040) / 2).max(36);
            let content_w = (w - pad_x * 2).max(400);
            let mut y = D2dTheme::CHROME_H + 112 - self.scroll_y;
            if !self.banner_notice.is_empty() {
                y += 42;
            }
            if y < D2dTheme::CHROME_H {
                let _ = ShowWindow(self.hist_edit_hwnd, SW_HIDE);
                return;
            }
            let search_l = (pad_x + 294 + 16).min(pad_x + content_w - 180);
            let search_w = (pad_x + content_w - search_l).max(160);
            let er_left = search_l + 28;
            let er_right = (search_l + search_w - 12).max(er_left + 40);
            let er_top = y + 6;
            let er_bottom = y + 25;
            let s = self.dpi_scale();
            let pl = (er_left as f32 * s).round() as i32;
            let pt = (er_top as f32 * s).round() as i32;
            let pw = ((er_right - er_left) as f32 * s).round().max(16.0) as i32;
            let ph = ((er_bottom - er_top) as f32 * s).round().max(14.0) as i32;
            let _ = SetWindowPos(
                self.hist_edit_hwnd,
                HWND_TOP,
                pl,
                pt,
                pw,
                ph,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }

    fn open_address_bar(&mut self) {
        if self.torn_down || self.modal_open {
            return;
        }
        if self.is_web_fullscreen {
            self.set_web_fullscreen(None, false, true);
        }
        if self.is_native_fullscreen {
            self.set_native_fullscreen(false, false);
        }
        let was_focused = self.addr_focused;
        self.addr_focused = true;
        if !was_focused {
            self.address_bar_text = self.active_web_url();
            self.addr_user_filtered = false;
            self.addr_sugg_idx = None;
        }
        self.ensure_addr_edit();
        if !was_focused {
            let txt = self.address_bar_text.clone();
            self.set_addr_edit_text(&txt);
        }
        self.sync_addr_edit_bounds();
        if !self.addr_edit_hwnd.0.is_null() {
            unsafe {
                if GetForegroundWindow() != self.hwnd {
                    let _ = SetForegroundWindow(self.hwnd);
                }
                let _ = SetFocus(self.addr_edit_hwnd);
                let _ = SendMessageW(self.addr_edit_hwnd, EM_SETSEL_MSG, WPARAM(0), LPARAM(-1));
            }
        }
        self.refresh_addr_suggestions();
        self.invalidate();
    }

    fn open_history_page(&mut self) {
        self.unfocus_address_bar(false);
        self.page_index = 2;
        self.scroll_y = 0;
        self.ensure_hist_edit();
        if self.active_tab.is_some() {
            self.select_tab(None);
        } else {
            self.sync_hist_edit_bounds();
            self.invalidate();
        }
        if !self.hist_edit_hwnd.0.is_null() && !self.is_any_fullscreen() {
            unsafe {
                if GetForegroundWindow() != self.hwnd {
                    let _ = SetForegroundWindow(self.hwnd);
                }
                let _ = SetFocus(self.hist_edit_hwnd);
            }
        }
    }

    fn cached_hist_rows(&mut self) -> &[HistoryEntry] {
        let rev = self.history.revision();
        if self.hist_page_cache.0 != rev
            || self.hist_page_cache.1 != self.hist_query
            || self.hist_page_cache.2 != self.hist_sort_freq
        {
            self.hist_page_cache.0 = rev;
            self.hist_page_cache.1 = self.hist_query.clone();
            self.hist_page_cache.2 = self.hist_sort_freq;
            self.hist_page_cache.3 =
                self.history
                    .list_for_page(&self.hist_query, self.hist_sort_freq, 200);
        }
        &self.hist_page_cache.3
    }

    fn refresh_addr_suggestions(&mut self) {
        if !self.addr_focused
            || self.modal_open
            || self.is_any_fullscreen()
            || !self.is_hub_visible_and_unminimized()
        {
            self.hide_addr_suggestions();
            return;
        }
        let query = if self.addr_user_filtered {
            self.address_bar_text.as_str()
        } else {
            ""
        };
        self.addr_suggestions = self.history.suggest(query, 8);
        if self.addr_sugg_idx.is_some_and(|i| i >= self.addr_suggestions.len()) {
            self.addr_sugg_idx = None;
        }
        if self.addr_suggestions.is_empty() {
            self.history_popup.hide();
            return;
        }
        let (w_dip, _) = self.client_size_dip();
        let has_active = self.active_tab.is_some();
        let active_is_web = self
            .active_tab
            .and_then(|i| self.tabs.get(i))
            .map(|t| t.is_web())
            .unwrap_or(false);
        let (bar_r, _, _, _) = Renderer::compute_addr_bar_rects_ctx(w_dip, has_active, active_is_web);
        let dpi = window_dpi_scale(self.hwnd) * 96.0;
        self.history_popup.update_and_show(
            self.hwnd,
            bar_r,
            dpi,
            &self.addr_suggestions,
            self.addr_sugg_idx,
        );
    }

    fn reposition_addr_suggestions(&self) {
        if !self.addr_focused || !self.history_popup.is_visible() {
            return;
        }
        let (w_dip, _) = self.client_size_dip();
        let has_active = self.active_tab.is_some();
        let active_is_web = self
            .active_tab
            .and_then(|i| self.tabs.get(i))
            .map(|t| t.is_web())
            .unwrap_or(false);
        let (bar_r, _, _, _) = Renderer::compute_addr_bar_rects_ctx(w_dip, has_active, active_is_web);
        let dpi = window_dpi_scale(self.hwnd) * 96.0;
        self.history_popup.reposition(self.hwnd, bar_r, dpi);
    }

    fn hide_addr_suggestions(&mut self) {
        self.addr_sugg_idx = None;
        self.history_popup.hide();
    }

    fn move_addr_suggestion_selection(&mut self, delta: isize) {
        let len = self.addr_suggestions.len();
        if len == 0 || !self.addr_focused {
            return;
        }
        let next = match self.addr_sugg_idx {
            None => {
                if delta > 0 {
                    Some(0)
                } else {
                    Some(len - 1)
                }
            }
            Some(cur) => {
                let raw = (cur as isize) + delta;
                if raw < 0 || raw >= (len as isize) {
                    None
                } else {
                    Some(raw as usize)
                }
            }
        };
        self.addr_sugg_idx = next;
        self.history_popup.set_selected(next);
    }

    fn unfocus_address_bar(&mut self, restore_focus: bool) {
        self.addr_user_filtered = false;
        self.addr_suggestions.clear();
        self.hide_addr_suggestions();
        let was_focused = self.addr_focused;
        self.addr_focused = false;
        let live = self.active_web_url();
        self.address_bar_text = live.clone();
        self.set_addr_edit_text(&live);
        if was_focused {
            self.invalidate();
        }
        if restore_focus && !self.modal_open {
            if self.active_tab.is_some() {
                self.request_deferred_focus();
            } else {
                unsafe {
                    if GetForegroundWindow() == self.hwnd {
                        let _ = SetFocus(self.hwnd);
                    }
                }
            }
        }
    }

    fn submit_address_bar(&mut self, force_new_tab: bool) {
        let chosen_url = self
            .addr_sugg_idx
            .and_then(|i| self.addr_suggestions.get(i))
            .map(|e| e.url.clone())
            .or_else(|| {
                let raw = self.read_addr_edit_text();
                resolve_omnibox_input(&raw)
            });
        let Some(target_url) = chosen_url else {
            self.unfocus_address_bar(true);
            return;
        };
        self.navigate_to_resolved_url(target_url, force_new_tab);
    }

    fn navigate_to_resolved_url(&mut self, target_url: String, force_new_tab: bool) {
        self.history.record_visit(&target_url, "", true);
        self.address_bar_text = target_url.clone();
        self.addr_focused = false;
        self.addr_user_filtered = false;
        self.addr_suggestions.clear();
        self.hide_addr_suggestions();
        self.set_addr_edit_text(&target_url);

        if !force_new_tab {
            if let Some(ti) = self.active_tab {
                if ti < self.tabs.len() && self.tabs[ti].is_web() {
                    let needs_recreate = matches!(self.tabs[ti].state, TabState::Error | TabState::Idle)
                        || self.tabs[ti]
                            .web_slot
                            .as_ref()
                            .map(|s| s.borrow().error.is_some() || s.borrow().closed)
                            .unwrap_or(true);
                    if needs_recreate {
                        self.tabs[ti].app.web_url = target_url.clone();
                        let cc = self.content_client_rect();
                        let cs = self.content_screen_rect();
                        let vis = self.is_hub_visible_and_unminimized();
                        let share = self.config.share_child_webview2_data;
                        self.tabs[ti].launch_or_attach(
                            self.hwnd,
                            cc,
                            cs,
                            vis,
                            share,
                            &self.web_engine,
                        );
                    } else {
                        let web_opt = self.web_engine.current_options();
                        self.tabs[ti].navigate_web_url(&target_url, &web_opt);
                    }
                    self.request_deferred_focus();
                    self.invalidate();
                    return;
                }
            }
        }
        let source_sid = self
            .active_tab
            .and_then(|i| self.tabs.get(i))
            .and_then(|t| t.web_slot_id())
            .unwrap_or(0);
        self.open_web_tab_from_request(NewWebTabRequest {
            source_slot_id: source_sid,
            url: target_url,
            activate: true,
        });
    }

    fn on_web_tab_state_event(&mut self, slot_id: u32, kind: isize) {
        let Some(idx) = self.tabs.iter().position(|t| t.web_slot_id() == Some(slot_id)) else {
            return;
        };
        if kind == 4 {
            let live = self.tabs[idx].live_web_url();
            if !live.is_empty() && crate::history::is_recordable_url(&live) {
                let is_new_url = self.tabs[idx].last_history_url != live;
                let title = self.tabs[idx].live_web_title();
                if is_new_url {
                    self.tabs[idx].last_history_url = live.clone();
                    self.history.record_visit(&live, &title, true);
                } else {
                    self.history.record_visit(&live, &title, false);
                }
            }
            if self.active_tab == Some(idx) {
                if !live.is_empty() && live != self.address_bar_text {
                    let user_typing = self.addr_focused
                        || (!self.addr_edit_hwnd.0.is_null()
                            && unsafe { GetFocus() == self.addr_edit_hwnd });
                    if !user_typing {
                        self.address_bar_text = live.clone();
                        self.set_addr_edit_text(&live);
                    }
                    self.invalidate();
                }
            }
            return;
        }
        if kind == 0 {
            let live = self.tabs[idx].live_web_url();
            let title = self.tabs[idx].live_web_title();
            if !live.is_empty() && !title.is_empty() && crate::history::is_recordable_url(&live) {
                self.history.update_title(&live, &title);
            }
        }
        if kind == 3 {
            // AdBlock counter or site host changed -> repaint Shield badge immediately AND arm a short trailing-edge
            // repaint timer (280 ms) so burst ad blocks coalesced inside WebView2's 250 ms notify window always flush
            // the final exact count to the TabBar Shield pill without remaining stale!
            if self.active_tab == Some(idx) {
                self.invalidate();
                unsafe {
                    let _ = SetTimer(self.hwnd, TIMER_ADBLOCK_BADGE, 280, None);
                }
            }
            return;
        }
        let vis = self.is_hub_visible_and_unminimized();
        let shared_wv2_audio = self.shared_wv2_audio_active;
        let sleep_cfg = self.sleep_global_config();
        self.history.save_if_dirty_due();
        let (changed, started) = self.tabs[idx].update_audio_and_sleep(
            &self.cached_audio_snap,
            self.cached_proc_map.as_ref(),
            false,
            false,
            vis,
            &[],
            shared_wv2_audio,
            sleep_cfg,
        );
        if started && self.config.auto_mute_other_audio {
            self.mute_other_audio_tabs(idx);
        }
        if kind == 0 && changed {
            self.sync_unread_tray_and_flash(true);
        }
        if changed || started {
            if kind == 1 || started {
                self.schedule_web_and_child_efficiency();
            }
            self.invalidate();
        }
    }

    fn is_hub_or_child_foreground(&self) -> bool {
        let fg = unsafe { GetForegroundWindow() };
        if fg.0.is_null() {
            return false;
        }
        if is_window_owned_by_or_descendant_of(fg, self.hwnd) {
            return true;
        }
        for t in &self.tabs {
            if t.state == TabState::Detached {
                continue;
            }
            if !t.child_hwnd.0.is_null() && is_window_owned_by_or_descendant_of(fg, t.child_hwnd) {
                return true;
            }
        }
        false
    }

    fn sync_hotkeys_for_foreground(&mut self) {
        let want = self.is_hub_or_child_foreground();
        let want_web = want
            && self
                .active_tab
                .and_then(|i| self.tabs.get(i))
                .map(|t| t.is_web())
                .unwrap_or(false);

        if want != self.hotkeys_active {
            self.hotkeys_active = want;
            unsafe {
                if want {
                    let ctrl_nr = HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_NOREPEAT.0);
                    let ctrl_shift_nr =
                        HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_SHIFT.0 | MOD_NOREPEAT.0);
                    let _ = RegisterHotKey(self.hwnd, HK_NEW_TAB, ctrl_nr, 'T' as u32);
                    let _ = RegisterHotKey(self.hwnd, HK_CLOSE_TAB, ctrl_nr, 'W' as u32);
                    let _ = RegisterHotKey(self.hwnd, HK_ADDR_BAR, ctrl_nr, 'L' as u32);
                    let _ = RegisterHotKey(self.hwnd, HK_HISTORY, ctrl_nr, 'H' as u32);
                    let _ = RegisterHotKey(self.hwnd, HK_NEXT_TAB, MOD_CONTROL, 0x09); // VK_TAB
                    let _ = RegisterHotKey(
                        self.hwnd,
                        HK_PREV_TAB,
                        HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_SHIFT.0),
                        0x09,
                    );
                    let _ = RegisterHotKey(self.hwnd, HK_DETACH, ctrl_shift_nr, 'D' as u32);
                    let _ = RegisterHotKey(self.hwnd, HK_MONITOR, ctrl_shift_nr, 'M' as u32);
                    let _ = RegisterHotKey(
                        self.hwnd,
                        HK_FULLSCREEN,
                        HOT_KEY_MODIFIERS(MOD_NOREPEAT.0),
                        0x7A, // VK_F11
                    );
                    for n in 1..=9 {
                        let _ = RegisterHotKey(self.hwnd, HK_TAB_BASE + n, ctrl_nr, ('0' as u32) + (n as u32));
                    }
                } else {
                    for id in [
                        HK_NEW_TAB,
                        HK_CLOSE_TAB,
                        HK_ADDR_BAR,
                        HK_NEXT_TAB,
                        HK_PREV_TAB,
                        HK_DETACH,
                        HK_MONITOR,
                        HK_FULLSCREEN,
                        HK_HISTORY,
                    ] {
                        let _ = UnregisterHotKey(self.hwnd, id);
                    }
                    for n in 1..=9 {
                        let _ = UnregisterHotKey(self.hwnd, HK_TAB_BASE + n);
                    }
                }
            }
        }

        // Only bind Alt+Left / Alt+Right / Ctrl+R and OS mouse Raw Input when a WebView2 tab is active & foreground!
        if want_web != self.web_hotkeys_active {
            self.web_hotkeys_active = want_web;
            unsafe {
                if want_web {
                    let alt_nr = HOT_KEY_MODIFIERS(MOD_ALT.0 | MOD_NOREPEAT.0);
                    let ctrl_nr = HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_NOREPEAT.0);
                    let _ = RegisterHotKey(self.hwnd, HK_WEB_BACK, alt_nr, 0x25); // VK_LEFT
                    let _ = RegisterHotKey(self.hwnd, HK_WEB_FWD, alt_nr, 0x27); // VK_RIGHT
                    let _ = RegisterHotKey(self.hwnd, HK_WEB_RELOAD, ctrl_nr, 'R' as u32);
                    crate::webview::set_raw_mouse_tracking(self.hwnd, true);
                } else {
                    for id in [HK_WEB_BACK, HK_WEB_FWD, HK_WEB_RELOAD] {
                        let _ = UnregisterHotKey(self.hwnd, id);
                    }
                    crate::webview::set_raw_mouse_tracking(self.hwnd, false);
                }
            }
        }
    }

    fn handle_hotkey(&mut self, id: i32) {
        let target_idx = self.active_tab;
        match id {
            HK_NEW_TAB => self.select_tab(None),
            HK_CLOSE_TAB => {
                if let Some(i) = target_idx {
                    self.close_tab_at(i, false);
                }
            }
            HK_ADDR_BAR => {
                self.open_address_bar();
            }
            HK_NEXT_TAB => {
                if !self.tabs.is_empty() {
                    let next = match self.active_tab {
                        None => Some(0),
                        Some(i) if i + 1 < self.tabs.len() => Some(i + 1),
                        _ => None,
                    };
                    self.select_tab(next);
                }
            }
            HK_PREV_TAB => {
                if !self.tabs.is_empty() {
                    let prev = match self.active_tab {
                        None => Some(self.tabs.len() - 1),
                        Some(0) => None,
                        Some(i) => Some(i - 1),
                    };
                    self.select_tab(prev);
                }
            }
            HK_DETACH => {
                if let Some(i) = target_idx {
                    if i < self.tabs.len() && !self.tabs[i].is_web() {
                        if self.is_native_fullscreen {
                            self.set_native_fullscreen(false, false);
                        }
                        self.tabs[i].detach(true);
                        self.sync_unread_tray_and_flash(false);
                        self.invalidate();
                    }
                }
            }
            HK_WEB_BACK => {
                if let Some(i) = target_idx {
                    if let Some(ref s) = self.tabs[i].web_slot {
                        WebTabSlot::go_back_rc(s);
                    }
                }
            }
            HK_WEB_FWD => {
                if let Some(i) = target_idx {
                    if let Some(ref s) = self.tabs[i].web_slot {
                        WebTabSlot::go_forward_rc(s);
                    }
                }
            }
            HK_WEB_RELOAD => {
                if let Some(i) = target_idx {
                    self.reload_web_tab(i);
                }
            }
            HK_MONITOR => {
                self.toggle_resource_monitor();
            }
            HK_FULLSCREEN => {
                self.toggle_active_fullscreen();
            }
            HK_HISTORY => {
                self.open_history_page();
            }
            x if x >= HK_TAB_BASE + 1 && x <= HK_TAB_BASE + 9 => {
                let idx = (x - HK_TAB_BASE - 1) as usize;
                if idx < self.tabs.len() {
                    self.select_tab(Some(idx));
                }
            }
            _ => {}
        }
    }

    // --- System Tray ---

    fn restore_from_tray(&mut self) {
        unsafe {
            // Only invoke SW_RESTORE when minimized (IsIconic) so Windows Aero Snap (Win+Left/Right) is preserved!
            let show_cmd = if IsIconic(self.hwnd).as_bool() {
                SW_RESTORE
            } else if self.is_maximized() {
                SW_SHOWMAXIMIZED
            } else {
                SW_SHOW
            };
            let _ = ShowWindow(self.hwnd, show_cmd);
            // Synchronize was_minimized directly because ShowWindow(SW_RESTORE) fires WM_SIZE synchronously
            // while HubApp is mutably borrowed (leaving WM_SIZE's try_borrow_mut unable to clear was_minimized)!
            self.was_minimized = IsIconic(self.hwnd).as_bool();
            if self.modal_open {
                // Bring the active modal dialog to front without stealing its focus or re-arming global hotkeys!
                let popup = GetLastActivePopup(self.hwnd);
                let target = if !popup.0.is_null() && IsWindow(popup).as_bool() {
                    popup
                } else {
                    self.hwnd
                };
                let _ = SetForegroundWindow(target);
                return;
            }
            let _ = SetForegroundWindow(self.hwnd);
        }
        // Synchronously restore SharedWebView2 browser broker to NORMAL priority (< 0.05 ms) BEFORE
        // wake_now()/sync_all_tabs_visibility_and_bounds() sends COM Resume/SetBounds/SetIsVisible!
        if self
            .active_tab
            .and_then(|i| self.tabs.get(i))
            .map(|t| t.is_web())
            .unwrap_or(false)
        {
            restore_pid_normal_fast(self.web_engine.browser_pid());
        }
        if let Some(idx) = self.active_tab {
            if let Some(t) = self.tabs.get_mut(idx) {
                t.wake_now();
            }
        }
        self.sync_all_tabs_visibility_and_bounds();
        if self.active_tab.is_some() {
            self.request_deferred_focus();
        }
        self.sync_hotkeys_for_foreground();
        self.update_health_timer();
        self.schedule_web_and_child_efficiency();
        self.invalidate();
    }

    fn hide_to_tray(&mut self) {
        self.last_hide_or_switch = Some(Instant::now());
        // Exit fullscreen cleanly BEFORE hiding so Chromium's fullscreen exit callback never pops the window back!
        if self.is_web_fullscreen {
            self.set_web_fullscreen(None, false, true);
        }
        if self.is_native_fullscreen {
            self.set_native_fullscreen(false, false);
        }
        self.unfocus_address_bar(false);
        self.hide_tab_preview();
        self.tooltip.hide();
        self.hide_addr_suggestions();
        self.monitor.close_async();
        // Synchronously hide responsive docked native children BEFORE hiding Hub so Windows never momentarily
        // transfers foreground to an owned child (and native_hide_confirmed is immediately true for Toast wake!).
        for t in &mut self.tabs {
            if !t.is_web() {
                t.hide_native_before_tray();
            }
        }
        if let Some(ref mut r) = self.renderer {
            r.release_backbuffer();
        }
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        self.sync_all_tabs_visibility_and_bounds();
        self.sync_hotkeys_for_foreground();
        self.update_health_timer();
        self.schedule_trim();
        self.schedule_web_and_child_efficiency_now();
    }

    fn hide_tab_preview(&mut self) {
        self.preview_pending_tab = None;
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_PREVIEW);
        }
        self.preview.hide();
    }

    fn show_pending_tab_preview(&mut self) {
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_PREVIEW);
        }
        let Some(idx) = self.preview_pending_tab else {
            return;
        };
        if self.is_dragging_tab || self.hover_tab != Some(idx) || self.active_tab == Some(idx) {
            self.preview.hide();
            return;
        }
        let Some(tab) = self.tabs.get(idx) else {
            self.preview.hide();
            return;
        };
        let Some(&tr) = self.layout.tab_rects.get(idx) else {
            return;
        };
        let scale = self.dpi_scale();
        let mut pt = POINT {
            x: (tr.left as f32 * scale).round() as i32,
            y: ((D2dTheme::TAB_BAR_H + 4) as f32 * scale).round() as i32,
        };
        unsafe {
            let _ = ClientToScreen(self.hwnd, &mut pt);
        }
        let title = if tab.live_title.is_empty() {
            tab.app.name.clone()
        } else {
            tab.live_title.clone()
        };
        let mut sub = if tab.is_sleeping {
            "Đang ngủ đông · 0% CPU".to_string()
        } else if tab.is_web() && tab.state == TabState::Embedded {
            let (ab_on, ab_cnt, _) = tab.web_adblock_badge(&self.config);
            let mut s = if tab.has_active_audio {
                "WebView2 gộp · Đang phát âm thanh".to_string()
            } else {
                "WebView2 gộp · Đang chạy nền".to_string()
            };
            if ab_on && ab_cnt > 0 {
                s.push_str(&format!(" · Chặn {ab_cnt} QC"));
            }
            s
        } else if tab.state == TabState::Embedded && tab.is_child_alive() {
            let ram = format_ram_mb(tab.working_set_bytes());
            format!("Đang chạy · {ram}")
        } else {
            tab.status_message.clone()
        };
        if tab.unread_count > 0 {
            sub.push_str(&format!(" · {} tin mới", tab.unread_count));
        } else if tab.has_unread_dot {
            sub.push_str(" · Có thông báo mới");
        }
        self.preview.show_for_tab(idx, pt.x, pt.y, &title, &sub);
    }

    fn save_window_placement(&mut self) {
        if self.is_any_fullscreen() {
            let r = self.pre_fs_wp.rcNormalPosition;
            if (r.right - r.left) >= MIN_WIN_W && (r.bottom - r.top) >= MIN_WIN_H {
                let mon = unsafe { MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST) };
                let mut mi = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                let (ox, oy) = if unsafe { GetMonitorInfoW(mon, &mut mi).as_bool() } {
                    (mi.rcWork.left - mi.rcMonitor.left, mi.rcWork.top - mi.rcMonitor.top)
                } else {
                    (0, 0)
                };
                self.config.window_maximized = self.pre_fs_wp.showCmd == SW_SHOWMAXIMIZED.0 as u32;
                self.config.window_x = r.left + ox;
                self.config.window_y = r.top + oy;
                self.config.window_width = r.right - r.left;
                self.config.window_height = r.bottom - r.top;
                self.config.save_passive();
            }
            return;
        }
        unsafe {
            let is_max = self.is_maximized();
            let is_min = IsIconic(self.hwnd).as_bool();
            let mut wp = WINDOWPLACEMENT {
                length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            if GetWindowPlacement(self.hwnd, &mut wp).is_ok() {
                // Preserve prior maximized state when exiting while minimized (Win32 clears WS_MAXIMIZE & sets WPF_RESTORETOMAXIMIZED!)
                self.config.window_maximized =
                    is_max || (is_min && (wp.flags.0 & WPF_RESTORETOMAXIMIZED.0) != 0);
                // Use real screen coords (`GetWindowRect`) when normal to avoid top/left taskbar workspace-coord drift!
                let mut r = RECT::default();
                let have_rect = if !is_max && !is_min && GetWindowRect(self.hwnd, &mut r).is_ok() {
                    true
                } else {
                    let nr = wp.rcNormalPosition;
                    let mon = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
                    let mut mi = MONITORINFO {
                        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                        ..Default::default()
                    };
                    let (ox, oy) = if GetMonitorInfoW(mon, &mut mi).as_bool() {
                        (mi.rcWork.left - mi.rcMonitor.left, mi.rcWork.top - mi.rcMonitor.top)
                    } else {
                        (0, 0)
                    };
                    r = RECT {
                        left: nr.left + ox,
                        top: nr.top + oy,
                        right: nr.right + ox,
                        bottom: nr.bottom + oy,
                    };
                    true
                };
                if have_rect && (r.right - r.left) >= MIN_WIN_W && (r.bottom - r.top) >= MIN_WIN_H {
                    self.config.window_x = r.left;
                    self.config.window_y = r.top;
                    self.config.window_width = r.right - r.left;
                    self.config.window_height = r.bottom - r.top;
                }
                self.config.save_passive();
            }
        }
    }

    fn teardown(&mut self) {
        if self.torn_down {
            return;
        }
        self.torn_down = true;
        unsafe {
            if !self.fg_hook.0.is_null() {
                let _ = UnhookWinEvent(self.fg_hook);
                self.fg_hook = HWINEVENTHOOK::default();
            }
            self.hide_tab_preview();
            self.monitor.close_and_join();
            let _ = KillTimer(self.hwnd, TIMER_HEALTH);
            let _ = KillTimer(self.hwnd, TIMER_TRIM);
            let _ = KillTimer(self.hwnd, TIMER_WEB_ENV_IDLE);
            let _ = KillTimer(self.hwnd, TIMER_ADBLOCK_BADGE);
            let _ = KillTimer(self.hwnd, TIMER_WEB_EFF);
            let _ = KillTimer(self.hwnd, TIMER_DEFERRED_DRAIN);
        }
        if self.hotkeys_active || self.web_hotkeys_active {
            let had_web = self.web_hotkeys_active;
            self.hotkeys_active = false;
            self.web_hotkeys_active = false;
            if had_web {
                crate::webview::set_raw_mouse_tracking(self.hwnd, false);
            }
            unsafe {
                for id in [
                    HK_NEW_TAB,
                    HK_CLOSE_TAB,
                    HK_ADDR_BAR,
                    HK_NEXT_TAB,
                    HK_PREV_TAB,
                    HK_DETACH,
                    HK_WEB_BACK,
                    HK_WEB_FWD,
                    HK_WEB_RELOAD,
                    HK_MONITOR,
                ] {
                    let _ = UnregisterHotKey(self.hwnd, id);
                }
                for n in 1..=9 {
                    let _ = UnregisterHotKey(self.hwnd, HK_TAB_BASE + n);
                }
            }
        }
        self.hide_tab_preview();
        self.tooltip.hide();
        self.history_popup.destroy();
        self.history.save();
        unsafe {
            ADDR_EDIT_COLOR.with(|c| c.set((0, 0, 0)));
            if !self.addr_edit_hwnd.0.is_null() {
                let _ = DestroyWindow(self.addr_edit_hwnd);
                self.addr_edit_hwnd = HWND::default();
            }
            if !self.hist_edit_hwnd.0.is_null() {
                let _ = DestroyWindow(self.hist_edit_hwnd);
                self.hist_edit_hwnd = HWND::default();
            }
            if !self.addr_edit_font.0.is_null() {
                let _ = DeleteObject(self.addr_edit_font);
                self.addr_edit_font = HFONT::default();
            }
            if !self.addr_edit_bg_brush.0.is_null() {
                let _ = DeleteObject(self.addr_edit_bg_brush);
                self.addr_edit_bg_brush = HBRUSH::default();
            }
        }
        self.audio_worker = None;
        let web_bpid = self.web_engine.browser_pid();
        let close_kids = self.config.close_children_on_quit;
        let mut graceful_pids: Vec<(u32, bool)> = Vec::new();
        let mut had_closed_native = false;
        for t in &mut self.tabs {
            if !t.is_web() && t.state == TabState::Detached {
                // Never touch windows the user intentionally detached into standalone mode
                continue;
            }
            if t.is_web() {
                // WebView2 tabs always close gracefully (flushing cookies/storage)
                t.close_child(true);
            } else if close_kids {
                had_closed_native = true;
                // Send WM_CLOSE first so docked native apps flush settings/auth/databases before exit
                if let Some(pair) = t.begin_graceful_shutdown() {
                    graceful_pids.push(pair);
                }
            } else {
                t.detach(true);
            }
        }
        self.tabs.clear();
        // Release ICoreWebView2Environment & disarm KILL_ON_JOB_CLOSE on clean exit so msedgewebview2.exe
        // and gracefully closing native apps can flush SQLite/Preferences cleanly instead of being killed mid-commit!
        self.web_engine.shutdown_release_env();
        ensure_hub_job_object(false);
        let shutdown_start = Instant::now();
        if !graceful_pids.is_empty() {
            let deadline = shutdown_start + Duration::from_millis(900);
            while !graceful_pids.is_empty() && Instant::now() < deadline {
                graceful_pids.retain(|&(pid, _)| !wait_pid_exit(pid, 40));
            }
            for (pid, exclude_wv2) in graceful_pids {
                kill_process_tree_filtered(pid, exclude_wv2);
            }
        }
        if had_closed_native {
            refresh_notification_area();
        }
        if web_bpid != 0 {
            let rem = 1200u32.saturating_sub(shutdown_start.elapsed().as_millis() as u32);
            if rem > 0 {
                let _ = wait_pid_exit(web_bpid, rem);
            }
        }
        self.tray = None;
    }

    // --- Mouse Input & Hit Testing ---

    fn on_mouse_move(&mut self, x: i32, y: i32, lbutton_down: bool) {
        if !self.tracking_mouse {
            self.tracking_mouse = true;
            unsafe {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: self.hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut tme);
            }
        }

        // Tab drag-to-reorder (bounds-checked & self-healing if tab closed mid-drag or LBUTTON released!)
        if let Some(drag_i) = self.drag_tab_idx {
            if !lbutton_down || drag_i >= self.tabs.len() {
                self.drag_tab_idx = None;
                self.is_dragging_tab = false;
                unsafe {
                    let _ = ReleaseCapture();
                }
            } else {
                if !self.is_dragging_tab && (x - self.drag_start_x).abs() > 8 {
                    self.is_dragging_tab = true;
                }
                if self.is_dragging_tab {
                    let limit = self.layout.tab_rects.len().min(self.tabs.len());
                    for i in 0..limit {
                        let r = self.layout.tab_rects[i];
                        if i != drag_i && x >= r.left && x < r.right {
                            let tab = self.tabs.remove(drag_i);
                            self.tabs.insert(i, tab);
                            if self.active_tab == Some(drag_i) {
                                self.active_tab = Some(i);
                            } else if let Some(cur) = self.active_tab {
                                if drag_i < cur && i >= cur {
                                    self.active_tab = Some(cur - 1);
                                } else if drag_i > cur && i <= cur {
                                    self.active_tab = Some(cur + 1);
                                }
                            }
                            self.drag_tab_idx = Some(i);
                            self.drag_start_x = x;
                            self.invalidate();
                            break;
                        }
                    }
                    return;
                }
            }
        }

        let lo = self.layout.clone();
        #[derive(PartialEq)]
        struct HoverSnap {
            home: bool,
            toolbar_home: bool,
            nav_back: bool,
            nav_reload: bool,
            addr_fwd: bool,
            addr_clear: bool,
            addr_go: bool,
            new_tab: bool,
            tab: Option<usize>,
            tab_close: Option<usize>,
            tab_audio: Option<usize>,
            right_btn: Option<usize>,
            adblock_btn: bool,
            ext_puzzle: bool,
            monitor_btn: bool,
            history_btn: bool,
            seg: Option<usize>,
            hist_filter: Option<usize>,
            hist_clear: bool,
            hist_row: Option<usize>,
            hist_del: Option<usize>,
            top_btn: Option<usize>,
            filter: Option<usize>,
            card: Option<usize>,
            more: Option<usize>,
            card_update: Option<usize>,
            add_card: bool,
            cat_btn: Option<usize>,
            retry: bool,
        }
        let snap = |s: &Self| HoverSnap {
            home: s.hover_home,
            toolbar_home: s.hover_toolbar_home,
            nav_back: s.hover_nav_back,
            nav_reload: s.hover_nav_reload,
            addr_fwd: s.hover_addr_fwd,
            addr_clear: s.hover_addr_clear,
            addr_go: s.hover_addr_go,
            new_tab: s.hover_new_tab,
            tab: s.hover_tab,
            tab_close: s.hover_tab_close,
            tab_audio: s.hover_tab_audio,
            right_btn: s.hover_right_btn,
            adblock_btn: s.hover_adblock_btn,
            ext_puzzle: s.hover_ext_puzzle,
            monitor_btn: s.hover_monitor_btn,
            history_btn: s.hover_history_btn,
            seg: s.hover_seg,
            hist_filter: s.hover_hist_filter,
            hist_clear: s.hover_hist_clear,
            hist_row: s.hover_hist_row,
            hist_del: s.hover_hist_del,
            top_btn: s.hover_top_btn,
            filter: s.hover_filter,
            card: s.hover_card,
            more: s.hover_more,
            card_update: s.hover_card_update,
            add_card: s.hover_add_card,
            cat_btn: s.hover_cat_btn,
            retry: s.hover_retry,
        };
        let prev = snap(self);

        let active_is_web = self
            .active_tab
            .and_then(|i| self.tabs.get(i))
            .map(|t| t.is_web())
            .unwrap_or(false);
        self.hover_home = pt_in_rect(lo.home_rect, x, y);
        self.hover_toolbar_home = pt_in_rect(lo.toolbar_home_rect, x, y);
        self.hover_nav_back = active_is_web && pt_in_rect(lo.nav_back_rect, x, y);
        self.hover_nav_reload = active_is_web && pt_in_rect(lo.nav_reload_rect, x, y);
        self.hover_addr_fwd = active_is_web && pt_in_rect(lo.addr_fwd_rect, x, y);
        self.hover_addr_clear = !self.address_bar_text.trim().is_empty() && pt_in_rect(lo.addr_clear_rect, x, y);
        self.hover_addr_go = pt_in_rect(lo.addr_go_rect, x, y);
        self.hover_new_tab = pt_in_rect(lo.new_tab_rect, x, y);
        self.hover_tab = None;
        self.hover_tab_close = None;
        self.hover_tab_audio = None;
        self.hover_right_btn = None;
        self.hover_adblock_btn = false;
        self.hover_ext_puzzle = false;
        self.hover_monitor_btn = false;
        self.hover_history_btn = false;
        self.hover_seg = None;
        self.hover_hist_filter = None;
        self.hover_hist_clear = false;
        self.hover_hist_row = None;
        self.hover_hist_del = None;
        self.hover_top_btn = None;
        self.hover_filter = None;
        self.hover_card = None;
        self.hover_more = None;
        self.hover_card_update = None;
        self.hover_add_card = false;
        self.hover_cat_btn = None;
        self.hover_retry = false;

        let mut tip: Option<String> = None;

        if self.hover_home {
            // Refresh combined RAM once on hover-enter (never spam Toolhelp32 on every mouse pixel!)
            if !prev.home {
                self.refresh_ram_text();
            }
            tip = Some(self.build_home_tooltip());
        } else if self.hover_toolbar_home {
            tip = Some("Trang chủ RustHub (Ctrl+T)".into());
        } else if self.hover_addr_fwd {
            tip = Some("Tiến tới (Alt+→)".into());
        } else if self.hover_addr_clear {
            tip = Some("Xóa nội dung ô nhập".into());
        } else if self.hover_addr_go {
            tip = Some("Tìm kiếm Google hoặc truy cập URL (Enter)".into());
        } else if self.hover_new_tab {
            tip = Some("Mở trang chủ (Chuột phải để thêm nhanh)".into());
        }

        for i in 0..lo.tab_rects.len() {
            if pt_in_rect(lo.tab_close_rects[i], x, y) {
                self.hover_tab = Some(i);
                self.hover_tab_close = Some(i);
                tip = Some("Đóng tab & tiến trình (Ctrl+W)".into());
                break;
            }
            if pt_in_rect(lo.tab_audio_rects[i], x, y) {
                self.hover_tab = Some(i);
                self.hover_tab_audio = Some(i);
                let muted = self.tabs.get(i).map(|t| t.is_audio_muted).unwrap_or(false);
                tip = Some(if muted { "Bật tiếng tab" } else { "Tắt tiếng tab" }.into());
                break;
            }
            if pt_in_rect(lo.tab_rects[i], x, y) {
                self.hover_tab = Some(i);
                break;
            }
        }

        let has_active_tab = self.active_tab.is_some();
        if self.hover_nav_back {
            tip = Some("Quay lại trang trước (Alt+←)".into());
        } else if self.hover_nav_reload {
            tip = Some("Tải lại trang (Ctrl+R)".into());
        }
        if pt_in_rect(lo.adblock_btn_rect, x, y) {
            self.hover_adblock_btn = true;
            if active_is_web {
                if let Some(ti) = self.active_tab {
                    if let Some(t) = self.tabs.get(ti) {
                        let (ab_on, cnt, host) = t.web_adblock_badge(&self.config);
                        let h = if host.is_empty() { "trang này" } else { host.as_str() };
                        tip = Some(if ab_on {
                            format!("Tiện ích AdBlock · Đã chặn {cnt} quảng cáo trên {h}")
                        } else {
                            format!("Tiện ích AdBlock · Đang tạm tắt trên {h}")
                        });
                    }
                }
            } else {
                tip = Some(if self.config.web_adblock_enabled {
                    "Tiện ích AdBlock · Đang bật bảo vệ toàn trình duyệt".into()
                } else {
                    "Tiện ích AdBlock · Đang tắt (Bấm để bật hoặc cấu hình)".into()
                });
            }
        }
        if pt_in_rect(lo.ext_puzzle_rect, x, y) {
            self.hover_ext_puzzle = true;
            tip = Some("Tiện ích mở rộng & Bộ lọc tùy chỉnh (AdBlock Filters)".into());
        }
        if pt_in_rect(lo.history_btn_rect, x, y) {
            self.hover_history_btn = true;
            tip = Some("Lịch sử duyệt web (Ctrl+H)".into());
        }
        if pt_in_rect(lo.monitor_btn_rect, x, y) {
            self.hover_monitor_btn = true;
            tip = Some("Theo dõi Tài nguyên thực tế · RAM, CPU, GPU (Ctrl+Shift+M)".into());
        }
        for i in 0..6 {
            if pt_in_rect(lo.right_btn_rects[i], x, y) {
                self.hover_right_btn = Some(i);
                tip = match i {
                    0 if has_active_tab && !active_is_web => {
                        Some("Tách thành cửa sổ riêng (Ctrl+Shift+D)".into())
                    }
                    1 if has_active_tab && !active_is_web => Some("Gắn lại cửa sổ".into()),
                    2 => Some("Cài đặt và thêm nữa (Alt+F)".into()),
                    _ => None,
                };
                break;
            }
        }

        if self.active_tab.is_none() && y >= self.chrome_top_dip() {
            if pt_in_rect(lo.seg_my_apps, x, y) {
                self.hover_seg = Some(0);
            } else if pt_in_rect(lo.seg_discover, x, y) {
                self.hover_seg = Some(1);
            } else if pt_in_rect(lo.seg_history, x, y) {
                self.hover_seg = Some(2);
            }
            if self.page_index == 2 {
                if pt_in_rect(lo.hist_clear_all_rect, x, y) {
                    self.hover_hist_clear = true;
                } else if pt_in_rect(lo.hist_filter_all_rect, x, y) {
                    self.hover_hist_filter = Some(0);
                } else if pt_in_rect(lo.hist_filter_top_rect, x, y) {
                    self.hover_hist_filter = Some(1);
                }
                for i in 0..lo.hist_row_rects.len() {
                    if i < lo.hist_del_rects.len() && pt_in_rect(lo.hist_del_rects[i], x, y) {
                        self.hover_hist_row = Some(i);
                        self.hover_hist_del = Some(i);
                        tip = Some("Xóa trang này khỏi lịch sử".into());
                        break;
                    }
                    if pt_in_rect(lo.hist_row_rects[i], x, y) {
                        self.hover_hist_row = Some(i);
                        break;
                    }
                }
            } else {
                if pt_in_rect(lo.btn_action_1, x, y) {
                    self.hover_top_btn = Some(0);
                } else if pt_in_rect(lo.btn_action_2, x, y) {
                    self.hover_top_btn = Some(1);
                } else if pt_in_rect(lo.btn_action_3, x, y) {
                    self.hover_top_btn = Some(2);
                } else if pt_in_rect(lo.btn_action_4, x, y) {
                    self.hover_top_btn = Some(3);
                }

                if self.page_index == 0 {
                    for i in 0..lo.app_card_rects.len() {
                        if pt_in_rect(lo.app_more_rects[i], x, y) {
                            self.hover_card = Some(i);
                            self.hover_more = Some(i);
                            break;
                        }
                        if pt_in_rect(lo.app_update_rects[i], x, y) {
                            self.hover_card = Some(i);
                            self.hover_card_update = Some(i);
                            break;
                        }
                        if pt_in_rect(lo.app_card_rects[i], x, y) {
                            self.hover_card = Some(i);
                            break;
                        }
                    }
                    self.hover_add_card = pt_in_rect(lo.add_card_rect, x, y);
                } else {
                    for (i, (_, fr)) in lo.filter_rects.iter().enumerate() {
                        if pt_in_rect(*fr, x, y) {
                            self.hover_filter = Some(i);
                            break;
                        }
                    }
                    for (i, &br) in lo.cat_btn_rects.iter().enumerate() {
                        if pt_in_rect(br, x, y) {
                            self.hover_cat_btn = Some(i);
                            break;
                        }
                    }
                }
            }
        } else if self.active_tab.is_some() && pt_in_rect(lo.retry_btn_rect, x, y) {
            self.hover_retry = true;
        }

        // Schedule or hide zero-copy DWM Live Tab Preview when hovering an inactive tab
        let want_preview_tab = if self.hover_tab_close.is_none()
            && self.hover_tab_audio.is_none()
            && self.hover_tab != self.active_tab
        {
            self.hover_tab
        } else {
            None
        };
        if want_preview_tab != self.preview_pending_tab {
            self.preview_pending_tab = want_preview_tab;
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_PREVIEW);
            }
            if let Some(ti) = want_preview_tab {
                if self.preview.current_tab().is_some() {
                    // Already showing a preview -> switch immediately without delay
                    self.show_pending_tab_preview();
                } else {
                    unsafe {
                        let _ = SetTimer(self.hwnd, TIMER_PREVIEW, 360, None);
                    }
                }
                let _ = ti;
            } else {
                self.preview.hide();
            }
        }

        let cur = snap(self);
        let tip_changed = self.tooltip_text != tip;
        self.tooltip_text = tip.clone();
        self.tooltip_pos = (x, y);
        // Show floating TopMost tooltip (visible above both Home AND docked native/WebView2 tabs!)
        if let Some(ref tstr) = tip {
            let s = self.dpi_scale();
            let mut pt = POINT {
                x: (x as f32 * s).round() as i32,
                y: self.chrome_top_phys_h() + 4,
            };
            unsafe {
                let _ = ClientToScreen(self.hwnd, &mut pt);
            }
            self.tooltip.show(tstr, pt.x, pt.y);
        } else {
            self.tooltip.hide();
        }
        if prev != cur || tip_changed {
            self.invalidate();
        }
    }

    fn on_left_down(&mut self, x: i32, y: i32) {
        self.hide_tab_preview();
        let lo = self.layout.clone();

        if !pt_in_rect(lo.addr_bar_rect, x, y) {
            let was_addr_focused = self.addr_focused
                || (!self.addr_edit_hwnd.0.is_null()
                    && unsafe { GetFocus() == self.addr_edit_hwnd });
            if was_addr_focused {
                self.unfocus_address_bar(self.active_tab.is_some());
            }
            let click_hist_edit = self.active_tab.is_none()
                && self.page_index == 2
                && pt_in_rect(lo.hist_search_rect, x, y);
            if self.active_tab.is_none() && !click_hist_edit && !self.modal_open {
                unsafe {
                    if GetFocus() != self.hwnd {
                        let _ = SetFocus(self.hwnd);
                    }
                }
            }
        }

        if pt_in_rect(lo.home_rect, x, y) || pt_in_rect(lo.toolbar_home_rect, x, y) {
            if self.page_index == 2 {
                self.page_index = 0;
                self.scroll_y = 0;
            }
            self.select_tab(None);
            return;
        }
        if pt_in_rect(lo.nav_back_rect, x, y) {
            if let Some(ti) = self.active_tab {
                if ti < self.tabs.len() && self.tabs[ti].is_web() {
                    if let Some(ref s) = self.tabs[ti].web_slot {
                        WebTabSlot::go_back_rc(s);
                    }
                    self.request_deferred_focus();
                }
            }
            return;
        }
        if pt_in_rect(lo.nav_reload_rect, x, y) {
            if let Some(ti) = self.active_tab {
                if ti < self.tabs.len() && self.tabs[ti].is_web() {
                    self.reload_web_tab(ti);
                    self.request_deferred_focus();
                }
            }
            return;
        }
        if pt_in_rect(lo.addr_fwd_rect, x, y) {
            if let Some(ti) = self.active_tab {
                if ti < self.tabs.len() && self.tabs[ti].is_web() {
                    if let Some(ref s) = self.tabs[ti].web_slot {
                        WebTabSlot::go_forward_rc(s);
                    }
                    self.request_deferred_focus();
                }
            }
            return;
        }
        if pt_in_rect(lo.addr_clear_rect, x, y) {
            self.address_bar_text.clear();
            self.addr_user_filtered = true;
            self.addr_sugg_idx = None;
            self.addr_focused = true;
            self.set_addr_edit_text("");
            if !self.addr_edit_hwnd.0.is_null() {
                unsafe {
                    let _ = SetFocus(self.addr_edit_hwnd);
                }
            }
            self.refresh_addr_suggestions();
            self.invalidate();
            return;
        }
        if pt_in_rect(lo.addr_go_rect, x, y) {
            self.submit_address_bar(false);
            return;
        }
        if pt_in_rect(lo.addr_bar_rect, x, y) {
            self.open_address_bar();
            return;
        }
        if pt_in_rect(lo.new_tab_rect, x, y) {
            if self.page_index == 2 {
                self.page_index = 0;
                self.scroll_y = 0;
            }
            self.select_tab(None);
            return;
        }
        if pt_in_rect(lo.adblock_btn_rect, x, y) {
            self.schedule_modal(PendingModal::ShowAdblockPanel);
            return;
        }
        if pt_in_rect(lo.ext_puzzle_rect, x, y) {
            let (tab_uid, host) = self
                .active_tab
                .and_then(|i| self.tabs.get(i))
                .filter(|t| t.is_web())
                .map(|t| {
                    let h = if !t.last_history_url.is_empty() {
                        adblock::extract_host(&t.last_history_url.to_ascii_lowercase()).to_string()
                    } else {
                        adblock::extract_host(&t.app.web_url.to_ascii_lowercase()).to_string()
                    };
                    (t.uid, h)
                })
                .unwrap_or((0, String::new()));
            self.schedule_modal(PendingModal::ShowCustomAdblockFilters(tab_uid, host, false));
            return;
        }

        if pt_in_rect(lo.history_btn_rect, x, y) {
            self.open_history_page();
            return;
        }
        if pt_in_rect(lo.monitor_btn_rect, x, y) {
            self.toggle_resource_monitor();
            return;
        }
        // Right utility & caption buttons (0=Detach native, 1=Reattach native, 2=Settings, 3=Min, 4=Max, 5=Close)
        for i in 0..6 {
            if pt_in_rect(lo.right_btn_rects[i], x, y) {
                match i {
                    0 => {
                        if let Some(ti) = self.active_tab {
                            if ti < self.tabs.len() && !self.tabs[ti].is_web() {
                                self.tabs[ti].detach(true);
                                self.sync_unread_tray_and_flash(false);
                                self.invalidate();
                            }
                        }
                    }
                    1 => {
                        if let Some(ti) = self.active_tab {
                            if ti < self.tabs.len() && !self.tabs[ti].is_web() {
                                let cc = self.content_client_rect();
                                let cs = self.content_screen_rect();
                                let vis = self.is_hub_visible_and_unminimized();
                                let share = self.config.share_child_webview2_data;
                                self.tabs[ti].launch_or_attach(self.hwnd, cc, cs, vis, share, &self.web_engine);
                                self.invalidate();
                            }
                        }
                    }
                    2 => self.schedule_modal(PendingModal::OpenSettings),
                    3 => unsafe {
                        // Post WM_SYSCOMMAND asynchronously so WM_LBUTTONDOWN drops its RefCell borrow before WM_SIZE/WM_ACTIVATE!
                        let _ = PostMessageW(
                            self.hwnd,
                            WM_SYSCOMMAND,
                            WPARAM(SC_MINIMIZE as usize),
                            LPARAM(0),
                        );
                    },
                    4 => unsafe {
                        let sc = if self.is_maximized() { SC_RESTORE } else { SC_MAXIMIZE };
                        let _ = PostMessageW(self.hwnd, WM_SYSCOMMAND, WPARAM(sc as usize), LPARAM(0));
                    },
                    5 => unsafe {
                        let _ = PostMessageW(self.hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                    },
                    _ => {}
                }
                return;
            }
        }

        // Tabs (bounds-clamped to self.tabs.len() so stale layout frames can NEVER panic!)
        let tab_limit = lo.tab_rects.len().min(self.tabs.len());
        for i in 0..tab_limit {
            if i < lo.tab_close_rects.len() && pt_in_rect(lo.tab_close_rects[i], x, y) {
                self.close_tab_at(i, false);
                return;
            }
            if i < lo.tab_audio_rects.len() && pt_in_rect(lo.tab_audio_rects[i], x, y) {
                let (excl_wv2, sole_wv2_pids) = if self.tabs.get(i).map(|t| t.uses_shared_child_wv2).unwrap_or(false) {
                    self.shared_child_wv2_mute_context()
                } else {
                    (false, Vec::new())
                };
                let mut toggled_native = false;
                if let Some(t) = self.tabs.get_mut(i) {
                    if t.toggle_mute(excl_wv2, &sole_wv2_pids) && !t.is_web() {
                        toggled_native = true;
                    }
                }
                if toggled_native {
                    self.bump_native_audio_scan();
                }
                self.invalidate();
                return;
            }
            if pt_in_rect(lo.tab_rects[i], x, y) {
                self.drag_start_x = x;
                self.is_dragging_tab = false;
                // Visually switch tab immediately WITHOUT stealing focus/capture during drag;
                // only enter SetCapture if the logical primary mouse button is STILL down (handles SM_SWAPBUTTON!).
                self.select_tab_internal(Some(i), false);
                if is_primary_mouse_button_down() {
                    self.drag_tab_idx = Some(i);
                    unsafe {
                        let _ = SetCapture(self.hwnd);
                    }
                } else {
                    self.drag_tab_idx = None;
                    self.request_deferred_focus();
                }
                return;
            }
        }

        // Empty top chrome space -> handled natively by WM_NCHITTEST HTCAPTION (zero RefCell lock during drag!)
        if y < self.chrome_top_dip() {
            return;
        }

        // Active tab overlay retry button
        if let Some(ti) = self.active_tab {
            if ti < self.tabs.len() && pt_in_rect(lo.retry_btn_rect, x, y) {
                let cc = self.content_client_rect();
                let cs = self.content_screen_rect();
                let vis = self.is_hub_visible_and_unminimized();
                let share = self.config.share_child_webview2_data;
                self.tabs[ti].launch_or_attach(self.hwnd, cc, cs, vis, share, &self.web_engine);
                self.invalidate();
            }
            return;
        }

        // Home / Discover / History Dashboard clicks
        if pt_in_rect(lo.seg_my_apps, x, y) {
            self.page_index = 0;
            self.scroll_y = 0;
            self.sync_hist_edit_bounds();
            self.invalidate();
            return;
        }
        if pt_in_rect(lo.seg_discover, x, y) {
            self.page_index = 1;
            self.scroll_y = 0;
            self.sync_hist_edit_bounds();
            self.invalidate();
            return;
        }
        if pt_in_rect(lo.seg_history, x, y) {
            self.open_history_page();
            return;
        }
        if self.page_index == 2 {
            if pt_in_rect(lo.hist_clear_all_rect, x, y) {
                self.history.clear();
                self.scroll_y = 0;
                self.invalidate();
                return;
            }
            if pt_in_rect(lo.hist_filter_all_rect, x, y) {
                self.hist_sort_freq = false;
                self.scroll_y = 0;
                self.invalidate();
                return;
            }
            if pt_in_rect(lo.hist_filter_top_rect, x, y) {
                self.hist_sort_freq = true;
                self.scroll_y = 0;
                self.invalidate();
                return;
            }
            if pt_in_rect(lo.hist_search_rect, x, y) {
                self.ensure_hist_edit();
                self.sync_hist_edit_bounds();
                if !self.hist_edit_hwnd.0.is_null() {
                    unsafe {
                        let _ = SetFocus(self.hist_edit_hwnd);
                    }
                }
                return;
            }
            let hist_rows = self.cached_hist_rows().to_vec();
            for (i, entry) in hist_rows.iter().enumerate() {
                if i < lo.hist_del_rects.len() && pt_in_rect(lo.hist_del_rects[i], x, y) {
                    self.history.remove_url(&entry.url);
                    self.invalidate();
                    return;
                }
                if i < lo.hist_row_rects.len() && pt_in_rect(lo.hist_row_rects[i], x, y) {
                    let url = entry.url.clone();
                    self.navigate_to_resolved_url(url, true);
                    return;
                }
            }
            return;
        }
        if self.page_index == 0 {
            if pt_in_rect(lo.btn_action_1, x, y) || pt_in_rect(lo.add_card_rect, x, y) {
                self.schedule_modal(PendingModal::AddApp);
                return;
            }
            if pt_in_rect(lo.btn_action_2, x, y) {
                self.schedule_modal(PendingModal::AttachWindow);
                return;
            }
            if pt_in_rect(lo.btn_action_3, x, y) {
                self.run_manual_update_check();
                return;
            }
            if pt_in_rect(lo.btn_action_4, x, y) {
                let all = self.config.apps.clone();
                for a in &all {
                    if a.exists_or_web() {
                        self.open_or_focus_app(a);
                    }
                }
                return;
            }
            for i in 0..lo.app_card_rects.len() {
                let Some(app) = self.config.apps.get(i).cloned() else {
                    continue;
                };
                if pt_in_rect(lo.app_more_rects[i], x, y) {
                    self.schedule_modal(PendingModal::ShowAppCardMenu(app.id.clone()));
                    return;
                }
                if pt_in_rect(lo.app_update_rects[i], x, y) {
                    self.update_single_app(&app.id);
                    return;
                }
                if pt_in_rect(lo.app_card_rects[i], x, y) {
                    self.open_or_focus_app(&app);
                    return;
                }
            }
        } else {
            if pt_in_rect(lo.btn_action_1, x, y) {
                self.schedule_modal(PendingModal::InstallGitHub);
                return;
            }
            if pt_in_rect(lo.btn_action_2, x, y) {
                self.run_manual_update_check();
                return;
            }
            for (key, fr) in &lo.filter_rects {
                if pt_in_rect(*fr, x, y) {
                    self.discover_filter = key.clone();
                    self.scroll_y = 0;
                    self.invalidate();
                    return;
                }
            }
            let filtered = self.filtered_catalog();
            for (i, &br) in lo.cat_btn_rects.iter().enumerate() {
                if pt_in_rect(br, x, y) {
                    if let Some(cat) = filtered.get(i) {
                        self.handle_catalog_action(cat.item.clone());
                    }
                    return;
                }
            }
        }
    }

    fn on_right_up(&mut self, x: i32, y: i32) {
        let lo = self.layout.clone();
        if pt_in_rect(lo.new_tab_rect, x, y) {
            self.schedule_modal(PendingModal::ShowNewTabMenu);
            return;
        }

        for i in 0..lo.tab_rects.len() {
            if pt_in_rect(lo.tab_rects[i], x, y) {
                if let Some(tab) = self.tabs.get(i) {
                    self.schedule_modal(PendingModal::ShowTabMenu(tab.uid));
                }
                return;
            }
        }
    }
}

/// Runs ALL modal dialogs & popup menus with ZERO `RefCell<HubApp>` borrow held!
/// Guarantees:
/// - Zero 100% CPU `WM_PAINT` spin while dialogs/menus are open
/// - Async events (`WM_LAUNCH_RESULT`, `WM_WEBVIEW_*`, `WM_STORE_EVENT`, `WM_FAVICON_READY`) never dropped
/// - Global hotkeys cleanly suspended while modal is open (never hijacks other apps!)
/// - Owned native child windows temporarily disabled so they cannot bury the modal dialog
fn execute_modal_unborrowed(cell: &HubCell<'_>, action: PendingModal) {
    {
        let mut app = cell.borrow_mut();
        if app.modal_open || app.torn_down {
            return;
        }
        app.modal_open = true;
        app.hide_tab_preview();
        app.tooltip.hide();
        app.suspend_all_hotkeys();
    }

    // Collect owned native child windows to disable during full modal dialogs (not popup menus)
    let is_dialog = matches!(
        action,
        PendingModal::OpenSettings
            | PendingModal::ShowAdblockPanel
            | PendingModal::ShowCustomAdblockFilters(_, _, _)
            | PendingModal::AddApp
            | PendingModal::EditApp(_)
            | PendingModal::AttachWindow
            | PendingModal::InstallGitHub
    );
    let (hub_hwnd, child_hwnds): (HWND, Vec<HWND>) = {
        let mut app = cell.borrow_mut();
        app.dialog_open = is_dialog;
        let kids = if is_dialog {
            // CRITICAL: NEVER call synchronous EnableWindow() on kernel-suspended (sleeping) or hung windows!
            app.tabs
                .iter()
                .filter(|t| {
                    !t.is_web()
                        && !t.is_sleeping
                        && !t.child_hwnd.0.is_null()
                        && unsafe {
                            IsWindow(t.child_hwnd).as_bool()
                                && !IsHungAppWindow(t.child_hwnd).as_bool()
                        }
                })
                .map(|t| t.child_hwnd)
                .collect()
        } else {
            Vec::new()
        };
        (app.hwnd, kids)
    };
    if is_dialog {
        unsafe {
            for &ch in &child_hwnds {
                if IsWindow(ch).as_bool() && !IsHungAppWindow(ch).as_bool() {
                    let _ = EnableWindow(ch, false);
                }
            }
        }
    }

    match action {
        PendingModal::OpenSettings => {
            let mut cfg_copy = cell.borrow().config.clone();
            let res = dialogs::show_settings_dialog(hub_hwnd, &mut cfg_copy);
            let mut apply_web_slots: Option<(Vec<(Rc<RefCell<WebTabSlot>>, bool)>, crate::webview::WebOptConfig)> = None;
            if res.saved || res.filters_updated || res.open_custom_adblock_filters {
                let mut app = cell.borrow_mut();
                if app.torn_down {
                    return;
                }
                let mut need_web_push = res.filters_updated;
                if res.saved {
                    let cap_changed = app.config.cap_background_cpu != cfg_copy.cap_background_cpu;
                    let close_kids_changed =
                        app.config.close_children_on_quit != cfg_copy.close_children_on_quit;
                    let lang_changed = !app.config.app_language.eq_ignore_ascii_case(&cfg_copy.app_language);
                    let sleep_enabled_changed = app.config.sleep_enabled != cfg_copy.sleep_enabled;
                    let sleep_when_hidden_changed =
                        app.config.sleep_when_hub_hidden != cfg_copy.sleep_when_hub_hidden;
                    let sleep_media_changed =
                        app.config.sleep_never_with_media != cfg_copy.sleep_never_with_media;
                    let sleep_default_changed =
                        app.config.sleep_default_minutes != cfg_copy.sleep_default_minutes;
                    let global_sleep_tightened = (sleep_enabled_changed && cfg_copy.sleep_enabled)
                        || (sleep_when_hidden_changed && cfg_copy.sleep_when_hub_hidden)
                        || (sleep_media_changed && !cfg_copy.sleep_never_with_media)
                        || sleep_default_changed;
                    let web_changed = app.config.web_adblock_enabled != cfg_copy.web_adblock_enabled
                        || app.config.web_sponsorblock_enabled != cfg_copy.web_sponsorblock_enabled
                        || app.config.web_optimize_media != cfg_copy.web_optimize_media
                        || app.config.web_auto_hd_video != cfg_copy.web_auto_hd_video
                        || app.config.yt_codec_mode != cfg_copy.yt_codec_mode
                        || app.config.adblock_whitelisted_hosts != cfg_copy.adblock_whitelisted_hosts;
                    app.config.close_to_tray = cfg_copy.close_to_tray;
                    app.config.close_children_on_quit = cfg_copy.close_children_on_quit;
                    app.config.auto_mute_other_audio = cfg_copy.auto_mute_other_audio;
                    app.config.sleep_enabled = cfg_copy.sleep_enabled;
                    app.config.sleep_never_with_media = cfg_copy.sleep_never_with_media;
                    app.config.sleep_when_hub_hidden = cfg_copy.sleep_when_hub_hidden;
                    app.config.sleep_default_minutes = cfg_copy.sleep_default_minutes.clamp(1, 180);
                    app.config.cap_background_cpu = cfg_copy.cap_background_cpu;
                    app.config.share_child_webview2_data = cfg_copy.share_child_webview2_data;
                    app.config.web_adblock_enabled = cfg_copy.web_adblock_enabled;
                    app.config.web_sponsorblock_enabled = cfg_copy.web_sponsorblock_enabled;
                    app.config.web_optimize_media = cfg_copy.web_optimize_media;
                    app.config.web_auto_hd_video = cfg_copy.web_auto_hd_video;
                    app.config.adblock_whitelisted_hosts = cfg_copy.adblock_whitelisted_hosts;
                    app.config.yt_codec_mode = cfg_copy.yt_codec_mode;
                    app.config.app_language = cfg_copy.app_language;
                    for edited in &cfg_copy.apps {
                        if let Some(dst) = app.config.apps.iter_mut().find(|a| a.id == edited.id) {
                            dst.sleep_policy = edited.sleep_policy.clone();
                            dst.sleep_after_minutes = edited.sleep_after_minutes.clamp(0, 180);
                        }
                    }
                    app.config.save();
                    if web_changed || lang_changed {
                        app.web_engine.update_options(&app.config);
                        need_web_push = true;
                    }
                    if lang_changed {
                        let accept = HubConfig::webview_language_spec_for(&app.config.app_language)
                            .map(|s| s.2);
                        // If no web tabs are currently open, release idle SharedWebEngine immediately so the
                        // next opened tab boots straight into the newly selected language!
                        if !app.tabs.iter().any(|t| t.is_web()) {
                            app.cancel_web_env_idle_release();
                            app.web_engine.shutdown_release_env();
                        }
                        HubConfig::sync_webview_profile_language(
                            &HubConfig::shared_webview_data_dir(),
                            accept,
                            true,
                        );
                        HubConfig::sync_webview_profile_language(
                            &HubConfig::child_shared_webview_data_dir(),
                            accept,
                            true,
                        );
                    }
                    let cap = app.config.cap_background_cpu;
                    let close_kids = app.config.close_children_on_quit;
                    let global_sleep_on = app.config.sleep_enabled;
                    let mut eff_or_wake_dirty = cap_changed;
                    for t in &mut app.tabs {
                        if cap_changed {
                            t.set_cap_bg_cpu_enabled(cap);
                        }
                        if close_kids_changed {
                            t.set_close_children_on_quit(close_kids);
                        }
                        let mut pol_changed = false;
                        let mut min_changed = false;
                        if let Some(updated_app) = cfg_copy.apps.iter().find(|a| a.id == t.app.id) {
                            pol_changed =
                                !t.app.sleep_policy.eq_ignore_ascii_case(&updated_app.sleep_policy);
                            min_changed =
                                t.app.sleep_after_minutes != updated_app.sleep_after_minutes;
                            if pol_changed || min_changed {
                                t.app.sleep_policy = updated_app.sleep_policy.clone();
                                t.app.sleep_after_minutes = updated_app.sleep_after_minutes.clamp(0, 180);
                            }
                        }
                        if t.is_sleeping && (!global_sleep_on || t.app.is_sleep_exempt()) {
                            // Immediately wake tabs that are now exempted or when global Auto-Sleep is turned OFF!
                            t.wake_now();
                            eff_or_wake_dirty = true;
                        } else if !t.is_active
                            && !t.is_sleeping
                            && (global_sleep_tightened || pol_changed || min_changed)
                        {
                            // Reset stale idle timestamps so newly enabled/tightened Sleep rules count fresh from now!
                            t.defer_auto_sleep_for_pip();
                        }
                        if pol_changed && !t.is_web() {
                            t.apply_efficiency_for_state(!t.is_active);
                            eff_or_wake_dirty = true;
                        }
                    }
                    if eff_or_wake_dirty {
                        app.schedule_web_and_child_efficiency();
                    }
                }
                if need_web_push {
                    let web_opt = app.web_engine.current_options();
                    let slots: Vec<(Rc<RefCell<WebTabSlot>>, bool)> = app
                        .tabs
                        .iter()
                        .filter_map(|t| t.web_slot.clone().map(|s| (s, false)))
                        .collect();
                    apply_web_slots = Some((slots, web_opt));
                }
                if res.open_custom_adblock_filters {
                    app.schedule_modal(PendingModal::ShowCustomAdblockFilters(
                        0,
                        String::new(),
                        false,
                    ));
                }
                app.invalidate();
            }
            // Drop HubApp borrow BEFORE calling WebView2 COM methods!
            if let Some((slots, web_opt)) = apply_web_slots {
                for (slot, reload_after) in slots {
                    WebTabSlot::apply_live_options_rc_with_reload(&slot, &web_opt, reload_after);
                }
            }
        }
        PendingModal::ShowAdblockPanel => {
            let panel_ctx = {
                let app = cell.borrow();
                let eng = adblock::get_or_load_engine();
                if let Some(t) = app
                    .active_tab
                    .and_then(|i| app.tabs.get(i))
                    .filter(|t| t.is_web())
                {
                    let (host, tab_blocked, recent_blocked, filter_mode) =
                        if let Some(ref slot) = t.web_slot {
                            WebTabSlot::adblock_snapshot_rc(slot)
                        } else {
                            (
                                adblock::extract_host(&t.app.web_url.to_ascii_lowercase()).to_string(),
                                0,
                                Vec::new(),
                                "Đang tải",
                            )
                        };
                    let custom_rules_count = app.config.total_custom_adblock_count(&host);
                    let info = dialogs::AdblockPanelInfo {
                        host,
                        tab_blocked,
                        session_blocked: adblock::blocked_hit_count(),
                        total_rules: eng.network_rule_count + eng.cosmetic_rule_count,
                        filter_mode: filter_mode.to_string(),
                        recent_blocked,
                        custom_rules_count,
                    };
                    Some((t.uid, info, app.config.clone()))
                } else {
                    let info = dialogs::AdblockPanelInfo {
                        host: String::new(),
                        tab_blocked: 0,
                        session_blocked: adblock::blocked_hit_count(),
                        total_rules: eng.network_rule_count + eng.cosmetic_rule_count,
                        filter_mode: "Toàn cục".to_string(),
                        recent_blocked: Vec::new(),
                        custom_rules_count: app.config.total_custom_adblock_count(""),
                    };
                    Some((0, info, app.config.clone()))
                }
            };
            if let Some((tab_uid, info, mut cfg_copy)) = panel_ctx {
                let res = dialogs::show_adblock_panel(hub_hwnd, &info, &mut cfg_copy);
                let mut post_apply: Vec<(Rc<RefCell<WebTabSlot>>, bool)> = Vec::new();
                let mut post_opt: Option<crate::webview::WebOptConfig> = None;
                let mut picker_slot: Option<Rc<RefCell<WebTabSlot>>> = None;
                {
                    let mut app = cell.borrow_mut();
                    if app.torn_down {
                        return;
                    }
                    let reload_now = res.reload_tab && !res.open_custom_filters;
                    let defer_reload = res.reload_tab && res.open_custom_filters;
                    if res.changed {
                        app.config.web_adblock_enabled = cfg_copy.web_adblock_enabled;
                        app.config.web_sponsorblock_enabled = cfg_copy.web_sponsorblock_enabled;
                        app.config.adblock_whitelisted_hosts = cfg_copy.adblock_whitelisted_hosts;
                        app.config.adblock_custom_cosmetic = cfg_copy.adblock_custom_cosmetic;
                        app.config.save();
                        app.web_engine.update_options(&app.config);
                        let web_opt = app.web_engine.current_options();
                        let mut active_reloaded_via_script = false;
                        for t in &mut app.tabs {
                            if t.uid == tab_uid && reload_now {
                                let broken = t.state == TabState::Error
                                    || t.web_slot
                                        .as_ref()
                                        .map(|s| s.borrow().error.is_some() || s.borrow().closed)
                                        .unwrap_or(true);
                                if !broken {
                                    t.wake_now();
                                    if let Some(ref slot) = t.web_slot {
                                        post_apply.push((slot.clone(), true));
                                        active_reloaded_via_script = true;
                                    }
                                }
                            } else if let Some(ref slot) = t.web_slot {
                                post_apply.push((slot.clone(), false));
                            }
                        }
                        post_opt = Some(web_opt);
                        if reload_now && !active_reloaded_via_script {
                            if let Some(ti) = app.tabs.iter().position(|t| t.uid == tab_uid) {
                                app.reload_web_tab(ti);
                            }
                        }
                    } else if reload_now {
                        if let Some(ti) = app.tabs.iter().position(|t| t.uid == tab_uid) {
                            app.reload_web_tab(ti);
                        }
                    }
                    if res.start_picker {
                        picker_slot = app
                            .tabs
                            .iter()
                            .find(|t| t.uid == tab_uid)
                            .and_then(|t| t.web_slot.clone());
                    }
                    if res.open_custom_filters {
                        app.schedule_modal(PendingModal::ShowCustomAdblockFilters(
                            tab_uid,
                            info.host.clone(),
                            defer_reload,
                        ));
                    } else if res.open_full_settings {
                        app.schedule_modal(PendingModal::OpenSettings);
                    }
                    app.invalidate();
                }
                // Drop HubApp borrow BEFORE calling WebView2 COM STA methods!
                if let Some(ref web_opt) = post_opt {
                    for (slot, reload_after) in post_apply {
                        WebTabSlot::apply_live_options_rc_with_reload(&slot, web_opt, reload_after);
                    }
                }
                if let Some(slot) = picker_slot {
                    WebTabSlot::start_element_picker_rc(&slot);
                }
            }
        }
        PendingModal::ShowCustomAdblockFilters(tab_uid, host, defer_reload) => {
            let mut cfg_copy = cell.borrow().config.clone();
            let changed = dialogs::show_custom_adblock_filters_dialog(hub_hwnd, &host, &mut cfg_copy);
            let mut apply_list: Option<(Vec<Rc<RefCell<WebTabSlot>>>, crate::webview::WebOptConfig)> = None;
            let mut deferred_reload_slot: Option<(Rc<RefCell<WebTabSlot>>, crate::webview::WebOptConfig)> = None;
            if changed {
                let mut app = cell.borrow_mut();
                if app.torn_down {
                    return;
                }
                let net_changed = app.config.adblock_custom_rules != cfg_copy.adblock_custom_rules
                    || app.config.adblock_custom_lists != cfg_copy.adblock_custom_lists;
                let want_reload = tab_uid != 0 && (defer_reload || net_changed);
                let reload_sid = if want_reload {
                    app.tabs
                        .iter()
                        .find(|t| t.uid == tab_uid)
                        .and_then(|t| t.web_slot_id())
                        .unwrap_or(0) as usize
                } else {
                    0
                };
                app.config.adblock_custom_rules = cfg_copy.adblock_custom_rules;
                app.config.adblock_custom_lists = cfg_copy.adblock_custom_lists;
                app.config.adblock_custom_cosmetic = cfg_copy.adblock_custom_cosmetic;
                app.config.save();
                // Write custom rules/lists manifest atomically (<1 ms) and compile the full engine OFF the UI thread!
                // Pass `reload_sid` via WPARAM so the originating tab reloads cleanly AFTER the new network engine is live!
                adblock::write_custom_filters_to_disk(
                    &app.config.adblock_custom_rules,
                    &app.config.adblock_custom_lists,
                );
                let hub_raw = app.hwnd.0 as isize;
                std::thread::spawn(move || {
                    let _ = adblock::reload_engine_from_disk();
                    unsafe {
                        let _ = PostMessageW(
                            HWND(hub_raw as *mut _),
                            WM_ADBLOCK_ENGINE_READY,
                            WPARAM(reload_sid),
                            LPARAM(0),
                        );
                    }
                });
                app.web_engine.update_options(&app.config);
                let web_opt = app.web_engine.current_options();
                let slots: Vec<Rc<RefCell<WebTabSlot>>> = app
                    .tabs
                    .iter()
                    .filter_map(|t| t.web_slot.clone())
                    .collect();
                apply_list = Some((slots, web_opt));
                app.invalidate();
            } else if defer_reload && tab_uid != 0 {
                // User toggled AdBlock in AdblockPanel before opening Custom Filters, then closed Custom Filters without edits -> flush deferred reload now!
                let mut app = cell.borrow_mut();
                if app.torn_down {
                    return;
                }
                let web_opt = app.web_engine.current_options();
                if let Some(ti) = app.tabs.iter().position(|t| t.uid == tab_uid) {
                    let broken = app.tabs[ti].state == TabState::Error
                        || app.tabs[ti]
                            .web_slot
                            .as_ref()
                            .map(|s| s.borrow().error.is_some() || s.borrow().closed)
                            .unwrap_or(true);
                    if broken {
                        app.reload_web_tab(ti);
                    } else {
                        app.tabs[ti].wake_now();
                        if let Some(ref slot) = app.tabs[ti].web_slot {
                            deferred_reload_slot = Some((slot.clone(), web_opt));
                        }
                    }
                }
                app.invalidate();
            }
            // Drop HubApp borrow BEFORE calling WebView2 COM STA methods!
            if let Some((slots, web_opt)) = apply_list {
                for slot in slots {
                    WebTabSlot::apply_live_options_rc(&slot, &web_opt);
                }
            }
            if let Some((slot, web_opt)) = deferred_reload_slot {
                WebTabSlot::apply_live_options_rc_with_reload(&slot, &web_opt, true);
            }
        }
        PendingModal::AddApp => {
            if let Some(new_app) = dialogs::show_app_editor_dialog(hub_hwnd, None) {
                let mut app = cell.borrow_mut();
                if app.torn_down {
                    return;
                }
                app.invalidate_app_file_caches();
                app.config.apps.push(new_app);
                app.config.save();
                app.invalidate();
            }
        }
        PendingModal::EditApp(app_id) => {
            let existing = cell
                .borrow()
                .config
                .apps
                .iter()
                .find(|a| a.id == app_id)
                .cloned();
            if let Some(orig) = existing {
                if let Some(updated) = dialogs::show_app_editor_dialog(hub_hwnd, Some(&orig)) {
                    let mut app = cell.borrow_mut();
                    if app.torn_down {
                        return;
                    }
                    app.invalidate_app_file_caches();
                    app.update_results.remove(&app_id);
                    if let Some(slot) = app.config.apps.iter_mut().find(|a| a.id == app_id) {
                        *slot = updated.clone();
                    }
                    let mut relaunch_idx: Option<usize> = None;
                    if let Some(ti) = app.tabs.iter().position(|t| t.app.id == updated.id) {
                        let mode_changed = app.tabs[ti].is_web() != updated.is_web_app();
                        let exe_changed = !updated.is_web_app()
                            && !app.tabs[ti]
                                .app
                                .executable_path
                                .eq_ignore_ascii_case(&updated.executable_path);
                        let url_changed =
                            updated.is_web_app() && app.tabs[ti].app.web_url != updated.web_url;
                        let msgr_mode_changed = url_changed
                            && crate::messenger::is_messenger_url(&app.tabs[ti].app.web_url)
                                != crate::messenger::is_messenger_url(&updated.web_url);
                        let was_running = app.tabs[ti].state == TabState::Embedded
                            || app.tabs[ti].state == TabState::Launching;
                        if mode_changed || exe_changed || msgr_mode_changed {
                            // Tear down previous runtime BEFORE switching mode/exe so zero HWND or WebView2 leaks!
                            let was_web = app.tabs[ti].is_web();
                            app.tabs[ti].close_child(false);
                            app.tabs[ti].app = updated;
                            app.sync_unread_tray_and_flash(false);
                            if was_web && !app.tabs.iter().any(|t| t.is_web()) {
                                app.schedule_web_env_idle_release();
                            }
                            if was_running {
                                relaunch_idx = Some(ti);
                            }
                        } else {
                            let is_bg = !app.tabs[ti].is_active;
                            let sleep_changed = !app.tabs[ti]
                                .app
                                .sleep_policy
                                .eq_ignore_ascii_case(&updated.sleep_policy)
                                || app.tabs[ti].app.sleep_after_minutes != updated.sleep_after_minutes;
                            let slot_broken = app.tabs[ti].state == TabState::Error
                                || app.tabs[ti]
                                    .web_slot
                                    .as_ref()
                                    .map(|s| s.borrow().error.is_some() || s.borrow().closed)
                                    .unwrap_or(false);
                            app.tabs[ti].app = updated;
                            if app.tabs[ti].is_sleeping && app.tabs[ti].app.is_sleep_exempt() {
                                app.tabs[ti].wake_now();
                                app.schedule_web_and_child_efficiency();
                            } else if is_bg && !app.tabs[ti].is_sleeping && sleep_changed {
                                app.tabs[ti].defer_auto_sleep_for_pip();
                            }
                            if url_changed {
                                if slot_broken {
                                    // Recreate broken/errored WebView2 slot cleanly instead of calling Navigate on a dead slot!
                                    relaunch_idx = Some(ti);
                                } else {
                                    app.tabs[ti].wake_now();
                                    let new_url = app.tabs[ti].app.web_url.clone();
                                    let web_opt = app.web_engine.current_options();
                                    if let Some(ref slot) = app.tabs[ti].web_slot {
                                        WebTabSlot::navigate_rc(slot, &new_url, &web_opt);
                                    }
                                }
                            } else if !app.tabs[ti].is_web() {
                                // Re-evaluate EcoQoS / 15% CPU cap immediately (e.g. if category switched to/from "Music"!)
                                app.tabs[ti].apply_efficiency_for_state(is_bg);
                                if app.tabs[ti].uses_shared_child_wv2 {
                                    app.schedule_web_and_child_efficiency();
                                }
                            }
                        }
                    }
                    app.config.save();
                    if let Some(ti) = relaunch_idx {
                        if app.tabs[ti].is_web() {
                            app.cancel_web_env_idle_release();
                        }
                        let cc = app.content_client_rect();
                        let cs = app.content_screen_rect();
                        let vis = app.is_hub_visible_and_unminimized();
                        let share = app.config.share_child_webview2_data;
                        let a = &mut *app;
                        a.tabs[ti].launch_or_attach(hub_hwnd, cc, cs, vis, share, &a.web_engine);
                    }
                    app.sync_all_tabs_visibility_and_bounds();
                    app.invalidate();
                }
            }
        }
        PendingModal::AttachWindow => {
            let docked: Vec<HWND> = cell.borrow().tabs.iter().map(|t| t.child_hwnd).collect();
            let list = enum_attachable_windows(hub_hwnd, &docked);
            if list.is_empty() {
                let mut app = cell.borrow_mut();
                app.banner_notice = "Không tìm thấy cửa sổ ứng dụng nào đang mở để gắn.".into();
                app.invalidate();
            } else if let Some(sel) = dialogs::show_attach_window_dialog(hub_hwnd, &list) {
                let info = &list[sel];
                let mut app = cell.borrow_mut();
                if app.torn_down {
                    return;
                }
                let entry = app
                    .config
                    .apps
                    .iter()
                    .find(|a| !a.is_web_app() && a.resolved_executable_path().eq_ignore_ascii_case(&info.exe_path))
                    .cloned()
                    .unwrap_or_else(|| {
                        let mut e = HubAppEntry::default();
                        e.name = info.process_name.clone();
                        e.subtitle = info.title.clone();
                        e.executable_path = info.exe_path.clone();
                        app.config.apps.push(e.clone());
                        app.config.save();
                        e
                    });
                let cc = app.content_client_rect();
                let cs = app.content_screen_rect();
                let vis = app.is_hub_visible_and_unminimized();
                // Select target tab active BEFORE attaching so attach_native_window skips background throttle/trim/hide flicker!
                let idx = if let Some(existing_i) = app.tabs.iter().position(|t| t.app.id == entry.id) {
                    app.tabs[existing_i].detach(true);
                    existing_i
                } else {
                    let mut tab = TabInstance::new(entry, hub_hwnd);
                    tab.set_cap_bg_cpu_enabled(app.config.cap_background_cpu);
                    tab.set_close_children_on_quit(app.config.close_children_on_quit);
                    app.tabs.push(tab);
                    app.tabs.len() - 1
                };
                app.select_tab(Some(idx));
                app.tabs[idx].attach_existing_window(info.hwnd, hub_hwnd, cc, cs, vis);
                app.sync_unread_tray_and_flash(false);
                app.request_deferred_focus();
                app.sync_hotkeys_for_foreground();
                app.update_health_timer();
                app.invalidate();
            }
        }
        PendingModal::InstallGitHub => {
            if let Some(repo) = dialogs::show_github_install_dialog(hub_hwnd) {
                let mut app = cell.borrow_mut();
                if app.torn_down {
                    return;
                }
                app.install_custom_github_repo(&repo);
            }
        }
        PendingModal::ShowNewTabMenu => {
            let (items, id_map): (Vec<(u32, String, bool)>, Vec<(u32, String)>) = {
                let app = cell.borrow();
                let mut v = vec![
                    (1, "Thêm ứng dụng (.exe / Web URL)...".into(), true),
                    (2, "Gắn cửa sổ đang mở...".into(), true),
                    (0, String::new(), false),
                ];
                let mut m = Vec::new();
                for (i, a) in app.config.apps.iter().enumerate() {
                    let cmd_id = 100 + i as u32;
                    v.push((cmd_id, format!("Mở {}", a.name), a.exists_or_web()));
                    m.push((cmd_id, a.id.clone()));
                }
                (v, m)
            };
            let refs: Vec<(u32, &str, bool)> = items.iter().map(|(id, s, e)| (*id, s.as_str(), *e)).collect();
            let cmd = dialogs::show_popup_menu(hub_hwnd, &refs, None);
            {
                let mut app = cell.borrow_mut();
                app.modal_open = false;
                if app.torn_down {
                    return;
                }
            }
            if cmd == 1 {
                cell.borrow_mut().schedule_modal(PendingModal::AddApp);
            } else if cmd == 2 {
                cell.borrow_mut().schedule_modal(PendingModal::AttachWindow);
            } else if let Some((_, app_id)) = id_map.iter().find(|(c, _)| *c == cmd) {
                let mut app = cell.borrow_mut();
                if let Some(a) = app.config.apps.iter().find(|x| x.id == *app_id).cloned() {
                    app.open_or_focus_app(&a);
                }
            }
        }
        PendingModal::ShowTabMenu(tab_uid) => {
            let snap = {
                let app = cell.borrow();
                app.tabs
                    .iter()
                    .find(|t| t.uid == tab_uid)
                    .map(|t| {
                        (
                            t.is_audio_muted,
                            t.is_sleeping,
                            t.is_web(),
                            t.state == TabState::Embedded,
                        )
                    })
            };
            if let Some((muted, sleeping, is_web, is_embedded)) = snap {
                let items: Vec<(u32, &str, bool)> = vec![
                    (1, if muted { "Bật tiếng tab này" } else { "Tắt tiếng tab này" }, is_embedded),
                    (2, if sleeping { "Đánh thức tab ngay" } else { "Ngủ tab (0% CPU · nén RAM)" }, is_embedded),
                    (0, "", false),
                    (3, if is_web { "Tải lại trang" } else { "Tách thành cửa sổ riêng" }, is_web || is_embedded),
                    (4, if is_web { "Đóng tab" } else { "Đóng tab & tiến trình" }, true),
                ];
                let cmd = dialogs::show_popup_menu(hub_hwnd, &items, None);
                {
                    let mut app = cell.borrow_mut();
                    app.modal_open = false;
                    if app.torn_down {
                        return;
                    }
                    if let Some(i) = app.tabs.iter().position(|t| t.uid == tab_uid) {
                        match cmd {
                            1 => {
                                let is_native = !app.tabs[i].is_web();
                                let (excl_wv2, sole_wv2_pids) = if app.tabs[i].uses_shared_child_wv2 {
                                    app.shared_child_wv2_mute_context()
                                } else {
                                    (false, Vec::new())
                                };
                                if app.tabs[i].toggle_mute(excl_wv2, &sole_wv2_pids) && is_native {
                                    app.bump_native_audio_scan();
                                }
                                app.invalidate();
                            }
                            2 => {
                                let is_shared_child_wv2 = app.tabs[i].uses_shared_child_wv2;
                                if sleeping {
                                    app.tabs[i].wake_now();
                                } else {
                                    if app.active_tab == Some(i) {
                                        app.select_tab(None);
                                    }
                                    app.tabs[i].sleep_now();
                                }
                                if is_shared_child_wv2 {
                                    app.schedule_web_and_child_efficiency();
                                }
                                app.invalidate();
                            }
                            3 => {
                                if is_web {
                                    app.reload_web_tab(i);
                                } else {
                                    app.tabs[i].detach(true);
                                    app.sync_unread_tray_and_flash(false);
                                    app.invalidate();
                                }
                            }
                            4 => app.close_tab_at(i, false),
                            _ => {}
                        }
                    }
                }
            }
        }
        PendingModal::ShowAppCardMenu(app_id) => {
            let app_opt = cell
                .borrow()
                .config
                .apps
                .iter()
                .find(|a| a.id == app_id)
                .cloned();
            if let Some(entry) = app_opt {
                let has_repo = !entry.git_hub_repo.is_empty();
                let items = [
                    (1, "Mở ứng dụng", entry.exists_or_web()),
                    (2, "Chỉnh sửa cấu hình...", true),
                    (5, "Kiểm tra bản mới (GitHub)", has_repo),
                    (3, "Tải & Cập nhật từ GitHub", has_repo),
                    (0, "", false),
                    (4, "Xóa khỏi danh sách", true),
                ];
                let cmd = dialogs::show_popup_menu(hub_hwnd, &items, None);
                {
                    let mut app = cell.borrow_mut();
                    app.modal_open = false;
                    if app.torn_down {
                        return;
                    }
                }
                match cmd {
                    1 => cell.borrow_mut().open_or_focus_app(&entry),
                    2 => cell.borrow_mut().schedule_modal(PendingModal::EditApp(entry.id.clone())),
                    5 => cell.borrow_mut().check_single_app_update_async(&entry.id),
                    3 => cell.borrow_mut().update_single_app(&entry.id),
                    4 => {
                        let mut app = cell.borrow_mut();
                        if let Some(ti) = app.tabs.iter().position(|t| t.app.id == entry.id) {
                            app.close_tab_at(ti, false);
                        }
                        let before = app.config.apps.len();
                        app.config.apps.retain(|a| a.id != entry.id);
                        if app.config.apps.len() != before {
                            app.invalidate_app_file_caches();
                            app.config.save();
                            app.invalidate();
                        }
                    }
                    _ => {}
                }
            }
        }
        PendingModal::ShowTrayMenu => {
            let (audio_tab_uid, now_playing, audio_muted, has_tray) = {
                let app = cell.borrow();
                let ati = app
                    .tabs
                    .iter()
                    .position(|t| t.has_active_audio)
                    .or_else(|| app.tabs.iter().position(|t| t.is_audio_muted))
                    .or(app.active_tab);
                let uid = ati.map(|i| app.tabs[i].uid);
                let np = ati.map(|i| {
                    let t = &app.tabs[i];
                    if !t.live_title.is_empty() {
                        t.live_title.clone()
                    } else {
                        t.app.name.clone()
                    }
                });
                let am = ati
                    .filter(|&i| app.tabs[i].has_active_audio || app.tabs[i].is_audio_muted)
                    .map(|i| app.tabs[i].is_audio_muted);
                (uid, np, am, app.tray.is_some())
            };
            // ZERO RefCell<HubApp> borrow held across TrackPopupMenuEx modal loop!
            let cmd = if has_tray {
                show_tray_context_menu(hub_hwnd, now_playing.as_deref(), audio_muted)
            } else {
                0
            };
            // Popup menu is closed now: clear modal_open BEFORE dispatching CMD_TRAY_OPEN_HUB / CMD_TRAY_SETTINGS
            // so restore_from_tray() wakes & shows active tabs instead of early-returning!
            {
                let mut app = cell.borrow_mut();
                app.modal_open = false;
                if app.torn_down {
                    return;
                }
            }
            match cmd {
                CMD_TRAY_MEDIA_PLAY => send_media_play_pause(),
                CMD_TRAY_MEDIA_NEXT => send_media_next(),
                CMD_TRAY_MEDIA_PREV => send_media_prev(),
                CMD_TRAY_MUTE_AUDIO => {
                    let mut app = cell.borrow_mut();
                    if let Some(uid) = audio_tab_uid {
                        let uses_shared = app
                            .tabs
                            .iter()
                            .find(|t| t.uid == uid)
                            .map(|t| t.uses_shared_child_wv2)
                            .unwrap_or(false);
                        let (excl_wv2, sole_wv2_pids) = if uses_shared {
                            app.shared_child_wv2_mute_context()
                        } else {
                            (false, Vec::new())
                        };
                        let mut toggled_native = false;
                        if let Some(t) = app.tabs.iter_mut().find(|t| t.uid == uid) {
                            if t.toggle_mute(excl_wv2, &sole_wv2_pids) && !t.is_web() {
                                toggled_native = true;
                            }
                        }
                        if toggled_native {
                            app.bump_native_audio_scan();
                        }
                        app.invalidate();
                    }
                }
                CMD_TRAY_OPEN_HUB => cell.borrow_mut().restore_from_tray(),
                CMD_TRAY_SETTINGS => {
                    let mut app = cell.borrow_mut();
                    app.restore_from_tray();
                    app.schedule_modal(PendingModal::OpenSettings);
                }
                CMD_TRAY_EXIT => {
                    let target_hwnd = {
                        let mut app = cell.borrow_mut();
                        app.force_exit = true;
                        app.save_window_placement();
                        app.teardown();
                        app.hwnd
                    };
                    // Drop RefMut<HubApp> BEFORE DestroyWindow so WM_DESTROY never hits an active borrow,
                    // and return immediately without calling post-destruction sync_hotkeys_for_foreground()!
                    unsafe {
                        let _ = DestroyWindow(target_hwnd);
                    }
                    return;
                }
                _ => {}
            }
        }
    }

    if cell.try_borrow().map(|a| a.torn_down).unwrap_or(true) {
        return;
    }
    if is_dialog {
        let (sleeping_hwnds, live_native_hwnds): (Vec<HWND>, Vec<HWND>) = cell
            .try_borrow()
            .map(|app| {
                let sleeping = app
                    .tabs
                    .iter()
                    .filter(|t| !t.is_web() && t.is_sleeping && !t.child_hwnd.0.is_null())
                    .map(|t| t.child_hwnd)
                    .collect();
                // Include native tabs that finished launching during the modal (disabled in WM_LAUNCH_RESULT)!
                let live = app
                    .tabs
                    .iter()
                    .filter(|t| {
                        !t.is_web()
                            && !t.is_sleeping
                            && t.state == TabState::Embedded
                            && !t.child_hwnd.0.is_null()
                    })
                    .map(|t| t.child_hwnd)
                    .collect();
                (sleeping, live)
            })
            .unwrap_or_default();
        unsafe {
            for ch in child_hwnds.into_iter().chain(live_native_hwnds.into_iter()) {
                if !sleeping_hwnds.contains(&ch)
                    && IsWindow(ch).as_bool()
                    && !IsHungAppWindow(ch).as_bool()
                {
                    let _ = EnableWindow(ch, true);
                }
            }
        }
    }
    if let Ok(mut app) = cell.try_borrow_mut() {
        app.modal_open = false;
        app.dialog_open = false;
        if app.torn_down {
            return;
        }
        app.sync_addr_edit_bounds();
        app.sync_hist_edit_bounds();
        // If another modal was chained while this modal was closing (e.g. "Cài đặt đầy đủ..." from AdBlock panel),
        // re-post WM_RUN_MODAL now that modal_open is cleared so it is guaranteed never to be dropped!
        if app.pending_modal.is_some() {
            unsafe {
                let _ = PostMessageW(app.hwnd, WM_RUN_MODAL, WPARAM(0), LPARAM(0));
            }
        } else if app.active_tab.is_some()
            && app.is_hub_visible_and_unminimized()
            && app.is_hub_or_child_foreground()
        {
            // Restore keyboard focus to the active WebView2 / native tab after closing Settings or popup menus
            // so media shortcuts (Space, arrows, F) and typing work immediately without clicking inside the pane!
            app.request_deferred_focus();
        }
        app.sync_hotkeys_for_foreground();
    }
}

unsafe extern "system" fn hub_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // Handle WM_NCCALCSIZE & WM_GETMINMAXINFO even before GWLP_USERDATA is set for clean frameless Win11 chrome
    if msg == WM_NCCALCSIZE && wparam.0 != 0 {
        let params = &mut *(lparam.0 as *mut NCCALCSIZE_PARAMS);
        if IsZoomed(hwnd).as_bool() {
            // Inspect proposed destination rect params.rgrc[0] (NOT MonitorFromWindow!) so Win+Shift+Left/Right
            // across multi-monitor setups always resolves the destination monitor's rcWork!
            let mon = MonitorFromRect(&params.rgrc[0], MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(mon, &mut mi).as_bool() {
                params.rgrc[0] = adjust_maximized_rect_for_autohide_taskbar(mi.rcMonitor, mi.rcWork);
            }
        }
        return LRESULT(0);
    }
    if msg == WM_GETMINMAXINFO {
        let mmi = &mut *(lparam.0 as *mut MINMAXINFO);
        let scale = window_dpi_scale(hwnd);
        let wa = monitor_work_area_for_window(hwnd);
        let wa_w = (wa.right - wa.left).max(480);
        let wa_h = (wa.bottom - wa.top).max(360);
        mmi.ptMinTrackSize.x = ((MIN_WIN_W as f32 * scale).round() as i32).min(wa_w);
        mmi.ptMinTrackSize.y = ((MIN_WIN_H as f32 * scale).round() as i32).min(wa_h);
        return LRESULT(0);
    }

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
    if ptr == 0 {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let raw_cell = &*(ptr as *const RefCell<HubApp>);
    let cell = &HubCell(raw_cell);

    if msg == WM_WEBVIEW_DRAIN_NOTIFS {
        crate::webview::drain_handled_notifications();
        return LRESULT(0);
    }
    if msg == WM_DRAIN_DEFERRED || (msg == WM_TIMER && wparam.0 == TIMER_DEFERRED_DRAIN) {
        DEFERRED_DRAIN_POSTED.with(|f| f.set(false));
        let _ = KillTimer(hwnd, TIMER_DEFERRED_DRAIN);
        // Must test try_borrow_mut() (not try_borrow()!) so an immutable Ref<HubApp> held across a COM pump
        // can NEVER trigger a WM_DRAIN_DEFERRED spin loop!
        if raw_cell.try_borrow_mut().is_err() {
            let has_any = DEFERRED_MSGS.with(|q| !q.borrow().is_empty());
            if has_any {
                let _ = SetTimer(hwnd, TIMER_DEFERRED_DRAIN, 16, None);
            }
            return LRESULT(0);
        }
        // Pop one-by-one up to the current snapshot length so remaining items NEVER sit trapped on the stack
        // when WM_RUN_MODAL enters a blocking DialogBox / TrackPopupMenuEx modal loop!
        let limit = DEFERRED_MSGS.with(|q| q.borrow().len());
        for _ in 0..limit {
            let Some((m, wp, lp)) = DEFERRED_MSGS.with(|q| q.borrow_mut().pop_front()) else {
                break;
            };
            let dead = !IsWindow(hwnd).as_bool()
                || raw_cell.try_borrow().map(|a| a.torn_down).unwrap_or(false);
            if dead {
                if lp.0 != 0 {
                    if m == WM_LAUNCH_RESULT {
                        let _ = Box::from_raw(lp.0 as *mut LaunchResultMsg);
                    } else if m == WM_AUDIO_SNAPSHOT {
                        let _ = Box::from_raw(lp.0 as *mut AudioScanResult);
                    }
                }
                continue;
            }
            if m == WM_RUN_MODAL {
                // Schedule remaining queued messages BEFORE entering the modal loop so they drain inside the modal!
                schedule_deferred_drain_if_needed(hwnd);
                let _ = hub_wnd_proc_inner(hwnd, cell, m, wp, lp);
                break;
            }
            let _ = hub_wnd_proc_inner(hwnd, cell, m, wp, lp);
        }
        if IsWindow(hwnd).as_bool() && raw_cell.try_borrow_mut().is_ok() {
            schedule_deferred_drain_if_needed(hwnd);
        }
        return LRESULT(0);
    }

    let res = hub_wnd_proc_inner(hwnd, cell, msg, wparam, lparam);
    if msg != WM_DESTROY && IsWindow(hwnd).as_bool() && raw_cell.try_borrow_mut().is_ok() {
        schedule_deferred_drain_if_needed(hwnd);
    }
    res
}

unsafe fn hub_wnd_proc_inner(
    hwnd: HWND,
    cell: &HubCell<'_>,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {

    // Re-register System Tray icon automatically if explorer.exe restarts
    let tbc = TASKBAR_CREATED_MSG.load(std::sync::atomic::Ordering::Relaxed);
    if tbc != 0 && msg == tbc {
        if let Ok(mut app) = cell.try_borrow_mut() {
            if let Some(ref mut tr) = app.tray {
                tr.readd();
            }
        }
        return LRESULT(0);
    }

    match msg {
        WM_ERASEBKGND => return LRESULT(1),
        WM_DPICHANGED => {
            let suggested = &*(lparam.0 as *const RECT);
            let is_fs = cell.try_borrow().map(|a| a.is_any_fullscreen()).unwrap_or(false);
            if is_fs {
                // Keep HTML5 fullscreen spanning the target monitor's full rcMonitor across DPI changes
                let mon = MonitorFromRect(suggested, MONITOR_DEFAULTTONEAREST);
                let mut mi = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                let r = if GetMonitorInfoW(mon, &mut mi).as_bool() {
                    mi.rcMonitor
                } else {
                    *suggested
                };
                let _ = SetWindowPos(
                    hwnd,
                    HWND::default(),
                    r.left,
                    r.top,
                    (r.right - r.left).max(1),
                    (r.bottom - r.top).max(1),
                    SWP_NOZORDER,
                );
            } else if IsZoomed(hwnd).as_bool() {
                // Maximized `suggested` carries invisible WS_THICKFRAME border overhang; do NOT clamp to wa_w/wa_h
                // so DWM never clips 8-16px off the right/bottom edges (WM_NCCALCSIZE sets exact rcWork client rect!)
                let _ = SetWindowPos(
                    hwnd,
                    HWND::default(),
                    suggested.left,
                    suggested.top,
                    (suggested.right - suggested.left).max(1),
                    (suggested.bottom - suggested.top).max(1),
                    SWP_NOZORDER,
                );
            } else {
                let scale = window_dpi_scale(hwnd);
                let wa = monitor_work_area_for_rect(*suggested);
                let wa_w = (wa.right - wa.left).max(480);
                let wa_h = (wa.bottom - wa.top).max(360);
                let min_w = ((MIN_WIN_W as f32 * scale).round() as i32).min(wa_w);
                let min_h = ((MIN_WIN_H as f32 * scale).round() as i32).min(wa_h);
                let _ = SetWindowPos(
                    hwnd,
                    HWND::default(),
                    suggested.left,
                    suggested.top,
                    (suggested.right - suggested.left).max(min_w).min(wa_w),
                    (suggested.bottom - suggested.top).max(min_h).min(wa_h),
                    SWP_NOZORDER,
                );
            }
            if let Ok(mut app) = cell.try_borrow_mut() {
                app.refresh_addr_edit_font();
                app.sync_all_tabs_visibility_and_bounds();
                app.invalidate();
            } else {
                defer_reentrant_msg(hwnd, WM_DEFERRED_LAYOUT_SYNC, WPARAM(0), LPARAM(0));
            }
            return LRESULT(0);
        }
        WM_NCHITTEST => {
            let sx = (lparam.0 & 0xFFFF) as i16 as i32;
            let sy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut wr = RECT::default();
            let _ = GetWindowRect(hwnd, &mut wr);
            let x = sx - wr.left;
            let y = sy - wr.top;
            let w = wr.right - wr.left;
            let h = wr.bottom - wr.top;
            let border = (RESIZE_BORDER as f32 * window_dpi_scale(hwnd)).round().max(4.0) as i32;
            let top_border = (3.0 * window_dpi_scale(hwnd)).round().max(3.0) as i32;
            let in_fs = cell.try_borrow().map(|a| a.is_any_fullscreen()).unwrap_or(false);
            if !in_fs && !IsZoomed(hwnd).as_bool() {
                let l = x <= border;
                let r = x >= w - border;
                let t = y <= top_border;
                let b = y >= h - border;
                if t && l {
                    return LRESULT(HTTOPLEFT as isize);
                }
                if t && r {
                    return LRESULT(HTTOPRIGHT as isize);
                }
                if b && l {
                    return LRESULT(HTBOTTOMLEFT as isize);
                }
                if b && r {
                    return LRESULT(HTBOTTOMRIGHT as isize);
                }
                if l {
                    return LRESULT(HTLEFT as isize);
                }
                if r {
                    return LRESULT(HTRIGHT as isize);
                }
                if t {
                    return LRESULT(HTTOP as isize);
                }
                if b {
                    return LRESULT(HTBOTTOM as isize);
                }
            }
            // Native HTCAPTION on empty tab-bar area -> convert screen coords via ScreenToClient so maximized
            // WS_THICKFRAME overhang (-8..-16px) NEVER shifts Fitts's Law top-right Close (×) or top-bar hit targets!
            if let Ok(app) = cell.try_borrow() {
                if !app.is_any_fullscreen() {
                    let mut cpt = POINT { x: sx, y: sy };
                    let _ = ScreenToClient(hwnd, &mut cpt);
                    let (dx, dy) = app.phys_to_dip(cpt.x, cpt.y);
                    if dy >= 0 && dy < D2dTheme::TAB_BAR_H && app.is_caption_drag_area(dx, dy) {
                        return LRESULT(HTCAPTION as isize);
                    }
                }
            }
            return LRESULT(HTCLIENT as isize);
        }
        WM_PAINT => {
            if let Ok(mut app) = cell.try_borrow_mut() {
                app.paint();
            } else {
                // Always validate update region if busy so Windows never enters a 100% CPU WM_PAINT spin!
                let mut ps = PAINTSTRUCT::default();
                let _ = BeginPaint(hwnd, &mut ps);
                let _ = EndPaint(hwnd, &ps);
            }
            return LRESULT(0);
        }
        WM_WINDOWPOSCHANGING => {
            let wp = &*(lparam.0 as *const WINDOWPOS);
            if (wp.flags.0 & SWP_HIDEWINDOW.0) == 0
                && !IsIconic(hwnd).as_bool()
                && ((wp.flags.0 & SWP_NOMOVE.0) == 0 || (wp.flags.0 & SWP_NOSIZE.0) == 0)
            {
                let mut wr = RECT::default();
                let _ = GetWindowRect(hwnd, &mut wr);
                let nx = if (wp.flags.0 & SWP_NOMOVE.0) == 0 { wp.x } else { wr.left };
                let ny = if (wp.flags.0 & SWP_NOMOVE.0) == 0 { wp.y } else { wr.top };
                let nw = if (wp.flags.0 & SWP_NOSIZE.0) == 0 { wp.cx } else { wr.right - wr.left };
                let nh = if (wp.flags.0 & SWP_NOSIZE.0) == 0 { wp.cy } else { wr.bottom - wr.top };
                if nw > 100 && nh > 100 {
                    if let Ok(mut app) = cell.try_borrow_mut() {
                        app.sync_active_for_outer_rect(RECT {
                            left: nx,
                            top: ny,
                            right: nx + nw,
                            bottom: ny + nh,
                        });
                    }
                }
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        WM_SIZE => {
            let res = DefWindowProcW(hwnd, msg, wparam, lparam);
            if let Ok(mut app) = cell.try_borrow_mut() {
                app.hide_tab_preview();
                app.tooltip.hide();
                app.hide_addr_suggestions();
                let minimized = IsIconic(hwnd).as_bool();
                let restored_from_min = app.was_minimized && !minimized;
                app.was_minimized = minimized;
                if minimized {
                    app.last_hide_or_switch = Some(Instant::now());
                    if let Some(ref mut r) = app.renderer {
                        r.release_backbuffer();
                    }
                }
                if restored_from_min
                    && app
                        .active_tab
                        .and_then(|i| app.tabs.get(i))
                        .map(|t| t.is_web())
                        .unwrap_or(false)
                {
                    restore_pid_normal_fast(app.web_engine.browser_pid());
                }
                app.sync_all_tabs_visibility_and_bounds();
                if restored_from_min && !app.modal_open && app.is_hub_or_child_foreground() {
                    // Alt+Tab restore from minimized sends WM_ACTIVATE(minimized=1) BEFORE SC_RESTORE clears WS_MINIMIZE;
                    // hand keyboard focus & hotkeys cleanly back to the active tab once WM_SIZE restores it!
                    app.request_deferred_focus();
                    app.sync_hotkeys_for_foreground();
                }
                app.update_health_timer();
                if minimized {
                    app.schedule_web_and_child_efficiency_now();
                    app.schedule_trim();
                } else {
                    if restored_from_min {
                        app.schedule_web_and_child_efficiency();
                    }
                    app.invalidate();
                }
            } else {
                // Never drop minimize/restore/resize during a COM STA pump -> replay via coalesced live layout sync!
                defer_reentrant_msg(hwnd, WM_DEFERRED_LAYOUT_SYNC, WPARAM(0), LPARAM(0));
            }
            return res;
        }
        WM_DEFERRED_LAYOUT_SYNC => {
            if let Ok(mut app) = cell.try_borrow_mut() {
                if app.torn_down {
                    return LRESULT(0);
                }
                app.hide_tab_preview();
                app.tooltip.hide();
                let minimized = IsIconic(hwnd).as_bool();
                let restored_from_min = app.was_minimized && !minimized;
                app.was_minimized = minimized;
                if minimized {
                    app.last_hide_or_switch = Some(Instant::now());
                    if let Some(ref mut r) = app.renderer {
                        r.release_backbuffer();
                    }
                }
                if restored_from_min
                    && app
                        .active_tab
                        .and_then(|i| app.tabs.get(i))
                        .map(|t| t.is_web())
                        .unwrap_or(false)
                {
                    restore_pid_normal_fast(app.web_engine.browser_pid());
                }
                app.sync_all_tabs_visibility_and_bounds();
                if restored_from_min && !app.modal_open && app.is_hub_or_child_foreground() {
                    app.request_deferred_focus();
                    app.sync_hotkeys_for_foreground();
                } else if !minimized
                    && !app.modal_open
                    && app.is_hub_visible_and_unminimized()
                    && app.is_hub_or_child_foreground()
                    && app
                        .active_tab
                        .and_then(|i| app.tabs.get(i))
                        .map(|t| t.is_web())
                        .unwrap_or(false)
                {
                    app.request_deferred_focus_if_hub_focused();
                }
                app.update_health_timer();
                if minimized {
                    app.schedule_web_and_child_efficiency_now();
                    app.schedule_trim();
                } else {
                    if restored_from_min {
                        app.schedule_web_and_child_efficiency();
                    }
                    app.invalidate();
                }
            } else {
                defer_reentrant_msg(hwnd, WM_DEFERRED_LAYOUT_SYNC, WPARAM(0), LPARAM(0));
            }
            return LRESULT(0);
        }
        WM_WINDOWPOSCHANGED => {
            let wp_flags = (*(lparam.0 as *const WINDOWPOS)).flags.0;
            let res = DefWindowProcW(hwnd, msg, wparam, lparam);
            // WM_SIZE already synced on resize; only sync active tab on pure moves (zero duplicate IPC & never touches PiP!)
            if (wp_flags & SWP_NOSIZE.0) != 0 && (wp_flags & SWP_NOMOVE.0) == 0 {
                if let Ok(mut app) = cell.try_borrow_mut() {
                    app.sync_active_tab_bounds();
                } else {
                    defer_reentrant_msg(hwnd, WM_DEFERRED_LAYOUT_SYNC, WPARAM(0), LPARAM(0));
                }
            }
            return res;
        }
        WM_EXITSIZEMOVE => {
            let res = DefWindowProcW(hwnd, msg, wparam, lparam);
            if let Ok(mut app) = cell.try_borrow_mut() {
                app.sync_active_tab_bounds();
                // If user finished dragging/resizing by the titlebar/border while a WebView2 tab is active,
                // return keyboard focus cleanly to WebView2 when focus is still sitting on hub_hwnd!
                if !app.modal_open
                    && app.is_hub_visible_and_unminimized()
                    && app.is_hub_or_child_foreground()
                    && app
                        .active_tab
                        .and_then(|i| app.tabs.get(i))
                        .map(|t| t.is_web())
                        .unwrap_or(false)
                {
                    app.request_deferred_focus_if_hub_focused();
                }
            } else {
                defer_reentrant_msg(hwnd, WM_DEFERRED_LAYOUT_SYNC, WPARAM(0), LPARAM(0));
            }
            return res;
        }
        WM_ACTIVATE => {
            let act = (wparam.0 & 0xFFFF) as u32;
            let minimized = ((wparam.0 >> 16) & 0xFFFF) != 0;
            // Always let DefWindowProcW complete OS activation state FIRST; NEVER invoke cross-process
            // ctl.MoveFocus() or SetForegroundWindow(child_hwnd) synchronously inside WM_ACTIVATE (Alt-Tab deadlock!).
            let res = DefWindowProcW(hwnd, msg, wparam, lparam);
            if let Ok(mut app) = cell.try_borrow_mut() {
                if act == 0 {
                    app.hide_tab_preview();
                    app.tooltip.hide();
                    app.unfocus_address_bar(false);
                } else {
                    if !minimized {
                        app.leave_game_mode_if_active(true);
                    }
                    if !minimized
                        && !app.modal_open
                        && app.is_hub_visible_and_unminimized()
                        && app.active_tab.is_some()
                    {
                        if act == 1 {
                            // Alt+Tab / taskbar / keyboard activation (WA_ACTIVE == 1): force unborrowed focus handoff!
                            app.request_deferred_focus();
                        } else if act == 2
                            && app
                                .active_tab
                                .and_then(|i| app.tabs.get(i))
                                .map(|t| t.is_web())
                                .unwrap_or(false)
                        {
                            // WA_CLICKACTIVE == 2 on WebView2: restore focus ONLY if keyboard focus ended up stranded on
                            // hub_hwnd (titlebar/border/chrome click), never stomping direct clicks into WebView2 or tab drags!
                            app.request_deferred_focus_if_hub_focused();
                        }
                    }
                }
                if !app.modal_open {
                    app.sync_hotkeys_for_foreground();
                }
            } else {
                defer_reentrant_msg(hwnd, WM_FG_CHANGED, WPARAM(0), LPARAM(0));
                if !minimized && (act == 1 || act == 2) {
                    let mode = if act == 1 { 2usize } else { 1usize };
                    defer_reentrant_msg(hwnd, WM_DEFERRED_FOCUS_ACTIVE, WPARAM(mode), LPARAM(0));
                }
            }
            return res;
        }
        WM_FG_CHANGED => {
            FG_SYNC_PENDING.store(false, Ordering::Release);
            if let Ok(mut app) = cell.try_borrow_mut() {
                if !app.modal_open {
                    let fg = GetForegroundWindow();
                    let hub_vis = app.is_hub_visible_and_unminimized();
                    let in_hide_grace = app
                        .last_hide_or_switch
                        .map(|t| t.elapsed() < Duration::from_millis(550))
                        .unwrap_or(false);
                    if !fg.0.is_null() {
                        let woken_child_idx = app.tabs.iter().enumerate().find_map(|(i, t)| {
                            let hidden_expected = app.active_tab != Some(i) || !hub_vis;
                            if !t.is_web()
                                && t.state == TabState::Embedded
                                && !t.is_sleeping
                                && hidden_expected
                                && (t.native_hide_confirmed || !in_hide_grace)
                                && !t.child_hwnd.0.is_null()
                                && is_window_owned_by_or_descendant_of(fg, t.child_hwnd)
                            {
                                Some(i)
                            } else {
                                None
                            }
                        });
                        if let Some(wake_idx) = woken_child_idx {
                            app.activate_tab_from_notification(wake_idx);
                        }
                    }
                }
                if !app.is_hub_or_child_foreground() {
                    // Dismiss TopMost tooltip, tab preview & URL popup immediately on Alt+Tab / focus loss
                    app.hide_tab_preview();
                    app.tooltip.hide();
                    app.unfocus_address_bar(false);
                } else {
                    app.leave_game_mode_if_active(false);
                }
                if !app.modal_open {
                    app.sync_hotkeys_for_foreground();
                }
            } else {
                defer_reentrant_msg(hwnd, WM_FG_CHANGED, WPARAM(0), LPARAM(0));
            }
            return LRESULT(0);
        }
        WM_DEFERRED_FOCUS_ACTIVE => {
            let live_mode = FOCUS_DEFER_MODE.swap(0, Ordering::AcqRel);
            let mode = live_mode.max(wparam.0 as u8);
            if mode == 0 {
                return LRESULT(0);
            }
            let only_if_hub_focused = mode == 1;
            if only_if_hub_focused && (GetFocus() != hwnd || is_primary_mouse_button_down()) {
                return LRESULT(0);
            }
            enum DeferredFocusTarget {
                Web {
                    slot: Rc<RefCell<WebTabSlot>>,
                    needs_resume: bool,
                    bpid: u32,
                },
                Native {
                    child_hwnd: HWND,
                    child_pid: u32,
                },
            }
            let target = match cell.try_borrow_mut() {
                Ok(mut app) => {
                    let typing_in_addr = (!app.addr_edit_hwnd.0.is_null()
                        && GetFocus() == app.addr_edit_hwnd)
                        || (!app.hist_edit_hwnd.0.is_null() && GetFocus() == app.hist_edit_hwnd);
                    if app.torn_down
                        || app.modal_open
                        || typing_in_addr
                        || app.drag_tab_idx.is_some()
                        || !app.is_hub_visible_and_unminimized()
                        || !app.is_hub_or_child_foreground()
                    {
                        None
                    } else if let Some(idx) = app.active_tab {
                        let bpid = app.web_engine.browser_pid();
                        let cc = app.content_client_rect();
                        let cs = app.content_screen_rect();
                        let mut woke_any = false;
                        let out = if let Some(t) = app.tabs.get_mut(idx) {
                            if t.is_web() {
                                if let Some(slot) = t.web_slot.clone() {
                                    let needs_resume = {
                                        let mut b = slot.borrow_mut();
                                        let nr = t.is_sleeping
                                            || b.is_suspended()
                                            || b.is_suspend_pending();
                                        if nr {
                                            b.visible = true;
                                            if (cc.right - cc.left) > 16 && (cc.bottom - cc.top) > 16 {
                                                b.bounds = cc;
                                            }
                                        }
                                        nr
                                    };
                                    if needs_resume {
                                        t.mark_web_woken_active();
                                        woke_any = true;
                                    }
                                    Some(DeferredFocusTarget::Web {
                                        slot,
                                        needs_resume,
                                        bpid,
                                    })
                                } else {
                                    None
                                }
                            } else if only_if_hub_focused {
                                None
                            } else {
                                if t.is_sleeping {
                                    t.wake_now();
                                    // Sleeping native tab was hidden via SW_HIDE: visibly restore & sync bounds BEFORE SetForegroundWindow!
                                    t.sync_visibility_and_bounds(cc, cs, true);
                                    woke_any = true;
                                }
                                if t.is_child_alive() {
                                    Some(DeferredFocusTarget::Native {
                                        child_hwnd: t.child_hwnd,
                                        child_pid: t.child_pid,
                                    })
                                } else {
                                    None
                                }
                            }
                        } else {
                            None
                        };
                        if woke_any {
                            app.schedule_web_and_child_efficiency();
                            app.invalidate();
                        }
                        out
                    } else {
                        None
                    }
                }
                Err(_) => {
                    defer_reentrant_msg(hwnd, WM_DEFERRED_FOCUS_ACTIVE, WPARAM(mode as usize), LPARAM(0));
                    return LRESULT(0);
                }
            };
            // ZERO RefCell<HubApp> borrow held across cross-process COM MoveFocus / SetForegroundWindow!
            match target {
                Some(DeferredFocusTarget::Web {
                    slot,
                    needs_resume,
                    bpid,
                }) => {
                    restore_pid_normal_fast(bpid);
                    if needs_resume {
                        WebTabSlot::resume_rc(&slot);
                        WebTabSlot::apply_bounds_and_visibility_rc(&slot);
                        WebTabSlot::set_low_memory_rc(&slot, false);
                        // Re-verify live foreground & slot visibility AFTER COM STA calls that may have pumped Alt-Tab/tab-switch!
                        let slot_live = {
                            let b = slot.borrow();
                            !b.closed && b.visible && b.visible_atomic.load(Ordering::Relaxed)
                        };
                        let still_ok = cell
                            .try_borrow()
                            .map(|a| {
                                !a.torn_down
                                    && !a.modal_open
                                    && a.drag_tab_idx.is_none()
                                    && a.is_hub_visible_and_unminimized()
                                    && a.is_hub_or_child_foreground()
                            })
                            .unwrap_or(false);
                        if !slot_live
                            || !still_ok
                            || (only_if_hub_focused && (GetFocus() != hwnd || is_primary_mouse_button_down()))
                        {
                            return LRESULT(0);
                        }
                    }
                    if GetForegroundWindow() != hwnd {
                        let _ = SetForegroundWindow(hwnd);
                    }
                    WebTabSlot::focus_rc(&slot);
                }
                Some(DeferredFocusTarget::Native {
                    child_hwnd,
                    child_pid,
                }) => {
                    restore_pid_normal_fast(child_pid);
                    if GetForegroundWindow() != child_hwnd && !IsHungAppWindow(child_hwnd).as_bool() {
                        let _ = SetForegroundWindow(child_hwnd);
                    }
                }
                None => {}
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let px = (lparam.0 & 0xFFFF) as i16 as i32;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let lbtn = (wparam.0 & 0x0001) != 0; // MK_LBUTTON
            if let Ok(mut app) = cell.try_borrow_mut() {
                let (x, y) = app.phys_to_dip(px, py);
                app.on_mouse_move(x, y, lbtn);
            }
            return LRESULT(0);
        }
        WM_MOUSELEAVE => {
            if let Ok(mut app) = cell.try_borrow_mut() {
                app.tracking_mouse = false;
                app.hover_home = false;
                app.hover_toolbar_home = false;
                app.hover_nav_back = false;
                app.hover_nav_reload = false;
                app.hover_addr_fwd = false;
                app.hover_addr_clear = false;
                app.hover_addr_go = false;
                app.hover_new_tab = false;
                app.hover_tab = None;
                app.hover_tab_close = None;
                app.hover_tab_audio = None;
                app.hover_right_btn = None;
                app.hover_adblock_btn = false;
                app.hover_ext_puzzle = false;
                app.hover_monitor_btn = false;
                app.hover_history_btn = false;
                app.hover_seg = None;
                app.hover_hist_filter = None;
                app.hover_hist_clear = false;
                app.hover_hist_row = None;
                app.hover_hist_del = None;
                app.hover_top_btn = None;
                app.hover_filter = None;
                app.hover_card = None;
                app.hover_more = None;
                app.hover_card_update = None;
                app.hover_add_card = false;
                app.hover_cat_btn = None;
                app.hover_retry = false;
                app.tooltip_text = None;
                app.tooltip.hide();
                app.hide_tab_preview();
                app.invalidate();
            }
            return LRESULT(0);
        }
        WM_INPUT => {
            crate::webview::handle_raw_mouse_input(hwnd, lparam);
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        WM_LBUTTONDOWN => {
            let px = (lparam.0 & 0xFFFF) as i16 as i32;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            if let Ok(mut app) = cell.try_borrow_mut() {
                let (x, y) = app.phys_to_dip(px, py);
                app.on_left_down(x, y);
            }
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            let release_cap = if let Ok(mut app) = cell.try_borrow_mut() {
                let was_tab_click = app.drag_tab_idx.is_some();
                app.drag_tab_idx = None;
                app.is_dragging_tab = false;
                if was_tab_click && !app.modal_open {
                    app.request_deferred_focus();
                }
                was_tab_click
            } else {
                // Defer WM_LBUTTONUP BEFORE ReleaseCapture() so synchronous WM_CAPTURECHANGED stays AFTER it in FIFO order!
                defer_reentrant_msg(hwnd, msg, wparam, lparam);
                true
            };
            // Drop RefMut<HubApp> BEFORE ReleaseCapture() so synchronous WM_CAPTURECHANGED never hits borrow contention!
            if release_cap {
                let _ = ReleaseCapture();
            }
            return LRESULT(0);
        }
        WM_CAPTURECHANGED => {
            if let Ok(mut app) = cell.try_borrow_mut() {
                // Only clear drag state if hwnd no longer holds capture (guards against stale deferred WM_CAPTURECHANGED
                // replaying after a newer WM_LBUTTONDOWN already acquired SetCapture!)
                if GetCapture() != hwnd {
                    app.drag_tab_idx = None;
                    app.is_dragging_tab = false;
                }
            } else {
                defer_reentrant_msg(hwnd, msg, wparam, lparam);
            }
            return LRESULT(0);
        }
        WM_LBUTTONDBLCLK => {
            let px = (lparam.0 & 0xFFFF) as i16 as i32;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let is_empty_caption = cell
                .try_borrow()
                .map(|app| {
                    let (x, y) = app.phys_to_dip(px, py);
                    !app.is_any_fullscreen() && app.is_caption_drag_area(x, y)
                })
                .unwrap_or(false);
            if is_empty_caption {
                let is_max = IsZoomed(hwnd).as_bool();
                let _ = ShowWindow(hwnd, if is_max { SW_RESTORE } else { SW_MAXIMIZE });
                return LRESULT(0);
            }
            // Treat rapid second clicks on interactive controls (tab close ×, Back ←, Mute, cards) as normal left clicks!
            if let Ok(mut app) = cell.try_borrow_mut() {
                let (x, y) = app.phys_to_dip(px, py);
                app.on_left_down(x, y);
            }
            return LRESULT(0);
        }
        WM_NCLBUTTONDOWN | WM_NCRBUTTONDOWN | WM_NCMBUTTONDOWN => {
            if let Ok(mut app) = cell.try_borrow_mut() {
                let was_addr_focused = app.addr_focused
                    || (!app.addr_edit_hwnd.0.is_null() && GetFocus() == app.addr_edit_hwnd);
                if was_addr_focused {
                    let restore = app.active_tab.is_some() && msg == WM_NCRBUTTONDOWN;
                    app.unfocus_address_bar(restore);
                }
                if app.active_tab.is_none() && !app.modal_open && GetFocus() != hwnd {
                    let _ = SetFocus(hwnd);
                }
            }
        }
        WM_RBUTTONDOWN => {
            let px = (lparam.0 & 0xFFFF) as i16 as i32;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            if let Ok(mut app) = cell.try_borrow_mut() {
                let (x, y) = app.phys_to_dip(px, py);
                if !pt_in_rect(app.layout.addr_bar_rect, x, y) {
                    let was_addr_focused = app.addr_focused
                        || (!app.addr_edit_hwnd.0.is_null() && GetFocus() == app.addr_edit_hwnd);
                    if was_addr_focused {
                        let restore = app.active_tab.is_some();
                        app.unfocus_address_bar(restore);
                    }
                    if app.active_tab.is_none() && !app.modal_open && GetFocus() != hwnd {
                        let _ = SetFocus(hwnd);
                    }
                }
            }
            return LRESULT(0);
        }
        WM_MBUTTONDOWN => {
            let px = (lparam.0 & 0xFFFF) as i16 as i32;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            if let Ok(mut app) = cell.try_borrow_mut() {
                let (x, y) = app.phys_to_dip(px, py);
                if !pt_in_rect(app.layout.addr_bar_rect, x, y) {
                    let was_addr_focused = app.addr_focused
                        || (!app.addr_edit_hwnd.0.is_null() && GetFocus() == app.addr_edit_hwnd);
                    if was_addr_focused {
                        let restore = app.active_tab.is_some();
                        app.unfocus_address_bar(restore);
                    }
                    if app.active_tab.is_none() && !app.modal_open && GetFocus() != hwnd {
                        let _ = SetFocus(hwnd);
                    }
                }
                if let Some(i) = app.layout.tab_rects.iter().position(|&r| pt_in_rect(r, x, y)) {
                    app.close_tab_at(i, false);
                } else if app.active_tab.is_none()
                    && app.page_index == 0
                    && y >= app.chrome_top_dip()
                {
                    let lo = app.layout.clone();
                    for i in 0..lo.app_card_rects.len() {
                        if pt_in_rect(lo.app_card_rects[i], x, y)
                            && !pt_in_rect(lo.app_more_rects[i], x, y)
                            && !pt_in_rect(lo.app_update_rects[i], x, y)
                        {
                            if let Some(entry) = app.config.apps.get(i).cloned() {
                                if entry.is_web_app() {
                                    app.open_web_app_in_background(&entry);
                                }
                            }
                            break;
                        }
                    }
                } else if app.active_tab.is_none()
                    && app.page_index == 2
                    && y >= app.chrome_top_dip()
                {
                    let lo = app.layout.clone();
                    let rows = app.cached_hist_rows().to_vec();
                    for (i, entry) in rows.iter().enumerate() {
                        if i < lo.hist_row_rects.len()
                            && pt_in_rect(lo.hist_row_rects[i], x, y)
                            && !(i < lo.hist_del_rects.len() && pt_in_rect(lo.hist_del_rects[i], x, y))
                        {
                            app.open_web_tab_from_request(NewWebTabRequest {
                                source_slot_id: 0,
                                url: entry.url.clone(),
                                activate: false,
                            });
                            break;
                        }
                    }
                }
            }
            return LRESULT(0);
        }
        WM_RBUTTONUP => {
            let px = (lparam.0 & 0xFFFF) as i16 as i32;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            if let Ok(mut app) = cell.try_borrow_mut() {
                let (x, y) = app.phys_to_dip(px, py);
                app.on_right_up(x, y);
            }
            return LRESULT(0);
        }
        WM_RUN_MODAL => {
            match cell.try_borrow_mut() {
                Ok(mut a) => {
                    // Never consume pending_modal while a modal is still open/tearing down;
                    // execute_modal_unborrowed's epilogue re-posts WM_RUN_MODAL once modal_open clears!
                    if a.modal_open {
                        return LRESULT(0);
                    }
                    let next = a.pending_modal.take();
                    drop(a);
                    if let Some(action) = next {
                        execute_modal_unborrowed(cell, action);
                    }
                }
                Err(_) => {
                    // Buffer without spinning inside COM STA CCliModalLoop so dialogs/menus never drop or hang!
                    defer_reentrant_msg(hwnd, WM_RUN_MODAL, WPARAM(0), LPARAM(0));
                }
            }
            return LRESULT(0);
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let sx = (lparam.0 & 0xFFFF) as i16 as i32;
            let sy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut cpt = POINT { x: sx, y: sy };
            let _ = ScreenToClient(hwnd, &mut cpt);
            if let Ok(mut app) = cell.try_borrow_mut() {
                let (_, dy) = app.phys_to_dip(cpt.x, cpt.y);
                let n = app.tabs.len();
                let max_vis = app.layout.max_visible_tabs;
                if dy >= 0 && dy < D2dTheme::TAB_BAR_H && max_vis > 0 && n > max_vis {
                    app.tab_wheel_rem += delta;
                    let notches = app.tab_wheel_rem / 120;
                    if notches != 0 {
                        app.tab_wheel_rem -= notches * 120;
                        let max_start = n - max_vis;
                        let next = if notches > 0 {
                            app.tab_scroll_offset.saturating_sub(notches as usize)
                        } else {
                            (app.tab_scroll_offset + (-notches) as usize).min(max_start)
                        };
                        if next != app.tab_scroll_offset {
                            app.tab_scroll_offset = next;
                            app.tab_scroll_follow_active = false;
                            app.hide_tab_preview();
                            app.invalidate();
                        }
                    }
                } else if app.active_tab.is_none() {
                    let (_, h) = app.client_size_dip();
                    let max_scroll = (app.layout.total_content_height - h).max(0);
                    // Precision Touchpad / high-res wheel accumulator (never drops |delta| < 3!)
                    app.scroll_wheel_rem += delta;
                    let step = (app.scroll_wheel_rem * 40) / 120;
                    if step != 0 {
                        app.scroll_wheel_rem -= step * 3;
                        let next = (app.scroll_y - step).clamp(0, max_scroll);
                        if next == 0 || next == max_scroll {
                            app.scroll_wheel_rem = 0;
                        }
                        if next != app.scroll_y {
                            app.scroll_y = next;
                            app.sync_hist_edit_bounds();
                            app.invalidate();
                        }
                    }
                }
            }
            return LRESULT(0);
        }
        WM_DROPFILES => {
            let hdrop = HDROP(wparam.0 as *mut _);
            let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, None);
            let mut paths = Vec::new();
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, None);
                if len > 0 {
                    let mut buf = vec![0u16; (len as usize) + 1];
                    DragQueryFileW(hdrop, i, Some(&mut buf));
                    paths.push(String::from_utf16_lossy(&buf[..len as usize]));
                }
            }
            DragFinish(hdrop);
            if let Ok(mut app) = cell.try_borrow_mut() {
                if !app.modal_open {
                    app.handle_dropped_paths(&paths);
                }
            }
            return LRESULT(0);
        }
        WM_HOTKEY => {
            if let Ok(mut app) = cell.try_borrow_mut() {
                if !app.modal_open {
                    // Verify live foreground ownership so rapid Alt+Tab before WM_FG_CHANGED drains never misfires hotkeys!
                    if app.is_hub_or_child_foreground() {
                        app.handle_hotkey(wparam.0 as i32);
                    } else {
                        app.sync_hotkeys_for_foreground();
                    }
                }
            }
            return LRESULT(0);
        }
        WM_TIMER => {
            let tid = wparam.0;
            if let Ok(mut app) = cell.try_borrow_mut() {
                if tid == TIMER_HEALTH {
                    app.on_health_tick();
                } else if tid == TIMER_TRIM {
                    let _ = KillTimer(hwnd, TIMER_TRIM);
                    trim_self_memory();
                    if app.active_tab.is_none() {
                        app.refresh_ram_text();
                        app.invalidate();
                    }
                } else if tid == TIMER_PREVIEW {
                    app.show_pending_tab_preview();
                } else if tid == TIMER_WEB_ENV_IDLE {
                    let _ = KillTimer(hwnd, TIMER_WEB_ENV_IDLE);
                    if !app.tabs.iter().any(|t| t.is_web()) {
                        app.web_engine.shutdown_release_env();
                        app.schedule_trim();
                    }
                } else if tid == TIMER_ADBLOCK_BADGE {
                    let _ = KillTimer(hwnd, TIMER_ADBLOCK_BADGE);
                    if app
                        .active_tab
                        .and_then(|i| app.tabs.get(i))
                        .map(|t| t.is_web())
                        .unwrap_or(false)
                    {
                        app.invalidate();
                    }
                } else if tid == TIMER_WEB_EFF {
                    let _ = KillTimer(hwnd, TIMER_WEB_EFF);
                    let _ = PostMessageW(hwnd, WM_SYNC_PROCESS_EFFICIENCY, WPARAM(1), LPARAM(0));
                }
            }
            return LRESULT(0);
        }
        WM_TRAY_ICON => {
            let ev = (lparam.0 & 0xFFFF) as u32;
            if ev == WM_LBUTTONUP {
                if let Ok(mut app) = cell.try_borrow_mut() {
                    app.restore_from_tray();
                }
            } else if ev == WM_RBUTTONUP {
                if let Ok(mut app) = cell.try_borrow_mut() {
                    if !app.modal_open {
                        app.schedule_modal(PendingModal::ShowTrayMenu);
                    }
                }
            }
            return LRESULT(0);
        }
        WM_LAUNCH_RESULT => {
            if let Ok(mut app) = cell.try_borrow_mut() {
                let msg_box = Box::from_raw(lparam.0 as *mut LaunchResultMsg);
                let cc = app.content_client_rect();
                let cs = app.content_screen_rect();
                let vis = app.is_hub_visible_and_unminimized();
                let hub_fg = app.is_hub_or_child_foreground();
                let modal_open = app.modal_open;
                let dialog_open = app.dialog_open;
                let ready_uid = msg_box.tab_uid;
                if let Some(t) = app.tabs.iter_mut().find(|t| t.uid == ready_uid) {
                    t.handle_launch_result(*msg_box, cc, cs, vis);
                    if dialog_open {
                        // Keep newly attached native child disabled while a modal dialog is open so it can never bury the modal!
                        if !t.is_web()
                            && t.state == TabState::Embedded
                            && t.is_child_alive()
                            && !IsHungAppWindow(t.child_hwnd).as_bool()
                        {
                            let _ = EnableWindow(t.child_hwnd, false);
                            let popup = GetLastActivePopup(hwnd);
                            if !popup.0.is_null() && popup != hwnd && IsWindow(popup).as_bool() {
                                let _ = SetForegroundWindow(popup);
                            }
                        }
                    } else if !modal_open && t.is_active && vis && hub_fg {
                        app.request_deferred_focus();
                    }
                    app.sync_unread_tray_and_flash(false);
                    app.schedule_web_and_child_efficiency();
                } else if let Some(spid) = msg_box.spawned_pid {
                    // Tab was closed right as launch completed -> terminate orphaned process we spawned!
                    kill_process_tree_filtered(spid, msg_box.exclude_wv2);
                }
                app.invalidate();
            } else {
                defer_reentrant_msg(hwnd, WM_LAUNCH_RESULT, wparam, lparam);
            }
            return LRESULT(0);
        }
        WM_WEBVIEW_ENV_READY => {
            if let Ok(mut app) = cell.try_borrow_mut() {
                app.web_engine.flush_pending();
                app.sync_all_tabs_visibility_and_bounds();
                app.invalidate();
            } else {
                defer_reentrant_msg(hwnd, WM_WEBVIEW_ENV_READY, wparam, lparam);
            }
            return LRESULT(0);
        }
        WM_WEBVIEW_TAB_READY => {
            let ready_sid = wparam.0 as u32;
            if let Ok(mut app) = cell.try_borrow_mut() {
                app.sync_all_tabs_visibility_and_bounds();
                // Only transfer keyboard focus when the READY event came from the active tab AND Hub is foreground!
                if !app.modal_open
                    && app.is_hub_visible_and_unminimized()
                    && app.is_hub_or_child_foreground()
                {
                    if let Some(idx) = app.active_tab {
                        if let Some(t) = app.tabs.get(idx) {
                            if t.is_web()
                                && t.state == TabState::Embedded
                                && !t.is_sleeping
                                && (ready_sid == 0 || t.web_slot_id() == Some(ready_sid))
                            {
                                app.request_deferred_focus();
                            }
                        }
                    }
                }
                app.schedule_web_and_child_efficiency();
                app.invalidate();
            } else {
                defer_reentrant_msg(hwnd, WM_WEBVIEW_TAB_READY, wparam, lparam);
            }
            return LRESULT(0);
        }
        WM_WEBVIEW_TAB_SUSPEND_RETRY => {
            let sid = wparam.0 as u32;
            let expected_gen = ((lparam.0 as usize) >> 8) as u32;
            let retries_left = (lparam.0 & 0xFF) as u8;
            if let Ok(app) = cell.try_borrow() {
                if let Some(slot) = app
                    .tabs
                    .iter()
                    .find(|t| t.web_slot_id() == Some(sid))
                    .and_then(|t| t.web_slot.clone())
                {
                    drop(app);
                    WebTabSlot::continue_suspend_retry_rc(&slot, expected_gen, retries_left);
                }
            } else {
                defer_reentrant_msg(hwnd, WM_WEBVIEW_TAB_SUSPEND_RETRY, wparam, lparam);
            }
            return LRESULT(0);
        }
        WM_WEBVIEW_TAB_SUSPEND_DONE => {
            let sid = wparam.0 as u32;
            let code = lparam.0;
            if let Ok(mut app) = cell.try_borrow_mut() {
                if let Some(t) = app.tabs.iter_mut().find(|t| t.web_slot_id() == Some(sid)) {
                    if code == 2 {
                        // Deferred due to active Picture-in-Picture -> reset idle timer so PiP stays smooth without polling spam!
                        t.defer_auto_sleep_for_pip();
                    } else {
                        let ok = code != 0;
                        let prev = t.is_sleeping;
                        t.is_sleeping = ok
                            && t.web_slot
                                .as_ref()
                                .map(|s| s.borrow().is_suspended())
                                .unwrap_or(false);
                        if t.is_sleeping {
                            t.has_active_audio = false;
                        }
                        if t.is_sleeping != prev {
                            if t.is_sleeping {
                                app.schedule_web_and_child_efficiency();
                            }
                            app.invalidate();
                        }
                    }
                }
            } else {
                defer_reentrant_msg(hwnd, WM_WEBVIEW_TAB_SUSPEND_DONE, wparam, lparam);
            }
            return LRESULT(0);
        }
        WM_WEBVIEW_BROWSER_EXITED => {
            if let Ok(mut app) = cell.try_borrow_mut() {
                app.web_engine.reset_dead_environment();
                for t in &mut app.tabs {
                    if t.is_web() {
                        if let Some(slot) = t.web_slot.clone() {
                            {
                                let mut b = slot.borrow_mut();
                                if b.error.is_none() {
                                    b.error = Some(
                                        "Tiến trình WebView2 đã thoát đột ngột — bấm Thử lại để khởi động lại."
                                            .into(),
                                    );
                                }
                                b.visible = false;
                                b.is_playing_audio = false;
                                b.is_muted = false;
                                b.suspend_gen.fetch_add(1, Ordering::SeqCst);
                                b.is_suspended.store(false, Ordering::SeqCst);
                                b.suspend_pending.store(false, Ordering::SeqCst);
                            }
                            t.is_sleeping = false;
                            t.has_active_audio = false;
                            t.is_audio_muted = false;
                            WebTabSlot::apply_bounds_and_visibility_rc(&slot);
                        }
                    }
                }
                app.sync_all_tabs_visibility_and_bounds();
                app.invalidate();
            } else {
                defer_reentrant_msg(hwnd, WM_WEBVIEW_BROWSER_EXITED, wparam, lparam);
            }
            return LRESULT(0);
        }
        WM_WEBVIEW_FULLSCREEN => {
            let sid = wparam.0 as u32;
            let enter = lparam.0 != 0;
            if let Ok(mut app) = cell.try_borrow_mut() {
                app.set_web_fullscreen(if sid != 0 { Some(sid) } else { None }, enter, false);
            } else {
                defer_reentrant_msg(hwnd, WM_WEBVIEW_FULLSCREEN, wparam, lparam);
            }
            return LRESULT(0);
        }
        WM_WEBVIEW_SB_RESULT => {
            if let Ok(app) = cell.try_borrow() {
                let mut to_post: Vec<(Rc<RefCell<WebTabSlot>>, String)> = Vec::new();
                for (tab_id, json) in app.web_engine.take_pending_sb_messages() {
                    if let Some(tab) = app.tabs.iter().find(|t| t.app.id == tab_id) {
                        if let Some(ref slot) = tab.web_slot {
                            to_post.push((slot.clone(), json));
                        }
                    }
                }
                // Drop HubApp borrow BEFORE invoking WebView2 COM STA PostWebMessageAsJson!
                drop(app);
                for (slot, json) in to_post {
                    WebTabSlot::post_json_message_rc(&slot, &json);
                }
            } else {
                defer_reentrant_msg(hwnd, WM_WEBVIEW_SB_RESULT, wparam, lparam);
            }
            return LRESULT(0);
        }
        WM_STORE_EVENT => {
            if let Ok(mut app) = cell.try_borrow_mut() {
                app.drain_store_events();
            } else {
                defer_reentrant_msg(hwnd, WM_STORE_EVENT, wparam, lparam);
            }
            return LRESULT(0);
        }
        WM_FAVICON_READY => {
            if let Ok(app) = cell.try_borrow() {
                app.invalidate();
            } else {
                defer_reentrant_msg(hwnd, WM_FAVICON_READY, wparam, lparam);
            }
            return LRESULT(0);
        }
        WM_WEBVIEW_TAB_STATE => {
            let sid = wparam.0 as u32;
            if let Ok(mut app) = cell.try_borrow_mut() {
                app.on_web_tab_state_event(sid, lparam.0);
            } else {
                defer_reentrant_msg(hwnd, WM_WEBVIEW_TAB_STATE, wparam, lparam);
            }
            return LRESULT(0);
        }
        WM_WEBVIEW_FOCUS_TAB => {
            let sid = wparam.0 as u32;
            if let Ok(mut app) = cell.try_borrow_mut() {
                if !app.modal_open {
                    app.unfocus_address_bar(false);
                    if let Some(idx) = app.tabs.iter().position(|t| t.web_slot_id() == Some(sid)) {
                        app.activate_tab_from_notification(idx);
                    }
                }
            } else {
                defer_reentrant_msg(hwnd, WM_WEBVIEW_FOCUS_TAB, wparam, lparam);
            }
            return LRESULT(0);
        }
        WM_WEBVIEW_COSMETIC_PICKED => {
            if let Ok(mut app) = cell.try_borrow_mut() {
                let picks = app.web_engine.take_pending_cosmetic_picks();
                let mut added = false;
                for (host, sel) in picks {
                    if app.config.add_custom_cosmetic_rule(&host, &sel) {
                        added = true;
                    }
                }
                let apply_list = if added {
                    app.config.save();
                    app.web_engine.update_options(&app.config);
                    let web_opt = app.web_engine.current_options();
                    let slots: Vec<Rc<RefCell<WebTabSlot>>> = app
                        .tabs
                        .iter()
                        .filter_map(|t| t.web_slot.clone())
                        .collect();
                    app.invalidate();
                    Some((slots, web_opt))
                } else {
                    None
                };
                // Drop RefMut<HubApp> BEFORE calling WebView2 COM methods!
                drop(app);
                if let Some((slots, web_opt)) = apply_list {
                    for slot in slots {
                        WebTabSlot::apply_live_options_rc(&slot, &web_opt);
                    }
                }
            } else {
                defer_reentrant_msg(hwnd, WM_WEBVIEW_COSMETIC_PICKED, wparam, lparam);
            }
            return LRESULT(0);
        }
        WM_WEBVIEW_NEW_TAB => {
            if let Ok(mut app) = cell.try_borrow_mut() {
                if !app.torn_down {
                    let reqs = app.web_engine.take_pending_new_tabs();
                    for req in reqs {
                        app.open_web_tab_from_request(req);
                    }
                }
            } else {
                defer_reentrant_msg(hwnd, WM_WEBVIEW_NEW_TAB, wparam, lparam);
            }
            return LRESULT(0);
        }
        WM_WEBVIEW_PREV_EXITED => {
            let pid = wparam.0 as u32;
            if let Ok(app) = cell.try_borrow() {
                // Clone cheap Rc-backed SharedWebEngine & drop HubApp borrow BEFORE CreateCoreWebView2EnvironmentWithOptions COM call!
                let eng = app.web_engine.clone();
                drop(app);
                eng.on_prev_browser_exited(pid);
            } else {
                defer_reentrant_msg(hwnd, WM_WEBVIEW_PREV_EXITED, wparam, lparam);
            }
            return LRESULT(0);
        }
        WM_SYNC_PROCESS_EFFICIENCY => {
            let trim_bg_now = wparam.0 != 0;
            if let Ok(mut app) = cell.try_borrow_mut() {
                if app.torn_down {
                    return LRESULT(0);
                }
                let game_mode = app.is_game_mode;
                let protect_media = app.config.sleep_never_with_media;
                let shared_wv2_audio = app.shared_wv2_audio_active;
                let vis = app.is_hub_visible_and_unminimized() && !game_mode;
                if trim_bg_now {
                    // Apply deferred background EcoQoS / Working Set trim to inactive native tabs after 15s idle (or minimize/tray),
                    // while respecting exception rules ("Không ngủ" / media protection) during Game Mode.
                    for t in &mut app.tabs {
                        let exempt_in_gm =
                            game_mode && tab_exempt_from_game_mode(t, protect_media, shared_wv2_audio);
                        if !(t.is_active && vis) && !exempt_in_gm {
                            t.apply_deferred_bg_efficiency_if_needed();
                        }
                    }
                }
                if game_mode {
                    // Keep exempted native tabs unthrottled (NORMAL priority, 0% CPU cap) while Game Mode is active.
                    for t in &mut app.tabs {
                        if tab_exempt_from_game_mode(t, protect_media, shared_wv2_audio) {
                            t.ensure_foreground_efficiency_if_needed();
                        }
                    }
                }
                let has_any_web = app.tabs.iter().any(|t| t.is_web());
                let web_engine = app.web_engine.clone();
                let shared_web_bpid = app.web_engine.browser_pid();
                let is_gm_exempt = |t: &TabInstance| {
                    game_mode && tab_exempt_from_game_mode(t, protect_media, shared_wv2_audio)
                };
                let any_web_exempt = app
                    .tabs
                    .iter()
                    .any(|t| t.is_web() && !t.is_sleeping && is_gm_exempt(t));
                let web_hub_warm = vis || any_web_exempt;
                let any_web_visible = (app
                    .active_tab
                    .and_then(|i| app.tabs.get(i))
                    .map(|t| t.is_web() && !t.is_sleeping)
                    .unwrap_or(false)
                    && vis)
                    || any_web_exempt;
                let any_web_audio = app
                    .tabs
                    .iter()
                    .any(|t| t.is_web() && t.has_active_audio && !t.is_sleeping);
                let live_web_slots: Vec<Rc<RefCell<WebTabSlot>>> = app
                    .tabs
                    .iter()
                    .filter(|t| {
                        t.is_web()
                            && !t.is_sleeping
                            && ((t.is_active && vis) || t.has_active_audio || is_gm_exempt(t))
                    })
                    .filter_map(|t| t.web_slot.clone())
                    .collect();
                let exempt_web_slots: Vec<Rc<RefCell<WebTabSlot>>> = if game_mode {
                    app.tabs
                        .iter()
                        .filter(|t| t.is_web() && !t.is_sleeping && is_gm_exempt(t))
                        .filter_map(|t| t.web_slot.clone())
                        .collect()
                } else {
                    Vec::new()
                };
                let bg_low_mem_slots: Vec<Rc<RefCell<WebTabSlot>>> = if trim_bg_now {
                    app.tabs
                        .iter()
                        .filter(|t| {
                            t.is_web()
                                && !t.is_sleeping
                                && !t.has_active_audio
                                && !(t.is_active && vis)
                                && !is_gm_exempt(t)
                        })
                        .filter_map(|t| t.web_slot.clone())
                        .collect()
                } else {
                    Vec::new()
                };

                let shared_child_pids: Vec<u32> = app
                    .tabs
                    .iter()
                    .filter(|t| {
                        !t.is_web()
                            && t.uses_shared_child_wv2
                            && t.state == TabState::Embedded
                            && t.child_pid != 0
                    })
                    .map(|t| t.child_pid)
                    .collect();
                let any_shared_child_hot = app.shared_wv2_audio_active
                    || app.tabs.iter().any(|t| {
                        !t.is_web()
                            && t.uses_shared_child_wv2
                            && t.state == TabState::Embedded
                            && !t.is_sleeping
                            && ((t.is_active && vis)
                                || t.has_active_audio
                                || t.app.category.eq_ignore_ascii_case("Music")
                                || is_gm_exempt(t))
                    });
                let child_gen = app.child_wv2_eff_gen.clone();
                let child_lock = app.child_wv2_eff_lock.clone();
                let my_dispatch_gen = WEB_EFF_DISPATCH_GEN.fetch_add(1, Ordering::SeqCst).wrapping_add(1);
                // Drop HubApp borrow COMPLETELY before calling WebView2 COM methods!
                drop(app);

                if has_any_web {
                    let live_fids: Vec<u32> = live_web_slots
                        .iter()
                        .map(WebTabSlot::frame_id_rc)
                        .filter(|&fid| fid != 0)
                        .collect();
                    if WEB_EFF_DISPATCH_GEN.load(Ordering::SeqCst) != my_dispatch_gen {
                        return LRESULT(0);
                    }
                    // Never trim renderers while ANY active/audible tab is still booting and has not reported its FrameId yet!
                    let all_hot_have_fid = live_web_slots
                        .iter()
                        .all(|s| WebTabSlot::frame_id_rc(s) != 0);
                    let safe_trim = trim_bg_now && all_hot_have_fid;
                    web_engine.sync_process_efficiency(
                        live_fids,
                        any_web_visible,
                        any_web_audio,
                        web_hub_warm,
                        safe_trim,
                    );
                }

                if !shared_child_pids.is_empty() && (any_shared_child_hot || trim_bg_now) {
                    if WEB_EFF_DISPATCH_GEN.load(Ordering::SeqCst) != my_dispatch_gen {
                        return LRESULT(0);
                    }
                    let my_gen = child_gen
                        .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
                        .wrapping_add(1);
                    let bg = !any_shared_child_hot;
                    std::thread::spawn(move || {
                        crate::sys::apply_shared_child_wv2_efficiency(
                            &shared_child_pids,
                            shared_web_bpid,
                            bg,
                            Some((&child_gen, my_gen)),
                            Some(&child_lock),
                        );
                    });
                }

                for slot in exempt_web_slots {
                    if WEB_EFF_DISPATCH_GEN.load(Ordering::SeqCst) != my_dispatch_gen {
                        break;
                    }
                    WebTabSlot::set_low_memory_rc(&slot, false);
                }

                for slot in bg_low_mem_slots {
                    if WEB_EFF_DISPATCH_GEN.load(Ordering::SeqCst) != my_dispatch_gen {
                        break;
                    }
                    WebTabSlot::set_low_memory_rc(&slot, true);
                }
            } else {
                defer_reentrant_msg(hwnd, WM_SYNC_PROCESS_EFFICIENCY, wparam, lparam);
            }
            return LRESULT(0);
        }
        WM_ADBLOCK_ENGINE_READY => {
            let reload_sid = wparam.0 as u32;
            if let Ok(mut app) = cell.try_borrow_mut() {
                let web_opt = app.web_engine.current_options();
                let mut slots: Vec<(Rc<RefCell<WebTabSlot>>, bool)> = Vec::new();
                for t in &mut app.tabs {
                    if let Some(slot) = t.web_slot.clone() {
                        let do_reload = reload_sid != 0 && t.web_slot_id() == Some(reload_sid);
                        if do_reload {
                            t.wake_now();
                        }
                        slots.push((slot, do_reload));
                    }
                }
                drop(app);
                for (slot, do_reload) in slots {
                    if do_reload {
                        WebTabSlot::apply_live_options_rc_with_reload(&slot, &web_opt, true);
                    } else {
                        WebTabSlot::refresh_cosmetic_only_rc(&slot, &web_opt);
                    }
                }
            } else {
                defer_reentrant_msg(hwnd, WM_ADBLOCK_ENGINE_READY, wparam, lparam);
            }
            return LRESULT(0);
        }
        WM_AUDIO_SNAPSHOT => {
            if let Ok(mut app) = cell.try_borrow_mut() {
                let snap = Box::from_raw(lparam.0 as *mut AudioScanResult);
                // Ignore stale WASAPI snapshots captured before a newer user Mute/Unmute or auto-mute action!
                if snap.gen < app.audio_scan_gen {
                    return LRESULT(0);
                }
                let vis = app.is_hub_visible_and_unminimized();
                let a = &mut *app;
                a.cached_audio_snap = snap.sessions;
                a.cached_proc_map = snap.proc_map;
                let shared_roots: Vec<u32> = a
                    .tabs
                    .iter()
                    .filter(|t| {
                        !t.is_web()
                            && t.uses_shared_child_wv2
                            && t.state == TabState::Embedded
                            && t.child_pid != 0
                    })
                    .map(|t| t.child_pid)
                    .collect();
                let prev_shared_wv2_audio = a.shared_wv2_audio_active;
                let all_shared_wv2_pids: Vec<u32> = if !shared_roots.is_empty() {
                    if let Some(ref pm) = a.cached_proc_map {
                        crate::sys::collect_shared_child_wv2_pids_with_map(
                            pm,
                            &shared_roots,
                            a.web_engine.browser_pid(),
                        )
                    } else {
                        Vec::new()
                    }
                } else {
                    Vec::new()
                };
                if all_shared_wv2_pids.is_empty() {
                    a.shared_wv2_audio_active = false;
                } else {
                    let st = audio::get_pids_audio_state(&all_shared_wv2_pids, &a.cached_audio_snap);
                    a.shared_wv2_audio_active = st.is_active && !(st.has_session && st.is_muted);
                }
                let shared_wv2_exclusive_pids: &[u32] = if shared_roots.len() == 1 {
                    &all_shared_wv2_pids
                } else {
                    &[]
                };
                let shared_wv2_audio = a.shared_wv2_audio_active;
                let sleep_cfg = a.sleep_global_config();
                let mut changed = false;
                let mut shared_child_eff_dirty = a.shared_wv2_audio_active != prev_shared_wv2_audio;
                let mut newly_audio_idx: Option<usize> = None;
                for (i, t) in a.tabs.iter_mut().enumerate() {
                    if !t.is_web() {
                        let (ac, started) = t.update_audio_and_sleep(
                            &a.cached_audio_snap,
                            a.cached_proc_map.as_ref(),
                            true,
                            false,
                            vis,
                            shared_wv2_exclusive_pids,
                            shared_wv2_audio,
                            sleep_cfg,
                        );
                        if ac {
                            changed = true;
                            if t.uses_shared_child_wv2 {
                                shared_child_eff_dirty = true;
                            }
                        }
                        if started {
                            newly_audio_idx = Some(i);
                        }
                    }
                }
                if a.config.auto_mute_other_audio {
                    if let Some(winner) = newly_audio_idx {
                        a.mute_other_audio_tabs(winner);
                        changed = true;
                    }
                }
                if shared_child_eff_dirty {
                    a.schedule_web_and_child_efficiency();
                }
                if changed {
                    a.invalidate();
                }
            } else {
                defer_reentrant_msg(hwnd, WM_AUDIO_SNAPSHOT, wparam, lparam);
            }
            return LRESULT(0);
        }
        WM_COPYDATA => {
            let cds = &*(lparam.0 as *const COPYDATASTRUCT);
            if let Ok(mut app) = cell.try_borrow_mut() {
                if app.torn_down {
                    return LRESULT(0);
                }
                app.restore_from_tray();
                if !app.modal_open && cds.cbData > 0 && !cds.lpData.is_null() {
                    let bytes = std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize);
                    if let Ok(s) = std::str::from_utf8(bytes) {
                        let paths: Vec<String> = s
                            .lines()
                            .map(|l| l.trim().to_string())
                            .filter(|l| !l.is_empty())
                            .collect();
                        if !paths.is_empty() {
                            app.handle_dropped_paths(&paths);
                        }
                    }
                }
            }
            return LRESULT(1);
        }
        WM_QUERYENDSESSION => {
            // Allow Windows shutdown/reboot to proceed cleanly and handle graceful teardown in WM_ENDSESSION
            return LRESULT(1);
        }
        WM_ENDSESSION => {
            if wparam.0 != 0 {
                if let Ok(mut app) = cell.try_borrow_mut() {
                    app.save_window_placement();
                    app.teardown();
                }
            }
            return LRESULT(0);
        }
        WM_CLOSE => {
            let should_destroy = match cell.try_borrow_mut() {
                Ok(mut app) => {
                    // Never hide or destroy the Hub owner underneath an active modal dialog or menu loop
                    // (e.g. Taskbar preview '×' / Close window while Settings or AdBlock panel is open).
                    if (app.modal_open || app.dialog_open) && !app.force_exit {
                        if app.dialog_open {
                            let popup = GetLastActivePopup(hwnd);
                            if !popup.0.is_null() && popup != hwnd && IsWindow(popup).as_bool() {
                                let _ = SetForegroundWindow(popup);
                            }
                        }
                        return LRESULT(0);
                    }
                    app.save_window_placement();
                    if !app.force_exit && app.config.close_to_tray {
                        app.hide_to_tray();
                        return LRESULT(0);
                    }
                    app.teardown();
                    true
                }
                Err(_) => {
                    // Defer WM_CLOSE cleanly without spinning inside COM STA CCliModalLoop!
                    defer_reentrant_msg(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                    false
                }
            };
            if should_destroy {
                let _ = DestroyWindow(hwnd);
            }
            return LRESULT(0);
        }
        WM_MONITOR_REFRESH_TARGETS => {
            let snap = if let Ok(app) = cell.try_borrow() {
                if app.monitor.is_open() {
                    let (targets, web_slots) = app.snapshot_monitor_targets_no_com();
                    Some((targets, web_slots, app.web_engine.clone(), app.monitor.targets_arc()))
                } else {
                    None
                }
            } else {
                defer_reentrant_msg(hwnd, WM_MONITOR_REFRESH_TARGETS, WPARAM(0), LPARAM(0));
                None
            };
            // Drop HubApp RefCell borrow COMPLETELY before calling WebView2 COM FrameId / GetProcessExtendedInfos!
            if let Some((mut targets, web_slots, we, t_arc)) = snap {
                for (idx, slot) in web_slots {
                    if let Some(wt) = targets.web_tabs.get_mut(idx) {
                        wt.frame_id = WebTabSlot::frame_id_rc(&slot);
                    }
                }
                if let Ok(mut g) = t_arc.lock() {
                    targets.wv2_procs = g.wv2_procs.clone();
                    *g = targets;
                }
                we.query_process_infos_async(move |procs| {
                    if let Ok(mut g) = t_arc.lock() {
                        g.wv2_procs = procs;
                    }
                });
            }
            return LRESULT(0);
        }
        WM_MONITOR_ACTION => {
            if let Ok(mut app) = cell.try_borrow_mut() {
                match wparam.0 {
                    MONITOR_ACT_TRIM_RAM => {
                        trim_self_memory();
                        app.schedule_web_and_child_efficiency_now();
                        let bg_roots: Vec<(u32, bool)> = app
                            .tabs
                            .iter()
                            .filter(|t| {
                                !t.is_web()
                                    && t.state == TabState::Embedded
                                    && !t.is_active
                                    && !t.has_active_audio
                                    && t.child_pid != 0
                            })
                            .map(|t| (t.child_pid, t.uses_shared_child_wv2))
                            .collect();
                        if !bg_roots.is_empty() {
                            // Capture ProcessTreeMap ONCE off the UI thread (0 UI stall!)
                            std::thread::spawn(move || {
                                let pm = ProcessTreeMap::capture();
                                let mut pids = Vec::new();
                                for (root, excl_wv2) in bg_roots {
                                    for p in pm.pids_under_filtered(root, excl_wv2) {
                                        if !pids.contains(&p) {
                                            pids.push(p);
                                        }
                                    }
                                }
                                crate::sys::trim_pids_working_set(&pids);
                            });
                        }
                    }
                    MONITOR_ACT_SLEEP_BG => {
                        let vis = app.is_hub_visible_and_unminimized();
                        let global_protect_media = app.config.sleep_never_with_media;
                        let allow_hidden_active = app.config.sleep_when_hub_hidden;
                        let shared_wv2_audio = app.shared_wv2_audio_active;
                        let mut any_slept = false;
                        for t in &mut app.tabs {
                            let protect_media = t.app.should_protect_media(global_protect_media);
                            let audible = t.is_audible_for_sleep(shared_wv2_audio);
                            if t.state == TabState::Embedded
                                && !(t.is_active && (vis || !allow_hidden_active))
                                && !(protect_media && audible)
                                && !t.is_sleeping
                                && !t.app.is_sleep_exempt()
                            {
                                if t.sleep_now_internal(!vis && allow_hidden_active, false, protect_media) {
                                    any_slept = true;
                                }
                            }
                        }
                        if any_slept {
                            app.schedule_web_and_child_efficiency_now();
                            app.invalidate();
                        }
                    }
                    _ => {}
                }
            }
            return LRESULT(0);
        }
        WM_MONITOR_CLOSED => {
            let closed_hwnd = HWND(lparam.0 as *mut _);
            if let Ok(mut app) = cell.try_borrow_mut() {
                app.monitor.on_window_closed(closed_hwnd);
                app.invalidate();
            } else {
                defer_reentrant_msg(hwnd, WM_MONITOR_CLOSED, wparam, lparam);
            }
            return LRESULT(0);
        }
        WM_DESTROY => {
            if let Ok(mut app) = cell.try_borrow_mut() {
                app.teardown();
            }
            discard_deferred_msgs_on_destroy();
            crate::webview::discard_pending_com_ops();
            PostQuitMessage(0);
            return LRESULT(0);
        }
        WM_CTLCOLOREDIT => {
            let edit_hwnd = HWND(lparam.0 as *mut _);
            let (addr_h, hist_h, cached_brush) = ADDR_EDIT_COLOR.with(|c| c.get());
            let eh = edit_hwnd.0 as isize;
            if (addr_h != 0 && eh == addr_h) || (hist_h != 0 && eh == hist_h) {
                let hdc = HDC(wparam.0 as *mut _);
                SetTextColor(hdc, COLORREF(ADDR_EDIT_FG_BGR));
                SetBkColor(hdc, COLORREF(ADDR_EDIT_BG_BGR));
                if cached_brush != 0 {
                    return LRESULT(cached_brush);
                }
            }
        }
        WM_MOVE => {
            if let Ok(app) = cell.try_borrow() {
                if app.addr_focused && app.history_popup.is_visible() {
                    app.reposition_addr_suggestions();
                }
            }
        }
        WM_COMMAND => {
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            let ctrl = HWND(lparam.0 as *mut _);
            if !ctrl.0.is_null() {
                if code == EN_CHANGE_CODE {
                    if let Ok(mut app) = cell.try_borrow_mut() {
                        if ctrl == app.addr_edit_hwnd && !app.addr_edit_syncing {
                            app.address_bar_text = app.read_addr_edit_text();
                            app.addr_user_filtered = true;
                            app.addr_sugg_idx = None;
                            app.refresh_addr_suggestions();
                            app.invalidate();
                        } else if ctrl == app.hist_edit_hwnd && !app.hist_edit_syncing {
                            app.hist_query = app.read_hist_edit_text();
                            app.scroll_y = 0;
                            app.invalidate();
                        }
                    }
                } else if code == EN_SETFOCUS_CODE {
                    if let Ok(mut app) = cell.try_borrow_mut() {
                        if ctrl == app.addr_edit_hwnd {
                            app.addr_focused = true;
                            app.refresh_addr_suggestions();
                            app.invalidate();
                        }
                    }
                } else if code == EN_KILLFOCUS_CODE {
                    if GetDlgCtrlID(ctrl) == IDC_ADDR_EDIT as i32 {
                        let _ = PostMessageW(hwnd, WM_ADDR_BAR_ACTION, WPARAM(6), LPARAM(0));
                    }
                }
            }
        }
        WM_ADDR_BAR_ACTION => {
            if let Ok(mut app) = cell.try_borrow_mut() {
                let focus_is_hist = !app.hist_edit_hwnd.0.is_null() && GetFocus() == app.hist_edit_hwnd;
                match wparam.0 {
                    0 if !focus_is_hist => app.submit_address_bar(false),
                    1 if !focus_is_hist => app.submit_address_bar(true),
                    2 => {
                        if focus_is_hist {
                            if !app.hist_query.is_empty() {
                                app.hist_query.clear();
                                app.set_hist_edit_text("");
                                app.scroll_y = 0;
                                app.invalidate();
                            } else {
                                let _ = SetFocus(hwnd);
                            }
                        } else {
                            app.unfocus_address_bar(true);
                        }
                    }
                    3 if !focus_is_hist => app.move_addr_suggestion_selection(1),
                    4 if !focus_is_hist => app.move_addr_suggestion_selection(-1),
                    5 if !focus_is_hist => {
                        if let Some(idx) = app.addr_sugg_idx {
                            if let Some(url) = app.addr_suggestions.get(idx).map(|e| e.url.clone()) {
                                app.history.remove_url(&url);
                                app.refresh_addr_suggestions();
                            }
                        }
                    }
                    6 => {
                        if app.addr_focused
                            && (app.addr_edit_hwnd.0.is_null() || GetFocus() != app.addr_edit_hwnd)
                        {
                            app.unfocus_address_bar(false);
                        }
                    }
                    _ => {}
                }
            } else {
                defer_reentrant_msg(hwnd, WM_ADDR_BAR_ACTION, wparam, lparam);
            }
            return LRESULT(0);
        }
        WM_HISTORY_POPUP_CMD => {
            if let Ok(mut app) = cell.try_borrow_mut() {
                match wparam.0 {
                    1 => {
                        let idx = (lparam.0 & 0xFFFF) as usize;
                        let new_tab = ((lparam.0 >> 16) & 1) != 0;
                        if let Some(url) = app.addr_suggestions.get(idx).map(|e| e.url.clone()) {
                            app.navigate_to_resolved_url(url, new_tab);
                        }
                    }
                    2 => {
                        let idx = lparam.0 as usize;
                        if let Some(url) = app.addr_suggestions.get(idx).map(|e| e.url.clone()) {
                            app.history.remove_url(&url);
                            app.refresh_addr_suggestions();
                        }
                    }
                    3 => {
                        app.open_history_page();
                    }
                    4 => {
                        app.history.clear();
                        app.refresh_addr_suggestions();
                    }
                    _ => {}
                }
            } else {
                defer_reentrant_msg(hwnd, WM_HISTORY_POPUP_CMD, wparam, lparam);
            }
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

/// Returns true iff `fg` is `target`, a child/descendant of `target`, or owned by `target` (walking up to 8 owner hops).
/// Keeps RustHub hotkeys active on docked apps and their modal dialogs while NEVER hijacking unrelated standalone
/// windows of the same PID (e.g., a second Notepad / VS Code / Terminal window).
fn is_window_owned_by_or_descendant_of(fg: HWND, target: HWND) -> bool {
    if fg.0.is_null() || target.0.is_null() {
        return false;
    }
    if fg == target {
        return true;
    }
    unsafe {
        if IsChild(target, fg).as_bool() {
            return true;
        }
        let root = GetAncestor(fg, GA_ROOT);
        if root == target {
            return true;
        }
        let root_owner = GetAncestor(fg, GA_ROOTOWNER);
        if root_owner == target {
            return true;
        }
        let mut cur = if !root.0.is_null() { root } else { fg };
        for _ in 0..8 {
            let Ok(owner) = GetWindow(cur, GW_OWNER) else {
                break;
            };
            if owner.0.is_null() || owner == cur {
                break;
            }
            if owner == target {
                return true;
            }
            cur = owner;
        }
    }
    false
}

fn same_catalog_web_url(a: &str, b: &str) -> bool {
    let norm = |s: &str| {
        let low = s.trim().trim_end_matches('/').to_ascii_lowercase();
        if crate::messenger::is_messenger_url(&low) {
            return "https://www.facebook.com/messages".to_string();
        }
        low.replace("://www.threads.net", "://www.threads.com")
            .replace("://threads.net", "://www.threads.com")
            .replace("://threads.com", "://www.threads.com")
            .replace("://youtube.com", "://www.youtube.com")
            .replace("://spotify.com", "://open.spotify.com")
    };
    let na = norm(a);
    !na.is_empty() && na == norm(b)
}

unsafe extern "system" fn addr_edit_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_KILLFOCUS => {
            if GetDlgCtrlID(hwnd) == IDC_ADDR_EDIT as i32 {
                if let Ok(parent) = GetParent(hwnd) {
                    if !parent.0.is_null() {
                        let _ = PostMessageW(parent, WM_ADDR_BAR_ACTION, WPARAM(6), LPARAM(0));
                    }
                }
            }
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let vk = wparam.0 as u16;
            let is_first_press = (lparam.0 & (1isize << 30)) == 0;
            if vk == VK_RETURN.0 {
                if is_first_press {
                    if let Ok(parent) = GetParent(hwnd) {
                        if !parent.0.is_null() {
                            let new_tab = (msg == WM_SYSKEYDOWN)
                                || (GetKeyState(0x12) < 0)
                                || (GetKeyState(0x11) < 0);
                            let _ = PostMessageW(
                                parent,
                                WM_ADDR_BAR_ACTION,
                                WPARAM(if new_tab { 1 } else { 0 }),
                                LPARAM(0),
                            );
                        }
                    }
                }
                return LRESULT(0);
            }
            if msg == WM_KEYDOWN && vk == VK_ESCAPE.0 {
                if is_first_press {
                    if let Ok(parent) = GetParent(hwnd) {
                        if !parent.0.is_null() {
                            let _ = PostMessageW(parent, WM_ADDR_BAR_ACTION, WPARAM(2), LPARAM(0));
                        }
                    }
                }
                return LRESULT(0);
            }
            if msg == WM_KEYDOWN && (vk == 0x28 || vk == 0x26) {
                if let Ok(parent) = GetParent(hwnd) {
                    if !parent.0.is_null() {
                        let action = if vk == 0x28 { 3usize } else { 4usize };
                        let _ = PostMessageW(parent, WM_ADDR_BAR_ACTION, WPARAM(action), LPARAM(0));
                    }
                }
                return LRESULT(0);
            }
            if msg == WM_KEYDOWN && vk == 0x2E && GetKeyState(0x10) < 0 {
                if is_first_press {
                    if let Ok(parent) = GetParent(hwnd) {
                        if !parent.0.is_null() {
                            let _ = PostMessageW(parent, WM_ADDR_BAR_ACTION, WPARAM(5), LPARAM(0));
                        }
                    }
                }
                return LRESULT(0);
            }
            if msg == WM_KEYDOWN
                && wparam.0 == ('A' as usize)
                && GetKeyState(0x11) < 0
                && GetKeyState(0x12) >= 0
                && GetKeyState(0x10) >= 0
            {
                let _ = SendMessageW(hwnd, EM_SETSEL_MSG, WPARAM(0), LPARAM(-1isize));
                return LRESULT(0);
            }
        }
        WM_CHAR | WM_SYSCHAR => {
            if msg == WM_SYSCHAR {
                if matches!(wparam.0, 0x0D | 0x0A) {
                    return LRESULT(0);
                }
            } else if matches!(wparam.0, 0x0D | 0x0A | 0x1B | 0x01) {
                return LRESULT(0);
            }
        }
        _ => {}
    }
    let orig = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
    if orig != 0 {
        let orig_fn: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
            std::mem::transmute(orig);
        CallWindowProcW(Some(orig_fn), hwnd, msg, wparam, lparam)
    } else {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

fn percent_encode_query(q: &str) -> String {
    let mut out = String::with_capacity(q.len() * 2);
    for &b in q.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push_str("%20"),
            _ => {
                const HEX: &[u8; 16] = b"0123456789ABCDEF";
                out.push('%');
                out.push(HEX[(b >> 4) as usize] as char);
                out.push(HEX[(b & 0x0F) as usize] as char);
            }
        }
    }
    out
}

fn is_valid_domain_host(host: &str) -> bool {
    if host.is_empty()
        || host.len() > 253
        || !host.contains('.')
        || host.starts_with('.')
        || host.ends_with('.')
        || host.contains("..")
        || host.contains('@')
    {
        return false;
    }
    let mut last_label = "";
    for label in host.split('.') {
        if label.is_empty()
            || label.len() > 63
            || label.starts_with('-')
            || label.ends_with('-')
            || !label
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-')
        {
            return false;
        }
        last_label = label;
    }
    (2..=12).contains(&last_label.len()) && last_label.chars().all(|c| c.is_ascii_alphabetic())
}

/// Resolves browser omnibox input into either a normalized `http://`/`https://` URL
/// or a safe Google Search URL (`https://www.google.com/search?q=...`).
/// Unknown or dangerous schemes (`javascript:`, `data:`, `file:`) always fall back to Google Search.
pub fn resolve_omnibox_input(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let google = |q: &str| -> String {
        format!("https://www.google.com/search?q={}", percent_encode_query(q.trim()))
    };
    if trimmed.starts_with("? ") {
        let q = trimmed[2..].trim();
        return if q.is_empty() { None } else { Some(google(q)) };
    }
    if trimmed.as_bytes().len() > 2 && trimmed.as_bytes()[..2].eq_ignore_ascii_case(b"g ") {
        let q = trimmed[2..].trim();
        return if q.is_empty() { None } else { Some(google(q)) };
    }
    if trimmed.chars().any(char::is_whitespace) {
        return Some(google(trimmed));
    }

    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        let rest = if lower.starts_with("https://") {
            &trimmed[8..]
        } else {
            &trimmed[7..]
        };
        let auth = rest.split(&['/', '?', '#'][..]).next().unwrap_or("");
        return if !auth.is_empty() {
            Some(trimmed.to_string())
        } else {
            Some(google(trimmed))
        };
    }

    let authority = trimmed.split(&['/', '?', '#'][..]).next().unwrap_or("");
    if let Some((left, right)) = authority.split_once(':') {
        // Reject explicit non-HTTP(S) schemes (javascript:, data:, file:, edge:, etc.) into Google Search,
        // while still accepting host:port (localhost:3000, 127.0.0.1:8080, example.com:8443).
        if right.is_empty() || right.parse::<u16>().ok().filter(|&p| p >= 1).is_none() {
            return Some(google(trimmed));
        }
        if left.eq_ignore_ascii_case("localhost") || left.parse::<std::net::Ipv4Addr>().is_ok() {
            return Some(format!("http://{trimmed}"));
        }
        if is_valid_domain_host(left) {
            return Some(format!("https://{trimmed}"));
        }
        return Some(google(trimmed));
    }

    if authority.eq_ignore_ascii_case("localhost")
        || authority.parse::<std::net::Ipv4Addr>().is_ok()
    {
        return Some(format!("http://{trimmed}"));
    }
    if is_valid_domain_host(authority) {
        return Some(format!("https://{trimmed}"));
    }
    Some(google(trimmed))
}

#[inline]
fn is_policy_game_mode_exempt(
    is_sleep_exempt: bool,
    should_protect_media: bool,
    is_audible: bool,
) -> bool {
    is_sleep_exempt || (should_protect_media && is_audible)
}

#[inline]
fn tab_exempt_from_game_mode(
    t: &TabInstance,
    global_never_with_media: bool,
    shared_wv2_audio_active: bool,
) -> bool {
    is_policy_game_mode_exempt(
        t.app.is_sleep_exempt(),
        t.app.should_protect_media(global_never_with_media),
        t.is_audible_for_sleep(shared_wv2_audio_active),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn omnibox_resolves_urls_local_hosts_and_google_searches_safely() {
        assert_eq!(resolve_omnibox_input("   "), None);
        assert_eq!(
            resolve_omnibox_input("https://github.com/rust-lang/rust"),
            Some("https://github.com/rust-lang/rust".to_string())
        );
        assert_eq!(
            resolve_omnibox_input("youtube.com/watch?v=dQw4w9WgXcQ"),
            Some("https://youtube.com/watch?v=dQw4w9WgXcQ".to_string())
        );
        assert_eq!(
            resolve_omnibox_input("localhost:3000/api"),
            Some("http://localhost:3000/api".to_string())
        );
        assert_eq!(
            resolve_omnibox_input("192.168.1.1:8080"),
            Some("http://192.168.1.1:8080".to_string())
        );
        assert_eq!(
            resolve_omnibox_input("tin tức công nghệ"),
            Some("https://www.google.com/search?q=tin%20t%E1%BB%A9c%20c%C3%B4ng%20ngh%E1%BB%87".to_string())
        );
        // Multi-byte UTF-8 leading characters must never panic on char boundary checks!
        assert_eq!(
            resolve_omnibox_input("ảnh đẹp"),
            Some("https://www.google.com/search?q=%E1%BA%A3nh%20%C4%91%E1%BA%B9p".to_string())
        );
        assert_eq!(
            resolve_omnibox_input("ở"),
            Some("https://www.google.com/search?q=%E1%BB%9F".to_string())
        );
        assert_eq!(
            resolve_omnibox_input("🔥rust"),
            Some("https://www.google.com/search?q=%F0%9F%94%A5rust".to_string())
        );
        assert_eq!(
            resolve_omnibox_input("g github.com"),
            Some("https://www.google.com/search?q=github.com".to_string())
        );
        assert_eq!(
            resolve_omnibox_input("? rust webview2"),
            Some("https://www.google.com/search?q=rust%20webview2".to_string())
        );
        // Dangerous/unknown schemes & decimal numbers must become safe Google Search queries!
        assert_eq!(
            resolve_omnibox_input("javascript:alert(1)"),
            Some("https://www.google.com/search?q=javascript%3Aalert%281%29".to_string())
        );
        assert_eq!(
            resolve_omnibox_input("file:///C:/Windows/System32"),
            Some("https://www.google.com/search?q=file%3A%2F%2F%2FC%3A%2FWindows%2FSystem32".to_string())
        );
        assert_eq!(
            resolve_omnibox_input("3.14"),
            Some("https://www.google.com/search?q=3.14".to_string())
        );
    }

    #[test]
    fn friendly_web_tab_label_does_not_mislabel_facebook_as_messenger() {
        let apps = vec![
            HubAppEntry {
                id: "web-messenger".into(),
                name: "Messenger".into(),
                web_url: "https://www.facebook.com/messages/".into(),
                category: "Social".into(),
                ..Default::default()
            },
            HubAppEntry {
                id: "web-facebook".into(),
                name: "Facebook".into(),
                web_url: "https://www.facebook.com/".into(),
                category: "Social".into(),
                ..Default::default()
            },
        ];
        assert_eq!(
            friendly_web_tab_label_and_category("https://www.facebook.com/reel/12345", &apps),
            ("Facebook".to_string(), "Social".to_string())
        );
        assert_eq!(
            friendly_web_tab_label_and_category("https://www.facebook.com/messages/t/999", &apps),
            ("Messenger".to_string(), "Social".to_string())
        );
        // Even if only web-messenger is configured (without web-facebook), regular Facebook URLs still label "Facebook"!
        assert_eq!(
            friendly_web_tab_label_and_category("https://www.facebook.com/photo/?fbid=1", &apps[..1]),
            ("Facebook".to_string(), "Social".to_string())
        );
        assert_eq!(
            friendly_web_tab_label_and_category("https://music.youtube.com/watch?v=abc", &apps),
            ("YouTube Music".to_string(), "Music".to_string())
        );
        assert_eq!(
            friendly_web_tab_label_and_category("https://vnexpress.net/tin-tuc", &apps),
            ("vnexpress.net".to_string(), "Web".to_string())
        );
        // Userinfo spoofing must NOT label an attacker host as YouTube!
        assert_eq!(
            friendly_web_tab_label_and_category("https://youtube.com:x@evil.com/", &apps),
            ("evil.com".to_string(), "Web".to_string())
        );
    }

    #[test]
    fn deferred_reentrant_queue_coalesces_without_spinning_and_preserves_pointers() {
        let mut q = VecDeque::new();
        // WM_DEFERRED_FOCUS_ACTIVE coalesces and upgrades mode (1 -> 2, never downgrades 2 -> 1!)
        for _ in 0..10 {
            enqueue_deferred_msg(&mut q, WM_FG_CHANGED, WPARAM(0), LPARAM(0));
            enqueue_deferred_msg(&mut q, WM_FAVICON_READY, WPARAM(0), LPARAM(0));
        }
        enqueue_deferred_msg(&mut q, WM_DEFERRED_FOCUS_ACTIVE, WPARAM(1), LPARAM(0));
        enqueue_deferred_msg(&mut q, WM_DEFERRED_FOCUS_ACTIVE, WPARAM(2), LPARAM(0));
        enqueue_deferred_msg(&mut q, WM_DEFERRED_FOCUS_ACTIVE, WPARAM(1), LPARAM(0));
        assert_eq!(q.len(), 3);
        let focus_entry = q.iter().find(|(m, _, _)| *m == WM_DEFERRED_FOCUS_ACTIVE).unwrap();
        assert_eq!(focus_entry.1.0, 2);

        // WM_SYNC_PROCESS_EFFICIENCY merges trim_bg_now=1 via bitwise OR (never downgrades 1 -> 0!)
        enqueue_deferred_msg(&mut q, WM_SYNC_PROCESS_EFFICIENCY, WPARAM(0), LPARAM(0));
        enqueue_deferred_msg(&mut q, WM_SYNC_PROCESS_EFFICIENCY, WPARAM(1), LPARAM(0));
        enqueue_deferred_msg(&mut q, WM_SYNC_PROCESS_EFFICIENCY, WPARAM(0), LPARAM(0));
        let eff_entries: Vec<_> = q.iter().filter(|(m, _, _)| *m == WM_SYNC_PROCESS_EFFICIENCY).collect();
        assert_eq!(eff_entries.len(), 1);
        assert_eq!(eff_entries[0].1.0, 1);

        // Pointer-bearing messages are NEVER dropped even when queue is full of non-pointer events
        for i in 0..80 {
            enqueue_deferred_msg(&mut q, WM_WEBVIEW_TAB_STATE, WPARAM(i), LPARAM(0));
        }
        assert_eq!(q.len(), 64);
        enqueue_deferred_msg(&mut q, WM_LAUNCH_RESULT, WPARAM(0), LPARAM(0x1234));
        enqueue_deferred_msg(&mut q, WM_AUDIO_SNAPSHOT, WPARAM(0), LPARAM(0x5678));
        assert_eq!(q.len(), 66);
    }

    #[test]
    fn game_mode_respects_sleep_and_media_exception_rules() {
        let never = crate::config::HubAppEntry {
            sleep_policy: "Never".to_string(),
            ..Default::default()
        };
        let after_idle = crate::config::HubAppEntry {
            sleep_policy: "AfterIdle".to_string(),
            ..Default::default()
        };
        let when_silent = crate::config::HubAppEntry {
            sleep_policy: "WhenSilent".to_string(),
            ..Default::default()
        };
        let auto = crate::config::HubAppEntry {
            sleep_policy: "Auto".to_string(),
            ..Default::default()
        };

        // Never ("Không ngủ"): always exempt in Game Mode regardless of audio or global setting.
        assert!(is_policy_game_mode_exempt(
            never.is_sleep_exempt(),
            never.should_protect_media(false),
            false
        ));
        assert!(is_policy_game_mode_exempt(
            never.is_sleep_exempt(),
            never.should_protect_media(true),
            false
        ));

        // AfterIdle ("Vẫn ngủ kể cả đang phát"): never exempt even if audible + global media guard enabled.
        assert!(!is_policy_game_mode_exempt(
            after_idle.is_sleep_exempt(),
            after_idle.should_protect_media(true),
            true
        ));

        // WhenSilent: follows global sleep_never_with_media toggle — exempt only when enabled & actively audible.
        assert!(is_policy_game_mode_exempt(
            when_silent.is_sleep_exempt(),
            when_silent.should_protect_media(true),
            true
        ));
        assert!(!is_policy_game_mode_exempt(
            when_silent.is_sleep_exempt(),
            when_silent.should_protect_media(true),
            false
        ));
        assert!(!is_policy_game_mode_exempt(
            when_silent.is_sleep_exempt(),
            when_silent.should_protect_media(false),
            true
        ));

        // Auto: follows global sleep_never_with_media toggle when audible.
        assert!(is_policy_game_mode_exempt(
            auto.is_sleep_exempt(),
            auto.should_protect_media(true),
            true
        ));
        assert!(!is_policy_game_mode_exempt(
            auto.is_sleep_exempt(),
            auto.should_protect_media(true),
            false
        ));
        assert!(!is_policy_game_mode_exempt(
            auto.is_sleep_exempt(),
            auto.should_protect_media(false),
            true
        ));
    }
}
