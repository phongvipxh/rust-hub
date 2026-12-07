use crate::sys::to_wide;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpCrackUrl, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts, URL_COMPONENTS,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_OPTION_REDIRECT_POLICY,
    WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_USER};

pub const WM_FAVICON_READY: u32 = WM_USER + 226;

static FAVICON_GEN: AtomicU32 = AtomicU32::new(1);
static TMP_SEQ: AtomicU64 = AtomicU64::new(1);
/// `None` = fetch currently in flight; `Some(failed_at)` = failed, retryable after 60s backoff.
static FETCH_STATE: OnceLock<Mutex<HashMap<String, Option<Instant>>>> = OnceLock::new();
static ACTIVE_FETCHES: AtomicUsize = AtomicUsize::new(0);
static ACTIVE_SAVES: AtomicUsize = AtomicUsize::new(0);
static DIRTY_HOSTS: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
/// Hosts that already have a valid cached favicon on disk (or were captured cleanly this session),
/// preventing WebView2 `FaviconChanged` unread-dot/flashing badges from causing COM IPC or disk churn.
static LIVE_SETTLED_HOSTS: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

pub fn cache_generation() -> u32 {
    FAVICON_GEN.load(Ordering::Relaxed)
}

pub fn take_dirty_hosts() -> Vec<String> {
    let Some(m) = DIRTY_HOSTS.get() else {
        return Vec::new();
    };
    let Ok(mut g) = m.lock() else {
        return Vec::new();
    };
    std::mem::take(&mut *g)
}

pub fn is_live_host_settled(host: &str) -> bool {
    let clean = host.trim().to_ascii_lowercase();
    if clean.is_empty() {
        return true;
    }
    LIVE_SETTLED_HOSTS
        .get()
        .and_then(|m| m.lock().ok())
        .map(|g| g.contains(&clean))
        .unwrap_or(false)
}

pub fn mark_live_host_settled(host: &str) {
    let clean = host.trim().to_ascii_lowercase();
    if clean.is_empty() {
        return;
    }
    if let Ok(mut g) = LIVE_SETTLED_HOSTS.get_or_init(|| Mutex::new(HashSet::new())).lock() {
        g.insert(clean);
    }
}

pub fn clear_live_host_settled(host: &str) {
    let clean = host.trim().to_ascii_lowercase();
    if let Some(m) = LIVE_SETTLED_HOSTS.get() {
        if let Ok(mut g) = m.lock() {
            g.remove(&clean);
        }
    }
}

/// Records a WIC decode failure for `host` with the standard 60s fetch backoff so a malformed
/// remote favicon can never trigger an infinite download -> write -> WIC-fail -> delete loop.
pub fn mark_decode_failed(host: &str) {
    let clean = host.trim().to_ascii_lowercase();
    if clean.is_empty() {
        return;
    }
    clear_live_host_settled(&clean);
    let state = FETCH_STATE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(mut g) = state.lock() {
        g.insert(clean, Some(Instant::now()));
    }
}

pub fn cache_dir() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    PathBuf::from(base).join("RustHub").join("favicons")
}

pub fn host_from_url(url: &str) -> String {
    let trimmed = url.trim().to_ascii_lowercase();
    let mut s = trimmed.clone();
    if let Some(rest) = s.strip_prefix("https://") {
        s = rest.to_string();
    } else if let Some(rest) = s.strip_prefix("http://") {
        s = rest.to_string();
    }
    let end = s
        .find(|c| c == '/' || c == '?' || c == '#' || c == ':')
        .unwrap_or(s.len());
    let host = s[..end].trim_matches('.').to_string();
    // Map dedicated Facebook Messages URLs (`https://www.facebook.com/messages/`) to Messenger's official logo
    if (host == "facebook.com" || host.ends_with(".facebook.com"))
        && crate::messenger::is_messenger_url(&trimmed)
    {
        return "www.messenger.com".to_string();
    }
    host
}

fn sanitize_host_filename(host: &str) -> String {
    let mut out = String::with_capacity(host.len());
    for c in host.chars() {
        if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
            out.push(c);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        "site".into()
    } else {
        out
    }
}

pub fn cached_icon_path_for_host(host: &str) -> Option<PathBuf> {
    if host.is_empty() {
        return None;
    }
    let p = cache_dir().join(format!("{}.icon", sanitize_host_filename(host)));
    if fs::metadata(&p).map(|m| m.len() >= 16).unwrap_or(false) {
        Some(p)
    } else {
        None
    }
}

/// Validates image magic bytes supported natively by Windows WIC (PNG, ICO, JPEG, GIF, BMP)
/// so HTML 404 / redirect pages are never saved into the favicon cache.
pub fn is_valid_wic_image(bytes: &[u8]) -> bool {
    if bytes.len() < 16 || bytes.len() > 1_048_576 {
        return false;
    }
    // PNG
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return true;
    }
    // ICO (0, 0, 1, 0)
    if bytes[0] == 0 && bytes[1] == 0 && bytes[2] == 1 && bytes[3] == 0 {
        return true;
    }
    // JPEG
    if bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        return true;
    }
    // GIF
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return true;
    }
    // BMP
    if bytes.starts_with(b"BM") {
        return true;
    }
    false
}

/// Atomically persists a validated favicon image for `host` and wakes the UI thread to repaint.
pub fn save_favicon_bytes(host: &str, bytes: &[u8], hub_hwnd: HWND) -> bool {
    let clean_host = host.trim().to_ascii_lowercase();
    if clean_host.is_empty() || !is_valid_wic_image(bytes) {
        return false;
    }
    let dir = cache_dir();
    let _ = fs::create_dir_all(&dir);
    let safe = sanitize_host_filename(&clean_host);
    let final_path = dir.join(format!("{safe}.icon"));
    // Skip redundant disk writes, FAVICON_GEN bumps, and D2D cache evictions when Chromium sends identical favicon bytes!
    if fs::read(&final_path).ok().as_deref() == Some(bytes) {
        mark_live_host_settled(&clean_host);
        if let Some(map) = FETCH_STATE.get() {
            if let Ok(mut g) = map.lock() {
                g.remove(&clean_host);
            }
        }
        return true;
    }
    // Unique temp filename per write prevents concurrent background-fetch vs WebView2-callback rename collisions!
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_path = dir.join(format!("{safe}.{seq}.icon.tmp"));
    if fs::write(&tmp_path, bytes).is_err() {
        return false;
    }
    if fs::rename(&tmp_path, &final_path).is_err() {
        let _ = fs::remove_file(&final_path);
        if fs::rename(&tmp_path, &final_path).is_err() {
            let _ = fs::remove_file(&tmp_path);
            return false;
        }
    }
    mark_live_host_settled(&clean_host);
    if let Some(map) = FETCH_STATE.get() {
        if let Ok(mut g) = map.lock() {
            g.remove(&clean_host);
        }
    }
    if let Ok(mut dirty) = DIRTY_HOSTS.get_or_init(|| Mutex::new(Vec::new())).lock() {
        if !dirty.iter().any(|h| h == &clean_host) {
            dirty.push(clean_host);
        }
    }
    FAVICON_GEN.fetch_add(1, Ordering::SeqCst);
    if !hub_hwnd.0.is_null() {
        unsafe {
            let _ = PostMessageW(hub_hwnd, WM_FAVICON_READY, WPARAM(0), LPARAM(0));
        }
    }
    true
}

/// Persists live-captured WebView2 favicon bytes strictly off the UI STA thread and ONLY when a host
/// does not already have a cached clean icon on disk (preventing transient unread-dot badges from
/// overwriting permanent cached logos or causing UI-thread disk I/O stalls).
pub fn save_favicon_if_missing_async(hosts: Vec<String>, bytes: Vec<u8>, hub_hwnd: HWND) {
    if !is_valid_wic_image(&bytes) {
        return;
    }
    let targets: Vec<String> = hosts
        .into_iter()
        .map(|h| h.trim().to_ascii_lowercase())
        .filter(|h| !h.is_empty() && !is_live_host_settled(h))
        .collect();
    if targets.is_empty() {
        return;
    }
    if ACTIVE_SAVES.load(Ordering::Relaxed) >= 4 {
        return;
    }
    ACTIVE_SAVES.fetch_add(1, Ordering::Relaxed);
    let hub_raw = hub_hwnd.0 as isize;
    std::thread::spawn(move || {
        struct SaveGuard;
        impl Drop for SaveGuard {
            fn drop(&mut self) {
                ACTIVE_SAVES.fetch_sub(1, Ordering::Relaxed);
            }
        }
        let _g = SaveGuard;
        let hub = HWND(hub_raw as *mut _);
        for host in targets {
            if cached_icon_path_for_host(&host).is_some() {
                mark_live_host_settled(&host);
            } else {
                let _ = save_favicon_bytes(&host, &bytes, hub);
            }
        }
    });
}

/// Triggers a deduplicated background WinHTTP fetch for `url`'s crisp 64x64 favicon if not yet cached on disk.
/// Returns `true` when the request is active or backed off (caller may wait), `false` if deferred by concurrency cap.
#[allow(dead_code)]
pub fn ensure_favicon_async(url: &str, hub_hwnd: HWND) -> bool {
    let host = host_from_url(url);
    if host.is_empty() || cached_icon_path_for_host(&host).is_some() {
        return true;
    }
    ensure_favicon_async_uncached(url, &host, hub_hwnd)
}

/// Variant for callers that already verified `cached_icon_path_for_host(host)` missed (saves redundant fs::metadata syscall).
pub fn ensure_favicon_async_uncached(url: &str, host: &str, hub_hwnd: HWND) -> bool {
    if host.is_empty() {
        return true;
    }
    let host = host.to_string();
    let map = FETCH_STATE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(mut guard) = map.lock() {
        if let Some(entry) = guard.get(&host) {
            match entry {
                None => return true, // already in flight
                Some(failed_at) if failed_at.elapsed() < Duration::from_secs(60) => return true,
                Some(_) => {} // backoff expired -> retry!
            }
        }
        if ACTIVE_FETCHES.load(Ordering::Relaxed) >= 8 {
            return false;
        }
        guard.insert(host.clone(), None);
    } else {
        return false;
    }

    let _ = url;
    ACTIVE_FETCHES.fetch_add(1, Ordering::Relaxed);
    let hub_raw = hub_hwnd.0 as isize;
    std::thread::spawn(move || {
        let _guard = FetchCounterGuard;
        let hub = HWND(hub_raw as *mut _);
        let mut ok = false;
        // 1. Primary: Google high-res 64px PNG favicon service (crisp official logos for YT/FB/Messenger/IG/Threads/etc.)
        let primary = format!("https://www.google.com/s2/favicons?domain={host}&sz=64");
        if let Some(bytes) = fetch_url_bytes(&primary) {
            if save_favicon_bytes(&host, &bytes, hub) {
                ok = true;
            }
        }
        // 2. Fallback: direct site `/favicon.ico` (decoded natively by Windows WIC)
        if !ok {
            let fallback = format!("https://{host}/favicon.ico");
            if let Some(bytes) = fetch_url_bytes(&fallback) {
                if save_favicon_bytes(&host, &bytes, hub) {
                    ok = true;
                }
            }
        }
        if !ok {
            if let Some(m) = FETCH_STATE.get() {
                if let Ok(mut g) = m.lock() {
                    g.insert(host, Some(Instant::now()));
                }
            }
        }
    });
    true
}

struct FetchCounterGuard;
impl Drop for FetchCounterGuard {
    fn drop(&mut self) {
        ACTIVE_FETCHES.fetch_sub(1, Ordering::Relaxed);
    }
}

fn fetch_url_bytes(url: &str) -> Option<Vec<u8>> {
    unsafe {
        let wurl = to_wide(url);
        let mut host_buf = [0u16; 256];
        let mut path_buf = [0u16; 1024];
        let mut comps = URL_COMPONENTS {
            dwStructSize: std::mem::size_of::<URL_COMPONENTS>() as u32,
            lpszHostName: windows::core::PWSTR(host_buf.as_mut_ptr()),
            dwHostNameLength: host_buf.len() as u32,
            lpszUrlPath: windows::core::PWSTR(path_buf.as_mut_ptr()),
            dwUrlPathLength: path_buf.len() as u32,
            ..Default::default()
        };
        if WinHttpCrackUrl(&wurl[..wurl.len().saturating_sub(1)], 0, &mut comps).is_err() {
            return None;
        }
        let host = String::from_utf16_lossy(&host_buf[..comps.dwHostNameLength as usize]);
        let path = String::from_utf16_lossy(&path_buf[..comps.dwUrlPathLength as usize]);
        let is_https = comps.nScheme == windows::Win32::Networking::WinHttp::WINHTTP_INTERNET_SCHEME(2);
        let port = comps.nPort;

        let ua = to_wide("Mozilla/5.0 (Windows NT 10.0; Win64; x64) RustHub/6.0");
        let h_session = WinHttpOpen(
            PCWSTR(ua.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if h_session.is_null() {
            return None;
        }
        let _ = WinHttpSetTimeouts(h_session, 4000, 4000, 5000, 6000);
        let redir = WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP;
        let _ = WinHttpSetOption(
            Some(h_session),
            WINHTTP_OPTION_REDIRECT_POLICY,
            Some(&redir.to_ne_bytes()),
        );

        let whost = to_wide(&host);
        let h_conn = WinHttpConnect(h_session, PCWSTR(whost.as_ptr()), port, 0);
        if h_conn.is_null() {
            let _ = WinHttpCloseHandle(h_session);
            return None;
        }

        let verb = to_wide("GET");
        let wpath = to_wide(if path.is_empty() { "/" } else { &path });
        let flags = if is_https { WINHTTP_FLAG_SECURE } else { Default::default() };
        let h_req = WinHttpOpenRequest(
            h_conn,
            PCWSTR(verb.as_ptr()),
            PCWSTR(wpath.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            flags,
        );
        if h_req.is_null() {
            let _ = WinHttpCloseHandle(h_conn);
            let _ = WinHttpCloseHandle(h_session);
            return None;
        }

        let mut out: Option<Vec<u8>> = None;
        if WinHttpSendRequest(h_req, None, None, 0, 0, 0).is_ok()
            && WinHttpReceiveResponse(h_req, std::ptr::null_mut()).is_ok()
        {
            let mut status: u32 = 0;
            let mut slen = std::mem::size_of::<u32>() as u32;
            let _ = WinHttpQueryHeaders(
                h_req,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some(&mut status as *mut u32 as *mut c_void),
                &mut slen,
                std::ptr::null_mut(),
            );
            if (200..300).contains(&status) {
                let mut buf = Vec::with_capacity(8192);
                loop {
                    let mut avail = 0u32;
                    if WinHttpQueryDataAvailable(h_req, &mut avail).is_err() || avail == 0 {
                        break;
                    }
                    let chunk = (avail as usize).min(32768);
                    if buf.len() + chunk > 524_288 {
                        buf.clear();
                        break;
                    }
                    let old_len = buf.len();
                    buf.resize(old_len + chunk, 0);
                    let mut read = 0u32;
                    if WinHttpReadData(
                        h_req,
                        buf[old_len..].as_mut_ptr() as *mut c_void,
                        chunk as u32,
                        &mut read,
                    )
                    .is_err()
                        || read == 0
                    {
                        buf.truncate(old_len);
                        break;
                    }
                    buf.truncate(old_len + read as usize);
                }
                if is_valid_wic_image(&buf) {
                    out = Some(buf);
                }
            }
        }
        let _ = WinHttpCloseHandle(h_req);
        let _ = WinHttpCloseHandle(h_conn);
        let _ = WinHttpCloseHandle(h_session);
        out
    }
}
