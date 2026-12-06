use crate::audio;
use crate::config::{HubAppEntry, HubConfig};
use crate::d2d::{
    pt_in_rect, AppCardVisual, CatalogCardVisual, D2dTheme, HubLayoutRects, HubRenderState,
    Renderer, TabVisualItem,
};
use crate::dialogs;
use crate::dock::{enum_attachable_windows, LaunchResultMsg, TabInstance, TabState, WM_LAUNCH_RESULT};
use crate::pip::{WM_PIP_CLOSE, WM_PIP_CROP, WM_PIP_MUTE, WM_PIP_RETURN, WM_PIP_SYNC};
use crate::preview::{FloatingTooltip, TabPreviewPopup};
use crate::store::{
    self, CatalogAppItem, GitHubReleaseInfo, UpdateCheckResult,
};
use crate::sys::{
    apply_dwm_dark_chrome, ensure_hub_job_object, format_ram_mb, kill_process_tree_filtered,
    monitor_dpi_scale_for_point, monitor_full_rect_for_window, monitor_work_area_for_point,
    monitor_work_area_for_window, rect_visible_on_any_monitor, refresh_notification_area,
    resolve_shortcut_or_exe, send_media_next, send_media_play_pause, send_media_prev, to_wide,
    trim_self_memory, wait_pid_exit, window_dpi_scale, ProcessTreeMap, DWMWCP_ROUND,
};
use crate::tray::{
    show_tray_context_menu, TrayHost, CMD_TRAY_EXIT, CMD_TRAY_MEDIA_NEXT, CMD_TRAY_MEDIA_PLAY,
    CMD_TRAY_MEDIA_PREV, CMD_TRAY_MUTE_AUDIO, CMD_TRAY_OPEN_HUB, CMD_TRAY_SETTINGS, WM_TRAY_ICON,
};
use crate::webview::{
    SharedWebEngine, WebTabSlot, WM_WEBVIEW_BROWSER_EXITED, WM_WEBVIEW_ENV_READY,
    WM_WEBVIEW_FULLSCREEN, WM_WEBVIEW_SB_RESULT, WM_WEBVIEW_TAB_READY, WM_WEBVIEW_TAB_SUSPEND_DONE,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, ClientToScreen, CreateSolidBrush, EndPaint, GetMonitorInfoW, InvalidateRect,
    MonitorFromRect, MonitorFromWindow, ScreenToClient, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    PAINTSTRUCT,
};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, RegisterHotKey, ReleaseCapture, SetCapture, TrackMouseEvent, UnregisterHotKey,
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_SHIFT, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect,
    GetForegroundWindow, GetLastActivePopup, GetMessageW, GetWindowLongPtrW, GetWindowPlacement,
    GetWindowRect,
    IsHungAppWindow, IsIconic, IsWindow, IsWindowVisible, IsZoomed, KillTimer, LoadCursorW,
    PostMessageW, PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SendMessageW,
    SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPlacement, SetWindowPos, ShowWindow,
    TranslateMessage, CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, EVENT_SYSTEM_FOREGROUND, GWLP_USERDATA,
    GWL_STYLE, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT, HTRIGHT, HTTOP,
    HTTOPLEFT, HTTOPRIGHT, IDC_ARROW, MINMAXINFO, MSG, NCCALCSIZE_PARAMS, SC_MAXIMIZE, SC_MINIMIZE,
    SC_RESTORE, SWP_FRAMECHANGED, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_MAXIMIZE,
    SW_RESTORE, SW_SHOW, SW_SHOWMAXIMIZED, WINDOWPLACEMENT, WINDOWPOS, WINEVENT_OUTOFCONTEXT,
    WM_ACTIVATE, WM_CAPTURECHANGED, WM_CLOSE, WM_COPYDATA, WM_DESTROY, WM_DPICHANGED, WM_DROPFILES,
    WM_ERASEBKGND, WM_EXITSIZEMOVE, WM_GETMINMAXINFO, WM_HOTKEY, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCCALCSIZE, WM_NCHITTEST,
    WM_PAINT, WM_RBUTTONUP, WM_SETICON, WM_SIZE, WM_SYSCOMMAND, WM_TIMER, WM_USER,
    WM_WINDOWPOSCHANGED, WM_WINDOWPOSCHANGING, WNDCLASSEXW, WS_CLIPCHILDREN, WS_CLIPSIBLINGS,
    WS_MAXIMIZE, WS_OVERLAPPEDWINDOW, WS_POPUP, WS_VISIBLE,
};

pub const HUB_CLASS_NAME: &str = "RustHubMainWindowV6";
const RESIZE_BORDER: i32 = 6;
const MIN_WIN_W: i32 = 860;
const MIN_WIN_H: i32 = 560;

const TIMER_HEALTH: usize = 1;
const TIMER_TRIM: usize = 2;
const TIMER_PREVIEW: usize = 3;
const WM_STORE_EVENT: u32 = WM_USER + 230;
const WM_FG_CHANGED: u32 = WM_USER + 231;
const WM_RUN_MODAL: u32 = WM_USER + 232;

static TASKBAR_CREATED_MSG: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

#[derive(Debug, Clone)]
enum PendingModal {
    OpenSettings,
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
const HK_PIP: i32 = 105;
const HK_WEB_BACK: i32 = 106;
const HK_WEB_FWD: i32 = 107;
const HK_WEB_RELOAD: i32 = 108;
const HK_TAB_BASE: i32 = 110;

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
    if !GLOBAL_HUB_HWND.0.is_null() {
        let _ = PostMessageW(GLOBAL_HUB_HWND, WM_FG_CHANGED, WPARAM(0), LPARAM(0));
    }
}

pub struct HubApp {
    pub hwnd: HWND,
    pub config: HubConfig,
    pub tabs: Vec<TabInstance>,
    pub active_tab: Option<usize>,
    pub web_engine: SharedWebEngine,
    pub tray: Option<TrayHost>,
    pub preview: TabPreviewPopup,
    pub tooltip: FloatingTooltip,
    pub preview_pending_tab: Option<usize>,
    pub renderer: Option<Renderer>,
    pub layout: HubLayoutRects,
    pending_modal: Option<PendingModal>,
    modal_open: bool,

    // HTML5 WebView2 Fullscreen state
    is_web_fullscreen: bool,
    fs_slot_id: Option<u32>,
    pre_fs_style: isize,
    pre_fs_wp: WINDOWPLACEMENT,

    // Dashboard & Discover state
    pub page_index: usize, // 0 = My Apps, 1 = Discover
    pub discover_filter: String,
    pub scroll_y: i32,
    pub banner_notice: String,
    pub is_checking_updates: bool,
    pub catalog_all: Vec<CatalogAppItem>,
    pub update_results: HashMap<String, UpdateCheckResult>,
    pub busy_status: HashMap<String, String>,

    // Hover & drag UI state
    pub tracking_mouse: bool,
    pub hover_home: bool,
    pub hover_new_tab: bool,
    pub hover_tab: Option<usize>,
    pub hover_tab_close: Option<usize>,
    pub hover_tab_audio: Option<usize>,
    pub hover_right_btn: Option<usize>,
    pub hover_seg: Option<usize>,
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
    pub health_tick_count: u32,

    // Worker events
    tx: Sender<StoreEvent>,
    rx: Receiver<StoreEvent>,

    // System hooks & teardown
    fg_hook: HWINEVENTHOOK,
    hotkeys_active: bool,
    web_hotkeys_active: bool,
    force_exit: bool,
    torn_down: bool,
    health_timer_on: bool,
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
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
                lpfnWndProc: Some(hub_wnd_proc),
                hInstance: hinst.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                hbrBackground: CreateSolidBrush(windows::Win32::Foundation::COLORREF(0x001B_1818)),
                lpszClassName: PCWSTR(cls_w.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassExW(&wc);

            let mut w = config.window_width.max(MIN_WIN_W);
            let mut h = config.window_height.max(MIN_WIN_H);
            let saved_valid = config.window_x != i32::MIN
                && config.window_y != i32::MIN
                && !(config.window_x == -1 && config.window_y == -1)
                && rect_visible_on_any_monitor(RECT {
                    left: config.window_x,
                    top: config.window_y,
                    right: config.window_x + w,
                    bottom: config.window_y + h,
                });
            let (x, y) = if saved_valid {
                (config.window_x, config.window_y)
            } else {
                // Scale first-launch DIP size to monitor DPI and clamp to primary work area (clean on both 4K@200% and 1366x768!)
                let scale = monitor_dpi_scale_for_point(0, 0);
                let wa = monitor_work_area_for_point(0, 0);
                let wa_w = (wa.right - wa.left).max(640);
                let wa_h = (wa.bottom - wa.top).max(480);
                w = ((w as f32 * scale).round() as i32).min(wa_w);
                h = ((h as f32 * scale).round() as i32).min(wa_h);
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
            let icon = tray.icon();
            if !icon.0.is_null() {
                let _ = SendMessageW(hwnd, WM_SETICON, WPARAM(0), LPARAM(icon.0 as isize));
                let _ = SendMessageW(hwnd, WM_SETICON, WPARAM(1), LPARAM(icon.0 as isize));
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
                web_engine,
                tray: Some(tray),
                preview: TabPreviewPopup::new(),
                tooltip: FloatingTooltip::new(),
                preview_pending_tab: None,
                renderer: None,
                layout: HubLayoutRects::default(),
                pending_modal: None,
                modal_open: false,
                is_web_fullscreen: false,
                fs_slot_id: None,
                pre_fs_style: 0,
                pre_fs_wp: WINDOWPLACEMENT::default(),
                page_index: 0,
                discover_filter: "All".into(),
                scroll_y: 0,
                banner_notice: String::new(),
                is_checking_updates: false,
                catalog_all: store::get_curated_catalog(),
                update_results: HashMap::new(),
                busy_status: HashMap::new(),
                tracking_mouse: false,
                hover_home: false,
                hover_new_tab: false,
                hover_tab: None,
                hover_tab_close: None,
                hover_tab_audio: None,
                hover_right_btn: None,
                hover_seg: None,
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
                health_tick_count: 0,
                tx,
                rx,
                fg_hook,
                hotkeys_active: false,
                web_hotkeys_active: false,
                force_exit: false,
                torn_down: false,
                health_timer_on: false,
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
                let mut a = app.borrow_mut();
                a.refresh_ram_text();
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

    fn tab_bar_phys_h(&self) -> i32 {
        if self.is_web_fullscreen {
            0
        } else {
            ((D2dTheme::TAB_BAR_H as f32) * self.dpi_scale()).round() as i32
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

    fn content_client_rect(&self) -> RECT {
        let (w, h) = self.client_size();
        if self.is_web_fullscreen {
            return RECT {
                left: 0,
                top: 0,
                right: w.max(1),
                bottom: h.max(1),
            };
        }
        let bar_h = self.tab_bar_phys_h();
        let pad = if self.is_maximized() { 0 } else { 2 };
        RECT {
            left: pad,
            top: bar_h,
            right: (w - pad).max(pad + 1),
            bottom: (h - pad).max(bar_h + 1),
        }
    }

    fn set_web_fullscreen(&mut self, slot_id: Option<u32>, enter: bool, notify_dom: bool) {
        // If this fullscreen toggle came from a floating PiP WebView2 tab, toggle fullscreen on the PiP window itself
        // instead of hijacking the main Hub window!
        if let Some(sid) = slot_id {
            if let Some(ti) = self.tabs.iter().position(|t| t.web_slot_id() == Some(sid)) {
                if self.tabs[ti].is_in_pip() {
                    if let Some(ref pip) = self.tabs[ti].pip {
                        pip.set_fullscreen(enter);
                    }
                    let cc = self.content_client_rect();
                    let cs = self.content_screen_rect();
                    self.tabs[ti].sync_bounds_only(cc, cs);
                    return;
                }
            }
        }

        if enter {
            // Only the currently active non-PiP tab may put a visible, unminimized Hub window into fullscreen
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
            self.hide_tab_preview();
            self.tooltip.hide();
            unsafe {
                self.pre_fs_style = GetWindowLongPtrW(self.hwnd, GWL_STYLE);
                let mut wp = WINDOWPLACEMENT {
                    length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                    ..Default::default()
                };
                let _ = GetWindowPlacement(self.hwnd, &mut wp);
                self.pre_fs_wp = wp;
                let mon = monitor_full_rect_for_window(self.hwnd);
                self.is_web_fullscreen = true;
                self.fs_slot_id = slot_id.or(active_sid);
                // Keep WS_VISIBLE so SetWindowLongPtrW never triggers a DWM hide/show flash!
                let fs_style =
                    (WS_POPUP.0 | WS_VISIBLE.0 | WS_CLIPCHILDREN.0 | WS_CLIPSIBLINGS.0) as isize;
                SetWindowLongPtrW(self.hwnd, GWL_STYLE, fs_style);
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND::default(),
                    mon.left,
                    mon.top,
                    (mon.right - mon.left).max(1),
                    (mon.bottom - mon.top).max(1),
                    SWP_NOZORDER | SWP_FRAMECHANGED,
                );
            }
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
            self.hide_tab_preview();
            self.tooltip.hide();
            unsafe {
                let base_style = if self.pre_fs_style != 0 {
                    self.pre_fs_style
                } else {
                    (WS_OVERLAPPEDWINDOW.0 | WS_CLIPCHILDREN.0 | WS_CLIPSIBLINGS.0) as isize
                };
                // Strip WS_MAXIMIZE before SetWindowPlacement so Windows restores rcNormalPosition + maximize state cleanly!
                let restore_style = base_style & !(WS_MAXIMIZE.0 as isize);
                SetWindowLongPtrW(self.hwnd, GWL_STYLE, restore_style);
                if self.pre_fs_wp.length == std::mem::size_of::<WINDOWPLACEMENT>() as u32 {
                    let mut wp = self.pre_fs_wp;
                    // Never un-hide a tray-hidden window if Chromium fires ContainsFullScreenElementChanged(false) while hidden!
                    if !IsWindowVisible(self.hwnd).as_bool() {
                        wp.showCmd = SW_HIDE.0 as u32;
                    }
                    let _ = SetWindowPlacement(self.hwnd, &wp);
                }
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND::default(),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
                );
            }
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
        self.hide_tab_preview();
        self.tooltip.hide();
        self.pending_modal = Some(action);
        unsafe {
            let _ = PostMessageW(self.hwnd, WM_RUN_MODAL, WPARAM(0), LPARAM(0));
        }
    }

    fn suspend_all_hotkeys(&mut self) {
        if !self.hotkeys_active && !self.web_hotkeys_active {
            return;
        }
        self.hotkeys_active = false;
        self.web_hotkeys_active = false;
        unsafe {
            for id in [
                HK_NEW_TAB,
                HK_CLOSE_TAB,
                HK_NEXT_TAB,
                HK_PREV_TAB,
                HK_DETACH,
                HK_PIP,
                HK_WEB_BACK,
                HK_WEB_FWD,
                HK_WEB_RELOAD,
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

    fn update_health_timer(&mut self) {
        let need = !self.tabs.is_empty();
        if need && !self.health_timer_on {
            unsafe {
                let _ = SetTimer(self.hwnd, TIMER_HEALTH, 1600, None);
            }
            self.health_timer_on = true;
        } else if !need && self.health_timer_on {
            unsafe {
                self.hide_tab_preview();
        let _ = KillTimer(self.hwnd, TIMER_HEALTH);
            }
            self.health_timer_on = false;
        }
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
            if self.discover_filter != "All"
                && !item.category.eq_ignore_ascii_case(&self.discover_filter)
            {
                continue;
            }
            let installed = self.config.apps.iter().find(|a| {
                a.id.eq_ignore_ascii_case(&item.id)
                    || (!item.git_hub_repo.is_empty()
                        && a.git_hub_repo.eq_ignore_ascii_case(&item.git_hub_repo)
                        && (item.asset_pattern.is_empty()
                            || a.asset_pattern.eq_ignore_ascii_case(&item.asset_pattern)))
                    || (!item.web_url.is_empty()
                        && a.web_url.eq_ignore_ascii_case(&item.web_url))
            });
            let (is_inst, inst_ver, upd_ver, busy) = if let Some(a) = installed {
                let installed_ok = a.exists_or_web();
                let u = if installed_ok {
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
                (installed_ok, self.cached_installed_version(a), u, b)
            } else {
                let b = self.busy_status.get(&item.id).cloned().unwrap_or_default();
                (false, String::new(), String::new(), b)
            };
            out.push(CatalogCardVisual {
                item: item.clone(),
                is_installed: is_inst,
                installed_ver: inst_ver,
                update_ver: upd_ver,
                busy_text: busy,
            });
        }
        out
    }

    fn build_app_cards(&self) -> Vec<AppCardVisual> {
        let mut out = Vec::new();
        for app in &self.config.apps {
            let tab = self.tabs.iter().find(|t| t.app.id == app.id);
            let exists = app.exists_or_web();
            let (status_label, is_live, is_sleeping) = if let Some(t) = tab {
                match t.state {
                    TabState::Embedded if t.is_in_pip() => ("Đang nổi PiP".into(), true, false),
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
                ("WebView2 gộp".into(), false, false)
            } else if app.sleep_policy.eq_ignore_ascii_case("Never") {
                ("Sẵn sàng · Giữ nền".into(), false, false)
            } else {
                (format!("Sẵn sàng · Ngủ {}p", app.sleep_after_minutes), false, false)
            };

            let upd_ver = if exists {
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
                is_web: t.is_web(),
                state: Some(t.state),
                is_sleeping: t.is_sleeping,
                is_in_pip: t.is_in_pip(),
                has_active_audio: t.has_active_audio,
                is_audio_muted: t.is_audio_muted,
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

        let mut ov_title: Option<String> = None;
        let mut ov_sub: Option<String> = None;
        let mut ov_retry = false;
        if let Some(idx) = self.active_tab {
            if let Some(t) = self.tabs.get(idx) {
                if t.is_in_pip() {
                    ov_title = Some(format!("{} đang hiển thị ở chế độ Picture-in-Picture", t.app.name));
                    ov_sub = Some("Bấm nút Trả về (↙) hoặc nhấp đúp thanh tiêu đề PiP để đưa về tab này (nút × sẽ đóng tab).".into());
                } else {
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
        }

        let mut state = HubRenderState {
            width: w,
            height: h,
            is_maximized: self.is_maximized(),
            active_tab_idx: self.active_tab,
            tabs: &tab_vis,
            hover_home: self.hover_home,
            hover_new_tab: self.hover_new_tab,
            hover_tab: self.hover_tab,
            hover_tab_close: self.hover_tab_close,
            hover_tab_audio: self.hover_tab_audio,
            hover_right_btn: self.hover_right_btn,
            page_index: self.page_index,
            discover_filter: &self.discover_filter,
            scroll_y: self.scroll_y,
            banner_notice: &self.banner_notice,
            is_checking_updates: self.is_checking_updates,
            app_cards: &app_cards,
            catalog_cards: &cat_cards,
            hover_seg: self.hover_seg,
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
        if let Some(idx) = self.tabs.iter().position(|t| t.app.id == entry.id) {
            if self.tabs[idx].is_in_pip() {
                let cc = self.content_client_rect();
                let cs = self.content_screen_rect();
                let vis = self.is_hub_visible_and_unminimized();
                self.tabs[idx].exit_pip(cc, cs, vis);
            }
            self.select_tab(Some(idx));
            if self.tabs[idx].state != TabState::Embedded && self.tabs[idx].state != TabState::Launching {
                let cc = self.content_client_rect();
                let cs = self.content_screen_rect();
                let vis = self.is_hub_visible_and_unminimized();
                let share = self.config.share_child_webview2_data;
                self.tabs[idx].launch_or_attach(self.hwnd, cc, cs, vis, share, &self.web_engine);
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
        self.update_health_timer();
        self.invalidate();
    }

    pub fn select_tab(&mut self, index: Option<usize>) {
        self.select_tab_internal(index, true);
    }

    fn select_tab_internal(&mut self, index: Option<usize>, focus_now: bool) {
        if self.is_web_fullscreen && index != self.active_tab {
            self.set_web_fullscreen(None, false, true);
        }
        if let Some(idx) = index {
            if idx >= self.tabs.len() {
                return;
            }
            // Clicking a tab that's currently in PiP pulls it back into the main Hub viewport
            if self.tabs[idx].is_in_pip() {
                let cc = self.content_client_rect();
                let cs = self.content_screen_rect();
                let vis = self.is_hub_visible_and_unminimized();
                self.tabs[idx].exit_pip(cc, cs, vis);
            }
        }
        self.active_tab = index;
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
                self.focus_active_child();
            }
        } else {
            self.refresh_ram_text();
        }
        self.sync_hotkeys_for_foreground();
        self.invalidate();
    }

    fn focus_active_child(&mut self) {
        let vis = self.is_hub_visible_and_unminimized();
        if let Some(idx) = self.active_tab {
            if idx < self.tabs.len() {
                if self.tabs[idx].is_web() && vis {
                    // Ensure Hub HWND is foreground before MoveFocus so switching from a native docked app focuses WebView2 cleanly!
                    unsafe {
                        let _ = SetForegroundWindow(self.hwnd);
                    }
                }
                self.tabs[idx].focus_child(vis);
            }
        }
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
        if self.is_web_fullscreen && self.active_tab == Some(idx) {
            self.set_web_fullscreen(None, false, true);
        }
        let mut tab = self.tabs.remove(idx);
        tab.close_child(immediate_kill);

        let next = if self.tabs.is_empty() {
            None
        } else if let Some(cur) = self.active_tab {
            if cur == idx {
                // Pick nearest remaining non-PiP tab (or Home) so closing a tab NEVER destroys unrelated floating PiP windows!
                (idx..self.tabs.len())
                    .chain((0..idx).rev())
                    .find(|&i| !self.tabs[i].is_in_pip())
            } else if cur > idx {
                Some(cur - 1)
            } else {
                Some(cur)
            }
        } else {
            None
        };
        self.select_tab(next);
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

    pub fn toggle_pip_for_tab(&mut self, idx: usize) {
        if idx >= self.tabs.len() {
            return;
        }
        let cc = self.content_client_rect();
        let cs = self.content_screen_rect();
        let vis = self.is_hub_visible_and_unminimized();
        if self.tabs[idx].is_in_pip() {
            self.tabs[idx].exit_pip(cc, cs, vis);
            self.select_tab(Some(idx));
            return;
        }
        if self.tabs[idx].state != TabState::Embedded {
            return;
        }
        if self.tabs[idx].enter_pip(self.hwnd, cc, cs, vis) {
            if self.active_tab == Some(idx) {
                // Switch main Hub viewport to another non-PiP tab or Home
                let next = (0..self.tabs.len()).find(|&i| i != idx && !self.tabs[i].is_in_pip());
                self.select_tab(next);
            } else {
                self.invalidate();
            }
        }
    }

    pub fn sync_all_tabs_visibility_and_bounds(&mut self) {
        let cc = self.content_client_rect();
        let cs = self.content_screen_rect();
        let vis = self.is_hub_visible_and_unminimized();
        for t in &mut self.tabs {
            t.sync_visibility_and_bounds(cc, cs, vis);
        }
    }

    pub fn sync_active_tab_bounds(&mut self) {
        let cc = self.content_client_rect();
        let cs = self.content_screen_rect();
        for t in &mut self.tabs {
            if t.is_active && !t.is_in_pip() {
                t.sync_bounds_only(cc, cs);
            }
        }
    }

    /// Lockstep pre-commit sync during WM_WINDOWPOSCHANGING so owned native children
    /// move on the exact same DWM compositor frame with 0-pixel trailing lag (0 IPC on pure WebView2 moves).
    pub fn sync_active_for_outer_rect(&mut self, outer: RECT) {
        // When maximized, WM_NCCALCSIZE clips the invisible WS_THICKFRAME overhang (-8..-16px) to rcWork!
        let eff = if self.is_maximized() && !self.is_web_fullscreen {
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
        let bar_h = self.tab_bar_phys_h();
        let pad = if self.is_maximized() || self.is_web_fullscreen { 0 } else { 2 };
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
            if t.is_active && !t.is_in_pip() {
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
        for i in 0..7 {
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
            self.open_or_focus_app(&entry);
        }
        self.invalidate();
    }

    // --- Manual GitHub Update Checker & Installer ---

    fn run_manual_update_check(&mut self) {
        if self.is_checking_updates {
            return;
        }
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
                    || (!item.web_url.is_empty() && a.web_url.eq_ignore_ascii_case(&item.web_url))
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
                    self.version_cache.borrow_mut().clear();
                    self.busy_status.remove(&key);
                    match installed_exe {
                        Ok(exe) => {
                            if let Some(id) = app_id {
                                if let Some(a) = self.config.apps.iter_mut().find(|x| x.id == id) {
                                    a.executable_path = exe;
                                    a.installed_version = version.clone();
                                    self.banner_notice =
                                        format!("Đã cập nhật {} lên v{} thành công.", a.name, version);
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

    fn on_health_tick(&mut self) {
        self.health_tick_count = self.health_tick_count.wrapping_add(1);
        let cc = self.content_client_rect();
        let cs = self.content_screen_rect();
        let vis = self.is_hub_visible_and_unminimized();

        // Only scan WASAPI & capture OS process tree if at least one non-sleeping native tab exists!
        let has_live_native = self
            .tabs
            .iter()
            .any(|t| !t.is_web() && t.state == TabState::Embedded && !t.is_sleeping && t.child_pid != 0);
        let audio_snap = if has_live_native {
            audio::scan_sessions_by_pid()
        } else {
            HashMap::new()
        };
        let proc_map = if has_live_native && !audio_snap.is_empty() {
            Some(ProcessTreeMap::capture())
        } else {
            None
        };

        let mut changed = false;
        let mut newly_audio_idx: Option<usize> = None;

        let allow_auto_sleep = !self.modal_open;
        for (i, t) in self.tabs.iter_mut().enumerate() {
            if t.poll_health(cc, cs, vis) {
                changed = true;
            }
            let (ac, started) = t.update_audio_and_sleep(&audio_snap, proc_map.as_ref(), allow_auto_sleep);
            if ac {
                changed = true;
            }
            if started {
                newly_audio_idx = Some(i);
            }
        }

        if self.config.auto_mute_other_audio {
            if let Some(winner) = newly_audio_idx {
                for (i, t) in self.tabs.iter_mut().enumerate() {
                    if i != winner && t.has_active_audio && !t.is_audio_muted {
                        t.set_muted(true);
                        changed = true;
                    }
                }
            }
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

    fn focused_pip_tab_idx(&self) -> Option<usize> {
        let fg = unsafe { GetForegroundWindow() };
        if fg.0.is_null() {
            return None;
        }
        let fg_pid = crate::sys::get_window_pid(fg);
        for (i, t) in self.tabs.iter().enumerate() {
            if let Some(ref p) = t.pip {
                if p.hwnd() == fg
                    || (!t.child_hwnd.0.is_null() && t.child_hwnd == fg)
                    || (t.child_pid != 0 && fg_pid == t.child_pid)
                {
                    return Some(i);
                }
            }
        }
        None
    }

    fn is_hub_or_child_foreground(&self) -> bool {
        let fg = unsafe { GetForegroundWindow() };
        if fg.0.is_null() {
            return false;
        }
        if fg == self.hwnd {
            return true;
        }
        let fg_pid = crate::sys::get_window_pid(fg);
        for t in &self.tabs {
            if t.state == TabState::Detached {
                continue;
            }
            if !t.child_hwnd.0.is_null() && t.child_hwnd == fg {
                return true;
            }
            if let Some(ref p) = t.pip {
                if p.hwnd() == fg {
                    return true;
                }
            }
            if t.child_pid != 0 && fg_pid == t.child_pid {
                return true;
            }
        }
        false
    }

    fn sync_hotkeys_for_foreground(&mut self) {
        let want = self.is_hub_or_child_foreground();
        let target_tab = self.focused_pip_tab_idx().or(self.active_tab);
        let want_web = want
            && target_tab
                .and_then(|i| self.tabs.get(i))
                .map(|t| t.is_web())
                .unwrap_or(false);

        if want != self.hotkeys_active {
            self.hotkeys_active = want;
            unsafe {
                if want {
                    let _ = RegisterHotKey(self.hwnd, HK_NEW_TAB, MOD_CONTROL, 'T' as u32);
                    let _ = RegisterHotKey(self.hwnd, HK_CLOSE_TAB, MOD_CONTROL, 'W' as u32);
                    let _ = RegisterHotKey(self.hwnd, HK_NEXT_TAB, MOD_CONTROL, 0x09); // VK_TAB
                    let _ = RegisterHotKey(
                        self.hwnd,
                        HK_PREV_TAB,
                        HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_SHIFT.0),
                        0x09,
                    );
                    let _ = RegisterHotKey(
                        self.hwnd,
                        HK_DETACH,
                        HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_SHIFT.0),
                        'D' as u32,
                    );
                    let _ = RegisterHotKey(
                        self.hwnd,
                        HK_PIP,
                        HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_SHIFT.0),
                        'P' as u32,
                    );
                    for n in 1..=9 {
                        let _ = RegisterHotKey(self.hwnd, HK_TAB_BASE + n, MOD_CONTROL, ('0' as u32) + (n as u32));
                    }
                } else {
                    for id in [
                        HK_NEW_TAB,
                        HK_CLOSE_TAB,
                        HK_NEXT_TAB,
                        HK_PREV_TAB,
                        HK_DETACH,
                        HK_PIP,
                    ] {
                        let _ = UnregisterHotKey(self.hwnd, id);
                    }
                    for n in 1..=9 {
                        let _ = UnregisterHotKey(self.hwnd, HK_TAB_BASE + n);
                    }
                }
            }
        }

        // Only bind Alt+Left / Alt+Right / Ctrl+R when a WebView2 tab is active -> native apps keep their own Ctrl+R / Alt+Arrows!
        if want_web != self.web_hotkeys_active {
            self.web_hotkeys_active = want_web;
            unsafe {
                if want_web {
                    let _ = RegisterHotKey(self.hwnd, HK_WEB_BACK, MOD_ALT, 0x25); // VK_LEFT
                    let _ = RegisterHotKey(self.hwnd, HK_WEB_FWD, MOD_ALT, 0x27); // VK_RIGHT
                    let _ = RegisterHotKey(self.hwnd, HK_WEB_RELOAD, MOD_CONTROL, 'R' as u32);
                } else {
                    for id in [HK_WEB_BACK, HK_WEB_FWD, HK_WEB_RELOAD] {
                        let _ = UnregisterHotKey(self.hwnd, id);
                    }
                }
            }
        }
    }

    fn handle_hotkey(&mut self, id: i32) {
        let pip_idx = self.focused_pip_tab_idx();
        let target_idx = pip_idx.or(self.active_tab);
        match id {
            HK_NEW_TAB => {
                if pip_idx.is_some() {
                    self.restore_from_tray();
                }
                self.select_tab(None);
            }
            HK_CLOSE_TAB => {
                if let Some(i) = target_idx {
                    self.close_tab_at(i, false);
                }
            }
            HK_NEXT_TAB => {
                if !self.tabs.is_empty() {
                    if pip_idx.is_some() {
                        self.restore_from_tray();
                    }
                    // Skip tabs currently floating in PiP so Ctrl+Tab never tears down an active PiP window!
                    let start = self.active_tab.map(|i| i + 1).unwrap_or(0);
                    let next = (start..self.tabs.len()).find(|&i| !self.tabs[i].is_in_pip());
                    self.select_tab(next);
                }
            }
            HK_PREV_TAB => {
                if !self.tabs.is_empty() {
                    if pip_idx.is_some() {
                        self.restore_from_tray();
                    }
                    let prev = match self.active_tab {
                        None => (0..self.tabs.len()).rev().find(|&i| !self.tabs[i].is_in_pip()),
                        Some(i) => (0..i).rev().find(|&j| !self.tabs[j].is_in_pip()),
                    };
                    self.select_tab(prev);
                }
            }
            HK_DETACH => {
                if let Some(i) = target_idx {
                    if i < self.tabs.len() {
                        if self.tabs[i].is_web() {
                            // For WebView2 tabs in PiP, safely return to main Hub viewport instead of detaching
                            if self.tabs[i].is_in_pip() {
                                self.toggle_pip_for_tab(i);
                            }
                        } else {
                            self.tabs[i].detach(true);
                            self.invalidate();
                        }
                    }
                }
            }
            HK_PIP => {
                if let Some(i) = target_idx {
                    if pip_idx.is_some() && i < self.tabs.len() && self.tabs[i].is_in_pip() {
                        // Surface Hub from tray when returning a PiP window via Ctrl+Shift+P!
                        self.restore_from_tray();
                    }
                    self.toggle_pip_for_tab(i);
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
            x if x >= HK_TAB_BASE + 1 && x <= HK_TAB_BASE + 9 => {
                let idx = (x - HK_TAB_BASE - 1) as usize;
                if idx < self.tabs.len() {
                    if pip_idx.is_some() {
                        self.restore_from_tray();
                    }
                    self.select_tab(Some(idx));
                }
            }
            _ => {}
        }
    }

    // --- System Tray ---

    fn restore_from_tray(&mut self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, if self.is_maximized() { SW_SHOWMAXIMIZED } else { SW_RESTORE });
            let _ = ShowWindow(self.hwnd, SW_SHOW);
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
        if let Some(idx) = self.active_tab {
            if let Some(t) = self.tabs.get_mut(idx) {
                t.wake_now();
            }
        }
        self.sync_all_tabs_visibility_and_bounds();
        if let Some(idx) = self.active_tab {
            if let Some(t) = self.tabs.get_mut(idx) {
                t.focus_child(true);
            }
        }
        self.sync_hotkeys_for_foreground();
        self.invalidate();
    }

    fn hide_to_tray(&mut self) {
        // Exit HTML5 fullscreen cleanly BEFORE hiding so Chromium's fullscreen exit callback never pops the window back!
        if self.is_web_fullscreen {
            self.set_web_fullscreen(None, false, true);
        }
        self.hide_tab_preview();
        self.tooltip.hide();
        if let Some(ref mut r) = self.renderer {
            r.release_backbuffer();
        }
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        self.sync_all_tabs_visibility_and_bounds(); // keeps PiP tabs visible!
        self.sync_hotkeys_for_foreground();
        self.schedule_trim();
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
        let (sub, src_hwnd) = if tab.is_sleeping {
            ("Đang ngủ đông · 0% CPU".to_string(), None)
        } else if tab.is_web() {
            (
                if tab.has_active_audio {
                    "WebView2 gộp · Đang phát âm thanh".into()
                } else {
                    "WebView2 gộp · Đang chạy nền".into()
                },
                None,
            )
        } else if tab.state == TabState::Embedded && tab.is_child_alive() {
            let ram = format_ram_mb(tab.working_set_bytes());
            (format!("Đang chạy · {ram}"), Some(tab.child_hwnd))
        } else {
            (tab.status_message.clone(), None)
        };
        self.preview
            .show_for_tab(idx, pt.x, pt.y, &title, &sub, src_hwnd);
    }

    fn save_window_placement(&mut self) {
        if self.is_web_fullscreen {
            let r = self.pre_fs_wp.rcNormalPosition;
            if (r.right - r.left) >= MIN_WIN_W && (r.bottom - r.top) >= MIN_WIN_H {
                self.config.window_maximized = self.pre_fs_wp.showCmd == SW_SHOWMAXIMIZED.0 as u32;
                self.config.window_x = r.left;
                self.config.window_y = r.top;
                self.config.window_width = r.right - r.left;
                self.config.window_height = r.bottom - r.top;
                self.config.save();
            }
            return;
        }
        unsafe {
            let mut wp = WINDOWPLACEMENT {
                length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            if GetWindowPlacement(self.hwnd, &mut wp).is_ok() {
                self.config.window_maximized = self.is_maximized();
                let r = wp.rcNormalPosition;
                if (r.right - r.left) >= MIN_WIN_W && (r.bottom - r.top) >= MIN_WIN_H {
                    self.config.window_x = r.left;
                    self.config.window_y = r.top;
                    self.config.window_width = r.right - r.left;
                    self.config.window_height = r.bottom - r.top;
                }
                self.config.save();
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
        let _ = KillTimer(self.hwnd, TIMER_HEALTH);
            let _ = KillTimer(self.hwnd, TIMER_TRIM);
        }
        if self.hotkeys_active || self.web_hotkeys_active {
            self.hotkeys_active = false;
            self.web_hotkeys_active = false;
            unsafe {
                for id in [
                    HK_NEW_TAB,
                    HK_CLOSE_TAB,
                    HK_NEXT_TAB,
                    HK_PREV_TAB,
                    HK_DETACH,
                    HK_PIP,
                    HK_WEB_BACK,
                    HK_WEB_FWD,
                    HK_WEB_RELOAD,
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
            new_tab: bool,
            tab: Option<usize>,
            tab_close: Option<usize>,
            tab_audio: Option<usize>,
            right_btn: Option<usize>,
            seg: Option<usize>,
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
            new_tab: s.hover_new_tab,
            tab: s.hover_tab,
            tab_close: s.hover_tab_close,
            tab_audio: s.hover_tab_audio,
            right_btn: s.hover_right_btn,
            seg: s.hover_seg,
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

        self.hover_home = pt_in_rect(lo.home_rect, x, y);
        self.hover_new_tab = pt_in_rect(lo.new_tab_rect, x, y);
        self.hover_tab = None;
        self.hover_tab_close = None;
        self.hover_tab_audio = None;
        self.hover_right_btn = None;
        self.hover_seg = None;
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

        let active_is_web = self
            .active_tab
            .and_then(|i| self.tabs.get(i))
            .map(|t| t.is_web())
            .unwrap_or(false);
        for i in 0..7 {
            if pt_in_rect(lo.right_btn_rects[i], x, y) {
                self.hover_right_btn = Some(i);
                tip = match i {
                    0 => Some("Picture-in-Picture (Ctrl+Shift+P)".into()),
                    1 => Some(
                        if active_is_web {
                            "Quay lại trang trước (Alt+←)"
                        } else {
                            "Tách thành cửa sổ riêng (Ctrl+Shift+D)"
                        }
                        .into(),
                    ),
                    2 => Some(
                        if active_is_web {
                            "Tải lại trang (Ctrl+R)"
                        } else {
                            "Gắn lại cửa sổ"
                        }
                        .into(),
                    ),
                    3 => Some("Cài đặt RustHub".into()),
                    _ => None,
                };
                break;
            }
        }

        if self.active_tab.is_none() && y >= D2dTheme::TAB_BAR_H {
            if pt_in_rect(lo.seg_my_apps, x, y) {
                self.hover_seg = Some(0);
            } else if pt_in_rect(lo.seg_discover, x, y) {
                self.hover_seg = Some(1);
            }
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
                y: self.tab_bar_phys_h() + 4,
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

        if pt_in_rect(lo.home_rect, x, y) {
            self.select_tab(None);
            return;
        }
        if pt_in_rect(lo.new_tab_rect, x, y) {
            self.select_tab(None);
            return;
        }

        // Right utility & caption buttons
        for i in 0..7 {
            if pt_in_rect(lo.right_btn_rects[i], x, y) {
                match i {
                    0 => {
                        if let Some(ti) = self.active_tab {
                            self.toggle_pip_for_tab(ti);
                        }
                    }
                    1 => {
                        if let Some(ti) = self.active_tab {
                            if self.tabs[ti].is_web() {
                                if let Some(ref s) = self.tabs[ti].web_slot {
                                    WebTabSlot::go_back_rc(s);
                                }
                            } else {
                                self.tabs[ti].detach(true);
                                self.invalidate();
                            }
                        }
                    }
                    2 => {
                        if let Some(ti) = self.active_tab {
                            if ti < self.tabs.len() {
                                if self.tabs[ti].is_web() {
                                    self.reload_web_tab(ti);
                                } else {
                                    let cc = self.content_client_rect();
                                    let cs = self.content_screen_rect();
                                    let vis = self.is_hub_visible_and_unminimized();
                                    let share = self.config.share_child_webview2_data;
                                    self.tabs[ti].launch_or_attach(self.hwnd, cc, cs, vis, share, &self.web_engine);
                                    self.invalidate();
                                }
                            }
                        }
                    }
                    3 => self.schedule_modal(PendingModal::OpenSettings),
                    4 => unsafe {
                        // Post WM_SYSCOMMAND asynchronously so WM_LBUTTONDOWN drops its RefCell borrow before WM_SIZE/WM_ACTIVATE!
                        let _ = PostMessageW(
                            self.hwnd,
                            WM_SYSCOMMAND,
                            WPARAM(SC_MINIMIZE as usize),
                            LPARAM(0),
                        );
                    },
                    5 => unsafe {
                        let sc = if self.is_maximized() { SC_RESTORE } else { SC_MAXIMIZE };
                        let _ = PostMessageW(self.hwnd, WM_SYSCOMMAND, WPARAM(sc as usize), LPARAM(0));
                    },
                    6 => unsafe {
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
                if let Some(t) = self.tabs.get_mut(i) {
                    t.toggle_mute();
                }
                self.invalidate();
                return;
            }
            if pt_in_rect(lo.tab_rects[i], x, y) {
                self.drag_tab_idx = Some(i);
                self.drag_start_x = x;
                self.is_dragging_tab = false;
                // Visually switch tab immediately WITHOUT stealing focus/capture during drag;
                // focus transfers cleanly to the active tab on WM_LBUTTONUP!
                self.select_tab_internal(Some(i), false);
                unsafe {
                    let _ = SetCapture(self.hwnd);
                }
                return;
            }
        }

        // Empty top bar space -> handled natively by WM_NCHITTEST HTCAPTION (zero RefCell lock during drag!)
        if y < D2dTheme::TAB_BAR_H {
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

        // Home / Discover Dashboard clicks
        if pt_in_rect(lo.seg_my_apps, x, y) {
            self.page_index = 0;
            self.scroll_y = 0;
            self.invalidate();
            return;
        }
        if pt_in_rect(lo.seg_discover, x, y) {
            self.page_index = 1;
            self.scroll_y = 0;
            self.invalidate();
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
/// - Async events (`WM_LAUNCH_RESULT`, `WM_WEBVIEW_*`, `WM_STORE_EVENT`, `WM_PIP_*`) never dropped
/// - Global hotkeys cleanly suspended while modal is open (never hijacks other apps!)
/// - Owned native child windows temporarily disabled so they cannot bury the modal dialog
fn execute_modal_unborrowed(cell: &RefCell<HubApp>, action: PendingModal) {
    {
        let mut app = cell.borrow_mut();
        if app.modal_open {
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
            | PendingModal::AddApp
            | PendingModal::EditApp(_)
            | PendingModal::AttachWindow
            | PendingModal::InstallGitHub
    );
    let (hub_hwnd, child_hwnds): (HWND, Vec<HWND>) = {
        let app = cell.borrow();
        let kids = if is_dialog {
            // CRITICAL: NEVER call synchronous EnableWindow() on kernel-suspended (sleeping), hung, or floating PiP windows!
            app.tabs
                .iter()
                .filter(|t| {
                    !t.is_web()
                        && !t.is_sleeping
                        && !t.is_in_pip()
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
            let saved = dialogs::show_settings_dialog(hub_hwnd, &mut cfg_copy);
            if saved {
                let mut app = cell.borrow_mut();
                app.config.close_to_tray = cfg_copy.close_to_tray;
                app.config.close_children_on_quit = cfg_copy.close_children_on_quit;
                app.config.auto_mute_other_audio = cfg_copy.auto_mute_other_audio;
                app.config.cap_background_cpu = cfg_copy.cap_background_cpu;
                app.config.share_child_webview2_data = cfg_copy.share_child_webview2_data;
                app.config.web_adblock_enabled = cfg_copy.web_adblock_enabled;
                app.config.web_sponsorblock_enabled = cfg_copy.web_sponsorblock_enabled;
                app.config.web_optimize_media = cfg_copy.web_optimize_media;
                app.config.yt_codec_mode = cfg_copy.yt_codec_mode;
                app.config.save();
                app.web_engine.update_options(&app.config);
                let web_opt = app.web_engine.current_options();
                let cap = app.config.cap_background_cpu;
                let close_kids = app.config.close_children_on_quit;
                for t in &mut app.tabs {
                    t.set_cap_bg_cpu_enabled(cap);
                    t.set_close_children_on_quit(close_kids);
                    if let Some(ref slot) = t.web_slot {
                        WebTabSlot::apply_live_options_rc(slot, &web_opt);
                    }
                }
                app.invalidate();
            }
        }
        PendingModal::AddApp => {
            if let Some(new_app) = dialogs::show_app_editor_dialog(hub_hwnd, None) {
                let mut app = cell.borrow_mut();
                app.version_cache.borrow_mut().clear();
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
                    app.version_cache.borrow_mut().clear();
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
                        let was_running = app.tabs[ti].state == TabState::Embedded
                            || app.tabs[ti].state == TabState::Launching;
                        if mode_changed || exe_changed {
                            // Tear down previous runtime BEFORE switching mode/exe so zero HWND or WebView2 leaks!
                            app.tabs[ti].close_child(false);
                            app.tabs[ti].app = updated;
                            if was_running {
                                relaunch_idx = Some(ti);
                            }
                        } else {
                            app.tabs[ti].app = updated;
                            if url_changed {
                                // Wake suspended WebView2 BEFORE calling Navigate so is_sleeping/is_suspended never desync!
                                app.tabs[ti].wake_now();
                                let new_url = app.tabs[ti].app.web_url.clone();
                                if let Some(ref slot) = app.tabs[ti].web_slot {
                                    WebTabSlot::navigate_rc(slot, &new_url);
                                }
                            }
                        }
                    }
                    app.config.save();
                    if let Some(ti) = relaunch_idx {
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
                app.focus_active_child();
                app.sync_hotkeys_for_foreground();
                app.update_health_timer();
                app.invalidate();
            }
        }
        PendingModal::InstallGitHub => {
            if let Some(repo) = dialogs::show_github_install_dialog(hub_hwnd) {
                cell.borrow_mut().install_custom_github_repo(&repo);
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
            cell.borrow_mut().modal_open = false;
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
                    .map(|t| (t.is_in_pip(), t.is_audio_muted, t.is_sleeping, t.is_web()))
            };
            if let Some((in_pip, muted, sleeping, is_web)) = snap {
                let items = [
                    (1, if in_pip { "Đưa khỏi Picture-in-Picture" } else { "Picture-in-Picture (nổi góc)" }, true),
                    (2, if muted { "Bật tiếng tab này" } else { "Tắt tiếng tab này" }, true),
                    (3, if sleeping { "Đánh thức tab ngay" } else { "Ngủ tab (0% CPU · nén RAM)" }, !in_pip),
                    (0, "", false),
                    (4, if is_web { "Tải lại trang" } else { "Tách thành cửa sổ riêng" }, true),
                    (5, "Đóng tab & tiến trình", true),
                ];
                let cmd = dialogs::show_popup_menu(hub_hwnd, &items, None);
                let mut app = cell.borrow_mut();
                app.modal_open = false;
                if let Some(i) = app.tabs.iter().position(|t| t.uid == tab_uid) {
                    match cmd {
                        1 => app.toggle_pip_for_tab(i),
                        2 => {
                            app.tabs[i].toggle_mute();
                            app.invalidate();
                        }
                        3 => {
                            if sleeping {
                                app.tabs[i].wake_now();
                            } else {
                                if app.active_tab == Some(i) {
                                    app.select_tab(None);
                                }
                                app.tabs[i].sleep_now();
                            }
                            app.invalidate();
                        }
                        4 => {
                            if is_web {
                                app.reload_web_tab(i);
                            } else {
                                app.tabs[i].detach(true);
                                app.invalidate();
                            }
                        }
                        5 => app.close_tab_at(i, false),
                        _ => {}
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
                let items = [
                    (1, "Mở ứng dụng", entry.exists_or_web()),
                    (2, "Chỉnh sửa cấu hình...", true),
                    (3, "Cập nhật từ GitHub", !entry.git_hub_repo.is_empty()),
                    (0, "", false),
                    (4, "Xóa khỏi danh sách", true),
                ];
                let cmd = dialogs::show_popup_menu(hub_hwnd, &items, None);
                cell.borrow_mut().modal_open = false;
                match cmd {
                    1 => cell.borrow_mut().open_or_focus_app(&entry),
                    2 => cell.borrow_mut().schedule_modal(PendingModal::EditApp(entry.id.clone())),
                    3 => cell.borrow_mut().update_single_app(&entry.id),
                    4 => {
                        let mut app = cell.borrow_mut();
                        if let Some(ti) = app.tabs.iter().position(|t| t.app.id == entry.id) {
                            app.close_tab_at(ti, false);
                        }
                        let before = app.config.apps.len();
                        app.config.apps.retain(|a| a.id != entry.id);
                        if app.config.apps.len() != before {
                            app.version_cache.borrow_mut().clear();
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
            cell.borrow_mut().modal_open = false;
            match cmd {
                CMD_TRAY_MEDIA_PLAY => send_media_play_pause(),
                CMD_TRAY_MEDIA_NEXT => send_media_next(),
                CMD_TRAY_MEDIA_PREV => send_media_prev(),
                CMD_TRAY_MUTE_AUDIO => {
                    let mut app = cell.borrow_mut();
                    if let Some(uid) = audio_tab_uid {
                        if let Some(t) = app.tabs.iter_mut().find(|t| t.uid == uid) {
                            t.toggle_mute();
                            app.invalidate();
                        }
                    }
                }
                CMD_TRAY_OPEN_HUB => cell.borrow_mut().restore_from_tray(),
                CMD_TRAY_SETTINGS => {
                    let mut app = cell.borrow_mut();
                    app.restore_from_tray();
                    app.schedule_modal(PendingModal::OpenSettings);
                }
                CMD_TRAY_EXIT => {
                    let mut app = cell.borrow_mut();
                    app.force_exit = true;
                    app.save_window_placement();
                    app.teardown();
                    unsafe {
                        let _ = DestroyWindow(app.hwnd);
                    }
                }
                _ => {}
            }
        }
    }

    if is_dialog {
        let sleeping_hwnds: Vec<HWND> = cell
            .try_borrow()
            .map(|app| {
                app.tabs
                    .iter()
                    .filter(|t| !t.is_web() && t.is_sleeping && !t.child_hwnd.0.is_null())
                    .map(|t| t.child_hwnd)
                    .collect()
            })
            .unwrap_or_default();
        unsafe {
            for &ch in &child_hwnds {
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
            let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(mon, &mut mi).as_bool() {
                params.rgrc[0] = mi.rcWork;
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
    let cell = &*(ptr as *const RefCell<HubApp>);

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
            let scale = window_dpi_scale(hwnd);
            let wa = monitor_work_area_for_window(hwnd);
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
            if let Ok(mut app) = cell.try_borrow_mut() {
                app.sync_all_tabs_visibility_and_bounds();
                app.invalidate();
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
            if !IsZoomed(hwnd).as_bool() {
                let l = x <= border;
                let r = x >= w - border;
                let t = y <= border;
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
                if !app.is_web_fullscreen {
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
            if (wp.flags.0 & SWP_NOMOVE.0) == 0 || (wp.flags.0 & SWP_NOSIZE.0) == 0 {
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
                app.sync_all_tabs_visibility_and_bounds();
                app.invalidate();
            }
            return res;
        }
        WM_WINDOWPOSCHANGED => {
            let wp_flags = (*(lparam.0 as *const WINDOWPOS)).flags.0;
            let res = DefWindowProcW(hwnd, msg, wparam, lparam);
            // WM_SIZE already synced on resize; only sync active tab on pure moves (zero duplicate IPC & never touches PiP!)
            if (wp_flags & SWP_NOSIZE.0) != 0 && (wp_flags & SWP_NOMOVE.0) == 0 {
                if let Ok(mut app) = cell.try_borrow_mut() {
                    app.sync_active_tab_bounds();
                }
            }
            return res;
        }
        WM_EXITSIZEMOVE => {
            let res = DefWindowProcW(hwnd, msg, wparam, lparam);
            if let Ok(mut app) = cell.try_borrow_mut() {
                app.sync_active_tab_bounds();
            }
            return res;
        }
        WM_ACTIVATE | WM_FG_CHANGED => {
            if let Ok(mut app) = cell.try_borrow_mut() {
                if (msg == WM_ACTIVATE && (wparam.0 & 0xFFFF) == 0)
                    || (msg == WM_FG_CHANGED && !app.is_hub_or_child_foreground())
                {
                    // Dismiss TopMost tooltip & tab preview immediately on Alt+Tab / focus loss
                    app.hide_tab_preview();
                    app.tooltip.hide();
                }
                let act = (wparam.0 & 0xFFFF) as u32;
                let minimized = ((wparam.0 >> 16) & 0xFFFF) != 0;
                if msg == WM_ACTIVATE
                    && act != 0
                    && !minimized
                    && !app.modal_open
                    && app.is_hub_visible_and_unminimized()
                {
                    if let Some(idx) = app.active_tab {
                        if let Some(t) = app.tabs.get_mut(idx) {
                            // Restore keyboard focus to WebView2 tabs on any activation, AND to native docked tabs on Alt+Tab/taskbar (WA_ACTIVE == 1)
                            if t.is_web() || act == 1 {
                                t.focus_child(true);
                            }
                        }
                    }
                }
                if !app.modal_open {
                    app.sync_hotkeys_for_foreground();
                }
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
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
                app.hover_new_tab = false;
                app.hover_tab = None;
                app.hover_tab_close = None;
                app.hover_tab_audio = None;
                app.hover_right_btn = None;
                app.hover_seg = None;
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
            if let Ok(mut app) = cell.try_borrow_mut() {
                let was_tab_click = app.drag_tab_idx.is_some();
                if was_tab_click {
                    let _ = ReleaseCapture();
                }
                app.drag_tab_idx = None;
                app.is_dragging_tab = false;
                if was_tab_click && !app.modal_open {
                    app.focus_active_child();
                }
            }
            return LRESULT(0);
        }
        WM_CAPTURECHANGED => {
            if let Ok(mut app) = cell.try_borrow_mut() {
                app.drag_tab_idx = None;
                app.is_dragging_tab = false;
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
                    !app.is_web_fullscreen && app.is_caption_drag_area(x, y)
                })
                .unwrap_or(false);
            if is_empty_caption {
                let is_max = IsZoomed(hwnd).as_bool();
                let _ = ShowWindow(hwnd, if is_max { SW_RESTORE } else { SW_MAXIMIZE });
                return LRESULT(0);
            }
        }
        WM_MBUTTONDOWN => {
            let px = (lparam.0 & 0xFFFF) as i16 as i32;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            if let Ok(mut app) = cell.try_borrow_mut() {
                let (x, y) = app.phys_to_dip(px, py);
                if let Some(i) = app.layout.tab_rects.iter().position(|&r| pt_in_rect(r, x, y)) {
                    app.close_tab_at(i, false);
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
            let next = cell.try_borrow_mut().ok().and_then(|mut a| a.pending_modal.take());
            if let Some(action) = next {
                execute_modal_unborrowed(cell, action);
            }
            return LRESULT(0);
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as i32;
            if let Ok(mut app) = cell.try_borrow_mut() {
                if app.active_tab.is_none() {
                    let (_, h) = app.client_size_dip();
                    let max_scroll = (app.layout.total_content_height - h).max(0);
                    app.scroll_y = (app.scroll_y - delta / 3).clamp(0, max_scroll);
                    app.invalidate();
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
                    app.schedule_modal(PendingModal::ShowTrayMenu);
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
                let ready_uid = msg_box.tab_uid;
                if let Some(t) = app.tabs.iter_mut().find(|t| t.uid == ready_uid) {
                    t.handle_launch_result(*msg_box, cc, cs, vis);
                    if t.is_active && vis && !modal_open && hub_fg {
                        t.focus_child(true);
                    }
                }
                app.invalidate();
            } else {
                // Re-post if HubApp is momentarily borrowed during a COM STA pump so launch results are NEVER lost!
                if PostMessageW(hwnd, WM_LAUNCH_RESULT, wparam, lparam).is_err() {
                    let _ = Box::from_raw(lparam.0 as *mut LaunchResultMsg);
                }
            }
            return LRESULT(0);
        }
        WM_WEBVIEW_ENV_READY => {
            if let Ok(mut app) = cell.try_borrow_mut() {
                app.web_engine.flush_pending();
                app.sync_all_tabs_visibility_and_bounds();
                app.invalidate();
            } else {
                let _ = PostMessageW(hwnd, WM_WEBVIEW_ENV_READY, wparam, lparam);
            }
            return LRESULT(0);
        }
        WM_WEBVIEW_TAB_READY => {
            let ready_sid = wparam.0 as u32;
            if let Ok(mut app) = cell.try_borrow_mut() {
                app.sync_all_tabs_visibility_and_bounds();
                // If a WebView2 tab crashed while in PiP, exit the blank PiP frame so Error + Retry UI is accessible in Hub!
                let crashed_pip: Vec<usize> = app
                    .tabs
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| t.is_web() && t.is_in_pip() && t.state == TabState::Error)
                    .map(|(i, _)| i)
                    .collect();
                if !crashed_pip.is_empty() {
                    let cc = app.content_client_rect();
                    let cs = app.content_screen_rect();
                    let vis = app.is_hub_visible_and_unminimized();
                    for ci in crashed_pip {
                        app.tabs[ci].exit_pip(cc, cs, vis);
                    }
                }
                // Only transfer keyboard focus when the READY event came from the active tab AND Hub is foreground!
                if !app.modal_open
                    && app.is_hub_visible_and_unminimized()
                    && app.is_hub_or_child_foreground()
                {
                    if let Some(idx) = app.active_tab {
                        if let Some(t) = app.tabs.get_mut(idx) {
                            if t.is_web()
                                && t.state == TabState::Embedded
                                && !t.is_sleeping
                                && (ready_sid == 0 || t.web_slot_id() == Some(ready_sid))
                            {
                                t.focus_child(true);
                            }
                        }
                    }
                }
                app.invalidate();
            } else {
                let _ = PostMessageW(hwnd, WM_WEBVIEW_TAB_READY, wparam, lparam);
            }
            return LRESULT(0);
        }
        WM_WEBVIEW_TAB_SUSPEND_DONE => {
            let sid = wparam.0 as u32;
            let ok = lparam.0 != 0;
            if let Ok(mut app) = cell.try_borrow_mut() {
                if let Some(t) = app.tabs.iter_mut().find(|t| t.web_slot_id() == Some(sid)) {
                    let prev = t.is_sleeping;
                    t.is_sleeping = ok && t.web_slot.as_ref().map(|s| s.borrow().is_suspended()).unwrap_or(false);
                    if t.is_sleeping {
                        t.has_active_audio = false;
                    }
                    if t.is_sleeping != prev {
                        app.invalidate();
                    }
                }
            } else {
                let _ = PostMessageW(hwnd, WM_WEBVIEW_TAB_SUSPEND_DONE, wparam, lparam);
            }
            return LRESULT(0);
        }
        WM_WEBVIEW_BROWSER_EXITED => {
            if let Ok(mut app) = cell.try_borrow_mut() {
                app.web_engine.reset_dead_environment();
                let cc = app.content_client_rect();
                let cs = app.content_screen_rect();
                let vis = app.is_hub_visible_and_unminimized();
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
                            }
                            WebTabSlot::apply_bounds_and_visibility_rc(&slot);
                        }
                        if t.is_in_pip() {
                            t.exit_pip(cc, cs, vis);
                        }
                    }
                }
                app.sync_all_tabs_visibility_and_bounds();
                app.invalidate();
            } else {
                let _ = PostMessageW(hwnd, WM_WEBVIEW_BROWSER_EXITED, wparam, lparam);
            }
            return LRESULT(0);
        }
        WM_WEBVIEW_FULLSCREEN => {
            let sid = wparam.0 as u32;
            let enter = lparam.0 != 0;
            if let Ok(mut app) = cell.try_borrow_mut() {
                app.set_web_fullscreen(if sid != 0 { Some(sid) } else { None }, enter, false);
            } else {
                let _ = PostMessageW(hwnd, WM_WEBVIEW_FULLSCREEN, wparam, lparam);
            }
            return LRESULT(0);
        }
        WM_WEBVIEW_SB_RESULT => {
            if let Ok(app) = cell.try_borrow() {
                for (tab_id, json) in app.web_engine.take_pending_sb_messages() {
                    if let Some(tab) = app.tabs.iter().find(|t| t.app.id == tab_id) {
                        if let Some(ref slot) = tab.web_slot {
                            WebTabSlot::post_json_message_rc(slot, &json);
                        }
                    }
                }
            } else {
                let _ = PostMessageW(hwnd, WM_WEBVIEW_SB_RESULT, wparam, lparam);
            }
            return LRESULT(0);
        }
        WM_STORE_EVENT => {
            if let Ok(mut app) = cell.try_borrow_mut() {
                app.drain_store_events();
            } else {
                let _ = PostMessageW(hwnd, WM_STORE_EVENT, wparam, lparam);
            }
            return LRESULT(0);
        }
        WM_PIP_SYNC => {
            let pip_hwnd = HWND(wparam.0 as *mut _);
            if let Ok(mut app) = cell.try_borrow_mut() {
                let cc = app.content_client_rect();
                let cs = app.content_screen_rect();
                if let Some(t) = app
                    .tabs
                    .iter_mut()
                    .find(|t| t.pip.as_ref().map(|p| p.hwnd()) == Some(pip_hwnd))
                {
                    t.sync_bounds_only(cc, cs);
                }
            }
            return LRESULT(0);
        }
        WM_PIP_RETURN => {
            let pip_hwnd = HWND(wparam.0 as *mut _);
            if let Ok(mut app) = cell.try_borrow_mut() {
                if app.modal_open {
                    app.restore_from_tray();
                } else if let Some(i) = app
                    .tabs
                    .iter()
                    .position(|t| t.pip.as_ref().map(|p| p.hwnd()) == Some(pip_hwnd))
                {
                    app.restore_from_tray();
                    app.select_tab(Some(i));
                }
            }
            return LRESULT(0);
        }
        WM_PIP_CLOSE => {
            let pip_hwnd = HWND(wparam.0 as *mut _);
            if let Ok(mut app) = cell.try_borrow_mut() {
                if app.modal_open {
                    app.restore_from_tray();
                } else if let Some(i) = app
                    .tabs
                    .iter()
                    .position(|t| t.pip.as_ref().map(|p| p.hwnd()) == Some(pip_hwnd))
                {
                    app.close_tab_at(i, false);
                }
            }
            return LRESULT(0);
        }
        WM_PIP_MUTE => {
            let pip_hwnd = HWND(wparam.0 as *mut _);
            if let Ok(mut app) = cell.try_borrow_mut() {
                if let Some(t) = app
                    .tabs
                    .iter_mut()
                    .find(|t| t.pip.as_ref().map(|p| p.hwnd()) == Some(pip_hwnd))
                {
                    t.toggle_mute();
                    app.invalidate();
                }
            }
            return LRESULT(0);
        }
        WM_PIP_CROP => {
            let pip_hwnd = HWND(wparam.0 as *mut _);
            if let Ok(mut app) = cell.try_borrow_mut() {
                let cc = app.content_client_rect();
                let cs = app.content_screen_rect();
                if let Some(t) = app
                    .tabs
                    .iter_mut()
                    .find(|t| t.pip.as_ref().map(|p| p.hwnd()) == Some(pip_hwnd))
                {
                    t.toggle_pip_crop(cc, cs);
                }
            }
            return LRESULT(0);
        }
        WM_COPYDATA => {
            let cds = &*(lparam.0 as *const COPYDATASTRUCT);
            if let Ok(mut app) = cell.try_borrow_mut() {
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
        WM_CLOSE => {
            if let Ok(mut app) = cell.try_borrow_mut() {
                app.save_window_placement();
                if !app.force_exit && app.config.close_to_tray {
                    app.hide_to_tray();
                    return LRESULT(0);
                }
                app.teardown();
                let _ = DestroyWindow(hwnd);
            } else {
                // Re-post WM_CLOSE if HubApp is momentarily borrowed so teardown & close_to_tray are NEVER skipped!
                let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            return LRESULT(0);
        }
        WM_DESTROY => {
            if let Ok(mut app) = cell.try_borrow_mut() {
                app.teardown();
            }
            PostQuitMessage(0);
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}
