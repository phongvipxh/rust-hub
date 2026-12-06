use crate::adblock;
use crate::config::HubConfig;
use crate::favicon;
use crate::sponsorblock;
use crate::sys::{get_process_tree_working_set_bytes, to_wide};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2AddScriptToExecuteOnDocumentCreatedCompletedHandler,
    ICoreWebView2ContainsFullScreenElementChangedEventHandler, ICoreWebView2Controller,
    ICoreWebView2CreateCoreWebView2ControllerCompletedHandler,
    ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler,
    ICoreWebView2DocumentTitleChangedEventHandler, ICoreWebView2Environment,
    ICoreWebView2EnvironmentOptions, ICoreWebView2FaviconChangedEventHandler,
    ICoreWebView2IsDocumentPlayingAudioChangedEventHandler, ICoreWebView2IsMutedChangedEventHandler,
    ICoreWebView2NavigationCompletedEventHandler, ICoreWebView2NavigationStartingEventHandler,
    ICoreWebView2NewWindowRequestedEventHandler, ICoreWebView2ProcessFailedEventHandler,
    ICoreWebView2Profile3, ICoreWebView2Settings3, ICoreWebView2Settings5, ICoreWebView2Settings6,
    ICoreWebView2SourceChangedEventHandler, ICoreWebView2WebMessageReceivedEventHandler,
    ICoreWebView2WebResourceRequestedEventHandler, ICoreWebView2_13, ICoreWebView2_15,
    ICoreWebView2_19, ICoreWebView2_3, ICoreWebView2_8, COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG,
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC, COREWEBVIEW2_PROCESS_FAILED_KIND,
    COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED,
    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
    COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_NONE, COREWEBVIEW2_WEB_RESOURCE_CONTEXT,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_OTHER, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST,
};
use webview2_com::{
    AddScriptToExecuteOnDocumentCreatedCompletedHandler,
    ContainsFullScreenElementChangedEventHandler, CoreWebView2EnvironmentOptions,
    CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler,
    DocumentTitleChangedEventHandler, ExecuteScriptCompletedHandler, FaviconChangedEventHandler,
    GetFaviconCompletedHandler, IsDocumentPlayingAudioChangedEventHandler,
    IsMutedChangedEventHandler, NavigationCompletedEventHandler, NavigationStartingEventHandler,
    NewWindowRequestedEventHandler, ProcessFailedEventHandler, SourceChangedEventHandler,
    TrySuspendCompletedHandler, WebMessageReceivedEventHandler, WebResourceRequestedEventHandler,
};
use windows::core::{Interface, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Foundation::{BOOL, COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::CreateSolidBrush;
use windows::Win32::System::Com::{CoTaskMemFree, IStream};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::WinRT::EventRegistrationToken;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, LoadCursorW, PostMessageW, RegisterClassExW,
    SetWindowPos, ShowWindow, IDC_ARROW, SWP_NOACTIVATE, SWP_NOZORDER, SW_HIDE, SW_SHOWNOACTIVATE,
    WM_USER, WNDCLASSEXW, WS_CHILD, WS_CLIPCHILDREN,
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

static NEXT_SLOT_ID: AtomicU32 = AtomicU32::new(1);
static WEB_HOST_CLS_ONCE: std::sync::Once = std::sync::Once::new();
const WEB_HOST_CLS: &str = "RustHubWebHostV6";

unsafe extern "system" fn web_host_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

const SHARED_WEBVIEW_BROWSER_ARGS: &str = "--disable-features=msEdgeSidebarV2,msSmartScreenProtection,Translate,MediaRouter,OptimizationHints,InterestFeedContentSuggestions,TrackingProtection3pcd,ThirdPartyStoragePartitioning,SpareRendererForSitePerProcess,BackForwardCache,msEdgeCollections,msEdgeShoppingAssistant,msEdgeWebWidget,AutofillServerCommunication,HeavyAdIntervention,SpeculationRulesPrefetchFuture --disable-background-networking --disable-component-update --disable-domain-reliability --disable-sync --no-pings --disk-cache-size=268435456 --enable-gpu-rasterization --enable-zero-copy --process-per-site --js-flags=--max-old-space-size=512";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AdblockFilterMode {
    Off,
    FastTargeted,
    FullAbp,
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
        || adblock::host_matches_domain(host, "facebook.com")
        || adblock::host_matches_domain(host, "messenger.com")
        || adblock::host_matches_domain(host, "instagram.com")
        || adblock::host_matches_domain(host, "threads.net")
        || adblock::host_matches_domain(host, "threads.com")
}

unsafe fn sync_web_resource_filters(
    wv: &ICoreWebView2,
    cur_mode: &Rc<RefCell<AdblockFilterMode>>,
    adblock_enabled: bool,
    host: &str,
) {
    let desired = if !adblock_enabled {
        AdblockFilterMode::Off
    } else if is_fast_targeted_host(host) {
        AdblockFilterMode::FastTargeted
    } else {
        AdblockFilterMode::FullAbp
    };
    let prev = *cur_mode.borrow();
    if prev == desired {
        return;
    }
    *cur_mode.borrow_mut() = desired;

    // Remove previous filter set cleanly
    match prev {
        AdblockFilterMode::Off => {}
        AdblockFilterMode::FastTargeted => {
            for pat in FAST_TARGETED_AD_PATTERNS {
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
    // - FastTargeted (YouTube/FB/Messenger/IG/Threads): ZERO Mojo IPC on googlevideo.com chunks, ytimg.com, fbcdn.net!
    // - FullAbp (all other sites): full ABPVN+uBO+EasyList while still bypassing MEDIA/FONT/STYLESHEET!
    match desired {
        AdblockFilterMode::Off => {}
        AdblockFilterMode::FastTargeted => {
            for pat in FAST_TARGETED_AD_PATTERNS {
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

fn ensure_adblock_warmed_if_enabled(adblock_enabled: bool) {
    if adblock_enabled {
        adblock::warm_engine_async();
        if !adblock::has_cached_lists_on_disk()
            && !AUTO_BOOTSTRAP_STARTED.swap(true, Ordering::SeqCst)
        {
            std::thread::spawn(|| {
                let _ = adblock::update_all_filter_lists(|_, _, _| {});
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
    pub optimize_media: bool,
}

impl WebOptConfig {
    pub fn from_hub_config(cfg: &HubConfig) -> Self {
        Self {
            adblock_enabled: cfg.web_adblock_enabled,
            sponsorblock_enabled: cfg.web_sponsorblock_enabled,
            yt_codec_mode: cfg.yt_codec_mode.clone(),
            optimize_media: cfg.web_optimize_media,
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
    filter_mode: Rc<RefCell<AdblockFilterMode>>,
    pub pending_live_opts: RefCell<Option<WebOptConfig>>,
    pub is_suspended: Arc<AtomicBool>,
    pub suspend_pending: Arc<AtomicBool>,
    pub suspend_gen: Arc<AtomicU32>,
    pub suspend_failed_at: Arc<Mutex<Option<Instant>>>,
    pub visible_atomic: Arc<AtomicBool>,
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
            unsafe {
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
            }
        }
    }

    pub fn notify_parent_moved_rc(slot: &Rc<RefCell<WebTabSlot>>) {
        let ctl = slot.borrow().controller.clone();
        if let Some(ctl) = ctl {
            unsafe {
                let _ = ctl.NotifyParentWindowPositionChanged();
            }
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
            unsafe {
                let _ = ctl.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
            }
        }
    }

    pub fn try_suspend_rc(slot: &Rc<RefCell<WebTabSlot>>, force_manual: bool) {
        let (wv, susp_flag, pend_flag, gen_arc, vis_flag, fail_at, hub, sid, was_playing) = {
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
        // - Auto-sleep (`force_manual == false`): abort cleanly with code 2 if Picture-in-Picture is active (never freeze muted PiP!).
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
            if !force_manual && trimmed == "\"pip\"" {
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
        } else {
            "(function(){try{if(document.pictureInPictureElement)return 'pip';if(window.__rhFlushHiddenVideos)return window.__rhFlushHiddenVideos(false);}catch(e){}return 'ok';})()"
        });
        unsafe {
            if wv.ExecuteScript(PCWSTR(flush.as_ptr()), &script_done).is_err() {
                if gen_arc.load(Ordering::SeqCst) == my_gen {
                    pend_flag.store(false, Ordering::SeqCst);
                }
            }
        }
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
        if let Some(wv) = wv_opt {
            if let Ok(wv3) = wv.cast::<ICoreWebView2_3>() {
                unsafe {
                    let _ = wv3.Resume();
                }
            }
        }
        // Flush any Settings update deferred while this tab was suspended so it wakes with fresh options!
        if let Some(opt) = deferred {
            Self::apply_live_options_rc(slot, &opt);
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
            unsafe {
                let _ = wv19.SetMemoryUsageTargetLevel(lvl);
            }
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

    pub fn go_back_rc(slot: &Rc<RefCell<WebTabSlot>>) {
        let wv = slot.borrow().webview.clone();
        if let Some(wv) = wv {
            unsafe {
                let _ = wv.GoBack();
            }
        }
    }

    pub fn go_forward_rc(slot: &Rc<RefCell<WebTabSlot>>) {
        let wv = slot.borrow().webview.clone();
        if let Some(wv) = wv {
            unsafe {
                let _ = wv.GoForward();
            }
        }
    }

    pub fn reload_rc(slot: &Rc<RefCell<WebTabSlot>>) {
        let wv = slot.borrow().webview.clone();
        if let Some(wv) = wv {
            unsafe {
                let _ = wv.Reload();
            }
        }
    }

    pub fn navigate_rc(slot: &Rc<RefCell<WebTabSlot>>, url: &str) {
        let wv = {
            let mut b = slot.borrow_mut();
            b.url = url.to_string();
            b.webview.clone()
        };
        if let Some(wv) = wv {
            let w = to_wide(url);
            unsafe {
                let _ = wv.Navigate(PCWSTR(w.as_ptr()));
            }
        }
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
            unsafe {
                let _ = wv.ExecuteScript(PCWSTR(js.as_ptr()), None);
            }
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
            unsafe {
                let _ = wv.PostWebMessageAsJson(PCWSTR(w.as_ptr()));
            }
        }
    }

    /// Push updated adblock / sponsorblock / codec / media optimization settings to an already-open WebView2 tab
    /// AND re-register the document-start script so Ctrl+R reload preserves the new settings!
    /// Drops RefCell borrow BEFORE calling COM; defers application while suspended so sleeping tabs never wake!
    pub fn apply_live_options_rc(slot: &Rc<RefCell<WebTabSlot>>, opt: &WebOptConfig) {
        let (wv, doc_ids, doc_gen, filter_mode) = {
            let b = slot.borrow();
            if b.closed {
                return;
            }
            if b.is_suspended.load(Ordering::Relaxed) || b.suspend_pending.load(Ordering::Relaxed) {
                *b.pending_live_opts.borrow_mut() = Some(opt.clone());
                return;
            }
            let Some(wv) = b.webview.clone() else {
                return;
            };
            (
                wv,
                b.doc_script_ids.clone(),
                b.doc_script_gen.clone(),
                b.filter_mode.clone(),
            )
        };
        let host = current_webview_host(&wv);
        unsafe {
            sync_web_resource_filters(&wv, &filter_mode, opt.adblock_enabled, &host);
            register_document_start_script(&wv, opt, doc_ids, doc_gen, None);
        }
        let js = format!(
            "window.__RH_OPT={{adblock:{},sponsorblock:{},codec:{:?},optMedia:{}}};if(window.__rhApplyOpt)window.__rhApplyOpt();",
            opt.adblock_enabled, opt.sponsorblock_enabled, opt.yt_codec_mode, opt.optimize_media
        );
        let wjs = to_wide(&js);
        unsafe {
            let _ = wv.ExecuteScript(PCWSTR(wjs.as_ptr()), None);
        }
        inject_cosmetic_css(&wv, &host, opt.adblock_enabled);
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
            unsafe {
                let _ = ctl.Close();
            }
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
            unsafe {
                let _ = ctl.Close();
            }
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
pub struct SharedWebEngine {
    hub_hwnd: HWND,
    env: Rc<RefCell<Option<ICoreWebView2Environment>>>,
    env_gen: Rc<RefCell<u32>>,
    browser_pid: Rc<RefCell<u32>>,
    last_released_pid: Rc<RefCell<u32>>,
    waiting_pid: Rc<RefCell<u32>>,
    initializing: Rc<RefCell<bool>>,
    last_error: Rc<RefCell<Option<String>>>,
    pending_slots: Rc<RefCell<Vec<Rc<RefCell<WebTabSlot>>>>>,
    opts: Rc<RefCell<WebOptConfig>>,
    sb_queue: Arc<Mutex<VecDeque<(String, String)>>>,
}

impl SharedWebEngine {
    pub fn new(hub_hwnd: HWND, cfg: &HubConfig) -> Self {
        Self {
            hub_hwnd,
            env: Rc::new(RefCell::new(None)),
            env_gen: Rc::new(RefCell::new(0)),
            browser_pid: Rc::new(RefCell::new(0)),
            last_released_pid: Rc::new(RefCell::new(0)),
            waiting_pid: Rc::new(RefCell::new(0)),
            initializing: Rc::new(RefCell::new(false)),
            last_error: Rc::new(RefCell::new(None)),
            pending_slots: Rc::new(RefCell::new(Vec::new())),
            opts: Rc::new(RefCell::new(WebOptConfig::from_hub_config(cfg))),
            sb_queue: Arc::new(Mutex::new(VecDeque::new())),
        }
    }

    pub fn browser_pid(&self) -> u32 {
        *self.browser_pid.borrow()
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
        *self.browser_pid.borrow_mut() = 0;
        *self.initializing.borrow_mut() = false;
        *self.last_error.borrow_mut() = None;
    }

    /// Called on UI thread once the previously released `msedgewebview2.exe` browser process exits.
    pub fn on_prev_browser_exited(&self, pid: u32) {
        if *self.waiting_pid.borrow() == pid {
            *self.waiting_pid.borrow_mut() = 0;
        }
        if *self.last_released_pid.borrow() == pid {
            *self.last_released_pid.borrow_mut() = 0;
        }
        self.pending_slots.borrow_mut().retain(|s| !s.borrow().closed);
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

    pub fn update_options(&self, cfg: &HubConfig) {
        *self.opts.borrow_mut() = WebOptConfig::from_hub_config(cfg);
        ensure_adblock_warmed_if_enabled(cfg.web_adblock_enabled);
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
        *self.env.borrow_mut() = None;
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
            filter_mode: Rc::new(RefCell::new(AdblockFilterMode::Off)),
            pending_live_opts: RefCell::new(None),
            is_suspended: Arc::new(AtomicBool::new(false)),
            suspend_pending: Arc::new(AtomicBool::new(false)),
            suspend_gen: Arc::new(AtomicU32::new(0)),
            suspend_failed_at: Arc::new(Mutex::new(None)),
            visible_atomic: Arc::new(AtomicBool::new(visible)),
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
        ensure_adblock_warmed_if_enabled(self.opts.borrow().adblock_enabled);
        slot
    }

    pub fn flush_pending(&self) {
        let maybe_env = self.env.borrow().clone();
        let maybe_err = self.last_error.borrow().clone();
        let slots: Vec<_> = self.pending_slots.borrow_mut().drain(..).collect();
        for slot in slots {
            if slot.borrow().closed {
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
                    *err_cell.borrow_mut() = Some(format!("WebView2 lỗi khởi tạo: {e}"));
                } else if let Some(e) = env_opt {
                    *env_cell.borrow_mut() = Some(e);
                } else {
                    *err_cell.borrow_mut() = Some("Không tạo được WebView2 Environment.".into());
                }
                unsafe {
                    let _ = PostMessageW(hub, WM_WEBVIEW_ENV_READY, WPARAM(0), LPARAM(0));
                }
                Ok(())
            }));

        // Pass Chromium optimization flags cleanly via COM `CoreWebView2EnvironmentOptions`
        // + enable OS primary account SSO so Google/Microsoft sign-in cookies share seamlessly across tabs!
        let options_impl = CoreWebView2EnvironmentOptions::default();
        unsafe {
            options_impl.set_additional_browser_arguments(SHARED_WEBVIEW_BROWSER_ARGS.to_string());
            options_impl.set_allow_single_sign_on_using_os_primary_account(true);
        }
        let options_iface: ICoreWebView2EnvironmentOptions = options_impl.into();

        unsafe {
            let hr = create_fn(
                PCWSTR::null(),
                PCWSTR(udf_w.as_ptr()),
                options_iface.as_raw(),
                handler.as_raw(),
            );
            if hr.is_err() {
                *self.initializing.borrow_mut() = false;
                *self.last_error.borrow_mut() =
                    Some(format!("CreateCoreWebView2Environment lỗi: 0x{:08X}", hr.0));
                let _ = PostMessageW(self.hub_hwnd, WM_WEBVIEW_ENV_READY, WPARAM(0), LPARAM(0));
            }
        }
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

                            let init_host = adblock::extract_host(&init_url.to_ascii_lowercase()).to_string();
                            let cached_host = Rc::new(RefCell::new(init_host.clone()));
                            let top_nav_url = Rc::new(RefCell::new(init_url.clone()));

                            // 1. Layer-1 Native Rust Network AdBlock (dual-mode: FastTargeted on YT/Meta = 0 IPC on video chunks; FullAbp on other sites!)
                            let cur_opt = opts_cb.borrow().clone();
                            sync_web_resource_filters(&wv, &filter_mode, cur_opt.adblock_enabled, &init_host);
                            attach_network_adblocker(
                                &wv,
                                &env_cb,
                                opts_cb.clone(),
                                cached_host.clone(),
                                top_nav_url.clone(),
                            );

                            // 2. Layer-3 Per-Host Cosmetic CSS Injection + Navigation/SPA SourceChanged + Dynamic Filter Mode Sync
                            attach_cosmetic_and_source_tracker(
                                &wv,
                                opts_cb.clone(),
                                cached_host.clone(),
                                top_nav_url,
                                filter_mode,
                            );

                            // 3. Keep regular target="_blank" links inside tab while dropping ad popups & allowing OAuth/Call popups
                            attach_new_window_handler(&wv, opts_cb.clone(), cached_host.clone());

                            // 4. Privacy-preserving Rust SponsorBlock IPC bridge for YouTube
                            attach_sponsorblock_bridge(
                                &wv,
                                tab_id_cb.clone(),
                                hub,
                                opts_cb.clone(),
                                sb_queue_cb.clone(),
                            );

                            // 5. Native browser HTML5 Fullscreen (carries exact slot_id!)
                            attach_fullscreen_handler(&wv, slot_cb.clone(), slot_id, hub);

                            // 6. Live site favicon capture (caches crisp PNG logos even for login-gated/intranet web apps!)
                            attach_favicon_handler(&wv, init_host, cached_host, hub);

                            // 7. Push-based DocumentTitle / PlayingAudio / Muted events (ZERO 1.6s polling COM IPC!)
                            attach_tab_state_handlers(&wv, slot_cb.clone(), slot_id, hub);

                            // 8. Renderer & BrowserProcessExited crash recovery -> clean error + working Retry button
                            attach_process_failed_handler(&wv, slot_cb.clone(), slot_id, hub);

                            // 9. Register Layer-2 Document-Start Script and invoke initial Navigate() strictly INSIDE
                            // its completion handler so codec hooks, ad JSON scrubber, and SponsorBlock ALWAYS execute
                            // before the first document byte parses!
                            register_document_start_script(
                                &wv,
                                &cur_opt,
                                doc_ids,
                                doc_gen,
                                Some(slot_cb.clone()),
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

        unsafe {
            if let Err(e) = env.CreateCoreWebView2Controller(target_hwnd, &handler) {
                // Handle synchronous COM failure (e.g. dead browser environment) -> never hang in "Đang mở..."!
                slot.borrow_mut().error = Some(format!("WebView2 controller lỗi đồng bộ: {e}"));
                WebTabSlot::apply_bounds_and_visibility_rc(&slot);
                let _ = PostMessageW(hub, WM_WEBVIEW_BROWSER_EXITED, WPARAM(0), LPARAM(0));
                let _ = PostMessageW(hub, WM_WEBVIEW_TAB_READY, WPARAM(slot_id as usize), LPARAM(0));
            }
        }
    }
}

unsafe fn register_document_start_script(
    wv: &ICoreWebView2,
    opt: &WebOptConfig,
    script_ids_cell: Rc<RefCell<Vec<String>>>,
    gen_cell: Rc<RefCell<u32>>,
    navigate_after: Option<Rc<RefCell<WebTabSlot>>>,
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
    let boot_js = build_document_start_script(opt);
    let boot_w = to_wide(&boot_js);
    let ids_cb = script_ids_cell;
    let gen_cb = gen_cell;
    let wv_cb = wv.clone();
    let nav_cb = navigate_after.clone();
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
            if let Some(ref slot_rc) = nav_cb {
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
            Ok(())
        }));
    if wv
        .AddScriptToExecuteOnDocumentCreated(PCWSTR(boot_w.as_ptr()), &handler)
        .is_err()
    {
        if let Some(slot_rc) = navigate_after {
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

unsafe fn attach_network_adblocker(
    wv: &ICoreWebView2,
    env: &ICoreWebView2Environment,
    opts: Rc<RefCell<WebOptConfig>>,
    cached_host: Rc<RefCell<String>>,
    top_nav_url: Rc<RefCell<String>>,
) {
    let env_for_req = env.clone();
    let handler: ICoreWebView2WebResourceRequestedEventHandler =
        WebResourceRequestedEventHandler::create(Box::new(move |_sender, args| {
            if !opts.borrow().adblock_enabled {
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
            // Clone doc_host and drop cached_host RefCell guard BEFORE CreateWebResourceResponse / SetResponse COM calls!
            let doc_host = cached_host.borrow().clone();
            let eng = adblock::get_or_load_engine();
            if eng.should_block(&uri, doc_host.as_str(), res_bit, false) {
                adblock::record_blocked_hit();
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

unsafe fn attach_cosmetic_and_source_tracker(
    wv: &ICoreWebView2,
    opts: Rc<RefCell<WebOptConfig>>,
    cached_host: Rc<RefCell<String>>,
    top_nav_url: Rc<RefCell<String>>,
    filter_mode: Rc<RefCell<AdblockFilterMode>>,
) {
    // Capture top-level document navigation URL & dynamically switch FastTargeted <-> FullAbp filter mode
    let nav_start_url = top_nav_url.clone();
    let nav_start_host = cached_host.clone();
    let nav_start_opts = opts.clone();
    let nav_start_mode = filter_mode.clone();
    let start_handler: ICoreWebView2NavigationStartingEventHandler =
        NavigationStartingEventHandler::create(Box::new(move |sender, args| {
            if let Some(args) = args {
                let mut raw = PWSTR::null();
                if args.Uri(&mut raw).is_ok() && !raw.0.is_null() {
                    let u = raw.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(raw.0 as *const _));
                    if !u.is_empty() {
                        let lower = u.to_ascii_lowercase();
                        let h = adblock::extract_host(&lower).to_string();
                        *nav_start_url.borrow_mut() = u;
                        if !h.is_empty() {
                            *nav_start_host.borrow_mut() = h.clone();
                            if let Some(wv_cb) = sender {
                                let ab_on = nav_start_opts.borrow().adblock_enabled;
                                sync_web_resource_filters(&wv_cb, &nav_start_mode, ab_on, &h);
                            }
                        }
                    }
                }
            }
            Ok(())
        }));
    let mut tok0 = EventRegistrationToken::default();
    let _ = wv.add_NavigationStarting(&start_handler, &mut tok0);

    // Track SPA URL/host changes without polling or per-request COM IPC
    let opts_src = opts.clone();
    let host_src = cached_host.clone();
    let mode_src = filter_mode.clone();
    let src_handler: ICoreWebView2SourceChangedEventHandler =
        SourceChangedEventHandler::create(Box::new(move |sender, _args| {
            let Some(wv) = sender else {
                return Ok(());
            };
            let new_host = current_webview_host(&wv);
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
                    let ab_enabled = opts_src.borrow().adblock_enabled;
                    sync_web_resource_filters(&wv, &mode_src, ab_enabled, &new_host);
                    inject_cosmetic_css(&wv, &new_host, ab_enabled);
                }
            }
            Ok(())
        }));
    let mut tok1 = EventRegistrationToken::default();
    let _ = wv.add_SourceChanged(&src_handler, &mut tok1);

    // Apply per-host ABPVN + uBO + EasyList cosmetic stylesheet AND re-sync filter mode (heals canceled/download navigations!)
    let mode_nav = filter_mode;
    let nav_handler: ICoreWebView2NavigationCompletedEventHandler =
        NavigationCompletedEventHandler::create(Box::new(move |sender, _args| {
            let Some(wv) = sender else {
                return Ok(());
            };
            let enabled = opts.borrow().adblock_enabled;
            let host = current_webview_host(&wv);
            if !host.is_empty() {
                *cached_host.borrow_mut() = host.clone();
                sync_web_resource_filters(&wv, &mode_nav, enabled, &host);
            }
            inject_cosmetic_css(&wv, &host, enabled);
            Ok(())
        }));
    let mut tok2 = EventRegistrationToken::default();
    let _ = wv.add_NavigationCompleted(&nav_handler, &mut tok2);
}

unsafe fn attach_favicon_handler(
    wv: &ICoreWebView2,
    init_host: String,
    cached_host: Rc<RefCell<String>>,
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
            let cur_host = cached_host.borrow().clone();
            let orig_host = init_host.clone();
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
                    if !cur_host.is_empty() {
                        favicon::save_favicon_bytes(&cur_host, &bytes, hub_hwnd);
                    }
                    // Only mirror favicon onto apex/www./m./web. aliases of the EXACT same host so multi-service
                    // subdomains (mail.google.com vs accounts.google.com, music.youtube.com vs www.youtube.com) NEVER overwrite each other!
                    if !orig_host.is_empty()
                        && orig_host != cur_host
                        && canonical_favicon_alias_host(&orig_host)
                            .eq_ignore_ascii_case(canonical_favicon_alias_host(&cur_host))
                    {
                        favicon::save_favicon_bytes(&orig_host, &bytes, hub_hwnd);
                    }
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

/// Keep normal `target="_blank"` clicks cleanly inside the Hub tab (preserving Alt+Left & ABPVN AdBlock),
/// silently drop ad-domain popups via the AdBlock engine, and let OAuth sign-in / Messenger call windows open natively.
unsafe fn attach_new_window_handler(
    wv: &ICoreWebView2,
    opts: Rc<RefCell<WebOptConfig>>,
    cached_host: Rc<RefCell<String>>,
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

            let lower = uri.to_ascii_lowercase();
            // Gate blank/empty popups strictly on user interaction so script-triggered about:blank popunders are dropped!
            let allow_native_popup =
                ((lower.is_empty() || lower.starts_with("about:blank")) && user_initiated)
                    || lower.contains("accounts.google.")
                    || lower.contains("accounts.youtube.com")
                    || lower.contains("oauth2.googleapis.com")
                    || lower.contains("myaccount.google.com")
                    || lower.contains("/oauth")
                    || lower.contains("oauth.")
                    || lower.contains("/gsi/")
                    || lower.contains("appleid.apple.com")
                    || lower.contains("login.live.com")
                    || lower.contains("login.microsoftonline.com")
                    || lower.contains("github.com/login")
                    || lower.contains("facebook.com/login")
                    || lower.contains("messenger.com/login")
                    || lower.contains("instagram.com/accounts/login")
                    || lower.contains("id.zalo.me")
                    || lower.contains("accounts.spotify.com")
                    || lower.contains("/groupcall")
                    || lower.contains("messenger.com/call")
                    || lower.contains("facebook.com/call")
                    || lower.contains("instagram.com/call");

            if !allow_native_popup {
                // Silently drop unsolicited script-triggered popups/popunders without hijacking the active tab!
                if !user_initiated {
                    let _ = args.SetHandled(true);
                    adblock::record_blocked_hit();
                    return Ok(());
                }
                if lower.starts_with("http://") || lower.starts_with("https://") {
                    let block_popup = if opts.borrow().adblock_enabled {
                        let doc_host = cached_host.borrow().clone();
                        adblock::get_or_load_engine().should_block(
                            &uri,
                            &doc_host,
                            adblock::RES_SUBDOCUMENT,
                            false,
                        )
                    } else {
                        false
                    };
                    if block_popup {
                        let _ = args.SetHandled(true);
                        adblock::record_blocked_hit();
                    } else {
                        // Preserve window.opener for explicit user-initiated sized dialogs (e.g. window.open(..., "width=500,height=700")),
                        // while keeping regular target="_blank" link clicks inside the Hub tab!
                        let mut has_size = BOOL(0);
                        if let Ok(wf) = args.WindowFeatures() {
                            let _ = wf.HasSize(&mut has_size);
                        }
                        if !has_size.as_bool() {
                            let _ = args.SetHandled(true);
                            let wuri = to_wide(&uri);
                            let _ = wv.Navigate(PCWSTR(wuri.as_ptr()));
                        }
                    }
                }
            }
            Ok(())
        }));
    let mut token = EventRegistrationToken::default();
    let _ = wv.add_NewWindowRequested(&handler, &mut token);
}

static SB_ACTIVE_FETCHES: AtomicUsize = AtomicUsize::new(0);
const SB_MAX_CONCURRENT_FETCHES: usize = 4;

struct SbFetchSlotGuard;
impl Drop for SbFetchSlotGuard {
    fn drop(&mut self) {
        SB_ACTIVE_FETCHES.fetch_sub(1, Ordering::AcqRel);
    }
}

unsafe fn attach_sponsorblock_bridge(
    wv: &ICoreWebView2,
    tab_id: String,
    hub_hwnd: HWND,
    opts: Rc<RefCell<WebOptConfig>>,
    sb_queue: Arc<Mutex<VecDeque<(String, String)>>>,
) {
    let hub_raw = hub_hwnd.0 as isize;
    let handler: ICoreWebView2WebMessageReceivedEventHandler =
        WebMessageReceivedEventHandler::create(Box::new(move |_sender, args| {
            if !opts.borrow().sponsorblock_enabled {
                return Ok(());
            }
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
            if val.get("type").and_then(|v| v.as_str()) != Some("sb_fetch") {
                return Ok(());
            }
            let Some(vid) = val.get("videoId").and_then(|v| v.as_str()) else {
                return Ok(());
            };
            if !sponsorblock::is_valid_youtube_video_id(vid) {
                return Ok(());
            }
            // Bound concurrent SponsorBlock HTTP threads (cap 4) so rapid Shorts scrolling never spawns unbounded threads!
            let mut cur = SB_ACTIVE_FETCHES.load(Ordering::Acquire);
            loop {
                if cur >= SB_MAX_CONCURRENT_FETCHES {
                    return Ok(());
                }
                match SB_ACTIVE_FETCHES.compare_exchange_weak(
                    cur,
                    cur + 1,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                ) {
                    Ok(_) => break,
                    Err(actual) => cur = actual,
                }
            }

            let vid_owned = vid.to_string();
            let tid = tab_id.clone();
            let q = sb_queue.clone();
            std::thread::spawn(move || {
                let _guard = SbFetchSlotGuard;
                let json = sponsorblock::fetch_segments_json(&vid_owned);
                if let Ok(mut guard) = q.lock() {
                    if guard.len() < 32 {
                        guard.push_back((tid, json));
                    }
                }
                let _ = PostMessageW(
                    HWND(hub_raw as *mut _),
                    WM_WEBVIEW_SB_RESULT,
                    WPARAM(0),
                    LPARAM(0),
                );
            });
            Ok(())
        }));
    let mut token = EventRegistrationToken::default();
    let _ = wv.add_WebMessageReceived(&handler, &mut token);
}

fn current_webview_host(wv: &ICoreWebView2) -> String {
    unsafe {
        let mut raw = PWSTR::null();
        if wv.Source(&mut raw).is_ok() && !raw.0.is_null() {
            let src = raw.to_string().unwrap_or_default();
            CoTaskMemFree(Some(raw.0 as *const _));
            let lower = src.to_ascii_lowercase();
            return adblock::extract_host(&lower).to_string();
        }
    }
    String::new()
}

fn inject_cosmetic_css(wv: &ICoreWebView2, host: &str, enabled: bool) {
    let js = if !enabled || host.is_empty() {
        "try{var s=document.getElementById('__rh_abp_css');if(s)s.remove();}catch(e){}".to_string()
    } else {
        let css = adblock::get_or_load_engine().cosmetic_css_for_host(host);
        if css.is_empty() {
            return;
        }
        let css_json = serde_json::to_string(&css).unwrap_or_else(|_| "\"\"".into());
        format!(
            "(function(){{try{{var s=document.getElementById('__rh_abp_css');if(!s){{s=document.createElement('style');s.id='__rh_abp_css';(document.head||document.documentElement).appendChild(s);}}s.textContent={css_json};}}catch(e){{}}}})();"
        )
    };
    let wjs = to_wide(&js);
    unsafe {
        let _ = wv.ExecuteScript(PCWSTR(wjs.as_ptr()), None);
    }
}

fn build_document_start_script(opt: &WebOptConfig) -> String {
    let codec_lit = serde_json::to_string(&opt.yt_codec_mode).unwrap_or_else(|_| "\"BlockAv1\"".into());
    format!(
        r#"(function(){{
  window.__RH_OPT = {{ adblock: {adblock}, sponsorblock: {sponsorblock}, codec: {codec}, optMedia: {opt_media} }};
  if (window.__RH_BOOTSTRAPPED) {{
    if (window.__rhApplyOpt) window.__rhApplyOpt();
    return;
  }}
  window.__RH_BOOTSTRAPPED = true;
  var host = (location.hostname || '').toLowerCase();
  var path = location.pathname || '';
  var isYT = host === 'youtube.com' || host.endsWith('.youtube.com') || host === 'youtu.be';
  var isMeta = host === 'facebook.com' || host.endsWith('.facebook.com')
            || host === 'instagram.com' || host.endsWith('.instagram.com')
            || host === 'threads.net' || host.endsWith('.threads.net')
            || host === 'threads.com' || host.endsWith('.threads.com');
  // Never run YouTube DOM observers / SponsorBlock inside /live_chat iframes!
  if (isYT && path.indexOf('/live_chat') === 0) return;
  var isTop = (window === window.top);
  var isYtEmbed = isYT && path.indexOf('/embed/') === 0;

  // 1. YouTube Video Codec Controller (runs synchronously before player boot on top-level & /embed/ players)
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

    // 2. YouTube Ad JSON Scrubbing (intercepts ytInitialPlayerResponse + object & array-wrapped /youtubei/v1/get_watch payloads)
    function scrubAds(obj) {{
      if (!obj || typeof obj !== 'object') return obj;
      if (!window.__RH_OPT || !window.__RH_OPT.adblock) return obj;
      try {{
        if (Array.isArray(obj)) {{
          if (obj.length <= 24) {{
            for (var i = 0; i < obj.length; i++) {{
              if (obj[i] && typeof obj[i] === 'object') scrubAds(obj[i]);
            }}
          }}
          return obj;
        }}
        if (Array.isArray(obj.adPlacements)) obj.adPlacements = [];
        if (Array.isArray(obj.playerAds)) obj.playerAds = [];
        if (Array.isArray(obj.adSlots)) obj.adSlots = [];
        if (obj.playerResponse && typeof obj.playerResponse === 'object') {{
          scrubAds(obj.playerResponse);
        }}
      }} catch(e) {{}}
      return obj;
    }}
    function maybeScrubPayload(res) {{
      if (!res || typeof res !== 'object') return;
      if (Array.isArray(res)) {{
        if (res.length > 0 && res.length <= 24) {{
          for (var i = 0; i < res.length; i++) {{
            var el = res[i];
            if (el && typeof el === 'object' && ('playerResponse' in el || 'adPlacements' in el || 'playerAds' in el || 'adSlots' in el)) {{
              scrubAds(el);
            }}
          }}
        }}
      }} else if ('adPlacements' in res || 'playerAds' in res || 'adSlots' in res || 'playerResponse' in res) {{
        scrubAds(res);
      }}
    }}
    try {{
      var _rhInitPR = window.ytInitialPlayerResponse;
      if (_rhInitPR) scrubAds(_rhInitPR);
      Object.defineProperty(window, 'ytInitialPlayerResponse', {{
        configurable: true,
        get: function() {{ return _rhInitPR; }},
        set: function(v) {{ _rhInitPR = scrubAds(v); }}
      }});
    }} catch(e) {{}}
    var origParse = JSON.parse;
    JSON.parse = function(text) {{
      var res = origParse.apply(this, arguments);
      if (typeof text === 'string' && text.length >= 400
          && (text.indexOf('adPlacements') !== -1 || text.indexOf('playerAds') !== -1 || text.indexOf('adSlots') !== -1)) {{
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
    }}
    if (isMeta && opt.adblock) {{
      rules.push('.__rh_meta_ad_hidden {{ display: none !important; }}');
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
        var isShorts = location.pathname.indexOf('/shorts/') === 0;
        if (isShorts) {{
          var sv = document.querySelector('#shorts-player video.html5-main-video')
            || document.querySelector('ytd-reel-video-renderer[is-active] video');
          if (sv) return sv;
          var allV = document.querySelectorAll('video');
          for (var k = 0; k < allV.length; k++) {{
            if (allV[k].offsetParent !== null && allV[k].readyState > 0) return allV[k];
          }}
        }}
        var mv = document.querySelector('#movie_player video.html5-main-video');
        if (mv && mv.offsetParent !== null) return mv;
        return document.querySelector('video.html5-main-video') || document.querySelector('video');
      }}
      var ytTimer = 0;
      var adPoll = 0;
      var savedMuteBeforeAd = null;
      var mutedAdVideo = null;
      var observedPlayer = null;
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
        }}, 80);
      }});
      function attachPlayerObserver() {{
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
        bootPolls++;
        if (observedPlayer || bootPolls >= 16) {{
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
      window.addEventListener('yt-player-updated', attachPlayerObserver);
      window.addEventListener('popstate', onYtNav);

      // SponsorBlock for YouTube (top-level document only: k-anonymity Rust IPC proxy + timeline markers + Undo toast)
      if (isTop) (function initSponsorBlock() {{
        var CAT_META = {{
          sponsor:     {{ label: 'Tài trợ',         color: '#00d400' }},
          selfpromo:   {{ label: 'Tự quảng bá',     color: '#ffff00' }},
          interaction: {{ label: 'Nhắc tương tác',  color: '#cc00ff' }},
          intro:       {{ label: 'Mở đầu',          color: '#00ffff' }},
          outro:       {{ label: 'Kết thúc',        color: '#0202ed' }},
          preview:     {{ label: 'Tóm tắt/Preview', color: '#008fd6' }}
        }};
        var curVid = '';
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
            var m = u.pathname.match(/^\/shorts\/([A-Za-z0-9_-]{{8,16}})/);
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
          wrap.style.cssText = 'position:absolute;left:0;right:0;top:0;bottom:0;pointer-events:none;z-index:35;';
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

        function onTimeUpdate(ev) {{
          if (!window.__RH_OPT || !window.__RH_OPT.sponsorblock || !segments.length) return;
          var liveVid = extractVideoId();
          if (!liveVid || liveVid !== curVid) {{
            requestForCurrentVideo(false);
            return;
          }}
          var v = ev.target;
          if (!v || v.paused || !isFinite(v.currentTime)) return;
          var player = document.querySelector('.html5-video-player.ad-showing');
          if (player) return;
          var t = v.currentTime;
          for (var i = 0; i < segments.length; i++) {{
            var s = segments[i];
            var key = s.uuid || (s.start + '-' + s.end);
            if (!skipped[key] && t >= s.start && t < s.end - 0.35) {{
              skipped[key] = true;
              try {{
                v.currentTime = s.end;
                showSkipToast(s, v);
              }} catch(e) {{}}
              break;
            }}
          }}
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
          }} else if (v && segments.length && !document.getElementById('__rh_sb_bar') && location.pathname.indexOf('/shorts/') !== 0) {{
            renderBarMarkers();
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
          var vid = extractVideoId();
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

        window.addEventListener('yt-navigate-start', function() {{
          curVid = '';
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
    }}

    if (isMeta && isTop) {{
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
      function scanMetaNode(root) {{
        if (!root || !root.querySelectorAll) return;
        var o = window.__RH_OPT;
        if (!o) return;
        if (io && o.optMedia) {{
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
        if (o.adblock) {{
          if (root.matches && root.matches(AD_LINK_SEL)) {{
            var selfCard = root.closest('[role="article"], article, [data-pagelet^="FeedUnit"]');
            if (selfCard && !selfCard.classList.contains('__rh_meta_ad_hidden')) {{
              selfCard.classList.add('__rh_meta_ad_hidden');
            }}
          }}
          var adLinks = root.querySelectorAll(AD_LINK_SEL);
          for (var j = 0; j < adLinks.length; j++) {{
            var card = adLinks[j].closest('[role="article"], article, [data-pagelet^="FeedUnit"]');
            if (card && !card.classList.contains('__rh_meta_ad_hidden')) {{
              card.classList.add('__rh_meta_ad_hidden');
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
        if (!document.hidden) scanMeta();
      }});
      var metaTimer = 0;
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
            pendingRoots.clear();
            scanMetaNode(document);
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
    }}
  }});
}})();"#,
        adblock = opt.adblock_enabled,
        sponsorblock = opt.sponsorblock_enabled,
        codec = codec_lit,
        opt_media = opt.optimize_media,
    )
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
