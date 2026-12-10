use crate::audio::{self, AudioState};
use crate::config::{HubAppEntry, HubConfig};
use crate::sys::{
    can_control_process, clamp_window_rect_to_work_area, get_process_image_path,
    get_process_tree_working_set_bytes, get_window_class, get_window_exstyle, get_window_pid,
    get_window_style, get_window_title, is_process_running_by_exe, is_window_responsive_fast,
    kill_process_tree_filtered, monitor_full_rect_for_window, rect_visible_on_any_monitor,
    refresh_notification_area, restore_pid_normal_fast, resume_process_tree_filtered,
    set_dwm_corner_pref, set_process_tree_background_efficiency_filtered, set_window_aumid,
    set_window_long, suppress_child_tray_icons, suspend_process_tree_filtered, wait_pid_exit,
    window_dpi_scale, ProcessTreeMap, TabCpuCapJob, APP_USER_MODEL_ID, DWMWCP_DEFAULT,
    DWMWCP_DONOTROUND,
};
use crate::webview::{SharedWebEngine, WebTabSlot};
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::process::Command;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateRectRgn, DeleteObject, SetWindowRgn};
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetParent, GetWindow, GetWindowRect, IsHungAppWindow, IsIconic, IsWindow,
    IsWindowVisible, IsZoomed, PostMessageW, SetForegroundWindow, SetWindowPos, ShowWindow,
    ShowWindowAsync, GWLP_HWNDPARENT, GWL_EXSTYLE, GWL_STYLE, GW_OWNER, HWND_NOTOPMOST,
    HWND_TOP, SWP_ASYNCWINDOWPOS, SWP_FRAMECHANGED, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, SW_RESTORE, SW_SHOWMAXIMIZED,
    SW_SHOWNOACTIVATE, SW_SHOWNORMAL, WM_CLOSE, WM_USER,
    WS_BORDER, WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_DLGFRAME,
    WS_EX_APPWINDOW, WS_EX_CLIENTEDGE, WS_EX_DLGMODALFRAME, WS_EX_STATICEDGE, WS_EX_TOOLWINDOW,
    WS_EX_WINDOWEDGE, WS_MAXIMIZE, WS_MINIMIZE, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU,
    WS_THICKFRAME, WS_VISIBLE,
};

pub const WM_LAUNCH_RESULT: u32 = WM_USER + 201;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabState {
    Idle,
    Launching,
    Embedded,
    Detached,
    Error,
}

#[derive(Debug, Clone)]
pub struct RunningWindowInfo {
    pub hwnd: HWND,
    #[allow(dead_code)]
    pub pid: u32,
    pub title: String,
    pub exe_path: String,
    pub process_name: String,
}

pub struct LaunchResultMsg {
    pub tab_uid: u64,
    pub gen: u32,
    pub hwnd: Option<HWND>,
    pub spawned_pid: Option<u32>,
    pub exclude_wv2: bool,
    pub error: Option<String>,
}

static NEXT_TAB_UID: AtomicU64 = AtomicU64::new(1);
static PENDING_CLOSE_PIDS: OnceLock<Mutex<HashMap<u32, Arc<AtomicBool>>>> = OnceLock::new();

fn register_pending_close_pid(pid: u32) -> Arc<AtomicBool> {
    let flag = Arc::new(AtomicBool::new(false));
    let reg = PENDING_CLOSE_PIDS.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(mut g) = reg.lock() {
        if let Some(prev) = g.insert(pid, flag.clone()) {
            prev.store(true, Ordering::SeqCst);
        }
    }
    flag
}

fn cancel_pending_close_pid(pid: u32) {
    if pid == 0 {
        return;
    }
    if let Some(reg) = PENDING_CLOSE_PIDS.get() {
        if let Ok(mut g) = reg.lock() {
            if let Some(flag) = g.remove(&pid) {
                flag.store(true, Ordering::SeqCst);
            }
        }
    }
}

fn unregister_pending_close_pid(pid: u32, flag: &Arc<AtomicBool>) {
    if let Some(reg) = PENDING_CLOSE_PIDS.get() {
        if let Ok(mut g) = reg.lock() {
            if g.get(&pid).map(|cur| Arc::ptr_eq(cur, flag)).unwrap_or(false) {
                g.remove(&pid);
            }
        }
    }
}

/// Parses leading unread message/notification counts from a window or web document title.
/// Examples: `(3) Messenger`, `(99+) fMess`, `[2] Discord`, `• Slack` -> `(count, has_badge)`.
/// Avoids false positives on years/suffixes like `Song (2025)` by checking only leading markers.
/// Phrase fallback (`"đã gửi"`, `"new message"`, etc.) is gated on `allow_phrase_fallback` (Social tabs only)
/// so music/YouTube video titles never trigger false unread badges.
pub fn parse_unread_from_title(title: &str, allow_phrase_fallback: bool) -> (u32, bool) {
    let t = title.trim_start();
    if t.is_empty() {
        return (0, false);
    }
    let bytes = t.as_bytes();
    if bytes[0] == b'(' || bytes[0] == b'[' {
        let close = if bytes[0] == b'(' { b')' } else { b']' };
        if let Some(end) = t[1..].find(close as char) {
            let inner = t[1..1 + end].trim();
            let rest = &t[1 + end + 1..];
            // Must be followed by whitespace or end-of-title (not "(1)foo")
            if rest.is_empty() || rest.starts_with(char::is_whitespace) {
                let digits = inner.trim_end_matches('+');
                if !digits.is_empty() && digits.len() <= 3 && digits.bytes().all(|b| b.is_ascii_digit()) {
                    if let Ok(n) = digits.parse::<u32>() {
                        if n > 0 {
                            return (n.min(999), true);
                        }
                    }
                }
            }
        }
    }
    // Bullet/dot unread prefixes used by Slack/Messenger/Discord/WhatsApp
    if let Some(after) = t
        .strip_prefix('\u{2022}')
        .or_else(|| t.strip_prefix('\u{25CF}'))
        .or_else(|| t.strip_prefix('*'))
    {
        if after.starts_with(char::is_whitespace) {
            return (0, true);
        }
    }
    if allow_phrase_fallback {
        let lower = t.to_lowercase();
        if lower.contains("sent you a message")
            || lower.contains("new message")
            || lower.contains("tin nhắn mới")
            || lower.contains("đã gửi")
        {
            return (1, true);
        }
    }
    (0, false)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SleepGlobalConfig {
    pub enabled: bool,
    pub never_with_media: bool,
    pub when_hub_hidden: bool,
    pub default_minutes: i32,
}

impl Default for SleepGlobalConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            never_with_media: true,
            when_hub_hidden: true,
            default_minutes: 3,
        }
    }
}

pub struct TabInstance {
    pub uid: u64,
    pub app: HubAppEntry,
    pub state: TabState,
    pub status_message: String,
    pub live_title: String,
    pub unread_count: u32,
    pub has_unread_dot: bool,
    pub is_active: bool,
    pub is_sleeping: bool,
    pub has_active_audio: bool,
    pub is_audio_muted: bool,

    // Native docked .exe fields
    pub child_hwnd: HWND,
    pub child_pid: u32,
    owner_hwnd: HWND,
    orig_style: isize,
    orig_exstyle: isize,
    orig_rect: RECT,
    was_zoomed: bool,
    has_saved_styles: bool,
    last_crop_w: i32,
    last_crop_h: i32,
    last_crop_px: i32,
    has_crop_rgn: bool,
    last_synced_x: i32,
    last_synced_y: i32,
    last_synced_w: i32,
    last_synced_h: i32,
    last_native_visible: Option<bool>,
    pub(crate) native_hide_confirmed: bool,
    last_bg_efficiency: Option<bool>,
    last_enforced_target: Option<RECT>,
    pub native_fullscreen: bool,
    native_fs_entered_zoomed: bool,
    pub native_fs_by_hotkey: bool,
    pub(crate) uses_shared_child_wv2: bool,
    launch_gen: Arc<AtomicU32>,
    pending_spawned_pid: Arc<AtomicU32>,
    pending_exclude_wv2: Arc<AtomicBool>,
    eff_gen: Arc<AtomicU32>,
    eff_lock: Arc<Mutex<()>>,

    // Shared WebView2 slot (Some when app.is_web_app())
    pub web_slot: Option<Rc<RefCell<WebTabSlot>>>,
    /// True for ad-hoc Shared-WebView2 tabs opened via middle-click / Ctrl+Click (not persisted in config.apps).
    pub is_ephemeral: bool,
    pub last_history_url: String,

    // Per-tab nested Job Object for 0% overhead OS-kernel background CPU cap & crash-safe kill-on-close
    tab_cpu_job: Option<TabCpuCapJob>,
    cap_bg_cpu_enabled: bool,
    close_children_on_quit: bool,

    inactive_since: Option<Instant>,
    /// Short 20s watch window after an embedded native app unexpectedly exits (e.g. Stream Tube / ytm-rs
    /// built-in self-updater replacing & relaunching its .exe) so the updated window re-docks seamlessly!
    self_restart_until: Option<Instant>,
}

impl TabInstance {
    pub fn new(app: HubAppEntry, owner_hwnd: HWND) -> Self {
        let title = app.name.clone();
        Self {
            uid: NEXT_TAB_UID.fetch_add(1, Ordering::Relaxed),
            app,
            state: TabState::Idle,
            status_message: String::new(),
            live_title: title,
            unread_count: 0,
            has_unread_dot: false,
            is_active: false,
            is_sleeping: false,
            has_active_audio: false,
            is_audio_muted: false,
            child_hwnd: HWND::default(),
            child_pid: 0,
            owner_hwnd,
            orig_style: 0,
            orig_exstyle: 0,
            orig_rect: RECT::default(),
            was_zoomed: false,
            has_saved_styles: false,
            last_crop_w: 0,
            last_crop_h: 0,
            last_crop_px: 0,
            has_crop_rgn: false,
            last_synced_x: i32::MIN,
            last_synced_y: i32::MIN,
            last_synced_w: 0,
            last_synced_h: 0,
            last_native_visible: None,
            native_hide_confirmed: false,
            last_bg_efficiency: None,
            last_enforced_target: None,
            native_fullscreen: false,
            native_fs_entered_zoomed: false,
            native_fs_by_hotkey: false,
            uses_shared_child_wv2: false,
            launch_gen: Arc::new(AtomicU32::new(0)),
            pending_spawned_pid: Arc::new(AtomicU32::new(0)),
            pending_exclude_wv2: Arc::new(AtomicBool::new(false)),
            eff_gen: Arc::new(AtomicU32::new(0)),
            eff_lock: Arc::new(Mutex::new(())),
            web_slot: None,
            is_ephemeral: false,
            last_history_url: String::new(),
            tab_cpu_job: None,
            cap_bg_cpu_enabled: true,
            close_children_on_quit: true,
            inactive_since: None,
            self_restart_until: None,
        }
    }

    pub fn new_ephemeral_web(app: HubAppEntry, owner_hwnd: HWND) -> Self {
        let mut t = Self::new(app, owner_hwnd);
        t.is_ephemeral = true;
        t
    }

    pub fn web_slot_id(&self) -> Option<u32> {
        self.web_slot.as_ref().map(|s| s.borrow().slot_id)
    }

    pub fn refresh_unread_from_title(&mut self) -> bool {
        let is_social = self.app.category.eq_ignore_ascii_case("Social");
        let (cnt, dot) = parse_unread_from_title(&self.live_title, is_social);
        let increased = cnt > self.unread_count || (dot && !self.has_unread_dot && self.unread_count == 0);
        self.unread_count = cnt;
        self.has_unread_dot = dot;
        increased
    }

    /// True when an embedded native child that RustHub expects hidden (either an inactive tab OR the active tab
    /// while RustHub is minimized/hidden to tray) explicitly un-hid itself (e.g. fMess on Windows Toast click).
    /// Requires `native_hide_confirmed` first so async `ShowWindowAsync(SW_HIDE)` in flight never triggers a false wake!
    pub fn check_self_unhidden(&mut self, hub_visible: bool) -> bool {
        if self.is_web()
            || (self.is_active && hub_visible)
            || self.state != TabState::Embedded
            || self.is_sleeping
            || self.last_native_visible != Some(false)
            || !self.is_child_alive()
        {
            return false;
        }
        let vis_now = unsafe { IsWindowVisible(self.child_hwnd).as_bool() };
        if !vis_now {
            self.native_hide_confirmed = true;
            return false;
        }
        self.native_hide_confirmed
    }

    /// Synchronously hides a responsive native child before Hub hides to tray so Windows never briefly
    /// shifts foreground to the child (and `native_hide_confirmed` becomes true immediately for Toast clicks!).
    pub fn hide_native_before_tray(&mut self) {
        if self.is_web() || self.state != TabState::Embedded || self.is_sleeping || !self.is_child_alive() {
            return;
        }
        self.last_native_visible = Some(false);
        unsafe {
            if is_window_responsive_fast(self.child_hwnd, 50) {
                let _ = ShowWindow(self.child_hwnd, SW_HIDE);
                self.native_hide_confirmed = !IsWindowVisible(self.child_hwnd).as_bool();
            } else {
                self.native_hide_confirmed = false;
                let _ = ShowWindowAsync(self.child_hwnd, SW_HIDE);
            }
        }
    }

    /// Returns `(adblock_active_for_site, blocked_count_on_tab, current_host)` for a WebView2 tab.
    pub fn web_adblock_badge(&self, cfg: &HubConfig) -> (bool, u32, String) {
        if !self.is_web() {
            return (false, 0, String::new());
        }
        let (host, count) = if let Some(ref slot) = self.web_slot {
            let (h, c, _, _) = WebTabSlot::adblock_snapshot_rc(slot);
            (h, c)
        } else {
            let h = crate::adblock::extract_host(&self.app.web_url.to_ascii_lowercase()).to_string();
            (h, 0)
        };
        let active = cfg.web_adblock_enabled && !cfg.is_host_adblock_whitelisted(&host);
        (active, count, host)
    }

    pub fn live_web_url(&self) -> String {
        if !self.is_web() {
            return String::new();
        }
        if let Some(ref slot) = self.web_slot {
            let live = WebTabSlot::live_url_rc(slot);
            if !live.is_empty() {
                return live;
            }
        }
        self.app.web_url.clone()
    }

    pub fn live_web_title(&self) -> String {
        if !self.is_web() {
            return String::new();
        }
        if let Some(ref slot) = self.web_slot {
            let t = WebTabSlot::last_title_rc(slot);
            if !t.trim().is_empty() {
                return t;
            }
        }
        self.live_title.clone()
    }

    pub fn navigate_web_url(&mut self, url: &str, opt: &crate::webview::WebOptConfig) -> bool {
        if !self.is_web() {
            return false;
        }
        self.wake_now();
        if let Some(ref slot) = self.web_slot {
            WebTabSlot::navigate_rc(slot, url, opt);
            true
        } else {
            false
        }
    }

    pub fn set_close_children_on_quit(&mut self, enable: bool) {
        self.close_children_on_quit = enable;
        if let Some(ref mut job) = self.tab_cpu_job {
            job.set_kill_on_close(enable);
        }
    }

    pub fn is_web(&self) -> bool {
        self.app.is_web_app()
    }

    pub fn is_child_alive(&self) -> bool {
        if self.is_web() {
            return self.web_slot.is_some();
        }
        !self.child_hwnd.0.is_null() && unsafe { IsWindow(self.child_hwnd).as_bool() }
    }

    pub fn set_cap_bg_cpu_enabled(&mut self, enabled: bool) {
        self.cap_bg_cpu_enabled = enabled;
        self.apply_efficiency_for_state(!self.is_active);
    }

    pub fn set_active(&mut self, active: bool) {
        if self.is_active == active {
            return;
        }
        self.is_active = active;
        if active {
            self.inactive_since = None;
            self.wake_now();
            if self.last_bg_efficiency != Some(false) {
                self.apply_efficiency_for_state(false);
            }
        } else {
            // Defer background EcoQoS / Working Set trim / WebView2 LOW memory to `TIMER_WEB_EFF` (15s idle)
            // or immediate hide/minimize (`sync_visibility_and_bounds(..., false)` / `WM_SYNC_PROCESS_EFFICIENCY(1)`)
            // so normal in-Hub tab switching never stalls on synchronous V8 GC COM IPC or premature SW_HIDE throttling!
            self.inactive_since = Some(Instant::now());
        }
    }

    pub fn launch_or_attach(
        &mut self,
        owner_hwnd: HWND,
        content_client_rect: RECT,
        content_screen_rect: RECT,
        hub_visible: bool,
        share_child_wv2: bool,
        web_engine: &SharedWebEngine,
    ) {
        self.owner_hwnd = owner_hwnd;
        self.self_restart_until = None;
        if self.is_web() {
            // If retrying after a WebView2 error/crash, dispose the broken slot first so Retry creates a fresh tab!
            let need_recreate = match &self.web_slot {
                None => true,
                Some(s) => s.borrow().error.is_some() || s.borrow().closed || self.state == TabState::Error,
            };
            if need_recreate {
                if let Some(old) = self.web_slot.take() {
                    WebTabSlot::close_rc(&old);
                }
                let slot = web_engine.create_tab_slot(
                    &self.app.id,
                    &self.app.web_url,
                    owner_hwnd,
                    content_client_rect,
                    self.is_active && hub_visible,
                    self.is_ephemeral,
                );
                self.web_slot = Some(slot);
                self.is_sleeping = false;
                self.has_active_audio = false;
                self.is_audio_muted = false;
                self.state = TabState::Launching;
                self.status_message = format!("Đang mở {}...", self.app.name);
                if !(self.is_active && hub_visible) && self.inactive_since.is_none() {
                    self.inactive_since = Some(Instant::now());
                }
            } else {
                self.wake_now();
                self.state = TabState::Embedded;
                self.sync_visibility_and_bounds(content_client_rect, content_screen_rect, hub_visible);
            }
            return;
        }

        if self.state == TabState::Launching {
            return;
        }
        if self.is_child_alive()
            && !owner_hwnd.0.is_null()
            && unsafe { GetWindow(self.child_hwnd, GW_OWNER) }.ok() == Some(owner_hwnd)
        {
            self.wake_now();
            self.state = TabState::Embedded;
            self.sync_visibility_and_bounds(content_client_rect, content_screen_rect, hub_visible);
            self.focus_child(hub_visible);
            return;
        }

        let exe = self.app.resolved_executable_path();
        if exe.is_empty() || !Path::new(&exe).is_file() {
            self.state = TabState::Error;
            self.status_message = format!("Không tìm thấy file thực thi: {exe}");
            return;
        }

        let gen = self.launch_gen.fetch_add(1, Ordering::SeqCst) + 1;
        let manual_wv2_udf = self.app.environment.iter().any(|e| {
            e.key.eq_ignore_ascii_case("WEBVIEW2_USER_DATA_FOLDER") && !e.value.trim().is_empty()
        });
        self.uses_shared_child_wv2 = manual_wv2_udf;
        self.state = TabState::Launching;
        self.status_message = format!("Đang khởi động {}...", self.app.name);

        let app_clone = self.app.clone();
        let app_lang = web_engine.current_options().app_language;
        let tab_uid = self.uid;
        let owner_raw = owner_hwnd.0 as usize;
        let gen_arc = self.launch_gen.clone();
        let pending_pid_arc = self.pending_spawned_pid.clone();
        let pending_excl_arc = self.pending_exclude_wv2.clone();
        pending_pid_arc.store(0, Ordering::SeqCst);
        pending_excl_arc.store(manual_wv2_udf, Ordering::SeqCst);

        std::thread::spawn(move || {
            let owner = HWND(owner_raw as *mut _);
            // Probe both loose WebView2Loader.dll AND statically-linked MSVC WebView2LoaderStatic.lib off the UI thread!
            let inject_shared_wv2 =
                share_child_wv2 && !manual_wv2_udf && exe_can_share_child_webview2(&exe);
            let use_shared_child = inject_shared_wv2 || manual_wv2_udf;
            pending_excl_arc.store(use_shared_child, Ordering::SeqCst);
            if gen_arc.load(Ordering::SeqCst) != gen {
                return;
            }
            let mut spawned_pid: Option<u32> = None;
            let mut found = find_main_window_by_exe(&exe, owner);
            if found.is_none() {
                let already = is_process_running_by_exe(&exe);
                let args = if already && !app_clone.wake_arguments.is_empty() {
                    app_clone.wake_arguments.clone()
                } else {
                    app_clone.arguments.clone()
                };
                let mut cmd = Command::new(&exe);
                if let Some(dir) = Path::new(&exe).parent() {
                    cmd.current_dir(dir);
                }
                if !args.trim().is_empty() {
                    for part in split_args(&args) {
                        cmd.arg(part);
                    }
                }
                // RustHub Host Contract
                cmd.env("RUSTHUB_HOST", "1");
                cmd.env("RUSTHUB_NO_TRAY", "1");
                cmd.env("RUSTHUB_NO_TITLEBAR", "1");
                // Default locale & zero-feature-loss WebView2 / Tauri optimization (fMess, Spotifast, Pake, etc.)
                let lang_spec = HubConfig::webview_language_spec_for(&app_lang);
                if let Some((_, _, _, posix_loc, lang_env)) = lang_spec {
                    cmd.env("LANG", posix_loc);
                    cmd.env("LC_ALL", posix_loc);
                    cmd.env("LANGUAGE", lang_env);
                }
                if std::env::var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS").is_err() {
                    let base_args = "--disable-features=msEdgeSidebarV2,msSmartScreenProtection,Translate,MediaRouter,msWebOOUI,msPdfOOUI,SpareRendererForSitePerProcess,BackForwardCache,msEdgeCollections,msEdgeShoppingAssistant,msEdgeWebWidget --disable-background-networking --disable-component-update --disable-sync --no-pings --enable-gpu-rasterization --num-raster-threads=2 --renderer-process-limit=3 --disk-cache-size=134217728 --media-cache-size=67108864 --js-flags=--max-old-space-size=384";
                    let child_args = match lang_spec {
                        Some((_, cli_lang, accept_langs, _, _)) => {
                            format!("{base_args} --lang={cli_lang} --accept-lang={accept_langs}")
                        }
                        None => base_args.to_string(),
                    };
                    cmd.env("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", child_args);
                }
                if inject_shared_wv2 {
                    // Use dedicated ChildSharedWebView2 folder so child Tauri/Pake apps NEVER collide with RustHub's SharedWebView2!
                    let shared = HubConfig::child_shared_webview_data_dir();
                    let _ = std::fs::create_dir_all(&shared);
                    HubConfig::sync_webview_profile_language(
                        &shared,
                        lang_spec.map(|s| s.2),
                        lang_spec.is_none(),
                    );
                    cmd.env("WEBVIEW2_USER_DATA_FOLDER", shared);
                }
                for env in &app_clone.environment {
                    if !env.key.is_empty() {
                        cmd.env(&env.key, &env.value);
                    }
                }
                if gen_arc.load(Ordering::SeqCst) != gen {
                    return;
                }
                match cmd.spawn() {
                    Ok(child) => {
                        let launched_pid = child.id();
                        spawned_pid = Some(launched_pid);
                        pending_pid_arc.store(launched_pid, Ordering::SeqCst);
                        let start = Instant::now();
                        while start.elapsed() < Duration::from_secs(15)
                            && gen_arc.load(Ordering::SeqCst) == gen
                        {
                            found = find_main_window_by_pid(launched_pid, owner)
                                .or_else(|| find_main_window_by_exe(&exe, owner));
                            if found.is_some() {
                                break;
                            }
                            std::thread::sleep(Duration::from_millis(70));
                        }
                        if gen_arc.load(Ordering::SeqCst) != gen {
                            // User cancelled/closed the tab mid-launch -> clean up the spawned process cleanly!
                            pending_pid_arc.store(0, Ordering::SeqCst);
                            kill_process_tree_filtered(launched_pid, use_shared_child);
                            return;
                        }
                    }
                    Err(e) => {
                        post_launch_result(
                            owner,
                            LaunchResultMsg {
                                tab_uid,
                                gen,
                                hwnd: None,
                                spawned_pid: None,
                                exclude_wv2: use_shared_child,
                                error: Some(format!("Lỗi khởi động: {e}")),
                            },
                        );
                        return;
                    }
                }
            }
            if gen_arc.load(Ordering::SeqCst) != gen {
                pending_pid_arc.store(0, Ordering::SeqCst);
                if let Some(lpid) = spawned_pid {
                    kill_process_tree_filtered(lpid, use_shared_child);
                }
                return;
            }
            if let Some(found_hwnd) = found {
                // Cancel any lingering graceful-close kill thread for this PID immediately before the settle sleep
                // so rapidly reopening a tray-hiding app (e.g. Spotifast) within 1.1s is NEVER killed!
                cancel_pending_close_pid(get_window_pid(found_hwnd));
                std::thread::sleep(Duration::from_millis(200));
            }
            if gen_arc.load(Ordering::SeqCst) != gen {
                pending_pid_arc.store(0, Ordering::SeqCst);
                if let Some(lpid) = spawned_pid {
                    kill_process_tree_filtered(lpid, use_shared_child);
                }
                return;
            }
            post_launch_result(
                owner,
                LaunchResultMsg {
                    tab_uid,
                    gen,
                    hwnd: found,
                    spawned_pid,
                    exclude_wv2: use_shared_child,
                    error: if found.is_none() {
                        Some(format!("Không tìm thấy cửa sổ của {} (quá thời gian chờ).", app_clone.name))
                    } else {
                        None
                    },
                },
            );
        });
    }

    pub fn handle_launch_result(
        &mut self,
        res: LaunchResultMsg,
        content_client_rect: RECT,
        content_screen_rect: RECT,
        hub_visible: bool,
    ) {
        if res.gen != self.launch_gen.load(Ordering::SeqCst) {
            self.pending_spawned_pid.store(0, Ordering::SeqCst);
            if let Some(spid) = res.spawned_pid {
                kill_process_tree_filtered(spid, res.exclude_wv2);
            }
            return;
        }
        self.uses_shared_child_wv2 = res.exclude_wv2;
        if let Some(hwnd) = res.hwnd {
            self.pending_spawned_pid.store(0, Ordering::SeqCst);
            self.attach_native_window(hwnd, self.owner_hwnd, content_client_rect, content_screen_rect, hub_visible);
        } else {
            // Retain spawned_pid on 15s window-discovery timeout so closing the errored tab or quitting cleans up cleanly (0 orphans!)
            self.pending_spawned_pid
                .store(res.spawned_pid.unwrap_or(0), Ordering::SeqCst);
            self.state = TabState::Error;
            self.status_message = res.error.unwrap_or_else(|| "Không thể gắn cửa sổ.".into());
        }
    }

    pub fn attach_existing_window(
        &mut self,
        hwnd: HWND,
        owner_hwnd: HWND,
        content_client_rect: RECT,
        content_screen_rect: RECT,
        hub_visible: bool,
    ) {
        self.self_restart_until = None;
        self.launch_gen.fetch_add(1, Ordering::SeqCst);
        // Externally launched windows were NOT spawned with RustHub's ChildSharedWebView2 env var;
        // avoid synchronous disk .exe scan on the UI thread AND keep TabCpuCapJob/EcoQoS enabled unless explicitly overridden!
        let manual_wv2_udf = self.app.environment.iter().any(|e| {
            e.key.eq_ignore_ascii_case("WEBVIEW2_USER_DATA_FOLDER") && !e.value.trim().is_empty()
        });
        self.uses_shared_child_wv2 = manual_wv2_udf;
        self.pending_exclude_wv2
            .store(self.uses_shared_child_wv2, Ordering::SeqCst);
        self.attach_native_window(hwnd, owner_hwnd, content_client_rect, content_screen_rect, hub_visible);
    }

    /// Owned Borderless Top-Level Docking — 100% NVIDIA OpenGL / RTX 3070 & WebView2 safe!
    fn attach_native_window(
        &mut self,
        hwnd: HWND,
        owner_hwnd: HWND,
        content_client_rect: RECT,
        content_screen_rect: RECT,
        hub_visible: bool,
    ) {
        unsafe {
            if hwnd.0.is_null() || !IsWindow(hwnd).as_bool() {
                self.state = TabState::Error;
                self.status_message = "Cửa sổ mục tiêu đã đóng.".into();
                return;
            }
            self.owner_hwnd = owner_hwnd;
            let pid = get_window_pid(hwnd);
            cancel_pending_close_pid(pid);
            if !can_control_process(pid) {
                self.child_hwnd = HWND::default();
                self.child_pid = 0;
                self.has_saved_styles = false;
                self.state = TabState::Error;
                self.status_message =
                    "Không thể gắn cửa sổ đang chạy quyền Administrator (UIPI). Hãy chạy cửa sổ đó ở quyền thường hoặc chạy RustHub với Administrator."
                        .into();
                return;
            }
            self.child_hwnd = hwnd;
            self.child_pid = pid;
            self.is_sleeping = false;
            self.last_crop_w = 0;
            self.last_crop_h = 0;
            self.last_synced_x = i32::MIN;
            self.last_synced_y = i32::MIN;
            self.last_synced_w = 0;
            self.last_synced_h = 0;
            self.last_native_visible = Some(false);
            self.native_hide_confirmed = true;
            self.last_bg_efficiency = None;
            self.last_enforced_target = None;
            self.pending_spawned_pid.store(0, Ordering::SeqCst);

            let title = get_window_title(hwnd);
            if !title.is_empty() {
                self.live_title = title;
                self.refresh_unread_from_title();
            }

            self.was_zoomed = IsZoomed(hwnd).as_bool();
            if IsIconic(hwnd).as_bool() || self.was_zoomed {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }

            if !self.has_saved_styles {
                self.orig_style = get_window_style(hwnd);
                self.orig_exstyle = get_window_exstyle(hwnd);
                let _ = GetWindowRect(hwnd, &mut self.orig_rect);
                self.has_saved_styles = true;
            }

            let _ = ShowWindow(hwnd, SW_HIDE);

            let strip_style = (WS_CAPTION.0
                | WS_THICKFRAME.0
                | WS_MINIMIZEBOX.0
                | WS_SYSMENU.0
                | WS_CHILD.0
                | WS_BORDER.0
                | WS_DLGFRAME.0
                | WS_MAXIMIZE.0
                | WS_MINIMIZE.0
                | WS_VISIBLE.0) as isize;
            let mut style = self.orig_style & !strip_style;
            style |= (WS_POPUP.0 | WS_CLIPSIBLINGS.0 | WS_CLIPCHILDREN.0) as isize;

            let strip_ex = (WS_EX_DLGMODALFRAME.0
                | WS_EX_WINDOWEDGE.0
                | WS_EX_CLIENTEDGE.0
                | WS_EX_STATICEDGE.0
                | WS_EX_APPWINDOW.0) as isize;
            let mut ex_style = self.orig_exstyle & !strip_ex;
            ex_style |= WS_EX_TOOLWINDOW.0 as isize;

            set_window_long(hwnd, GWL_STYLE, style);
            set_window_long(hwnd, GWL_EXSTYLE, ex_style);
            if !owner_hwnd.0.is_null() {
                set_window_long(hwnd, GWLP_HWNDPARENT, owner_hwnd.0 as isize);
                if GetWindow(hwnd, GW_OWNER).ok() != Some(owner_hwnd) {
                    // Roll back hidden/borderless styles before aborting so the user's window is NEVER stranded invisible!
                    set_window_long(hwnd, GWL_STYLE, self.orig_style);
                    set_window_long(hwnd, GWL_EXSTYLE, self.orig_exstyle);
                    let _ = SetWindowPos(
                        hwnd,
                        HWND::default(),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
                    );
                    let _ = ShowWindow(
                        hwnd,
                        if self.was_zoomed {
                            SW_SHOWMAXIMIZED
                        } else {
                            SW_SHOWNORMAL
                        },
                    );
                    self.child_hwnd = HWND::default();
                    self.child_pid = 0;
                    self.has_saved_styles = false;
                    self.state = TabState::Error;
                    self.status_message =
                        "Windows (UIPI) từ chối gắn cửa sổ này — kiểm tra quyền Administrator."
                            .into();
                    return;
                }
            }

            // Per-tab Job Object enforces both background CPU cap & crash-safe kill-on-close
            // while releasing cleanly without killing when the user explicitly detaches the window!
            // Skip Job assignment for shared-UDF child WebView2 apps so capping/closing App A never affects sibling App B's shared msedgewebview2.exe.
            self.tab_cpu_job = if self.uses_shared_child_wv2 {
                None
            } else {
                TabCpuCapJob::create_for_pid(pid, self.close_children_on_quit)
            };
            set_window_aumid(hwnd, Some(APP_USER_MODEL_ID));
            set_dwm_corner_pref(hwnd, DWMWCP_DONOTROUND);

            let crop = self.scaled_crop_px(self.app.top_crop_px.max(0), content_screen_rect);
            let target = self.compute_target_screen_rect(content_screen_rect);
            let tw = (target.right - target.left).max(1);
            let th = (target.bottom - target.top).max(1);
            self.apply_top_crop_region(tw, th, crop);
            let _ = SetWindowPos(
                hwnd,
                HWND::default(),
                target.left,
                target.top,
                tw,
                th,
                SWP_NOZORDER | SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_HIDEWINDOW,
            );

            suppress_child_tray_icons(pid);
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(900));
                suppress_child_tray_icons(pid);
            });

            self.state = TabState::Embedded;
            self.status_message.clear();
            if !self.is_active {
                self.inactive_since = Some(Instant::now());
                self.apply_efficiency_for_state(true);
            }
            self.sync_visibility_and_bounds(content_client_rect, content_screen_rect, hub_visible);
        }
    }

    /// Applies deferred background EcoQoS / Working Set trim for an inactive native tab once idle debounce expires.
    pub fn apply_deferred_bg_efficiency_if_needed(&mut self) {
        if !self.is_web()
            && self.state == TabState::Embedded
            && !self.is_sleeping
            && self.last_bg_efficiency != Some(true)
        {
            self.apply_efficiency_for_state(true);
        }
    }

    /// Ensures an exempted native tab remains unthrottled (NORMAL priority, 0% CPU cap).
    pub fn ensure_foreground_efficiency_if_needed(&mut self) {
        if !self.is_web() && self.state == TabState::Embedded && !self.is_sleeping {
            if self.last_bg_efficiency != Some(false) {
                self.apply_efficiency_for_state(false);
            } else if self.child_pid != 0 {
                crate::sys::restore_pid_normal_fast(self.child_pid);
            }
        }
    }

    pub fn apply_efficiency_for_state(&mut self, background: bool) {
        if self.is_web() {
            if !self.is_sleeping {
                self.last_bg_efficiency = Some(background);
                if let Some(ref slot) = self.web_slot {
                    // Trim WebView2 renderer heap/caches in background without interrupting audio or WebSockets
                    WebTabSlot::set_low_memory_rc(slot, background);
                }
            }
            return;
        }
        let pid = self.child_pid;
        if self.state != TabState::Embedded || pid == 0 {
            return;
        }
        // Never throttle CPU or memory of SleepPolicy::Never ("Không ngủ") apps, Music apps, or active audio tabs.
        // Social + Never keeps gentle background working-set trim in normal usage while preserving NORMAL priority & 0% CPU cap.
        let keep_exempt_warm = self.app.is_sleep_exempt();
        let is_social_exempt = keep_exempt_warm && self.app.category.eq_ignore_ascii_case("Social");
        let apply_eco_cpu = background
            && !self.has_active_audio
            && !self.app.category.eq_ignore_ascii_case("Music")
            && !keep_exempt_warm;
        let apply_bg_trim = background && !keep_exempt_warm;

        // Zero-polling OS kernel CPU cap (15%) via per-tab nested Job Object:
        // Safe to update even while process is suspended so Settings/Category edits never leave a stale cap on wake!
        if let Some(ref mut job) = self.tab_cpu_job {
            if apply_eco_cpu && self.cap_bg_cpu_enabled {
                job.set_cpu_cap(Some(1500)); // 15.0% max CPU
            } else {
                job.set_cpu_cap(None);
            }
        }

        if self.is_sleeping {
            self.last_bg_efficiency = None;
            return;
        }
        self.last_bg_efficiency = Some(background);

        let gen = self.eff_gen.fetch_add(1, Ordering::SeqCst) + 1;
        let gen_arc = self.eff_gen.clone();
        let lock_arc = self.eff_lock.clone();
        let exclude_wv2 = self.uses_shared_child_wv2;
        if is_social_exempt {
            // Keep fMess/Social chat tabs responsive (NORMAL priority, 0 CPU cap, never suspended)
            // while still applying gentle Windows 11 EcoQoS + Working Set trim in background!
            std::thread::spawn(move || {
                crate::sys::apply_process_tree_gentle_bg_trim(
                    pid,
                    background,
                    exclude_wv2,
                    Some((&gen_arc, gen)),
                    Some(&lock_arc),
                );
            });
            return;
        }
        std::thread::spawn(move || {
            set_process_tree_background_efficiency_filtered(
                pid,
                apply_bg_trim,
                apply_eco_cpu,
                exclude_wv2,
                Some((&gen_arc, gen)),
                Some(&lock_arc),
            );
        });
    }

    pub fn sleep_now(&mut self) -> bool {
        self.sleep_now_internal(false, true, false)
    }

    pub fn defer_auto_sleep_for_pip(&mut self) {
        if !self.is_sleeping {
            self.inactive_since = Some(Instant::now());
        }
    }

    pub fn sleep_now_internal(
        &mut self,
        allow_hidden_active: bool,
        force_manual: bool,
        protect_media: bool,
    ) -> bool {
        if self.state != TabState::Embedded || self.is_sleeping || (self.is_active && !allow_hidden_active) {
            return false;
        }
        if self.is_web() {
            if let Some(ref slot) = self.web_slot {
                let skip = {
                    let b = slot.borrow();
                    b.is_suspended()
                        || b.is_suspend_pending()
                        || (!force_manual && b.is_in_suspend_backoff())
                };
                if skip {
                    return false;
                }
                WebTabSlot::try_suspend_rc(slot, force_manual, protect_media);
                // Real sleeping state mirrors async TrySuspendCompletedHandler confirmation
                self.is_sleeping = slot.borrow().is_suspended();
                if self.is_sleeping {
                    self.has_active_audio = false;
                    return true;
                }
            }
            return false;
        }
        // Guarantee native child window is synchronously hidden BEFORE NtSuspendProcess freezes its message loop
        // (eliminates ghost-window overlay if ShowWindowAsync(SW_HIDE) was still in flight!).
        if !self.child_hwnd.0.is_null() && unsafe { IsWindow(self.child_hwnd).as_bool() } {
            unsafe {
                if IsWindowVisible(self.child_hwnd).as_bool() {
                    if !is_window_responsive_fast(self.child_hwnd, 50) {
                        return false;
                    }
                    let _ = ShowWindow(self.child_hwnd, SW_HIDE);
                    if IsWindowVisible(self.child_hwnd).as_bool() {
                        return false;
                    }
                }
            }
        }
        if self.child_pid != 0 && suspend_process_tree_filtered(self.child_pid, self.uses_shared_child_wv2) {
            self.is_sleeping = true;
            self.has_active_audio = false;
            self.native_fullscreen = false;
            self.native_fs_entered_zoomed = false;
            self.native_fs_by_hotkey = false;
            return true;
        }
        false
    }

    /// Clears sleeping/idle markers for an active WebView2 tab right before an unborrowed COM `Resume()` call.
    pub fn mark_web_woken_active(&mut self) {
        self.is_sleeping = false;
        self.inactive_since = None;
    }

    pub fn wake_now(&mut self) {
        if self.is_web() {
            if let Some(ref slot) = self.web_slot {
                let was = {
                    let b = slot.borrow();
                    self.is_sleeping || b.is_suspended() || b.is_suspend_pending()
                };
                WebTabSlot::resume_rc(slot);
                if was {
                    self.is_sleeping = false;
                    self.inactive_since = if self.is_active { None } else { Some(Instant::now()) };
                }
            } else {
                self.is_sleeping = false;
            }
            return;
        }
        if !self.is_sleeping {
            return;
        }
        if self.child_pid != 0 {
            resume_process_tree_filtered(self.child_pid, self.uses_shared_child_wv2);
            restore_pid_normal_fast(self.child_pid);
        }
        self.is_sleeping = false;
        // Guarantee woken child is never stuck WS_DISABLED if a modal closed while it was suspended
        if !self.child_hwnd.0.is_null() && is_window_responsive_fast(self.child_hwnd, 50) {
            unsafe {
                let _ = EnableWindow(self.child_hwnd, true);
            }
        }
        self.inactive_since = if self.is_active { None } else { Some(Instant::now()) };
        // Re-apply up-to-date EcoQoS / Job CPU cap policy immediately after waking (including background wake from tab menu!)
        self.apply_efficiency_for_state(!self.is_active);
    }

    pub fn toggle_mute(&mut self, exclude_shared_wv2: bool, exclusive_wv2_pids: &[u32]) -> bool {
        let target = !self.is_audio_muted;
        self.set_muted(target, exclude_shared_wv2, exclusive_wv2_pids)
    }

    pub fn set_muted(
        &mut self,
        mute: bool,
        exclude_shared_wv2: bool,
        exclusive_wv2_pids: &[u32],
    ) -> bool {
        if self.state != TabState::Embedded {
            return false;
        }
        let ok = if self.is_web() {
            self.web_slot
                .as_ref()
                .map(|s| WebTabSlot::set_muted_rc(s, mute))
                .unwrap_or(false)
        } else if self.child_pid != 0 {
            if self.uses_shared_child_wv2 {
                let extra = if exclude_shared_wv2 { &[][..] } else { exclusive_wv2_pids };
                audio::set_process_tree_mute(self.child_pid, mute, true, extra)
            } else {
                audio::set_process_tree_mute(self.child_pid, mute, false, &[])
            }
        } else {
            false
        };
        if ok {
            self.is_audio_muted = mute;
        }
        ok
    }

    pub fn is_audible_for_sleep(&self, shared_wv2_audio_active: bool) -> bool {
        (self.has_active_audio && !self.is_audio_muted)
            || (self.uses_shared_child_wv2 && shared_wv2_audio_active)
    }

    pub fn update_audio_and_sleep(
        &mut self,
        audio_snapshot: &HashMap<u32, AudioState>,
        proc_map: Option<&ProcessTreeMap>,
        refresh_native_audio: bool,
        allow_auto_sleep: bool,
        hub_visible: bool,
        shared_wv2_exclusive_pids: &[u32],
        shared_wv2_audio_active: bool,
        sleep_cfg: SleepGlobalConfig,
    ) -> (bool, bool) {
        let mut newly_started = false;
        if self.state != TabState::Embedded || self.is_sleeping {
            return (false, false);
        }
        let effectively_visible = self.is_active && hub_visible;
        let mut changed = false;
        let (playing, muted) = if self.is_web() {
            // Event-driven WebView2 state (pushed by DocumentTitleChanged / IsDocumentPlayingAudioChanged / IsMutedChanged -> 0 polling IPC!)
            if let Some(ref slot) = self.web_slot {
                let (last_title, p, m, msgr_unread) = {
                    let b = slot.borrow();
                    (
                        b.last_title.clone(),
                        b.is_playing_audio,
                        b.is_muted,
                        b.messenger_unread_override.load(Ordering::Relaxed),
                    )
                };
                if !last_title.is_empty() && last_title != self.live_title {
                    self.live_title = last_title;
                    if msgr_unread < 0 {
                        self.refresh_unread_from_title();
                    }
                    changed = true;
                }
                if msgr_unread >= 0 {
                    let cnt = msgr_unread as u32;
                    let dot = cnt > 0;
                    if self.unread_count != cnt || self.has_unread_dot != dot {
                        self.unread_count = cnt;
                        self.has_unread_dot = dot;
                        changed = true;
                    }
                }
                (p, m)
            } else {
                (false, false)
            }
        } else if !refresh_native_audio {
            // Preserve live native mute/audio state during health ticks so stale cached_audio_snap never reverts a fresh Mute/Unmute click!
            (self.has_active_audio, self.is_audio_muted)
        } else if self.child_pid != 0 {
            if let Some(pm) = proc_map {
                let st = if self.uses_shared_child_wv2 {
                    audio::get_tree_audio_state_with_map(
                        self.child_pid,
                        audio_snapshot,
                        pm,
                        true,
                        shared_wv2_exclusive_pids,
                    )
                } else {
                    audio::get_tree_audio_state_with_map(
                        self.child_pid,
                        audio_snapshot,
                        pm,
                        false,
                        &[],
                    )
                };
                (st.is_active, st.has_session && st.is_muted)
            } else {
                (false, false)
            }
        } else {
            (false, false)
        };

        if playing && !self.has_active_audio && !muted {
            newly_started = true;
        }
        if playing != self.has_active_audio || muted != self.is_audio_muted {
            self.has_active_audio = playing;
            self.is_audio_muted = muted;
            if !effectively_visible {
                self.apply_efficiency_for_state(true);
            }
            changed = true;
        }

        // Smart global + per-app auto-sleep for hidden/inactive tabs (including active tab while Hub is minimized/in tray if enabled)
        if allow_auto_sleep && !effectively_visible && sleep_cfg.enabled && !self.app.is_sleep_exempt() {
            if self.is_active && !hub_visible && !sleep_cfg.when_hub_hidden {
                // Keep active tab warm while RustHub is minimized/in tray when user disabled hidden-Hub sleep
                self.inactive_since = Some(Instant::now());
            } else {
                let wait_mins = self.app.effective_sleep_minutes(sleep_cfg.default_minutes);
                let since = *self.inactive_since.get_or_insert_with(Instant::now);
                let audible = self.is_audible_for_sleep(shared_wv2_audio_active);
                let protect_media = self.app.should_protect_media(sleep_cfg.never_with_media);
                if protect_media && audible {
                    self.inactive_since = Some(Instant::now());
                } else if since.elapsed() >= Duration::from_secs((wait_mins as u64) * 60) {
                    if self.sleep_now_internal(!hub_visible, false, protect_media) {
                        changed = true;
                    }
                }
            }
        }
        (changed, newly_started)
    }

    pub fn sync_visibility_and_bounds(
        &mut self,
        content_client_rect: RECT,
        content_screen_rect: RECT,
        hub_visible: bool,
    ) {
        if self.is_web() {
            // Ensure active visible WebView2 tabs wake cleanly before computing visibility
            if self.is_active && hub_visible {
                self.wake_now();
            }
            let mut newly_embedded = false;
            let mut had_error = false;
            if let Some(slot) = self.web_slot.clone() {
                {
                    let mut b = slot.borrow_mut();
                    if let Some(ref err) = b.error {
                        self.state = TabState::Error;
                        self.status_message = err.clone();
                        self.is_sleeping = false;
                        self.has_active_audio = false;
                        self.is_audio_muted = false;
                        // Explicitly hide host_hwnd & controller so Direct2D Error/Retry UI and other tabs are NEVER obscured!
                        b.visible = false;
                        had_error = true;
                    } else {
                        self.is_sleeping = b.is_suspended();
                        if b.controller.is_some() {
                            if self.state != TabState::Embedded {
                                newly_embedded = true;
                            }
                            self.state = TabState::Embedded;
                            self.status_message.clear();
                        }
                        b.visible = self.is_active && hub_visible && !self.is_sleeping;
                        // Never shrink WebView2 bounds to 1x1 when Hub is minimized (prevents full DOM reflow & tile discard!)
                        if hub_visible
                            && (content_client_rect.right - content_client_rect.left) > 16
                            && (content_client_rect.bottom - content_client_rect.top) > 16
                        {
                            b.bounds = content_client_rect;
                        }
                    }
                }
                WebTabSlot::apply_bounds_and_visibility_rc(&slot);
                if had_error {
                    return;
                }
                // Restore NORMAL memory target immediately when activating a tab; defer LOW pressure
                // on background tabs to `WM_SYNC_PROCESS_EFFICIENCY` (15s idle or tray/minimize) so rapid
                // tab switching never stalls on synchronous V8 GC COM IPC!
                if !self.is_sleeping && self.is_active && hub_visible {
                    WebTabSlot::set_low_memory_rc(&slot, false);
                }
                // Only notify position changes for the actively visible, awake tab (eliminates WM_SIZE IPC flood on hidden/sleeping tabs!)
                if self.is_active && hub_visible && !self.is_sleeping {
                    WebTabSlot::notify_parent_moved_rc(&slot);
                }
            }
            // Track inactive timer when Hub minimizes/hides to tray so the active WebView2 tab can auto-sleep too!
            if self.is_active && hub_visible {
                self.inactive_since = None;
            } else if self.inactive_since.is_none() {
                self.inactive_since = Some(Instant::now());
            }
            if newly_embedded && !(self.is_active && hub_visible) && !hub_visible {
                self.apply_efficiency_for_state(true);
            }
            return;
        }

        if self.state != TabState::Embedded || !self.is_child_alive() {
            return;
        }
        let should_show = self.is_active && hub_visible;

        if should_show {
            self.inactive_since = None;
            self.wake_now();
            // Synchronously restore root PID NORMAL priority (< 0.05 ms) BEFORE sending ShowWindow/SetWindowPos
            // so waking native apps (Stream Tube / YT Music / Spotifast) never stall while throttled on EcoQoS!
            restore_pid_normal_fast(self.child_pid);
            if self.last_bg_efficiency != Some(false) {
                self.apply_efficiency_for_state(false);
            }
            // Recover docked custom-chrome apps that programmatically minimized/maximized themselves;
            // probe responsiveness AT MOST ONCE per tab switch and reuse for sync_native_bounds + ShowWindow!
            let responsive = is_window_responsive_fast(self.child_hwnd, 50);
            if responsive
                && unsafe {
                    IsIconic(self.child_hwnd).as_bool()
                        || (!self.native_fullscreen && IsZoomed(self.child_hwnd).as_bool())
                }
            {
                unsafe {
                    let _ = ShowWindow(self.child_hwnd, SW_RESTORE);
                }
                self.last_synced_x = i32::MIN;
                self.last_enforced_target = None;
            }
            self.sync_native_bounds(content_screen_rect, false, false, Some(responsive));
            if self.last_native_visible != Some(true)
                || unsafe { !IsWindowVisible(self.child_hwnd).as_bool() }
            {
                self.last_native_visible = Some(true);
                self.native_hide_confirmed = false;
                unsafe {
                    // Synchronous ShowWindow when responsive (< 50 ms probe) guarantees WS_VISIBLE before focus,
                    // falling back to ShowWindowAsync if the child is momentarily busy/GPU-stalled!
                    if responsive {
                        let _ = ShowWindow(self.child_hwnd, SW_SHOWNOACTIVATE);
                    } else {
                        let _ = ShowWindowAsync(self.child_hwnd, SW_SHOWNOACTIVATE);
                    }
                }
            }
        } else {
            self.last_synced_x = i32::MIN;
            self.last_synced_y = i32::MIN;
            if self.inactive_since.is_none() {
                self.inactive_since = Some(Instant::now());
            }
            // Apply immediate EcoQoS + Working Set trim when Hub minimizes/hides to tray;
            // on normal in-Hub tab switches (`hub_visible == true`), defer to TIMER_WEB_EFF (15s idle)
            // so switching back and forth between Stream Tube and WebView2 tabs stays instantaneous!
            if !hub_visible && !self.is_sleeping && self.last_bg_efficiency != Some(true) {
                self.apply_efficiency_for_state(true);
            }
            // Hide responsive native children synchronously (capped at 50 ms via WM_NULL probe) so rapid tab switches
            // never block RustHub for 5,000 ms on a busy child AND never hit SW_HIDE/SW_SHOW queue inversion!
            if !self.is_sleeping {
                let vis_now = unsafe { IsWindowVisible(self.child_hwnd).as_bool() };
                if self.last_native_visible != Some(false) || vis_now {
                    self.last_native_visible = Some(false);
                    if vis_now {
                        unsafe {
                            if is_window_responsive_fast(self.child_hwnd, 50) {
                                let _ = ShowWindow(self.child_hwnd, SW_HIDE);
                                self.native_hide_confirmed = !IsWindowVisible(self.child_hwnd).as_bool();
                            } else {
                                self.native_hide_confirmed = false;
                                let _ = ShowWindowAsync(self.child_hwnd, SW_HIDE);
                            }
                        }
                    } else {
                        self.native_hide_confirmed = true;
                    }
                } else {
                    self.native_hide_confirmed = true;
                }
            }
        }
    }

    /// Pre-commit lockstep sync during `WM_WINDOWPOSCHANGING`:
    /// - Native owned children move synchronously before DWM commits Hub's move (0-frame lag).
    /// - WebView2 `WS_CHILD` moves automatically with Hub in DWM; skips `NotifyParentWindowPositionChanged`
    ///   until post-commit `WM_WINDOWPOSCHANGED` and skips unchanged bounds/visibility IPC (0 calls on pure move!).
    pub fn sync_bounds_pre_commit(&mut self, content_client_rect: RECT, content_screen_rect: RECT) {
        if self.is_web() {
            if let Some(slot) = self.web_slot.clone() {
                slot.borrow_mut().bounds = content_client_rect;
                WebTabSlot::apply_bounds_and_visibility_rc(&slot);
            }
            return;
        }
        self.sync_native_bounds(content_screen_rect, false, true, None);
    }

    pub fn sync_bounds_only(&mut self, content_client_rect: RECT, content_screen_rect: RECT) {
        if self.is_web() {
            if let Some(slot) = self.web_slot.clone() {
                slot.borrow_mut().bounds = content_client_rect;
                WebTabSlot::apply_bounds_and_visibility_rc(&slot);
                WebTabSlot::notify_parent_moved_rc(&slot);
            }
            return;
        }
        self.sync_native_bounds(content_screen_rect, false, false, None);
    }

    fn scaled_crop_px(&self, dip: i32, content_screen_rect: RECT) -> i32 {
        if dip <= 0 {
            return 0;
        }
        // Derive DPI strictly from the destination monitor of `content_screen_rect` (PerMonitorV2 physical coords)
        // so mixed-DPI drags and DPI-unaware/System-DPI-aware children always crop accurately on the first frame!
        let cx = content_screen_rect.left + (content_screen_rect.right - content_screen_rect.left) / 2;
        let cy = content_screen_rect.top + (content_screen_rect.bottom - content_screen_rect.top) / 2;
        let scale = if (content_screen_rect.right - content_screen_rect.left) > 1
            && (content_screen_rect.bottom - content_screen_rect.top) > 1
        {
            crate::sys::monitor_dpi_scale_for_point(cx, cy)
        } else if !self.owner_hwnd.0.is_null() {
            window_dpi_scale(self.owner_hwnd)
        } else {
            1.0
        };
        ((dip as f32) * scale).round() as i32
    }

    fn compute_target_screen_rect(&self, content_screen_rect: RECT) -> RECT {
        let crop = self.scaled_crop_px(self.app.top_crop_px.max(0), content_screen_rect);
        RECT {
            left: content_screen_rect.left,
            top: content_screen_rect.top - crop,
            right: content_screen_rect.right.max(content_screen_rect.left + 1),
            bottom: content_screen_rect.bottom.max(content_screen_rect.top + 1),
        }
    }

    fn apply_top_crop_region(&mut self, w: i32, h: i32, crop: i32) {
        if !self.is_child_alive() {
            return;
        }
        if crop <= 0 {
            if self.has_crop_rgn {
                self.has_crop_rgn = false;
                self.last_crop_w = 0;
                self.last_crop_h = 0;
                self.last_crop_px = 0;
                unsafe {
                    let _ = SetWindowRgn(
                        self.child_hwnd,
                        windows::Win32::Graphics::Gdi::HRGN::default(),
                        true,
                    );
                }
            }
            return;
        }
        if self.has_crop_rgn && self.last_crop_w == w && self.last_crop_h == h && self.last_crop_px == crop {
            return;
        }
        unsafe {
            let rgn = CreateRectRgn(0, crop, w, h);
            if !rgn.0.is_null() {
                if SetWindowRgn(self.child_hwnd, rgn, true) != 0 {
                    self.has_crop_rgn = true;
                    self.last_crop_w = w;
                    self.last_crop_h = h;
                    self.last_crop_px = crop;
                } else {
                    let _ = DeleteObject(rgn);
                }
            }
        }
    }

    fn crop_region_needs_apply(&self, w: i32, h: i32, crop: i32) -> bool {
        if crop > 0 {
            !self.has_crop_rgn
                || self.last_crop_w != w
                || self.last_crop_h != h
                || self.last_crop_px != crop
        } else {
            self.has_crop_rgn
        }
    }

    fn rect_covers_monitor(mon: RECT, r: RECT) -> bool {
        let mw = (mon.right - mon.left).max(1);
        let mh = (mon.bottom - mon.top).max(1);
        r.left <= mon.left + 8
            && r.top <= mon.top + 8
            && (r.right - r.left) >= mw - 8
            && (r.bottom - r.top) >= mh - 8
    }

    fn is_rect_monitor_fullscreen(hwnd: HWND, r: RECT) -> bool {
        Self::rect_covers_monitor(monitor_full_rect_for_window(hwnd), r)
    }

    pub fn set_native_fullscreen_hotkey(&mut self, enable: bool, content_screen_rect: RECT) {
        if self.is_web() || self.state != TabState::Embedded || !self.is_child_alive() {
            self.native_fullscreen = false;
            self.native_fs_entered_zoomed = false;
            self.native_fs_by_hotkey = false;
            return;
        }
        if enable {
            self.native_fullscreen = true;
            self.native_fs_by_hotkey = true;
            self.native_fs_entered_zoomed = false;
            self.last_synced_x = i32::MIN;
            self.last_enforced_target = None;
            self.sync_native_bounds(content_screen_rect, true, false, None);
        } else if self.native_fullscreen {
            self.native_fullscreen = false;
            self.native_fs_by_hotkey = false;
            let was_zoomed = self.native_fs_entered_zoomed;
            self.native_fs_entered_zoomed = false;
            self.last_synced_x = i32::MIN;
            self.last_enforced_target = None;
            unsafe {
                if (was_zoomed || IsZoomed(self.child_hwnd).as_bool())
                    && is_window_responsive_fast(self.child_hwnd, 50)
                {
                    let _ = ShowWindow(self.child_hwnd, SW_RESTORE);
                }
            }
            self.sync_native_bounds(content_screen_rect, true, false, None);
        }
    }

    fn sync_native_bounds(
        &mut self,
        content_screen_rect: RECT,
        force: bool,
        pre_commit: bool,
        known_responsive: Option<bool>,
    ) {
        if self.state != TabState::Embedded || !self.is_child_alive() || self.is_sleeping {
            return;
        }
        let (r, crop) = if self.native_fullscreen {
            (monitor_full_rect_for_window(self.child_hwnd), 0)
        } else {
            let crop = self.scaled_crop_px(self.app.top_crop_px.max(0), content_screen_rect);
            let r = RECT {
                left: content_screen_rect.left,
                top: content_screen_rect.top - crop,
                right: content_screen_rect.right.max(content_screen_rect.left + 1),
                bottom: content_screen_rect.bottom.max(content_screen_rect.top + 1),
            };
            (r, crop)
        };
        let w = r.right - r.left;
        let h = r.bottom - r.top;
        if w <= 1 || h <= 1 {
            return;
        }
        let crop_stale = self.crop_region_needs_apply(w, h, crop);
        let same_size = !force && self.last_synced_w == w && self.last_synced_h == h && !crop_stale;
        if same_size && self.last_synced_x == r.left && self.last_synced_y == r.top && !self.native_fullscreen {
            return;
        }
        unsafe {
            let hung = if let Some(resp) = known_responsive {
                !resp
            } else if pre_commit {
                IsHungAppWindow(self.child_hwnd).as_bool()
            } else {
                !is_window_responsive_fast(self.child_hwnd, 50)
            };
            // Never call synchronous SetWindowRgn on a hung/busy child window (would stall RustHub UI thread!)
            if !hung {
                self.apply_top_crop_region(w, h, crop);
            }
            let (insert_after, mut flags) = if self.native_fullscreen {
                (HWND_TOP, SWP_NOACTIVATE)
            } else {
                (HWND::default(), SWP_NOZORDER | SWP_NOACTIVATE)
            };
            if same_size && !self.native_fullscreen {
                // Pure move without size change -> DWM shifts existing surface instantaneously (0-frame lag!)
                flags |= SWP_NOSIZE;
            }
            if hung {
                flags |= SWP_ASYNCWINDOWPOS;
            }
            let _ = SetWindowPos(self.child_hwnd, insert_after, r.left, r.top, w, h, flags);
            self.last_synced_x = r.left;
            self.last_synced_y = r.top;
            // Only lock last_synced_w/h if the crop HRGN is actually up-to-date so a brief 50ms stall
            // never leaves SetWindowRgn permanently clipped to stale dimensions!
            if !hung || !crop_stale {
                self.last_synced_w = w;
                self.last_synced_h = h;
            }
        }
    }

    pub fn focus_child(&mut self, hub_visible: bool) {
        if !self.is_active || !hub_visible {
            return;
        }
        self.wake_now();
        if self.is_web() {
            if let Some(ref slot) = self.web_slot {
                WebTabSlot::focus_rc(slot);
            }
            return;
        }
        if self.is_child_alive() {
            restore_pid_normal_fast(self.child_pid);
            if unsafe { !IsHungAppWindow(self.child_hwnd).as_bool() } {
                unsafe {
                    let _ = SetForegroundWindow(self.child_hwnd);
                }
            }
        }
    }

    pub fn detach(&mut self, show_window: bool) {
        if self.is_web() {
            return;
        }
        // Only embedded live native windows can be detached (never mark Idle/Error/Launching tabs as Detached!)
        if self.state != TabState::Embedded || !self.is_child_alive() {
            return;
        }
        self.self_restart_until = None;
        self.launch_gen.fetch_add(1, Ordering::SeqCst);
        // Resume sleeping process directly (NEVER call wake_now() which spawns apply_efficiency_for_state(true)!)
        if self.is_sleeping {
            if self.child_pid != 0 {
                resume_process_tree_filtered(self.child_pid, self.uses_shared_child_wv2);
            }
            self.is_sleeping = false;
            if !self.child_hwnd.0.is_null()
                && unsafe { IsWindow(self.child_hwnd).as_bool() && !IsHungAppWindow(self.child_hwnd).as_bool() }
            {
                unsafe {
                    let _ = EnableWindow(self.child_hwnd, true);
                }
            }
        }
        // Cancel any in-flight background EcoQoS worker BEFORE restoring NORMAL priority!
        self.eff_gen.fetch_add(1, Ordering::SeqCst);
        // Drop per-tab Job Object -> Drop cleanly clears CPU cap AND KILL_ON_JOB_CLOSE so detached app survives exit!
        self.tab_cpu_job = None;
        if self.child_pid != 0 {
            set_process_tree_background_efficiency_filtered(
                self.child_pid,
                false,
                false,
                self.uses_shared_child_wv2,
                None,
                Some(&self.eff_lock),
            );
            if self.uses_shared_child_wv2 {
                crate::sys::apply_shared_child_wv2_efficiency(
                    &[self.child_pid],
                    0,
                    false,
                    None,
                    Some(&self.eff_lock),
                );
            }
        }
        let hwnd = self.child_hwnd;
        self.child_hwnd = HWND::default();
        self.child_pid = 0;
        self.last_crop_w = 0;
        self.last_crop_h = 0;
        self.last_crop_px = 0;
        self.has_crop_rgn = false;
        self.last_synced_x = i32::MIN;
        self.last_synced_y = i32::MIN;
        self.last_synced_w = 0;
        self.last_synced_h = 0;
        self.last_native_visible = None;
        self.native_hide_confirmed = false;
        self.last_bg_efficiency = None;
        self.last_enforced_target = None;
        self.native_fullscreen = false;
        self.native_fs_entered_zoomed = false;
        self.native_fs_by_hotkey = false;
        self.pending_spawned_pid.store(0, Ordering::SeqCst);
        self.has_active_audio = false;
        self.is_audio_muted = false;
        self.unread_count = 0;
        self.has_unread_dot = false;
        self.live_title = self.app.name.clone();

        unsafe {
            if !hwnd.0.is_null() && IsWindow(hwnd).as_bool() {
                let hung = !is_window_responsive_fast(hwnd, 50);
                if !hung {
                    let _ = EnableWindow(hwnd, true);
                    let _ = ShowWindow(hwnd, SW_HIDE);
                } else {
                    let _ = ShowWindowAsync(hwnd, SW_HIDE);
                }
                set_window_long(hwnd, GWLP_HWNDPARENT, 0);
                set_window_aumid(hwnd, None);
                if !hung {
                    let _ = SetWindowRgn(hwnd, windows::Win32::Graphics::Gdi::HRGN::default(), true);
                }
                set_dwm_corner_pref(hwnd, DWMWCP_DEFAULT);
                if self.has_saved_styles {
                    let restored_style = if show_window {
                        self.orig_style
                    } else {
                        self.orig_style & !(WS_VISIBLE.0 as isize)
                    };
                    set_window_long(hwnd, GWL_STYLE, restored_style);
                    set_window_long(hwnd, GWL_EXSTYLE, self.orig_exstyle);
                }
                let ow = self.orig_rect.right - self.orig_rect.left;
                let oh = self.orig_rect.bottom - self.orig_rect.top;
                let raw_rect = RECT {
                    left: if self.orig_rect.left > -10000 { self.orig_rect.left } else { 120 },
                    top: if self.orig_rect.top > -10000 { self.orig_rect.top } else { 80 },
                    right: (if self.orig_rect.left > -10000 { self.orig_rect.left } else { 120 })
                        + if ow > 300 { ow } else { 1200 },
                    bottom: (if self.orig_rect.top > -10000 { self.orig_rect.top } else { 80 })
                        + if oh > 300 { oh } else { 780 },
                };
                // Clamp detached window into a visible monitor's work area if its original secondary monitor was disconnected!
                let safe_rect = if rect_visible_on_any_monitor(raw_rect) {
                    raw_rect
                } else {
                    clamp_window_rect_to_work_area(raw_rect, 480, 360)
                };
                let (x, y, w, h) = (
                    safe_rect.left,
                    safe_rect.top,
                    (safe_rect.right - safe_rect.left).max(300),
                    (safe_rect.bottom - safe_rect.top).max(240),
                );
                let mut flags = SWP_FRAMECHANGED
                    | if show_window {
                        SWP_SHOWWINDOW
                    } else {
                        SWP_NOACTIVATE
                    };
                if hung {
                    flags |= SWP_ASYNCWINDOWPOS;
                }
                let _ = SetWindowPos(hwnd, HWND_NOTOPMOST, x, y, w, h, flags);
                if show_window {
                    let show_cmd = if self.was_zoomed {
                        SW_SHOWMAXIMIZED
                    } else {
                        SW_SHOWNORMAL
                    };
                    if hung {
                        let _ = ShowWindowAsync(hwnd, show_cmd);
                    } else {
                        let _ = ShowWindow(hwnd, show_cmd);
                        let _ = SetForegroundWindow(hwnd);
                    }
                }
            }
        }
        self.has_saved_styles = false;
        self.state = TabState::Detached;
        self.status_message.clear();
    }

    pub fn close_child(&mut self, immediate_kill: bool) {
        self.launch_gen.fetch_add(1, Ordering::SeqCst);
        if self.is_web() {
            if let Some(slot) = self.web_slot.take() {
                WebTabSlot::close_rc(&slot);
            }
            self.state = TabState::Idle;
            self.is_sleeping = false;
            self.has_active_audio = false;
            self.is_audio_muted = false;
            self.unread_count = 0;
            self.has_unread_dot = false;
            self.live_title = self.app.name.clone();
            return;
        }
        // If the user explicitly detached this window to standalone mode, NEVER kill it when closing the tab or quitting!
        if self.state == TabState::Detached {
            self.tab_cpu_job = None;
            self.child_hwnd = HWND::default();
            self.child_pid = 0;
            self.is_sleeping = false;
            self.has_active_audio = false;
            self.is_audio_muted = false;
            self.has_saved_styles = false;
            self.has_crop_rgn = false;
            self.unread_count = 0;
            self.has_unread_dot = false;
            self.live_title = self.app.name.clone();
            self.state = TabState::Idle;
            return;
        }

        self.tab_cpu_job = None;

        let was_sleeping = self.is_sleeping;
        let exclude_wv2 =
            self.uses_shared_child_wv2 || self.pending_exclude_wv2.load(Ordering::SeqCst);
        let hwnd = self.child_hwnd;
        let mut pid = self.child_pid;
        let pending_pid = self.pending_spawned_pid.swap(0, Ordering::SeqCst);
        if pid == 0 && pending_pid != 0 {
            pid = pending_pid;
        }
        // Snapshot any shared ChildSharedWebView2 browser root parented under this exiting app
        // so surviving sibling apps can still restore NORMAL priority / trim it cleanly!
        if exclude_wv2 && pid != 0 {
            crate::sys::register_shared_child_wv2_roots(pid);
        }

        self.child_hwnd = HWND::default();
        self.child_pid = 0;
        self.last_native_visible = None;
        self.is_sleeping = false;
        self.has_active_audio = false;
        self.is_audio_muted = false;
        self.unread_count = 0;
        self.has_unread_dot = false;
        self.live_title = self.app.name.clone();
        self.last_crop_w = 0;
        self.last_crop_h = 0;
        self.last_crop_px = 0;
        self.last_synced_x = i32::MIN;
        self.last_synced_y = i32::MIN;
        self.last_synced_w = 0;
        self.last_synced_h = 0;
        self.last_native_visible = None;
        self.native_hide_confirmed = false;
        self.last_bg_efficiency = None;
        self.last_enforced_target = None;
        self.native_fullscreen = false;
        self.native_fs_entered_zoomed = false;
        self.native_fs_by_hotkey = false;
        self.pending_spawned_pid.store(0, Ordering::SeqCst);
        self.pending_exclude_wv2.store(false, Ordering::SeqCst);
        self.self_restart_until = None;

        if immediate_kill {
            // CRITICAL: Never invoke synchronous cross-process HWND APIs (ShowWindow/SetWindowRgn) on
            // a kernel-suspended (`NtSuspendProcess`) or exiting child process — that permanently deadlocks!
            if pid == 0 && !hwnd.0.is_null() && unsafe { IsWindow(hwnd).as_bool() } {
                pid = get_window_pid(hwnd);
            }
            self.has_saved_styles = false;
            self.has_crop_rgn = false;
            self.state = TabState::Idle;
            if pid != 0 {
                kill_process_tree_filtered(pid, exclude_wv2);
                refresh_notification_area();
            }
            return;
        }

        if was_sleeping && pid != 0 {
            resume_process_tree_filtered(pid, exclude_wv2);
        }
        unsafe {
            if !hwnd.0.is_null() && IsWindow(hwnd).as_bool() {
                if pid == 0 {
                    pid = get_window_pid(hwnd);
                }
                if !was_sleeping && is_window_responsive_fast(hwnd, 50) {
                    // Hide synchronously BEFORE clearing GW_OWNER so Windows cleanly returns foreground
                    // to `owner_hwnd` and `GetForegroundWindow()` never lingers on an unowned closing child!
                    let _ = ShowWindow(hwnd, SW_HIDE);
                    set_window_long(hwnd, GWLP_HWNDPARENT, 0);
                    let _ = SetWindowRgn(hwnd, windows::Win32::Graphics::Gdi::HRGN::default(), true);
                    set_dwm_corner_pref(hwnd, DWMWCP_DEFAULT);
                    if self.has_saved_styles {
                        // Strip WS_VISIBLE so hidden closing child never flashes back on screen during graceful WM_CLOSE!
                        set_window_long(hwnd, GWL_STYLE, self.orig_style & !(WS_VISIBLE.0 as isize));
                        set_window_long(hwnd, GWL_EXSTYLE, self.orig_exstyle);
                    }
                } else {
                    let _ = ShowWindowAsync(hwnd, SW_HIDE);
                }
                let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
        self.self_restart_until = None;
        self.has_saved_styles = false;
        self.has_crop_rgn = false;
        self.state = TabState::Idle;

        // Only terminate the process actually owned/attached by this tab (`pid != 0`);
        // NEVER kill unrelated standalone processes by exe name!
        if pid == 0 {
            return;
        }
        let cancel_flag = register_pending_close_pid(pid);
        std::thread::spawn(move || {
            let exited = wait_pid_exit(pid, 1100);
            if !exited && !cancel_flag.load(Ordering::SeqCst) {
                kill_process_tree_filtered(pid, exclude_wv2);
            }
            unregister_pending_close_pid(pid, &cancel_flag);
            refresh_notification_area();
        });
    }

    /// Sends graceful `WM_CLOSE` to a responsive docked native app during clean Hub exit so it can flush
    /// settings/auth/databases, returning `Some((pid, exclude_wv2))` for the parallel shutdown wait.
    /// Kernel-suspended or hung apps are terminated immediately to prevent exit deadlocks.
    pub fn begin_graceful_shutdown(&mut self) -> Option<(u32, bool)> {
        self.self_restart_until = None;
        self.launch_gen.fetch_add(1, Ordering::SeqCst);
        if self.is_web() {
            self.close_child(true);
            return None;
        }
        if self.state == TabState::Detached {
            self.clear_native_runtime_state();
            return None;
        }
        self.tab_cpu_job = None;

        let was_sleeping = self.is_sleeping;
        let exclude_wv2 =
            self.uses_shared_child_wv2 || self.pending_exclude_wv2.load(Ordering::SeqCst);
        let hwnd = self.child_hwnd;
        let mut pid = self.child_pid;
        let pending_pid = self.pending_spawned_pid.swap(0, Ordering::SeqCst);
        if pid == 0 && pending_pid != 0 {
            pid = pending_pid;
        }
        // Snapshot any shared ChildSharedWebView2 browser root parented under this exiting app
        // so surviving sibling apps can still restore NORMAL priority / trim it cleanly!
        if exclude_wv2 && pid != 0 {
            crate::sys::register_shared_child_wv2_roots(pid);
        }
        let had_styles = self.has_saved_styles;
        let orig_style = self.orig_style;
        let orig_exstyle = self.orig_exstyle;

        self.child_hwnd = HWND::default();
        self.child_pid = 0;
        self.last_native_visible = None;
        self.is_sleeping = false;
        self.has_active_audio = false;
        self.is_audio_muted = false;
        self.has_saved_styles = false;
        self.has_crop_rgn = false;
        self.last_crop_w = 0;
        self.last_crop_h = 0;
        self.last_crop_px = 0;
        self.last_synced_x = i32::MIN;
        self.last_synced_y = i32::MIN;
        self.last_synced_w = 0;
        self.last_synced_h = 0;
        self.last_native_visible = None;
        self.native_hide_confirmed = false;
        self.last_bg_efficiency = None;
        self.last_enforced_target = None;
        self.native_fullscreen = false;
        self.native_fs_entered_zoomed = false;
        self.native_fs_by_hotkey = false;
        self.pending_spawned_pid.store(0, Ordering::SeqCst);
        self.pending_exclude_wv2.store(false, Ordering::SeqCst);
        self.state = TabState::Idle;

        let hwnd_valid = !hwnd.0.is_null() && unsafe { IsWindow(hwnd).as_bool() };
        if pid == 0 && hwnd_valid {
            pid = get_window_pid(hwnd);
        }
        if pid == 0 {
            return None;
        }
        if !hwnd_valid {
            kill_process_tree_filtered(pid, exclude_wv2);
            return None;
        }
        if was_sleeping {
            // Resume sleeping native app and post async WM_CLOSE so it can flush settings/DB cleanly within
            // teardown()'s bounded 900ms parallel deadline (no synchronous cross-process SetWindowLong/SetWindowRgn stalls!).
            resume_process_tree_filtered(pid, exclude_wv2);
            unsafe {
                let _ = ShowWindowAsync(hwnd, SW_HIDE);
                let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            return Some((pid, exclude_wv2));
        }
        if unsafe { IsHungAppWindow(hwnd).as_bool() } {
            kill_process_tree_filtered(pid, exclude_wv2);
            return None;
        }
        unsafe {
            let _ = ShowWindowAsync(hwnd, SW_HIDE);
            set_window_long(hwnd, GWLP_HWNDPARENT, 0);
            let _ = SetWindowRgn(hwnd, windows::Win32::Graphics::Gdi::HRGN::default(), true);
            set_dwm_corner_pref(hwnd, DWMWCP_DEFAULT);
            if had_styles {
                set_window_long(hwnd, GWL_STYLE, orig_style & !(WS_VISIBLE.0 as isize));
                set_window_long(hwnd, GWL_EXSTYLE, orig_exstyle);
            }
            let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        Some((pid, exclude_wv2))
    }

    fn clear_native_runtime_state(&mut self) {
        self.eff_gen.fetch_add(1, Ordering::SeqCst);
        if self.child_pid != 0 {
            set_process_tree_background_efficiency_filtered(
                self.child_pid,
                false,
                false,
                self.uses_shared_child_wv2,
                None,
                Some(&self.eff_lock),
            );
            if self.uses_shared_child_wv2 {
                crate::sys::apply_shared_child_wv2_efficiency(
                    &[self.child_pid],
                    0,
                    false,
                    None,
                    Some(&self.eff_lock),
                );
            }
        }
        // Dropping tab_cpu_job clears both the 15% CPU cap AND KILL_ON_JOB_CLOSE cleanly
        self.tab_cpu_job = None;
        self.child_hwnd = HWND::default();
        self.child_pid = 0;
        self.is_sleeping = false;
        self.has_active_audio = false;
        self.is_audio_muted = false;
        self.has_saved_styles = false;
        self.has_crop_rgn = false;
        self.last_crop_w = 0;
        self.last_crop_h = 0;
        self.last_crop_px = 0;
        self.last_synced_x = i32::MIN;
        self.last_synced_y = i32::MIN;
        self.last_synced_w = 0;
        self.last_synced_h = 0;
        self.last_native_visible = None;
        self.native_hide_confirmed = false;
        self.last_bg_efficiency = None;
        self.last_enforced_target = None;
        self.native_fullscreen = false;
        self.native_fs_entered_zoomed = false;
        self.native_fs_by_hotkey = false;
        self.pending_spawned_pid.store(0, Ordering::SeqCst);
        self.state = TabState::Idle;
        self.unread_count = 0;
        self.has_unread_dot = false;
        self.live_title = self.app.name.clone();
    }

    pub fn poll_health(&mut self, content_screen_rect: RECT, hub_visible: bool) -> bool {
        if self.is_web() {
            if let Some(slot) = self.web_slot.clone() {
                let mut need_hide = false;
                let mut changed = false;
                {
                    let mut b = slot.borrow_mut();
                    if let Some(ref err) = b.error {
                        if self.state != TabState::Error
                            || self.is_sleeping
                            || self.has_active_audio
                            || self.is_audio_muted
                        {
                            self.state = TabState::Error;
                            self.status_message = err.clone();
                            self.is_sleeping = false;
                            self.has_active_audio = false;
                            self.is_audio_muted = false;
                            b.visible = false;
                            need_hide = true;
                            changed = true;
                        }
                    } else {
                        let real_sleep = b.is_suspended();
                        if real_sleep != self.is_sleeping {
                            self.is_sleeping = real_sleep;
                            if real_sleep {
                                self.has_active_audio = false;
                            }
                            changed = true;
                        } else if b.controller.is_some() && self.state == TabState::Launching {
                            self.state = TabState::Embedded;
                            self.status_message.clear();
                            changed = true;
                        }
                    }
                }
                if need_hide {
                    WebTabSlot::apply_bounds_and_visibility_rc(&slot);
                }
                return changed;
            }
            return false;
        }

        if self.state != TabState::Embedded {
            // If an embedded native app recently exited on its own (e.g. Stream Tube / ytm-rs built-in self-updater
            // replacing & relaunching its .exe), seamlessly re-dock its newly launched window within 20 seconds!
            if self.state == TabState::Idle {
                if let Some(until) = self.self_restart_until {
                    if Instant::now() < until {
                        let exe = self.app.resolved_executable_path();
                        if !exe.is_empty() && Path::new(&exe).is_file() {
                            if let Some(new_hwnd) = find_main_window_by_exe(&exe, self.owner_hwnd) {
                                self.self_restart_until = None;
                                self.attach_native_window(
                                    new_hwnd,
                                    self.owner_hwnd,
                                    RECT::default(),
                                    content_screen_rect,
                                    hub_visible,
                                );
                                return true;
                            }
                        }
                    } else {
                        self.self_restart_until = None;
                    }
                }
            }
            return false;
        }
        if !self.is_child_alive() {
            self.clear_native_runtime_state();
            if !self.app.resolved_executable_path().is_empty() {
                self.self_restart_until = Some(Instant::now() + Duration::from_secs(20));
            }
            return true;
        }

        if !self.owner_hwnd.0.is_null() {
            let cur_owner = unsafe { GetWindow(self.child_hwnd, GW_OWNER) }.ok();
            if cur_owner != Some(self.owner_hwnd) {
                if self.is_child_alive() {
                    // Restore normal caption/taskbar styles cleanly instead of stranding a borderless WS_EX_TOOLWINDOW!
                    self.detach(true);
                } else {
                    self.clear_native_runtime_state();
                }
                return true;
            }
        }

        if self.is_active && hub_visible && !self.is_sleeping {
            // Short-circuit steady-state Win32 flag checks BEFORE probing with SendMessageTimeoutW
            // (0 cross-process IPC in 99.9% of 1.6s health ticks!).
            let need_show = unsafe { !IsWindowVisible(self.child_hwnd).as_bool() };
            let iconic = unsafe { IsIconic(self.child_hwnd).as_bool() };
            let zoomed = unsafe { IsZoomed(self.child_hwnd).as_bool() };
            let mut probed_resp: Option<bool> = None;
            if need_show {
                let resp = is_window_responsive_fast(self.child_hwnd, 50);
                probed_resp = Some(resp);
                if resp {
                    unsafe {
                        let _ = ShowWindow(self.child_hwnd, SW_SHOWNOACTIVATE);
                    }
                    self.last_native_visible = Some(true);
                    self.native_hide_confirmed = false;
                }
            }
            if iconic {
                let resp = *probed_resp.get_or_insert_with(|| is_window_responsive_fast(self.child_hwnd, 50));
                if resp {
                    self.native_fullscreen = false;
                    self.native_fs_entered_zoomed = false;
                    self.native_fs_by_hotkey = false;
                    unsafe {
                        let _ = ShowWindow(self.child_hwnd, SW_RESTORE);
                    }
                    self.last_synced_x = i32::MIN;
                    self.last_enforced_target = None;
                    self.sync_native_bounds(content_screen_rect, true, false, Some(true));
                }
            } else {
                let mut cur = RECT::default();
                if unsafe { GetWindowRect(self.child_hwnd, &mut cur) }.is_ok() {
                    let covers_mon = Self::is_rect_monitor_fullscreen(self.child_hwnd, cur);
                    if !self.native_fullscreen {
                        if zoomed || covers_mon {
                            // Native video app (e.g. Stream Tube / player) entered fullscreen itself:
                            // release crop region & allow unobstructed monitor-wide fullscreen at HWND_TOP!
                            self.native_fullscreen = true;
                            self.native_fs_entered_zoomed = zoomed;
                            self.native_fs_by_hotkey = false;
                            self.last_synced_x = i32::MIN;
                            self.last_enforced_target = None;
                            self.sync_native_bounds(content_screen_rect, true, false, probed_resp);
                        } else {
                            let target = self.compute_target_screen_rect(content_screen_rect);
                            let pos_drifted = cur.left != target.left || cur.top != target.top;
                            let tw = target.right - target.left;
                            let th = target.bottom - target.top;
                            let size_drifted = (cur.right - cur.left) != tw || (cur.bottom - cur.top) != th;
                            let crop = self.scaled_crop_px(self.app.top_crop_px.max(0), content_screen_rect);
                            let crop_stale = self.crop_region_needs_apply(tw, th, crop);
                            // If an app's WM_GETMINMAXINFO enforces a larger min size than Hub's viewport, do NOT spam SetWindowPos
                            // every 1.6s forever once we already enforced this exact target rect!
                            let already_enforced_same_target = self.last_enforced_target == Some(target);
                            if pos_drifted || crop_stale || (size_drifted && !already_enforced_same_target) {
                                self.last_enforced_target = Some(target);
                                self.sync_native_bounds(content_screen_rect, true, false, probed_resp);
                            }
                        }
                    } else if !self.native_fs_by_hotkey {
                        let still_fs = if self.native_fs_entered_zoomed {
                            zoomed
                        } else {
                            covers_mon
                        };
                        if !still_fs {
                            self.native_fullscreen = false;
                            self.native_fs_entered_zoomed = false;
                            self.last_synced_x = i32::MIN;
                            self.last_enforced_target = None;
                            self.sync_native_bounds(content_screen_rect, true, false, probed_resp);
                        } else {
                            let mon = monitor_full_rect_for_window(self.child_hwnd);
                            if self.has_crop_rgn || cur != mon {
                                self.sync_native_bounds(content_screen_rect, false, false, probed_resp);
                            }
                        }
                    } else {
                        let mon = monitor_full_rect_for_window(self.child_hwnd);
                        if self.has_crop_rgn || cur != mon {
                            self.sync_native_bounds(content_screen_rect, false, false, probed_resp);
                        }
                    }
                }
            }
        }

        if !self.is_sleeping && !self.native_fullscreen {
            // Re-assert WS_EX_TOOLWINDOW (and strip WS_EX_APPWINDOW) if a child framework (winit/egui) ever resets its ex-style
            let cur_ex = get_window_exstyle(self.child_hwnd);
            if (cur_ex & (WS_EX_TOOLWINDOW.0 as isize)) == 0
                || (cur_ex & (WS_EX_APPWINDOW.0 as isize)) != 0
            {
                let fixed_ex = (cur_ex & !(WS_EX_APPWINDOW.0 as isize)) | (WS_EX_TOOLWINDOW.0 as isize);
                set_window_long(self.child_hwnd, GWL_EXSTYLE, fixed_ex);
                unsafe {
                    if !IsHungAppWindow(self.child_hwnd).as_bool() {
                        let _ = SetWindowPos(
                            self.child_hwnd,
                            HWND::default(),
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE
                                | SWP_NOSIZE
                                | SWP_NOZORDER
                                | SWP_NOACTIVATE
                                | SWP_FRAMECHANGED
                                | SWP_ASYNCWINDOWPOS,
                        );
                    }
                }
            }
            let title = get_window_title(self.child_hwnd);
            if !title.is_empty() && title != self.live_title {
                self.live_title = title;
                self.refresh_unread_from_title();
                return true;
            }
        }
        false
    }

    pub fn working_set_bytes(&self) -> u64 {
        if self.is_web() {
            return 0; // counted once at shared engine level to avoid double counting
        }
        if self.state == TabState::Embedded && self.child_pid != 0 {
            get_process_tree_working_set_bytes(self.child_pid)
        } else {
            0
        }
    }
}

fn post_launch_result(owner: HWND, msg: LaunchResultMsg) {
    let boxed = Box::new(msg);
    let ptr = Box::into_raw(boxed) as isize;
    unsafe {
        if PostMessageW(owner, WM_LAUNCH_RESULT, WPARAM(0), LPARAM(ptr)).is_err() {
            let _ = Box::from_raw(ptr as *mut LaunchResultMsg);
        }
    }
}

fn split_args(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for c in s.chars() {
        match c {
            '"' => in_quotes = !in_quotes,
            ' ' | '\t' if !in_quotes => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub fn enum_attachable_windows(hub_hwnd: HWND, already_docked: &[HWND]) -> Vec<RunningWindowInfo> {
    struct Ctx<'a> {
        hub: HWND,
        my_pid: u32,
        docked: &'a [HWND],
        out: Vec<RunningWindowInfo>,
    }
    unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> BOOL {
        let ctx = &mut *(lp.0 as *mut Ctx);
        if hwnd == ctx.hub || ctx.docked.contains(&hwnd) {
            return BOOL(1);
        }
        if !is_candidate_top_level(hwnd, ctx.hub) {
            return BOOL(1);
        }
        let pid = get_window_pid(hwnd);
        if pid == ctx.my_pid || !can_control_process(pid) {
            return BOOL(1);
        }
        let title = get_window_title(hwnd);
        if title.trim().is_empty() {
            return BOOL(1);
        }
        let Some(exe) = get_process_image_path(pid) else {
            return BOOL(1);
        };
        let proc_name = Path::new(&exe)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        if matches!(
            proc_name.to_lowercase().as_str(),
            "explorer"
                | "applicationframehost"
                | "textinputhost"
                | "shellexperiencehost"
                | "searchhost"
                | "systemsettings"
        ) {
            return BOOL(1);
        }
        ctx.out.push(RunningWindowInfo {
            hwnd,
            pid,
            title,
            exe_path: exe,
            process_name: proc_name,
        });
        BOOL(1)
    }

    let mut ctx = Ctx {
        hub: hub_hwnd,
        my_pid: unsafe { windows::Win32::System::Threading::GetCurrentProcessId() },
        docked: already_docked,
        out: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut _ as isize));
    }
    ctx.out
}

fn find_main_window_by_pid(target_pid: u32, ignore_owner: HWND) -> Option<HWND> {
    struct Ctx {
        target_pid: u32,
        ignore_owner: HWND,
        found: Option<HWND>,
    }
    unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> BOOL {
        let ctx = &mut *(lp.0 as *mut Ctx);
        if get_window_pid(hwnd) == ctx.target_pid && is_candidate_top_level(hwnd, ctx.ignore_owner) {
            ctx.found = Some(hwnd);
            return BOOL(0);
        }
        BOOL(1)
    }
    let mut ctx = Ctx {
        target_pid,
        ignore_owner,
        found: None,
    };
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut _ as isize));
    }
    ctx.found
}

fn find_main_window_by_exe(exe_path: &str, ignore_owner: HWND) -> Option<HWND> {
    let target_clean = crate::sys::normalize_exe_path_for_match(exe_path);

    struct Ctx {
        target: String,
        ignore_owner: HWND,
        found: Option<HWND>,
    }
    unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> BOOL {
        let ctx = &mut *(lp.0 as *mut Ctx);
        if !is_candidate_top_level(hwnd, ctx.ignore_owner) {
            return BOOL(1);
        }
        let pid = get_window_pid(hwnd);
        if let Some(img) = get_process_image_path(pid) {
            if crate::sys::strip_extended_path_prefix_lower(&img) == ctx.target {
                ctx.found = Some(hwnd);
                return BOOL(0);
            }
        }
        BOOL(1)
    }
    let mut ctx = Ctx {
        target: target_clean,
        ignore_owner,
        found: None,
    };
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut _ as isize));
    }
    ctx.found
}

unsafe fn is_candidate_top_level(hwnd: HWND, ignore_owner: HWND) -> bool {
    if !IsWindowVisible(hwnd).as_bool() {
        return false;
    }
    if GetParent(hwnd).ok().map(|p| !p.0.is_null()).unwrap_or(false) {
        return false;
    }
    if !ignore_owner.0.is_null() && GetWindow(hwnd, GW_OWNER).ok() == Some(ignore_owner) {
        return false;
    }
    let ex = get_window_exstyle(hwnd) as u32;
    if (ex & WS_EX_TOOLWINDOW.0) != 0 {
        return false;
    }
    if !IsIconic(hwnd).as_bool() {
        let mut r = RECT::default();
        if GetWindowRect(hwnd, &mut r).is_err() {
            return false;
        }
        if (r.right - r.left) < 200 || (r.bottom - r.top) < 120 {
            return false;
        }
    } else if get_window_title(hwnd).is_empty() {
        return false;
    }
    let cls = get_window_class(hwnd);
    if cls.eq_ignore_ascii_case("IME") || cls.eq_ignore_ascii_case("MSCTFIME UI") {
        return false;
    }
    true
}

static WV2_EXE_PROBE_CACHE: OnceLock<Mutex<HashMap<String, bool>>> = OnceLock::new();

fn bytes_contain_subslice(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || haystack.len() < needle.len() {
        return false;
    }
    haystack.windows(needle.len()).any(|w| w == needle)
}

/// Detects WebView2-backed apps (both loose `WebView2Loader.dll` AND statically-linked MSVC `WebView2LoaderStatic.lib`
/// used by standard Tauri v1/v2 and Pake releases), while keeping pure native GUI apps (`ytm-rs`, `spotifast`) on `false`
/// so they retain their per-tab `TabCpuCapJob` (15% background CPU cap). Cached per path+size, runs off the UI thread.
fn exe_can_share_child_webview2(exe_path: &str) -> bool {
    let p = Path::new(exe_path);
    let stem = p
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if stem == "ytm-rs" || stem == "spotifast" {
        return false;
    }
    if p.parent()
        .map(|d| d.join("WebView2Loader.dll").is_file())
        .unwrap_or(false)
    {
        return true;
    }
    let meta_len = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    if meta_len == 0 || meta_len > 64 * 1024 * 1024 {
        return false;
    }
    let cache_key = format!("{}|{}", exe_path.to_ascii_lowercase(), meta_len);
    let cache = WV2_EXE_PROBE_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(g) = cache.lock() {
        if let Some(&hit) = g.get(&cache_key) {
            return hit;
        }
    }

    // WebView2LoaderStatic.lib embeds UTF-16LE "WEBVIEW2_USER_DATA_FOLDER" and "EmbeddedBrowserWebView" in .rdata
    const MARKERS: &[&[u8]] = &[
        b"EmbeddedBrowserWebView",
        b"CreateCoreWebView2Environment",
        b"WEBVIEW2_USER_DATA_FOLDER",
        b"W\0E\0B\0V\0I\0E\0W\02\0_\0U\0S\0E\0R\0_\0D\0A\0T\0A\0_\0F\0O\0L\0D\0E\0R\0",
        b"E\0m\0b\0e\0d\0d\0e\0d\0B\0r\0o\0w\0s\0e\0r\0W\0e\0b\0V\0i\0e\0w\0",
    ];
    let mut found = false;
    if let Ok(mut f) = std::fs::File::open(p) {
        let mut buf = vec![0u8; 65_536 + 64];
        let mut carry = 0usize;
        loop {
            match f.read(&mut buf[carry..]) {
                Ok(0) => break,
                Ok(n) => {
                    let total = carry + n;
                    if MARKERS.iter().any(|m| bytes_contain_subslice(&buf[..total], m)) {
                        found = true;
                        break;
                    }
                    let keep = total.min(64);
                    buf.copy_within(total - keep..total, 0);
                    carry = keep;
                }
                Err(_) => break,
            }
        }
    }
    if let Ok(mut g) = cache.lock() {
        g.insert(cache_key, found);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::parse_unread_from_title;

    #[test]
    fn unread_title_parser_handles_chat_apps_without_false_positives() {
        assert_eq!(parse_unread_from_title("(3) Messenger", true), (3, true));
        assert_eq!(parse_unread_from_title("(99+) Facebook", true), (99, true));
        assert_eq!(parse_unread_from_title("[12] fMess", true), (12, true));
        assert_eq!(parse_unread_from_title("• Slack - general", false), (0, true));
        assert_eq!(parse_unread_from_title("Minh đã gửi tin nhắn", true), (1, true));
        assert_eq!(parse_unread_from_title("Đã gửi tin nhắn", true), (1, true));
        // Non-Social (YouTube/Music) must NOT false-positive on Vietnamese/English lyrics or video titles!
        assert_eq!(parse_unread_from_title("Bức thư đã gửi - Official MV - YouTube", false), (0, false));
        assert_eq!(parse_unread_from_title("New Message - Official Audio", false), (0, false));
        // Must NOT trigger on video years or non-leading parentheses
        assert_eq!(parse_unread_from_title("Lofi Beats (2025)", false), (0, false));
        assert_eq!(parse_unread_from_title("(2025) Year Mix", false), (0, false));
        assert_eq!(parse_unread_from_title("(0) Empty", true), (0, false));
        assert_eq!(parse_unread_from_title("YouTube", false), (0, false));
    }

    #[test]
    fn native_monitor_fullscreen_rect_detection_excludes_docked_viewport() {
        use super::{TabInstance, RECT};
        let mon = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        assert!(TabInstance::rect_covers_monitor(mon, mon));
        assert!(TabInstance::rect_covers_monitor(mon, RECT { left: 0, top: 0, right: 1918, bottom: 1080 }));
        // Maximized Hub viewport below 38px tabbar (even with auto-hide taskbar) must stay docked
        assert!(!TabInstance::rect_covers_monitor(mon, RECT { left: 0, top: 38, right: 1920, bottom: 1080 }));
        assert!(!TabInstance::rect_covers_monitor(mon, RECT { left: 4, top: 38, right: 1916, bottom: 1036 }));
    }
}
