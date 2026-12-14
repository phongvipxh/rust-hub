use crate::adblock::extract_host;
use crate::config::HubConfig;
use crate::d2d::{frect, D2dTheme};
use crate::sys::{apply_dwm_dark_chrome, to_wide, window_dpi, DWMWCP_ROUND};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::mem::size_of;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_IGNORE, D2D1_PIXEL_FORMAT, D2D_POINT_2F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, ID2D1SolidColorBrush,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE,
    D2D1_RENDER_TARGET_USAGE_NONE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC,
    CreateSolidBrush, DeleteDC, DeleteObject, EndPaint, InvalidateRect, SelectObject, HBITMAP,
    HDC, HGDIOBJ, PAINTSTRUCT, SRCCOPY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetWindowLongPtrW, IsWindow,
    LoadCursorW, PostMessageW, RegisterClassExW, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA, HWND_TOPMOST, IDC_ARROW, MA_NOACTIVATE, SWP_NOACTIVATE,
    SWP_SHOWWINDOW, SW_HIDE, WM_ERASEBKGND, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE,
    WM_PAINT, WM_USER, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const WM_MOUSELEAVE: u32 = 0x02A3;

pub const WM_HISTORY_POPUP_CMD: u32 = WM_USER + 249;

const MAX_HISTORY_ENTRIES: usize = 1500;
const POPUP_HDR_H: i32 = 28;
const POPUP_ROW_H: i32 = 42;
const POPUP_PAD_B: i32 = 6;
const POPUP_MAX_ROWS: usize = 8;

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HistoryEntry {
    pub url: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub host: String,
    #[serde(default = "default_visit_count")]
    pub visit_count: u32,
    #[serde(default)]
    pub last_visited_ms: u64,
}

fn default_visit_count() -> u32 {
    1
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct HistoryFile {
    #[serde(default)]
    entries: Vec<HistoryEntry>,
}

pub fn is_recordable_url(url: &str) -> bool {
    canonicalize_history_url(url).is_some()
}

pub fn canonicalize_history_url(url: &str) -> Option<String> {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.len() > 512 {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let scheme_len = if lower.starts_with("https://") {
        8
    } else if lower.starts_with("http://") {
        7
    } else {
        return None;
    };
    let rest = &trimmed[scheme_len..];
    let auth_end = rest.find(&['/', '?', '#'][..]).unwrap_or(rest.len());
    let authority = &rest[..auth_end];
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let host = extract_host(&lower);
    if host.is_empty() {
        return None;
    }
    // Merge bare origin `https://site.com` and `https://site.com/` into one canonical entry
    let scheme_lower = &lower[..scheme_len];
    let host_part = &rest[..auth_end];
    let tail = &rest[auth_end..];
    if tail.is_empty() {
        Some(format!("{scheme_lower}{host_part}/"))
    } else {
        Some(format!("{scheme_lower}{host_part}{tail}"))
    }
}

fn fold_vietnamese_ascii(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        let mapped = match ch {
            'á' | 'à' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ắ' | 'ằ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ấ' | 'ầ'
            | 'ẩ' | 'ẫ' | 'ậ' | 'Á' | 'À' | 'Ả' | 'Ã' | 'Ạ' | 'Ă' | 'Ắ' | 'Ằ' | 'Ẳ' | 'Ẵ'
            | 'Ặ' | 'Â' | 'Ấ' | 'Ầ' | 'Ẩ' | 'Ẫ' | 'Ậ' => 'a',
            'é' | 'è' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ế' | 'ề' | 'ể' | 'ễ' | 'ệ' | 'É' | 'È' | 'Ẻ'
            | 'Ẽ' | 'Ẹ' | 'Ê' | 'Ế' | 'Ề' | 'Ể' | 'Ễ' | 'Ệ' => 'e',
            'í' | 'ì' | 'ỉ' | 'ĩ' | 'ị' | 'Í' | 'Ì' | 'Ỉ' | 'Ĩ' | 'Ị' => 'i',
            'ó' | 'ò' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ố' | 'ồ' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ớ' | 'ờ'
            | 'ở' | 'ỡ' | 'ợ' | 'Ó' | 'Ò' | 'Ỏ' | 'Õ' | 'Ọ' | 'Ô' | 'Ố' | 'Ồ' | 'Ổ' | 'Ỗ'
            | 'Ộ' | 'Ơ' | 'Ớ' | 'Ờ' | 'Ở' | 'Ỡ' | 'Ợ' => 'o',
            'ú' | 'ù' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ứ' | 'ừ' | 'ử' | 'ữ' | 'ự' | 'Ú' | 'Ù' | 'Ủ'
            | 'Ũ' | 'Ụ' | 'Ư' | 'Ứ' | 'Ừ' | 'Ử' | 'Ữ' | 'Ự' => 'u',
            'ý' | 'ỳ' | 'ỷ' | 'ỹ' | 'ỵ' | 'Ý' | 'Ỳ' | 'Ỷ' | 'Ỹ' | 'Ỵ' => 'y',
            'đ' | 'Đ' => 'd',
            _ => {
                for lc in ch.to_lowercase() {
                    out.push(lc);
                }
                continue;
            }
        };
        out.push(mapped);
    }
    out
}

pub struct BrowsingHistory {
    path: PathBuf,
    entries: Vec<HistoryEntry>,
    dirty: bool,
    last_saved: Instant,
    rev: u64,
    save_lock: Arc<Mutex<()>>,
}

impl BrowsingHistory {
    pub fn revision(&self) -> u64 {
        self.rev
    }
    pub fn default_path() -> PathBuf {
        if let Some(dir) = HubConfig::multi_udf_override() {
            return dir.join("history.json");
        }
        HubConfig::config_dir().join("history.json")
    }

    pub fn load() -> Self {
        Self::load_from(Self::default_path())
    }

    pub fn load_from(path: PathBuf) -> Self {
        let mut entries = fs::read_to_string(&path)
            .ok()
            .and_then(|raw| {
                let clean = raw.trim_start_matches('\u{FEFF}');
                serde_json::from_str::<HistoryFile>(clean).ok()
            })
            .map(|f| f.entries)
            .unwrap_or_default();

        // Sanitize & merge any legacy duplicates on load
        let mut merged: Vec<HistoryEntry> = Vec::with_capacity(entries.len());
        let mut by_url: HashMap<String, usize> = HashMap::new();
        for mut e in entries.drain(..) {
            let Some(canon) = canonicalize_history_url(&e.url) else {
                continue;
            };
            let host = extract_host(&canon.to_ascii_lowercase()).to_string();
            e.url = canon.clone();
            e.host = host;
            e.visit_count = e.visit_count.max(1);
            if let Some(&idx) = by_url.get(&canon) {
                merged[idx].visit_count = merged[idx].visit_count.saturating_add(e.visit_count);
                if e.last_visited_ms >= merged[idx].last_visited_ms {
                    merged[idx].last_visited_ms = e.last_visited_ms;
                    if !e.title.trim().is_empty() {
                        merged[idx].title = e.title;
                    }
                }
            } else {
                by_url.insert(canon, merged.len());
                merged.push(e);
            }
        }
        Self {
            path,
            entries: merged,
            dirty: false,
            last_saved: Instant::now(),
            rev: 1,
            save_lock: Arc::new(Mutex::new(())),
        }
    }

    fn write_entries_to_disk(path: &Path, entries: Vec<HistoryEntry>) {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let doc = HistoryFile { entries };
        if let Ok(json) = serde_json::to_string_pretty(&doc) {
            let tmp = path.with_extension("json.tmp");
            if fs::write(&tmp, &json).is_ok() {
                if fs::rename(&tmp, path).is_err() {
                    let _ = fs::write(path, &json);
                    let _ = fs::remove_file(&tmp);
                }
            } else {
                let _ = fs::write(path, &json);
            }
        }
    }

    pub fn save(&mut self) {
        if !self.dirty {
            return;
        }
        let entries = self.entries.clone();
        let path = self.path.clone();
        let lock = self.save_lock.clone();
        self.dirty = false;
        self.last_saved = Instant::now();
        if let Ok(_g) = lock.lock() {
            Self::write_entries_to_disk(&path, entries);
        };
    }

    pub fn save_async(&mut self) {
        if !self.dirty {
            return;
        }
        let entries = self.entries.clone();
        let path = self.path.clone();
        let lock = self.save_lock.clone();
        self.dirty = false;
        self.last_saved = Instant::now();
        std::thread::spawn(move || {
            if let Ok(_g) = lock.lock() {
                Self::write_entries_to_disk(&path, entries);
            }
        });
    }

    pub fn save_if_dirty_due(&mut self) {
        if self.dirty && self.last_saved.elapsed() >= Duration::from_secs(5) {
            self.save_async();
        }
    }

    pub fn record_visit(&mut self, url: &str, title: &str, count_visit: bool) {
        let Some(canon) = canonicalize_history_url(url) else {
            return;
        };
        let host = extract_host(&canon.to_ascii_lowercase()).to_string();
        let clean_title = title.trim();
        let clean_title = if clean_title.eq_ignore_ascii_case(&canon) || clean_title.len() > 200 {
            ""
        } else {
            clean_title
        };
        let now_ms = now_epoch_ms();

        if let Some(e) = self.entries.iter_mut().find(|x| x.url == canon) {
            if count_visit {
                e.visit_count = e.visit_count.saturating_add(1);
            }
            if now_ms > e.last_visited_ms {
                e.last_visited_ms = now_ms;
            }
            if !clean_title.is_empty() {
                e.title = clean_title.to_string();
            }
            e.host = host;
        } else {
            if self.entries.len() >= MAX_HISTORY_ENTRIES {
                // Evict least frequently / least recently visited item
                if let Some((drop_idx, _)) = self
                    .entries
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, x)| (x.visit_count, x.last_visited_ms))
                {
                    self.entries.swap_remove(drop_idx);
                }
            }
            self.entries.push(HistoryEntry {
                url: canon,
                title: clean_title.to_string(),
                host,
                visit_count: 1,
                last_visited_ms: now_ms,
            });
        }
        self.dirty = true;
        self.rev = self.rev.wrapping_add(1);
    }

    pub fn update_title(&mut self, url: &str, title: &str) {
        let Some(canon) = canonicalize_history_url(url) else {
            return;
        };
        let clean_title = title.trim();
        if clean_title.is_empty() || clean_title.eq_ignore_ascii_case(&canon) {
            return;
        }
        if let Some(e) = self.entries.iter_mut().find(|x| x.url == canon) {
            let trimmed: String = clean_title.chars().take(180).collect();
            if e.title != trimmed {
                e.title = trimmed;
                self.dirty = true;
                self.rev = self.rev.wrapping_add(1);
            }
        }
    }

    pub fn remove_url(&mut self, url: &str) -> bool {
        let canon = canonicalize_history_url(url).unwrap_or_else(|| url.trim().to_string());
        let before = self.entries.len();
        self.entries.retain(|x| x.url != canon && x.url != url);
        if self.entries.len() != before {
            self.dirty = true;
            self.rev = self.rev.wrapping_add(1);
            self.save_async();
            true
        } else {
            false
        }
    }

    pub fn clear(&mut self) {
        if !self.entries.is_empty() || Path::new(&self.path).exists() {
            self.entries.clear();
            self.dirty = true;
            self.rev = self.rev.wrapping_add(1);
            self.save_async();
        }
    }

    pub fn all_sorted_by_frequency(&self) -> Vec<HistoryEntry> {
        let mut out = self.entries.clone();
        out.sort_by(|a, b| {
            b.visit_count
                .cmp(&a.visit_count)
                .then_with(|| b.last_visited_ms.cmp(&a.last_visited_ms))
                .then_with(|| a.url.cmp(&b.url))
        });
        out
    }

    pub fn total_count(&self) -> usize {
        self.entries.len()
    }

    pub fn list_for_page(&self, query: &str, sort_by_freq: bool, limit: usize) -> Vec<HistoryEntry> {
        let q_fold = fold_vietnamese_ascii(query.trim());
        let tokens: Vec<&str> = q_fold.split_whitespace().filter(|t| !t.is_empty()).collect();
        let mut out: Vec<HistoryEntry> = self
            .entries
            .iter()
            .filter(|e| {
                if tokens.is_empty() {
                    return true;
                }
                let url_f = fold_vietnamese_ascii(&e.url);
                let title_f = fold_vietnamese_ascii(&e.title);
                tokens
                    .iter()
                    .all(|tok| url_f.contains(tok) || title_f.contains(tok))
            })
            .cloned()
            .collect();
        if sort_by_freq {
            out.sort_by(|a, b| {
                b.visit_count
                    .cmp(&a.visit_count)
                    .then_with(|| b.last_visited_ms.cmp(&a.last_visited_ms))
                    .then_with(|| a.url.cmp(&b.url))
            });
        } else {
            out.sort_by(|a, b| {
                b.last_visited_ms
                    .cmp(&a.last_visited_ms)
                    .then_with(|| b.visit_count.cmp(&a.visit_count))
                    .then_with(|| a.url.cmp(&b.url))
            });
        }
        out.truncate(limit);
        out
    }

    /// Returns matching history entries sorted with **frequently visited pages at the top**.
    pub fn suggest(&self, query: &str, limit: usize) -> Vec<HistoryEntry> {
        if limit == 0 || self.entries.is_empty() {
            return Vec::new();
        }
        let q_fold = fold_vietnamese_ascii(query.trim());
        let tokens: Vec<&str> = q_fold.split_whitespace().filter(|t| !t.is_empty()).collect();

        if tokens.is_empty() {
            let ranked = self.all_sorted_by_frequency();
            // First pass keeps up to 2 entries per host so top frequent sites show with rich variety;
            // second pass tops up to `limit` if fewer hosts exist.
            let mut picked: Vec<HistoryEntry> = Vec::with_capacity(limit.min(ranked.len()));
            let mut deferred: Vec<HistoryEntry> = Vec::new();
            let mut per_host: HashMap<String, usize> = HashMap::new();
            for item in ranked {
                let c = per_host.entry(item.host.clone()).or_insert(0);
                if *c < 2 && picked.len() < limit {
                    *c += 1;
                    picked.push(item);
                } else {
                    deferred.push(item);
                }
            }
            for item in deferred {
                if picked.len() >= limit {
                    break;
                }
                picked.push(item);
            }
            return picked;
        }

        let mut scored: Vec<(i64, u32, u64, &HistoryEntry)> = Vec::new();
        for e in &self.entries {
            let url_f = fold_vietnamese_ascii(&e.url);
            let host_f = fold_vietnamese_ascii(&e.host);
            let title_f = fold_vietnamese_ascii(&e.title);

            if !tokens
                .iter()
                .all(|tok| url_f.contains(tok) || title_f.contains(tok))
            {
                continue;
            }

            let bare_host = host_f.strip_prefix("www.").unwrap_or(&host_f);
            let mut score: i64 = (e.visit_count as i64).min(10_000) * 120;
            if let Some(first) = tokens.first() {
                if bare_host.starts_with(first) || host_f.starts_with(first) {
                    score += 60;
                } else if url_f.contains(&format!("/{first}"))
                    || url_f.contains(&format!(".{first}"))
                    || title_f
                        .split_whitespace()
                        .any(|w| w.starts_with(first))
                {
                    score += 30;
                }
            }
            // Prefer clean homepages over deep tracking links on equal frequency
            if let Some(after_scheme) = e.url.split("://").nth(1) {
                if let Some(slash) = after_scheme.find('/') {
                    if after_scheme[slash..].len() <= 1 {
                        score += 15;
                    }
                }
            }
            scored.push((score, e.visit_count, e.last_visited_ms, e));
        }

        scored.sort_by(|a, b| {
            b.1.cmp(&a.1) // Primary: visit frequency (most visited first!)
                .then_with(|| b.0.cmp(&a.0))
                .then_with(|| b.2.cmp(&a.2))
                .then_with(|| a.3.url.cmp(&b.3.url))
        });

        scored.into_iter().take(limit).map(|x| x.3.clone()).collect()
    }
}

pub fn format_relative_time(ts_ms: u64) -> String {
    if ts_ms == 0 {
        return "-".into();
    }
    let now = now_epoch_ms();
    if now <= ts_ms {
        return "Vừa xong".into();
    }
    let secs = (now - ts_ms) / 1000;
    if secs < 60 {
        "Vừa xong".into()
    } else if secs < 3600 {
        format!("{} phút trước", secs / 60)
    } else if secs < 86_400 {
        format!("{} giờ trước", secs / 3600)
    } else {
        format!("{} ngày trước", secs / 86_400)
    }
}

pub fn clean_url_display(url: &str) -> &str {
    url.strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url)
}

struct PopupInner {
    hub_hwnd: HWND,
    hwnd: HWND,
    rows: Vec<HistoryEntry>,
    selected_idx: Option<usize>,
    hover_row: Option<usize>,
    hover_del: Option<usize>,
    hover_hdr_all: bool,
    hover_hdr_clear: bool,
    tracking_mouse: bool,
    hdr_all_rect: RECT,
    hdr_clear_rect: RECT,
    del_rects: Vec<RECT>,
    row_rects: Vec<RECT>,
    rt: Option<ID2D1DCRenderTarget>,
    brush: Option<ID2D1SolidColorBrush>,
    fmt_hdr: Option<IDWriteTextFormat>,
    fmt_hdr_btn: Option<IDWriteTextFormat>,
    fmt_title: Option<IDWriteTextFormat>,
    fmt_url: Option<IDWriteTextFormat>,
    fmt_badge: Option<IDWriteTextFormat>,
    mem_dc: HDC,
    mem_bmp: HBITMAP,
    old_bmp: HGDIOBJ,
    bmp_w: i32,
    bmp_h: i32,
}

impl PopupInner {
    fn ensure_d2d(&mut self) {
        if self.rt.is_some() {
            return;
        }
        unsafe {
            let Ok(factory): windows::core::Result<ID2D1Factory> =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
            else {
                return;
            };
            let Ok(dwrite): windows::core::Result<IDWriteFactory> =
                DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
            else {
                return;
            };
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_IGNORE,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let Ok(rt) = factory.CreateDCRenderTarget(&props) else {
                return;
            };
            let dpi = window_dpi(self.hwnd);
            rt.SetDpi(dpi, dpi);
            let Ok(brush) = rt.CreateSolidColorBrush(&D2dTheme::TEXT_PRIMARY, None) else {
                return;
            };

            let mk_fmt = |weight, size: f32, align| -> Option<IDWriteTextFormat> {
                let fam = to_wide("Segoe UI");
                let loc = to_wide("en-US");
                let fmt = dwrite
                    .CreateTextFormat(
                        PCWSTR(fam.as_ptr()),
                        None,
                        weight,
                        DWRITE_FONT_STYLE_NORMAL,
                        DWRITE_FONT_STRETCH_NORMAL,
                        size,
                        PCWSTR(loc.as_ptr()),
                    )
                    .ok()?;
                let _ = fmt.SetTextAlignment(align);
                let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                if let Ok(el) = dwrite.CreateEllipsisTrimmingSign(&fmt) {
                    let _ = fmt.SetTrimming(
                        &DWRITE_TRIMMING {
                            granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                            delimiter: 0,
                            delimiterCount: 0,
                        },
                        &el,
                    );
                }
                Some(fmt)
            };

            self.fmt_hdr = mk_fmt(DWRITE_FONT_WEIGHT_SEMI_BOLD, 10.2, DWRITE_TEXT_ALIGNMENT_LEADING);
            self.fmt_hdr_btn = mk_fmt(DWRITE_FONT_WEIGHT_SEMI_BOLD, 10.5, DWRITE_TEXT_ALIGNMENT_CENTER);
            self.fmt_title = mk_fmt(DWRITE_FONT_WEIGHT_SEMI_BOLD, 12.2, DWRITE_TEXT_ALIGNMENT_LEADING);
            self.fmt_url = mk_fmt(DWRITE_FONT_WEIGHT_NORMAL, 10.8, DWRITE_TEXT_ALIGNMENT_LEADING);
            self.fmt_badge = mk_fmt(DWRITE_FONT_WEIGHT_SEMI_BOLD, 10.2, DWRITE_TEXT_ALIGNMENT_CENTER);
            self.rt = Some(rt);
            self.brush = Some(brush);
        }
    }

    fn sync_dpi(&self) {
        if let Some(ref rt) = self.rt {
            let dpi = window_dpi(self.hwnd);
            unsafe {
                rt.SetDpi(dpi, dpi);
            }
        }
    }

    fn ensure_mem_dc(&mut self, hdc_win: HDC, pw: i32, ph: i32) {
        unsafe {
            if self.mem_dc.0.is_null() {
                self.mem_dc = CreateCompatibleDC(hdc_win);
            }
            if self.bmp_w != pw || self.bmp_h != ph || self.mem_bmp.0.is_null() {
                if !self.old_bmp.0.is_null() {
                    let _ = SelectObject(self.mem_dc, self.old_bmp);
                    self.old_bmp = HGDIOBJ::default();
                }
                if !self.mem_bmp.0.is_null() {
                    let _ = DeleteObject(self.mem_bmp);
                }
                self.mem_bmp = CreateCompatibleBitmap(hdc_win, pw.max(1), ph.max(1));
                self.old_bmp = SelectObject(self.mem_dc, self.mem_bmp);
                self.bmp_w = pw;
                self.bmp_h = ph;
            }
        }
    }

    fn release_buffers(&mut self) {
        unsafe {
            if !self.mem_dc.0.is_null() && !self.old_bmp.0.is_null() {
                let _ = SelectObject(self.mem_dc, self.old_bmp);
                self.old_bmp = HGDIOBJ::default();
            }
            if !self.mem_bmp.0.is_null() {
                let _ = DeleteObject(self.mem_bmp);
                self.mem_bmp = HBITMAP::default();
            }
            if !self.mem_dc.0.is_null() {
                let _ = DeleteDC(self.mem_dc);
                self.mem_dc = HDC::default();
            }
        }
        self.bmp_w = 0;
        self.bmp_h = 0;
    }

    fn paint(&mut self) {
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let hdc_win = BeginPaint(self.hwnd, &mut ps);
            if hdc_win.0.is_null() {
                let _ = EndPaint(self.hwnd, &ps);
                return;
            }
            let mut rc = RECT::default();
            let _ = GetClientRect(self.hwnd, &mut rc);
            let pw = (rc.right - rc.left).max(1);
            let ph = (rc.bottom - rc.top).max(1);
            let scale = (window_dpi(self.hwnd) / 96.0).max(1.0);
            let wd = pw as f32 / scale;
            let hd = ph as f32 / scale;

            self.ensure_d2d();
            self.sync_dpi();
            self.ensure_mem_dc(hdc_win, pw, ph);

            // Layout hit rects in DIPs before drawing
            self.hdr_clear_rect = RECT {
                left: (wd as i32 - 58).max(8),
                top: 4,
                right: (wd as i32 - 8).max(8),
                bottom: POPUP_HDR_H - 3,
            };
            self.hdr_all_rect = RECT {
                left: (self.hdr_clear_rect.left - 114).max(8),
                top: 4,
                right: (self.hdr_clear_rect.left - 6).max(8),
                bottom: POPUP_HDR_H - 3,
            };
            self.row_rects.clear();
            self.del_rects.clear();
            let count = self.rows.len().min(POPUP_MAX_ROWS);
            for i in 0..count {
                let top = POPUP_HDR_H + 2 + (i as i32) * POPUP_ROW_H;
                let bot = top + POPUP_ROW_H - 2;
                let row_r = RECT {
                    left: 6,
                    top,
                    right: (wd as i32 - 6).max(20),
                    bottom: bot,
                };
                let del_r = RECT {
                    left: (row_r.right - 28).max(row_r.left),
                    top: top + 8,
                    right: row_r.right - 6,
                    bottom: top + 30,
                };
                self.row_rects.push(row_r);
                self.del_rects.push(del_r);
            }

            if let (Some(rt), Some(brush)) = (self.rt.as_ref(), self.brush.as_ref()) {
                let full_px = RECT {
                    left: 0,
                    top: 0,
                    right: pw,
                    bottom: ph,
                };
                if rt.BindDC(self.mem_dc, &full_px).is_ok() {
                    rt.BeginDraw();
                    rt.Clear(Some(&D2dTheme::rgb(43, 43, 43)));

                    // Border frame
                    brush.SetColor(&D2dTheme::rgb(78, 78, 82));
                    rt.DrawRectangle(&frect(0.5, 0.5, wd - 0.5, hd - 0.5), brush, 1.0, None);

                    // Header strip
                    brush.SetColor(&D2dTheme::rgb(35, 35, 37));
                    rt.FillRectangle(&frect(1.0, 1.0, wd - 1.0, POPUP_HDR_H as f32), brush);
                    brush.SetColor(&D2dTheme::BORDER_HAIRLINE);
                    rt.DrawLine(
                        D2D_POINT_2F { x: 1.0, y: POPUP_HDR_H as f32 },
                        D2D_POINT_2F { x: wd - 1.0, y: POPUP_HDR_H as f32 },
                        brush,
                        1.0,
                        None,
                    );
                    if let Some(ref fmt) = self.fmt_hdr {
                        let w = to_wide("LỊCH SỬ TRUY CẬP · HAY VÀO NHẤT");
                        brush.SetColor(&D2dTheme::TEXT_MUTED);
                        rt.DrawText(
                            &w[..w.len() - 1],
                            fmt,
                            &frect(12.0, 2.0, (self.hdr_all_rect.left - 8) as f32, POPUP_HDR_H as f32),
                            brush,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                    if let Some(ref fmt_btn) = self.fmt_hdr_btn {
                        // [Tất cả (Ctrl+H)]
                        let ar = self.hdr_all_rect;
                        let r_all = windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT {
                            rect: frect(ar.left as f32, ar.top as f32, ar.right as f32, ar.bottom as f32),
                            radiusX: 5.0,
                            radiusY: 5.0,
                        };
                        brush.SetColor(&if self.hover_hdr_all {
                            D2dTheme::BG_SURFACE_HOVER
                        } else {
                            D2dTheme::rgb(35, 38, 48)
                        });
                        rt.FillRoundedRectangle(&r_all, brush);
                        brush.SetColor(&D2dTheme::DOT_WEB);
                        let wt = to_wide("Tất cả (Ctrl+H)");
                        rt.DrawText(
                            &wt[..wt.len() - 1],
                            fmt_btn,
                            &r_all.rect,
                            brush,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                        );

                        // [Xóa]
                        let cr = self.hdr_clear_rect;
                        let r_clr = windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT {
                            rect: frect(cr.left as f32, cr.top as f32, cr.right as f32, cr.bottom as f32),
                            radiusX: 5.0,
                            radiusY: 5.0,
                        };
                        brush.SetColor(&if self.hover_hdr_clear {
                            D2dTheme::rgba(220, 76, 86, 0.25)
                        } else {
                            D2dTheme::rgb(35, 38, 48)
                        });
                        rt.FillRoundedRectangle(&r_clr, brush);
                        brush.SetColor(&if self.hover_hdr_clear {
                            D2dTheme::rgb(245, 118, 128)
                        } else {
                            D2dTheme::TEXT_SECONDARY
                        });
                        let wc = to_wide("Xóa");
                        rt.DrawText(
                            &wc[..wc.len() - 1],
                            fmt_btn,
                            &r_clr.rect,
                            brush,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }

                    // Suggestion rows
                    for (i, item) in self.rows.iter().take(count).enumerate() {
                        let rr = self.row_rects[i];
                        let dr = self.del_rects[i];
                        let is_sel = self.selected_idx == Some(i);
                        let is_hov = self.hover_row == Some(i);
                        if is_sel || is_hov {
                            let r_row = windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT {
                                rect: frect(rr.left as f32, rr.top as f32, rr.right as f32, rr.bottom as f32),
                                radiusX: 6.0,
                                radiusY: 6.0,
                            };
                            brush.SetColor(&if is_sel {
                                D2dTheme::rgba(96, 205, 255, 0.22)
                            } else {
                                D2dTheme::BG_SURFACE_HOVER
                            });
                            rt.FillRoundedRectangle(&r_row, brush);
                            if is_sel {
                                brush.SetColor(&D2dTheme::rgba(96, 205, 255, 0.60));
                                rt.DrawRoundedRectangle(&r_row, brush, 1.0, None);
                            }
                        }

                        // Visit-count frequency badge
                        let badge_rect = frect(
                            rr.left as f32 + 6.0,
                            rr.top as f32 + 9.0,
                            rr.left as f32 + 44.0,
                            rr.top as f32 + 31.0,
                        );
                        let r_badge = windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT {
                            rect: badge_rect,
                            radiusX: 5.0,
                            radiusY: 5.0,
                        };
                        let freq_hot = item.visit_count >= 2;
                        brush.SetColor(&if freq_hot {
                            D2dTheme::rgba(82, 139, 255, 0.18)
                        } else {
                            D2dTheme::rgb(34, 36, 44)
                        });
                        rt.FillRoundedRectangle(&r_badge, brush);
                        if let Some(ref fmt_b) = self.fmt_badge {
                            let label = if item.visit_count > 99 {
                                "99+".to_string()
                            } else {
                                format!("{}×", item.visit_count)
                            };
                            let wb = to_wide(&label);
                            brush.SetColor(&if freq_hot {
                                D2dTheme::DOT_WEB
                            } else {
                                D2dTheme::TEXT_MUTED
                            });
                            rt.DrawText(
                                &wb[..wb.len() - 1],
                                fmt_b,
                                &badge_rect,
                                brush,
                                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                            );
                        }

                        // Title + URL
                        let tx_l = rr.left as f32 + 52.0;
                        let tx_r = (dr.left - 6) as f32;
                        let display_title = if !item.title.trim().is_empty() {
                            item.title.as_str()
                        } else if !item.host.is_empty() {
                            item.host.as_str()
                        } else {
                            clean_url_display(&item.url)
                        };
                        if let Some(ref fmt_t) = self.fmt_title {
                            let wt = to_wide(display_title);
                            brush.SetColor(&D2dTheme::TEXT_PRIMARY);
                            rt.DrawText(
                                &wt[..wt.len() - 1],
                                fmt_t,
                                &frect(tx_l, rr.top as f32 + 3.0, tx_r, rr.top as f32 + 21.0),
                                brush,
                                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                            );
                        }
                        if let Some(ref fmt_u) = self.fmt_url {
                            let wu = to_wide(clean_url_display(&item.url));
                            brush.SetColor(&D2dTheme::TEXT_MUTED);
                            rt.DrawText(
                                &wu[..wu.len() - 1],
                                fmt_u,
                                &frect(tx_l, rr.top as f32 + 20.0, tx_r, rr.top as f32 + 37.0),
                                brush,
                                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                            );
                        }

                        // Delete [×] button on hovered/selected row (or muted always)
                        if is_hov || is_sel {
                            let del_hov = self.hover_del == Some(i);
                            if del_hov {
                                let r_d = windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT {
                                    rect: frect(dr.left as f32, dr.top as f32, dr.right as f32, dr.bottom as f32),
                                    radiusX: 4.0,
                                    radiusY: 4.0,
                                };
                                brush.SetColor(&D2dTheme::rgba(220, 76, 86, 0.25));
                                rt.FillRoundedRectangle(&r_d, brush);
                            }
                            let cx = (dr.left + dr.right) as f32 * 0.5;
                            let cy = (dr.top + dr.bottom) as f32 * 0.5;
                            brush.SetColor(&if del_hov {
                                D2dTheme::rgb(245, 118, 128)
                            } else {
                                D2dTheme::TEXT_MUTED
                            });
                            rt.DrawLine(
                                D2D_POINT_2F { x: cx - 3.5, y: cy - 3.5 },
                                D2D_POINT_2F { x: cx + 3.5, y: cy + 3.5 },
                                brush,
                                1.4,
                                None,
                            );
                            rt.DrawLine(
                                D2D_POINT_2F { x: cx - 3.5, y: cy + 3.5 },
                                D2D_POINT_2F { x: cx + 3.5, y: cy - 3.5 },
                                brush,
                                1.4,
                                None,
                            );
                        }
                    }
                    let _ = rt.EndDraw(None, None);
                }
                let _ = BitBlt(hdc_win, 0, 0, pw, ph, self.mem_dc, 0, 0, SRCCOPY);
            }
            let _ = EndPaint(self.hwnd, &ps);
        }
    }

    fn hit_test(&self, px_x: i32, px_y: i32) -> (bool, bool, Option<usize>, Option<usize>) {
        let scale = (window_dpi(self.hwnd) / 96.0).max(1.0);
        let dx = (px_x as f32 / scale).round() as i32;
        let dy = (px_y as f32 / scale).round() as i32;
        let pt_in = |r: RECT| dx >= r.left && dx < r.right && dy >= r.top && dy < r.bottom;
        let h_all = pt_in(self.hdr_all_rect);
        let h_clr = pt_in(self.hdr_clear_rect);
        if h_all || h_clr {
            return (h_all, h_clr, None, None);
        }
        for (i, rr) in self.row_rects.iter().enumerate() {
            if pt_in(*rr) {
                let del = self.del_rects.get(i).copied().map(pt_in).unwrap_or(false);
                return (false, false, Some(i), if del { Some(i) } else { None });
            }
        }
        (false, false, None, None)
    }
}

pub struct HistoryPopup {
    inner: Rc<RefCell<PopupInner>>,
    visible: bool,
}

impl HistoryPopup {
    pub fn new(hub_hwnd: HWND) -> Self {
        let inner = Rc::new(RefCell::new(PopupInner {
            hub_hwnd,
            hwnd: HWND::default(),
            rows: Vec::new(),
            selected_idx: None,
            hover_row: None,
            hover_del: None,
            hover_hdr_all: false,
            hover_hdr_clear: false,
            tracking_mouse: false,
            hdr_all_rect: RECT::default(),
            hdr_clear_rect: RECT::default(),
            del_rects: Vec::new(),
            row_rects: Vec::new(),
            rt: None,
            brush: None,
            fmt_hdr: None,
            fmt_hdr_btn: None,
            fmt_title: None,
            fmt_url: None,
            fmt_badge: None,
            mem_dc: HDC::default(),
            mem_bmp: HBITMAP::default(),
            old_bmp: HGDIOBJ::default(),
            bmp_w: 0,
            bmp_h: 0,
        }));

        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let cls = to_wide("RustHubHistoryPopup");
            let bg = CreateSolidBrush(COLORREF(0x0018_1414));
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(history_popup_wnd_proc),
                hInstance: hinst.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                hbrBackground: bg,
                lpszClassName: PCWSTR(cls.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassExW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                PCWSTR(cls.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                hub_hwnd,
                None,
                hinst,
                None,
            )
            .unwrap_or_default();
            if !hwnd.0.is_null() {
                inner.borrow_mut().hwnd = hwnd;
                let ptr = Rc::into_raw(inner.clone()) as isize;
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr);
                apply_dwm_dark_chrome(hwnd, DWMWCP_ROUND, None);
            }
        }
        Self {
            inner,
            visible: false,
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn update_and_show(
        &mut self,
        hub_hwnd: HWND,
        anchor_client_rect_dip: RECT,
        hub_dpi: f32,
        items: &[HistoryEntry],
        selected_idx: Option<usize>,
    ) {
        if items.is_empty() || hub_hwnd.0.is_null() {
            self.hide();
            return;
        }
        let hwnd = self.inner.borrow().hwnd;
        if hwnd.0.is_null() || unsafe { !IsWindow(hwnd).as_bool() } {
            return;
        }

        let scale = (hub_dpi / 96.0).max(1.0);
        let vis_count = items.len().min(POPUP_MAX_ROWS);
        let w_dip = (anchor_client_rect_dip.right - anchor_client_rect_dip.left).clamp(360, 760);
        let h_dip = POPUP_HDR_H + 2 + (vis_count as i32) * POPUP_ROW_H + POPUP_PAD_B;

        let mut pt = POINT {
            x: (anchor_client_rect_dip.left as f32 * scale).round() as i32,
            y: ((anchor_client_rect_dip.bottom + 2) as f32 * scale).round() as i32,
        };
        unsafe {
            let _ = ClientToScreen(hub_hwnd, &mut pt);
        }
        let w_px = (w_dip as f32 * scale).round() as i32;
        let h_px = (h_dip as f32 * scale).round() as i32;

        {
            let mut b = self.inner.borrow_mut();
            b.rows = items.iter().take(POPUP_MAX_ROWS).cloned().collect();
            b.selected_idx = selected_idx.filter(|&i| i < b.rows.len());
            if b.hover_row.is_some_and(|i| i >= b.rows.len()) {
                b.hover_row = None;
                b.hover_del = None;
            }
        }

        unsafe {
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                pt.x,
                pt.y,
                w_px,
                h_px,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            let _ = InvalidateRect(hwnd, None, false);
        }
        self.visible = true;
    }

    pub fn set_selected(&mut self, selected_idx: Option<usize>) {
        if !self.visible {
            return;
        }
        let hwnd = {
            let mut b = self.inner.borrow_mut();
            b.selected_idx = selected_idx.filter(|&i| i < b.rows.len());
            b.hwnd
        };
        if !hwnd.0.is_null() {
            unsafe {
                let _ = InvalidateRect(hwnd, None, false);
            }
        }
    }

    pub fn reposition(&self, hub_hwnd: HWND, anchor_client_rect_dip: RECT, hub_dpi: f32) {
        if !self.visible || hub_hwnd.0.is_null() {
            return;
        }
        let hwnd = self.inner.borrow().hwnd;
        if hwnd.0.is_null() || unsafe { !IsWindow(hwnd).as_bool() } {
            return;
        }
        let scale = (hub_dpi / 96.0).max(1.0);
        let mut pt = POINT {
            x: (anchor_client_rect_dip.left as f32 * scale).round() as i32,
            y: ((anchor_client_rect_dip.bottom + 2) as f32 * scale).round() as i32,
        };
        unsafe {
            let _ = ClientToScreen(hub_hwnd, &mut pt);
            let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                pt.x,
                pt.y,
                0,
                0,
                SWP_NOACTIVATE
                    | windows::Win32::UI::WindowsAndMessaging::SWP_NOSIZE
                    | windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER,
            );
        }
    }

    pub fn hide(&mut self) {
        if !self.visible {
            return;
        }
        self.visible = false;
        let hwnd = {
            let mut b = self.inner.borrow_mut();
            b.hover_row = None;
            b.hover_del = None;
            b.hover_hdr_all = false;
            b.hover_hdr_clear = false;
            b.hwnd
        };
        if !hwnd.0.is_null() {
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
    }

    pub fn destroy(&mut self) {
        self.hide();
        let hwnd = {
            let mut b = self.inner.borrow_mut();
            b.release_buffers();
            b.rt = None;
            b.brush = None;
            let h = b.hwnd;
            b.hwnd = HWND::default();
            h
        };
        if !hwnd.0.is_null() {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
        }
    }
}

unsafe extern "system" fn history_popup_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
    if ptr == 0 {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let rc_ref = &*(ptr as *const RefCell<PopupInner>);
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            if let Ok(mut b) = rc_ref.try_borrow_mut() {
                b.paint();
            } else {
                let mut ps = PAINTSTRUCT::default();
                let _ = BeginPaint(hwnd, &mut ps);
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if let Ok(mut b) = rc_ref.try_borrow_mut() {
                if !b.tracking_mouse {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                    b.tracking_mouse = true;
                }
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let (h_all, h_clr, h_row, h_del) = b.hit_test(x, y);
                if h_all != b.hover_hdr_all
                    || h_clr != b.hover_hdr_clear
                    || h_row != b.hover_row
                    || h_del != b.hover_del
                {
                    b.hover_hdr_all = h_all;
                    b.hover_hdr_clear = h_clr;
                    b.hover_row = h_row;
                    b.hover_del = h_del;
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            if let Ok(mut b) = rc_ref.try_borrow_mut() {
                b.tracking_mouse = false;
                b.hover_hdr_all = false;
                b.hover_hdr_clear = false;
                b.hover_row = None;
                b.hover_del = None;
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if let Ok(b) = rc_ref.try_borrow() {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let (h_all, h_clr, h_row, h_del) = b.hit_test(x, y);
                let hub = b.hub_hwnd;
                drop(b);
                if h_all {
                    let _ = PostMessageW(hub, WM_HISTORY_POPUP_CMD, WPARAM(3), LPARAM(0));
                } else if h_clr {
                    let _ = PostMessageW(hub, WM_HISTORY_POPUP_CMD, WPARAM(4), LPARAM(0));
                } else if let Some(idx) = h_del {
                    let _ = PostMessageW(hub, WM_HISTORY_POPUP_CMD, WPARAM(2), LPARAM(idx as isize));
                } else if let Some(idx) = h_row {
                    let new_tab = (GetKeyState(0x11) < 0) || (GetKeyState(0x10) < 0);
                    let packed = (idx & 0xFFFF) | if new_tab { 1 << 16 } else { 0 };
                    let _ = PostMessageW(hub, WM_HISTORY_POPUP_CMD, WPARAM(1), LPARAM(packed as isize));
                }
            }
            LRESULT(0)
        }
        windows::Win32::UI::WindowsAndMessaging::WM_NCDESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let _ = Rc::from_raw(ptr as *const RefCell<PopupInner>);
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_history_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "rusthub_hist_test_{name}_{}_{}.json",
            std::process::id(),
            now_epoch_ms()
        ))
    }

    #[test]
    fn history_ranks_frequently_visited_urls_first_and_merges_root_urls() {
        let path = temp_history_path("rank");
        let mut h = BrowsingHistory::load_from(path.clone());

        h.record_visit("https://github.com/rust-lang/rust", "Rust GitHub", true);
        h.record_visit("https://www.youtube.com", "YouTube", true);
        h.record_visit("https://www.youtube.com/", "YouTube", true);
        h.record_visit("https://www.youtube.com/", "YouTube", true);
        h.record_visit("https://vnexpress.net/", "Tin tức VnExpress", true);
        h.record_visit("https://vnexpress.net/", "Tin tức VnExpress", true);

        // Empty query puts highest-frequency sites at top (YouTube 3x -> VnExpress 2x -> GitHub 1x)
        let top_empty = h.suggest("", 8);
        assert_eq!(top_empty.len(), 3);
        assert_eq!(top_empty[0].url, "https://www.youtube.com/");
        assert_eq!(top_empty[0].visit_count, 3);
        assert_eq!(top_empty[1].url, "https://vnexpress.net/");
        assert_eq!(top_empty[1].visit_count, 2);

        // Diacritic-insensitive Vietnamese search matches "Tin tức"
        let vn_match = h.suggest("tin tuc", 8);
        assert_eq!(vn_match.len(), 1);
        assert_eq!(vn_match[0].url, "https://vnexpress.net/");

        // Matching multiple sites still puts higher visit_count first
        h.record_visit("https://music.youtube.com/", "YT Music", true);
        h.record_visit("https://www.youtube.com/watch?v=abc", "Video ABC", true);
        let yt_match = h.suggest("youtube", 8);
        assert_eq!(yt_match[0].url, "https://www.youtube.com/");
        assert_eq!(yt_match[0].visit_count, 3);

        // Integrated Edge History page queries (recent vs top frequency + total_count + relative time)
        assert_eq!(h.total_count(), 5);
        let top_page = h.list_for_page("", true, 10);
        assert_eq!(top_page[0].url, "https://www.youtube.com/");
        let filtered_page = h.list_for_page("tin tuc", false, 10);
        assert_eq!(filtered_page.len(), 1);
        assert_eq!(filtered_page[0].url, "https://vnexpress.net/");
        assert_eq!(format_relative_time(0), "-");
        assert_eq!(format_relative_time(now_epoch_ms()), "Vừa xong");

        // Persist + reload + delete + clear
        h.save();
        let mut h2 = BrowsingHistory::load_from(path.clone());
        assert_eq!(h2.all_sorted_by_frequency()[0].visit_count, 3);
        assert!(h2.remove_url("https://www.youtube.com"));
        assert!(!h2.suggest("www.youtube.com/", 8).iter().any(|e| e.url == "https://www.youtube.com/"));
        h2.clear();
        assert!(h2.suggest("", 8).is_empty());
        let _ = fs::remove_file(path);
    }
}
