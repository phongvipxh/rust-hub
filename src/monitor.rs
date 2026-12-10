use crate::d2d::{frect, mk_rect, pt_in_rect, r2f, D2dTheme};
use crate::sys::{
    adjust_window_rect_for_dpi, apply_dwm_dark_chrome, get_pid_memory_and_cpu,
    monitor_work_area_for_window, to_wide, window_dpi, ProcessTreeMap, DWMWCP_ROUND,
};
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::mem::size_of;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use windows::core::{PCWSTR, w};
use windows::Win32::Foundation::{COLORREF, FreeLibrary, HMODULE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, ID2D1SolidColorBrush,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE,
    D2D1_RENDER_TARGET_USAGE_GDI_COMPATIBLE, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, CreateSolidBrush, DeleteDC,
    DeleteObject, EndPaint, InvalidateRect, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, PAINTSTRUCT, SRCCOPY,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE,
};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetWindowLongPtrW, IsWindow,
    LoadCursorW, PostMessageW, RegisterClassExW, SetForegroundWindow, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA, IDC_ARROW, MINMAXINFO,
    SWP_NOACTIVATE, SWP_NOZORDER, SW_SHOW, WM_CLOSE, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND,
    WM_GETMINMAXINFO, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_SIZE,
    WM_USER, WNDCLASSEXW, WS_CAPTION, WS_CLIPCHILDREN, WS_EX_TOOLWINDOW, WS_POPUP, WS_SYSMENU,
    WS_THICKFRAME,
};

pub const WM_MONITOR_REFRESH_TARGETS: u32 = WM_USER + 240;
pub const WM_MONITOR_ACTION: u32 = WM_USER + 241;
pub const WM_MONITOR_CLOSED: u32 = WM_USER + 242;
const WM_MONITOR_SNAP: u32 = WM_USER + 243;

pub const MONITOR_ACT_TRIM_RAM: usize = 1;
pub const MONITOR_ACT_SLEEP_BG: usize = 2;

#[derive(Clone, Default)]
pub struct MonitorWebTabTarget {
    pub name: String,
    pub frame_id: u32,
    pub is_active: bool,
    pub is_playing_audio: bool,
    pub is_sleeping: bool,
}

#[derive(Clone, Default)]
pub struct MonitorNativeTabTarget {
    pub name: String,
    pub child_pid: u32,
    pub is_active: bool,
    pub is_playing_audio: bool,
    pub is_sleeping: bool,
    pub uses_shared_wv2: bool,
}

#[derive(Clone, Default)]
pub struct MonitorTargets {
    pub hub_pid: u32,
    pub shared_wv2_bpid: u32,
    /// `(pid, COREWEBVIEW2_PROCESS_KIND.0, associated_frame_ids)`
    pub wv2_procs: Vec<(u32, i32, Vec<u32>)>,
    pub web_tabs: Vec<MonitorWebTabTarget>,
    pub native_tabs: Vec<MonitorNativeTabTarget>,
    pub yt_codec_mode: String,
    pub optimize_media: bool,
}

#[derive(Clone, Default)]
pub struct MonitorRow {
    pub label: String,
    pub role: String,
    pub status: String,
    /// 0=muted/normal, 1=active/green, 2=sleeping/blue, 3=audio/cyan, 4=warn/amber
    pub status_kind: u8,
    pub pid_count: usize,
    pub ws_bytes: u64,
    pub priv_bytes: u64,
    pub cpu_pct: f64,
    pub gpu_3d_pct: f64,
    pub gpu_dec_pct: f64,
    pub vram_bytes: u64,
}

#[derive(Clone, Default)]
pub struct MonitorSnapshot {
    pub total_ws_bytes: u64,
    pub total_priv_bytes: u64,
    pub total_cpu_pct: f64,
    pub total_gpu_3d_pct: f64,
    pub total_gpu_dec_pct: f64,
    pub total_vram_bytes: u64,
    pub total_shared_gpu_bytes: u64,
    pub pdh_gpu_ok: bool,
    pub health_note: String,
    pub rows: Vec<MonitorRow>,
}

// --- Dynamic Windows PDH (`pdh.dll`) GPU Engine & GPU Process Memory Sampler ---

const PDH_FMT_DOUBLE: u32 = 0x0000_0200;
const PDH_FMT_LARGE: u32 = 0x0000_0400;
const PDH_FMT_NOCAP100: u32 = 0x0000_8000;
const PDH_MORE_DATA: u32 = 0x8000_07D2;

#[repr(C)]
struct PdhFmtCounterValueItemW {
    sz_name: *mut u16,
    c_status: u32,
    _pad: u32,
    value: u64,
}

type PdhOpenQueryWFn = unsafe extern "system" fn(PCWSTR, usize, *mut isize) -> u32;
type PdhAddEnglishCounterWFn = unsafe extern "system" fn(isize, PCWSTR, usize, *mut isize) -> u32;
type PdhCollectQueryDataFn = unsafe extern "system" fn(isize) -> u32;
type PdhGetFormattedCounterArrayWFn =
    unsafe extern "system" fn(isize, u32, *mut u32, *mut u32, *mut u8) -> u32;
type PdhCloseQueryFn = unsafe extern "system" fn(isize) -> u32;

#[derive(Clone, Copy, Default)]
struct GpuPidStats {
    gpu_3d_pct: f64,
    gpu_dec_pct: f64,
    vram_dedicated: u64,
    vram_shared: u64,
}

struct PdhGpuSampler {
    dll: HMODULE,
    query: isize,
    c_eng: isize,
    c_ded: isize,
    c_shr: isize,
    collect_fn: PdhCollectQueryDataFn,
    get_arr_fn: PdhGetFormattedCounterArrayWFn,
    close_fn: PdhCloseQueryFn,
}

impl PdhGpuSampler {
    fn new() -> Option<Self> {
        unsafe {
            let dll = LoadLibraryW(w!("pdh.dll")).ok()?;
            let open_p = GetProcAddress(dll, windows::core::s!("PdhOpenQueryW"));
            let add_p = GetProcAddress(dll, windows::core::s!("PdhAddEnglishCounterW"));
            let col_p = GetProcAddress(dll, windows::core::s!("PdhCollectQueryData"));
            let arr_p = GetProcAddress(dll, windows::core::s!("PdhGetFormattedCounterArrayW"));
            let cls_p = GetProcAddress(dll, windows::core::s!("PdhCloseQuery"));
            let (Some(open_p), Some(add_p), Some(col_p), Some(arr_p), Some(cls_p)) =
                (open_p, add_p, col_p, arr_p, cls_p)
            else {
                let _ = FreeLibrary(dll);
                return None;
            };
            let open_fn: PdhOpenQueryWFn = std::mem::transmute(open_p);
            let add_fn: PdhAddEnglishCounterWFn = std::mem::transmute(add_p);
            let collect_fn: PdhCollectQueryDataFn = std::mem::transmute(col_p);
            let get_arr_fn: PdhGetFormattedCounterArrayWFn = std::mem::transmute(arr_p);
            let close_fn: PdhCloseQueryFn = std::mem::transmute(cls_p);

            let mut query: isize = 0;
            if open_fn(PCWSTR::null(), 0, &mut query) != 0 || query == 0 {
                let _ = FreeLibrary(dll);
                return None;
            }
            let p_eng = to_wide("\\GPU Engine(*)\\Utilization Percentage");
            let p_ded = to_wide("\\GPU Process Memory(*)\\Dedicated Usage");
            let p_shr = to_wide("\\GPU Process Memory(*)\\Shared Usage");
            let mut c_eng = 0isize;
            let mut c_ded = 0isize;
            let mut c_shr = 0isize;
            let _ = add_fn(query, PCWSTR(p_eng.as_ptr()), 0, &mut c_eng);
            let _ = add_fn(query, PCWSTR(p_ded.as_ptr()), 0, &mut c_ded);
            let _ = add_fn(query, PCWSTR(p_shr.as_ptr()), 0, &mut c_shr);
            if c_eng == 0 && c_ded == 0 && c_shr == 0 {
                let _ = close_fn(query);
                let _ = FreeLibrary(dll);
                return None;
            }
            // Prime baseline sample (rate counters require 2 samples)
            let _ = collect_fn(query);
            Some(Self {
                dll,
                query,
                c_eng,
                c_ded,
                c_shr,
                collect_fn,
                get_arr_fn,
                close_fn,
            })
        }
    }

    fn collect(&self) -> HashMap<u32, GpuPidStats> {
        let mut out: HashMap<u32, GpuPidStats> = HashMap::new();
        unsafe {
            if (self.collect_fn)(self.query) != 0 {
                return out;
            }
            if self.c_eng != 0 {
                self.read_array(self.c_eng, PDH_FMT_DOUBLE | PDH_FMT_NOCAP100, |name, val_bits| {
                    let pct = f64::from_bits(val_bits);
                    if !pct.is_finite() || pct <= 0.0 {
                        return;
                    }
                    if let Some((pid, eng_kind)) = parse_gpu_instance_name(name) {
                        let e = out.entry(pid).or_default();
                        match eng_kind {
                            1 => e.gpu_dec_pct += pct,
                            _ => e.gpu_3d_pct += pct,
                        }
                    }
                });
            }
            if self.c_ded != 0 {
                self.read_array(self.c_ded, PDH_FMT_LARGE, |name, val_bits| {
                    let bytes = (val_bits as i64).max(0) as u64;
                    if bytes == 0 {
                        return;
                    }
                    if let Some((pid, _)) = parse_gpu_instance_name(name) {
                        let e = out.entry(pid).or_default();
                        e.vram_dedicated = e.vram_dedicated.saturating_add(bytes);
                    }
                });
            }
            if self.c_shr != 0 {
                self.read_array(self.c_shr, PDH_FMT_LARGE, |name, val_bits| {
                    let bytes = (val_bits as i64).max(0) as u64;
                    if bytes == 0 {
                        return;
                    }
                    if let Some((pid, _)) = parse_gpu_instance_name(name) {
                        let e = out.entry(pid).or_default();
                        e.vram_shared = e.vram_shared.saturating_add(bytes);
                    }
                });
            }
        }
        out
    }

    unsafe fn read_array<F: FnMut(&str, u64)>(&self, counter: isize, fmt: u32, mut f: F) {
        let mut buf_size = 0u32;
        let mut item_count = 0u32;
        let rc = (self.get_arr_fn)(counter, fmt, &mut buf_size, &mut item_count, std::ptr::null_mut());
        if rc != PDH_MORE_DATA || buf_size == 0 || buf_size > 16 * 1024 * 1024 {
            return;
        }
        let u64_len = (buf_size as usize + 7) / 8;
        let mut storage: Vec<u64> = vec![0u64; u64_len];
        let mut actual_size = (u64_len * 8) as u32;
        let rc2 = (self.get_arr_fn)(
            counter,
            fmt,
            &mut actual_size,
            &mut item_count,
            storage.as_mut_ptr() as *mut u8,
        );
        if rc2 != 0 || item_count == 0 {
            return;
        }
        let max_items = (u64_len * 8) / size_of::<PdhFmtCounterValueItemW>();
        let n = (item_count as usize).min(max_items);
        let items = std::slice::from_raw_parts(
            storage.as_ptr() as *const PdhFmtCounterValueItemW,
            n,
        );
        for it in items {
            if it.c_status != 0 || it.sz_name.is_null() {
                continue;
            }
            let mut len = 0usize;
            while len < 260 && *it.sz_name.add(len) != 0 {
                len += 1;
            }
            let name = String::from_utf16_lossy(std::slice::from_raw_parts(it.sz_name, len));
            f(&name, it.value);
        }
    }
}

impl Drop for PdhGpuSampler {
    fn drop(&mut self) {
        unsafe {
            if self.query != 0 {
                let _ = (self.close_fn)(self.query);
                self.query = 0;
            }
            if !self.dll.0.is_null() {
                let _ = FreeLibrary(self.dll);
                self.dll = HMODULE::default();
            }
        }
    }
}

/// Parses Windows PDH GPU instance names like `pid_20392_luid_0x00000000_0x000107dc_phys_0_eng_2_engtype_VideoDecode`.
/// Returns `(pid, engine_kind)` where `engine_kind`: `1` = VideoDecode/VideoProcessing, `0` = 3D/Copy/Other.
fn parse_gpu_instance_name(name: &str) -> Option<(u32, u8)> {
    let low = name.to_ascii_lowercase();
    let rest = low.strip_prefix("pid_")?;
    let end = rest.find('_').unwrap_or(rest.len());
    let pid: u32 = rest[..end].parse().ok()?;
    if pid == 0 {
        return None;
    }
    let kind = if low.contains("engtype_videodecode") || low.contains("engtype_videoprocessing") {
        1
    } else {
        0
    };
    Some((pid, kind))
}

fn collect_snapshot(
    targets: &MonitorTargets,
    gpu_map: &HashMap<u32, GpuPidStats>,
    pdh_gpu_ok: bool,
    prev_cpu: &mut HashMap<u32, u64>,
    wall_dt_100ns: f64,
    num_cpus: f64,
) -> MonitorSnapshot {
    let pmap = ProcessTreeMap::capture();
    let mut snap = MonitorSnapshot {
        pdh_gpu_ok,
        ..Default::default()
    };

    let mut cur_cpu: HashMap<u32, u64> = HashMap::new();
    let measure_pid = |pid: u32,
                           prev_cpu: &HashMap<u32, u64>,
                           cur_cpu: &mut HashMap<u32, u64>|
     -> (u64, u64, f64, GpuPidStats) {
        let (ws, priv_b, cpu_pct) = if let Some((ws, pb, c100)) = get_pid_memory_and_cpu(pid) {
            cur_cpu.insert(pid, c100);
            let pct = if wall_dt_100ns > 1.0 {
                if let Some(&prev) = prev_cpu.get(&pid) {
                    let d = c100.saturating_sub(prev) as f64;
                    ((d / (wall_dt_100ns * num_cpus)) * 100.0).clamp(0.0, 100.0)
                } else {
                    0.0
                }
            } else {
                0.0
            };
            (ws, pb, pct)
        } else {
            (0, 0, 0.0)
        };
        let gst = gpu_map.get(&pid).copied().unwrap_or_default();
        (ws, priv_b, cpu_pct, gst)
    };

    let mut seen_pids: HashSet<u32> = HashSet::new();

    // 1. RustHub host process
    if targets.hub_pid != 0 {
        seen_pids.insert(targets.hub_pid);
        let (ws, pb, cpu, gst) = measure_pid(targets.hub_pid, prev_cpu, &mut cur_cpu);
        snap.rows.push(MonitorRow {
            label: "RustHub (Host UI)".into(),
            role: "Win32 · Direct2D SW".into(),
            status: "Hoạt động".into(),
            status_kind: 1,
            pid_count: 1,
            ws_bytes: ws,
            priv_bytes: pb,
            cpu_pct: cpu,
            gpu_3d_pct: gst.gpu_3d_pct,
            gpu_dec_pct: gst.gpu_dec_pct,
            vram_bytes: gst.vram_dedicated,
        });
    }

    // 2. Shared WebView2 processes
    let mut wv2_all_pids: HashSet<u32> = HashSet::new();
    if targets.shared_wv2_bpid != 0 {
        for p in pmap.pids_under(targets.shared_wv2_bpid) {
            wv2_all_pids.insert(p);
        }
    }
    for &(p, _, _) in &targets.wv2_procs {
        if p != 0 {
            wv2_all_pids.insert(p);
        }
    }

    if !wv2_all_pids.is_empty() {
        let mut gpu_pids: Vec<u32> = Vec::new();
        let mut core_pids: Vec<u32> = Vec::new();
        let mut renderer_entries: Vec<(u32, Vec<u32>)> = Vec::new();

        for &(pid, kind, ref fids) in &targets.wv2_procs {
            if pid == 0 || seen_pids.contains(&pid) {
                continue;
            }
            match kind {
                4 => gpu_pids.push(pid), // COREWEBVIEW2_PROCESS_KIND_GPU
                1 => renderer_entries.push((pid, fids.clone())), // COREWEBVIEW2_PROCESS_KIND_RENDERER
                _ => core_pids.push(pid),
            }
            seen_pids.insert(pid);
        }
        for &pid in &wv2_all_pids {
            if !seen_pids.contains(&pid) {
                core_pids.push(pid);
                seen_pids.insert(pid);
            }
        }

        // 2a. WebView2 GPU Process
        if !gpu_pids.is_empty() {
            let mut row = MonitorRow {
                label: "WebView2 · GPU Process".into(),
                role: "Giải mã Video & Dựng hình".into(),
                status: "Phần cứng".into(),
                status_kind: 1,
                pid_count: gpu_pids.len(),
                ..Default::default()
            };
            for pid in gpu_pids {
                let (ws, pb, cpu, gst) = measure_pid(pid, prev_cpu, &mut cur_cpu);
                row.ws_bytes += ws;
                row.priv_bytes += pb;
                row.cpu_pct += cpu;
                row.gpu_3d_pct += gst.gpu_3d_pct;
                row.gpu_dec_pct += gst.gpu_dec_pct;
                row.vram_bytes += gst.vram_dedicated;
                snap.total_shared_gpu_bytes += gst.vram_shared;
            }
            if row.gpu_dec_pct >= 1.0 {
                row.status = format!("Decode {:.0}%", row.gpu_dec_pct);
                row.status_kind = 3;
            }
            snap.rows.push(row);
        }

        // 2b. WebView2 Browser + Network/Audio Utility
        if !core_pids.is_empty() {
            let mut row = MonitorRow {
                label: "WebView2 · Browser & Mạng".into(),
                role: format!("{} tiến trình dùng chung", core_pids.len()),
                status: "Gộp 1 nhân".into(),
                status_kind: 0,
                pid_count: core_pids.len(),
                ..Default::default()
            };
            for pid in core_pids {
                let (ws, pb, cpu, gst) = measure_pid(pid, prev_cpu, &mut cur_cpu);
                row.ws_bytes += ws;
                row.priv_bytes += pb;
                row.cpu_pct += cpu;
                row.gpu_3d_pct += gst.gpu_3d_pct;
                row.gpu_dec_pct += gst.gpu_dec_pct;
                row.vram_bytes += gst.vram_dedicated;
                snap.total_shared_gpu_bytes += gst.vram_shared;
            }
            snap.rows.push(row);
        }

        // 2c. Per-Renderer rows mapped cleanly to open Web tabs
        let mut r_rows: Vec<MonitorRow> = Vec::new();
        for (pid, fids) in renderer_entries {
            let (ws, pb, cpu, gst) = measure_pid(pid, prev_cpu, &mut cur_cpu);
            let matched: Vec<&MonitorWebTabTarget> = targets
                .web_tabs
                .iter()
                .filter(|t| t.frame_id != 0 && fids.contains(&t.frame_id))
                .collect();
            let (label, status, skind) = if matched.is_empty() {
                (
                    format!("WebView2 · Renderer #{pid}"),
                    if ws < 25 * 1024 * 1024 {
                        "Nền · Nhẹ".into()
                    } else {
                        "Nền · EcoQoS".into()
                    },
                    0u8,
                )
            } else {
                let names: Vec<&str> = matched.iter().map(|t| t.name.as_str()).collect();
                let any_active = matched.iter().any(|t| t.is_active);
                let any_audio = matched.iter().any(|t| t.is_playing_audio);
                let all_sleep = matched.iter().all(|t| t.is_sleeping);
                let (st, sk) = if any_active {
                    ("Đang xem".into(), 1)
                } else if any_audio {
                    ("Phát âm thanh".into(), 3)
                } else if all_sleep {
                    ("Đang ngủ · 0% CPU".into(), 2)
                } else {
                    ("Nền · EcoQoS".into(), 0)
                };
                (names.join(" + "), st, sk)
            };
            snap.total_shared_gpu_bytes += gst.vram_shared;
            r_rows.push(MonitorRow {
                label,
                role: "WebView2 Tab".into(),
                status,
                status_kind: skind,
                pid_count: 1,
                ws_bytes: ws,
                priv_bytes: pb,
                cpu_pct: cpu,
                gpu_3d_pct: gst.gpu_3d_pct,
                gpu_dec_pct: gst.gpu_dec_pct,
                vram_bytes: gst.vram_dedicated,
            });
        }
        r_rows.sort_by(|a, b| b.priv_bytes.cmp(&a.priv_bytes));
        snap.rows.extend(r_rows);
    }

    // 3. Docked Native Apps
    for nt in &targets.native_tabs {
        if nt.child_pid == 0 {
            continue;
        }
        let pids = pmap.pids_under_filtered(nt.child_pid, nt.uses_shared_wv2);
        let mut row = MonitorRow {
            label: nt.name.clone(),
            role: "App Native".into(),
            status: if nt.is_active {
                "Đang xem".into()
            } else if nt.is_playing_audio {
                "Phát nhạc".into()
            } else if nt.is_sleeping {
                "Đang ngủ".into()
            } else {
                "Nền · EcoQoS".into()
            },
            status_kind: if nt.is_active {
                1
            } else if nt.is_playing_audio {
                3
            } else if nt.is_sleeping {
                2
            } else {
                0
            },
            ..Default::default()
        };
        for pid in pids {
            if seen_pids.contains(&pid) {
                continue;
            }
            seen_pids.insert(pid);
            row.pid_count += 1;
            let (ws, pb, cpu, gst) = measure_pid(pid, prev_cpu, &mut cur_cpu);
            row.ws_bytes += ws;
            row.priv_bytes += pb;
            row.cpu_pct += cpu;
            row.gpu_3d_pct += gst.gpu_3d_pct;
            row.gpu_dec_pct += gst.gpu_dec_pct;
            row.vram_bytes += gst.vram_dedicated;
            snap.total_shared_gpu_bytes += gst.vram_shared;
        }
        if row.pid_count > 0 {
            snap.rows.push(row);
        }
    }

    // Compute totals across all rows
    for r in &snap.rows {
        snap.total_ws_bytes = snap.total_ws_bytes.saturating_add(r.ws_bytes);
        snap.total_priv_bytes = snap.total_priv_bytes.saturating_add(r.priv_bytes);
        snap.total_cpu_pct += r.cpu_pct;
        snap.total_gpu_3d_pct += r.gpu_3d_pct;
        snap.total_gpu_dec_pct += r.gpu_dec_pct;
        snap.total_vram_bytes = snap.total_vram_bytes.saturating_add(r.vram_bytes);
    }
    snap.total_cpu_pct = snap.total_cpu_pct.clamp(0.0, 100.0);
    snap.total_gpu_3d_pct = snap.total_gpu_3d_pct.clamp(0.0, 100.0);
    snap.total_gpu_dec_pct = snap.total_gpu_dec_pct.clamp(0.0, 100.0);

    // Build real-time optimization diagnostic line
    let sleeping_cnt = targets.web_tabs.iter().filter(|t| t.is_sleeping).count()
        + targets.native_tabs.iter().filter(|t| t.is_sleeping).count();
    let total_tabs = targets.web_tabs.len() + targets.native_tabs.len();
    if !targets.yt_codec_mode.eq_ignore_ascii_case("Auto") && !targets.yt_codec_mode.is_empty() {
        snap.health_note = format!(
            "Lưu ý: Codec YouTube đang đặt {} (có thể giới hạn độ phân giải) · Vào Cài đặt chọn Auto để GPU giải mã VP9/AV1 sắc nét nhất.",
            targets.yt_codec_mode
        );
    } else if !targets.optimize_media {
        snap.health_note =
            "Tối ưu media đang tắt — bật trong Cài đặt để dừng video ngoài khung nhìn và đóng băng animation nền.".into();
    } else if snap.total_gpu_dec_pct >= 1.0 {
        snap.health_note = format!(
            "Tối ưu tốt · GPU Video Decode phần cứng đang chạy ({:.0}%) · {}/{} tab đang ngủ tiết kiệm tài nguyên.",
            snap.total_gpu_dec_pct, sleeping_cnt, total_tabs
        );
    } else {
        snap.health_note = format!(
            "Tối ưu tốt · Host dùng 0 MB VRAM · {}/{} tab đang ngủ · Bấm nút bên dưới để giải phóng RAM tức thì.",
            sleeping_cnt, total_tabs
        );
    }

    *prev_cpu = cur_cpu;
    snap
}

// --- Non-Modal Software Direct2D Resource Monitor Window ---

struct MonitorRenderCtx {
    _d2d: ID2D1Factory,
    rt: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    fmt_title: IDWriteTextFormat,
    fmt_card_val: IDWriteTextFormat,
    fmt_card_lbl: IDWriteTextFormat,
    fmt_head: IDWriteTextFormat,
    fmt_row_bold: IDWriteTextFormat,
    fmt_row: IDWriteTextFormat,
    fmt_num: IDWriteTextFormat,
    fmt_badge: IDWriteTextFormat,
    fmt_btn: IDWriteTextFormat,
    mem_dc: HDC,
    dib: HBITMAP,
    old_obj: HGDIOBJ,
    buf_w: i32,
    buf_h: i32,
}

impl MonitorRenderCtx {
    fn new() -> Option<Self> {
        unsafe {
            let d2d: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
            let dwrite: IDWriteFactory =
                DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_GDI_COMPATIBLE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let rt = d2d.CreateDCRenderTarget(&props).ok()?;
            let brush = rt.CreateSolidColorBrush(&D2dTheme::TEXT_PRIMARY, None).ok()?;
            let mem_dc = CreateCompatibleDC(HDC::default());
            if mem_dc.0.is_null() {
                return None;
            }
            Some(Self {
                _d2d: d2d,
                rt,
                brush,
                fmt_title: make_mon_fmt(&dwrite, DWRITE_FONT_WEIGHT_BOLD, 15.0, 0)?,
                fmt_card_val: make_mon_fmt(&dwrite, DWRITE_FONT_WEIGHT_BOLD, 17.5, 0)?,
                fmt_card_lbl: make_mon_fmt(&dwrite, DWRITE_FONT_WEIGHT_NORMAL, 11.0, 0)?,
                fmt_head: make_mon_fmt(&dwrite, DWRITE_FONT_WEIGHT_SEMI_BOLD, 11.0, 0)?,
                fmt_row_bold: make_mon_fmt(&dwrite, DWRITE_FONT_WEIGHT_SEMI_BOLD, 12.2, 0)?,
                fmt_row: make_mon_fmt(&dwrite, DWRITE_FONT_WEIGHT_NORMAL, 11.5, 0)?,
                fmt_num: make_mon_fmt(&dwrite, DWRITE_FONT_WEIGHT_SEMI_BOLD, 11.8, 2)?,
                fmt_badge: make_mon_fmt(&dwrite, DWRITE_FONT_WEIGHT_SEMI_BOLD, 10.5, 1)?,
                fmt_btn: make_mon_fmt(&dwrite, DWRITE_FONT_WEIGHT_SEMI_BOLD, 12.0, 1)?,
                mem_dc,
                dib: HBITMAP::default(),
                old_obj: HGDIOBJ::default(),
                buf_w: 0,
                buf_h: 0,
            })
        }
    }

    fn ensure_buf(&mut self, w: i32, h: i32) -> bool {
        let w = w.max(1);
        let h = h.max(1);
        if self.buf_w == w && self.buf_h == h && !self.dib.0.is_null() {
            return true;
        }
        unsafe {
            if !self.old_obj.0.is_null() {
                SelectObject(self.mem_dc, self.old_obj);
                self.old_obj = HGDIOBJ::default();
            }
            if !self.dib.0.is_null() {
                let _ = DeleteObject(self.dib);
                self.dib = HBITMAP::default();
            }
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let Ok(bmp) = CreateDIBSection(self.mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
                return false;
            };
            self.old_obj = SelectObject(self.mem_dc, bmp);
            self.dib = bmp;
            self.buf_w = w;
            self.buf_h = h;
            true
        }
    }

    unsafe fn fill_rrect(&self, r: D2D_RECT_F, rad: f32, col: D2D1_COLOR_F) {
        self.brush.SetColor(&col);
        self.rt.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: r,
                radiusX: rad,
                radiusY: rad,
            },
            &self.brush,
        );
    }

    unsafe fn draw_rrect(&self, r: D2D_RECT_F, rad: f32, col: D2D1_COLOR_F, stroke: f32) {
        self.brush.SetColor(&col);
        self.rt.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: r,
                radiusX: rad,
                radiusY: rad,
            },
            &self.brush,
            stroke,
            None,
        );
    }

    unsafe fn draw_line(&self, x1: f32, y1: f32, x2: f32, y2: f32, col: D2D1_COLOR_F, stroke: f32) {
        self.brush.SetColor(&col);
        self.rt.DrawLine(
            D2D_POINT_2F { x: x1, y: y1 },
            D2D_POINT_2F { x: x2, y: y2 },
            &self.brush,
            stroke,
            None,
        );
    }

    unsafe fn draw_txt(&self, text: &str, fmt: &IDWriteTextFormat, r: D2D_RECT_F, col: D2D1_COLOR_F) {
        let w: Vec<u16> = text.encode_utf16().collect();
        self.brush.SetColor(&col);
        self.rt.DrawText(
            &w,
            fmt,
            &r,
            &self.brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }
}

impl Drop for MonitorRenderCtx {
    fn drop(&mut self) {
        unsafe {
            if !self.old_obj.0.is_null() {
                SelectObject(self.mem_dc, self.old_obj);
            }
            if !self.dib.0.is_null() {
                let _ = DeleteObject(self.dib);
            }
            if !self.mem_dc.0.is_null() {
                let _ = DeleteDC(self.mem_dc);
            }
        }
    }
}

unsafe fn make_mon_fmt(
    dwrite: &IDWriteFactory,
    weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
    size: f32,
    align: u8,
) -> Option<IDWriteTextFormat> {
    let fam = to_wide("Segoe UI Variable Text");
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
    let _ = fmt.SetTextAlignment(match align {
        1 => DWRITE_TEXT_ALIGNMENT_CENTER,
        2 => DWRITE_TEXT_ALIGNMENT_TRAILING,
        _ => DWRITE_TEXT_ALIGNMENT_LEADING,
    });
    let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
    let trim = DWRITE_TRIMMING {
        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
        delimiter: 0,
        delimiterCount: 0,
    };
    if let Ok(el) = dwrite.CreateEllipsisTrimmingSign(&fmt) {
        let _ = fmt.SetTrimming(&trim, &el);
    }
    Some(fmt)
}

struct MonitorWinState {
    hub_hwnd: HWND,
    ctx: Option<MonitorRenderCtx>,
    snap: MonitorSnapshot,
    latest_snap: Arc<Mutex<Option<MonitorSnapshot>>>,
    stop: Arc<(Mutex<bool>, Condvar)>,
    scroll_y: i32,
    wheel_rem: i32,
    hover_btn: Option<usize>,
    btn_trim: RECT,
    btn_sleep: RECT,
    action_notice: String,
    action_notice_until: Option<Instant>,
    tracking_mouse: bool,
}

fn fmt_mb_exact(bytes: u64) -> String {
    let mb = bytes as f64 / (1024.0 * 1024.0);
    if mb >= 1024.0 {
        format!("{:.2} GB", mb / 1024.0)
    } else if mb >= 100.0 {
        format!("{:.0} MB", mb)
    } else {
        format!("{:.1} MB", mb)
    }
}

fn paint_monitor(hwnd: HWND, st: &mut MonitorWinState) {
    unsafe {
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        let phys_w = (rc.right - rc.left).max(1);
        let phys_h = (rc.bottom - rc.top).max(1);
        let dpi = window_dpi(hwnd);
        let scale = dpi / 96.0;
        let w = phys_w as f32 / scale;
        let h = phys_h as f32 / scale;

        if st.ctx.is_none() {
            st.ctx = MonitorRenderCtx::new();
        }
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(hwnd, &mut ps);
        let Some(ref mut ctx) = st.ctx else {
            let _ = EndPaint(hwnd, &ps);
            return;
        };
        if !ctx.ensure_buf(phys_w, phys_h) {
            let _ = EndPaint(hwnd, &ps);
            return;
        }
        let bind_rc = RECT {
            left: 0,
            top: 0,
            right: phys_w,
            bottom: phys_h,
        };
        if ctx.rt.BindDC(ctx.mem_dc, &bind_rc).is_err() {
            let _ = EndPaint(hwnd, &ps);
            return;
        }
        ctx.rt.SetDpi(dpi, dpi);
        ctx.rt.BeginDraw();
        ctx.rt.Clear(Some(&D2dTheme::BG_CANVAS));

        let pad = 16.0f32;
        let cw = (w - pad * 2.0).max(200.0);

        // Header
        ctx.draw_txt(
            "Theo dõi Tài nguyên Thực tế (RAM · CPU · GPU)",
            &ctx.fmt_title,
            frect(pad, 10.0, pad + cw - 110.0, 34.0),
            D2dTheme::TEXT_PRIMARY,
        );
        ctx.draw_txt(
            "Cập nhật mỗi 1s",
            &ctx.fmt_card_lbl,
            frect(pad + cw - 110.0, 12.0, pad + cw, 34.0),
            D2dTheme::TEXT_MUTED,
        );

        // 4 Summary Metric Cards
        let card_y = 40.0f32;
        let card_h = 62.0f32;
        let gap = 10.0f32;
        let card_w = (cw - gap * 3.0) / 4.0;
        let gpu_max = st.snap.total_gpu_3d_pct.max(st.snap.total_gpu_dec_pct);
        let cards: [(&str, String, String, D2D1_COLOR_F); 4] = [
            (
                "RAM THỰC (PRIVATE)",
                fmt_mb_exact(st.snap.total_priv_bytes),
                format!("WS: {}", fmt_mb_exact(st.snap.total_ws_bytes)),
                D2dTheme::PRIMARY_BG_HOVER,
            ),
            (
                "CPU TỔNG",
                format!("{:.1}%", st.snap.total_cpu_pct),
                format!("{} nhóm tiến trình", st.snap.rows.len()),
                if st.snap.total_cpu_pct > 25.0 {
                    D2dTheme::rgb(244, 184, 72)
                } else {
                    D2dTheme::DOT_LIVE
                },
            ),
            (
                "GPU (3D / DECODE)",
                if st.snap.pdh_gpu_ok {
                    format!("{:.1}%", gpu_max)
                } else {
                    "N/A".into()
                },
                format!(
                    "3D {:.0}% · Dec {:.0}%",
                    st.snap.total_gpu_3d_pct, st.snap.total_gpu_dec_pct
                ),
                D2dTheme::DOT_WEB,
            ),
            (
                "GPU VRAM",
                if st.snap.pdh_gpu_ok {
                    fmt_mb_exact(st.snap.total_vram_bytes)
                } else {
                    "N/A".into()
                },
                format!("Shared: {}", fmt_mb_exact(st.snap.total_shared_gpu_bytes)),
                D2dTheme::rgb(174, 148, 246),
            ),
        ];
        for (i, (lbl, val, sub, accent)) in cards.iter().enumerate() {
            let x = pad + (card_w + gap) * i as f32;
            let cr = frect(x, card_y, x + card_w, card_y + card_h);
            ctx.fill_rrect(cr, 8.0, D2dTheme::BG_SURFACE);
            ctx.draw_rrect(cr, 8.0, D2dTheme::BORDER_HAIRLINE, 1.0);
            ctx.draw_txt(lbl, &ctx.fmt_card_lbl, frect(x + 10.0, card_y + 5.0, x + card_w - 8.0, card_y + 20.0), D2dTheme::TEXT_MUTED);
            ctx.draw_txt(val, &ctx.fmt_card_val, frect(x + 10.0, card_y + 20.0, x + card_w - 8.0, card_y + 43.0), *accent);
            ctx.draw_txt(sub, &ctx.fmt_card_lbl, frect(x + 10.0, card_y + 43.0, x + card_w - 8.0, card_y + 58.0), D2dTheme::TEXT_SECONDARY);
        }

        // Health Note Strip
        let note_y = card_y + card_h + 10.0;
        let note_h = 28.0f32;
        let note_r = frect(pad, note_y, pad + cw, note_y + note_h);
        let note_is_warn = st.snap.health_note.starts_with("Lưu ý:");
        ctx.fill_rrect(
            note_r,
            6.0,
            if note_is_warn {
                D2dTheme::rgba(220, 152, 42, 0.16)
            } else {
                D2dTheme::rgba(46, 168, 100, 0.14)
            },
        );
        ctx.draw_txt(
            if st.snap.health_note.is_empty() {
                "Đang đo thông số RAM / CPU / GPU trực tiếp..."
            } else {
                st.snap.health_note.as_str()
            },
            &ctx.fmt_row,
            frect(pad + 10.0, note_y, pad + cw - 10.0, note_y + note_h),
            if note_is_warn {
                D2dTheme::rgb(248, 200, 96)
            } else {
                D2dTheme::rgb(122, 224, 164)
            },
        );

        // Table Header
        let th_y = note_y + note_h + 10.0;
        let th_h = 24.0f32;
        let col_name_w = (cw * 0.36).max(160.0);
        let col_stat_w = 112.0f32;
        let col_ram_w = 118.0f32;
        let col_cpu_w = 56.0f32;
        let col_gpu_x = pad + col_name_w + col_stat_w + col_ram_w + col_cpu_w;
        let col_gpu_w = (pad + cw - col_gpu_x).max(96.0);

        ctx.draw_txt("Ứng dụng / Tiến trình", &ctx.fmt_head, frect(pad + 8.0, th_y, pad + col_name_w, th_y + th_h), D2dTheme::TEXT_MUTED);
        ctx.draw_txt("Trạng thái", &ctx.fmt_head, frect(pad + col_name_w, th_y, pad + col_name_w + col_stat_w, th_y + th_h), D2dTheme::TEXT_MUTED);
        ctx.draw_txt("RAM (Priv / WS)", &ctx.fmt_num, frect(pad + col_name_w + col_stat_w, th_y, pad + col_name_w + col_stat_w + col_ram_w - 6.0, th_y + th_h), D2dTheme::TEXT_MUTED);
        ctx.draw_txt("CPU", &ctx.fmt_num, frect(pad + col_name_w + col_stat_w + col_ram_w, th_y, col_gpu_x - 6.0, th_y + th_h), D2dTheme::TEXT_MUTED);
        ctx.draw_txt("GPU · VRAM", &ctx.fmt_num, frect(col_gpu_x, th_y, col_gpu_x + col_gpu_w - 8.0, th_y + th_h), D2dTheme::TEXT_MUTED);
        ctx.draw_line(pad, th_y + th_h, pad + cw, th_y + th_h, D2dTheme::BORDER_HAIRLINE, 1.0);

        // Scrollable Process Rows
        let foot_h = 50.0f32;
        let list_top = th_y + th_h + 4.0;
        let list_bot = (h - foot_h - 6.0).max(list_top + 40.0);
        let row_h = 40.0f32;
        let total_list_h = (st.snap.rows.len() as f32 * row_h) as i32;
        let max_scroll = (total_list_h - (list_bot - list_top) as i32).max(0);
        st.scroll_y = st.scroll_y.clamp(0, max_scroll);

        ctx.rt.PushAxisAlignedClip(
            &frect(pad, list_top, pad + cw, list_bot),
            windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        );
        for (i, row) in st.snap.rows.iter().enumerate() {
            let ry = list_top + (i as f32 * row_h) - st.scroll_y as f32;
            if ry + row_h < list_top || ry > list_bot {
                continue;
            }
            if i % 2 == 1 {
                ctx.fill_rrect(
                    frect(pad, ry + 1.0, pad + cw, ry + row_h - 1.0),
                    5.0,
                    D2dTheme::rgba(255, 255, 255, 0.025),
                );
            }
            // Name + Role subtitle
            ctx.draw_txt(&row.label, &ctx.fmt_row_bold, frect(pad + 8.0, ry + 3.0, pad + col_name_w - 6.0, ry + 21.0), D2dTheme::TEXT_PRIMARY);
            ctx.draw_txt(&row.role, &ctx.fmt_card_lbl, frect(pad + 8.0, ry + 21.0, pad + col_name_w - 6.0, ry + 37.0), D2dTheme::TEXT_MUTED);

            // Status pill
            let (sbg, sfg) = match row.status_kind {
                1 => (D2dTheme::rgba(46, 168, 100, 0.20), D2dTheme::rgb(112, 226, 158)),
                2 => (D2dTheme::rgba(80, 148, 240, 0.18), D2dTheme::rgb(138, 188, 255)),
                3 => (D2dTheme::rgba(56, 188, 220, 0.20), D2dTheme::rgb(116, 224, 248)),
                4 => (D2dTheme::rgba(240, 176, 56, 0.20), D2dTheme::rgb(248, 200, 96)),
                _ => (D2dTheme::BG_SURFACE, D2dTheme::TEXT_SECONDARY),
            };
            let pr = frect(pad + col_name_w, ry + 10.0, pad + col_name_w + col_stat_w - 8.0, ry + 30.0);
            ctx.fill_rrect(pr, 5.0, sbg);
            ctx.draw_txt(&row.status, &ctx.fmt_badge, pr, sfg);

            // RAM (Private / WS)
            let ram_x = pad + col_name_w + col_stat_w;
            ctx.draw_txt(&fmt_mb_exact(row.priv_bytes), &ctx.fmt_num, frect(ram_x, ry + 3.0, ram_x + col_ram_w - 6.0, ry + 21.0), D2dTheme::TEXT_PRIMARY);
            ctx.draw_txt(
                &format!("WS {}", fmt_mb_exact(row.ws_bytes)),
                &ctx.fmt_num,
                frect(ram_x, ry + 21.0, ram_x + col_ram_w - 6.0, ry + 37.0),
                D2dTheme::TEXT_MUTED,
            );

            // CPU
            let cpu_x = ram_x + col_ram_w;
            ctx.draw_txt(
                &format!("{:.1}%", row.cpu_pct),
                &ctx.fmt_num,
                frect(cpu_x, ry, col_gpu_x - 6.0, ry + row_h),
                if row.cpu_pct >= 12.0 {
                    D2dTheme::rgb(248, 200, 96)
                } else {
                    D2dTheme::TEXT_SECONDARY
                },
            );

            // GPU & VRAM
            let g_pct = row.gpu_3d_pct.max(row.gpu_dec_pct);
            let gpu_top = if g_pct >= 0.5 {
                if row.gpu_dec_pct > row.gpu_3d_pct {
                    format!("Dec {:.0}%", row.gpu_dec_pct)
                } else {
                    format!("3D {:.0}%", row.gpu_3d_pct)
                }
            } else {
                "0%".into()
            };
            let vram_str = if row.vram_bytes > 0 {
                fmt_mb_exact(row.vram_bytes)
            } else {
                "0 MB".into()
            };
            ctx.draw_txt(
                &gpu_top,
                &ctx.fmt_num,
                frect(col_gpu_x, ry + 3.0, col_gpu_x + col_gpu_w - 8.0, ry + 21.0),
                if g_pct >= 1.0 { D2dTheme::DOT_WEB } else { D2dTheme::TEXT_MUTED },
            );
            ctx.draw_txt(
                &vram_str,
                &ctx.fmt_num,
                frect(col_gpu_x, ry + 21.0, col_gpu_x + col_gpu_w - 8.0, ry + 37.0),
                if row.vram_bytes >= 128 * 1024 * 1024 {
                    D2dTheme::rgb(196, 174, 255)
                } else {
                    D2dTheme::TEXT_MUTED
                },
            );
        }
        ctx.rt.PopAxisAlignedClip();

        // Footer Action Bar
        let fy = h - foot_h;
        ctx.draw_line(0.0, fy, w, fy, D2dTheme::BORDER_HAIRLINE, 1.0);
        let btn_y = (fy + 10.0) as i32;
        let btn_h = 30;
        let b1_w = 152;
        let b2_w = 136;
        st.btn_trim = mk_rect(pad as i32, btn_y, b1_w, btn_h);
        st.btn_sleep = mk_rect(st.btn_trim.right + 10, btn_y, b2_w, btn_h);

        let b1_hov = st.hover_btn == Some(0);
        ctx.fill_rrect(
            r2f(st.btn_trim),
            6.0,
            if b1_hov { D2dTheme::PRIMARY_BG_HOVER } else { D2dTheme::PRIMARY_BG },
        );
        ctx.draw_txt("Giải phóng RAM ngay", &ctx.fmt_btn, r2f(st.btn_trim), D2dTheme::PRIMARY_FG);

        let b2_hov = st.hover_btn == Some(1);
        ctx.fill_rrect(
            r2f(st.btn_sleep),
            6.0,
            if b2_hov { D2dTheme::BG_SURFACE_HOVER } else { D2dTheme::BG_SURFACE },
        );
        ctx.draw_rrect(r2f(st.btn_sleep), 6.0, D2dTheme::BORDER_HAIRLINE, 1.0);
        ctx.draw_txt("Ngủ các tab nền", &ctx.fmt_btn, r2f(st.btn_sleep), D2dTheme::TEXT_PRIMARY);

        // Action feedback text on right of footer
        let show_notice = st
            .action_notice_until
            .map(|t| Instant::now() < t)
            .unwrap_or(false);
        if show_notice && !st.action_notice.is_empty() {
            ctx.draw_txt(
                &st.action_notice,
                &ctx.fmt_row,
                frect(st.btn_sleep.right as f32 + 12.0, fy + 8.0, pad + cw, fy + 40.0),
                D2dTheme::rgb(122, 224, 164),
            );
        }

        let _ = ctx.rt.EndDraw(None, None);
        let _ = BitBlt(hdc, 0, 0, phys_w, phys_h, ctx.mem_dc, 0, 0, SRCCOPY);
        let _ = EndPaint(hwnd, &ps);
    }
}

unsafe extern "system" fn monitor_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut MonitorWinState;
    match msg {
        WM_ERASEBKGND => return LRESULT(1),
        WM_GETMINMAXINFO => {
            let mmi = &mut *(lparam.0 as *mut MINMAXINFO);
            let scale = window_dpi(hwnd) / 96.0;
            mmi.ptMinTrackSize.x = (560.0 * scale).round() as i32;
            mmi.ptMinTrackSize.y = (380.0 * scale).round() as i32;
            return LRESULT(0);
        }
        WM_DPICHANGED => {
            let suggested = &*(lparam.0 as *const RECT);
            let _ = SetWindowPos(
                hwnd,
                HWND::default(),
                suggested.left,
                suggested.top,
                (suggested.right - suggested.left).max(480),
                (suggested.bottom - suggested.top).max(340),
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            let _ = InvalidateRect(hwnd, None, false);
            return LRESULT(0);
        }
        WM_SIZE => {
            let _ = InvalidateRect(hwnd, None, false);
            return LRESULT(0);
        }
        WM_PAINT => {
            if !ptr.is_null() {
                paint_monitor(hwnd, &mut *ptr);
                return LRESULT(0);
            }
        }
        WM_MONITOR_SNAP => {
            if !ptr.is_null() {
                let st = &mut *ptr;
                if let Ok(mut g) = st.latest_snap.lock() {
                    if let Some(s) = g.take() {
                        st.snap = s;
                    }
                }
                let _ = InvalidateRect(hwnd, None, false);
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            if !ptr.is_null() {
                let st = &mut *ptr;
                if !st.tracking_mouse {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                    st.tracking_mouse = true;
                }
                let scale = window_dpi(hwnd) / 96.0;
                let px = (lparam.0 & 0xFFFF) as i16 as f32;
                let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                let x = (px / scale).round() as i32;
                let y = (py / scale).round() as i32;
                let nh = if pt_in_rect(st.btn_trim, x, y) {
                    Some(0)
                } else if pt_in_rect(st.btn_sleep, x, y) {
                    Some(1)
                } else {
                    None
                };
                if nh != st.hover_btn {
                    st.hover_btn = nh;
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            return LRESULT(0);
        }
        WM_MOUSELEAVE => {
            if !ptr.is_null() {
                let st = &mut *ptr;
                st.tracking_mouse = false;
                if st.hover_btn.is_some() {
                    st.hover_btn = None;
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            return LRESULT(0);
        }
        WM_MOUSEWHEEL => {
            if !ptr.is_null() {
                let st = &mut *ptr;
                let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as i32;
                st.wheel_rem += delta;
                let step = (st.wheel_rem * 36) / 120;
                if step != 0 {
                    st.wheel_rem -= (step * 120) / 36;
                    st.scroll_y = (st.scroll_y - step).max(0);
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => {
            if !ptr.is_null() {
                let st = &mut *ptr;
                let scale = window_dpi(hwnd) / 96.0;
                let px = (lparam.0 & 0xFFFF) as i16 as f32;
                let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                let x = (px / scale).round() as i32;
                let y = (py / scale).round() as i32;
                if pt_in_rect(st.btn_trim, x, y) {
                    let _ = PostMessageW(st.hub_hwnd, WM_MONITOR_ACTION, WPARAM(MONITOR_ACT_TRIM_RAM), LPARAM(0));
                    st.action_notice = "Đã giải phóng bộ nhớ Working Set!".into();
                    st.action_notice_until = Some(Instant::now() + Duration::from_secs(4));
                    let _ = InvalidateRect(hwnd, None, false);
                } else if pt_in_rect(st.btn_sleep, x, y) {
                    let _ = PostMessageW(st.hub_hwnd, WM_MONITOR_ACTION, WPARAM(MONITOR_ACT_SLEEP_BG), LPARAM(0));
                    st.action_notice = "Đã gửi lệnh ngủ cho các tab nền im lặng!".into();
                    st.action_notice_until = Some(Instant::now() + Duration::from_secs(4));
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            return LRESULT(0);
        }
        WM_KEYDOWN => {
            if wparam.0 == VK_ESCAPE.0 as usize {
                let _ = DestroyWindow(hwnd);
                return LRESULT(0);
            }
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            return LRESULT(0);
        }
        WM_DESTROY => {
            if !ptr.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                let boxed = Box::from_raw(ptr);
                {
                    let (lk, cv) = &*boxed.stop;
                    if let Ok(mut g) = lk.lock() {
                        *g = true;
                        cv.notify_all();
                    }
                }
                let hub = boxed.hub_hwnd;
                drop(boxed);
                if !hub.0.is_null() {
                    let _ = PostMessageW(hub, WM_MONITOR_CLOSED, WPARAM(0), LPARAM(hwnd.0 as isize));
                }
            }
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

static MONITOR_CLS_ONCE: std::sync::Once = std::sync::Once::new();
const MONITOR_CLS: &str = "RustHubResourceMonitorV6";

pub struct MonitorController {
    hwnd: HWND,
    targets: Arc<Mutex<MonitorTargets>>,
    stop: Arc<(Mutex<bool>, Condvar)>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl MonitorController {
    pub fn new() -> Self {
        Self {
            hwnd: HWND::default(),
            targets: Arc::new(Mutex::new(MonitorTargets::default())),
            stop: Arc::new((Mutex::new(false), Condvar::new())),
            worker: None,
        }
    }

    pub fn is_open(&self) -> bool {
        !self.hwnd.0.is_null() && unsafe { IsWindow(self.hwnd).as_bool() }
    }

    pub fn targets_arc(&self) -> Arc<Mutex<MonitorTargets>> {
        self.targets.clone()
    }

    pub fn update_targets(&self, t: MonitorTargets) {
        if let Ok(mut g) = self.targets.lock() {
            // Preserve latest async WebView2 extended infos while WebView2 stays alive; clear if closed!
            let prev_wv2 = if t.shared_wv2_bpid != 0 {
                std::mem::take(&mut g.wv2_procs)
            } else {
                Vec::new()
            };
            *g = t;
            if g.wv2_procs.is_empty() && !prev_wv2.is_empty() {
                g.wv2_procs = prev_wv2;
            }
        }
    }

    pub fn toggle(&mut self, hub_hwnd: HWND, initial_targets: MonitorTargets) -> bool {
        if self.is_open() {
            self.close_and_join();
            return false;
        }
        // Always stop & join any previous worker cleanly before creating a fresh Monitor window/worker!
        self.stop_and_join_worker();
        self.hwnd = HWND::default();
        self.update_targets(initial_targets);

        unsafe {
            let Ok(hinst) = GetModuleHandleW(PCWSTR::null()) else {
                return false;
            };
            let cls_w = to_wide(MONITOR_CLS);
            MONITOR_CLS_ONCE.call_once(|| {
                let wc = WNDCLASSEXW {
                    cbSize: size_of::<WNDCLASSEXW>() as u32,
                    style: CS_HREDRAW | CS_VREDRAW,
                    lpfnWndProc: Some(monitor_wnd_proc),
                    hInstance: hinst.into(),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    hbrBackground: CreateSolidBrush(COLORREF(0x00151412)),
                    lpszClassName: PCWSTR(cls_w.as_ptr()),
                    ..Default::default()
                };
                let _ = RegisterClassExW(&wc);
            });

            let dpi = window_dpi(hub_hwnd);
            let scale = dpi / 96.0;
            let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_CLIPCHILDREN;
            let ex_style = WS_EX_TOOLWINDOW;
            let wa = monitor_work_area_for_window(hub_hwnd);
            let mut rc = RECT {
                left: 0,
                top: 0,
                right: (690.0 * scale).round() as i32,
                bottom: (500.0 * scale).round() as i32,
            };
            adjust_window_rect_for_dpi(&mut rc, style, ex_style, dpi as u32);
            let w = (rc.right - rc.left).min((wa.right - wa.left - 24).max(520));
            let h = (rc.bottom - rc.top).min((wa.bottom - wa.top - 24).max(360));
            let pt = POINT {
                x: (wa.right - w - 20).max(wa.left + 12),
                y: (wa.top + 52).min((wa.bottom - h - 12).max(wa.top + 12)),
            };
            let title_w = to_wide("RustHub · Theo dõi Tài nguyên Thực tế");
            let Ok(hwnd) = CreateWindowExW(
                ex_style,
                PCWSTR(cls_w.as_ptr()),
                PCWSTR(title_w.as_ptr()),
                style,
                pt.x,
                pt.y,
                w,
                h,
                hub_hwnd,
                None,
                hinst,
                None,
            ) else {
                return false;
            };
            self.stop = Arc::new((Mutex::new(false), Condvar::new()));
            let latest_snap: Arc<Mutex<Option<MonitorSnapshot>>> = Arc::new(Mutex::new(None));
            let state = Box::new(MonitorWinState {
                hub_hwnd,
                ctx: None,
                snap: MonitorSnapshot::default(),
                latest_snap: latest_snap.clone(),
                stop: self.stop.clone(),
                scroll_y: 0,
                wheel_rem: 0,
                hover_btn: None,
                btn_trim: RECT::default(),
                btn_sleep: RECT::default(),
                action_notice: String::new(),
                action_notice_until: None,
                tracking_mouse: false,
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);
            apply_dwm_dark_chrome(hwnd, DWMWCP_ROUND, None);
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
            self.hwnd = hwnd;

            // Spawn background 1s telemetry worker (0% CPU when closed!)
            let stop_c = self.stop.clone();
            let targets_c = self.targets.clone();
            let snap_c = latest_snap;
            let hwnd_raw = hwnd.0 as isize;
            let hub_raw = hub_hwnd.0 as isize;

            self.worker = Some(std::thread::spawn(move || {
                let pdh = PdhGpuSampler::new();
                let pdh_ok = pdh.is_some();
                let num_cpus = std::thread::available_parallelism()
                    .map(|n| n.get())
                    .unwrap_or(1) as f64;
                let mut prev_cpu: HashMap<u32, u64> = HashMap::new();
                let mut last_ts = Instant::now();

                // Initial prime sample + quick 180ms tick so real CPU/GPU numbers appear almost immediately!
                let mut first_tick = true;
                loop {
                    {
                        let (lk, cv) = &*stop_c;
                        if let Ok(g) = lk.lock() {
                            if *g {
                                break;
                            }
                            let wait_ms = if first_tick { 180 } else { 1000 };
                            let (g2, _) = cv.wait_timeout(g, Duration::from_millis(wait_ms)).unwrap_or_else(|e| e.into_inner());
                            if *g2 {
                                break;
                            }
                        }
                    }
                    first_tick = false;
                    let mhwnd = HWND(hwnd_raw as *mut c_void);
                    let hhwnd = HWND(hub_raw as *mut c_void);
                    if !IsWindow(mhwnd).as_bool() {
                        break;
                    }
                    let _ = PostMessageW(hhwnd, WM_MONITOR_REFRESH_TARGETS, WPARAM(0), LPARAM(0));

                    let now = Instant::now();
                    let wall_100ns = now.duration_since(last_ts).as_secs_f64() * 10_000_000.0;
                    last_ts = now;

                    let cur_targets = targets_c
                        .lock()
                        .map(|g| g.clone())
                        .unwrap_or_default();
                    let gpu_map = pdh.as_ref().map(|p| p.collect()).unwrap_or_default();
                    let snap = collect_snapshot(
                        &cur_targets,
                        &gpu_map,
                        pdh_ok,
                        &mut prev_cpu,
                        wall_100ns,
                        num_cpus,
                    );
                    if let Ok(mut slot) = snap_c.lock() {
                        *slot = Some(snap);
                    }
                    if PostMessageW(mhwnd, WM_MONITOR_SNAP, WPARAM(0), LPARAM(0)).is_err() {
                        break;
                    }
                }
            }));
            true
        }
    }

    pub fn on_window_closed(&mut self, closed_hwnd: HWND) {
        // Ignore stale WM_MONITOR_CLOSED from a prior closed Monitor window if user already reopened a new one!
        if self.hwnd.0.is_null() || closed_hwnd != self.hwnd {
            return;
        }
        self.hwnd = HWND::default();
        self.stop_and_join_worker();
    }

    pub fn close_and_join(&mut self) {
        if !self.hwnd.0.is_null() {
            let h = self.hwnd;
            self.hwnd = HWND::default();
            unsafe {
                if IsWindow(h).as_bool() {
                    let _ = DestroyWindow(h);
                }
            }
        }
        self.stop_and_join_worker();
    }

    /// Non-blocking close for live UI transitions (fullscreen/tray): signals worker exit without
    /// stalling the Win32 UI thread behind an in-flight `pdh.dll` counter sample.
    pub fn close_async(&mut self) {
        if !self.hwnd.0.is_null() {
            let h = self.hwnd;
            self.hwnd = HWND::default();
            unsafe {
                if IsWindow(h).as_bool() {
                    let _ = DestroyWindow(h);
                }
            }
        }
        let (lk, cv) = &*self.stop;
        if let Ok(mut g) = lk.lock() {
            *g = true;
            cv.notify_all();
        }
        let _ = self.worker.take();
    }

    fn stop_and_join_worker(&mut self) {
        let (lk, cv) = &*self.stop;
        if let Ok(mut g) = lk.lock() {
            *g = true;
            cv.notify_all();
        }
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
    }
}

impl Drop for MonitorController {
    fn drop(&mut self) {
        self.close_and_join();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Threading::GetCurrentProcessId;

    #[test]
    fn pdh_struct_layout_and_live_gpu_memory_cpu_sampling() {
        assert_eq!(size_of::<PdhFmtCounterValueItemW>(), 24);
        assert_eq!(
            parse_gpu_instance_name("pid_20392_luid_0x00000000_0x000107dc_phys_0_eng_2_engtype_VideoDecode"),
            Some((20392, 1))
        );
        assert_eq!(
            parse_gpu_instance_name("pid_1988_luid_0x00000000_0x000107dc_phys_0_eng_0_engtype_3D"),
            Some((1988, 0))
        );
        assert_eq!(parse_gpu_instance_name("invalid_entry"), None);

        let me = unsafe { GetCurrentProcessId() };
        let (ws, pb, _cpu) = get_pid_memory_and_cpu(me).expect("self memory & cpu readable");
        assert!(ws > 0 && pb > 0, "expected non-zero WS={ws} Priv={pb}");

        if let Some(pdh) = PdhGpuSampler::new() {
            std::thread::sleep(Duration::from_millis(80));
            let gmap = pdh.collect();
            println!("PDH_GPU_LIVE_PIDS={}", gmap.len());
        }
    }
}
