use crate::adblock;
use crate::config::HubConfig;
use crate::favicon;
use crate::messenger;
use crate::sponsorblock;
use crate::sys::{get_process_tree_working_set_bytes, to_wide};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2AddScriptToExecuteOnDocumentCreatedCompletedHandler,
    ICoreWebView2ContainsFullScreenElementChangedEventHandler,
    ICoreWebView2ContentLoadingEventHandler, ICoreWebView2Controller,
    ICoreWebView2CreateCoreWebView2ControllerCompletedHandler,
    ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler,
    ICoreWebView2DOMContentLoadedEventHandler,
    ICoreWebView2DocumentTitleChangedEventHandler, ICoreWebView2Environment,
    ICoreWebView2Environment13, ICoreWebView2EnvironmentOptions,
    ICoreWebView2FaviconChangedEventHandler, ICoreWebView2FrameInfo2,
    ICoreWebView2GetProcessExtendedInfosCompletedHandler,
    ICoreWebView2IsDocumentPlayingAudioChangedEventHandler, ICoreWebView2IsMutedChangedEventHandler,
    ICoreWebView2NavigationCompletedEventHandler, ICoreWebView2NavigationStartingEventHandler,
    ICoreWebView2NewWindowRequestedEventHandler, ICoreWebView2Notification,
    ICoreWebView2PermissionRequestedEventArgs3,
    ICoreWebView2PermissionRequestedEventHandler, ICoreWebView2ProcessFailedEventHandler,
    ICoreWebView2Profile3, ICoreWebView2Settings3,
    ICoreWebView2Settings5, ICoreWebView2Settings6, ICoreWebView2SourceChangedEventHandler,
    ICoreWebView2WebMessageReceivedEventHandler, ICoreWebView2WebResourceRequestedEventHandler,
    ICoreWebView2_13, ICoreWebView2_15, ICoreWebView2_19, ICoreWebView2_2, ICoreWebView2_20,
    ICoreWebView2_24, ICoreWebView2_3, ICoreWebView2_8, COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG,
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC, COREWEBVIEW2_PERMISSION_KIND,
    COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY, COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ,
    COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS, COREWEBVIEW2_PERMISSION_STATE_ALLOW,
    COREWEBVIEW2_PERMISSION_STATE_DENY,
    COREWEBVIEW2_PROCESS_FAILED_KIND, COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED,
    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED, COREWEBVIEW2_PROCESS_KIND,
    COREWEBVIEW2_PROCESS_KIND_RENDERER, COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_NONE,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_OTHER, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST,
};
use webview2_com::{
    AddScriptToExecuteOnDocumentCreatedCompletedHandler,
    ContainsFullScreenElementChangedEventHandler, ContentLoadingEventHandler,
    CoreWebView2EnvironmentOptions,
    CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler,
    DOMContentLoadedEventHandler, DocumentTitleChangedEventHandler, ExecuteScriptCompletedHandler,
    FaviconChangedEventHandler,
    GetFaviconCompletedHandler, GetProcessExtendedInfosCompletedHandler,
    IsDocumentPlayingAudioChangedEventHandler,
    IsMutedChangedEventHandler, NavigationCompletedEventHandler, NavigationStartingEventHandler,
    NewWindowRequestedEventHandler, NotificationReceivedEventHandler, PermissionRequestedEventHandler,
    ProcessFailedEventHandler, SourceChangedEventHandler, TrySuspendCompletedHandler,
    WebMessageReceivedEventHandler,
    WebResourceRequestedEventHandler,
};
use windows::core::{Interface, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Foundation::{BOOL, COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::CreateSolidBrush;
use windows::Win32::System::Com::{CoTaskMemFree, IStream};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::WinRT::EventRegistrationToken;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_MBUTTON, VK_SHIFT,
};
use windows::Win32::UI::Input::{
    GetRawInputData, RegisterRawInputDevices, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE,
    RAWINPUTHEADER, RIDEV_INPUTSINK, RIDEV_REMOVE, RID_INPUT, RIM_TYPEMOUSE,
};
use windows::Win32::UI::Shell::{SHCreateMemStream, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetForegroundWindow, GetSystemMetrics,
    LoadCursorW, PostMessageW, RegisterClassExW, SetWindowPos, ShowWindow, IDC_ARROW,
    RI_MOUSE_LEFT_BUTTON_DOWN, RI_MOUSE_LEFT_BUTTON_UP, RI_MOUSE_MIDDLE_BUTTON_DOWN,
    RI_MOUSE_MIDDLE_BUTTON_UP, RI_MOUSE_RIGHT_BUTTON_DOWN, RI_MOUSE_RIGHT_BUTTON_UP,
    SM_SWAPBUTTON, SWP_NOACTIVATE, SWP_NOZORDER, SW_HIDE, SW_SHOWNOACTIVATE, SW_SHOWNORMAL,
    WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MOUSEACTIVATE, WM_USER, WNDCLASSEXW, WS_CHILD,
    WS_CLIPCHILDREN,
};

pub const WM_WEBVIEW_ENV_READY: u32 = WM_USER + 220;
pub const WM_WEBVIEW_TAB_READY: u32 = WM_USER + 221;
pub const WM_WEBVIEW_SB_RESULT: u32 = WM_USER + 222;
pub const WM_WEBVIEW_FULLSCREEN: u32 = WM_USER + 223;
pub const WM_WEBVIEW_TAB_SUSPEND_DONE: u32 = WM_USER + 224;
pub const WM_WEBVIEW_BROWSER_EXITED: u32 = WM_USER + 225;
pub const WM_WEBVIEW_TAB_STATE: u32 = WM_USER + 227;
pub const WM_WEBVIEW_PREV_EXITED: u32 = WM_USER + 228;
pub const WM_WEBVIEW_TAB_SUSPEND_RETRY: u32 = WM_USER + 229;
pub const WM_WEBVIEW_FOCUS_TAB: u32 = WM_USER + 234;
pub const WM_WEBVIEW_COSMETIC_PICKED: u32 = WM_USER + 235;
pub const WM_ADBLOCK_ENGINE_READY: u32 = WM_USER + 236;
pub const WM_WEBVIEW_NEW_TAB: u32 = WM_USER + 238;
pub const WM_WEBVIEW_DRAIN_NOTIFS: u32 = WM_USER + 250;

thread_local! {
    static PENDING_HANDLED_NOTIFS: RefCell<VecDeque<ICoreWebView2Notification>> =
        const { RefCell::new(VecDeque::new()) };
}

pub fn drain_handled_notifications() {
    let items: Vec<ICoreWebView2Notification> = PENDING_HANDLED_NOTIFS.with(|q| {
        if let Ok(mut b) = q.try_borrow_mut() {
            b.drain(..).collect()
        } else {
            Vec::new()
        }
    });
    for n in items {
        unsafe {
            let _ = n.ReportShown();
            let _ = n.ReportClosed();
        }
    }
}

#[derive(Debug, Clone)]
pub struct NewWebTabRequest {
    pub source_slot_id: u32,
    pub url: String,
    pub activate: bool,
}

/// OS-kernel Win32 Raw Input mouse tracker for middle-click & Ctrl+Click new-tab intent:
/// - Zero JavaScript in the page -> 100% immune to page script spoofing, token theft, or iframe reuse!
/// - Works across top-level documents, same-origin/cross-origin/sandboxed/srcdoc iframes, Shadow DOM, and PDFs!
/// - Dynamically registered ONLY while a WebView2 tab is active & Hub is foreground (`RIDEV_REMOVE` immediately otherwise -> 0% background CPU!).
#[derive(Default)]
struct RawNewTabIntent {
    down_ms: AtomicU64,
    down_is_ctrl: AtomicBool,
    up_ms: AtomicU64,
    foreground: AtomicBool,
}

static GLOBAL_NEW_TAB_INTENT: OnceLock<RawNewTabIntent> = OnceLock::new();

fn global_new_tab_intent() -> &'static RawNewTabIntent {
    GLOBAL_NEW_TAB_INTENT.get_or_init(RawNewTabIntent::default)
}

impl RawNewTabIntent {
    fn clear(&self) {
        self.down_ms.store(0, Ordering::SeqCst);
        self.down_is_ctrl.store(false, Ordering::SeqCst);
        self.up_ms.store(0, Ordering::SeqCst);
        self.foreground.store(false, Ordering::SeqCst);
    }

    fn on_mouse_buttons(
        &self,
        flags: u16,
        swapped: bool,
        ctrl_held: bool,
        shift_held: bool,
        now_ms: u64,
    ) {
        let primary_down = if swapped {
            RI_MOUSE_RIGHT_BUTTON_DOWN as u16
        } else {
            RI_MOUSE_LEFT_BUTTON_DOWN as u16
        };
        let primary_up = if swapped {
            RI_MOUSE_RIGHT_BUTTON_UP as u16
        } else {
            RI_MOUSE_LEFT_BUTTON_UP as u16
        };
        let mid_down = RI_MOUSE_MIDDLE_BUTTON_DOWN as u16;
        let mid_up = RI_MOUSE_MIDDLE_BUTTON_UP as u16;

        // Independent bitmask checks (never `else if`) so synthetic combined DOWN|UP packets
        // (e.g. Precision Touchpad 3-finger tap) transition down -> up cleanly!
        if (flags & primary_down) != 0 {
            if ctrl_held {
                self.down_is_ctrl.store(true, Ordering::SeqCst);
                self.foreground.store(shift_held, Ordering::SeqCst);
                self.up_ms.store(0, Ordering::SeqCst);
                self.down_ms.store(now_ms, Ordering::SeqCst);
            } else {
                // Any unmodified primary click anywhere (button/div/link/OAuth/iframe) clears stale intent immediately!
                self.clear();
            }
        }
        if (flags & primary_up) != 0 {
            let was_ctrl_down = self.down_is_ctrl.swap(false, Ordering::SeqCst);
            if ctrl_held {
                // Covers normal Ctrl+Click, unfocused Ctrl+Click (missed down), AND press-LMB-then-hold-Ctrl!
                self.foreground.store(shift_held, Ordering::SeqCst);
                self.down_ms.store(0, Ordering::SeqCst);
                self.up_ms.store(now_ms, Ordering::SeqCst);
            } else if was_ctrl_down {
                // User released Ctrl BEFORE releasing primary button to cancel Ctrl+Click!
                self.clear();
            }
        }
        if (flags & mid_down) != 0 {
            self.down_is_ctrl.store(false, Ordering::SeqCst);
            self.foreground.store(shift_held, Ordering::SeqCst);
            self.up_ms.store(0, Ordering::SeqCst);
            self.down_ms.store(now_ms, Ordering::SeqCst);
        }
        if (flags & mid_up) != 0 {
            self.down_is_ctrl.store(false, Ordering::SeqCst);
            self.foreground.store(shift_held, Ordering::SeqCst);
            self.down_ms.store(0, Ordering::SeqCst);
            self.up_ms.store(now_ms, Ordering::SeqCst);
        }
    }

    fn take_if_active_with_keys(
        &self,
        now_ms: u64,
        middle_held: bool,
        ctrl_held: bool,
        shift_held: bool,
    ) -> Option<bool> {
        let down = self.down_ms.load(Ordering::SeqCst);
        let up = self.up_ms.load(Ordering::SeqCst);
        let down_ctrl = self.down_is_ctrl.load(Ordering::SeqCst);
        let recent_up = up != 0 && now_ms.saturating_sub(up) <= 600;
        let active_down = down != 0
            && if down_ctrl {
                ctrl_held
            } else {
                middle_held || now_ms.saturating_sub(down) <= 1500
            };
        let from_recorded = recent_up || active_down;
        let saved_fg = self.foreground.swap(false, Ordering::SeqCst);
        if from_recorded || middle_held || ctrl_held {
            let fg = (from_recorded && saved_fg) || shift_held;
            self.down_ms.store(0, Ordering::SeqCst);
            self.down_is_ctrl.store(false, Ordering::SeqCst);
            self.up_ms.store(0, Ordering::SeqCst);
            Some(fg)
        } else {
            None
        }
    }

    fn take_if_active(&self) -> Option<bool> {
        let middle_held = unsafe { GetAsyncKeyState(VK_MBUTTON.0 as i32) } < 0;
        let ctrl_held = unsafe { GetAsyncKeyState(VK_CONTROL.0 as i32) } < 0;
        let shift_held = unsafe { GetAsyncKeyState(VK_SHIFT.0 as i32) } < 0;
        self.take_if_active_with_keys(now_epoch_ms(), middle_held, ctrl_held, shift_held)
    }
}

static RAW_MOUSE_TRACKING_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Enables/disables OS Raw Mouse Input strictly while a WebView2 tab is active & RustHub is foreground.
/// Uses `RIDEV_INPUTSINK` only while foreground because a focused child WebView2 (`msedgewebview2.exe`)
/// owns the cross-process foreground input thread, and calls `RIDEV_REMOVE` immediately on blur/switch/modal!
pub fn set_raw_mouse_tracking(hub_hwnd: HWND, enable: bool) {
    if !enable {
        global_new_tab_intent().clear();
    }
    let prev = RAW_MOUSE_TRACKING_ACTIVE.swap(enable, Ordering::SeqCst);
    if prev == enable {
        return;
    }
    let dev = [RAWINPUTDEVICE {
        usUsagePage: 0x01, // HID_USAGE_PAGE_GENERIC
        usUsage: 0x02,     // HID_USAGE_GENERIC_MOUSE
        dwFlags: if enable {
            RIDEV_INPUTSINK
        } else {
            RIDEV_REMOVE
        },
        hwndTarget: if enable { hub_hwnd } else { HWND::default() },
    }];
    unsafe {
        let _ = RegisterRawInputDevices(&dev, std::mem::size_of::<RAWINPUTDEVICE>() as u32);
    }
}

/// Clears any pending middle-click / Ctrl+Click new-tab intent (called on tab switch / blur / navigation).
pub fn clear_new_tab_intent() {
    global_new_tab_intent().clear();
}

/// Fast zero-allocation `WM_INPUT` mouse button handler (exits before `GetRawInputData` when not foreground,
/// and returns immediately on pure mouse moves!).
pub fn handle_raw_mouse_input(hub_hwnd: HWND, lparam: LPARAM) {
    // Fast-exit BEFORE issuing GetRawInputData if Hub is no longer foreground (e.g. racing Alt-Tab before RIDEV_REMOVE)
    if unsafe { GetForegroundWindow() } != hub_hwnd {
        global_new_tab_intent().clear();
        return;
    }
    let mut raw = RAWINPUT::default();
    let mut size = std::mem::size_of::<RAWINPUT>() as u32;
    let header_sz = std::mem::size_of::<RAWINPUTHEADER>() as u32;
    let got = unsafe {
        GetRawInputData(
            HRAWINPUT(lparam.0 as *mut _),
            RID_INPUT,
            Some(&mut raw as *mut _ as *mut std::ffi::c_void),
            &mut size,
            header_sz,
        )
    };
    if got == u32::MAX || raw.header.dwType != RIM_TYPEMOUSE.0 {
        return;
    }
    let flags = unsafe { raw.data.mouse.Anonymous.Anonymous.usButtonFlags };
    if flags == 0 {
        return;
    }
    let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    let ctrl_held = unsafe { GetAsyncKeyState(VK_CONTROL.0 as i32) } < 0;
    let shift_held = unsafe { GetAsyncKeyState(VK_SHIFT.0 as i32) } < 0;
    global_new_tab_intent().on_mouse_buttons(flags, swapped, ctrl_held, shift_held, now_epoch_ms());
}

static NEXT_SLOT_ID: AtomicU32 = AtomicU32::new(1);
static WEB_HOST_CLS_ONCE: std::sync::Once = std::sync::Once::new();
const WEB_HOST_CLS: &str = "RustHubWebHostV6";

unsafe extern "system" fn web_host_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_MOUSEACTIVATE {
        // Seed middle-click / Ctrl+Click intent immediately when the user clicks directly into an
        // unfocused WebView2 pane (covers unfocused 3-finger touchpad tap & fast clicks before RIDEV_INPUTSINK activates!).
        // HIWORD(lparam) is already the logical button message (WM_LBUTTONDOWN / WM_MBUTTONDOWN).
        let mouse_msg = ((lparam.0 >> 16) & 0xFFFF) as u32;
        let ctrl_held = GetAsyncKeyState(VK_CONTROL.0 as i32) < 0;
        let shift_held = GetAsyncKeyState(VK_SHIFT.0 as i32) < 0;
        if mouse_msg == WM_MBUTTONDOWN {
            global_new_tab_intent().on_mouse_buttons(
                RI_MOUSE_MIDDLE_BUTTON_DOWN as u16,
                false,
                ctrl_held,
                shift_held,
                now_epoch_ms(),
            );
        } else if mouse_msg == WM_LBUTTONDOWN {
            global_new_tab_intent().on_mouse_buttons(
                RI_MOUSE_LEFT_BUTTON_DOWN as u16,
                false,
                ctrl_held,
                shift_held,
                now_epoch_ms(),
            );
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

const SHARED_WEBVIEW_BROWSER_ARGS: &str = "--disable-features=msEdgeSidebarV2,msSmartScreenProtection,Translate,MediaRouter,OptimizationHints,OptimizationGuideModelDownloading,OptimizationTargetPrediction,InterestFeedContentSuggestions,TrackingProtection3pcd,ThirdPartyStoragePartitioning,SpareRendererForSitePerProcess,BackForwardCache,Prerender2,OmniboxTriggerForPrerender2,PreloadMediaEngagementData,LiveCaption,msEdgeLiveCaption,msEdgeCollections,msEdgeShoppingAssistant,msEdgeWebWidget,msEdgeReadAloud,msEdgeWorkspaces,msEdgeSplitScreen,msEdgeDrop,msEdgeWallet,msEdgeHubApps,msEdgeVisualSearch,msWebOOUI,msPdfOOUI,LensOverlay,AutofillServerCommunication,HeavyAdIntervention,SpeculationRulesPrefetchFuture --enable-features=QuickIntensiveWakeUpThrottlingAfterLoading,UseEcoQoSForBackgroundProcess --disable-background-networking --disable-component-update --disable-domain-reliability --disable-sync --disable-extensions --disable-default-apps --disable-client-side-phishing-detection --disable-speech-api --no-first-run --no-pings --num-raster-threads=2 --renderer-process-limit=4 --disk-cache-size=134217728 --media-cache-size=67108864 --enable-gpu-rasterization --process-per-site --js-flags=--max-old-space-size=384";

thread_local! {
    static COM_BORROW_DEPTH: Cell<usize> = const { Cell::new(0) };
    static PENDING_COM_OPS: RefCell<VecDeque<Box<dyn FnOnce()>>> = const { RefCell::new(VecDeque::new()) };
    static FLUSHING_COM_OPS: Cell<bool> = const { Cell::new(false) };
}

/// RAII depth tracker ensuring WebView2 COM STA IPC never runs while `RefCell<HubApp>` is mutably
/// borrowed (prevents COM `CCliModalLoop` re-entrancy from silently dropping clicks/timers/hotkeys).
pub struct ComBorrowGuard;

impl ComBorrowGuard {
    pub fn enter() -> Self {
        COM_BORROW_DEPTH.with(|d| d.set(d.get().saturating_add(1)));
        Self
    }
}

impl Drop for ComBorrowGuard {
    fn drop(&mut self) {
        let rem = COM_BORROW_DEPTH.with(|d| {
            let v = d.get().saturating_sub(1);
            d.set(v);
            v
        });
        if rem == 0 {
            flush_pending_com_ops();
        }
    }
}

pub fn run_or_defer_com(op: impl FnOnce() + 'static) {
    if COM_BORROW_DEPTH.with(|d| d.get()) == 0 {
        op();
    } else {
        PENDING_COM_OPS.with(|q| q.borrow_mut().push_back(Box::new(op)));
    }
}

pub fn flush_pending_com_ops() {
    if COM_BORROW_DEPTH.with(|d| d.get()) != 0 {
        return;
    }
    if FLUSHING_COM_OPS.with(|f| f.replace(true)) {
        return;
    }
    while COM_BORROW_DEPTH.with(|d| d.get()) == 0 {
        let next = PENDING_COM_OPS.with(|q| q.borrow_mut().pop_front());
        let Some(op) = next else {
            break;
        };
        op();
    }
    FLUSHING_COM_OPS.with(|f| f.set(false));
}

pub fn discard_pending_com_ops() {
    PENDING_COM_OPS.with(|q| q.borrow_mut().clear());
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AdblockFilterMode {
    Off,
    FastTargeted,
    FullAbp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct AdblockFilterState {
    mode: AdblockFilterMode,
    extra_fast_patterns: Vec<String>,
}

impl Default for AdblockFilterState {
    fn default() -> Self {
        Self {
            mode: AdblockFilterMode::Off,
            extra_fast_patterns: Vec::new(),
        }
    }
}

const FAST_TARGETED_AD_PATTERNS: &[&str] = &[
    "*://*.doubleclick.net/*",
    "*://doubleclick.net/*",
    "*://*.googlesyndication.com/*",
    "*://*.googleadservices.com/*",
    "*://*.google-analytics.com/*",
    "*://*.googletagmanager.com/*",
    "*://adservice.google.*/*",
    "*://*.2mdn.net/*",
    "*://*.youtube.com/youtubei/v1/player/ad_break*",
    "*://*.youtube.com/api/stats/ads*",
    "*://*.youtube.com/api/stats/atr*",
    "*://*.youtube.com/pagead/*",
    "*://*.youtube.com/ptracking*",
    "*://*.youtube.com/get_midroll_info*",
    "*://*.youtube.com/pcs/activeview*",
    "*://*.google.com/pagead/*",
    "*://an.facebook.com/*",
    "*://pixel.facebook.com/*",
    "*://*.facebook.com/tr*",
    "*://*.facebook.com/adnw*",
    "*://*.facebook.com/ajax/bz*",
    "*://*.instagram.com/logging*",
    "*://graph.instagram.com/logging*",
    "*://*.instagram.com/ajax/bz*",
    "*://*.instagram.com/api/v1/loom/*",
    "*://*.instagram.com/api/v1/ads/*",
    "*://*.threads.com/logging*",
    "*://*.threads.com/ajax/bz*",
    "*://*.threads.net/logging*",
    "*://*.threads.net/ajax/bz*",
    "*://ads.tiktok.com/*",
    "*://analytics.tiktok.com/*",
    "*://business-api.tiktok.com/*",
    "*://mon*.tiktokv.com/monitor_browser/*",
    "*://mcs-*.tiktokv.com/v1/list*",
    "*://log*.tiktokv.com/service/2/app_log/*",
    "*://adeventtracker.spotify.com/*",
    "*://log2.spotify.com/*",
    "*://spclient.wg.spotify.com/ads/*",
    "*://spclient.wg.spotify.com/ad-logic/*",
    "*://spclient.wg.spotify.com/gabo-receiver-service/*",
    "*://*.spotify.com/api/v1/ads/*",
    "*://connect.facebook.net/*/fbevents.js*",
];

const FULL_ABP_CONTEXTS: &[COREWEBVIEW2_WEB_RESOURCE_CONTEXT] = &[
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_OTHER,
];

fn is_fast_targeted_host(host: &str) -> bool {
    adblock::host_matches_domain(host, "youtube.com")
        || adblock::host_matches_domain(host, "youtu.be")
        || adblock::host_matches_domain(host, "spotify.com")
        || adblock::host_matches_domain(host, "facebook.com")
        || adblock::host_matches_domain(host, "messenger.com")
        || adblock::host_matches_domain(host, "instagram.com")
        || adblock::host_matches_domain(host, "threads.net")
        || adblock::host_matches_domain(host, "threads.com")
        || adblock::host_matches_domain(host, "tiktok.com")
}

unsafe fn sync_web_resource_filters(
    wv: &ICoreWebView2,
    cur_state: &Rc<RefCell<AdblockFilterState>>,
    adblock_enabled: bool,
    host: &str,
) {
    let desired_mode = if !adblock_enabled {
        AdblockFilterMode::Off
    } else if is_fast_targeted_host(host) {
        AdblockFilterMode::FastTargeted
    } else {
        AdblockFilterMode::FullAbp
    };
    let desired_extra: Vec<String> = if desired_mode == AdblockFilterMode::FastTargeted {
        adblock::get_or_load_engine()
            .custom_network_patterns()
            .iter()
            .filter(|p| {
                !FAST_TARGETED_AD_PATTERNS
                    .iter()
                    .any(|base| base.eq_ignore_ascii_case(p))
            })
            .cloned()
            .collect()
    } else {
        Vec::new()
    };

    let (prev_mode, prev_extra) = {
        let st = cur_state.borrow();
        if st.mode == desired_mode && st.extra_fast_patterns == desired_extra {
            return;
        }
        (st.mode, st.extra_fast_patterns.clone())
    };
    {
        let mut st = cur_state.borrow_mut();
        st.mode = desired_mode;
        st.extra_fast_patterns = desired_extra.clone();
    }

    // Fast path: staying in FastTargeted, only diff custom extra patterns (zero flicker on core patterns!)
    if prev_mode == AdblockFilterMode::FastTargeted && desired_mode == AdblockFilterMode::FastTargeted {
        for pat in &prev_extra {
            if !desired_extra.contains(pat) {
                let w = to_wide(pat);
                let _ = wv.RemoveWebResourceRequestedFilter(
                    PCWSTR(w.as_ptr()),
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                );
            }
        }
        for pat in &desired_extra {
            if !prev_extra.contains(pat) {
                let w = to_wide(pat);
                let _ = wv.AddWebResourceRequestedFilter(
                    PCWSTR(w.as_ptr()),
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                );
            }
        }
        return;
    }

    // Remove previous filter set cleanly
    match prev_mode {
        AdblockFilterMode::Off => {}
        AdblockFilterMode::FastTargeted => {
            for pat in FAST_TARGETED_AD_PATTERNS {
                let w = to_wide(pat);
                let _ = wv.RemoveWebResourceRequestedFilter(
                    PCWSTR(w.as_ptr()),
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                );
            }
            for pat in &prev_extra {
                let w = to_wide(pat);
                let _ = wv.RemoveWebResourceRequestedFilter(
                    PCWSTR(w.as_ptr()),
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                );
            }
        }
        AdblockFilterMode::FullAbp => {
            let star = to_wide("*");
            for &ctx in FULL_ABP_CONTEXTS {
                let _ = wv.RemoveWebResourceRequestedFilter(PCWSTR(star.as_ptr()), ctx);
            }
        }
    }

    // Install new filter set:
    // - FastTargeted (YouTube/FB/Messenger/IG/Threads/TikTok): ZERO Mojo IPC on googlevideo.com / fbcdn / tiktokcdn chunks,
    //   while still registering any user custom network rules!
    // - FullAbp (all other sites): full ABPVN+uBO+EasyList+custom lists while still bypassing MEDIA/FONT/STYLESHEET!
    match desired_mode {
        AdblockFilterMode::Off => {}
        AdblockFilterMode::FastTargeted => {
            for pat in FAST_TARGETED_AD_PATTERNS {
                let w = to_wide(pat);
                let _ = wv.AddWebResourceRequestedFilter(
                    PCWSTR(w.as_ptr()),
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                );
            }
            for pat in &desired_extra {
                let w = to_wide(pat);
                let _ = wv.AddWebResourceRequestedFilter(
                    PCWSTR(w.as_ptr()),
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                );
            }
        }
        AdblockFilterMode::FullAbp => {
            let star = to_wide("*");
            for &ctx in FULL_ABP_CONTEXTS {
                let _ = wv.AddWebResourceRequestedFilter(PCWSTR(star.as_ptr()), ctx);
            }
        }
    }
}

static AUTO_BOOTSTRAP_STARTED: AtomicBool = AtomicBool::new(false);

fn ensure_adblock_warmed_if_enabled(adblock_enabled: bool, hub_hwnd: HWND) {
    if adblock_enabled {
        let hub_raw = hub_hwnd.0 as isize;
        adblock::warm_engine_async_notify(Some(Box::new(move || unsafe {
            let _ = PostMessageW(
                HWND(hub_raw as *mut _),
                WM_ADBLOCK_ENGINE_READY,
                WPARAM(0),
                LPARAM(0),
            );
        })));
        if !adblock::has_cached_lists_on_disk()
            && !AUTO_BOOTSTRAP_STARTED.swap(true, Ordering::SeqCst)
        {
            std::thread::spawn(move || {
                if adblock::update_all_filter_lists(|_, _, _| {}).is_ok() {
                    unsafe {
                        let _ = PostMessageW(
                            HWND(hub_raw as *mut _),
                            WM_ADBLOCK_ENGINE_READY,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            });
        }
    }
}

type CreateEnvWithOptionsFn = unsafe extern "system" fn(
    browser_executable_folder: PCWSTR,
    user_data_folder: PCWSTR,
    environment_options: *mut std::ffi::c_void,
    environment_created_handler: *mut std::ffi::c_void,
) -> HRESULT;

#[derive(Debug, Clone)]
pub struct WebOptConfig {
    pub adblock_enabled: bool,
    pub sponsorblock_enabled: bool,
    pub yt_codec_mode: String, // "Auto" | "BlockAv1" | "H264Only" | "H264_30fps"
    pub app_language: String,  // "vi-VN" | "en-US" | "system"
    pub optimize_media: bool,
    pub auto_hd_video: bool,
    pub whitelisted_hosts: Vec<String>,
    pub custom_cosmetic: HashMap<String, Vec<String>>,
}

impl WebOptConfig {
    pub fn from_hub_config(cfg: &HubConfig) -> Self {
        Self {
            adblock_enabled: cfg.web_adblock_enabled,
            sponsorblock_enabled: cfg.web_sponsorblock_enabled,
            yt_codec_mode: cfg.yt_codec_mode.clone(),
            app_language: cfg.app_language.clone(),
            optimize_media: cfg.web_optimize_media,
            auto_hd_video: cfg.web_auto_hd_video,
            whitelisted_hosts: cfg
                .adblock_whitelisted_hosts
                .iter()
                .map(|h| HubConfig::normalize_host_key(h))
                .filter(|h| !h.is_empty())
                .collect(),
            custom_cosmetic: cfg.adblock_custom_cosmetic.clone(),
        }
    }

    pub fn is_host_whitelisted(&self, host: &str) -> bool {
        let key = HubConfig::normalize_host_key(host);
        if key.is_empty() {
            return false;
        }
        self.whitelisted_hosts
            .iter()
            .any(|w| adblock::host_matches_domain(&key, w))
    }

    pub fn is_adblock_active_for_host(&self, host: &str) -> bool {
        self.adblock_enabled && !self.is_host_whitelisted(host)
    }

    pub fn custom_cosmetic_css_for_host(&self, host: &str) -> String {
        let key = HubConfig::normalize_host_key(host);
        if key.is_empty() {
            return String::new();
        }
        let mut selectors: Vec<&str> = Vec::new();
        for (domain, rules) in &self.custom_cosmetic {
            let dk = HubConfig::normalize_host_key(domain);
            if !dk.is_empty() && adblock::host_matches_domain(&key, &dk) {
                for r in rules {
                    let s = r.trim();
                    if !s.is_empty()
                        && !s.contains('{')
                        && !s.contains('}')
                        && !s.contains(';')
                        && !s.contains('<')
                        && !s.contains('@')
                        && !s.contains("/*")
                        && !s.contains("*/")
                        && !s.contains('\n')
                        && !s.contains('\r')
                        && !selectors.contains(&s)
                    {
                        selectors.push(s);
                    }
                }
            }
        }
        if selectors.is_empty() {
            String::new()
        } else {
            // Emit one rule per selector so a single malformed custom selector never invalidates sibling rules!
            let mut out = String::new();
            for s in selectors {
                out.push_str(s);
                out.push_str("{display:none!important;}\n");
            }
            out
        }
    }
}

pub struct WebTabSlot {
    pub slot_id: u32,
    pub tab_id: String,
    pub url: String,
    pub hub_hwnd: HWND,
    pub host_hwnd: HWND,
    pub controller: Option<ICoreWebView2Controller>,
    pub webview: Option<ICoreWebView2>,
    pub doc_script_ids: Rc<RefCell<Vec<String>>>,
    pub doc_script_gen: Rc<RefCell<u32>>,
    filter_mode: Rc<RefCell<AdblockFilterState>>,
    pub app_origin_host: Rc<RefCell<String>>,
    pub current_host: Rc<RefCell<String>>,
    pub live_url: Rc<RefCell<String>>,
    pub is_messenger_tab: Rc<RefCell<bool>>,
    /// Authoritative non-muted Messenger unread count (`-1` = unset, `>= 0` = live count from Messenger).
    pub messenger_unread_override: Arc<AtomicI32>,
    pub blocked_count: Arc<AtomicU32>,
    pub recent_blocked: Arc<Mutex<VecDeque<String>>>,
    pub last_block_notify_ms: Arc<AtomicU64>,
    pub picker_armed: Arc<AtomicBool>,
    pub pending_live_opts: RefCell<Option<(WebOptConfig, bool)>>,
    pub is_suspended: Arc<AtomicBool>,
    pub suspend_pending: Arc<AtomicBool>,
    pub suspend_gen: Arc<AtomicU32>,
    pub suspend_failed_at: Arc<Mutex<Option<Instant>>>,
    pub visible_atomic: Arc<AtomicBool>,
    pub was_ever_visible: Arc<AtomicBool>,
    pub is_ephemeral: bool,
    pub is_muted: bool,
    pub is_playing_audio: bool,
    pub is_fullscreen: bool,
    pub last_title: String,
    pub error: Option<String>,
    pub bounds: RECT,
    pub visible: bool,
    pub closed: bool,
    last_applied_bounds: Option<RECT>,
    last_applied_visible: Option<bool>,
    last_low_memory: Option<bool>,
}

impl Drop for WebTabSlot {
    fn drop(&mut self) {
        self.close();
    }
}

impl WebTabSlot {
    pub fn is_suspended(&self) -> bool {
        self.is_suspended.load(Ordering::Relaxed)
    }

    pub fn is_suspend_pending(&self) -> bool {
        self.suspend_pending.load(Ordering::Relaxed)
    }

    pub fn is_in_suspend_backoff(&self) -> bool {
        self.suspend_failed_at
            .lock()
            .ok()
            .and_then(|g| *g)
            .map(|t| t.elapsed() < Duration::from_secs(60))
            .unwrap_or(false)
    }

    /// COM STA re-entrancy-safe bounds & visibility sync: snapshots handles, skips unchanged
    /// bounds/visibility IPC on pure window moves, and drops RefCell borrow BEFORE calling COM!
    pub fn apply_bounds_and_visibility_rc(slot: &Rc<RefCell<WebTabSlot>>) {
        let (closed, show_now, valid_size, need_bounds, need_vis, host_hwnd, bounds, w, h, ctl) = {
            let mut b = slot.borrow_mut();
            let show_now = b.visible && b.webview.is_some() && b.error.is_none();
            b.visible_atomic.store(b.visible, Ordering::SeqCst);
            if show_now && !b.closed {
                b.was_ever_visible.store(true, Ordering::SeqCst);
            }
            let w = (b.bounds.right - b.bounds.left).max(1);
            let h = (b.bounds.bottom - b.bounds.top).max(1);
            let valid_size = w > 1 && h > 1;
            let need_bounds = show_now && valid_size && b.last_applied_bounds != Some(b.bounds);
            let need_vis = b.last_applied_visible != Some(show_now);
            if !b.closed {
                if need_bounds {
                    b.last_applied_bounds = Some(b.bounds);
                }
                if need_vis {
                    b.last_applied_visible = Some(show_now);
                }
            }
            (
                b.closed,
                show_now,
                valid_size,
                need_bounds,
                need_vis,
                b.host_hwnd,
                b.bounds,
                w,
                h,
                b.controller.clone(),
            )
        };
        if closed || (!need_bounds && !need_vis) {
            return;
        }
        if !host_hwnd.0.is_null() {
            unsafe {
                if need_bounds && valid_size {
                    let _ = SetWindowPos(
                        host_hwnd,
                        HWND::default(),
                        bounds.left,
                        bounds.top,
                        w,
                        h,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
                if need_vis {
                    let _ = ShowWindow(
                        host_hwnd,
                        if show_now { SW_SHOWNOACTIVATE } else { SW_HIDE },
                    );
                }
            }
        }
        if let Some(ctl) = ctl {
            run_or_defer_com(move || unsafe {
                if need_bounds && valid_size {
                    let local_r = RECT {
                        left: 0,
                        top: 0,
                        right: w,
                        bottom: h,
                    };
                    let _ = ctl.SetBounds(local_r);
                }
                if need_vis {
                    let _ = ctl.SetIsVisible(show_now);
                }
            });
        }
    }

    pub fn notify_parent_moved_rc(slot: &Rc<RefCell<WebTabSlot>>) {
        let ctl = slot.borrow().controller.clone();
        if let Some(ctl) = ctl {
            run_or_defer_com(move || unsafe {
                let _ = ctl.NotifyParentWindowPositionChanged();
            });
        }
    }

    pub fn focus_rc(slot: &Rc<RefCell<WebTabSlot>>) {
        let ctl = {
            let b = slot.borrow();
            if b.closed {
                return;
            }
            b.controller.clone()
        };
        if let Some(ctl) = ctl {
            run_or_defer_com(move || unsafe {
                let _ = ctl.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
            });
        }
    }

    pub fn try_suspend_rc(slot: &Rc<RefCell<WebTabSlot>>, force_manual: bool, protect_media: bool) {
        let (wv, susp_flag, pend_flag, gen_arc, vis_flag, fail_at, hub, sid, was_playing, is_tab_muted) = {
            let mut b = slot.borrow_mut();
            if b.closed
                || b.is_suspended.load(Ordering::Relaxed)
                || b.suspend_pending.load(Ordering::Relaxed)
                || (!force_manual && b.is_in_suspend_backoff())
            {
                return;
            }
            if force_manual {
                if let Ok(mut g) = b.suspend_failed_at.lock() {
                    *g = None;
                }
            }
            let Some(wv) = b.webview.clone() else {
                return;
            };
            b.visible = false;
            (
                wv,
                b.is_suspended.clone(),
                b.suspend_pending.clone(),
                b.suspend_gen.clone(),
                b.visible_atomic.clone(),
                b.suspend_failed_at.clone(),
                b.hub_hwnd,
                b.slot_id,
                b.is_playing_audio,
                b.is_muted,
            )
        };
        // 1. Hide controller FIRST (so document.hidden becomes true before flushing media & calling TrySuspend)
        Self::apply_bounds_and_visibility_rc(slot);
        let Ok(wv3) = wv.cast::<ICoreWebView2_3>() else {
            return;
        };
        let my_gen = gen_arc.fetch_add(1, Ordering::SeqCst).wrapping_add(1);
        pend_flag.store(true, Ordering::SeqCst);

        // 2. Await ExecuteScript completion BEFORE invoking TrySuspend():
        // - Auto-sleep (`force_manual == false`): abort cleanly with code 2 if Picture-in-Picture is active,
        //   OR when `protect_media` is enabled and a live WebRTC call (`srcObject`) or unmuted audio/video
        //   (when the tab itself is not browser-muted via `SetIsMuted(true)`) is playing!
        // - Manual sleep (`force_manual == true`): exits PiP & pauses active media cleanly.
        // - If active media/PiP was just paused/exited, give Chromium's AudioStreamMonitor a short async settle window
        //   via WM_WEBVIEW_TAB_SUSPEND_RETRY instead of immediately hitting a false 60s backoff!
        let wv3_outer = wv3.clone();
        let susp_outer = susp_flag.clone();
        let pend_outer = pend_flag.clone();
        let gen_outer = gen_arc.clone();
        let vis_outer = vis_flag.clone();
        let fail_outer = fail_at.clone();

        let script_done = ExecuteScriptCompletedHandler::create(Box::new(move |_hr, json| {
            if gen_outer.load(Ordering::SeqCst) != my_gen || vis_outer.load(Ordering::SeqCst) {
                if gen_outer.load(Ordering::SeqCst) == my_gen {
                    pend_outer.store(false, Ordering::SeqCst);
                }
                return Ok(());
            }
            let trimmed = json.trim();
            if !force_manual && (trimmed == "\"pip\"" || (protect_media && trimmed == "\"media\"")) {
                pend_outer.store(false, Ordering::SeqCst);
                unsafe {
                    let _ = PostMessageW(
                        hub,
                        WM_WEBVIEW_TAB_SUSPEND_DONE,
                        WPARAM(sid as usize),
                        LPARAM(2),
                    );
                }
                return Ok(());
            }
            let need_audio_settle = was_playing || trimmed == "\"paused\"";
            if need_audio_settle {
                schedule_suspend_retry_msg(hub, sid, my_gen, 2, 450);
                return Ok(());
            }
            invoke_try_suspend_attempt(
                wv3_outer.clone(),
                susp_outer.clone(),
                pend_outer.clone(),
                gen_outer.clone(),
                vis_outer.clone(),
                fail_outer.clone(),
                hub,
                sid,
                my_gen,
                1,
            );
            Ok(())
        }));

        let flush = to_wide(if force_manual {
            "(function(){try{if(window.__rhFlushHiddenVideos)return window.__rhFlushHiddenVideos(true);}catch(e){}return 'ok';})()"
        } else if protect_media && !is_tab_muted {
            "(function(){try{if(document.pictureInPictureElement)return 'pip';var ms=document.querySelectorAll('video,audio');for(var i=0;i<ms.length;i++){var m=ms[i];if(!m.paused&&!m.ended&&(m.srcObject||(!m.muted&&m.volume>0)))return 'media';}if(window.__rhFlushHiddenVideos)return window.__rhFlushHiddenVideos(false);}catch(e){}return 'ok';})()"
        } else if protect_media {
            "(function(){try{if(document.pictureInPictureElement)return 'pip';var ms=document.querySelectorAll('video,audio');for(var i=0;i<ms.length;i++){var m=ms[i];if(!m.paused&&!m.ended&&m.srcObject)return 'media';}if(window.__rhFlushHiddenVideos)return window.__rhFlushHiddenVideos(false);}catch(e){}return 'ok';})()"
        } else {
            "(function(){try{if(document.pictureInPictureElement)return 'pip';if(window.__rhFlushHiddenVideos)return window.__rhFlushHiddenVideos(false);}catch(e){}return 'ok';})()"
        });
        run_or_defer_com(move || unsafe {
            if wv.ExecuteScript(PCWSTR(flush.as_ptr()), &script_done).is_err() {
                if gen_arc.load(Ordering::SeqCst) == my_gen {
                    pend_flag.store(false, Ordering::SeqCst);
                }
            }
        });
    }

    /// Completes a deferred `TrySuspend` attempt after Chromium's audio/PiP teardown settles.
    pub fn continue_suspend_retry_rc(slot: &Rc<RefCell<WebTabSlot>>, expected_gen: u32, retries_left: u8) {
        let (wv, susp_flag, pend_flag, gen_arc, vis_flag, fail_at, hub, sid) = {
            let b = slot.borrow();
            if b.closed
                || b.is_suspended.load(Ordering::Relaxed)
                || b.visible_atomic.load(Ordering::SeqCst)
                || b.suspend_gen.load(Ordering::SeqCst) != expected_gen
            {
                if b.suspend_gen.load(Ordering::SeqCst) == expected_gen {
                    b.suspend_pending.store(false, Ordering::SeqCst);
                }
                return;
            }
            let Some(wv) = b.webview.clone() else {
                b.suspend_pending.store(false, Ordering::SeqCst);
                return;
            };
            (
                wv,
                b.is_suspended.clone(),
                b.suspend_pending.clone(),
                b.suspend_gen.clone(),
                b.visible_atomic.clone(),
                b.suspend_failed_at.clone(),
                b.hub_hwnd,
                b.slot_id,
            )
        };
        let Ok(wv3) = wv.cast::<ICoreWebView2_3>() else {
            if gen_arc.load(Ordering::SeqCst) == expected_gen {
                pend_flag.store(false, Ordering::SeqCst);
            }
            return;
        };
        invoke_try_suspend_attempt(
            wv3,
            susp_flag,
            pend_flag,
            gen_arc,
            vis_flag,
            fail_at,
            hub,
            sid,
            expected_gen,
            retries_left,
        );
    }

    pub fn resume_rc(slot: &Rc<RefCell<WebTabSlot>>) {
        let (wv_opt, deferred) = {
            let b = slot.borrow();
            // Always bump suspend_gen first so any in-flight TrySuspend callback immediately self-aborts & resumes!
            b.suspend_gen.fetch_add(1, Ordering::SeqCst);
            if let Ok(mut g) = b.suspend_failed_at.lock() {
                *g = None;
            }
            let was_susp =
                b.is_suspended.load(Ordering::Relaxed) || b.suspend_pending.load(Ordering::Relaxed);
            b.is_suspended.store(false, Ordering::SeqCst);
            b.suspend_pending.store(false, Ordering::SeqCst);
            let wv = if was_susp { b.webview.clone() } else { None };
            let def = b.pending_live_opts.borrow_mut().take();
            (wv, def)
        };
        if wv_opt.is_some() || deferred.is_some() {
            let slot_c = slot.clone();
            run_or_defer_com(move || {
                if let Some(wv) = wv_opt {
                    if let Ok(wv3) = wv.cast::<ICoreWebView2_3>() {
                        unsafe {
                            let _ = wv3.Resume();
                        }
                    }
                }
                // Flush any Settings/Messenger update deferred while this tab was suspended so it wakes with fresh options!
                if let Some((opt, reload_after)) = deferred {
                    Self::apply_live_options_rc_with_reload(&slot_c, &opt, reload_after);
                }
            });
        }
    }

    /// Native Chromium memory pressure target (`ICoreWebView2_19`):
    /// LOW trims V8 heap & decoded image caches on inactive tabs (40-120 MB saved)
    /// without pausing background audio, notifications, or WebSockets.
    pub fn set_low_memory_rc(slot: &Rc<RefCell<WebTabSlot>>, low: bool) {
        let wv = {
            let mut b = slot.borrow_mut();
            if b.closed || b.last_low_memory == Some(low) {
                return;
            }
            // Never force an active, visible tab into LOW memory pressure (guards against stale re-entrancy loops!)
            if low && (b.visible || b.visible_atomic.load(Ordering::Relaxed)) {
                return;
            }
            let Some(wv) = b.webview.clone() else {
                return;
            };
            b.last_low_memory = Some(low);
            wv
        };
        if let Ok(wv19) = wv.cast::<ICoreWebView2_19>() {
            let lvl = if low {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
            } else {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
            };
            run_or_defer_com(move || unsafe {
                let _ = wv19.SetMemoryUsageTargetLevel(lvl);
            });
        }
    }

    pub fn set_muted_rc(slot: &Rc<RefCell<WebTabSlot>>, mute: bool) -> bool {
        let wv = slot.borrow().webview.clone();
        let Some(wv) = wv else {
            return false;
        };
        if let Ok(wv8) = wv.cast::<ICoreWebView2_8>() {
            let ok = unsafe { wv8.SetIsMuted(mute).is_ok() };
            if ok {
                slot.borrow_mut().is_muted = mute;
                return true;
            }
        }
        false
    }

    pub fn browser_pid_rc(slot: &Rc<RefCell<WebTabSlot>>) -> u32 {
        let wv = slot.borrow().webview.clone();
        if let Some(wv) = wv {
            let mut pid = 0u32;
            unsafe {
                if wv.BrowserProcessId(&mut pid).is_ok() {
                    return pid;
                }
            }
        }
        0
    }

    pub fn frame_id_rc(slot: &Rc<RefCell<WebTabSlot>>) -> u32 {
        let wv = {
            let b = slot.borrow();
            if b.closed {
                return 0;
            }
            b.webview.clone()
        };
        if let Some(wv) = wv {
            if let Ok(wv20) = wv.cast::<ICoreWebView2_20>() {
                let mut fid = 0u32;
                unsafe {
                    if wv20.FrameId(&mut fid).is_ok() {
                        return fid;
                    }
                }
            }
        }
        0
    }

    pub fn go_back_rc(slot: &Rc<RefCell<WebTabSlot>>) {
        let wv = slot.borrow().webview.clone();
        if let Some(wv) = wv {
            run_or_defer_com(move || unsafe {
                let _ = wv.GoBack();
            });
        }
    }

    pub fn go_forward_rc(slot: &Rc<RefCell<WebTabSlot>>) {
        let wv = slot.borrow().webview.clone();
        if let Some(wv) = wv {
            run_or_defer_com(move || unsafe {
                let _ = wv.GoForward();
            });
        }
    }

    pub fn reload_rc(slot: &Rc<RefCell<WebTabSlot>>) {
        let wv = slot.borrow().webview.clone();
        if let Some(wv) = wv {
            run_or_defer_com(move || unsafe {
                let _ = wv.Reload();
            });
        }
    }

    pub fn navigate_rc(slot: &Rc<RefCell<WebTabSlot>>, url: &str, opt: &WebOptConfig) {
        let new_msgr = messenger::is_messenger_url(url);
        let (wv, doc_ids, doc_gen, msgr_changed, is_ephemeral, skip_bg_defer) = {
            let mut b = slot.borrow_mut();
            b.url = url.to_string();
            *b.live_url.borrow_mut() = url.to_string();
            *b.app_origin_host.borrow_mut() = extract_http_host(url);
            let old_msgr = *b.is_messenger_tab.borrow();
            *b.is_messenger_tab.borrow_mut() = new_msgr;
            b.messenger_unread_override.store(-1, Ordering::Relaxed);
            (
                b.webview.clone(),
                b.doc_script_ids.clone(),
                b.doc_script_gen.clone(),
                old_msgr != new_msgr,
                b.is_ephemeral,
                b.was_ever_visible.load(Ordering::Relaxed),
            )
        };
        if let Some(wv) = wv {
            let url_c = url.to_string();
            if msgr_changed {
                let opt_c = opt.clone();
                let slot_c = slot.clone();
                run_or_defer_com(move || unsafe {
                    register_document_start_script(
                        &wv,
                        &opt_c,
                        new_msgr,
                        is_ephemeral,
                        skip_bg_defer,
                        doc_ids,
                        doc_gen,
                        PostScriptAction::Navigate(slot_c),
                    );
                });
            } else {
                let w = to_wide(&url_c);
                run_or_defer_com(move || unsafe {
                    let _ = wv.Navigate(PCWSTR(w.as_ptr()));
                });
            }
        }
    }

    pub fn live_url_rc(slot: &Rc<RefCell<WebTabSlot>>) -> String {
        slot.borrow().live_url.borrow().clone()
    }

    pub fn last_title_rc(slot: &Rc<RefCell<WebTabSlot>>) -> String {
        slot.borrow().last_title.clone()
    }

    pub fn exit_dom_fullscreen_rc(slot: &Rc<RefCell<WebTabSlot>>) {
        let wv = {
            let b = slot.borrow();
            if b.closed {
                return;
            }
            b.webview.clone()
        };
        if let Some(wv) = wv {
            let js = to_wide("try{if(document.fullscreenElement){document.exitFullscreen().catch(function(){});}}catch(e){}");
            run_or_defer_com(move || unsafe {
                let _ = wv.ExecuteScript(PCWSTR(js.as_ptr()), None);
            });
        }
    }

    pub fn post_json_message_rc(slot: &Rc<RefCell<WebTabSlot>>, json: &str) {
        let wv = {
            let b = slot.borrow();
            if b.closed {
                return;
            }
            b.webview.clone()
        };
        if let Some(wv) = wv {
            let w = to_wide(json);
            run_or_defer_com(move || unsafe {
                let _ = wv.PostWebMessageAsJson(PCWSTR(w.as_ptr()));
            });
        }
    }

    /// Non-COM snapshot of this tab's live navigated URL/host for favicon lookup (updates cleanly after redirects!).
    pub fn live_favicon_url_rc(slot: &Rc<RefCell<WebTabSlot>>) -> String {
        let b = slot.borrow();
        let h = b.current_host.borrow().clone();
        if *b.is_messenger_tab.borrow()
            && (!b.is_ephemeral
                || h.is_empty()
                || matches!(h.as_str(), "messenger.com" | "www.messenger.com" | "m.messenger.com")
                || adblock::host_matches_domain(&h, "facebook.com"))
        {
            return "https://www.messenger.com".to_string();
        }
        if !h.is_empty() {
            format!("https://{h}")
        } else {
            b.url.clone()
        }
    }

    /// Non-COM snapshot of this tab's live AdBlock state: (current_host, blocked_count, recent_blocked_items, filter_mode_label).
    pub fn adblock_snapshot_rc(slot: &Rc<RefCell<WebTabSlot>>) -> (String, u32, Vec<String>, &'static str) {
        let b = slot.borrow();
        let host = {
            let h = b.current_host.borrow().clone();
            if h.is_empty() {
                extract_http_host(&b.url)
            } else {
                h
            }
        };
        let count = b.blocked_count.load(Ordering::Relaxed);
        let recent = b
            .recent_blocked
            .lock()
            .map(|q| q.iter().cloned().collect())
            .unwrap_or_default();
        let mode = match b.filter_mode.borrow().mode {
            AdblockFilterMode::Off => "Tạm tắt",
            AdblockFilterMode::FastTargeted => "FastTargeted · 0 IPC Media",
            AdblockFilterMode::FullAbp => "FullAbp · 6+ bộ lọc",
        };
        (host, count, recent, mode)
    }

    /// Launches interactive Element Picker inside the active WebView2 tab (hover highlight + click to hide permanently; ESC/right-click cancels).
    pub fn start_element_picker_rc(slot: &Rc<RefCell<WebTabSlot>>) {
        let (wv, picker_armed) = {
            let b = slot.borrow();
            if b.closed || b.is_suspended.load(Ordering::Relaxed) {
                return;
            }
            let Some(wv) = b.webview.clone() else {
                return;
            };
            (wv, b.picker_armed.clone())
        };
        picker_armed.store(true, Ordering::SeqCst);
        let js = r#"(function(){
          try {
            if (window.__rhStopPicker) { window.__rhStopPicker(false); }
            var shield = document.createElement('div');
            shield.id = '__rh_picker_shield';
            shield.style.cssText = 'position:fixed;left:0;top:0;right:0;bottom:0;z-index:2147483645;background:transparent;cursor:crosshair;';
            var box = document.createElement('div');
            box.id = '__rh_picker_box';
            box.style.cssText = 'position:fixed;pointer-events:none;z-index:2147483646;border:2px solid #f43f5e;background:rgba(244,63,94,0.16);border-radius:4px;box-sizing:border-box;display:none;transition:all 40ms ease;';
            var bar = document.createElement('div');
            bar.id = '__rh_picker_bar';
            bar.style.cssText = 'position:fixed;left:50%;bottom:18px;transform:translateX(-50%);z-index:2147483647;display:flex;align-items:center;gap:10px;padding:8px 14px;border-radius:10px;background:rgba(16,18,24,0.95);color:#f3f4f6;border:1px solid rgba(244,63,94,0.55);font:500 12.5px "Segoe UI",sans-serif;box-shadow:0 8px 24px rgba(0,0,0,0.55);max-width:86vw;';
            var lbl = document.createElement('span');
            lbl.textContent = 'RustHub Element Picker · Di chuột và click phần tử muốn ẩn (ESC để hủy)';
            lbl.style.cssText = 'white-space:nowrap;overflow:hidden;text-overflow:ellipsis;max-width:66vw;';
            var cancelBtn = document.createElement('button');
            cancelBtn.type = 'button';
            cancelBtn.textContent = 'Hủy (ESC)';
            cancelBtn.style.cssText = 'padding:3px 9px;border-radius:6px;border:1px solid rgba(255,255,255,0.22);background:rgba(255,255,255,0.1);color:#fff;cursor:pointer;font:600 11.5px "Segoe UI",sans-serif;flex-shrink:0;';
            bar.appendChild(lbl);
            bar.appendChild(cancelBtn);
            var rootEl = document.body || document.documentElement;
            rootEl.appendChild(shield);
            rootEl.appendChild(box);
            rootEl.appendChild(bar);
            var curEl = null;

            function elementUnder(x, y) {
              shield.style.pointerEvents = 'none';
              var el = document.elementFromPoint(x, y);
              shield.style.pointerEvents = 'auto';
              return el;
            }

            function isSafeIdent(s) {
              return typeof s === 'string'
                && s.length >= 1
                && s.length <= 48
                && /^(?:[A-Za-z_]|-[A-Za-z_-])[A-Za-z0-9_-]*$/.test(s);
            }
            function nthOfType(el) {
              if (!el || !el.parentElement) return 1;
              var tag = el.tagName;
              var idx = 0;
              var kids = el.parentElement.children;
              for (var i = 0; i < kids.length; i++) {
                if (kids[i].tagName === tag) {
                  idx++;
                  if (kids[i] === el) return idx;
                }
              }
              return 1;
            }
            function buildPart(el) {
              if (!el || el.nodeType !== 1) return '';
              var tag = el.tagName.toLowerCase();
              if (el.id && isSafeIdent(el.id)) {
                return '#' + el.id;
              }
              var cls = [];
              if (el.classList && el.classList.length) {
                for (var i = 0; i < el.classList.length && cls.length < 2; i++) {
                  var c = el.classList[i];
                  if (isSafeIdent(c) && c.length >= 2 && c.length <= 36 && c.indexOf('__rh_') !== 0) {
                    cls.push('.' + c);
                  }
                }
              }
              if (cls.length) return tag + cls.join('');
              return tag + ':nth-of-type(' + nthOfType(el) + ')';
            }
            function buildSelector(el) {
              var parts = [];
              var node = el;
              var anchoredId = false;
              for (var depth = 0; node && node.nodeType === 1 && depth < 8; depth++) {
                var tag = node.tagName.toLowerCase();
                if (tag === 'html') break;
                if (tag === 'body') {
                  parts.unshift('body');
                  break;
                }
                var p = buildPart(node);
                if (!p) break;
                parts.unshift(p);
                if (p.charAt(0) === '#') {
                  anchoredId = true;
                  break;
                }
                node = node.parentElement;
              }
              if (!anchoredId && parts.length && parts[0] !== 'body' && parts.length < 4 && node && node.tagName && node.tagName.toLowerCase() === 'body') {
                parts.unshift('body');
              }
              var sel = parts.join(' > ');
              if (sel.length > 220) {
                while (parts.length > 1 && parts.join(' > ').length > 220) { parts.shift(); }
                sel = parts.join(' > ');
              }
              if (!/[#.\[:]/.test(sel)) return '';
              return sel;
            }
            function updateBox(el) {
              if (!el || !el.isConnected) { box.style.display = 'none'; return; }
              var r = el.getBoundingClientRect();
              if (r.width <= 0 || r.height <= 0) { box.style.display = 'none'; return; }
              box.style.display = 'block';
              box.style.left = r.left + 'px';
              box.style.top = r.top + 'px';
              box.style.width = Math.max(2, r.width) + 'px';
              box.style.height = Math.max(2, r.height) + 'px';
            }
            function stop(notifyCancel) {
              document.removeEventListener('mousemove', onMove, true);
              document.removeEventListener('pointerdown', onSwallow, true);
              document.removeEventListener('mousedown', onSwallow, true);
              document.removeEventListener('pointerup', onSwallow, true);
              document.removeEventListener('mouseup', onSwallow, true);
              document.removeEventListener('click', onClick, true);
              document.removeEventListener('contextmenu', onCancel, true);
              document.removeEventListener('keydown', onKey, true);
              window.removeEventListener('scroll', onScrollOrResize, true);
              window.removeEventListener('resize', onScrollOrResize, true);
              if (shield.parentNode) shield.remove();
              if (box.parentNode) box.remove();
              if (bar.parentNode) bar.remove();
              delete window.__rhStopPicker;
              if (notifyCancel && window.chrome && window.chrome.webview && window.chrome.webview.postMessage) {
                try { window.chrome.webview.postMessage({ type: 'custom_cosmetic_cancel' }); } catch(e) {}
              }
            }
            function onScrollOrResize() {
              if (curEl) updateBox(curEl);
            }
            function onSwallow(ev) {
              if (bar.contains(ev.target)) return;
              ev.preventDefault();
              ev.stopPropagation();
              if (ev.stopImmediatePropagation) ev.stopImmediatePropagation();
            }
            function onMove(ev) {
              if (bar.contains(ev.target)) return;
              var el = elementUnder(ev.clientX, ev.clientY);
              if (!el || el === shield || el === box || el === bar || bar.contains(el)) return;
              var tag = el.tagName.toLowerCase();
              if (tag === 'html' || tag === 'body') { curEl = null; box.style.display = 'none'; return; }
              curEl = el;
              updateBox(el);
              var sel = buildSelector(el);
              lbl.textContent = 'Ẩn: ' + (sel || tag);
            }
            function onClick(ev) {
              ev.preventDefault();
              ev.stopPropagation();
              if (ev.stopImmediatePropagation) ev.stopImmediatePropagation();
              if (bar.contains(ev.target)) { stop(true); return; }
              var target = curEl || elementUnder(ev.clientX, ev.clientY);
              if (!target || target.nodeType !== 1) { stop(true); return; }
              var tag = target.tagName.toLowerCase();
              if (tag === 'html' || tag === 'body') { stop(true); return; }
              var sel = buildSelector(target);
              if (!sel) { stop(true); return; }
              try {
                if (!target.matches || !target.matches(sel)) { stop(true); return; }
                // Guard against overly broad selectors lacking #id/.class that could blank an entire site!
                if (sel.indexOf('#') === -1 && sel.indexOf('.') === -1 && document.querySelectorAll(sel).length > 24) {
                  stop(true);
                  return;
                }
              } catch(e) { stop(true); return; }
              stop(false);
              try {
                var st = document.getElementById('__rh_custom_css');
                if (!st) {
                  st = document.createElement('style');
                  st.id = '__rh_custom_css';
                  (document.head || document.documentElement).appendChild(st);
                }
                st.textContent = (st.textContent ? st.textContent + '\n' : '') + sel + '{display:none!important;}';
              } catch(e) {}
              if (window.chrome && window.chrome.webview && window.chrome.webview.postMessage) {
                try {
                  window.chrome.webview.postMessage({ type: 'custom_cosmetic_add', selector: sel });
                } catch(e) {}
              }
            }
            function onCancel(ev) {
              ev.preventDefault();
              ev.stopPropagation();
              if (ev.stopImmediatePropagation) ev.stopImmediatePropagation();
              stop(true);
            }
            function onKey(ev) {
              if (ev.key === 'Escape') {
                ev.preventDefault();
                ev.stopPropagation();
                if (ev.stopImmediatePropagation) ev.stopImmediatePropagation();
                stop(true);
              }
            }
            cancelBtn.onclick = function(ev) {
              ev.preventDefault();
              ev.stopPropagation();
              stop(true);
            };
            window.__rhStopPicker = stop;
            document.addEventListener('mousemove', onMove, true);
            document.addEventListener('pointerdown', onSwallow, true);
            document.addEventListener('mousedown', onSwallow, true);
            document.addEventListener('pointerup', onSwallow, true);
            document.addEventListener('mouseup', onSwallow, true);
            document.addEventListener('click', onClick, true);
            document.addEventListener('contextmenu', onCancel, true);
            document.addEventListener('keydown', onKey, true);
            window.addEventListener('scroll', onScrollOrResize, true);
            window.addEventListener('resize', onScrollOrResize, true);
          } catch(e) {}
        })();"#;
        let wjs = to_wide(js);
        unsafe {
            let _ = wv.ExecuteScript(PCWSTR(wjs.as_ptr()), None);
        }
    }

    /// Push updated adblock / sponsorblock / codec / media optimization settings to an already-open WebView2 tab
    /// AND re-register the document-start script so Ctrl+R reload preserves the new settings!
    /// Drops RefCell borrow BEFORE calling COM; defers application while suspended so sleeping tabs never wake!
    pub fn apply_live_options_rc(slot: &Rc<RefCell<WebTabSlot>>, opt: &WebOptConfig) {
        Self::apply_live_options_rc_with_reload(slot, opt, false);
    }

    /// Same as `apply_live_options_rc`, optionally invoking `wv.Reload()` strictly INSIDE
    /// `AddScriptToExecuteOnDocumentCreatedCompletedHandler` so reloaded pages never race script registration!
    pub fn apply_live_options_rc_with_reload(
        slot: &Rc<RefCell<WebTabSlot>>,
        opt: &WebOptConfig,
        reload_after: bool,
    ) {
        let (wv, doc_ids, doc_gen, filter_mode, host_cell, is_msgr, is_ephemeral, skip_bg_defer) = {
            let b = slot.borrow();
            if b.closed {
                return;
            }
            if b.is_suspended.load(Ordering::Relaxed) || b.suspend_pending.load(Ordering::Relaxed) {
                let mut pend = b.pending_live_opts.borrow_mut();
                let prev_reload = pend.as_ref().map(|(_, r)| *r).unwrap_or(false);
                *pend = Some((opt.clone(), prev_reload || reload_after));
                return;
            }
            let Some(wv) = b.webview.clone() else {
                return;
            };
            let is_msgr = *b.is_messenger_tab.borrow();
            (
                wv,
                b.doc_script_ids.clone(),
                b.doc_script_gen.clone(),
                b.filter_mode.clone(),
                b.current_host.clone(),
                is_msgr,
                b.is_ephemeral,
                b.was_ever_visible.load(Ordering::Relaxed),
            )
        };
        let host = {
            let live = current_webview_host(&wv);
            if !live.is_empty() {
                *host_cell.borrow_mut() = live.clone();
                live
            } else {
                host_cell.borrow().clone()
            }
        };
        let site_adblock_on = opt.is_adblock_active_for_host(&host);
        let post_action = if reload_after {
            PostScriptAction::Reload
        } else {
            PostScriptAction::None
        };
        unsafe {
            sync_web_resource_filters(&wv, &filter_mode, site_adblock_on, &host);
            register_document_start_script(
                &wv,
                opt,
                is_msgr,
                is_ephemeral,
                skip_bg_defer,
                doc_ids,
                doc_gen,
                post_action,
            );
        }
        if !reload_after {
            let wl_json = serde_json::to_string(&opt.whitelisted_hosts).unwrap_or_else(|_| "[]".into());
            let js = format!(
                "window.__RH_WHITELIST={};window.__RH_OPT={{adblock:{},sponsorblock:{},codec:{:?},optMedia:{},autoHd:{}}};if(window.__rhApplyOpt)window.__rhApplyOpt();",
                wl_json, site_adblock_on, opt.sponsorblock_enabled, opt.yt_codec_mode, opt.optimize_media, opt.auto_hd_video
            );
            let wjs = to_wide(&js);
            unsafe {
                let _ = wv.ExecuteScript(PCWSTR(wjs.as_ptr()), None);
            }
            inject_cosmetic_css(&wv, &host, opt);
        }
    }

    /// Lightweight cosmetic CSS + custom FastTargeted pattern refresh when the AdBlock engine reloads!
    pub fn refresh_cosmetic_only_rc(slot: &Rc<RefCell<WebTabSlot>>, opt: &WebOptConfig) {
        let (wv, host, filter_state) = {
            let b = slot.borrow();
            if b.closed {
                return;
            }
            if b.is_suspended.load(Ordering::Relaxed) || b.suspend_pending.load(Ordering::Relaxed) {
                // Defer to wake-up so sleeping tabs also pick up newly compiled/updated cosmetic CSS & filters
                // without discarding any previously queued reload_after flag!
                let mut pend = b.pending_live_opts.borrow_mut();
                let prev_reload = pend.as_ref().map(|(_, r)| *r).unwrap_or(false);
                *pend = Some((opt.clone(), prev_reload));
                return;
            }
            let Some(wv) = b.webview.clone() else {
                return;
            };
            let h = b.current_host.borrow().clone();
            (wv, h, b.filter_mode.clone())
        };
        let eff_host = if host.is_empty() {
            current_webview_host(&wv)
        } else {
            host
        };
        let site_ab = opt.is_adblock_active_for_host(&eff_host);
        unsafe {
            sync_web_resource_filters(&wv, &filter_state, site_ab, &eff_host);
        }
        inject_cosmetic_css(&wv, &eff_host, opt);
    }

    pub fn close_rc(slot: &Rc<RefCell<WebTabSlot>>) {
        let (ctl, host) = {
            let mut b = slot.borrow_mut();
            b.closed = true;
            b.visible = false;
            b.is_fullscreen = false;
            b.last_applied_bounds = None;
            b.last_applied_visible = None;
            b.suspend_gen.fetch_add(1, Ordering::SeqCst);
            b.is_suspended.store(false, Ordering::Relaxed);
            b.suspend_pending.store(false, Ordering::Relaxed);
            b.webview = None;
            let ctl = b.controller.take();
            let host = b.host_hwnd;
            b.host_hwnd = HWND::default();
            (ctl, host)
        };
        if let Some(ctl) = ctl {
            run_or_defer_com(move || unsafe {
                let _ = ctl.Close();
            });
        }
        if !host.0.is_null() {
            unsafe {
                let _ = DestroyWindow(host);
            }
        }
    }

    pub fn close(&mut self) {
        self.closed = true;
        self.visible = false;
        self.is_fullscreen = false;
        self.last_applied_bounds = None;
        self.last_applied_visible = None;
        self.suspend_gen.fetch_add(1, Ordering::SeqCst);
        self.is_suspended.store(false, Ordering::Relaxed);
        self.suspend_pending.store(false, Ordering::Relaxed);
        if let Some(ctl) = self.controller.take() {
            run_or_defer_com(move || unsafe {
                let _ = ctl.Close();
            });
        }
        self.webview = None;
        if !self.host_hwnd.0.is_null() {
            unsafe {
                let _ = DestroyWindow(self.host_hwnd);
            }
            self.host_hwnd = HWND::default();
        }
    }
}

/// Lazy Shared WebView2 Engine:
/// - Zero RAM / zero DLL loaded until a built-in Web tab is opened.
/// - Shares ONE single `ICoreWebView2Environment` across all Web tabs (saves ~400-800 MB RAM).
/// - Dedicated WebView2-only AdBlock (ABPVN + uBlock Origin + EasyList), SponsorBlock (k-anonymity),
///   YouTube Codec controller, Ambient Mode killer, off-screen social feed video pauser, and HTML5 Fullscreen.
#[derive(Clone)]
pub struct SharedWebEngine {
    hub_hwnd: HWND,
    env: Rc<RefCell<Option<ICoreWebView2Environment>>>,
    env_gen: Rc<RefCell<u32>>,
    env_language: Rc<RefCell<Option<String>>>,
    browser_pid: Rc<RefCell<u32>>,
    last_released_pid: Rc<RefCell<u32>>,
    waiting_pid: Rc<RefCell<u32>>,
    initializing: Rc<RefCell<bool>>,
    last_error: Rc<RefCell<Option<String>>>,
    pending_slots: Rc<RefCell<Vec<Rc<RefCell<WebTabSlot>>>>>,
    opts: Rc<RefCell<WebOptConfig>>,
    sb_queue: Arc<Mutex<VecDeque<(String, String)>>>,
    cosmetic_queue: Arc<Mutex<VecDeque<(String, String)>>>,
    new_tab_queue: Arc<Mutex<VecDeque<NewWebTabRequest>>>,
    web_eff_gen: Arc<AtomicU32>,
    web_eff_lock: Arc<Mutex<()>>,
}

impl SharedWebEngine {
    pub fn new(hub_hwnd: HWND, cfg: &HubConfig) -> Self {
        Self {
            hub_hwnd,
            env: Rc::new(RefCell::new(None)),
            env_gen: Rc::new(RefCell::new(0)),
            env_language: Rc::new(RefCell::new(None)),
            browser_pid: Rc::new(RefCell::new(0)),
            last_released_pid: Rc::new(RefCell::new(0)),
            waiting_pid: Rc::new(RefCell::new(0)),
            initializing: Rc::new(RefCell::new(false)),
            last_error: Rc::new(RefCell::new(None)),
            pending_slots: Rc::new(RefCell::new(Vec::new())),
            opts: Rc::new(RefCell::new(WebOptConfig::from_hub_config(cfg))),
            sb_queue: Arc::new(Mutex::new(VecDeque::new())),
            cosmetic_queue: Arc::new(Mutex::new(VecDeque::new())),
            new_tab_queue: Arc::new(Mutex::new(VecDeque::new())),
            web_eff_gen: Arc::new(AtomicU32::new(0)),
            web_eff_lock: Arc::new(Mutex::new(())),
        }
    }

    /// True per-renderer Windows 11 EcoQoS + Working Set Trimming via `ICoreWebView2Environment13::GetProcessExtendedInfos`:
    /// - Keeps SharedWebView2 Browser/GPU/Utility broker processes at `NORMAL_PRIORITY_CLASS` whenever Hub is visible
    ///   (so switching from Stream Tube/Home back to Messenger/Facebook NEVER stalls on throttled COM IPC!).
    /// - When Hub is minimized/hidden to tray & silent: gently trims Browser/GPU (preserving NORMAL priority) and
    ///   aggressively EcoQoS-trims all renderers (~450 MB -> ~40-90 MB WS).
    /// - When Hub is visible: trims & EcoQoS-throttles ONLY inactive background renderer PIDs after idle debounce!
    pub fn sync_process_efficiency(
        &self,
        live_frame_ids: Vec<u32>,
        any_web_visible: bool,
        any_web_audio: bool,
        hub_visible: bool,
        trim_bg_now: bool,
    ) {
        let my_gen = self.web_eff_gen.fetch_add(1, Ordering::SeqCst).wrapping_add(1);
        let env_opt = self.env.borrow().clone();
        let Some(env) = env_opt else {
            return;
        };
        let Ok(env13) = env.cast::<ICoreWebView2Environment13>() else {
            return;
        };
        let gen_arc = self.web_eff_gen.clone();
        let lock_arc = self.web_eff_lock.clone();
        let all_hidden_silent = !any_web_visible && !any_web_audio;
        if all_hidden_silent && !hub_visible && !trim_bg_now {
            return;
        }

        let handler: ICoreWebView2GetProcessExtendedInfosCompletedHandler =
            GetProcessExtendedInfosCompletedHandler::create(Box::new(move |hr, coll_opt| {
                if hr.is_err() || gen_arc.load(Ordering::SeqCst) != my_gen {
                    return Ok(());
                }
                let Some(coll) = coll_opt else {
                    return Ok(());
                };
                let mut normal_pids: Vec<u32> = Vec::new();
                let mut bg_gentle_pids: Vec<u32> = Vec::new();
                let mut bg_eco_pids: Vec<u32> = Vec::new();
                unsafe {
                    let mut count = 0u32;
                    if coll.Count(&mut count).is_err() {
                        return Ok(());
                    }
                    for i in 0..count {
                        let Ok(ext) = coll.GetValueAtIndex(i) else {
                            continue;
                        };
                        let Ok(pinfo) = ext.ProcessInfo() else {
                            continue;
                        };
                        let mut pid_i = 0i32;
                        let mut kind = COREWEBVIEW2_PROCESS_KIND(0);
                        if pinfo.ProcessId(&mut pid_i).is_err() || pid_i <= 0 {
                            continue;
                        }
                        let _ = pinfo.Kind(&mut kind);
                        let pid = pid_i as u32;

                        if kind != COREWEBVIEW2_PROCESS_KIND_RENDERER {
                            // Keep Browser, GPU, Utility, Audio broker processes responsive whenever Hub is visible
                            // or any web tab is active/audible; when Hub is hidden/minimized & silent, apply gentle
                            // Working Set trim WITHOUT lowering to BELOW_NORMAL so restore never stalls COM IPC!
                            if hub_visible || !all_hidden_silent {
                                normal_pids.push(pid);
                            } else if trim_bg_now {
                                bg_gentle_pids.push(pid);
                            }
                            continue;
                        }

                        if all_hidden_silent {
                            if trim_bg_now {
                                bg_eco_pids.push(pid);
                            }
                            continue;
                        }

                        // Check if this renderer hosts ANY frame belonging to an active/audible tab (walk up parent frames!)
                        let mut hosts_live = false;
                        if !live_frame_ids.is_empty() {
                            if let Ok(frames) = ext.AssociatedFrameInfos() {
                                if let Ok(iter) = frames.GetIterator() {
                                    let mut has = BOOL(0);
                                    while iter.HasCurrent(&mut has).is_ok() && has.as_bool() {
                                        if let Ok(fi) = iter.GetCurrent() {
                                            let mut cur = Some(fi);
                                            for _ in 0..8 {
                                                let Some(f_now) = cur.take() else { break };
                                                if let Ok(fi2) = f_now.cast::<ICoreWebView2FrameInfo2>() {
                                                    let mut fid = 0u32;
                                                    if fi2.FrameId(&mut fid).is_ok()
                                                        && fid != 0
                                                        && live_frame_ids.contains(&fid)
                                                    {
                                                        hosts_live = true;
                                                        break;
                                                    }
                                                    cur = fi2.ParentFrameInfo().ok();
                                                }
                                            }
                                        }
                                        if hosts_live {
                                            break;
                                        }
                                        let mut moved = BOOL(0);
                                        if iter.MoveNext(&mut moved).is_err() || !moved.as_bool() {
                                            break;
                                        }
                                    }
                                }
                            }
                        }
                        if hosts_live {
                            normal_pids.push(pid);
                        } else if trim_bg_now {
                            bg_eco_pids.push(pid);
                        }
                    }
                }
                if normal_pids.is_empty() && bg_gentle_pids.is_empty() && bg_eco_pids.is_empty() {
                    return Ok(());
                }
                let g_bg = gen_arc.clone();
                let l_bg = lock_arc.clone();
                std::thread::spawn(move || {
                    if !normal_pids.is_empty() || !bg_eco_pids.is_empty() {
                        crate::sys::apply_pids_efficiency(
                            &normal_pids,
                            &bg_eco_pids,
                            false,
                            Some((&g_bg, my_gen)),
                            Some(&l_bg),
                        );
                    }
                    if !bg_gentle_pids.is_empty() {
                        crate::sys::apply_pids_efficiency(
                            &[],
                            &bg_gentle_pids,
                            true,
                            Some((&g_bg, my_gen)),
                            Some(&l_bg),
                        );
                    }
                });
                Ok(())
            }));
        unsafe {
            let _ = env13.GetProcessExtendedInfos(&handler);
        }
    }

    pub fn browser_pid(&self) -> u32 {
        *self.browser_pid.borrow()
    }

    /// Asynchronously queries `ICoreWebView2Environment13::GetProcessExtendedInfos` to map every
    /// `SharedWebView2` process (`pid`, `kind`, associated `frame_ids`) for the live Resource Monitor.
    pub fn query_process_infos_async<F: FnOnce(Vec<(u32, i32, Vec<u32>)>) + 'static>(
        &self,
        on_done: F,
    ) {
        let env_opt = self.env.borrow().clone();
        let Some(env) = env_opt else {
            on_done(Vec::new());
            return;
        };
        let Ok(env13) = env.cast::<ICoreWebView2Environment13>() else {
            on_done(Vec::new());
            return;
        };
        let mut cb_opt = Some(on_done);
        let handler: ICoreWebView2GetProcessExtendedInfosCompletedHandler =
            GetProcessExtendedInfosCompletedHandler::create(Box::new(move |hr, coll_opt| {
                let mut out = Vec::new();
                if hr.is_ok() {
                    if let Some(coll) = coll_opt {
                        unsafe {
                            let mut count = 0u32;
                            if coll.Count(&mut count).is_ok() {
                                for i in 0..count {
                                    let Ok(ext) = coll.GetValueAtIndex(i) else { continue };
                                    let Ok(pinfo) = ext.ProcessInfo() else { continue };
                                    let mut pid_i = 0i32;
                                    let mut kind = COREWEBVIEW2_PROCESS_KIND(0);
                                    if pinfo.ProcessId(&mut pid_i).is_err() || pid_i <= 0 {
                                        continue;
                                    }
                                    let _ = pinfo.Kind(&mut kind);
                                    let mut fids = Vec::new();
                                    if kind == COREWEBVIEW2_PROCESS_KIND_RENDERER {
                                        if let Ok(frames) = ext.AssociatedFrameInfos() {
                                            if let Ok(iter) = frames.GetIterator() {
                                                let mut has = BOOL(0);
                                                while iter.HasCurrent(&mut has).is_ok() && has.as_bool() {
                                                    if let Ok(fi) = iter.GetCurrent() {
                                                        let mut cur = Some(fi);
                                                        for _ in 0..8 {
                                                            let Some(f_now) = cur.take() else { break };
                                                            if let Ok(fi2) = f_now.cast::<ICoreWebView2FrameInfo2>() {
                                                                let mut fid = 0u32;
                                                                if fi2.FrameId(&mut fid).is_ok()
                                                                    && fid != 0
                                                                    && !fids.contains(&fid)
                                                                {
                                                                    fids.push(fid);
                                                                }
                                                                cur = fi2.ParentFrameInfo().ok();
                                                            }
                                                        }
                                                    }
                                                    let mut moved = BOOL(0);
                                                    if iter.MoveNext(&mut moved).is_err() || !moved.as_bool() {
                                                        break;
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    out.push((pid_i as u32, kind.0, fids));
                                }
                            }
                        }
                    }
                }
                if let Some(cb) = cb_opt.take() {
                    cb(out);
                }
                Ok(())
            }));
        unsafe {
            let _ = env13.GetProcessExtendedInfos(&handler);
        }
    }

    /// Drops the shared ICoreWebView2Environment COM reference on clean app exit or idle grace expiry
    /// so msedgewebview2.exe flushes cleanly and any in-flight environment creation callback is invalidated.
    /// Records `last_released_pid` so any rapid reopen waits asynchronously for UDF unlock before recreating.
    pub fn shutdown_release_env(&self) {
        {
            let mut g = self.env_gen.borrow_mut();
            *g = g.wrapping_add(1);
        }
        let prev = *self.browser_pid.borrow();
        if prev != 0 {
            *self.last_released_pid.borrow_mut() = prev;
        }
        self.pending_slots.borrow_mut().clear();
        *self.env.borrow_mut() = None;
        *self.env_language.borrow_mut() = None;
        *self.browser_pid.borrow_mut() = 0;
        *self.initializing.borrow_mut() = false;
        *self.last_error.borrow_mut() = None;
    }

    /// Returns true if an active/initializing WebView2 environment was started with a different
    /// language than currently configured in `opts.app_language`.
    pub fn is_env_language_stale(&self) -> bool {
        let Some(ref active_lang) = *self.env_language.borrow() else {
            return false;
        };
        let desired = &self.opts.borrow().app_language;
        !active_lang.eq_ignore_ascii_case(desired)
    }

    /// Called on UI thread once the previously released `msedgewebview2.exe` browser process exits.
    pub fn on_prev_browser_exited(&self, pid: u32) {
        if *self.waiting_pid.borrow() == pid {
            *self.waiting_pid.borrow_mut() = 0;
        }
        if *self.last_released_pid.borrow() == pid {
            *self.last_released_pid.borrow_mut() = 0;
        }
        self.pending_slots
            .borrow_mut()
            .retain(|s| {
                let b = s.borrow();
                !b.closed && b.error.is_none()
            });
        if !self.pending_slots.borrow().is_empty() {
            self.ensure_env_started();
        }
    }

    pub fn take_pending_sb_messages(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        if let Ok(mut q) = self.sb_queue.lock() {
            while let Some(item) = q.pop_front() {
                out.push(item);
            }
        }
        out
    }

    pub fn take_pending_cosmetic_picks(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        if let Ok(mut q) = self.cosmetic_queue.lock() {
            while let Some(item) = q.pop_front() {
                out.push(item);
            }
        }
        out
    }

    pub fn take_pending_new_tabs(&self) -> Vec<NewWebTabRequest> {
        let mut out = Vec::new();
        if let Ok(mut q) = self.new_tab_queue.lock() {
            while let Some(item) = q.pop_front() {
                out.push(item);
            }
        }
        out
    }

    pub fn update_options(&self, cfg: &HubConfig) {
        *self.opts.borrow_mut() = WebOptConfig::from_hub_config(cfg);
        ensure_adblock_warmed_if_enabled(cfg.web_adblock_enabled, self.hub_hwnd);
    }

    pub fn current_options(&self) -> WebOptConfig {
        self.opts.borrow().clone()
    }

    #[allow(dead_code)]
    pub fn is_loaded(&self) -> bool {
        self.env.borrow().is_some()
    }

    #[allow(dead_code)]
    pub fn engine_ram_bytes(&self, slots: &[Rc<RefCell<WebTabSlot>>]) -> u64 {
        for s in slots {
            let pid = WebTabSlot::browser_pid_rc(s);
            if pid != 0 {
                return get_process_tree_working_set_bytes(pid);
            }
        }
        0
    }

    pub fn reset_dead_environment(&self) {
        {
            let mut g = self.env_gen.borrow_mut();
            *g = g.wrapping_add(1);
        }
        let prev = *self.browser_pid.borrow();
        if prev != 0 {
            *self.last_released_pid.borrow_mut() = prev;
        }
        self.pending_slots.borrow_mut().clear();
        *self.env.borrow_mut() = None;
        *self.env_language.borrow_mut() = None;
        *self.browser_pid.borrow_mut() = 0;
        *self.initializing.borrow_mut() = false;
        *self.last_error.borrow_mut() = None;
    }

    pub fn create_tab_slot(
        &self,
        tab_id: &str,
        url: &str,
        parent_hwnd: HWND,
        bounds: RECT,
        visible: bool,
        is_ephemeral: bool,
    ) -> Rc<RefCell<WebTabSlot>> {
        // Create dark child host HIDDEN initially so hub_hwnd's Direct2D "Đang mở..." loading & Error/Retry UI
        // is never obscured by a blank child window before WebView2 finishes initializing!
        let host_hwnd = unsafe {
            let hinst = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
            let cls = to_wide(WEB_HOST_CLS);
            WEB_HOST_CLS_ONCE.call_once(|| {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(web_host_wnd_proc),
                    hInstance: hinst.into(),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    hbrBackground: CreateSolidBrush(COLORREF(0x001B_1818)),
                    lpszClassName: PCWSTR(cls.as_ptr()),
                    ..Default::default()
                };
                let _ = RegisterClassExW(&wc);
            });
            CreateWindowExW(
                Default::default(),
                PCWSTR(cls.as_ptr()),
                PCWSTR::null(),
                WS_CHILD | WS_CLIPCHILDREN,
                bounds.left,
                bounds.top,
                (bounds.right - bounds.left).max(1),
                (bounds.bottom - bounds.top).max(1),
                parent_hwnd,
                None,
                hinst,
                None,
            )
            .unwrap_or(HWND::default())
        };

        let slot_id = NEXT_SLOT_ID.fetch_add(1, Ordering::Relaxed);
        let init_host = extract_http_host(url);
        let slot = Rc::new(RefCell::new(WebTabSlot {
            slot_id,
            tab_id: tab_id.to_string(),
            url: url.to_string(),
            hub_hwnd: self.hub_hwnd,
            host_hwnd,
            controller: None,
            webview: None,
            doc_script_ids: Rc::new(RefCell::new(Vec::new())),
            doc_script_gen: Rc::new(RefCell::new(0)),
            filter_mode: Rc::new(RefCell::new(AdblockFilterState::default())),
            app_origin_host: Rc::new(RefCell::new(init_host.clone())),
            current_host: Rc::new(RefCell::new(init_host)),
            live_url: Rc::new(RefCell::new(url.to_string())),
            is_messenger_tab: Rc::new(RefCell::new(messenger::is_messenger_url(url))),
            messenger_unread_override: Arc::new(AtomicI32::new(-1)),
            blocked_count: Arc::new(AtomicU32::new(0)),
            recent_blocked: Arc::new(Mutex::new(VecDeque::new())),
            last_block_notify_ms: Arc::new(AtomicU64::new(0)),
            picker_armed: Arc::new(AtomicBool::new(false)),
            pending_live_opts: RefCell::new(None),
            is_suspended: Arc::new(AtomicBool::new(false)),
            suspend_pending: Arc::new(AtomicBool::new(false)),
            suspend_gen: Arc::new(AtomicU32::new(0)),
            suspend_failed_at: Arc::new(Mutex::new(None)),
            visible_atomic: Arc::new(AtomicBool::new(visible)),
            was_ever_visible: Arc::new(AtomicBool::new(false)),
            is_ephemeral,
            is_muted: false,
            is_playing_audio: false,
            is_fullscreen: false,
            last_title: String::new(),
            error: None,
            bounds,
            visible,
            closed: false,
            last_applied_bounds: None,
            last_applied_visible: None,
            last_low_memory: None,
        }));

        let existing_env = self.env.borrow().clone();
        if let Some(env) = existing_env {
            self.spawn_controller_for_slot(&env, slot.clone());
        } else {
            self.pending_slots.borrow_mut().push(slot.clone());
            self.ensure_env_started();
        }

        // Kick off non-blocking AdBlock warmup AFTER ensure_env_started() so msedgewebview2.exe boot
        // overlaps the off-thread 6-list parse with 0 ms UI stall!
        ensure_adblock_warmed_if_enabled(self.opts.borrow().adblock_enabled, self.hub_hwnd);
        slot
    }

    pub fn flush_pending(&self) {
        let maybe_env = self.env.borrow().clone();
        let maybe_err = self.last_error.borrow().clone();
        let slots: Vec<_> = self.pending_slots.borrow_mut().drain(..).collect();
        for slot in slots {
            let skip = {
                let b = slot.borrow();
                b.closed || b.error.is_some()
            };
            if skip {
                continue;
            }
            if let Some(ref env) = maybe_env {
                self.spawn_controller_for_slot(env, slot);
            } else if let Some(ref err) = maybe_err {
                slot.borrow_mut().error = Some(err.clone());
                WebTabSlot::apply_bounds_and_visibility_rc(&slot);
            }
        }
    }

    fn ensure_env_started(&self) {
        let already = self.env.borrow().is_some() || *self.initializing.borrow();
        if already {
            return;
        }
        // If a recently released msedgewebview2.exe is still flushing/exiting on the same UDF,
        // wait asynchronously off-thread until it terminates so CreateCoreWebView2Environment never fails with 0x8007139F!
        let prev_pid = *self.last_released_pid.borrow();
        if prev_pid != 0 {
            if !crate::sys::wait_pid_exit(prev_pid, 0) {
                if *self.waiting_pid.borrow() != prev_pid {
                    *self.waiting_pid.borrow_mut() = prev_pid;
                    let hub_raw = self.hub_hwnd.0 as isize;
                    std::thread::spawn(move || {
                        let _ = crate::sys::wait_pid_exit(prev_pid, 5000);
                        unsafe {
                            let _ = PostMessageW(
                                HWND(hub_raw as *mut _),
                                WM_WEBVIEW_PREV_EXITED,
                                WPARAM(prev_pid as usize),
                                LPARAM(0),
                            );
                        }
                    });
                }
                return;
            }
            *self.last_released_pid.borrow_mut() = 0;
        }
        *self.initializing.borrow_mut() = true;
        *self.last_error.borrow_mut() = None;
        let my_gen = {
            let mut g = self.env_gen.borrow_mut();
            *g = g.wrapping_add(1);
            *g
        };

        let Some(create_fn) = load_webview2_loader_fn() else {
            *self.initializing.borrow_mut() = false;
            *self.last_error.borrow_mut() =
                Some("Thiếu WebView2Loader.dll bên cạnh RustHub.exe.".into());
            unsafe {
                let _ = PostMessageW(self.hub_hwnd, WM_WEBVIEW_ENV_READY, WPARAM(0), LPARAM(0));
            }
            return;
        };

        let user_data = HubConfig::shared_webview_data_dir();
        let _ = std::fs::create_dir_all(&user_data);
        let udf_w = to_wide(&user_data.to_string_lossy());

        let env_cell = self.env.clone();
        let gen_cell = self.env_gen.clone();
        let env_lang_cell = self.env_language.clone();
        let init_cell = self.initializing.clone();
        let err_cell = self.last_error.clone();
        let hub = self.hub_hwnd;

        let handler: ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler =
            CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |hr, env_opt| {
                // Guard against stale async env creation after shutdown_release_env() or reset_dead_environment()!
                if *gen_cell.borrow() != my_gen {
                    drop(env_opt);
                    return Ok(());
                }
                *init_cell.borrow_mut() = false;
                if let Err(e) = hr {
                    *env_lang_cell.borrow_mut() = None;
                    *err_cell.borrow_mut() = Some(format!("WebView2 lỗi khởi tạo: {e}"));
                } else if let Some(e) = env_opt {
                    *env_cell.borrow_mut() = Some(e);
                } else {
                    *env_lang_cell.borrow_mut() = None;
                    *err_cell.borrow_mut() = Some("Không tạo được WebView2 Environment.".into());
                }
                unsafe {
                    let _ = PostMessageW(hub, WM_WEBVIEW_ENV_READY, WPARAM(0), LPARAM(0));
                }
                Ok(())
            }));

        // Pass Chromium optimization flags + default locale (Vietnamese `vi-VN` by default!) via COM `CoreWebView2EnvironmentOptions`
        // + sync existing `EBWebView\Default\Preferences` `intl` before launch so sites immediately serve Vietnamese!
        let app_lang = self.opts.borrow().app_language.clone();
        *self.env_language.borrow_mut() = Some(app_lang.clone());
        let lang_spec = HubConfig::webview_language_spec_for(&app_lang);
        HubConfig::sync_webview_profile_language(
            &user_data,
            lang_spec.map(|s| s.2),
            lang_spec.is_none(),
        );
        let browser_args = match lang_spec {
            Some((_, cli_lang, accept_langs, _, _)) => {
                format!("{SHARED_WEBVIEW_BROWSER_ARGS} --lang={cli_lang} --accept-lang={accept_langs}")
            }
            None => SHARED_WEBVIEW_BROWSER_ARGS.to_string(),
        };
        let options_impl = CoreWebView2EnvironmentOptions::default();
        unsafe {
            options_impl.set_additional_browser_arguments(browser_args);
            if let Some((wv2_lang, _, _, _, _)) = lang_spec {
                options_impl.set_language(wv2_lang.to_string());
            }
            options_impl.set_allow_single_sign_on_using_os_primary_account(true);
        }
        let options_iface: ICoreWebView2EnvironmentOptions = options_impl.into();

        let init_c = self.initializing.clone();
        let lang_c = self.env_language.clone();
        let err_c = self.last_error.clone();
        let env_gen_c = self.env_gen.clone();
        let gen_snap = *self.env_gen.borrow();
        let hub_hwnd = self.hub_hwnd;
        run_or_defer_com(move || unsafe {
            if *env_gen_c.borrow() != gen_snap || !*init_c.borrow() {
                return;
            }
            let hr = create_fn(
                PCWSTR::null(),
                PCWSTR(udf_w.as_ptr()),
                options_iface.as_raw(),
                handler.as_raw(),
            );
            if hr.is_err() {
                *init_c.borrow_mut() = false;
                *lang_c.borrow_mut() = None;
                *err_c.borrow_mut() =
                    Some(format!("CreateCoreWebView2Environment lỗi: 0x{:08X}", hr.0));
                let _ = PostMessageW(hub_hwnd, WM_WEBVIEW_ENV_READY, WPARAM(0), LPARAM(0));
            }
        });
    }

    fn spawn_controller_for_slot(
        &self,
        env: &ICoreWebView2Environment,
        slot: Rc<RefCell<WebTabSlot>>,
    ) {
        let (closed, target_hwnd, tab_id_cb, slot_id) = {
            let b = slot.borrow();
            (b.closed, b.host_hwnd, b.tab_id.clone(), b.slot_id)
        };
        // Never attach to hub_hwnd if slot was closed before init completed!
        if closed || target_hwnd.0.is_null() {
            return;
        }
        let hub = self.hub_hwnd;
        let slot_cb = slot.clone();
        let opts_cb = self.opts.clone();
        let env_cb = env.clone();
        let sb_queue_cb = self.sb_queue.clone();
        let cosmetic_queue_cb = self.cosmetic_queue.clone();
        let new_tab_queue_cb = self.new_tab_queue.clone();
        let bpid_cb = self.browser_pid.clone();

        let handler: ICoreWebView2CreateCoreWebView2ControllerCompletedHandler =
            CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |hr, ctl_opt| {
                // Snapshot slot metadata & drop RefCell borrow BEFORE invoking any COM STA methods (zero re-entrancy hazard!)
                let snap = {
                    let b = slot_cb.borrow();
                    (
                        b.closed,
                        b.bounds,
                        b.url.clone(),
                        b.doc_script_ids.clone(),
                        b.doc_script_gen.clone(),
                        b.filter_mode.clone(),
                        b.app_origin_host.clone(),
                        b.current_host.clone(),
                        b.live_url.clone(),
                        b.is_messenger_tab.clone(),
                        b.messenger_unread_override.clone(),
                        b.blocked_count.clone(),
                        b.recent_blocked.clone(),
                        b.last_block_notify_ms.clone(),
                        b.picker_armed.clone(),
                        b.was_ever_visible.clone(),
                        b.is_ephemeral,
                        b.visible_atomic.clone(),
                    )
                };
                if snap.0 {
                    // Tab was closed while CreateCoreWebView2Controller was in flight -> close COM controller immediately!
                    if let Some(ctl) = ctl_opt {
                        unsafe {
                            let _ = ctl.Close();
                        }
                    }
                    return Ok(());
                }
                if let Err(e) = hr {
                    slot_cb.borrow_mut().error = Some(format!("Lỗi tạo WebView2 tab: {e}"));
                    WebTabSlot::apply_bounds_and_visibility_rc(&slot_cb);
                    // Clear dead SharedWebEngine.env if the shared msedgewebview2.exe process has exited
                    let bpid = *bpid_cb.borrow();
                    if bpid == 0 || crate::sys::wait_pid_exit(bpid, 0) {
                        unsafe {
                            let _ = PostMessageW(hub, WM_WEBVIEW_BROWSER_EXITED, WPARAM(0), LPARAM(0));
                        }
                    }
                } else if let Some(ctl) = ctl_opt {
                    let bounds = snap.1;
                    let init_url = snap.2;
                    let doc_ids = snap.3;
                    let doc_gen = snap.4;
                    let filter_mode = snap.5;
                    let origin_host_cell = snap.6;
                    let cached_host = snap.7;
                    let live_url_cell = snap.8;
                    let is_messenger_cell = snap.9;
                    let msgr_unread = snap.10;
                    let blocked_count = snap.11;
                    let recent_blocked = snap.12;
                    let last_block_notify_ms = snap.13;
                    let picker_armed = snap.14;
                    let was_ever_visible = snap.15;
                    let is_ephemeral = snap.16;
                    let visible_atomic = snap.17;
                    let mut attached_wv: Option<ICoreWebView2> = None;
                    let mut attach_err: Option<String> = None;
                    unsafe {
                        let w = (bounds.right - bounds.left).max(1);
                        let h = (bounds.bottom - bounds.top).max(1);
                        let _ = ctl.SetBounds(RECT {
                            left: 0,
                            top: 0,
                            right: w,
                            bottom: h,
                        });
                        if let Ok(wv) = ctl.CoreWebView2() {
                            // Disable Edge WebView2's built-in Tracking Prevention so Google/YouTube/Meta SSO cookies
                            // share seamlessly across ALL WebView2 tabs (RustHub's native ABPVN/uBO/EasyList handles tracking blocks!)
                            if let Ok(wv13) = wv.cast::<ICoreWebView2_13>() {
                                if let Ok(profile) = wv13.Profile() {
                                    if let Ok(p3) = profile.cast::<ICoreWebView2Profile3>() {
                                        let _ = p3.SetPreferredTrackingPreventionLevel(
                                            COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_NONE,
                                        );
                                    }
                                }
                            }
                            if let Ok(settings) = wv.Settings() {
                                let _ = settings.SetAreDefaultContextMenusEnabled(true);
                                let _ = settings.SetAreDevToolsEnabled(true);
                                let _ = settings.SetIsStatusBarEnabled(false);
                                let _ = settings.SetIsZoomControlEnabled(true);
                                if let Ok(s3) = settings.cast::<ICoreWebView2Settings3>() {
                                    let _ = s3.SetAreBrowserAcceleratorKeysEnabled(true);
                                }
                                if let Ok(s5) = settings.cast::<ICoreWebView2Settings5>() {
                                    let _ = s5.SetIsPinchZoomEnabled(true);
                                }
                                if let Ok(s6) = settings.cast::<ICoreWebView2Settings6>() {
                                    let _ = s6.SetIsSwipeNavigationEnabled(true);
                                }
                            }

                            let init_host = extract_http_host(&init_url);
                            *cached_host.borrow_mut() = init_host.clone();
                            *live_url_cell.borrow_mut() = init_url.clone();
                            let top_nav_url = live_url_cell;

                            // 1. Layer-1 Native Rust Network AdBlock (dual-mode: FastTargeted on YT/Meta = 0 IPC on video chunks; FullAbp on other sites!)
                            let cur_opt = opts_cb.borrow().clone();
                            let init_ab_on = cur_opt.is_adblock_active_for_host(&init_host);
                            sync_web_resource_filters(&wv, &filter_mode, init_ab_on, &init_host);
                            attach_network_adblocker(
                                &wv,
                                &env_cb,
                                opts_cb.clone(),
                                cached_host.clone(),
                                top_nav_url.clone(),
                                blocked_count.clone(),
                                recent_blocked.clone(),
                                last_block_notify_ms.clone(),
                                slot_id,
                                hub,
                            );

                            // 2. Layer-3 Per-Host Cosmetic CSS Injection + Navigation/SPA SourceChanged + Dynamic Filter Mode Sync
                            attach_cosmetic_and_source_tracker(
                                &wv,
                                opts_cb.clone(),
                                cached_host.clone(),
                                top_nav_url,
                                filter_mode,
                                blocked_count.clone(),
                                recent_blocked.clone(),
                                picker_armed.clone(),
                                msgr_unread.clone(),
                                visible_atomic.clone(),
                                is_ephemeral,
                                slot_id,
                                hub,
                            );

                            // 3. Open middle-click / Ctrl+Click links in a new Shared-WebView2 Hub tab (OS Raw Input),
                            //    keep regular target="_blank" links cleanly inside the tab (or external for Messenger non-chat),
                            //    drop ad popups, and preserve OAuth/Call popups!
                            attach_new_window_handler(
                                &wv,
                                opts_cb.clone(),
                                cached_host.clone(),
                                is_messenger_cell.clone(),
                                visible_atomic,
                                new_tab_queue_cb.clone(),
                                blocked_count.clone(),
                                recent_blocked.clone(),
                                last_block_notify_ms.clone(),
                                slot_id,
                                hub,
                            );

                            // 4. Unified WebMessage bridge (SponsorBlock k-anonymity + AdBlock telemetry + Element Picker + Messenger unread + Notification focus)
                            attach_web_message_bridge(
                                &wv,
                                tab_id_cb.clone(),
                                slot_id,
                                hub,
                                opts_cb.clone(),
                                cached_host.clone(),
                                is_messenger_cell.clone(),
                                msgr_unread,
                                sb_queue_cb.clone(),
                                cosmetic_queue_cb.clone(),
                                picker_armed,
                                blocked_count,
                                recent_blocked,
                                last_block_notify_ms,
                            );

                            // 5. Same-site HTTPS notification (configured app origin only) / visible-tab autoplay / user-gesture clipboard permission handler
                            attach_permission_handler(
                                &wv,
                                origin_host_cell.clone(),
                                cached_host.clone(),
                                is_messenger_cell.clone(),
                                was_ever_visible,
                                is_ephemeral,
                            );

                            // 5b. Native DND / Quiet Hours notification gate (suppress floating OS toasts while allowing chime)
                            attach_notification_handler(&wv, slot_cb.clone(), is_messenger_cell.clone(), hub);

                            // 6. Native browser HTML5 Fullscreen (carries exact slot_id!)
                            attach_fullscreen_handler(&wv, slot_cb.clone(), slot_id, hub);

                            // 7. Live site favicon capture (caches crisp PNG logos even for login-gated/intranet web apps!)
                            attach_favicon_handler(&wv, slot_cb.clone(), origin_host_cell, cached_host, is_messenger_cell.clone(), hub);

                            // 8. Push-based DocumentTitle / PlayingAudio / Muted events (ZERO 1.6s polling COM IPC!)
                            attach_tab_state_handlers(&wv, slot_cb.clone(), slot_id, hub);

                            // 9. Renderer & BrowserProcessExited crash recovery -> clean error + working Retry button
                            attach_process_failed_handler(&wv, slot_cb.clone(), slot_id, hub);

                            // 10. Register Layer-2 Document-Start Script and invoke initial Navigate() strictly INSIDE
                            // its completion handler so codec hooks, ad JSON scrubber, SponsorBlock, and Messenger Desktop Mode
                            // ALWAYS execute before the first document byte parses!
                            let is_msgr_now = *is_messenger_cell.borrow();
                            register_document_start_script(
                                &wv,
                                &cur_opt,
                                is_msgr_now,
                                is_ephemeral,
                                false,
                                doc_ids,
                                doc_gen,
                                PostScriptAction::Navigate(slot_cb.clone()),
                            );
                            let mut pid = 0u32;
                            if wv.BrowserProcessId(&mut pid).is_ok() && pid != 0 {
                                *bpid_cb.borrow_mut() = pid;
                                crate::sys::assign_pid_to_hub_job(pid);
                            }
                            attached_wv = Some(wv);
                        } else {
                            attach_err = Some("Không lấy được CoreWebView2 interface.".into());
                        }
                    }
                    // Commit handles under a brief non-COM borrow; if closed during async setup, close controller cleanly!
                    let closed_now = {
                        let mut b = slot_cb.borrow_mut();
                        if b.closed {
                            true
                        } else {
                            if let Some(err) = attach_err {
                                b.error = Some(err);
                            }
                            b.webview = attached_wv;
                            b.controller = Some(ctl.clone());
                            b.last_applied_bounds = None;
                            b.last_applied_visible = None;
                            false
                        }
                    };
                    if closed_now {
                        unsafe {
                            let _ = ctl.Close();
                        }
                        return Ok(());
                    }
                    WebTabSlot::apply_bounds_and_visibility_rc(&slot_cb);
                } else {
                    slot_cb.borrow_mut().error = Some("Không khởi tạo được WebView2 controller.".into());
                    WebTabSlot::apply_bounds_and_visibility_rc(&slot_cb);
                    let bpid = *bpid_cb.borrow();
                    if bpid == 0 || crate::sys::wait_pid_exit(bpid, 0) {
                        unsafe {
                            let _ = PostMessageW(hub, WM_WEBVIEW_BROWSER_EXITED, WPARAM(0), LPARAM(0));
                        }
                    }
                }
                unsafe {
                    let _ = PostMessageW(hub, WM_WEBVIEW_TAB_READY, WPARAM(slot_id as usize), LPARAM(0));
                }
                Ok(())
            }));

        let env_c = env.clone();
        let slot_run = slot.clone();
        run_or_defer_com(move || unsafe {
            if slot_run.borrow().closed {
                return;
            }
            if let Err(e) = env_c.CreateCoreWebView2Controller(target_hwnd, &handler) {
                // Handle synchronous COM failure (e.g. dead browser environment) -> never hang in "Đang mở..."!
                slot_run.borrow_mut().error = Some(format!("WebView2 controller lỗi đồng bộ: {e}"));
                WebTabSlot::apply_bounds_and_visibility_rc(&slot_run);
                let _ = PostMessageW(hub, WM_WEBVIEW_BROWSER_EXITED, WPARAM(0), LPARAM(0));
                let _ = PostMessageW(hub, WM_WEBVIEW_TAB_READY, WPARAM(slot_id as usize), LPARAM(0));
            }
        });
    }
}

#[derive(Clone)]
enum PostScriptAction {
    None,
    Navigate(Rc<RefCell<WebTabSlot>>),
    Reload,
}

#[allow(clippy::too_many_arguments)]
unsafe fn register_document_start_script(
    wv: &ICoreWebView2,
    opt: &WebOptConfig,
    is_messenger_tab: bool,
    is_ephemeral: bool,
    skip_bg_defer: bool,
    script_ids_cell: Rc<RefCell<Vec<String>>>,
    gen_cell: Rc<RefCell<u32>>,
    post_action: PostScriptAction,
) {
    let my_gen = {
        let mut g = gen_cell.borrow_mut();
        *g = g.wrapping_add(1);
        *g
    };
    let old_ids: Vec<String> = script_ids_cell.borrow_mut().drain(..).collect();
    for old_id in old_ids {
        let w_old = to_wide(&old_id);
        let _ = wv.RemoveScriptToExecuteOnDocumentCreated(PCWSTR(w_old.as_ptr()));
    }
    let boot_js = build_document_start_script(opt, is_messenger_tab, is_ephemeral, skip_bg_defer);
    let boot_w = to_wide(&boot_js);
    let ids_cb = script_ids_cell;
    let gen_cb = gen_cell;
    let wv_cb = wv.clone();
    let act_cb = post_action.clone();
    let handler: ICoreWebView2AddScriptToExecuteOnDocumentCreatedCompletedHandler =
        AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(move |hr, id_str| {
            if hr.is_ok() && !id_str.is_empty() {
                if *gen_cb.borrow() != my_gen {
                    // Superseded by a newer Settings save while registration was in flight -> remove immediately!
                    let w_stale = to_wide(&id_str);
                    let _ = wv_cb.RemoveScriptToExecuteOnDocumentCreated(PCWSTR(w_stale.as_ptr()));
                } else {
                    ids_cb.borrow_mut().push(id_str);
                }
            }
            match &act_cb {
                PostScriptAction::None => {}
                PostScriptAction::Navigate(slot_rc) => {
                    let target_url = {
                        let b = slot_rc.borrow();
                        if b.closed || b.url.is_empty() {
                            None
                        } else {
                            Some(b.url.clone())
                        }
                    };
                    if let Some(u) = target_url {
                        let w = to_wide(&u);
                        let _ = wv_cb.Navigate(PCWSTR(w.as_ptr()));
                    }
                }
                PostScriptAction::Reload => {
                    let _ = wv_cb.Reload();
                }
            }
            Ok(())
        }));
    if wv
        .AddScriptToExecuteOnDocumentCreated(PCWSTR(boot_w.as_ptr()), &handler)
        .is_err()
    {
        match post_action {
            PostScriptAction::None => {}
            PostScriptAction::Navigate(slot_rc) => {
                let target_url = {
                    let b = slot_rc.borrow();
                    if b.closed || b.url.is_empty() {
                        None
                    } else {
                        Some(b.url.clone())
                    }
                };
                if let Some(u) = target_url {
                    let w = to_wide(&u);
                    let _ = wv.Navigate(PCWSTR(w.as_ptr()));
                }
            }
            PostScriptAction::Reload => {
                let _ = wv.Reload();
            }
        }
    }
}

fn map_resource_context_bit(ctx: COREWEBVIEW2_WEB_RESOURCE_CONTEXT) -> u16 {
    if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT {
        adblock::RES_SCRIPT
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE {
        adblock::RES_IMAGE
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET {
        adblock::RES_STYLESHEET
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST
        || ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH
    {
        adblock::RES_XHR
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT {
        adblock::RES_SUBDOCUMENT
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT {
        adblock::RES_FONT
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA {
        adblock::RES_MEDIA
    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING {
        adblock::RES_PING
    } else {
        adblock::RES_OTHER
    }
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn summarize_blocked_label(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let clean: String = trimmed
        .chars()
        .filter(|c| !c.is_control())
        .take(120)
        .collect();
    if let Some(after) = clean
        .strip_prefix("https://")
        .or_else(|| clean.strip_prefix("http://"))
    {
        let no_query = after.split('?').next().unwrap_or(after);
        if no_query.chars().count() > 54 {
            let mut s: String = no_query.chars().take(51).collect();
            s.push_str("...");
            s
        } else {
            no_query.to_string()
        }
    } else if clean.chars().count() > 54 {
        let mut s: String = clean.chars().take(51).collect();
        s.push_str("...");
        s
    } else {
        clean
    }
}

fn record_tab_block_hit(
    blocked_count: &Arc<AtomicU32>,
    recent_blocked: &Arc<Mutex<VecDeque<String>>>,
    last_notify_ms: &Arc<AtomicU64>,
    slot_id: u32,
    hub_hwnd: HWND,
    raw_label: &str,
) {
    adblock::record_blocked_hit();
    let count = blocked_count.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
    let label = summarize_blocked_label(raw_label);
    if !label.is_empty() {
        if let Ok(mut q) = recent_blocked.lock() {
            if let Some(pos) = q.iter().position(|x| x == &label) {
                q.remove(pos);
            }
            q.push_front(label);
            while q.len() > 24 {
                q.pop_back();
            }
        }
    }
    // Always post immediately on the first blocked item (0 -> 1); coalesce rapid bursts to 250ms!
    let now = now_epoch_ms();
    let prev = last_notify_ms.load(Ordering::Relaxed);
    if count == 1 || now.saturating_sub(prev) >= 250 {
        last_notify_ms.store(now, Ordering::Relaxed);
        unsafe {
            let _ = PostMessageW(
                hub_hwnd,
                WM_WEBVIEW_TAB_STATE,
                WPARAM(slot_id as usize),
                LPARAM(3),
            );
        }
    }
}

fn is_youtube_probe(doc_host: &str, uri: &str) -> bool {
    if !adblock::host_matches_domain(doc_host, "youtube.com")
        && !adblock::host_matches_domain(doc_host, "youtu.be")
    {
        return false;
    }
    let u = uri.to_ascii_lowercase();
    u.contains("/pagead/")
        || u.contains("/youtubei/v1/player/ad_break")
        || u.contains("doubleclick.net")
        || u.contains("googlesyndication.com")
        || u.contains("googleadservices.com")
}

#[allow(clippy::too_many_arguments)]
unsafe fn attach_network_adblocker(
    wv: &ICoreWebView2,
    env: &ICoreWebView2Environment,
    opts: Rc<RefCell<WebOptConfig>>,
    cached_host: Rc<RefCell<String>>,
    top_nav_url: Rc<RefCell<String>>,
    blocked_count: Arc<AtomicU32>,
    recent_blocked: Arc<Mutex<VecDeque<String>>>,
    last_notify_ms: Arc<AtomicU64>,
    slot_id: u32,
    hub_hwnd: HWND,
) {
    let env_for_req = env.clone();
    let handler: ICoreWebView2WebResourceRequestedEventHandler =
        WebResourceRequestedEventHandler::create(Box::new(move |_sender, args| {
            let doc_host = cached_host.borrow().clone();
            if !opts.borrow().is_adblock_active_for_host(&doc_host) {
                return Ok(());
            }
            let Some(args) = args else {
                return Ok(());
            };
            let mut ctx = COREWEBVIEW2_WEB_RESOURCE_CONTEXT(0);
            let _ = args.ResourceContext(&mut ctx);

            let Ok(req) = args.Request() else {
                return Ok(());
            };
            let mut raw_uri = PWSTR::null();
            if req.Uri(&mut raw_uri).is_err() || raw_uri.0.is_null() {
                return Ok(());
            }
            let uri = raw_uri.to_string().unwrap_or_default();
            CoTaskMemFree(Some(raw_uri.0 as *const _));

            // Distinguish top-level main document navigation from third-party ad <iframe> subdocuments!
            if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT {
                let top_u = top_nav_url.borrow().clone();
                if uri == top_u {
                    return Ok(());
                }
                let uri_l = uri.to_ascii_lowercase();
                let req_h = adblock::extract_host(&uri_l);
                let top_l = top_u.to_ascii_lowercase();
                let top_h = adblock::extract_host(&top_l);
                if !top_h.is_empty() && adblock::host_matches_domain(req_h, top_h) {
                    return Ok(());
                }
            }

            let res_bit = map_resource_context_bit(ctx);
            let eng = adblock::get_or_load_engine();
            if eng.should_block(&uri, doc_host.as_str(), res_bit, false) {
                record_tab_block_hit(
                    &blocked_count,
                    &recent_blocked,
                    &last_notify_ms,
                    slot_id,
                    hub_hwnd,
                    &uri,
                );
                if is_youtube_probe(&doc_host, &uri) {
                    if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT {
                        let js_stub = b"window.adsbygoogle=window.adsbygoogle||{loaded:true,push:function(){}};";
                        let stream = unsafe { SHCreateMemStream(Some(js_stub.as_slice())) };
                        let reason = to_wide("OK");
                        let hdrs = to_wide("Access-Control-Allow-Origin: *\r\nContent-Type: application/javascript; charset=utf-8");
                        if let Ok(resp) = env_for_req.CreateWebResourceResponse(
                            stream.as_ref(),
                            200,
                            PCWSTR(reason.as_ptr()),
                            PCWSTR(hdrs.as_ptr()),
                        ) {
                            let _ = args.SetResponse(&resp);
                            return Ok(());
                        }
                    } else if ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST
                        || ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH
                    {
                        let json_stub = b"{}";
                        let stream = unsafe { SHCreateMemStream(Some(json_stub.as_slice())) };
                        let reason = to_wide("OK");
                        let hdrs = to_wide("Access-Control-Allow-Origin: *\r\nContent-Type: application/json; charset=utf-8");
                        if let Ok(resp) = env_for_req.CreateWebResourceResponse(
                            stream.as_ref(),
                            200,
                            PCWSTR(reason.as_ptr()),
                            PCWSTR(hdrs.as_ptr()),
                        ) {
                            let _ = args.SetResponse(&resp);
                            return Ok(());
                        }
                    }
                }
                let reason = to_wide("No Content");
                let hdrs = to_wide("Access-Control-Allow-Origin: *\r\nContent-Type: text/plain");
                if let Ok(resp) = env_for_req.CreateWebResourceResponse(
                    None::<&IStream>,
                    204,
                    PCWSTR(reason.as_ptr()),
                    PCWSTR(hdrs.as_ptr()),
                ) {
                    let _ = args.SetResponse(&resp);
                }
            }
            Ok(())
        }));

    let mut token = EventRegistrationToken::default();
    let _ = wv.add_WebResourceRequested(&handler, &mut token);
}

#[allow(clippy::too_many_arguments)]
unsafe fn attach_cosmetic_and_source_tracker(
    wv: &ICoreWebView2,
    opts: Rc<RefCell<WebOptConfig>>,
    cached_host: Rc<RefCell<String>>,
    top_nav_url: Rc<RefCell<String>>,
    filter_mode: Rc<RefCell<AdblockFilterState>>,
    blocked_count: Arc<AtomicU32>,
    recent_blocked: Arc<Mutex<VecDeque<String>>>,
    picker_armed: Arc<AtomicBool>,
    msgr_unread: Arc<AtomicI32>,
    visible_atomic: Arc<AtomicBool>,
    is_ephemeral: bool,
    slot_id: u32,
    hub_hwnd: HWND,
) {
    // Capture top-level document navigation URL & dynamically switch FastTargeted <-> FullAbp filter mode
    let nav_start_url = top_nav_url.clone();
    let nav_start_host = cached_host.clone();
    let nav_start_opts = opts.clone();
    let nav_start_mode = filter_mode.clone();
    let nav_start_cnt = blocked_count;
    let nav_start_rec = recent_blocked;
    let start_handler: ICoreWebView2NavigationStartingEventHandler =
        NavigationStartingEventHandler::create(Box::new(move |sender, args| {
            if let Some(args) = args {
                let mut raw = PWSTR::null();
                if args.Uri(&mut raw).is_ok() && !raw.0.is_null() {
                    let u = raw.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(raw.0 as *const _));
                    if !u.is_empty() {
                        // Ignore non-HTTP(S) navigations (mailto:, tel:, tg://, about:blank, javascript:)
                        // so external protocol clicks NEVER corrupt cached_host, downgrade FastTargeted, or wipe blocked_count!
                        let h = extract_http_host(&u);
                        if h.is_empty() {
                            return Ok(());
                        }
                        let url_changed = {
                            let mut prev_u = nav_start_url.borrow_mut();
                            if *prev_u != u {
                                *prev_u = u;
                                true
                            } else {
                                false
                            }
                        };
                        // Reset per-page counter on top-level document navigation so badge reflects current page cleanly!
                        let had = nav_start_cnt.swap(0, Ordering::Relaxed);
                        if let Ok(mut q) = nav_start_rec.lock() {
                            q.clear();
                        }
                        let host_changed = {
                            let mut prev = nav_start_host.borrow_mut();
                            if *prev != h {
                                *prev = h.clone();
                                true
                            } else {
                                false
                            }
                        };
                        if let Some(wv_cb) = sender {
                            let ab_on = nav_start_opts.borrow().is_adblock_active_for_host(&h);
                            sync_web_resource_filters(&wv_cb, &nav_start_mode, ab_on, &h);
                        }
                        if is_ephemeral && host_changed {
                            let _ = PostMessageW(
                                hub_hwnd,
                                favicon::WM_FAVICON_READY,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                        if had > 0 || host_changed {
                            let _ = PostMessageW(
                                hub_hwnd,
                                WM_WEBVIEW_TAB_STATE,
                                WPARAM(slot_id as usize),
                                LPARAM(3),
                            );
                        }
                        if url_changed {
                            let _ = PostMessageW(
                                hub_hwnd,
                                WM_WEBVIEW_TAB_STATE,
                                WPARAM(slot_id as usize),
                                LPARAM(4),
                            );
                        }
                    }
                }
            }
            Ok(())
        }));
    let mut tok0 = EventRegistrationToken::default();
    let _ = wv.add_NavigationStarting(&start_handler, &mut tok0);

    // Reset per-document state ONLY when a new document actually commits (ContentLoading),
    // never on file downloads or canceled navigations that leave the current Messenger/web page loaded!
    // Guard GLOBAL_NEW_TAB_INTENT clear by `visible_atomic` so background tabs finishing loads NEVER wipe
    // a rapid middle-click / Ctrl+Click in the user's active tab!
    let load_picker = picker_armed;
    let load_msgr_unread = msgr_unread;
    let load_visible = visible_atomic;
    let content_loading_handler: ICoreWebView2ContentLoadingEventHandler =
        ContentLoadingEventHandler::create(Box::new(move |_sender, _args| {
            load_picker.store(false, Ordering::SeqCst);
            load_msgr_unread.store(-1, Ordering::Relaxed);
            if load_visible.load(Ordering::Relaxed) {
                global_new_tab_intent().clear();
            }
            Ok(())
        }));
    let mut tok_cl = EventRegistrationToken::default();
    let _ = wv.add_ContentLoading(&content_loading_handler, &mut tok_cl);

    // Track SPA URL/host changes without polling or per-request COM IPC
    let opts_src = opts.clone();
    let host_src = cached_host.clone();
    let url_src = top_nav_url.clone();
    let mode_src = filter_mode.clone();
    let src_handler: ICoreWebView2SourceChangedEventHandler =
        SourceChangedEventHandler::create(Box::new(move |sender, _args| {
            let Some(wv) = sender else {
                return Ok(());
            };
            let live_src = current_webview_url(&wv);
            let new_host = if !live_src.is_empty() {
                extract_http_host(&live_src)
            } else {
                String::new()
            };
            if !live_src.is_empty() && !new_host.is_empty() {
                let url_changed = {
                    let mut u = url_src.borrow_mut();
                    if *u != live_src {
                        *u = live_src;
                        true
                    } else {
                        false
                    }
                };
                if url_changed {
                    let _ = PostMessageW(
                        hub_hwnd,
                        WM_WEBVIEW_TAB_STATE,
                        WPARAM(slot_id as usize),
                        LPARAM(4),
                    );
                }
            }
            if !new_host.is_empty() {
                let changed = {
                    let mut h = host_src.borrow_mut();
                    if *h != new_host {
                        *h = new_host.clone();
                        true
                    } else {
                        false
                    }
                };
                if changed {
                    let cur_opt = opts_src.borrow().clone();
                    let ab_enabled = cur_opt.is_adblock_active_for_host(&new_host);
                    sync_web_resource_filters(&wv, &mode_src, ab_enabled, &new_host);
                    inject_cosmetic_css(&wv, &new_host, &cur_opt);
                    if is_ephemeral {
                        let _ = PostMessageW(
                            hub_hwnd,
                            favicon::WM_FAVICON_READY,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                    let _ = PostMessageW(
                        hub_hwnd,
                        WM_WEBVIEW_TAB_STATE,
                        WPARAM(slot_id as usize),
                        LPARAM(3),
                    );
                }
            }
            Ok(())
        }));
    let mut tok1 = EventRegistrationToken::default();
    let _ = wv.add_SourceChanged(&src_handler, &mut tok1);

    // Inject ABPVN + uBO + EasyList + custom cosmetic stylesheet EARLY on DOMContentLoaded (zero multi-second ad FOUC!)
    if let Ok(wv2) = wv.cast::<ICoreWebView2_2>() {
        let opts_dcl = opts.clone();
        let host_dcl = cached_host.clone();
        let dcl_handler: ICoreWebView2DOMContentLoadedEventHandler =
            DOMContentLoadedEventHandler::create(Box::new(move |sender, _args| {
                let Some(wv) = sender else {
                    return Ok(());
                };
                let cur_opt = opts_dcl.borrow().clone();
                let live_host = current_webview_host(&wv);
                let host = if !live_host.is_empty() {
                    *host_dcl.borrow_mut() = live_host.clone();
                    live_host
                } else {
                    host_dcl.borrow().clone()
                };
                inject_cosmetic_css(&wv, &host, &cur_opt);
                Ok(())
            }));
        let mut tok_dcl = EventRegistrationToken::default();
        let _ = wv2.add_DOMContentLoaded(&dcl_handler, &mut tok_dcl);
    }

    // Apply per-host ABPVN + uBO + EasyList + custom cosmetic stylesheet AND re-sync filter mode (heals canceled/download navigations!)
    let mode_nav = filter_mode;
    let url_nav = top_nav_url;
    let nav_handler: ICoreWebView2NavigationCompletedEventHandler =
        NavigationCompletedEventHandler::create(Box::new(move |sender, _args| {
            let Some(wv) = sender else {
                return Ok(());
            };
            let cur_opt = opts.borrow().clone();
            let live_src = current_webview_url(&wv);
            let host = if !live_src.is_empty() {
                extract_http_host(&live_src)
            } else {
                String::new()
            };
            if !live_src.is_empty() && !host.is_empty() {
                let url_changed = {
                    let mut prev_u = url_nav.borrow_mut();
                    if *prev_u != live_src {
                        *prev_u = live_src;
                        true
                    } else {
                        false
                    }
                };
                if url_changed {
                    let _ = PostMessageW(
                        hub_hwnd,
                        WM_WEBVIEW_TAB_STATE,
                        WPARAM(slot_id as usize),
                        LPARAM(4),
                    );
                }
            }
            if !host.is_empty() {
                let host_changed = {
                    let mut prev = cached_host.borrow_mut();
                    if *prev != host {
                        *prev = host.clone();
                        true
                    } else {
                        false
                    }
                };
                let enabled = cur_opt.is_adblock_active_for_host(&host);
                sync_web_resource_filters(&wv, &mode_nav, enabled, &host);
                if is_ephemeral && host_changed {
                    let _ = PostMessageW(
                        hub_hwnd,
                        favicon::WM_FAVICON_READY,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
            inject_cosmetic_css(&wv, &host, &cur_opt);
            let _ = PostMessageW(
                hub_hwnd,
                WM_WEBVIEW_TAB_STATE,
                WPARAM(slot_id as usize),
                LPARAM(3),
            );
            Ok(())
        }));
    let mut tok2 = EventRegistrationToken::default();
    let _ = wv.add_NavigationCompleted(&nav_handler, &mut tok2);
}

unsafe fn attach_favicon_handler(
    wv: &ICoreWebView2,
    slot: Rc<RefCell<WebTabSlot>>,
    origin_host_cell: Rc<RefCell<String>>,
    cached_host: Rc<RefCell<String>>,
    is_messenger_cell: Rc<RefCell<bool>>,
    hub_hwnd: HWND,
) {
    let Ok(wv15) = wv.cast::<ICoreWebView2_15>() else {
        return;
    };
    let handler: ICoreWebView2FaviconChangedEventHandler =
        FaviconChangedEventHandler::create(Box::new(move |sender, _args| {
            let Some(wv_cb) = sender else {
                return Ok(());
            };
            let Ok(wv15_cb) = wv_cb.cast::<ICoreWebView2_15>() else {
                return Ok(());
            };
            // Resolve favicon cache key from the full live URL (mapping `facebook.com/messages*` -> `www.messenger.com`)
            // so Messenger's bolt logo NEVER overwrites `www.facebook.com.icon`!
            let live_src = current_webview_url(&wv_cb);
            let cur_host = if !live_src.is_empty() {
                favicon::host_from_url(&live_src)
            } else if *is_messenger_cell.borrow() {
                "www.messenger.com".to_string()
            } else {
                cached_host.borrow().clone()
            };
            if cur_host.is_empty() {
                return Ok(());
            }
            let init_host = if *is_messenger_cell.borrow() {
                "www.messenger.com".to_string()
            } else {
                origin_host_cell.borrow().clone()
            };
            let mut targets = Vec::with_capacity(2);
            if !favicon::is_live_host_settled(&cur_host) {
                targets.push(cur_host.clone());
            }
            // Only mirror favicon onto apex/www./m./web. aliases of the EXACT same host so multi-service
            // subdomains (mail.google.com vs accounts.google.com, music.youtube.com vs www.youtube.com) NEVER overwrite each other!
            if !init_host.is_empty()
                && init_host != cur_host
                && cur_host != "www.messenger.com"
                && canonical_favicon_alias_host(&init_host)
                    .eq_ignore_ascii_case(canonical_favicon_alias_host(&cur_host))
                && !favicon::is_live_host_settled(&init_host)
            {
                targets.push(init_host);
            }
            if targets.is_empty() {
                // Already have a settled clean cached icon for this host -> 0 COM IPC, 0 disk I/O on unread-dot flashes!
                return Ok(());
            }
            // Never capture transient unread-dot / "(3)" badge favicons when the page title shows unread activity!
            let title = slot
                .try_borrow()
                .map(|b| b.last_title.clone())
                .unwrap_or_default();
            let (unread_cnt, unread_dot) = crate::dock::parse_unread_from_title(&title, true);
            if unread_cnt > 0 || unread_dot {
                return Ok(());
            }
            let get_cb = GetFaviconCompletedHandler::create(Box::new(move |hr, stream_opt| {
                if hr.is_err() {
                    return Ok(());
                }
                let Some(stream) = stream_opt else {
                    return Ok(());
                };
                let mut bytes = Vec::with_capacity(8192);
                let mut chunk = [0u8; 8192];
                loop {
                    let mut read = 0u32;
                    let r = stream.Read(
                        chunk.as_mut_ptr() as *mut std::ffi::c_void,
                        chunk.len() as u32,
                        Some(&mut read),
                    );
                    if r.is_err() || read == 0 {
                        break;
                    }
                    let n = (read as usize).min(chunk.len());
                    if bytes.len() + n > 524_288 {
                        bytes.clear();
                        break;
                    }
                    bytes.extend_from_slice(&chunk[..n]);
                }
                if favicon::is_valid_wic_image(&bytes) {
                    favicon::save_favicon_if_missing_async(targets, bytes, hub_hwnd);
                }
                Ok(())
            }));
            let _ = wv15_cb.GetFavicon(COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, &get_cb);
            Ok(())
        }));
    let mut tok = EventRegistrationToken::default();
    let _ = wv15.add_FaviconChanged(&handler, &mut tok);
}

/// Push-based WebView2 state events (DocumentTitle, IsDocumentPlayingAudio, IsMuted) -> ZERO polling COM IPC!
unsafe fn attach_tab_state_handlers(
    wv: &ICoreWebView2,
    slot: Rc<RefCell<WebTabSlot>>,
    slot_id: u32,
    hub_hwnd: HWND,
) {
    let slot_t = slot.clone();
    let title_handler: ICoreWebView2DocumentTitleChangedEventHandler =
        DocumentTitleChangedEventHandler::create(Box::new(move |sender, _args| {
            let Some(wv_cb) = sender else {
                return Ok(());
            };
            let mut raw = PWSTR::null();
            if wv_cb.DocumentTitle(&mut raw).is_ok() && !raw.0.is_null() {
                let title = raw.to_string().unwrap_or_default();
                CoTaskMemFree(Some(raw.0 as *const _));
                if !title.is_empty() {
                    let changed = {
                        let mut b = slot_t.borrow_mut();
                        if !b.closed && b.last_title != title {
                            b.last_title = title;
                            true
                        } else {
                            false
                        }
                    };
                    if changed {
                        let _ = PostMessageW(hub_hwnd, WM_WEBVIEW_TAB_STATE, WPARAM(slot_id as usize), LPARAM(0));
                    }
                }
            }
            Ok(())
        }));
    let mut tok_t = EventRegistrationToken::default();
    let _ = wv.add_DocumentTitleChanged(&title_handler, &mut tok_t);

    if let Ok(wv8) = wv.cast::<ICoreWebView2_8>() {
        let slot_a = slot.clone();
        let audio_handler: ICoreWebView2IsDocumentPlayingAudioChangedEventHandler =
            IsDocumentPlayingAudioChangedEventHandler::create(Box::new(move |sender, _args| {
                let Some(wv_cb) = sender else {
                    return Ok(());
                };
                if let Ok(w8) = wv_cb.cast::<ICoreWebView2_8>() {
                    let mut playing = BOOL(0);
                    if w8.IsDocumentPlayingAudio(&mut playing).is_ok() {
                        let p = playing.as_bool();
                        let changed = {
                            let mut b = slot_a.borrow_mut();
                            if !b.closed && b.is_playing_audio != p {
                                b.is_playing_audio = p;
                                true
                            } else {
                                false
                            }
                        };
                        if changed {
                            let _ = PostMessageW(hub_hwnd, WM_WEBVIEW_TAB_STATE, WPARAM(slot_id as usize), LPARAM(1));
                        }
                    }
                }
                Ok(())
            }));
        let mut tok_a = EventRegistrationToken::default();
        let _ = wv8.add_IsDocumentPlayingAudioChanged(&audio_handler, &mut tok_a);

        let slot_m = slot;
        let mute_handler: ICoreWebView2IsMutedChangedEventHandler =
            IsMutedChangedEventHandler::create(Box::new(move |sender, _args| {
                let Some(wv_cb) = sender else {
                    return Ok(());
                };
                if let Ok(w8) = wv_cb.cast::<ICoreWebView2_8>() {
                    let mut muted = BOOL(0);
                    if w8.IsMuted(&mut muted).is_ok() {
                        let m = muted.as_bool();
                        let changed = {
                            let mut b = slot_m.borrow_mut();
                            if !b.closed && b.is_muted != m {
                                b.is_muted = m;
                                true
                            } else {
                                false
                            }
                        };
                        if changed {
                            let _ = PostMessageW(hub_hwnd, WM_WEBVIEW_TAB_STATE, WPARAM(slot_id as usize), LPARAM(2));
                        }
                    }
                }
                Ok(())
            }));
        let mut tok_m = EventRegistrationToken::default();
        let _ = wv8.add_IsMutedChanged(&mute_handler, &mut tok_m);
    }
}

unsafe fn attach_fullscreen_handler(
    wv: &ICoreWebView2,
    slot: Rc<RefCell<WebTabSlot>>,
    slot_id: u32,
    hub_hwnd: HWND,
) {
    let handler: ICoreWebView2ContainsFullScreenElementChangedEventHandler =
        ContainsFullScreenElementChangedEventHandler::create(Box::new(move |sender, _args| {
            let Some(wv) = sender else {
                return Ok(());
            };
            let mut fs = BOOL(0);
            if wv.ContainsFullScreenElement(&mut fs).is_ok() {
                let is_fs = fs.as_bool();
                slot.borrow_mut().is_fullscreen = is_fs;
                let _ = PostMessageW(
                    hub_hwnd,
                    WM_WEBVIEW_FULLSCREEN,
                    WPARAM(slot_id as usize),
                    LPARAM(if is_fs { 1 } else { 0 }),
                );
            }
            Ok(())
        }));
    let mut token = EventRegistrationToken::default();
    let _ = wv.add_ContainsFullScreenElementChanged(&handler, &mut token);
}

unsafe fn attach_process_failed_handler(
    wv: &ICoreWebView2,
    slot: Rc<RefCell<WebTabSlot>>,
    slot_id: u32,
    hub_hwnd: HWND,
) {
    let handler: ICoreWebView2ProcessFailedEventHandler =
        ProcessFailedEventHandler::create(Box::new(move |_sender, args| {
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND(-1);
            if let Some(a) = args {
                let _ = a.ProcessFailedKind(&mut kind);
            }
            let browser_exited = kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED;
            let main_render_exited = kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED;
            // Ignore non-fatal auto-recovering processes (GPU TDR restart, utility/sandbox helper, ad iframe, transient hang)
            if !browser_exited && !main_render_exited {
                return Ok(());
            }
            let (was_fs, should_hide) = {
                let mut b = slot.borrow_mut();
                if b.closed {
                    (false, false)
                } else {
                    let prev_fs = b.is_fullscreen;
                    b.is_fullscreen = false;
                    b.is_playing_audio = false;
                    b.is_muted = false;
                    b.suspend_gen.fetch_add(1, Ordering::SeqCst);
                    b.is_suspended.store(false, Ordering::SeqCst);
                    b.suspend_pending.store(false, Ordering::SeqCst);
                    b.error = Some(if browser_exited {
                        "Tiến trình WebView2 đã thoát đột ngột — bấm Thử lại để khởi động lại.".into()
                    } else {
                        "Tiến trình trang web gặp sự cố — bấm Thử lại để tải lại.".into()
                    });
                    (prev_fs, true)
                }
            };
            if should_hide {
                // Immediately hide host_hwnd & controller unborrowed so Direct2D Error + Retry UI is 100% visible & clickable!
                WebTabSlot::apply_bounds_and_visibility_rc(&slot);
            }
            if browser_exited {
                let _ = PostMessageW(hub_hwnd, WM_WEBVIEW_BROWSER_EXITED, WPARAM(0), LPARAM(0));
            }
            if was_fs {
                let _ = PostMessageW(
                    hub_hwnd,
                    WM_WEBVIEW_FULLSCREEN,
                    WPARAM(slot_id as usize),
                    LPARAM(0),
                );
            }
            let _ = PostMessageW(
                hub_hwnd,
                WM_WEBVIEW_TAB_READY,
                WPARAM(slot_id as usize),
                LPARAM(0),
            );
            Ok(())
        }));
    let mut token = EventRegistrationToken::default();
    let _ = wv.add_ProcessFailed(&handler, &mut token);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PopupUrlKind {
    Call,
    TrustedIdp,
    GenericOAuth,
    Regular,
}

fn path_matches_segment(path: &str, seg: &str) -> bool {
    path == seg || path.strip_prefix(seg).is_some_and(|r| r.starts_with('/'))
}

/// Strictly classifies `NewWindowRequested` URLs using anchored host + path-segment parsing (never query strings
/// and never open domain/path prefixes!) so ad domains like `accounts.google.adserver.evil/pop`,
/// `adserver.evil/pop?x=/oauth`, or `facebook.com/callofduty` are classified cleanly and safely.
fn classify_popup_url(lower_url: &str) -> PopupUrlKind {
    let rest = if let Some(r) = lower_url.strip_prefix("https://") {
        r
    } else if let Some(r) = lower_url.strip_prefix("http://") {
        r
    } else {
        return PopupUrlKind::Regular;
    };
    let auth_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let auth = &rest[..auth_end];
    let host_port = auth.rsplit('@').next().unwrap_or(auth);
    let host = if let Some(b) = host_port.strip_prefix('[') {
        b.split(']').next().unwrap_or("")
    } else {
        host_port.split(':').next().unwrap_or("")
    }
    .trim_end_matches('.');
    if host.is_empty() {
        return PopupUrlKind::Regular;
    }
    let after_auth = &rest[auth_end..];
    let path_end = after_auth.find(['?', '#']).unwrap_or(after_auth.len());
    let path = &after_auth[..path_end];

    let is_meta_call_host = adblock::host_matches_domain(host, "messenger.com")
        || adblock::host_matches_domain(host, "facebook.com")
        || adblock::host_matches_domain(host, "instagram.com");
    if is_meta_call_host
        && (path_matches_segment(path, "/groupcall")
            || path_matches_segment(path, "/videocall")
            || path_matches_segment(path, "/call"))
    {
        return PopupUrlKind::Call;
    }

    let is_idp_host = matches!(
        host,
        "accounts.google.com"
            | "accounts.google.com.vn"
            | "accounts.google.co.uk"
            | "accounts.google.co.jp"
            | "accounts.google.de"
            | "accounts.google.fr"
            | "accounts.google.ca"
            | "accounts.google.com.au"
            | "accounts.google.co.in"
            | "accounts.google.co.kr"
            | "accounts.google.com.tw"
            | "accounts.google.com.sg"
            | "accounts.youtube.com"
            | "oauth2.googleapis.com"
            | "myaccount.google.com"
            | "appleid.apple.com"
            | "login.live.com"
            | "login.microsoftonline.com"
            | "id.zalo.me"
            | "accounts.spotify.com"
    );
    let is_idp_path = (adblock::host_matches_domain(host, "google.com")
        && path_matches_segment(path, "/gsi"))
        || (adblock::host_matches_domain(host, "github.com")
            && path_matches_segment(path, "/login"))
        || (adblock::host_matches_domain(host, "facebook.com")
            && (path_matches_segment(path, "/login")
                || path == "/login.php"
                || path == "/dialog/oauth"
                || path.ends_with("/dialog/oauth")
                || path.contains("/dialog/oauth/")))
        || (adblock::host_matches_domain(host, "messenger.com")
            && path_matches_segment(path, "/login"))
        || (adblock::host_matches_domain(host, "instagram.com")
            && path_matches_segment(path, "/accounts/login"));
    if is_idp_host || is_idp_path {
        return PopupUrlKind::TrustedIdp;
    }

    if host.starts_with("oauth.")
        || path_matches_segment(path, "/oauth")
        || path_matches_segment(path, "/oauth2")
        || path.contains("/oauth/")
        || path.contains("/oauth2/")
    {
        return PopupUrlKind::GenericOAuth;
    }
    PopupUrlKind::Regular
}

/// Open middle-click / Ctrl+Click links in a new Shared-WebView2 Hub tab (OS Raw Input),
/// keep normal `target="_blank"` left-clicks cleanly inside the Hub tab (or external browser for Messenger non-chat),
/// silently drop ad-domain popups via the AdBlock engine, and let OAuth sign-in / Messenger call windows open natively.
#[allow(clippy::too_many_arguments)]
unsafe fn attach_new_window_handler(
    wv: &ICoreWebView2,
    opts: Rc<RefCell<WebOptConfig>>,
    cached_host: Rc<RefCell<String>>,
    is_messenger_cell: Rc<RefCell<bool>>,
    visible_atomic: Arc<AtomicBool>,
    new_tab_queue: Arc<Mutex<VecDeque<NewWebTabRequest>>>,
    blocked_count: Arc<AtomicU32>,
    recent_blocked: Arc<Mutex<VecDeque<String>>>,
    last_notify_ms: Arc<AtomicU64>,
    slot_id: u32,
    hub_hwnd: HWND,
) {
    let handler: ICoreWebView2NewWindowRequestedEventHandler =
        NewWindowRequestedEventHandler::create(Box::new(move |sender, args| {
            let (Some(wv), Some(args)) = (sender, args) else {
                return Ok(());
            };
            let mut raw = PWSTR::null();
            if args.Uri(&mut raw).is_err() || raw.0.is_null() {
                return Ok(());
            }
            let uri = raw.to_string().unwrap_or_default();
            CoTaskMemFree(Some(raw.0 as *const _));

            let mut is_user = BOOL(0);
            let _ = args.IsUserInitiated(&mut is_user);
            let user_initiated = is_user.as_bool();
            let is_visible = visible_atomic.load(Ordering::Relaxed);

            let lower = uri.to_ascii_lowercase();
            let popup_kind = classify_popup_url(&lower);
            let new_tab_intent = global_new_tab_intent();

            // Always preserve native popup windows for user-initiated about:blank and anchored Meta call windows.
            if user_initiated
                && (lower.is_empty()
                    || lower.starts_with("about:blank")
                    || popup_kind == PopupUrlKind::Call)
            {
                if is_visible {
                    new_tab_intent.clear();
                }
                return Ok(());
            }

            let mut has_size = BOOL(0);
            if let Ok(wf) = args.WindowFeatures() {
                let _ = wf.HasSize(&mut has_size);
            }
            let is_sized_popup = has_size.as_bool();

            let doc_host = cached_host.borrow().clone();
            let ab_active = opts.borrow().is_adblock_active_for_host(&doc_host);

            if !user_initiated {
                // Only strictly anchored TrustedIdp hosts (or Meta Call popups spawned by a Meta page!)
                // may open async post-click popups; unsolicited GenericOAuth/third-party popups are dropped!
                let is_meta_doc = adblock::host_matches_domain(&doc_host, "messenger.com")
                    || adblock::host_matches_domain(&doc_host, "facebook.com")
                    || adblock::host_matches_domain(&doc_host, "instagram.com");
                if popup_kind == PopupUrlKind::TrustedIdp
                    || (popup_kind == PopupUrlKind::Call && is_meta_doc)
                {
                    if is_visible {
                        new_tab_intent.clear();
                    }
                    return Ok(());
                }
                let _ = args.SetHandled(true);
                if ab_active {
                    let lbl = if uri.is_empty() {
                        "popup:about:blank".to_string()
                    } else {
                        format!("popup:{uri}")
                    };
                    record_tab_block_hit(
                        &blocked_count,
                        &recent_blocked,
                        &last_notify_ms,
                        slot_id,
                        hub_hwnd,
                        &lbl,
                    );
                }
                return Ok(());
            }

            if lower.starts_with("http://") || lower.starts_with("https://") {
                // Run AdBlock $popup filter on Regular AND GenericOAuth hosts (never lets `adserver.evil/oauth.html` bypass!)
                if popup_kind != PopupUrlKind::TrustedIdp {
                    let block_popup = if ab_active {
                        adblock::get_or_load_engine().should_block(
                            &uri,
                            &doc_host,
                            adblock::RES_POPUP,
                            false,
                        )
                    } else {
                        false
                    };
                    if block_popup {
                        if is_visible {
                            new_tab_intent.clear();
                        }
                        let _ = args.SetHandled(true);
                        record_tab_block_hit(
                            &blocked_count,
                            &recent_blocked,
                            &last_notify_ms,
                            slot_id,
                            hub_hwnd,
                            &format!("popup:{uri}"),
                        );
                        return Ok(());
                    }
                }
                if !is_sized_popup {
                    // Explicit user middle-click / Ctrl+Click on non-sized http(s) links in the visible tab
                    // opens a new RustHub tab (even on URLs like Wikipedia /OAuth or GitHub OAuth docs!).
                    if is_visible {
                        if let Some(activate_fg) = new_tab_intent.take_if_active() {
                            let _ = args.SetHandled(true);
                            if uri.len() <= 8192 {
                                let pushed = if let Ok(mut q) = new_tab_queue.lock() {
                                    if q.len() < 12 {
                                        q.push_back(NewWebTabRequest {
                                            source_slot_id: slot_id,
                                            url: uri,
                                            activate: activate_fg,
                                        });
                                        true
                                    } else {
                                        false
                                    }
                                } else {
                                    false
                                };
                                if pushed {
                                    let _ = PostMessageW(
                                        hub_hwnd,
                                        WM_WEBVIEW_NEW_TAB,
                                        WPARAM(slot_id as usize),
                                        LPARAM(0),
                                    );
                                }
                            }
                            return Ok(());
                        }
                    }
                    if matches!(popup_kind, PopupUrlKind::TrustedIdp | PopupUrlKind::GenericOAuth) {
                        if is_visible {
                            new_tab_intent.clear();
                        }
                        return Ok(());
                    }
                    let _ = args.SetHandled(true);
                    let doc_is_messenger = *is_messenger_cell.borrow()
                        && (doc_host.is_empty()
                            || matches!(
                                doc_host.as_str(),
                                "messenger.com" | "www.messenger.com" | "m.messenger.com"
                            )
                            || adblock::host_matches_domain(&doc_host, "facebook.com"));
                    if doc_is_messenger && !messenger::is_messenger_in_app_url(&uri) {
                        // Dedicated Messenger tabs stay locked to chats on normal left-click:
                        // non-chat posts/reels/external links open cleanly in the default browser (exact fMess UX)!
                        let open_verb = to_wide("open");
                        let wuri = to_wide(&uri);
                        let _ = ShellExecuteW(
                            HWND::default(),
                            PCWSTR(open_verb.as_ptr()),
                            PCWSTR(wuri.as_ptr()),
                            PCWSTR::null(),
                            PCWSTR::null(),
                            SW_SHOWNORMAL,
                        );
                    } else {
                        let wuri = to_wide(&uri);
                        let _ = wv.Navigate(PCWSTR(wuri.as_ptr()));
                    }
                } else if is_visible {
                    new_tab_intent.clear();
                }
            } else if is_visible {
                new_tab_intent.clear();
            }
            Ok(())
        }));
    let mut token = EventRegistrationToken::default();
    let _ = wv.add_NewWindowRequested(&handler, &mut token);
}

/// Grants smooth same-site HTTPS Autoplay and user-initiated Clipboard permissions,
/// while restricting silent Notification auto-grant strictly to the tab's configured app site
/// (so external links clicked inside Messenger/Facebook/YouTube still prompt cleanly via WebView2!).
unsafe fn attach_permission_handler(
    wv: &ICoreWebView2,
    origin_host_cell: Rc<RefCell<String>>,
    cached_host: Rc<RefCell<String>>,
    is_messenger_cell: Rc<RefCell<bool>>,
    was_ever_visible: Arc<AtomicBool>,
    is_ephemeral: bool,
) {
    let handler: ICoreWebView2PermissionRequestedEventHandler =
        PermissionRequestedEventHandler::create(Box::new(move |_sender, args| {
            let Some(args) = args else {
                return Ok(());
            };
            let mut kind = COREWEBVIEW2_PERMISSION_KIND(0);
            if args.PermissionKind(&mut kind).is_err() {
                return Ok(());
            }
            let mut raw = PWSTR::null();
            if args.Uri(&mut raw).is_err() || raw.0.is_null() {
                return Ok(());
            }
            let uri = raw.to_string().unwrap_or_default();
            CoTaskMemFree(Some(raw.0 as *const _));

            let lower = uri.to_ascii_lowercase();
            if !lower.starts_with("https://") {
                return Ok(());
            }
            let req_host = HubConfig::normalize_host_key(adblock::extract_host(&lower));
            let doc_host = HubConfig::normalize_host_key(&cached_host.borrow());
            let same_site = !req_host.is_empty()
                && (doc_host.is_empty()
                    || adblock::host_matches_domain(&req_host, &doc_host)
                    || adblock::host_matches_domain(&doc_host, &req_host));
            if !same_site {
                return Ok(());
            }
            let app_origin_host = HubConfig::normalize_host_key(&origin_host_cell.borrow());
            // Messenger tabs seamlessly traverse messenger.com <-> facebook.com/messages/
            let is_msgr_meta_site = *is_messenger_cell.borrow()
                && (adblock::host_matches_domain(&req_host, "facebook.com")
                    || adblock::host_matches_domain(&req_host, "messenger.com"));
            let is_configured_app_site = is_msgr_meta_site
                || (!app_origin_host.is_empty()
                    && adblock::same_registrable_site(&req_host, &app_origin_host));
            let mut is_user = BOOL(0);
            let _ = args.IsUserInitiated(&mut is_user);
            let user_initiated = is_user.as_bool();
            let ever_vis = was_ever_visible.load(Ordering::Relaxed);
            let args3 = args.cast::<ICoreWebView2PermissionRequestedEventArgs3>().ok();

            if kind == COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY {
                // Never persist per-site Autoplay in SharedWebView2 profile, and NEVER write DENY
                // unless SetSavesInProfile(false) succeeded (prevents poisoning older WebView2 runtimes!).
                let no_save_ok = args3
                    .as_ref()
                    .map(|a3| a3.SetSavesInProfile(false).is_ok())
                    .unwrap_or(false);
                if ever_vis || *is_messenger_cell.borrow() {
                    let _ = args.SetState(COREWEBVIEW2_PERMISSION_STATE_ALLOW);
                } else if no_save_ok {
                    let _ = args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY);
                }
            } else if kind == COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS {
                if !is_ephemeral && is_configured_app_site {
                    let _ = args.SetState(COREWEBVIEW2_PERMISSION_STATE_ALLOW);
                } else if !user_initiated && (is_ephemeral || !ever_vis) {
                    // Suppress unsolicited notification prompts from hidden/ephemeral background tabs
                    // strictly when SetSavesInProfile(false) succeeds so primary sites are never poisoned!
                    let no_save_ok = args3
                        .as_ref()
                        .map(|a3| a3.SetSavesInProfile(false).is_ok())
                        .unwrap_or(false);
                    if no_save_ok {
                        let _ = args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY);
                    }
                }
            } else if kind == COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ && user_initiated {
                let _ = args.SetState(COREWEBVIEW2_PERMISSION_STATE_ALLOW);
            }
            Ok(())
        }));
    let mut token = EventRegistrationToken::default();
    let _ = wv.add_PermissionRequested(&handler, &mut token);
}

/// Intercepts WebView2 native OS notifications so Windows Do Not Disturb (DND / Quiet Hours / Game Mode)
/// strictly suppresses floating notification banners on screen while still permitting non-visual sound chimes.
unsafe fn attach_notification_handler(
    wv: &ICoreWebView2,
    slot_cb: Rc<RefCell<WebTabSlot>>,
    is_messenger_cell: Rc<RefCell<bool>>,
    hub_hwnd: HWND,
) {
    let Ok(wv24) = wv.cast::<ICoreWebView2_24>() else {
        return;
    };
    let handler: webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2NotificationReceivedEventHandler =
        NotificationReceivedEventHandler::create(Box::new(move |_sender, args| {
            let Some(args) = args else {
                return Ok(());
            };
            if !crate::sys::should_suppress_toast_popups() {
                return Ok(());
            }
            // DND / Quiet / Game Mode active: block floating toast banner cleanly.
            let _ = args.SetHandled(true);
            if let Ok(notif) = args.Notification() {
                let mut silent = BOOL(0);
                let _ = notif.IsSilent(&mut silent);
                let tab_muted = slot_cb.try_borrow().map(|b| b.is_muted).unwrap_or(false);
                let is_msgr = is_messenger_cell.try_borrow().map(|b| *b).unwrap_or(false);
                // Messenger already plays its own SoundPlayer chime unless tab-muted; play gentle OS alias for other unmuted sites.
                if !silent.as_bool() && !tab_muted && !is_msgr {
                    crate::sys::play_notification_sound_async();
                }
                // Defer ReportShown/ReportClosed cleanly outside the active WebView2 NotificationReceived COM callback.
                PENDING_HANDLED_NOTIFS.with(|q| {
                    if let Ok(mut b) = q.try_borrow_mut() {
                        if b.len() < 64 {
                            b.push_back(notif);
                        }
                    }
                });
                if !hub_hwnd.0.is_null() {
                    let _ = PostMessageW(hub_hwnd, WM_WEBVIEW_DRAIN_NOTIFS, WPARAM(0), LPARAM(0));
                }
            }
            Ok(())
        }));
    let mut token = EventRegistrationToken::default();
    let _ = wv24.add_NotificationReceived(&handler, &mut token);
}

const SB_MAX_CONCURRENT_FETCHES: usize = 4;

type SbPendingEntry = (String, Arc<Mutex<VecDeque<(String, String)>>>, isize);

/// Single synchronized state for SponsorBlock active worker count + per-tab coalesced latest pending video.
/// Guarantees zero dropped videos on rapid Shorts swipes while capping background HTTP threads strictly at 4!
static SB_FETCH_POOL: OnceLock<Mutex<(usize, HashMap<String, SbPendingEntry>)>> = OnceLock::new();

fn sb_fetch_pool() -> &'static Mutex<(usize, HashMap<String, SbPendingEntry>)> {
    SB_FETCH_POOL.get_or_init(|| Mutex::new((0, HashMap::new())))
}

struct SbFetchSlotGuard {
    released: bool,
}
impl Drop for SbFetchSlotGuard {
    fn drop(&mut self) {
        if !self.released {
            let mut st = sb_fetch_pool().lock().unwrap_or_else(|e| e.into_inner());
            st.0 = st.0.saturating_sub(1);
        }
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn attach_web_message_bridge(
    wv: &ICoreWebView2,
    tab_id: String,
    slot_id: u32,
    hub_hwnd: HWND,
    opts: Rc<RefCell<WebOptConfig>>,
    cached_host: Rc<RefCell<String>>,
    is_messenger_cell: Rc<RefCell<bool>>,
    msgr_unread: Arc<AtomicI32>,
    sb_queue: Arc<Mutex<VecDeque<(String, String)>>>,
    cosmetic_queue: Arc<Mutex<VecDeque<(String, String)>>>,
    picker_armed: Arc<AtomicBool>,
    blocked_count: Arc<AtomicU32>,
    recent_blocked: Arc<Mutex<VecDeque<String>>>,
    last_notify_ms: Arc<AtomicU64>,
) {
    let hub_raw = hub_hwnd.0 as isize;
    let last_focus_ms = Arc::new(AtomicU64::new(0));
    let handler: ICoreWebView2WebMessageReceivedEventHandler =
        WebMessageReceivedEventHandler::create(Box::new(move |_sender, args| {
            let Some(args) = args else {
                return Ok(());
            };
            let mut raw = PWSTR::null();
            if args.WebMessageAsJson(&mut raw).is_err() || raw.0.is_null() {
                return Ok(());
            }
            let msg_str = raw.to_string().unwrap_or_default();
            CoTaskMemFree(Some(raw.0 as *const _));

            let Ok(val) = serde_json::from_str::<serde_json::Value>(&msg_str) else {
                return Ok(());
            };
            let Some(mtype) = val.get("type").and_then(|v| v.as_str()) else {
                return Ok(());
            };
            match mtype {
                "sb_fetch" => {
                    if !opts.borrow().sponsorblock_enabled {
                        return Ok(());
                    }
                    let Some(vid) = val.get("videoId").and_then(|v| v.as_str()) else {
                        return Ok(());
                    };
                    if !sponsorblock::is_valid_youtube_video_id(vid) {
                        return Ok(());
                    }
                    // 1. Instant zero-thread in-memory LRU cache reply (never blocked by in-flight network requests!)
                    if let Some(json) = sponsorblock::get_cached_segments_json(vid) {
                        if let Ok(mut guard) = sb_queue.lock() {
                            if guard.len() < 32 {
                                guard.push_back((tab_id.clone(), json));
                            }
                        }
                        let _ = PostMessageW(
                            HWND(hub_raw as *mut _),
                            WM_WEBVIEW_SB_RESULT,
                            WPARAM(0),
                            LPARAM(0),
                        );
                        return Ok(());
                    }

                    // 2. Acquire one of 4 worker slots OR coalesce into per-tab latest pending slot (never drops!)
                    let should_spawn = {
                        let mut pool = sb_fetch_pool().lock().unwrap_or_else(|e| e.into_inner());
                        if pool.0 < SB_MAX_CONCURRENT_FETCHES {
                            pool.0 += 1;
                            true
                        } else {
                            pool.1
                                .insert(tab_id.clone(), (vid.to_string(), sb_queue.clone(), hub_raw));
                            false
                        }
                    };
                    if !should_spawn {
                        return Ok(());
                    }

                    let mut cur_tid = tab_id.clone();
                    let mut cur_vid = vid.to_string();
                    let mut cur_q = sb_queue.clone();
                    let mut cur_hub = hub_raw;
                    std::thread::spawn(move || {
                        let mut guard = SbFetchSlotGuard { released: false };
                        loop {
                            let json = sponsorblock::fetch_segments_json(&cur_vid);
                            if let Ok(mut qg) = cur_q.lock() {
                                if qg.len() < 32 {
                                    qg.push_back((cur_tid.clone(), json));
                                }
                            }
                            let _ = PostMessageW(
                                HWND(cur_hub as *mut _),
                                WM_WEBVIEW_SB_RESULT,
                                WPARAM(0),
                                LPARAM(0),
                            );
                            // Atomically drain any coalesced pending video before releasing our worker slot!
                            let next_item = {
                                let mut pool = sb_fetch_pool().lock().unwrap_or_else(|e| e.into_inner());
                                if let Some(k) = pool.1.keys().next().cloned() {
                                    pool.1.remove(&k).map(|(v, q, h)| (k, v, q, h))
                                } else {
                                    pool.0 = pool.0.saturating_sub(1);
                                    guard.released = true;
                                    None
                                }
                            };
                            match next_item {
                                Some((nt, nv, nq, nh)) => {
                                    cur_tid = nt;
                                    cur_vid = nv;
                                    cur_q = nq;
                                    cur_hub = nh;
                                }
                                None => break,
                            }
                        }
                    });
                }
                "ad_hit" => {
                    let doc_host = cached_host.borrow().clone();
                    if !opts.borrow().is_adblock_active_for_host(&doc_host) {
                        return Ok(());
                    }
                    let detail = val
                        .get("detail")
                        .and_then(|v| v.as_str())
                        .unwrap_or("dom-ad");
                    record_tab_block_hit(
                        &blocked_count,
                        &recent_blocked,
                        &last_notify_ms,
                        slot_id,
                        hub_hwnd,
                        detail,
                    );
                }
                "custom_cosmetic_cancel" => {
                    picker_armed.store(false, Ordering::SeqCst);
                }
                "custom_cosmetic_add" => {
                    // One-shot authorization gate: untrusted page scripts can NEVER persist cosmetic rules unless
                    // the user explicitly invoked RustHub's Element Picker, AND host is derived strictly from WebView2 Source!
                    if !picker_armed.swap(false, Ordering::SeqCst) {
                        return Ok(());
                    }
                    let mut src_raw = PWSTR::null();
                    let src_host = if args.Source(&mut src_raw).is_ok() && !src_raw.0.is_null() {
                        let s = src_raw.to_string().unwrap_or_default();
                        CoTaskMemFree(Some(src_raw.0 as *const _));
                        extract_http_host(&s)
                    } else {
                        String::new()
                    };
                    let verified_host = if !src_host.is_empty() {
                        src_host
                    } else {
                        cached_host.borrow().clone()
                    };
                    let host_key = HubConfig::normalize_host_key(&verified_host);
                    let sel = val
                        .get("selector")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim();
                    if !host_key.is_empty() && !sel.is_empty() && sel.len() <= 256 {
                        if let Ok(mut q) = cosmetic_queue.lock() {
                            if q.len() < 32 {
                                q.push_back((host_key, sel.to_string()));
                            }
                        }
                        let _ = PostMessageW(
                            hub_hwnd,
                            WM_WEBVIEW_COSMETIC_PICKED,
                            WPARAM(slot_id as usize),
                            LPARAM(0),
                        );
                    }
                }
                "focus_tab" => {
                    let now = now_epoch_ms();
                    let prev = last_focus_ms.load(Ordering::Relaxed);
                    if now.saturating_sub(prev) >= 500 {
                        last_focus_ms.store(now, Ordering::Relaxed);
                        let _ = PostMessageW(
                            hub_hwnd,
                            WM_WEBVIEW_FOCUS_TAB,
                            WPARAM(slot_id as usize),
                            LPARAM(0),
                        );
                    }
                }
                "messenger_unread" => {
                    if *is_messenger_cell.borrow() {
                        if let Some(cnt) = val.get("count").and_then(|v| v.as_u64()) {
                            let clamped = cnt.min(999) as i32;
                            if msgr_unread.swap(clamped, Ordering::SeqCst) != clamped {
                                let _ = PostMessageW(
                                    hub_hwnd,
                                    WM_WEBVIEW_TAB_STATE,
                                    WPARAM(slot_id as usize),
                                    LPARAM(0),
                                );
                            }
                        }
                    }
                }
                _ => {}
            }
            Ok(())
        }));
    let mut token = EventRegistrationToken::default();
    let _ = wv.add_WebMessageReceived(&handler, &mut token);
}

fn extract_http_host(url: &str) -> String {
    let lower = url.trim().to_ascii_lowercase();
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return String::new();
    }
    adblock::extract_host(&lower).to_string()
}

fn current_webview_url(wv: &ICoreWebView2) -> String {
    unsafe {
        let mut raw = PWSTR::null();
        if wv.Source(&mut raw).is_ok() && !raw.0.is_null() {
            let src = raw.to_string().unwrap_or_default();
            CoTaskMemFree(Some(raw.0 as *const _));
            return src;
        }
    }
    String::new()
}

fn current_webview_host(wv: &ICoreWebView2) -> String {
    let src = current_webview_url(wv);
    if src.is_empty() {
        String::new()
    } else {
        extract_http_host(&src)
    }
}

fn inject_cosmetic_css(wv: &ICoreWebView2, host: &str, opt: &WebOptConfig) {
    let active = opt.is_adblock_active_for_host(host) && !host.is_empty();
    let js = if !active {
        "try{var s=document.getElementById('__rh_abp_css');if(s)s.remove();var c=document.getElementById('__rh_custom_css');if(c)c.remove();}catch(e){}".to_string()
    } else {
        let css = adblock::get_or_load_engine().cosmetic_css_for_host(host);
        let custom_css = opt.custom_cosmetic_css_for_host(host);
        let css_json = serde_json::to_string(&css).unwrap_or_else(|_| "\"\"".into());
        let custom_json = serde_json::to_string(&custom_css).unwrap_or_else(|_| "\"\"".into());
        format!(
            "(function(){{try{{var c1={css_json};var s=document.getElementById('__rh_abp_css');if(c1){{if(!s){{s=document.createElement('style');s.id='__rh_abp_css';(document.head||document.documentElement).appendChild(s);}}s.textContent=c1;}}else if(s){{s.remove();}}var c2={custom_json};var u=document.getElementById('__rh_custom_css');if(c2){{if(!u){{u=document.createElement('style');u.id='__rh_custom_css';(document.head||document.documentElement).appendChild(u);}}u.textContent=c2;}}else if(u){{u.remove();}}}}catch(e){{}}}})();"
        )
    };
    let wjs = to_wide(&js);
    unsafe {
        let _ = wv.ExecuteScript(PCWSTR(wjs.as_ptr()), None);
    }
}

fn build_document_start_script(
    opt: &WebOptConfig,
    is_messenger_tab: bool,
    is_ephemeral: bool,
    skip_bg_defer: bool,
) -> String {
    let codec_lit = serde_json::to_string(&opt.yt_codec_mode).unwrap_or_else(|_| "\"BlockAv1\"".into());
    let wl_lit = serde_json::to_string(&opt.whitelisted_hosts).unwrap_or_else(|_| "[]".into());
    let mut script = format!(
        r#"(function(){{
  window.__RH_WHITELIST = {whitelist};
  function __rhIsSitePaused() {{
    var h = (location.hostname || '').toLowerCase().replace(/^www\./, '');
    var wl = window.__RH_WHITELIST || [];
    for (var i = 0; i < wl.length; i++) {{
      var w = wl[i];
      if (w && (h === w || (h.length > w.length && h.endsWith('.' + w)))) return true;
    }}
    return false;
  }}
  window.__RH_OPT = {{ adblock: ({adblock} && !__rhIsSitePaused()), sponsorblock: {sponsorblock}, codec: {codec}, optMedia: {opt_media}, autoHd: {auto_hd} }};
  // Never latch __RH_BOOTSTRAPPED on initial empty `about:blank` iframes so reused same-origin
  // LocalDOMWindow transitions to real HTTP(S) documents still bootstrap cleanly!
  var _rhProto = '';
  try {{ _rhProto = String(location && location.protocol || ''); }} catch(e) {{}}
  if (_rhProto !== 'http:' && _rhProto !== 'https:') return;
  if (window.__RH_BOOTSTRAPPED) {{
    if (window.__rhApplyOpt) window.__rhApplyOpt();
    return;
  }}
  window.__RH_BOOTSTRAPPED = true;
  var isMessengerTab = {is_msgr};
  var isEphemeralTab = {is_ephemeral};

  // 0. Chrome/Edge-identical background-tab autoplay deferral: tabs opened hidden in the background
  //     stay silent until first viewed (never blares audio over active tab, never clobbers Messenger chimes,
  //     and never re-arms on background reloads of previously viewed tabs!).
  (function() {{
    var skipBgDefer = {skip_bg_defer};
    if (isMessengerTab || skipBgDefer || typeof HTMLMediaElement === 'undefined' || !HTMLMediaElement.prototype) return;
    var alreadyVis = false;
    try {{ alreadyVis = sessionStorage.getItem('__rh_ever_vis') === '1'; }} catch(e) {{}}
    if (!document.hidden) {{
      try {{ sessionStorage.setItem('__rh_ever_vis', '1'); }} catch(e) {{}}
      return;
    }}
    if (alreadyVis) return;

    var deferring = true;
    var deferred = []; // Array of {{ el, resolvers, rejectors }}
    var origPlay = HTMLMediaElement.prototype.play;
    function upsertDeferred(el, res, rej) {{
      if (!el) return;
      var entry = null;
      for (var i = 0; i < deferred.length; i++) {{
        if (deferred[i].el === el) {{
          entry = deferred.splice(i, 1)[0];
          break;
        }}
      }}
      if (!entry) entry = {{ el: el, resolvers: [], rejectors: [] }};
      if (res) entry.resolvers.push(res);
      if (rej) entry.rejectors.push(rej);
      deferred.push(entry);
      if (deferred.length > 10) {{
        var dropped = deferred.shift();
        if (dropped) {{
          for (var j = 0; j < dropped.resolvers.length; j++) {{
            try {{ dropped.resolvers[j](); }} catch(e) {{}}
          }}
        }}
      }}
    }}
    var deferPlay = function() {{
      var self = this;
      if (deferring && document.hidden && !self.srcObject) {{
        try {{ if (!self.paused) self.pause(); }} catch(e) {{}}
        return new Promise(function(resolve, reject) {{
          upsertDeferred(self, resolve, reject);
        }});
      }}
      return origPlay.apply(self, arguments);
    }};
    HTMLMediaElement.prototype.play = deferPlay;
    function onHiddenPlay(ev) {{
      if (!deferring || !document.hidden) return;
      var el = ev && ev.target;
      if (el && (el.tagName === 'VIDEO' || el.tagName === 'AUDIO') && !el.srcObject) {{
        upsertDeferred(el, null, null);
        try {{ el.pause(); }} catch(e) {{}}
      }}
    }}
    function settleEntry(entry, err) {{
      var list = err ? entry.rejectors : entry.resolvers;
      for (var i = 0; i < list.length; i++) {{
        try {{ list[i](err); }} catch(e) {{}}
      }}
    }}
    function onFirstVisible() {{
      if (!deferring || document.hidden) return;
      deferring = false;
      try {{ sessionStorage.setItem('__rh_ever_vis', '1'); }} catch(e) {{}}
      // Only restore prototype if no downstream wrapper chained on top of deferPlay!
      try {{ if (HTMLMediaElement.prototype.play === deferPlay) HTMLMediaElement.prototype.play = origPlay; }} catch(e) {{}}
      document.removeEventListener('play', onHiddenPlay, true);
      document.removeEventListener('playing', onHiddenPlay, true);
      document.removeEventListener('visibilitychange', onFirstVisible, true);
      var list = deferred.slice();
      deferred.length = 0;
      if (!list.length) return;
      setTimeout(function() {{
        if (document.hidden) {{
          for (var k = 0; k < list.length; k++) settleEntry(list[k], null);
          return;
        }}
        var mainYt = document.querySelector('#movie_player video.html5-main-video, #shorts-player video.html5-main-video');
        var chosen = null;
        if (mainYt) {{
          for (var i = 0; i < list.length; i++) {{
            if (list[i].el === mainYt) {{ chosen = list[i]; break; }}
          }}
        }}
        if (!chosen) {{
          // Prefer unmuted audio/visible video first, then prominent visible video (works for position:fixed & FB/IG muted Reels!)
          for (var pass = 0; pass < 2 && !chosen; pass++) {{
            for (var i = list.length - 1; i >= 0; i--) {{
              var el = list[i].el;
              if (!el) continue;
              if (el.tagName === 'AUDIO') {{
                if (pass === 0 && !el.muted && el.volume > 0) {{ chosen = list[i]; break; }}
                if (pass === 1) {{ chosen = list[i]; break; }}
                continue;
              }}
              if (!el.isConnected) continue;
              var r = el.getBoundingClientRect();
              if (r.width <= 0 || r.height <= 0) continue;
              if (pass === 0 && !el.muted && el.volume > 0) {{
                chosen = list[i];
                break;
              }}
              if (pass === 1 && r.width >= 120 && r.height >= 80) {{
                chosen = list[i];
                break;
              }}
            }}
          }}
        }}
        for (var j = 0; j < list.length; j++) {{
          var item = list[j];
          if (item === chosen) {{
            try {{
              var p = origPlay.call(item.el);
              if (p && typeof p.then === 'function') {{
                (function(targetItem) {{
                  p.then(function() {{ settleEntry(targetItem, null); }}, function(err) {{ settleEntry(targetItem, err); }});
                }})(item);
              }} else {{
                settleEntry(item, null);
              }}
            }} catch(err) {{
              settleEntry(item, err);
            }}
          }} else {{
            settleEntry(item, null);
          }}
        }}
      }}, 80);
    }}
    document.addEventListener('play', onHiddenPlay, true);
    document.addEventListener('playing', onHiddenPlay, true);
    document.addEventListener('visibilitychange', onFirstVisible, true);
  }})();
  var host = (location.hostname || '').toLowerCase();
  var path = location.pathname || '';
  var isYT = host === 'youtube.com' || host.endsWith('.youtube.com') || host === 'youtu.be';
  var isYTM = host === 'music.youtube.com';
  var isSpotify = host === 'open.spotify.com' || host.endsWith('.spotify.com');
  var isMusicWeb = isYTM || isSpotify;
  var isIG = host === 'instagram.com' || host.endsWith('.instagram.com');
  var isThreads = host === 'threads.net' || host.endsWith('.threads.net')
               || host === 'threads.com' || host.endsWith('.threads.com');
  var isTikTok = host === 'tiktok.com' || host.endsWith('.tiktok.com');
  var isMeta = host === 'facebook.com' || host.endsWith('.facebook.com') || isIG || isThreads;
  var isSocial = isMeta || isTikTok;
  var isMessengerLive = host === 'messenger.com' || host.endsWith('.messenger.com')
    || (isMeta && (path === '/messages' || path.indexOf('/messages/') === 0));
  var isGeneralWeb = !isYT && !isMusicWeb && !isSocial && !isMessengerLive;
  // Never run YouTube DOM observers / SponsorBlock inside /live_chat iframes!
  if (isYT && path.indexOf('/live_chat') === 0) return;
  var isTop = (window === window.top);
  var isYtEmbed = isYT && path.indexOf('/embed/') === 0;

  // Drop Instagram / Threads / TikTok / YouTube Music / Spotify / general third-party analytics beacons BEFORE network serialization!
  if ((isIG || isThreads || isTikTok || isMusicWeb || isGeneralWeb) && navigator && typeof navigator.sendBeacon === 'function') {{
    try {{
      var origBeacon = navigator.sendBeacon.bind(navigator);
      navigator.sendBeacon = function(url, data) {{
        if (window.__RH_OPT && window.__RH_OPT.adblock) {{
          var u = String(url || '').toLowerCase();
          if (isGeneralWeb) {{
            if (u.indexOf('google-analytics.com/') !== -1
                || u.indexOf('analytics.google.com/') !== -1
                || u.indexOf('googletagmanager.com/') !== -1
                || u.indexOf('doubleclick.net/') !== -1
                || u.indexOf('googlesyndication.com/') !== -1
                || u.indexOf('clarity.ms/') !== -1
                || u.indexOf('static.cloudflareinsights.com/') !== -1
                || u.indexOf('/cdn-cgi/rum') !== -1
                || u.indexOf('connect.facebook.net/') !== -1
                || u.indexOf('analytics.tiktok.com/') !== -1
                || u.indexOf('hotjar.com/') !== -1
                || u.indexOf('mixpanel.com/') !== -1
                || u.indexOf('amplitude.com/') !== -1) {{
              return true;
            }}
          }} else if (u.indexOf('/logging/falco') !== -1
              || u.indexOf('logging_client_events') !== -1
              || u.indexOf('/ajax/bz') !== -1
              || u.indexOf('/api/v1/loom/') !== -1
              || u.indexOf('/monitor_browser/') !== -1
              || u.indexOf('/service/2/app_log/') !== -1
              || u.indexOf('tiktokv.com/v1/list') !== -1
              || u.indexOf('adeventtracker.spotify.com') !== -1
              || u.indexOf('log2.spotify.com') !== -1
              || u.indexOf('/gabo-receiver-service/') !== -1
              || u.indexOf('/ad-logic/') !== -1
              || u.indexOf('/api/stats/ads') !== -1
              || u.indexOf('/ptracking') !== -1) {{
            return true;
          }}
        }}
        return origBeacon(url, data);
      }};
    }} catch(e) {{}}
  }}

  var _rhLastHitTs = 0;
  function reportAdHit(detail) {{
    if (!isTop || !window.__RH_OPT || !window.__RH_OPT.adblock) return;
    var now = Date.now();
    if (now - _rhLastHitTs < 120) return;
    _rhLastHitTs = now;
    if (window.chrome && window.chrome.webview && window.chrome.webview.postMessage) {{
      try {{ window.chrome.webview.postMessage({{ type: 'ad_hit', detail: String(detail || 'dom-ad') }}); }} catch(e) {{}}
    }}
  }}

  // Auto-dismiss Web Notifications after 5s (clear requireInteraction so no sticky popup lingers on screen)
  // AND focus RustHub + this tab on click. OS-level DND suppression is enforced in WebView2 NotificationReceived!
  if (typeof window.Notification === 'function' && !window.__RH_NOTIF_WRAPPED) {{
    window.__RH_NOTIF_WRAPPED = true;
    window.__rhLastNativeNotifTs = 0;
    try {{
      var OrigNotif = window.Notification;
      var WrappedNotif = function(title, options) {{
        var opts = (options && typeof options === 'object') ? Object.assign({{}}, options) : {{}};
        if (!opts.__rhSynth) {{
          window.__rhLastNativeNotifTs = Date.now();
        }}
        opts.requireInteraction = false;
        delete opts.__rhSynth;
        var n = new OrigNotif(title, opts);
        var autoCloseTid = setTimeout(function() {{
          try {{ if (n && typeof n.close === 'function') n.close(); }} catch(e) {{}}
        }}, 5000);
        try {{
          n.addEventListener('close', function() {{ clearTimeout(autoCloseTid); }});
          n.addEventListener('click', function() {{
            clearTimeout(autoCloseTid);
            try {{ if (n && typeof n.close === 'function') n.close(); }} catch(e) {{}}
            if (window.chrome && window.chrome.webview && window.chrome.webview.postMessage) {{
              try {{ window.chrome.webview.postMessage({{ type: 'focus_tab' }}); }} catch(e) {{}}
            }}
          }});
        }} catch(e) {{}}
        return n;
      }};
      WrappedNotif.prototype = OrigNotif.prototype;
      Object.defineProperty(WrappedNotif, 'permission', {{ get: function() {{ return OrigNotif.permission; }} }});
      if (OrigNotif.requestPermission) WrappedNotif.requestPermission = OrigNotif.requestPermission.bind(OrigNotif);
      if ('maxActions' in OrigNotif) Object.defineProperty(WrappedNotif, 'maxActions', {{ get: function() {{ return OrigNotif.maxActions; }} }});
      window.Notification = WrappedNotif;
    }} catch(e) {{}}
  }}
  if (typeof ServiceWorkerRegistration === 'function' && ServiceWorkerRegistration.prototype && typeof ServiceWorkerRegistration.prototype.showNotification === 'function' && !window.__RH_SW_NOTIF_WRAPPED) {{
    window.__RH_SW_NOTIF_WRAPPED = true;
    try {{
      var origSwNotif = ServiceWorkerRegistration.prototype.showNotification;
      ServiceWorkerRegistration.prototype.showNotification = function(title, options) {{
        var reg = this;
        var opts = (options && typeof options === 'object') ? Object.assign({{}}, options) : {{}};
        opts.requireInteraction = false;
        var res = origSwNotif.call(reg, title, opts);
        if (res && typeof res.then === 'function') {{
          res.then(function() {{
            setTimeout(function() {{
              try {{
                if (reg && typeof reg.getNotifications === 'function') {{
                  reg.getNotifications(opts.tag ? {{ tag: opts.tag }} : undefined).then(function(list) {{
                    if (!list) return;
                    for (var i = 0; i < list.length; i++) {{
                      if (!opts.tag && list[i].title !== title) continue;
                      try {{ list[i].close(); }} catch(e) {{}}
                    }}
                  }}).catch(function() {{}});
                }}
              }} catch(e) {{}}
            }}, 5000);
          }}).catch(function() {{}});
        }}
        return res;
      }};
    }} catch(e) {{}}
  }}

  // 1. YouTube Video Codec Controller (strictly YouTube ONLY — NEVER downgrades Instagram/TikTok/Facebook/Threads VP9/AV1 HD quality!)
  if (isYT && (isTop || isYtEmbed)) {{
    function isBlockedCodec(typeStr, fps) {{
      var m = (window.__RH_OPT && window.__RH_OPT.codec) || 'Auto';
      if (m === 'Auto') return false;
      var t = String(typeStr || '').toLowerCase();
      if (t.indexOf('av01') !== -1 || t.indexOf('av1') !== -1) return true;
      if (m === 'H264Only' || m === 'H264_30fps') {{
        if (t.indexOf('vp9') !== -1 || t.indexOf('vp09') !== -1 || t.indexOf('vp8') !== -1 || t.indexOf('vp08') !== -1) return true;
      }}
      if (m === 'H264_30fps') {{
        if (typeof fps === 'number' && fps > 31) return true;
        var fm = t.match(/framerate=([0-9.]+)/);
        if (fm && parseFloat(fm[1]) > 31) return true;
      }}
      return false;
    }}
    if (window.MediaSource && MediaSource.isTypeSupported) {{
      var origITS = MediaSource.isTypeSupported.bind(MediaSource);
      MediaSource.isTypeSupported = function(t) {{
        if (isBlockedCodec(t)) return false;
        return origITS(t);
      }};
    }}
    if (HTMLMediaElement && HTMLMediaElement.prototype.canPlayType) {{
      var origCPT = HTMLMediaElement.prototype.canPlayType;
      HTMLMediaElement.prototype.canPlayType = function(t) {{
        if (isBlockedCodec(t)) return '';
        return origCPT.call(this, t);
      }};
    }}
    if (navigator.mediaCapabilities && navigator.mediaCapabilities.decodingInfo) {{
      var origDI = navigator.mediaCapabilities.decodingInfo.bind(navigator.mediaCapabilities);
      navigator.mediaCapabilities.decodingInfo = function(cfg) {{
        if (cfg && cfg.video && isBlockedCodec(cfg.video.contentType, cfg.video.framerate)) {{
          return Promise.resolve({{ supported: false, smooth: false, powerEfficient: false }});
        }}
        return origDI(cfg);
      }};
    }}

    // 2. YouTube Ad JSON Scrubbing & Anti-AdBlock Enforcement Neutralizer
    //    (intercepts ytInitialPlayerResponse, ytInitialData, JSON.parse & fetch Response.json)
    if (isTop) {{
      try {{
        if (!window.adsbygoogle) window.adsbygoogle = {{ loaded: true, push: function(){{}} }};
      }} catch(e) {{}}
    }}
    function scrubAds(obj, depth) {{
      if (!obj || typeof obj !== 'object') return obj;
      var d = depth || 0;
      if (d > 7) return obj;
      if (!window.__RH_OPT || !window.__RH_OPT.adblock) return obj;
      try {{
        if (Array.isArray(obj)) {{
          if (obj.length <= 40) {{
            for (var i = obj.length - 1; i >= 0; i--) {{
              var el = obj[i];
              if (!el || typeof el !== 'object') continue;
              if (el.openPopupAction && el.openPopupAction.popup
                  && ('enforcementMessageViewModel' in el.openPopupAction.popup
                      || 'ytdEnforcementMessageViewModel' in el.openPopupAction.popup)) {{
                obj.splice(i, 1);
                reportAdHit('youtube:enforcement-action-removed');
                continue;
              }}
              scrubAds(el, d + 1);
            }}
          }}
          return obj;
        }}
        var scrubbed = 0;
        if (Array.isArray(obj.adPlacements) && obj.adPlacements.length) {{ scrubbed += obj.adPlacements.length; obj.adPlacements = []; }}
        if (Array.isArray(obj.playerAds) && obj.playerAds.length) {{ scrubbed += obj.playerAds.length; obj.playerAds = []; }}
        if (Array.isArray(obj.adSlots) && obj.adSlots.length) {{ scrubbed += obj.adSlots.length; obj.adSlots = []; }}
        if (scrubbed > 0) reportAdHit('youtube:player-ad-slot (' + scrubbed + ')');
        if ('enforcementMessageViewModel' in obj) {{
          delete obj.enforcementMessageViewModel;
          reportAdHit('youtube:enforcement-model-scrubbed');
        }}
        if ('ytdEnforcementMessageViewModel' in obj) {{
          delete obj.ytdEnforcementMessageViewModel;
          reportAdHit('youtube:enforcement-model-scrubbed');
        }}
        if (obj.auxiliaryUi && typeof obj.auxiliaryUi === 'object' && obj.auxiliaryUi.message
            && typeof obj.auxiliaryUi.message === 'object' && 'enforcementMessageViewModel' in obj.auxiliaryUi.message) {{
          delete obj.auxiliaryUi.message.enforcementMessageViewModel;
          if (Object.keys(obj.auxiliaryUi.message).length === 0) delete obj.auxiliaryUi.message;
          reportAdHit('youtube:enforcement-aux-scrubbed');
        }}
        if (obj.playerResponse && typeof obj.playerResponse === 'object') {{
          scrubAds(obj.playerResponse, d + 1);
        }}
        if (Array.isArray(obj.onResponseReceivedActions)) {{
          scrubAds(obj.onResponseReceivedActions, d + 1);
        }}
        if (Array.isArray(obj.onResponseReceivedEndpoints)) {{
          scrubAds(obj.onResponseReceivedEndpoints, d + 1);
        }}
      }} catch(e) {{}}
      return obj;
    }}
    function maybeScrubPayload(res) {{
      if (!res || typeof res !== 'object') return;
      scrubAds(res, 0);
    }}
    try {{
      var _rhInitPR = window.ytInitialPlayerResponse;
      if (_rhInitPR) scrubAds(_rhInitPR, 0);
      Object.defineProperty(window, 'ytInitialPlayerResponse', {{
        configurable: true,
        get: function() {{ return _rhInitPR; }},
        set: function(v) {{ _rhInitPR = scrubAds(v, 0); }}
      }});
    }} catch(e) {{}}
    try {{
      var _rhInitData = window.ytInitialData;
      if (_rhInitData) scrubAds(_rhInitData, 0);
      Object.defineProperty(window, 'ytInitialData', {{
        configurable: true,
        get: function() {{ return _rhInitData; }},
        set: function(v) {{ _rhInitData = scrubAds(v, 0); }}
      }});
    }} catch(e) {{}}
    var origParse = JSON.parse;
    JSON.parse = function(text) {{
      var res = origParse.apply(this, arguments);
      if (typeof text === 'string' && text.length >= 200
          && (text.indexOf('adPlacements') !== -1
              || text.indexOf('playerAds') !== -1
              || text.indexOf('adSlots') !== -1
              || text.indexOf('enforcementMessageViewModel') !== -1
              || text.indexOf('ytdEnforcementMessageViewModel') !== -1)) {{
        maybeScrubPayload(res);
      }}
      return res;
    }};
    if (window.Response && Response.prototype.json) {{
      var origJson = Response.prototype.json;
      Response.prototype.json = function() {{
        return origJson.apply(this, arguments).then(function(data) {{
          maybeScrubPayload(data);
          return data;
        }});
      }};
    }}
  }}

  window.__rhApplyOpt = function() {{
    var opt = window.__RH_OPT || {{}};
    var id = '__rh_opt_css';
    var st = document.getElementById(id);
    var rules = [];
    if (isYT && opt.optMedia) {{
      rules.push('#cinematics, #cinematics-container, ytd-watch-flexy #cinematics, .ytd-watch-flexy #cinematics {{ display: none !important; }}');
    }}
    if (isYT && opt.adblock) {{
      // Keep .ytp-ad-module visible so .ytp-skip-ad-button remains clickable if an SSAI ad ever slips through!
      rules.push('ytd-ad-slot-renderer, ytd-in-feed-ad-layout-renderer, ytd-banner-promo-renderer, ytd-promoted-sparkles-web-renderer, ytd-display-ad-renderer, ytd-action-companion-ad-renderer, ytd-companion-slot-renderer, ytd-merch-shelf-renderer, #masthead-ad, .ytp-ad-overlay-container, .ytp-ad-text-overlay, .ytp-ad-image-overlay {{ display: none !important; }}');
      rules.push('ytd-enforcement-message-view-model, tp-yt-paper-dialog:has(ytd-enforcement-message-view-model), ytd-popup-container tp-yt-paper-dialog:has(ytd-enforcement-message-view-model), #player-error-message-container:has(ytd-enforcement-message-view-model) {{ display: none !important; visibility: hidden !important; pointer-events: none !important; }}');
    }}
    if (isYTM && opt.adblock) {{
      rules.push('ytmusic-mealbar-promo-renderer, ytmusic-upsell-dialog-renderer, .ytmusic-nav-bar-upsell {{ display: none !important; }}');
    }}
    if (isSpotify && opt.adblock) {{
      rules.push('[data-testid="billboard-ad"], [data-testid="leaderboard-ad"], [data-testid="ad-slot"], [data-testid="hpto-parent"], [class*="AdSlot"] {{ display: none !important; }}');
    }}
    if (isMusicWeb && opt.optMedia) {{
      if (isYTM) {{
        rules.push('ytmusic-responsive-list-item-renderer, ytmusic-two-row-item-renderer {{ contain: layout style; }}');
        rules.push('ytmusic-player-page .background-gradient, .ytmusic-player-page .background-gradient {{ display: none !important; }}');
      }}
      if (isSpotify) {{
        rules.push('[data-testid="tracklist-row"] {{ contain: layout style; }}');
        rules.push('html {{ scrollbar-width: thin; }}');
      }}
      // Freeze CSS visualizers, glow pulses & skeleton animations to 0% GPU when tab is hidden while keeping audio 100% uninterrupted!
      rules.push('html.__rh_music_hidden *, html.__rh_music_hidden *::before, html.__rh_music_hidden *::after {{ animation-play-state: paused !important; transition: none !important; }}');
      if (document.documentElement) document.documentElement.classList.toggle('__rh_music_hidden', Boolean(document.hidden));
    }} else if (isMusicWeb && document.documentElement) {{
      document.documentElement.classList.remove('__rh_music_hidden');
    }}
    if (isSocial && opt.adblock) {{
      rules.push('.__rh_meta_ad_hidden {{ display: none !important; }}');
    }}
    if (isTikTok && opt.adblock) {{
      // Hide intrusive floating "Get App" promo buttons without touching login/settings/video controls
      rules.push('[data-e2e="bottom-get-app-btn"], [class*="DivGetAppContainer"], [class*="StyledGetAppButton"] {{ display: none !important; }}');
    }}
    if (isSocial && !isMessengerTab && opt.optMedia) {{
      if (isIG || isThreads) {{
        rules.push('article, [role="article"] {{ contain: layout style; }}');
      }}
      if (isIG || isThreads || isTikTok) {{
        rules.push('html {{ scrollbar-width: thin; }}');
      }}
      // Freeze idle CSS shimmers, spinning vinyls, story rings & skeleton loaders without universal * style recalc!
      rules.push('html.__rh_social_hidden video, html.__rh_social_hidden canvas, html.__rh_social_hidden svg, html.__rh_social_hidden [class*="animate"], html.__rh_social_hidden [class*="spinner"], html.__rh_social_hidden [class*="skeleton"], html.__rh_social_hidden [class*="shimmer"] {{ animation-play-state: paused !important; transition: none !important; }}');
      if (document.documentElement) document.documentElement.classList.toggle('__rh_social_hidden', Boolean(document.hidden));
    }} else if (isSocial && document.documentElement) {{
      document.documentElement.classList.remove('__rh_social_hidden');
    }}
    if (isGeneralWeb && opt.optMedia) {{
      rules.push('html {{ scrollbar-width: thin; }}');
      rules.push('html.__rh_gen_hidden video, html.__rh_gen_hidden canvas, html.__rh_gen_hidden svg, html.__rh_gen_hidden [class*="animate"], html.__rh_gen_hidden [class*="spinner"] {{ animation-play-state: paused !important; transition: none !important; }}');
      if (document.documentElement) document.documentElement.classList.toggle('__rh_gen_hidden', Boolean(document.hidden));
    }} else if (isGeneralWeb && document.documentElement) {{
      document.documentElement.classList.remove('__rh_gen_hidden');
    }}
    if (rules.length) {{
      if (!st) {{
        st = document.createElement('style');
        st.id = id;
        (document.head || document.documentElement).appendChild(st);
      }}
      st.textContent = rules.join('\n');
    }} else if (st) {{
      st.remove();
    }}
    if (window.__rhRestoreAdMute && !opt.adblock) window.__rhRestoreAdMute();
    if (window.__rhSbRefresh) window.__rhSbRefresh();
    if (window.__rhMetaRefresh) window.__rhMetaRefresh();
    if (window.__rhMusicRefresh) window.__rhMusicRefresh();
    if (window.__rhAutoHdRefresh) window.__rhAutoHdRefresh();
    if (window.__rhGenRefresh) window.__rhGenRefresh();
  }};

  window.__rhFlushHiddenVideos = function(forceAll) {{
    var pausedAny = false;
    try {{
      var pipEl = document.pictureInPictureElement || null;
      if (forceAll && pipEl && document.exitPictureInPicture) {{
        pausedAny = true;
        try {{ document.exitPictureInPicture().catch(function(){{}}); }} catch(e) {{}}
      }}
      var media = document.querySelectorAll('video, audio');
      for (var i = 0; i < media.length; i++) {{
        var m = media[i];
        if (!forceAll && pipEl && m === pipEl) continue;
        if (!m.paused && !m.srcObject && (forceAll || document.hidden || m.muted)) {{
          m.pause();
          pausedAny = true;
        }}
      }}
    }} catch(e) {{}}
    return pausedAny ? 'paused' : 'ok';
  }};

  document.addEventListener('DOMContentLoaded', function() {{
    window.__rhApplyOpt();

    // YouTube lightweight ad-skipper fallback (top-level & /embed/ players only; never /live_chat!)
    if (isYT && (isTop || isYtEmbed)) {{
      if (window.ytInitialPlayerResponse && window.__RH_OPT.adblock) {{
        try {{
          window.ytInitialPlayerResponse.adPlacements = [];
          window.ytInitialPlayerResponse.playerAds = [];
          window.ytInitialPlayerResponse.adSlots = [];
        }} catch(e) {{}}
      }}
      function getActiveYtVideo() {{
        if (location.pathname.indexOf('/shorts/') === 0) {{
          var sv = document.querySelector('#shorts-player video.html5-main-video')
            || document.querySelector('ytd-reel-video-renderer[is-active] video');
          if (sv) return sv;
        }}
        var mv = document.querySelector('#movie_player video.html5-main-video');
        if (mv) return mv;
        var allMain = document.querySelectorAll('video.html5-main-video');
        for (var k = 0; k < allMain.length; k++) {{
          if (!allMain[k].closest || !allMain[k].closest('#inline-preview-player, ytd-video-preview')) return allMain[k];
        }}
        return null;
      }}
      function dismissYtEnforcement() {{
        if (!window.__RH_OPT || !window.__RH_OPT.adblock) return;
        var nodes = document.querySelectorAll('ytd-enforcement-message-view-model');
        if (!nodes || !nodes.length) return;
        for (var i = 0; i < nodes.length; i++) {{
          var el = nodes[i];
          var dlg = el.closest ? el.closest('tp-yt-paper-dialog, yt-dialog-view-model, #dialog') : null;
          var scope = dlg || el;
          var btn = scope.querySelector('#dismiss-button button, button[aria-label="Close"], button[aria-label="Đóng"], yt-icon-button#close-button, #dismiss-button');
          if (btn && btn.click) {{
            try {{ btn.click(); }} catch(e) {{}}
          }}
          if (dlg) {{
            try {{ if (typeof dlg.close === 'function') dlg.close(); }} catch(e) {{}}
            try {{ dlg.removeAttribute('opened'); dlg.setAttribute('aria-hidden', 'true'); }} catch(e) {{}}
          }}
          try {{ el.remove(); }} catch(e) {{}}
        }}
        var openDlgs = document.querySelectorAll('tp-yt-paper-dialog');
        var hasOtherOpen = false;
        for (var d = 0; d < openDlgs.length; d++) {{
          var od = openDlgs[d];
          if (od.hasAttribute('opened') && (!window.getComputedStyle || getComputedStyle(od).display !== 'none')) {{
            hasOtherOpen = true;
            break;
          }}
        }}
        if (!hasOtherOpen) {{
          var bds = document.querySelectorAll('tp-yt-iron-overlay-backdrop.opened, tp-yt-iron-overlay-backdrop[opened]');
          for (var b = 0; b < bds.length; b++) {{
            try {{ bds[b].classList.remove('opened'); bds[b].removeAttribute('opened'); }} catch(e) {{}}
          }}
          try {{
            if (document.body) document.body.style.overflow = '';
            if (document.documentElement) document.documentElement.style.overflow = '';
          }} catch(e) {{}}
        }}
        var v = getActiveYtVideo();
        if (v && v.paused && !v.ended && !document.hidden) {{
          try {{ var p = v.play(); if (p && p.catch) p.catch(function(){{}}); }} catch(e) {{}}
        }}
        reportAdHit('youtube:enforcement-dismissed');
      }}
      var ytTimer = 0;
      var adPoll = 0;
      var savedMuteBeforeAd = null;
      var mutedAdVideo = null;
      var observedPlayer = null;
      var observedPopup = null;
      function stopAdPoll() {{
        if (adPoll) {{ clearInterval(adPoll); adPoll = 0; }}
      }}
      function restoreAdMute(fallbackVideo) {{
        stopAdPoll();
        var v = mutedAdVideo || fallbackVideo;
        if (savedMuteBeforeAd !== null && v) {{
          try {{ v.muted = savedMuteBeforeAd; }} catch(e) {{}}
        }}
        savedMuteBeforeAd = null;
        mutedAdVideo = null;
      }}
      window.__rhRestoreAdMute = function() {{ restoreAdMute(getActiveYtVideo()); }};
      function checkYtAd() {{
        if (!window.__RH_OPT || !window.__RH_OPT.adblock) {{
          restoreAdMute(getActiveYtVideo());
          return;
        }}
        var player = document.querySelector('.html5-video-player.ad-showing');
        var v = player ? (player.querySelector('video.html5-main-video') || getActiveYtVideo()) : (mutedAdVideo || getActiveYtVideo());
        if (!player) {{
          restoreAdMute(v);
          return;
        }}
        if (v) {{
          if (savedMuteBeforeAd === null) {{
            savedMuteBeforeAd = !!v.muted;
            mutedAdVideo = v;
            reportAdHit('youtube:ssai-ad-skipped');
          }}
          v.muted = true;
          if (isFinite(v.duration) && v.duration > 0) {{
            try {{ v.currentTime = v.duration; }} catch(e) {{}}
          }}
        }}
        var skip = player.querySelector('.ytp-skip-ad-button, .ytp-ad-skip-button-modern, .ytp-ad-skip-button');
        if (skip) skip.click();
        // Self-terminating 250ms retry ONLY while .ad-showing is active (catches delayed duration & 5s Skip button!)
        if (!adPoll) {{
          adPoll = setInterval(checkYtAd, 250);
        }}
      }}
      // Targeted single-node observer strictly on the active player (#shorts-player on /shorts/, #movie_player otherwise)
      var playerObs = new MutationObserver(function() {{
        if (ytTimer) return;
        ytTimer = setTimeout(function() {{
          ytTimer = 0;
          checkYtAd();
          if (window.__rhSbCheckDom) window.__rhSbCheckDom();
        }}, 80);
      }});
      var popupObs = new MutationObserver(function() {{
        dismissYtEnforcement();
      }});
      function attachPlayerObserver() {{
        dismissYtEnforcement();
        var pc = document.querySelector('ytd-popup-container');
        if (pc && pc !== observedPopup) {{
          popupObs.disconnect();
          observedPopup = pc;
          popupObs.observe(pc, {{ childList: true, subtree: true }});
        }}
        var isShorts = location.pathname.indexOf('/shorts/') === 0;
        var target = isShorts
          ? (document.getElementById('shorts-player') || document.getElementById('movie_player'))
          : (document.getElementById('movie_player') || document.getElementById('shorts-player'));
        if (target && target !== observedPlayer) {{
          playerObs.disconnect();
          observedPlayer = target;
          playerObs.observe(target, {{ attributes: true, attributeFilter: ['class'] }});
          checkYtAd();
        }}
      }}
      attachPlayerObserver();
      var bootPolls = 0;
      var bootInt = setInterval(function() {{
        attachPlayerObserver();
        if (window.__rhSbCheckDom) window.__rhSbCheckDom();
        bootPolls++;
        if ((observedPlayer && observedPopup && bootPolls >= 8) || bootPolls >= 20) {{
          clearInterval(bootInt);
        }}
      }}, 250);
      var onYtNav = function() {{
        setTimeout(function() {{
          attachPlayerObserver();
          if (window.__rhSbCheckDom) window.__rhSbCheckDom();
        }}, 160);
      }};
      window.addEventListener('yt-navigate-finish', onYtNav);
      window.addEventListener('yt-page-data-updated', onYtNav);
      window.addEventListener('yt-player-updated', function() {{
        attachPlayerObserver();
        if (window.__rhSbCheckDom) window.__rhSbCheckDom();
      }});
      window.addEventListener('popstate', onYtNav);

      // SponsorBlock for YouTube (top-level document only: k-anonymity Rust IPC proxy + timeline markers + Undo toast)
      if (isTop) (function initSponsorBlock() {{
        var CAT_META = {{
          sponsor:        {{ label: 'Tài trợ',         color: '#00d400' }},
          selfpromo:      {{ label: 'Tự quảng bá',     color: '#ffff00' }},
          interaction:    {{ label: 'Nhắc tương tác',  color: '#cc00ff' }},
          intro:          {{ label: 'Mở đầu',          color: '#00ffff' }},
          outro:          {{ label: 'Kết thúc',        color: '#0202ed' }},
          preview:        {{ label: 'Tóm tắt/Preview', color: '#008fd6' }},
          music_offtopic: {{ label: 'Đoạn ngoài nhạc', color: '#ff9900' }}
        }};
        var curVid = '';
        var lastHref = '';
        var segments = [];
        var skipped = Object.create(null);
        var toastTimer = 0;
        var boundVideo = null;
        var sbWasEnabled = !!(window.__RH_OPT && window.__RH_OPT.sponsorblock);

        function extractVideoId() {{
          try {{
            var u = new URL(location.href);
            var v = u.searchParams.get('v');
            if (v && /^[A-Za-z0-9_-]{{8,16}}$/.test(v)) return v;
            var m = u.pathname.match(/^\/(?:shorts|live|embed)\/([A-Za-z0-9_-]{{8,16}})/);
            if (m) return m[1];
          }} catch(e) {{}}
          return '';
        }}

        function clearBarMarkers() {{
          var old = document.getElementById('__rh_sb_bar');
          if (old) old.remove();
        }}

        function clearToast() {{
          if (toastTimer) {{ clearTimeout(toastTimer); toastTimer = 0; }}
          var t = document.getElementById('__rh_sb_toast');
          if (t) t.remove();
        }}

        function renderBarMarkers() {{
          clearBarMarkers();
          if (!window.__RH_OPT || !window.__RH_OPT.sponsorblock || !segments.length) return;
          if (location.pathname.indexOf('/shorts/') === 0) return;
          var v = getActiveYtVideo();
          // Mount on .ytp-chapters-container (full 100% scrubber width even on chaptered videos!) instead of Chapter 1's .ytp-progress-list!
          var plist = document.querySelector('#movie_player .ytp-chapters-container')
            || document.querySelector('#movie_player .ytp-progress-bar')
            || document.querySelector('#movie_player .ytp-progress-list');
          if (!v || !plist || !isFinite(v.duration) || v.duration <= 0) return;
          try {{ if (getComputedStyle(plist).position === 'static') plist.style.position = 'relative'; }} catch(e) {{}}
          var wrap = document.createElement('div');
          wrap.id = '__rh_sb_bar';
          wrap.style.cssText = 'position:absolute;left:0;right:0;top:0;bottom:0;height:100%;min-height:3px;pointer-events:none;z-index:35;';
          var dur = v.duration;
          for (var i = 0; i < segments.length; i++) {{
            var s = segments[i];
            var left = Math.max(0, Math.min(100, (s.start / dur) * 100));
            var width = Math.max(0.25, Math.min(100 - left, ((s.end - s.start) / dur) * 100));
            var bar = document.createElement('div');
            var col = (CAT_META[s.category] && CAT_META[s.category].color) || '#00d400';
            bar.style.cssText = 'position:absolute;top:0;bottom:0;left:' + left + '%;width:' + width + '%;background:' + col + ';opacity:0.75;';
            wrap.appendChild(bar);
          }}
          plist.appendChild(wrap);
        }}

        function showSkipToast(seg, videoEl) {{
          var host = document.fullscreenElement || document.body || document.documentElement;
          if (!host) return;
          clearToast();
          var meta = CAT_META[seg.category] || {{ label: 'Tài trợ', color: '#00d400' }};
          var el = document.createElement('div');
          el.id = '__rh_sb_toast';
          el.style.cssText = 'position:fixed;right:18px;bottom:76px;z-index:2147483646;display:flex;align-items:center;gap:10px;padding:8px 13px;border-radius:8px;background:rgba(20,20,24,0.92);color:#f4f4f6;border:1px solid rgba(255,255,255,0.14);font:500 12.5px "Segoe UI",sans-serif;box-shadow:0 6px 20px rgba(0,0,0,0.45);backdrop-filter:blur(8px);';
          var stopEv = function(ev) {{ ev.stopPropagation(); }};
          el.addEventListener('mousedown', stopEv);
          el.addEventListener('pointerdown', stopEv);
          el.addEventListener('mouseup', stopEv);
          el.addEventListener('click', stopEv);
          var dot = document.createElement('span');
          dot.style.cssText = 'width:8px;height:8px;border-radius:50%;background:' + meta.color + ';flex-shrink:0;';
          var txt = document.createElement('span');
          txt.textContent = 'SponsorBlock · Đã bỏ qua ' + meta.label;
          var btn = document.createElement('button');
          btn.type = 'button';
          btn.textContent = 'Hoàn tác';
          btn.style.cssText = 'margin-left:4px;padding:3px 9px;border-radius:5px;border:1px solid rgba(255,255,255,0.22);background:rgba(255,255,255,0.1);color:#fff;cursor:pointer;font:600 11.5px "Segoe UI",sans-serif;';
          btn.onclick = function(ev) {{
            if (ev) {{ ev.preventDefault(); ev.stopPropagation(); }}
            // Mark all overlapping segments skipped so Undo never immediately re-skips on sibling categories
            for (var j = 0; j < segments.length; j++) {{
              var os = segments[j];
              if (os.start < seg.end && os.end > seg.start) {{
                var okey = os.uuid || (os.start + '-' + os.end);
                skipped[okey] = true;
              }}
            }}
            if (videoEl) {{
              try {{
                var wasEndedOrPaused = videoEl.ended || videoEl.paused;
                videoEl.currentTime = seg.start;
                if (wasEndedOrPaused) {{
                  var p = videoEl.play();
                  if (p && p.catch) p.catch(function(){{}});
                }}
              }} catch(e) {{}}
            }}
            clearToast();
          }};
          el.appendChild(dot);
          el.appendChild(txt);
          el.appendChild(btn);
          host.appendChild(el);
          toastTimer = setTimeout(clearToast, 4500);
        }}

        function trySkipSegment(v) {{
          if (!v || v.paused || v.readyState < 1 || !isFinite(v.currentTime) || !segments.length) return;
          var player = document.querySelector('.html5-video-player.ad-showing');
          if (player) return;
          var t = v.currentTime;
          for (var i = 0; i < segments.length; i++) {{
            var s = segments[i];
            var key = s.uuid || (s.start + '-' + s.end);
            if (!skipped[key] && t >= s.start && t < s.end - 0.35) {{
              try {{
                window.__rhLastSeekTs = Date.now();
                v.currentTime = s.end;
                skipped[key] = true;
                showSkipToast(s, v);
              }} catch(e) {{}}
              break;
            }}
          }}
        }}

        function onTimeUpdate(ev) {{
          if (!window.__RH_OPT || !window.__RH_OPT.sponsorblock) return;
          // Detect URL/video changes BEFORE `!segments.length` early-return (fixes 0-segment -> segmented video & Shorts swipes!)
          if (location.href !== lastHref) {{
            lastHref = location.href;
            var liveVid = extractVideoId();
            if (liveVid !== curVid) {{
              requestForCurrentVideo(false);
              return;
            }}
          }}
          if (segments.length && !document.getElementById('__rh_sb_bar') && location.pathname.indexOf('/shorts/') !== 0) {{
            renderBarMarkers();
          }}
          trySkipSegment(ev.target);
        }}

        function bindVideo() {{
          var v = getActiveYtVideo();
          if (v && v !== boundVideo) {{
            if (boundVideo) {{
              boundVideo.removeEventListener('timeupdate', onTimeUpdate);
              boundVideo.removeEventListener('loadedmetadata', renderBarMarkers);
              boundVideo.removeEventListener('durationchange', renderBarMarkers);
            }}
            boundVideo = v;
            v.addEventListener('timeupdate', onTimeUpdate);
            v.addEventListener('loadedmetadata', renderBarMarkers);
            v.addEventListener('durationchange', renderBarMarkers);
            renderBarMarkers();
            trySkipSegment(v);
          }} else if (v) {{
            if (segments.length && !document.getElementById('__rh_sb_bar') && location.pathname.indexOf('/shorts/') !== 0) {{
              renderBarMarkers();
            }}
            trySkipSegment(v);
          }}
        }}

        function requestForCurrentVideo(force) {{
          if (!window.__RH_OPT || !window.__RH_OPT.sponsorblock) {{
            curVid = '';
            segments = [];
            clearBarMarkers();
            clearToast();
            return;
          }}
          var vid = extractVideoId();
          lastHref = location.href;
          if (!force && vid === curVid) {{ bindVideo(); return; }}
          curVid = vid;
          segments = [];
          skipped = Object.create(null);
          clearBarMarkers();
          if (!vid) return;
          if (window.chrome && window.chrome.webview && window.chrome.webview.postMessage) {{
            try {{ window.chrome.webview.postMessage({{ type: 'sb_fetch', videoId: vid }}); }} catch(e) {{}}
          }}
          bindVideo();
        }}

        // Piggyback on the debounced YouTube DOM observer (0% idle CPU) to catch late Polymer hydration & Shorts swipes!
        window.__rhSbCheckDom = function() {{
          if (!window.__RH_OPT || !window.__RH_OPT.sponsorblock) return;
          if (location.href === lastHref && curVid && boundVideo === getActiveYtVideo()) return;
          var vid = extractVideoId();
          lastHref = location.href;
          if (vid !== curVid) {{
            requestForCurrentVideo(false);
          }} else if (vid) {{
            bindVideo();
          }}
        }};

        window.__rhSbRefresh = function() {{
          var nowOn = !!(window.__RH_OPT && window.__RH_OPT.sponsorblock);
          if (!nowOn) {{
            sbWasEnabled = false;
            curVid = '';
            segments = [];
            clearBarMarkers();
            clearToast();
          }} else if (!sbWasEnabled || !curVid) {{
            sbWasEnabled = true;
            requestForCurrentVideo(true);
          }} else {{
            // SponsorBlock was already active on this video -> preserve Undo/skipped state & existing segments!
            bindVideo();
          }}
        }};

        if (window.chrome && window.chrome.webview) {{
          window.chrome.webview.addEventListener('message', function(ev) {{
            var d = ev && ev.data;
            if (!d || d.type !== 'sb_segments') return;
            if (d.videoId !== curVid) return;
            segments = Array.isArray(d.segments) ? d.segments : [];
            bindVideo();
            renderBarMarkers();
          }});
        }}

        document.addEventListener('loadedmetadata', function(ev) {{
          if (ev && ev.target && ev.target.tagName === 'VIDEO' && ev.target.closest && ev.target.closest('#movie_player, #shorts-player')) {{
            if (window.__rhSbCheckDom) window.__rhSbCheckDom();
            bindVideo();
            renderBarMarkers();
          }}
        }}, true);
        window.addEventListener('yt-navigate-start', function() {{
          curVid = '';
          lastHref = location.href;
          segments = [];
          skipped = Object.create(null);
          clearBarMarkers();
          clearToast();
        }});
        window.addEventListener('yt-navigate-finish', function() {{ setTimeout(function(){{ requestForCurrentVideo(false); }}, 150); }});
        window.addEventListener('yt-page-data-updated', function() {{ setTimeout(function(){{ requestForCurrentVideo(false); }}, 150); }});
        window.addEventListener('popstate', function() {{ setTimeout(function(){{ requestForCurrentVideo(false); }}, 150); }});
        setTimeout(function(){{ requestForCurrentVideo(false); }}, 350);
      }})();

      // Pause off-screen YouTube hover-preview <video> decoders on Home/Subscriptions/Search feeds
      // (strictly excludes #movie_player, #shorts-player, and Picture-in-Picture!)
      if (isTop && ('IntersectionObserver' in window)) {{
        var ytPrevIo = new IntersectionObserver(function(entries) {{
          if (!window.__RH_OPT || !window.__RH_OPT.optMedia) return;
          for (var i = 0; i < entries.length; i++) {{
            var e = entries[i];
            var vid = e.target;
            if (!e.isIntersecting && vid && !vid.paused && !vid.srcObject && vid !== document.pictureInPictureElement) {{
              if (!vid.closest('#movie_player, #shorts-player')) {{
                try {{ vid.pause(); }} catch(err) {{}}
              }}
            }}
          }}
        }}, {{ threshold: 0.05 }});
        var ytPrevSeen = new WeakSet();
        var scanYtPreviews = function() {{
          if (!window.__RH_OPT || !window.__RH_OPT.optMedia) return;
          var pvs = document.querySelectorAll('ytd-video-preview video, #inline-preview-player video');
          for (var i = 0; i < pvs.length; i++) {{
            if (!ytPrevSeen.has(pvs[i])) {{
              ytPrevSeen.add(pvs[i]);
              ytPrevIo.observe(pvs[i]);
            }}
          }}
        }};
        window.addEventListener('yt-navigate-finish', function() {{ setTimeout(scanYtPreviews, 400); }});
        document.addEventListener('mouseover', function(ev) {{
          if (ev.target && ev.target.closest && ev.target.closest('ytd-video-preview, #inline-preview-player')) {{
            scanYtPreviews();
          }}
        }}, {{ passive: true }});
      }}
    }}

    if (isSocial && isTop && !isMessengerTab) {{
      var io = ('IntersectionObserver' in window) ? new IntersectionObserver(function(entries) {{
        if (!window.__RH_OPT || !window.__RH_OPT.optMedia) return;
        for (var i = 0; i < entries.length; i++) {{
          var e = entries[i];
          // Never pause live WebRTC camera/call/screen MediaStreams (`srcObject != null`) or active Picture-in-Picture!
          if (!e.isIntersecting && e.target && !e.target.paused && !e.target.srcObject && e.target !== document.pictureInPictureElement) {{
            try {{ e.target.pause(); }} catch(err) {{}}
          }}
        }}
      }}, {{ threshold: 0.05 }}) : null;

      var observedVids = new WeakSet();
      var AD_LINK_SEL = 'a[href*="/ads/about"], a[aria-label="Được tài trợ"], a[aria-label="Sponsored"], span[aria-label="Được tài trợ"], span[aria-label="Sponsored"]';
      function hideMetaSponsoredCard(card, detail) {{
        if (!card || card.classList.contains('__rh_meta_ad_hidden')) return;
        // Pause any video inside the sponsored card immediately so hidden ad videos stop decoding!
        try {{
          var av = card.querySelectorAll('video');
          for (var k = 0; k < av.length; k++) {{
            if (av[k] && !av[k].paused && !av[k].srcObject) av[k].pause();
          }}
        }} catch(e) {{}}
        card.classList.add('__rh_meta_ad_hidden');
        reportAdHit(detail);
      }}
      function optimizeSocialImg(img) {{
        if (!img || img.tagName !== 'IMG') return;
        if (img.decoding !== 'async') {{
          try {{ img.decoding = 'async'; }} catch(e) {{}}
        }}
        if (!img.complete && !img.getAttribute('loading')) {{
          if ((img.width === 0 || img.width > 56) && img.closest && img.closest('article, main, [role="article"]') && !img.closest('header, nav')) {{
            try {{ img.loading = 'lazy'; }} catch(e) {{}}
          }}
        }}
      }}
      function checkSocialSponsoredArticle(art) {{
        if (!art || art.classList.contains('__rh_meta_ad_hidden')) return;
        var hdr = art.querySelector('header') || art.firstElementChild;
        if (!hdr || !hdr.querySelectorAll) return;
        var spans = hdr.querySelectorAll('span');
        var lim = Math.min(spans.length, 16);
        for (var i = 0; i < lim; i++) {{
          var sp = spans[i];
          if (!sp || sp.childElementCount !== 0) continue;
          if (sp.closest && sp.closest('a[href^="/"]')) continue;
          var txt = (sp.textContent || '').trim();
          if (txt === 'Sponsored' || txt === 'Được tài trợ') {{
            hideMetaSponsoredCard(art, host + ':sponsored-card');
            return;
          }}
        }}
      }}
      function scanMetaNode(root) {{
        if (!root || !root.querySelectorAll) return;
        var o = window.__RH_OPT;
        if (!o) return;
        if (io && o.optMedia) {{
          // Never force preload='metadata' on social videos so MSE/ABR always starts at full native HD quality!
          if (root.tagName === 'VIDEO' && !observedVids.has(root)) {{
            observedVids.add(root);
            io.observe(root);
          }}
          var vids = root.querySelectorAll('video');
          for (var i = 0; i < vids.length; i++) {{
            if (!observedVids.has(vids[i])) {{
              observedVids.add(vids[i]);
              io.observe(vids[i]);
            }}
          }}
        }}
        if ((isIG || isThreads || isTikTok) && o.optMedia) {{
          if (root.tagName === 'IMG') optimizeSocialImg(root);
          var imgs = root.querySelectorAll('img');
          for (var im = 0; im < imgs.length; im++) optimizeSocialImg(imgs[im]);
        }}
        if (o.adblock) {{
          if (isMeta) {{
            if (root.matches && root.matches(AD_LINK_SEL)) {{
              var selfCard = root.closest('[role="article"], article, [data-pagelet^="FeedUnit"]');
              hideMetaSponsoredCard(selfCard, host + ':sponsored-card');
            }}
            var adLinks = root.querySelectorAll(AD_LINK_SEL);
            for (var j = 0; j < adLinks.length; j++) {{
              var card = adLinks[j].closest('[role="article"], article, [data-pagelet^="FeedUnit"]');
              hideMetaSponsoredCard(card, host + ':sponsored-card');
            }}
            if (isIG || isThreads) {{
              if (root.tagName === 'ARTICLE' || (root.getAttribute && root.getAttribute('role') === 'article')) {{
                checkSocialSponsoredArticle(root);
              }}
              var arts = root.querySelectorAll('article, [role="article"]');
              for (var a = 0; a < arts.length; a++) checkSocialSponsoredArticle(arts[a]);
            }}
          }}
          if (isTikTok) {{
            var adBadges = root.querySelectorAll('[data-e2e="ad-badge"], [class*="AdTag"], [class*="SponsoredTag"]');
            for (var tb = 0; tb < adBadges.length; tb++) {{
              var tcard = adBadges[tb].closest('[data-e2e="recommend-list-item-container"], article');
              hideMetaSponsoredCard(tcard, 'tiktok.com:sponsored-video');
            }}
          }}
        }}
      }}
      function scanMeta() {{
        if (document.hidden) return;
        var o = window.__RH_OPT;
        if (!o || (!o.optMedia && !o.adblock)) return;
        scanMetaNode(document);
      }}
      window.__rhMetaRefresh = scanMeta;
      scanMeta();
      document.addEventListener('visibilitychange', function() {{
        if (document.documentElement) {{
          var freeze = Boolean(document.hidden && window.__RH_OPT && window.__RH_OPT.optMedia);
          document.documentElement.classList.toggle('__rh_social_hidden', freeze);
        }}
        if (!document.hidden) scanMeta();
      }});
      // Auto-request same-site Web Notification permission on primary Instagram / Threads / TikTok tabs once visible
      if (!isEphemeralTab && (isIG || isThreads || isTikTok) && typeof window.Notification === 'function' && window.Notification.permission === 'default' && typeof window.Notification.requestPermission === 'function') {{
        if (!document.hidden) {{
          try {{ window.Notification.requestPermission(); }} catch(e) {{}}
        }} else {{
          var reqNotifOnVis = function() {{
            if (document.hidden) return;
            document.removeEventListener('visibilitychange', reqNotifOnVis);
            try {{
              if (window.Notification && window.Notification.permission === 'default') window.Notification.requestPermission();
            }} catch(e) {{}}
          }};
          document.addEventListener('visibilitychange', reqNotifOnVis);
        }}
      }}
      var metaTimer = 0;
      var lastMetaFullTs = 0;
      var pendingRoots = new Set();
      var metaObs = new MutationObserver(function(mutations) {{
        if (document.hidden) return;
        var o = window.__RH_OPT;
        if (!o || (!o.optMedia && !o.adblock)) return;
        for (var m = 0; m < mutations.length; m++) {{
          var nodes = mutations[m].addedNodes;
          for (var k = 0; k < nodes.length; k++) {{
            if (nodes[k] && nodes[k].nodeType === 1) pendingRoots.add(nodes[k]);
          }}
        }}
        if (!pendingRoots.size || metaTimer) return;
        metaTimer = setTimeout(function() {{
          metaTimer = 0;
          if (document.hidden) {{ pendingRoots.clear(); return; }}
          var o2 = window.__RH_OPT;
          if (!o2 || (!o2.optMedia && !o2.adblock)) {{ pendingRoots.clear(); return; }}
          if (pendingRoots.size > 24) {{
            var rootsCap = Array.from(pendingRoots).slice(0, 24);
            pendingRoots.clear();
            var nowTs = Date.now();
            if (nowTs - lastMetaFullTs >= 2500) {{
              lastMetaFullTs = nowTs;
              scanMetaNode(document);
            }} else {{
              for (var rc = 0; rc < rootsCap.length; rc++) {{
                if (rootsCap[rc].isConnected) scanMetaNode(rootsCap[rc]);
              }}
            }}
          }} else {{
            var roots = Array.from(pendingRoots);
            pendingRoots.clear();
            for (var r = 0; r < roots.length; r++) {{
              if (roots[r].isConnected) scanMetaNode(roots[r]);
            }}
          }}
        }}, 650);
      }});
      var mroot = document.body || document.documentElement;
      if (mroot) metaObs.observe(mroot, {{ subtree: true, childList: true }});

      // Fallback desktop notifier when browsing Facebook Messages inside a regular Facebook tab
      // (dedicated Messenger tabs use messenger.rs's native MWDesktopNotifications pipeline with 0 duplicate alerts!).
      var isFbHost = /(^|\.)facebook\.com$/i.test(host);
      if (isFbHost && typeof window.Notification === 'function') {{
        var prevMsgCnt = 0;
        var lastSynthTitle = '';
        var lastSynthTs = 0;
        var parseMsgCount = function(t) {{
          var m = String(t || '').match(/^\s*\((\d+)\+?\)/);
          return m ? parseInt(m[1], 10) : 0;
        }};
        prevMsgCnt = parseMsgCount(document.title);
        var checkMessengerTitle = function() {{
          var onChat = location.pathname.indexOf('/messages') === 0;
          var t = String(document.title || '').trim();
          var cnt = parseMsgCount(t);
          if (!onChat) {{ prevMsgCnt = cnt; return; }}
          var low = t.toLowerCase();
          var isAlert = low.indexOf('đã gửi') !== -1 || low.indexOf('sent a message') !== -1
            || low.indexOf('messaged you') !== -1 || low.indexOf('đang gọi') !== -1
            || low.indexOf('is calling') !== -1 || low.indexOf('cuộc gọi') !== -1;
          var raised = cnt > prevMsgCnt;
          prevMsgCnt = cnt;
          if (!raised && !isAlert) return;
          if (!document.hidden && document.hasFocus && document.hasFocus()) return;
          var now = Date.now();
          if (now - (window.__rhLastNativeNotifTs || 0) < 2500) return;
          if (t === lastSynthTitle && now - lastSynthTs < 4000) return;
          lastSynthTitle = t;
          lastSynthTs = now;
          try {{
            if (window.Notification.permission === 'granted') {{
              var clean = t.replace(/^\s*\(\d+\+?\)\s*/, '') || 'Messenger';
              new window.Notification(clean, {{
                body: cnt > 0 ? ('Bạn có ' + cnt + ' tin nhắn mới — bấm để mở trong RustHub') : 'Tin nhắn mới trên Messenger',
                tag: 'rh-messenger-unread',
                renotify: true,
                __rhSynth: true
              }});
            }} else if (window.Notification.permission === 'default' && window.Notification.requestPermission) {{
              window.Notification.requestPermission();
            }}
          }} catch(e) {{}}
        }};
        var titleEl = document.querySelector('title');
        if (titleEl) {{
          new MutationObserver(checkMessengerTitle).observe(titleEl, {{ childList: true, characterData: true, subtree: true }});
        }}
        document.addEventListener('visibilitychange', function() {{
          if (!document.hidden) {{
            prevMsgCnt = parseMsgCount(document.title);
            lastSynthTitle = '';
          }}
        }});
      }}
    }}

    // Background feed/preview <video> pause shedder (4s after tab hides): saves GPU/decoder RAM immediately on
    // inactive Facebook/Instagram/Threads/TikTok/YouTube tabs without interrupting active audio, WebRTC calls, or PiP!
    if (isTop && (isSocial || isYT)) {{
      // Adaptive Network-Aware Auto-HD Video Quality Engine + Anti-Stutter Stall Guard + Bandwidth Focus Rule:
      // Boosts quality cleanly on fast networks without causing rebuffering on weak Wi-Fi/4G!
      var stallTimes = [];
      var stepDownTiers = 0;
      var lastStepDownTs = 0;
      var recoverTimer = 0;
      var ytManualVid = '';
      var ytLastAppliedKey = '';
      var YT_LEVELS = [
        {{ q: 'hd2160', h: 2160 }},
        {{ q: 'hd1440', h: 1440 }},
        {{ q: 'hd1080', h: 1080 }},
        {{ q: 'hd720',  h: 720  }},
        {{ q: 'large',  h: 480  }},
        {{ q: 'medium', h: 360  }}
      ];
      function getAdaptiveCapHeight() {{
        var dispH = Math.min(2160, Math.round((window.screen && screen.height ? screen.height : 1080) * (window.devicePixelRatio || 1)));
        var c = navigator.connection || navigator.mozConnection || navigator.webkitConnection;
        var cap = dispH;
        if (c) {{
          // Note: Chromium caps navigator.connection.downlink at 10.0 Mbps for privacy;
          // treat 4g + dl >= 9.0 + rtt <= 140 as full broadband eligible for 1440p/4K up to dispH!
          var dl = typeof c.downlink === 'number' ? c.downlink : 10;
          var rtt = typeof c.rtt === 'number' ? c.rtt : 50;
          var et = String(c.effectiveType || '4g').toLowerCase();
          if (c.saveData || et === 'slow-2g' || et === '2g' || dl < 2.5) cap = Math.min(cap, 480);
          else if (et === '3g' || dl < 5.5 || rtt > 260) cap = Math.min(cap, 720);
          else if (dl < 9.0 || rtt > 140) cap = Math.min(cap, 1080);
        }}
        if (stepDownTiers > 0 && Date.now() - lastStepDownTs > 60000) {{
          stepDownTiers = Math.max(0, stepDownTiers - 1);
          lastStepDownTs = Date.now();
        }}
        if (stepDownTiers > 0) {{
          var idx = 0;
          for (var i = 0; i < YT_LEVELS.length; i++) {{
            if (YT_LEVELS[i].h <= cap) {{ idx = i; break; }}
          }}
          cap = YT_LEVELS[Math.min(YT_LEVELS.length - 1, idx + stepDownTiers)].h;
        }}
        return cap;
      }}
      function scheduleStallRecovery() {{
        if (recoverTimer) clearTimeout(recoverTimer);
        if (stepDownTiers <= 0) {{ recoverTimer = 0; return; }}
        recoverTimer = setTimeout(function() {{
          recoverTimer = 0;
          if (stepDownTiers <= 0) return;
          stepDownTiers = Math.max(0, stepDownTiers - 1);
          lastStepDownTs = Date.now();
          ytLastAppliedKey = '';
          if (isYT) applyYtAdaptiveQuality(false);
          else if (isSocial) applySocialAdaptivePreload();
          if (stepDownTiers > 0) scheduleStallRecovery();
        }}, 61000);
      }}
      function applyYtAdaptiveQuality(allowStepDownOnly) {{
        // Keep YouTube Music ultra-lightweight in song/audio mode instead of forcing 4K video tracks!
        if (!isYT || isYTM || !window.__RH_OPT || !window.__RH_OPT.autoHd) return;
        var p = document.getElementById('movie_player');
        if (!p || typeof p.getAvailableQualityLevels !== 'function' || typeof p.setPlaybackQualityRange !== 'function') return;
        var vid = '';
        try {{
          var vd = p.getVideoData && p.getVideoData();
          vid = (vd && vd.video_id) || '';
        }} catch(e) {{}}
        if (vid && vid === ytManualVid) return;
        var avail = [];
        try {{ avail = p.getAvailableQualityLevels() || []; }} catch(e) {{}}
        if (!avail.length) return;
        var capH = getAdaptiveCapHeight();
        var chosen = '';
        var chosenIdx = -1;
        for (var i = 0; i < YT_LEVELS.length; i++) {{
          if (YT_LEVELS[i].h <= capH && avail.indexOf(YT_LEVELS[i].q) !== -1) {{
            chosen = YT_LEVELS[i].q;
            chosenIdx = i;
            break;
          }}
        }}
        if (!chosen) return;
        var curQ = '';
        try {{ curQ = (p.getPlaybackQuality && p.getPlaybackQuality()) || ''; }} catch(e) {{}}
        var curH = 0, chH = 0;
        for (var j = 0; j < YT_LEVELS.length; j++) {{
          if (YT_LEVELS[j].q === curQ) curH = YT_LEVELS[j].h;
          if (YT_LEVELS[j].q === chosen) chH = YT_LEVELS[j].h;
        }}
        var key = vid + ':' + chosen + ':' + stepDownTiers;
        if (key === ytLastAppliedKey) return;
        if (allowStepDownOnly && curH > 0 && chH >= curH) return;
        try {{
          if (stepDownTiers > 0 || capH <= 720 || (curH > 0 && chH < curH)) {{
            // On network stalls or weak links, cap upper tier while keeping full downward ABR fluidity (0 endless buffering!)
            p.setPlaybackQualityRange('tiny', chosen);
            ytLastAppliedKey = key;
          }} else if (chH > curH) {{
            // Upgrade smoothly: set target ceiling + 1-tier ABR safety cushion below so transient dips never freeze playback!
            var floorQ = 'tiny';
            if (chosenIdx >= 0 && chosenIdx + 1 < YT_LEVELS.length) {{
              for (var k = chosenIdx + 1; k < YT_LEVELS.length; k++) {{
                if (avail.indexOf(YT_LEVELS[k].q) !== -1) {{
                  floorQ = YT_LEVELS[k].q;
                  break;
                }}
              }}
            }}
            p.setPlaybackQualityRange(floorQ, chosen);
            if (typeof p.setPlaybackQuality === 'function') p.setPlaybackQuality(chosen);
            ytLastAppliedKey = key;
          }}
        }} catch(e) {{}}
      }}
      function applySocialAdaptivePreload() {{
        if (!isSocial || !window.__RH_OPT || !window.__RH_OPT.autoHd || document.hidden) return;
        var capH = getAdaptiveCapHeight();
        var weak = (capH <= 480 || (stepDownTiers >= 2 && capH <= 720));
        var vh = window.innerHeight || 900;
        var vids = document.querySelectorAll('video');
        var plans = [];
        for (var i = 0; i < vids.length; i++) {{
          var v = vids[i];
          if (!v || v.srcObject) continue;
          var r = v.getBoundingClientRect();
          var inView = r.bottom > 0 && r.top < vh && r.width > 80 && r.height > 80;
          plans.push([v, inView]);
        }}
        for (var j = 0; j < plans.length; j++) {{
          var v2 = plans[j][0];
          var inView2 = plans[j][1];
          if (inView2) {{
            if (v2.preload === 'none' || v2.preload === 'metadata') {{
              try {{ v2.preload = 'auto'; }} catch(e) {{}}
            }}
          }} else if (weak && !isIG && v2.paused) {{
            try {{ v2.preload = 'none'; }} catch(e) {{}}
          }}
        }}
      }}
      window.__rhAutoHdRefresh = function() {{
        if (!window.__RH_OPT || !window.__RH_OPT.autoHd) return;
        ytLastAppliedKey = '';
        if (isYT) applyYtAdaptiveQuality(false);
        else if (isSocial) applySocialAdaptivePreload();
      }};
      // Detect manual quality selection in YouTube gear menu (including 60fps: 720p60/1080p60/1440p60/2160p60) so we NEVER override!
      if (isYT) {{
        document.addEventListener('click', function(ev) {{
          var t = ev && ev.target;
          if (t && t.closest && t.closest('.ytp-quality-menu, .ytp-menuitem')) {{
            var txt = (t.textContent || '');
            if (/(?:\b(2160p|1440p|1080p|720p|480p|360p|240p|144p)\d*|\b(Auto|Tự động)\b)/i.test(txt)) {{
              try {{
                var p = document.getElementById('movie_player');
                var vd = p && p.getVideoData && p.getVideoData();
                if (vd && vd.video_id) ytManualVid = vd.video_id;
              }} catch(e) {{}}
            }}
          }}
        }}, true);
        window.addEventListener('yt-navigate-start', function() {{
          if (recoverTimer) {{ clearTimeout(recoverTimer); recoverTimer = 0; }}
          stallTimes.length = 0;
          stepDownTiers = 0;
          ytLastAppliedKey = '';
        }});
        window.addEventListener('yt-navigate-finish', function() {{
          if (recoverTimer) {{ clearTimeout(recoverTimer); recoverTimer = 0; }}
          stallTimes.length = 0;
          stepDownTiers = 0;
          ytLastAppliedKey = '';
          setTimeout(function() {{ applyYtAdaptiveQuality(false); }}, 450);
        }});
        window.addEventListener('yt-player-updated', function() {{
          setTimeout(function() {{ applyYtAdaptiveQuality(false); }}, 450);
        }});
        setTimeout(function() {{ applyYtAdaptiveQuality(false); }}, 900);
      }}
      // Re-adapt immediately when Wi-Fi / 4G bandwidth or RTT shifts mid-stream
      var rhConn = navigator.connection || navigator.mozConnection || navigator.webkitConnection;
      if (rhConn && typeof rhConn.addEventListener === 'function') {{
        rhConn.addEventListener('change', function() {{
          ytLastAppliedKey = '';
          if (isYT) applyYtAdaptiveQuality(false);
          else if (isSocial) applySocialAdaptivePreload();
        }});
      }}
      // Bandwidth Focus Rule + Anti-Stutter Stall Guard across YouTube & Social Media:
      // When the watched video stalls/rebuffers, immediately pause competing off-screen videos & step down 1 tier on repeat stalls!
      // Track seek timestamps so timeline scrubbing & SponsorBlock skips NEVER trigger false stall downgrades!
      var lastSeekTs = 0;
      document.addEventListener('seeking', function(ev) {{
        if (ev && ev.target && ev.target.tagName === 'VIDEO') lastSeekTs = Date.now();
      }}, true);
      function onVideoStall(ev) {{
        var v = ev && ev.target;
        if (!v || v.tagName !== 'VIDEO' || v.paused || v.srcObject || document.hidden) return;
        var now = Date.now();
        var recentSeek = v.seeking || (now - Math.max(lastSeekTs, window.__rhLastSeekTs || 0) < 1600);
        if (ev.type === 'waiting' && recentSeek) return;
        if (window.__RH_OPT && window.__RH_OPT.optMedia) {{
          var allV = document.querySelectorAll('video');
          for (var i = 0; i < allV.length; i++) {{
            if (allV[i] !== v && !allV[i].paused && !allV[i].srcObject && allV[i] !== document.pictureInPictureElement) {{
              try {{ allV[i].pause(); }} catch(e) {{}}
            }}
          }}
        }}
        if (!window.__RH_OPT || !window.__RH_OPT.autoHd) return;
        stallTimes.push(now);
        while (stallTimes.length && now - stallTimes[0] > 15000) stallTimes.shift();
        var highDrop = false;
        try {{
          if (typeof v.getVideoPlaybackQuality === 'function') {{
            var pq = v.getVideoPlaybackQuality();
            if (pq && pq.totalVideoFrames > 180 && (pq.droppedVideoFrames / pq.totalVideoFrames) > 0.08) highDrop = true;
          }}
        }} catch(e) {{}}
        if (stallTimes.length >= 2 || highDrop) {{
          stallTimes.length = 0;
          if (stepDownTiers < 3) {{
            stepDownTiers++;
            lastStepDownTs = now;
            if (isYT) applyYtAdaptiveQuality(true);
            else if (isSocial) applySocialAdaptivePreload();
            scheduleStallRecovery();
          }}
        }}
      }}
      document.addEventListener('stalled', onVideoStall, true);
      document.addEventListener('waiting', onVideoStall, true);
      if (navigator.connection && navigator.connection.addEventListener) {{
        navigator.connection.addEventListener('change', function() {{
          if (isYT) applyYtAdaptiveQuality(false);
          else if (isSocial) applySocialAdaptivePreload();
        }});
      }}
      if (isSocial) {{
        setTimeout(applySocialAdaptivePreload, 800);
      }}

      var bgPauseTimer = 0;
      document.addEventListener('visibilitychange', function() {{
        if (bgPauseTimer) {{ clearTimeout(bgPauseTimer); bgPauseTimer = 0; }}
        if (document.hidden && window.__RH_OPT && window.__RH_OPT.optMedia) {{
          bgPauseTimer = setTimeout(function() {{
            bgPauseTimer = 0;
            if (!document.hidden) return;
            var pipEl = document.pictureInPictureElement || null;
            var vids = document.querySelectorAll('video');
            for (var i = 0; i < vids.length; i++) {{
              var v = vids[i];
              if (!v || v.paused || v.srcObject || (pipEl && v === pipEl)) continue;
              // Never pause unmuted active playback on YouTube, Meta, TikTok, or Messenger when tab is hidden!
              if (v.muted || v.volume === 0) {{
                try {{ v.pause(); }} catch(e) {{}}
              }}
            }}
          }}, 4000);
        }}
      }});
    }}

    // Low-resource optimizer for YouTube Music & Spotify WebView2:
    // - Async image decode + lazy off-screen album art loading (cuts main-thread decode & RAM spikes on giant playlists)
    // - Pauses hidden muted looping Spotify Canvas <video> decoders (0% GPU) while keeping music audio 100% uninterrupted!
    if (isTop && isMusicWeb) {{
      function optimizeMusicImg(img) {{
        if (!img || img.tagName !== 'IMG') return;
        if (img.decoding !== 'async') {{
          try {{ img.decoding = 'async'; }} catch(e) {{}}
        }}
        if (!img.complete && !img.getAttribute('loading')) {{
          if (!img.closest || !img.closest('header, nav, [data-testid="now-playing-widget"], ytmusic-player-bar')) {{
            try {{ img.loading = 'lazy'; }} catch(e) {{}}
          }}
        }}
      }}
      function scanMusicNode(root) {{
        if (!root || !root.querySelectorAll || !window.__RH_OPT || !window.__RH_OPT.optMedia) return;
        if (root.tagName === 'IMG') optimizeMusicImg(root);
        var imgs = root.querySelectorAll('img');
        for (var i = 0; i < imgs.length; i++) optimizeMusicImg(imgs[i]);
      }}
      function scanMusic() {{
        if (document.hidden || !window.__RH_OPT || !window.__RH_OPT.optMedia) return;
        scanMusicNode(document);
      }}
      window.__rhMusicRefresh = scanMusic;
      scanMusic();
      var musicCanvasTimer = 0;
      document.addEventListener('visibilitychange', function() {{
        if (musicCanvasTimer) {{ clearTimeout(musicCanvasTimer); musicCanvasTimer = 0; }}
        var optOn = Boolean(window.__RH_OPT && window.__RH_OPT.optMedia);
        if (document.documentElement) {{
          document.documentElement.classList.toggle('__rh_music_hidden', Boolean(document.hidden && optOn));
        }}
        if (document.hidden && optOn) {{
          // Pause hidden muted looping Canvas <video> elements only — NEVER touch <audio> or unmuted video playback!
          musicCanvasTimer = setTimeout(function() {{
            musicCanvasTimer = 0;
            if (!document.hidden || !window.__RH_OPT || !window.__RH_OPT.optMedia) return;
            var pipEl = document.pictureInPictureElement || null;
            var vids = document.querySelectorAll('video');
            for (var i = 0; i < vids.length; i++) {{
              var v = vids[i];
              if (!v || v.paused || v.srcObject || (pipEl && v === pipEl)) continue;
              if (v.muted || v.volume === 0) {{
                try {{ v.pause(); }} catch(e) {{}}
              }}
            }}
          }}, 2500);
        }} else if (!document.hidden && optOn) {{
          scanMusic();
        }}
      }});
      var musicTimer = 0;
      var musicRoots = new Set();
      var musicObs = new MutationObserver(function(mutations) {{
        if (document.hidden || !window.__RH_OPT || !window.__RH_OPT.optMedia) return;
        for (var m = 0; m < mutations.length; m++) {{
          var nodes = mutations[m].addedNodes;
          for (var k = 0; k < nodes.length; k++) {{
            if (nodes[k] && nodes[k].nodeType === 1) musicRoots.add(nodes[k]);
          }}
        }}
        if (!musicRoots.size || musicTimer) return;
        musicTimer = setTimeout(function() {{
          musicTimer = 0;
          if (document.hidden || !window.__RH_OPT || !window.__RH_OPT.optMedia) {{ musicRoots.clear(); return; }}
          if (musicRoots.size > 24) {{
            musicRoots.clear();
            scanMusicNode(document);
          }} else {{
            var arr = Array.from(musicRoots);
            musicRoots.clear();
            for (var r = 0; r < arr.length; r++) {{
              if (arr[r].isConnected) scanMusicNode(arr[r]);
            }}
          }}
        }}, 650);
      }});
      var musicEl = document.body || document.documentElement;
      if (musicEl) musicObs.observe(musicEl, {{ subtree: true, childList: true }});
    }}

    // General websites deep optimization (top frame only): strip prerender/speculationrules bloat,
    // async image decode, batched-read far-below-fold lazy images/iframes, off-screen muted video pause.
    if (isGeneralWeb && isTop) {{
      var genVideoIo = null;
      var genObservedVids = typeof WeakSet === 'function' ? new WeakSet() : null;
      var genPausedTimer = 0;
      function pruneSpeculationEl(el) {{
        var rel = String((el.getAttribute && el.getAttribute('rel')) || '').toLowerCase();
        if (el.tagName === 'SCRIPT' || rel === 'prerender' || rel === 'prefetch') {{
          try {{ el.remove(); }} catch(e) {{}}
        }} else if (rel.indexOf('prerender') !== -1 || rel.indexOf('prefetch') !== -1) {{
          var kept = rel.split(/\s+/).filter(function(tok) {{ return tok && tok !== 'prerender' && tok !== 'prefetch'; }});
          if (kept.length) {{
            try {{ el.setAttribute('rel', kept.join(' ')); }} catch(e) {{}}
          }} else {{
            try {{ el.remove(); }} catch(e) {{}}
          }}
        }}
      }}
      function pruneSpeculation(root) {{
        if (!isTop || !root || !window.__RH_OPT || !window.__RH_OPT.adblock) return;
        if (root.matches && root.matches('script[type="speculationrules"], link[rel~="prerender"], link[rel~="prefetch"]')) {{
          pruneSpeculationEl(root);
        }}
        if (!root.querySelectorAll) return;
        var specs = root.querySelectorAll('script[type="speculationrules"], link[rel~="prerender"], link[rel~="prefetch"]');
        for (var i = 0; i < specs.length; i++) pruneSpeculationEl(specs[i]);
      }}
      function ensureGenVideoIo() {{
        if (genVideoIo || typeof IntersectionObserver !== 'function') return;
        genVideoIo = new IntersectionObserver(function(entries) {{
          if (!window.__RH_OPT || !window.__RH_OPT.optMedia) return;
          var pipEl = document.pictureInPictureElement || null;
          for (var i = 0; i < entries.length; i++) {{
            var ent = entries[i];
            var v = ent.target;
            if (!v || (pipEl && v === pipEl)) continue;
            if (!ent.isIntersecting) {{
              if (!v.paused && !v.srcObject && (v.muted || v.volume === 0)) {{
                try {{
                  if (v.dataset) v.dataset.__rhGenAutoPaused = '1';
                  v.pause();
                }} catch(e) {{}}
              }}
              if (v.paused && (!v.preload || v.preload === 'auto')) {{
                try {{ v.preload = 'metadata'; }} catch(e) {{}}
              }}
            }} else if (v.dataset && v.dataset.__rhGenAutoPaused === '1') {{
              delete v.dataset.__rhGenAutoPaused;
              if (!document.hidden && (v.muted || v.volume === 0) && v.autoplay && v.paused) {{
                try {{ var p = v.play(); if (p && p.catch) p.catch(function(){{}}); }} catch(e) {{}}
              }}
            }}
          }}
        }}, {{ rootMargin: '250px 0px' }});
      }}
      function isSlowConn() {{
        var c = navigator.connection || navigator.mozConnection || navigator.webkitConnection;
        if (!c) return false;
        var dl = typeof c.downlink === 'number' ? c.downlink : 10;
        var rtt = typeof c.rtt === 'number' ? c.rtt : 50;
        var et = String(c.effectiveType || '4g').toLowerCase();
        return Boolean(c.saveData || et === 'slow-2g' || et === '2g' || et === '3g' || dl < 4.5 || rtt > 220);
      }}
      function collectGenTargets(root, vh, slowNet, imgWrites, frameWrites, vidWrites, pipEl) {{
        if (!root) return;
        var tag = root.tagName || '';
        if (tag === 'IMG') {{
          if (!root.hasAttribute('decoding')) root.decoding = 'async';
          if ((!root.dataset || !root.dataset.__rhGenOpt) && !root.complete && (!root.getAttribute || !root.getAttribute('loading')) && root.getAttribute('fetchpriority') !== 'high') {{
            var rect = root.getBoundingClientRect ? root.getBoundingClientRect() : null;
            var thresh = slowNet ? vh * 1.05 : vh * 1.4;
            if (rect && rect.height > 0 && rect.top > thresh && (!root.closest || !root.closest('header, nav'))) {{
              imgWrites.push(root);
            }}
          }}
          if (root.dataset) root.dataset.__rhGenOpt = '1';
          return;
        }}
        if (tag === 'IFRAME') {{
          if ((!root.dataset || !root.dataset.__rhGenOpt) && (!root.getAttribute || !root.getAttribute('loading'))) {{
            var frect = root.getBoundingClientRect ? root.getBoundingClientRect() : null;
            var fthresh = slowNet ? vh * 1.05 : vh * 1.5;
            if (frect && frect.height > 0 && frect.top > fthresh) {{
              frameWrites.push(root);
            }}
          }}
          if (root.dataset) root.dataset.__rhGenOpt = '1';
          return;
        }}
        if (tag === 'VIDEO') {{
          ensureGenVideoIo();
          if (root !== pipEl && root.paused && (!root.preload || (slowNet && root.preload === 'auto' && !root.autoplay))) {{
            if (slowNet) {{
              vidWrites.push(root);
            }} else {{
              var vrect = root.getBoundingClientRect ? root.getBoundingClientRect() : null;
              if (vrect && (vrect.top > vh * 1.35 || vrect.bottom < -300)) {{
                vidWrites.push(root);
              }}
            }}
          }}
          if (genVideoIo && (!genObservedVids || !genObservedVids.has(root))) {{
            if (genObservedVids) genObservedVids.add(root);
            genVideoIo.observe(root);
          }}
        }}
      }}
      function optimizeGeneralNode(root) {{
        if (!root) return;
        pruneSpeculation(root);
        if (!window.__RH_OPT || !window.__RH_OPT.optMedia) return;
        var vh = window.innerHeight || 900;
        var slowNet = isSlowConn();
        var pipEl = document.pictureInPictureElement || null;
        var imgWrites = [];
        var frameWrites = [];
        var vidWrites = [];
        // Read phase FIRST (zero interleaved forced synchronous reflow!)
        collectGenTargets(root, vh, slowNet, imgWrites, frameWrites, vidWrites, pipEl);
        if (root.querySelectorAll) {{
          var imgs = root.querySelectorAll('img:not([data-__rh-gen-opt])');
          for (var i = 0; i < imgs.length; i++) collectGenTargets(imgs[i], vh, slowNet, imgWrites, frameWrites, vidWrites, pipEl);
          var frames = root.querySelectorAll('iframe:not([data-__rh-gen-opt])');
          for (var f = 0; f < frames.length; f++) collectGenTargets(frames[f], vh, slowNet, imgWrites, frameWrites, vidWrites, pipEl);
          var vids = root.querySelectorAll('video');
          for (var j = 0; j < vids.length; j++) collectGenTargets(vids[j], vh, slowNet, imgWrites, frameWrites, vidWrites, pipEl);
        }}
        // Write phase AFTER all geometry reads
        for (var wi = 0; wi < imgWrites.length; wi++) imgWrites[wi].loading = 'lazy';
        for (var wf = 0; wf < frameWrites.length; wf++) frameWrites[wf].loading = 'lazy';
        for (var wv = 0; wv < vidWrites.length; wv++) {{
          try {{ vidWrites[wv].preload = 'metadata'; }} catch(e) {{}}
        }}
      }}
      var genConn = navigator.connection || navigator.mozConnection || navigator.webkitConnection;
      if (genConn && typeof genConn.addEventListener === 'function') {{
        genConn.addEventListener('change', function() {{
          if (!document.hidden && window.__RH_OPT && window.__RH_OPT.optMedia) optimizeGeneralNode(document);
        }});
      }}
      window.__rhGenRefresh = function() {{
        var opt = window.__RH_OPT || {{}};
        if (document.documentElement) {{
          document.documentElement.classList.toggle('__rh_gen_hidden', Boolean(document.hidden && opt.optMedia));
        }}
        if (!opt.optMedia) {{
          if (genPausedTimer) {{ clearTimeout(genPausedTimer); genPausedTimer = 0; }}
          if (genVideoIo) {{ try {{ genVideoIo.disconnect(); }} catch(e) {{}} genVideoIo = null; }}
          genObservedVids = typeof WeakSet === 'function' ? new WeakSet() : null;
        }}
        if (!document.hidden && (opt.optMedia || opt.adblock)) {{
          optimizeGeneralNode(document);
        }}
      }};
      document.addEventListener('visibilitychange', function() {{
        if (genPausedTimer) {{ clearTimeout(genPausedTimer); genPausedTimer = 0; }}
        var optOn = Boolean(window.__RH_OPT && window.__RH_OPT.optMedia);
        if (document.documentElement) {{
          document.documentElement.classList.toggle('__rh_gen_hidden', Boolean(document.hidden && optOn));
        }}
        if (document.hidden && optOn) {{
          genPausedTimer = setTimeout(function() {{
            genPausedTimer = 0;
            if (!document.hidden || !window.__RH_OPT || !window.__RH_OPT.optMedia) return;
            var pipEl = document.pictureInPictureElement || null;
            var vids = document.querySelectorAll('video');
            for (var i = 0; i < vids.length; i++) {{
              var v = vids[i];
              if (!v || v.paused || v.srcObject || (pipEl && v === pipEl)) continue;
              if (v.muted || v.volume === 0) {{
                try {{ v.pause(); }} catch(e) {{}}
              }}
            }}
          }}, 3000);
        }} else if (!document.hidden && (optOn || (window.__RH_OPT && window.__RH_OPT.adblock))) {{
          optimizeGeneralNode(document);
        }}
      }});
      optimizeGeneralNode(document);
      var genTimer = 0;
      var lastGenFullTs = 0;
      var genRoots = new Set();
      var genObs = new MutationObserver(function(mutations) {{
        if (document.hidden || !window.__RH_OPT || (!window.__RH_OPT.optMedia && !window.__RH_OPT.adblock)) return;
        for (var m = 0; m < mutations.length; m++) {{
          var nodes = mutations[m].addedNodes;
          for (var k = 0; k < nodes.length; k++) {{
            if (nodes[k] && nodes[k].nodeType === 1) genRoots.add(nodes[k]);
          }}
        }}
        if (!genRoots.size || genTimer) return;
        genTimer = setTimeout(function() {{
          genTimer = 0;
          if (document.hidden || !window.__RH_OPT || (!window.__RH_OPT.optMedia && !window.__RH_OPT.adblock)) {{ genRoots.clear(); return; }}
          if (genRoots.size > 24) {{
            var capArr = Array.from(genRoots).slice(0, 24);
            genRoots.clear();
            var nowG = Date.now();
            if (nowG - lastGenFullTs >= 2500) {{
              lastGenFullTs = nowG;
              optimizeGeneralNode(document);
            }} else {{
              for (var rg = 0; rg < capArr.length; rg++) {{
                if (capArr[rg].isConnected) optimizeGeneralNode(capArr[rg]);
              }}
            }}
          }} else {{
            var arr = Array.from(genRoots);
            genRoots.clear();
            for (var r = 0; r < arr.length; r++) {{
              if (arr[r].isConnected) optimizeGeneralNode(arr[r]);
            }}
          }}
        }}, 650);
      }});
      var genEl = document.body || document.documentElement;
      if (genEl) genObs.observe(genEl, {{ subtree: true, childList: true }});
    }}
  }});
}})();"#,
        whitelist = wl_lit,
        adblock = opt.adblock_enabled,
        sponsorblock = opt.sponsorblock_enabled,
        codec = codec_lit,
        opt_media = opt.optimize_media,
        auto_hd = opt.auto_hd_video,
        is_msgr = is_messenger_tab,
        is_ephemeral = is_ephemeral,
        skip_bg_defer = skip_bg_defer,
    );
    if is_messenger_tab {
        script.push('\n');
        script.push_str(messenger::build_messenger_script());
    }
    script
}

static WEBVIEW2_CREATE_FN: OnceLock<Option<CreateEnvWithOptionsFn>> = OnceLock::new();

fn canonical_favicon_alias_host(host: &str) -> &str {
    let h = host.trim();
    h.strip_prefix("www.")
        .or_else(|| h.strip_prefix("m."))
        .or_else(|| h.strip_prefix("web."))
        .unwrap_or(h)
}

fn schedule_suspend_retry_msg(hub: HWND, sid: u32, gen: u32, retries_left: u8, delay_ms: u64) {
    let hub_raw = hub.0 as isize;
    let packed = ((gen as isize) << 8) | (retries_left as isize);
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(delay_ms));
        unsafe {
            let _ = PostMessageW(
                HWND(hub_raw as *mut _),
                WM_WEBVIEW_TAB_SUSPEND_RETRY,
                WPARAM(sid as usize),
                LPARAM(packed),
            );
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn invoke_try_suspend_attempt(
    wv3: ICoreWebView2_3,
    susp_flag: Arc<AtomicBool>,
    pend_flag: Arc<AtomicBool>,
    gen_arc: Arc<AtomicU32>,
    vis_flag: Arc<AtomicBool>,
    fail_at: Arc<Mutex<Option<Instant>>>,
    hub: HWND,
    sid: u32,
    my_gen: u32,
    retries_left: u8,
) {
    let wv3_cb = wv3.clone();
    let susp_cb = susp_flag.clone();
    let pend_cb = pend_flag.clone();
    let fail_cb = fail_at.clone();
    let gen_cb = gen_arc.clone();
    let vis_cb = vis_flag.clone();
    let handler = TrySuspendCompletedHandler::create(Box::new(move |hr, is_ok| {
        let still_current = gen_cb.load(Ordering::SeqCst) == my_gen;
        let ok = hr.is_ok() && is_ok;
        if ok {
            if still_current {
                pend_cb.store(false, Ordering::SeqCst);
            }
            if !still_current || vis_cb.load(Ordering::SeqCst) {
                unsafe {
                    let _ = wv3_cb.Resume();
                }
                susp_cb.store(false, Ordering::SeqCst);
                return Ok(());
            }
            susp_cb.store(true, Ordering::SeqCst);
            if let Ok(mut g) = fail_cb.lock() {
                *g = None;
            }
            unsafe {
                let _ = PostMessageW(
                    hub,
                    WM_WEBVIEW_TAB_SUSPEND_DONE,
                    WPARAM(sid as usize),
                    LPARAM(1),
                );
            }
        } else if still_current {
            if !vis_cb.load(Ordering::SeqCst) && retries_left > 0 {
                // Keep suspend_pending = true and retry after Chromium finishes async audio/PiP teardown!
                schedule_suspend_retry_msg(hub, sid, my_gen, retries_left - 1, 600);
                return Ok(());
            }
            pend_cb.store(false, Ordering::SeqCst);
            susp_cb.store(false, Ordering::SeqCst);
            if let Ok(mut g) = fail_cb.lock() {
                *g = Some(Instant::now());
            }
            unsafe {
                let _ = PostMessageW(
                    hub,
                    WM_WEBVIEW_TAB_SUSPEND_DONE,
                    WPARAM(sid as usize),
                    LPARAM(0),
                );
            }
        }
        Ok(())
    }));
    unsafe {
        if wv3.TrySuspend(&handler).is_err() {
            if gen_arc.load(Ordering::SeqCst) == my_gen {
                pend_flag.store(false, Ordering::SeqCst);
            }
            if let Ok(mut g) = fail_at.lock() {
                *g = Some(Instant::now());
            }
        }
    }
}

fn load_webview2_loader_fn() -> Option<CreateEnvWithOptionsFn> {
    *WEBVIEW2_CREATE_FN.get_or_init(|| {
        // Strictly load WebView2Loader.dll from the executable's own directory (cached once -> zero handle leak, zero CWD hijack!)
        let exe = std::env::current_exe().ok()?;
        let dll = exe.parent()?.join("WebView2Loader.dll");
        if !dll.is_file() {
            return None;
        }
        let w = to_wide(&dll.to_string_lossy());
        unsafe {
            let hmod = LoadLibraryW(PCWSTR(w.as_ptr())).ok()?;
            let proc = GetProcAddress(
                hmod,
                windows::core::PCSTR(b"CreateCoreWebView2EnvironmentWithOptions\0".as_ptr()),
            )?;
            Some(std::mem::transmute(proc))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_new_tab_intent_handles_middle_click_ctrl_shift_touchpad_and_cancels() {
        let intent = RawNewTabIntent::default();
        let mid_down = RI_MOUSE_MIDDLE_BUTTON_DOWN as u16;
        let mid_up = RI_MOUSE_MIDDLE_BUTTON_UP as u16;
        let l_down = RI_MOUSE_LEFT_BUTTON_DOWN as u16;
        let l_up = RI_MOUSE_LEFT_BUTTON_UP as u16;
        let r_down = RI_MOUSE_RIGHT_BUTTON_DOWN as u16;

        // Normal left-click never opens a new tab
        assert_eq!(intent.take_if_active_with_keys(10_000, false, false, false), None);

        // Middle-click down -> up -> NewWindowRequested opens background tab (fg = false)
        intent.on_mouse_buttons(mid_down, false, false, false, 10_000);
        intent.on_mouse_buttons(mid_up, false, false, false, 10_060);
        assert_eq!(intent.take_if_active_with_keys(10_100, false, false, false), Some(false));
        // Consumed once -> immediate follow-up left-click does NOT reuse intent
        assert_eq!(intent.take_if_active_with_keys(10_120, false, false, false), None);

        // Synthetic combined DOWN|UP packet (Precision Touchpad 3-finger tap) works cleanly
        intent.on_mouse_buttons(mid_down | mid_up, false, false, false, 15_000);
        assert_eq!(intent.take_if_active_with_keys(15_040, false, false, false), Some(false));

        // Shift + Middle-click opens in foreground (fg = true)
        intent.on_mouse_buttons(mid_down, false, false, true, 20_000);
        intent.on_mouse_buttons(mid_up, false, false, true, 20_040);
        assert_eq!(intent.take_if_active_with_keys(20_060, false, false, false), Some(true));

        // Empty-space middle-click followed by ANY unmodified left-click (e.g. OAuth <button>) clears immediately!
        intent.on_mouse_buttons(mid_down, false, false, false, 30_000);
        intent.on_mouse_buttons(mid_up, false, false, false, 30_040);
        intent.on_mouse_buttons(l_down, false, false, false, 30_200);
        assert_eq!(intent.take_if_active_with_keys(30_220, false, false, false), None);

        // Swapped left-handed mouse: physical right button is primary click and clears stale intent!
        intent.on_mouse_buttons(mid_down | mid_up, true, false, false, 35_000);
        intent.on_mouse_buttons(r_down, true, false, false, 35_100);
        assert_eq!(intent.take_if_active_with_keys(35_120, false, false, false), None);

        // Canceled Ctrl+Click (user releases Ctrl BEFORE releasing LMB) MUST NOT open a new tab!
        intent.on_mouse_buttons(l_down, false, true, false, 40_000);
        intent.on_mouse_buttons(l_up, false, false, false, 40_300);
        assert_eq!(intent.take_if_active_with_keys(40_320, false, false, false), None);

        // Normal Ctrl+Click (Ctrl held on release, then released before NewWindowRequested) opens background tab
        intent.on_mouse_buttons(l_down, false, true, false, 50_000);
        intent.on_mouse_buttons(l_up, false, true, false, 50_800);
        assert_eq!(intent.take_if_active_with_keys(50_840, false, false, false), Some(false));

        // Unfocused Ctrl+Click (missed LMB down) or LMB-down-then-Ctrl still opens new tab cleanly!
        intent.on_mouse_buttons(l_up, false, true, false, 55_000);
        assert_eq!(intent.take_if_active_with_keys(55_040, false, false, false), Some(false));

        // Stale Shift+Middle-Click foreground flag MUST NOT leak onto a later plain Ctrl+Enter after expiry!
        intent.on_mouse_buttons(mid_down | mid_up, false, false, true, 60_000);
        assert_eq!(intent.take_if_active_with_keys(62_000, false, true, false), Some(false));

        // Keyboard Ctrl+Enter / Ctrl+Shift+Enter fallback
        assert_eq!(intent.take_if_active_with_keys(70_000, false, true, false), Some(false));
        assert_eq!(intent.take_if_active_with_keys(70_000, false, true, true), Some(true));
    }

    #[test]
    fn classify_popup_url_anchors_hosts_and_blocks_query_bypass() {
        // Ad-domain query string tricks & open-prefix subdomains MUST classify as Regular!
        assert_eq!(
            classify_popup_url("https://adserver.evil/pop?x=/oauth"),
            PopupUrlKind::Regular
        );
        assert_eq!(
            classify_popup_url("https://adserver.evil/go?u=/groupcall"),
            PopupUrlKind::Regular
        );
        assert_eq!(
            classify_popup_url("https://adserver.evil/redirect?url=https://accounts.google.com/login"),
            PopupUrlKind::Regular
        );
        assert_eq!(
            classify_popup_url("https://adserver.evil/redirect?u=messenger.com/call/123"),
            PopupUrlKind::Regular
        );
        assert_eq!(
            classify_popup_url("https://accounts.google.adserver.evil/pop"),
            PopupUrlKind::Regular
        );
        assert_eq!(
            classify_popup_url("https://accounts.google.com.evil.com/ad"),
            PopupUrlKind::Regular
        );
        // Segment-boundary hardening: normal profiles/pages starting with call/login/oauth must stay Regular!
        assert_eq!(
            classify_popup_url("https://www.facebook.com/callofduty"),
            PopupUrlKind::Regular
        );
        assert_eq!(
            classify_popup_url("https://www.instagram.com/calligraphy"),
            PopupUrlKind::Regular
        );
        assert_eq!(
            classify_popup_url("https://github.com/login-helper"),
            PopupUrlKind::Regular
        );
        assert_eq!(
            classify_popup_url("https://example.com/oauth-guide"),
            PopupUrlKind::Regular
        );
        assert_eq!(
            classify_popup_url("https://en.wikipedia.org/wiki/oauth"),
            PopupUrlKind::Regular
        );
        assert_eq!(
            classify_popup_url("https://docs.github.com/en/apps/oauth-apps"),
            PopupUrlKind::Regular
        );
        // Generic /oauth & /oauth2 endpoints (still subject to !user_initiated & RES_POPUP!)
        assert_eq!(
            classify_popup_url("https://auth.example.com/oauth2/authorize"),
            PopupUrlKind::GenericOAuth
        );
        assert_eq!(
            classify_popup_url("https://oauth.example.com/auth"),
            PopupUrlKind::GenericOAuth
        );
        // Anchored Meta Calls & Trusted IdPs
        assert_eq!(
            classify_popup_url("https://www.messenger.com/groupcall/room:123"),
            PopupUrlKind::Call
        );
        assert_eq!(
            classify_popup_url("https://www.messenger.com/videocall/room:123"),
            PopupUrlKind::Call
        );
        assert_eq!(
            classify_popup_url("https://www.facebook.com/call/456"),
            PopupUrlKind::Call
        );
        assert_eq!(
            classify_popup_url("https://accounts.google.com/o/oauth2/v2/auth"),
            PopupUrlKind::TrustedIdp
        );
        assert_eq!(
            classify_popup_url("https://github.com/login/oauth/authorize"),
            PopupUrlKind::TrustedIdp
        );
        assert_eq!(
            classify_popup_url("https://www.facebook.com/login.php?next=1"),
            PopupUrlKind::TrustedIdp
        );
        assert_eq!(
            classify_popup_url("https://www.facebook.com/v19.0/dialog/oauth?client_id=123"),
            PopupUrlKind::TrustedIdp
        );
        assert_eq!(
            classify_popup_url("https://www.facebook.com/dialog/oauth?client_id=123"),
            PopupUrlKind::TrustedIdp
        );
    }
}
