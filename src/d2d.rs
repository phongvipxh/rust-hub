#![allow(dead_code)]

use crate::config::HubAppEntry;
use crate::dock::TabState;
use crate::favicon;
use crate::store::CatalogAppItem;
use crate::sys::{to_wide, window_dpi};
use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{GENERIC_READ, HWND, RECT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_IGNORE, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
    D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1DCRenderTarget, ID2D1Factory, ID2D1SolidColorBrush,
    ID2D1StrokeStyle, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES,
    D2D1_CAP_STYLE_ROUND, D2D1_DASH_STYLE_DASH, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE,
    D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateSolidBrush, DeleteDC,
    DeleteObject, EndPaint, FillRect, SelectObject, HBITMAP, HBRUSH, HDC, HGDIOBJ, PAINTSTRUCT,
    SRCCOPY,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnLoad,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, PrivateExtractIconsW, HICON};

pub struct D2dTheme;

impl D2dTheme {
    pub const BORDER_BGR: u32 = 0x0033_2C2C;
    pub const TAB_BAR_H: i32 = 38;
    pub const ADDR_BAR_H: i32 = 40;

    pub const fn chrome_top_h(addr_open: bool) -> i32 {
        if addr_open {
            Self::TAB_BAR_H + Self::ADDR_BAR_H
        } else {
            Self::TAB_BAR_H
        }
    }

    pub const fn rgba(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
        D2D1_COLOR_F {
            r: (r as f32) / 255.0,
            g: (g as f32) / 255.0,
            b: (b as f32) / 255.0,
            a,
        }
    }

    pub const fn rgb(r: u8, g: u8, b: u8) -> D2D1_COLOR_F {
        Self::rgba(r, g, b, 1.0)
    }

    pub const BG_CHROME: D2D1_COLOR_F = Self::rgb(17, 17, 19); // #111113
    pub const BG_CANVAS: D2D1_COLOR_F = Self::rgb(24, 24, 27); // #18181B
    pub const BG_SURFACE: D2D1_COLOR_F = Self::rgb(30, 30, 34); // #1E1E22
    pub const BG_SURFACE_HOVER: D2D1_COLOR_F = Self::rgb(38, 38, 44); // #26262C
    pub const BG_ICON_WELL: D2D1_COLOR_F = Self::rgb(37, 37, 43); // #25252B
    pub const BORDER_HAIRLINE: D2D1_COLOR_F = Self::rgb(44, 44, 51); // #2C2C33
    pub const BORDER_HOVER: D2D1_COLOR_F = Self::rgb(68, 68, 78); // #44444E
    pub const TEXT_PRIMARY: D2D1_COLOR_F = Self::rgb(242, 242, 244); // #F2F2F4
    pub const TEXT_SECONDARY: D2D1_COLOR_F = Self::rgb(156, 156, 166); // #9C9CA6
    pub const TEXT_MUTED: D2D1_COLOR_F = Self::rgb(110, 110, 120); // #6E6E78
    pub const PRIMARY_BG: D2D1_COLOR_F = Self::rgb(236, 236, 240);
    pub const PRIMARY_BG_HOVER: D2D1_COLOR_F = Self::rgb(255, 255, 255);
    pub const PRIMARY_FG: D2D1_COLOR_F = Self::rgb(18, 18, 20);
    pub const DOT_LIVE: D2D1_COLOR_F = Self::rgb(82, 196, 130);
    pub const DOT_BUSY: D2D1_COLOR_F = Self::rgb(214, 174, 88);
    pub const DOT_ERROR: D2D1_COLOR_F = Self::rgb(214, 96, 96);
    pub const DOT_IDLE: D2D1_COLOR_F = Self::rgb(84, 84, 94);
    pub const DOT_WEB: D2D1_COLOR_F = Self::rgb(112, 168, 245);
    pub const CLOSE_HOVER: D2D1_COLOR_F = Self::rgb(196, 48, 58);
    pub const TAB_SEP: D2D1_COLOR_F = Self::rgb(34, 34, 40);
    pub const MORE_HOVER: D2D1_COLOR_F = Self::rgb(52, 52, 60);
    pub const TOOLTIP_BG: D2D1_COLOR_F = Self::rgba(22, 22, 26, 0.96);
}

#[derive(Clone, Default)]
pub struct TabVisualItem {
    pub id: String,
    pub name: String,
    pub live_title: String,
    pub exe_path: String,
    pub web_url: String,
    pub is_web: bool,
    pub state: Option<TabState>,
    pub is_sleeping: bool,
    pub has_active_audio: bool,
    pub is_audio_muted: bool,
    pub unread_count: u32,
    pub has_unread_dot: bool,
}

#[derive(Clone, Default)]
pub struct AppCardVisual {
    pub app: HubAppEntry,
    pub status_label: String,
    pub is_live: bool,
    pub is_sleeping: bool,
    pub exists: bool,
    pub installed_ver: String,
    pub update_ver: String,
    pub busy_text: String,
}

#[derive(Clone)]
pub struct CatalogCardVisual {
    pub item: CatalogAppItem,
    pub is_installed: bool,
    pub installed_exe_path: String,
    pub installed_ver: String,
    pub update_ver: String,
    pub busy_text: String,
}

#[derive(Default, Clone)]
pub struct HubLayoutRects {
    pub home_rect: RECT,
    pub nav_back_rect: RECT,
    pub nav_reload_rect: RECT,
    pub addr_toggle_rect: RECT,
    pub addr_fwd_rect: RECT,
    pub addr_bar_rect: RECT,
    pub addr_input_rect: RECT,
    pub addr_clear_rect: RECT,
    pub addr_go_rect: RECT,
    pub addr_newtab_rect: RECT,
    pub addr_collapse_rect: RECT,
    pub new_tab_rect: RECT,
    pub tab_rects: Vec<RECT>,
    pub tab_close_rects: Vec<RECT>,
    pub tab_audio_rects: Vec<RECT>,
    /// 0=detach (native), 1=reattach (native), 2=settings, 3=min, 4=max, 5=close
    pub right_btn_rects: [RECT; 6],
    /// AdBlock Shield + live blocked counter pill (visible when active tab is a WebView2 tab)
    pub adblock_btn_rect: RECT,
    /// Live Resource Monitor (RAM/CPU/GPU) toggle button next to Settings
    pub monitor_btn_rect: RECT,
    /// Browsing History modal button next to Monitor (Ctrl+H)
    pub history_btn_rect: RECT,

    // Home / Discover canvas interactive rects
    pub seg_my_apps: RECT,
    pub seg_discover: RECT,
    pub btn_history: RECT, // Visible "Lịch sử duyệt" pill on Home & Discover
    pub btn_action_1: RECT, // MyApps: "+ Thêm app" | Discover: "+ Cài từ GitHub"
    pub btn_action_2: RECT, // MyApps: "Gắn cửa sổ" | Discover: "Kiểm tra cập nhật"
    pub btn_action_3: RECT, // MyApps: "Kiểm tra cập nhật"
    pub btn_action_4: RECT, // MyApps: "Mở tất cả"
    pub filter_rects: Vec<(String, RECT)>, // Discover category pills
    pub app_card_rects: Vec<RECT>,
    pub app_more_rects: Vec<RECT>,
    pub app_update_rects: Vec<RECT>,
    pub add_card_rect: RECT,
    pub cat_sections: Vec<(String, i32, bool)>, // (section title, y_dip, is_webview_section)
    pub cat_card_rects: Vec<RECT>,
    pub cat_btn_rects: Vec<RECT>,
    pub retry_btn_rect: RECT,
    pub total_content_height: i32,
    pub tab_start_idx: usize,
    pub max_visible_tabs: usize,
}

pub struct HubRenderState<'a> {
    pub width: i32,
    pub height: i32,
    pub is_maximized: bool,
    pub active_tab_idx: Option<usize>,
    pub tab_scroll_offset: usize,
    pub tab_scroll_follow_active: bool,
    pub tabs: &'a [TabVisualItem],
    pub hover_home: bool,
    pub hover_nav_back: bool,
    pub hover_nav_reload: bool,
    pub hover_addr_toggle: bool,
    pub hover_addr_fwd: bool,
    pub hover_addr_clear: bool,
    pub hover_addr_go: bool,
    pub hover_addr_newtab: bool,
    pub hover_addr_collapse: bool,
    pub address_bar_open: bool,
    pub address_bar_text: &'a str,
    pub hover_new_tab: bool,
    pub hover_tab: Option<usize>,
    pub hover_tab_close: Option<usize>,
    pub hover_tab_audio: Option<usize>,
    pub hover_right_btn: Option<usize>,
    pub hover_adblock_btn: bool,
    pub hover_monitor_btn: bool,
    pub hover_history_btn: bool,
    pub monitor_open: bool,
    pub active_web_adblock_on: bool,
    pub active_web_blocked_count: u32,

    pub page_index: usize, // 0 = My Apps, 1 = Discover
    pub discover_filter: &'a str,
    pub scroll_y: i32,
    pub banner_notice: &'a str,
    pub is_checking_updates: bool,
    pub app_cards: &'a [AppCardVisual],
    pub catalog_cards: &'a [CatalogCardVisual],
    pub hover_seg: Option<usize>,
    pub hover_btn_history: bool,
    pub hover_top_btn: Option<usize>,
    pub hover_filter: Option<usize>,
    pub hover_card: Option<usize>,
    pub hover_more: Option<usize>,
    pub hover_card_update: Option<usize>,
    pub hover_add_card: bool,
    pub hover_cat_btn: Option<usize>,
    pub hover_retry: bool,

    // Active tab overlay (when Launching / Error / Detached / Idle)
    pub overlay_title: Option<&'a str>,
    pub overlay_subtitle: Option<&'a str>,
    pub overlay_show_retry: bool,

    // Combined RAM footer / hover tooltip
    pub total_ram_text: &'a str,
    pub tooltip_text: Option<&'a str>,
    pub tooltip_pos: (i32, i32),
}

pub struct Renderer {
    hwnd: HWND,
    d2d_factory: ID2D1Factory,
    dwrite: IDWriteFactory,
    wic: Option<IWICImagingFactory>,
    rt: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    dashed_stroke: ID2D1StrokeStyle,
    round_stroke: ID2D1StrokeStyle,

    fmt_tab: IDWriteTextFormat,
    fmt_tab_bold: IDWriteTextFormat,
    fmt_heading: IDWriteTextFormat,
    fmt_card_title: IDWriteTextFormat,
    fmt_sub: IDWriteTextFormat,
    fmt_small: IDWriteTextFormat,
    fmt_small_right: IDWriteTextFormat,
    fmt_small_center: IDWriteTextFormat,
    fmt_btn: IDWriteTextFormat,
    fmt_wrap: IDWriteTextFormat,
    fmt_mono_badge: IDWriteTextFormat,
    fmt_badge_tiny: IDWriteTextFormat,
    fmt_shield_count: IDWriteTextFormat,
    fmt_overlay_title: IDWriteTextFormat,
    fmt_overlay_sub: IDWriteTextFormat,

    icon_cache: HashMap<String, Option<ID2D1Bitmap>>,
    favicon_miss_at: HashMap<String, Instant>,
    favicon_gen: u32,
    mem_dc: HDC,
    mem_bmp: HBITMAP,
    old_bmp: HGDIOBJ,
    canvas_brush: HBRUSH,
    bmp_w: i32,
    bmp_h: i32,
    dpi: f32,
}

impl Drop for Renderer {
    fn drop(&mut self) {
        self.release_backbuffer();
        unsafe {
            if !self.canvas_brush.0.is_null() {
                let _ = DeleteObject(self.canvas_brush);
            }
        }
    }
}

impl Renderer {
    pub fn new(hwnd: HWND) -> windows::core::Result<Self> {
        unsafe {
            let d2d_factory: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let wic: Option<IWICImagingFactory> =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok();

            let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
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
            let rt = d2d_factory.CreateDCRenderTarget(&rt_props)?;
            let dpi = window_dpi(hwnd);
            rt.SetDpi(dpi, dpi);

            let brush = rt.CreateSolidColorBrush(&D2dTheme::TEXT_PRIMARY, None)?;

            let dashed_props = D2D1_STROKE_STYLE_PROPERTIES {
                dashStyle: D2D1_DASH_STYLE_DASH,
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                ..Default::default()
            };
            let dashed_stroke = d2d_factory.CreateStrokeStyle(&dashed_props, None)?;

            let round_props = D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                ..Default::default()
            };
            let round_stroke = d2d_factory.CreateStrokeStyle(&round_props, None)?;

            let fmt_tab = make_fmt(&dwrite, "Segoe UI", DWRITE_FONT_WEIGHT_NORMAL, 12.0, false, false)?;
            let fmt_tab_bold = make_fmt(&dwrite, "Segoe UI", DWRITE_FONT_WEIGHT_SEMI_BOLD, 12.0, false, false)?;
            let fmt_heading = make_fmt(&dwrite, "Segoe UI", DWRITE_FONT_WEIGHT_SEMI_BOLD, 24.0, false, false)?;
            let fmt_card_title = make_fmt(&dwrite, "Segoe UI", DWRITE_FONT_WEIGHT_SEMI_BOLD, 13.8, false, false)?;
            let fmt_sub = make_fmt(&dwrite, "Segoe UI", DWRITE_FONT_WEIGHT_NORMAL, 11.8, false, false)?;
            let fmt_small = make_fmt(&dwrite, "Segoe UI", DWRITE_FONT_WEIGHT_NORMAL, 11.0, false, false)?;
            let fmt_small_right = make_fmt(&dwrite, "Segoe UI", DWRITE_FONT_WEIGHT_NORMAL, 11.0, false, false)?;
            let _ = fmt_small_right.SetTextAlignment(windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT_TRAILING);
            let fmt_small_center = make_fmt(&dwrite, "Segoe UI", DWRITE_FONT_WEIGHT_SEMI_BOLD, 11.2, true, false)?;
            let fmt_btn = make_fmt(&dwrite, "Segoe UI", DWRITE_FONT_WEIGHT_SEMI_BOLD, 12.2, true, false)?;
            let fmt_wrap = make_fmt(&dwrite, "Segoe UI", DWRITE_FONT_WEIGHT_NORMAL, 11.5, false, true)?;
            let fmt_mono_badge = make_fmt(&dwrite, "Segoe UI", DWRITE_FONT_WEIGHT_BOLD, 11.0, true, false)?;
            let fmt_badge_tiny = make_fmt(&dwrite, "Segoe UI", DWRITE_FONT_WEIGHT_BOLD, 8.5, true, false)?;
            let fmt_shield_count = make_fmt(&dwrite, "Segoe UI", DWRITE_FONT_WEIGHT_SEMI_BOLD, 10.6, true, false)?;
            let fmt_overlay_title = make_fmt(&dwrite, "Segoe UI", DWRITE_FONT_WEIGHT_SEMI_BOLD, 15.0, true, true)?;
            let fmt_overlay_sub = make_fmt(&dwrite, "Segoe UI", DWRITE_FONT_WEIGHT_NORMAL, 12.0, true, true)?;

            Ok(Self {
                hwnd,
                d2d_factory,
                dwrite,
                wic,
                rt,
                brush,
                dashed_stroke,
                round_stroke,
                fmt_tab,
                fmt_tab_bold,
                fmt_heading,
                fmt_card_title,
                fmt_sub,
                fmt_small,
                fmt_small_right,
                fmt_small_center,
                fmt_btn,
                fmt_wrap,
                fmt_mono_badge,
                fmt_badge_tiny,
                fmt_shield_count,
                fmt_overlay_title,
                fmt_overlay_sub,
                icon_cache: HashMap::new(),
                favicon_miss_at: HashMap::new(),
                favicon_gen: 0,
                mem_dc: HDC::default(),
                mem_bmp: HBITMAP::default(),
                old_bmp: HGDIOBJ::default(),
                canvas_brush: CreateSolidBrush(windows::Win32::Foundation::COLORREF(0x001B_1818)),
                bmp_w: 0,
                bmp_h: 0,
                dpi,
            })
        }
    }

    pub fn update_dpi(&mut self) -> f32 {
        let dpi = window_dpi(self.hwnd);
        if (dpi - self.dpi).abs() > 0.5 {
            self.dpi = dpi;
            unsafe {
                self.rt.SetDpi(dpi, dpi);
            }
            self.release_backbuffer();
        }
        self.dpi
    }

    pub fn release_backbuffer(&mut self) {
        unsafe {
            if !self.mem_dc.0.is_null() {
                if !self.old_bmp.0.is_null() {
                    let _ = SelectObject(self.mem_dc, self.old_bmp);
                    self.old_bmp = HGDIOBJ::default();
                }
                if !self.mem_bmp.0.is_null() {
                    let _ = DeleteObject(self.mem_bmp);
                    self.mem_bmp = HBITMAP::default();
                }
                let _ = DeleteDC(self.mem_dc);
                self.mem_dc = HDC::default();
            } else if !self.mem_bmp.0.is_null() {
                let _ = DeleteObject(self.mem_bmp);
                self.mem_bmp = HBITMAP::default();
            }
            self.bmp_w = 0;
            self.bmp_h = 0;
        }
    }

    fn ensure_backbuffer(&mut self, paint_dc: HDC, w: i32, h: i32) {
        let w = w.max(1);
        let h = h.max(1);
        if self.bmp_w == w && self.bmp_h == h && !self.mem_dc.0.is_null() && !self.mem_bmp.0.is_null() {
            return;
        }
        self.release_backbuffer();
        unsafe {
            self.mem_dc = CreateCompatibleDC(paint_dc);
            self.mem_bmp = CreateCompatibleBitmap(paint_dc, w, h);
            self.old_bmp = SelectObject(self.mem_dc, self.mem_bmp);
            self.bmp_w = w;
            self.bmp_h = h;
        }
    }

    fn set_color(&self, c: D2D1_COLOR_F) {
        unsafe {
            self.brush.SetColor(&c);
        }
    }

    fn fill_rect(&self, r: D2D_RECT_F, c: D2D1_COLOR_F) {
        self.set_color(c);
        unsafe {
            self.rt.FillRectangle(&r, &self.brush);
        }
    }

    fn fill_rrect(&self, r: D2D_RECT_F, rad: f32, c: D2D1_COLOR_F) {
        self.set_color(c);
        let rr = D2D1_ROUNDED_RECT {
            rect: r,
            radiusX: rad,
            radiusY: rad,
        };
        unsafe {
            self.rt.FillRoundedRectangle(&rr, &self.brush);
        }
    }

    fn draw_rrect(&self, r: D2D_RECT_F, rad: f32, c: D2D1_COLOR_F, width: f32, dashed: bool) {
        self.set_color(c);
        let rr = D2D1_ROUNDED_RECT {
            rect: r,
            radiusX: rad,
            radiusY: rad,
        };
        unsafe {
            if dashed {
                self.rt
                    .DrawRoundedRectangle(&rr, &self.brush, width, &self.dashed_stroke);
            } else {
                self.rt.DrawRoundedRectangle(&rr, &self.brush, width, None);
            }
        }
    }

    fn draw_line(&self, x1: f32, y1: f32, x2: f32, y2: f32, c: D2D1_COLOR_F, w: f32) {
        self.set_color(c);
        unsafe {
            self.rt.DrawLine(
                D2D_POINT_2F { x: x1, y: y1 },
                D2D_POINT_2F { x: x2, y: y2 },
                &self.brush,
                w,
                &self.round_stroke,
            );
        }
    }

    fn fill_circle(&self, cx: f32, cy: f32, r: f32, c: D2D1_COLOR_F) {
        self.set_color(c);
        let el = D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            self.rt.FillEllipse(&el, &self.brush);
        }
    }

    fn draw_text(&self, text: &str, fmt: &IDWriteTextFormat, r: D2D_RECT_F, c: D2D1_COLOR_F) {
        if text.is_empty() || r.right <= r.left || r.bottom <= r.top {
            return;
        }
        let w: Vec<u16> = text.encode_utf16().collect();
        self.set_color(c);
        unsafe {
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

    pub fn clear_exe_icon_cache(&mut self) {
        self.icon_cache.retain(|k, _| !k.starts_with("exe:"));
    }

    fn get_or_load_icon(&mut self, exe_path: &str) -> Option<ID2D1Bitmap> {
        if exe_path.is_empty() {
            return None;
        }
        let key = format!("exe:{}", exe_path.to_lowercase());
        // Check cache FIRST -> zero GetFileAttributesW disk syscalls on every WM_PAINT/hover!
        if let Some(cached) = self.icon_cache.get(&key) {
            return cached.clone();
        }
        let bmp = if Path::new(exe_path).is_file() {
            self.extract_exe_icon_bitmap(exe_path)
        } else {
            None
        };
        self.icon_cache.insert(key, bmp.clone());
        bmp
    }

    fn get_or_load_web_favicon(&mut self, web_url: &str) -> Option<ID2D1Bitmap> {
        let host = favicon::host_from_url(web_url);
        if host.is_empty() {
            return None;
        }
        let key = format!("web:{host}");
        if let Some(Some(bmp)) = self.icon_cache.get(&key) {
            return Some(bmp.clone());
        }
        // Short negative-cache cooldown (cleared immediately when FAVICON_GEN bumps) -> 0 disk syscalls / 0 mutex locks on hover!
        if let Some(missed_at) = self.favicon_miss_at.get(&host) {
            if missed_at.elapsed() < Duration::from_secs(5) {
                return None;
            }
        }
        if let Some(path) = favicon::cached_icon_path_for_host(&host) {
            let bmp = self.load_image_file_bitmap(&path);
            if bmp.is_some() {
                favicon::mark_live_host_settled(&host);
                self.favicon_miss_at.remove(&host);
                self.icon_cache.insert(key, bmp.clone());
                return bmp;
            }
            // Corrupt/malformed cached file failed WIC decode -> delete and apply 60s fetch backoff
            // without immediately re-triggering WinHTTP (prevents infinite download/delete/paint loop!).
            let _ = std::fs::remove_file(&path);
            favicon::mark_decode_failed(&host);
            self.favicon_miss_at.insert(host, Instant::now());
            return None;
        }
        self.favicon_miss_at.insert(host.clone(), Instant::now());
        // Never cache `None` permanently so offline boot or >8-item bursts retry cleanly after backoff!
        let _ = favicon::ensure_favicon_async_uncached(web_url, &host, self.hwnd);
        None
    }

    fn load_image_file_bitmap(&self, path: &Path) -> Option<ID2D1Bitmap> {
        let wic = self.wic.as_ref()?;
        let wpath = to_wide(&path.to_string_lossy());
        unsafe {
            let dec = wic
                .CreateDecoderFromFilename(
                    PCWSTR(wpath.as_ptr()),
                    None,
                    GENERIC_READ,
                    WICDecodeMetadataCacheOnLoad,
                )
                .ok()?;
            let frame = dec.GetFrame(0).ok()?;
            let conv = wic.CreateFormatConverter().ok()?;
            conv.Initialize(
                &frame,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
            let props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            self.rt.CreateBitmapFromWicBitmap(&conv, Some(&props)).ok()
        }
    }

    fn extract_exe_icon_bitmap(&self, exe_path: &str) -> Option<ID2D1Bitmap> {
        let wic = self.wic.as_ref()?;
        let wpath = to_wide(exe_path);
        unsafe {
            // Try crisp 64x64 extraction first for HiDPI cards & tabs; fall back to SHGetFileInfoW if unavailable.
            let mut hicon = HICON::default();
            if wpath.len() <= 260 {
                let mut fixed = [0u16; 260];
                fixed[..wpath.len()].copy_from_slice(&wpath);
                let mut icons = [HICON::default(); 1];
                let mut icon_id = 0u32;
                let got = PrivateExtractIconsW(
                    &fixed,
                    0,
                    64,
                    64,
                    Some(&mut icons[..]),
                    Some(&mut icon_id),
                    0,
                );
                if got > 0 && got != u32::MAX && !icons[0].0.is_null() {
                    hicon = icons[0];
                }
            }
            if hicon.0.is_null() {
                let mut sfi = SHFILEINFOW::default();
                let res = SHGetFileInfoW(
                    PCWSTR(wpath.as_ptr()),
                    windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(0),
                    Some(&mut sfi),
                    std::mem::size_of::<SHFILEINFOW>() as u32,
                    SHGFI_ICON | SHGFI_LARGEICON,
                );
                if res == 0 || sfi.hIcon.0.is_null() {
                    return None;
                }
                hicon = sfi.hIcon;
            }
            let bmp = (|| -> Option<ID2D1Bitmap> {
                let wic_bmp = wic.CreateBitmapFromHICON(hicon).ok()?;
                let conv = wic.CreateFormatConverter().ok()?;
                conv.Initialize(
                    &wic_bmp,
                    &GUID_WICPixelFormat32bppPBGRA,
                    WICBitmapDitherTypeNone,
                    None,
                    0.0,
                    WICBitmapPaletteTypeCustom,
                )
                .ok()?;
                let props = D2D1_BITMAP_PROPERTIES {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                };
                self.rt.CreateBitmapFromWicBitmap(&conv, Some(&props)).ok()
            })();
            let _ = DestroyIcon(hicon);
            bmp
        }
    }

    fn draw_app_icon_or_monogram(
        &mut self,
        exe_path: &str,
        web_url: &str,
        name: &str,
        is_web: bool,
        rect: D2D_RECT_F,
    ) {
        let bmp = if is_web {
            self.get_or_load_web_favicon(web_url)
        } else {
            self.get_or_load_icon(exe_path)
        };
        if let Some(bmp) = bmp {
            unsafe {
                self.rt.DrawBitmap(
                    &bmp,
                    Some(&rect),
                    1.0,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            }
            return;
        }
        // Clean monogram fallback while favicon is downloading or when .exe has no icon
        let bg = if is_web {
            D2dTheme::rgb(34, 44, 58)
        } else {
            D2dTheme::BG_ICON_WELL
        };
        let fg = if is_web {
            D2dTheme::DOT_WEB
        } else {
            D2dTheme::TEXT_PRIMARY
        };
        let rad = ((rect.right - rect.left) * 0.25).min(6.0);
        self.fill_rrect(rect, rad, bg);
        let initial = name
            .chars()
            .find(|c| c.is_alphanumeric())
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_else(|| "A".into());
        self.draw_text(&initial, &self.fmt_mono_badge, rect, fg);
    }

    pub fn compute_layout(state: &HubRenderState) -> HubLayoutRects {
        let mut lo = HubLayoutRects::default();
        let w = state.width.max(300);
        let bar_h = D2dTheme::TAB_BAR_H;

        // Right caption + utility buttons (0=Detach native, 1=Reattach native, 2=Settings, 3=Min, 4=Max, 5=Close)
        let mut rx = w;
        let cap_w = 44;
        lo.right_btn_rects[5] = mk_rect(rx - cap_w, 0, cap_w, bar_h); // Close
        rx -= cap_w;
        lo.right_btn_rects[4] = mk_rect(rx - cap_w, 0, cap_w, bar_h); // Max
        rx -= cap_w;
        lo.right_btn_rects[3] = mk_rect(rx - cap_w, 0, cap_w, bar_h); // Min
        rx -= cap_w + 6;

        let uw = 30;
        let uy = (bar_h - 26) / 2;
        lo.right_btn_rects[2] = mk_rect(rx - uw, uy, uw, 26); // Settings
        rx -= uw + 2;
        lo.monitor_btn_rect = mk_rect(rx - uw, uy, uw, 26); // Live Resource Monitor (RAM/CPU/GPU)
        rx -= uw + 2;
        lo.history_btn_rect = mk_rect(rx - uw, uy, uw, 26); // Browsing History (Ctrl+H)
        rx -= uw + 4;

        let has_active_tab = state.active_tab_idx.is_some();
        let active_is_web = state
            .active_tab_idx
            .and_then(|i| state.tabs.get(i))
            .map(|t| t.is_web)
            .unwrap_or(false);
        if active_is_web {
            let ab_w = 54;
            lo.adblock_btn_rect = mk_rect(rx - ab_w, uy, ab_w, 26);
            rx -= ab_w + 6;
        } else if has_active_tab {
            // Native docked tab utility buttons stay cleanly on the right (Detach / Reattach)
            lo.right_btn_rects[1] = mk_rect(rx - uw, uy, uw, 26); // Reattach
            rx -= uw + 2;
            lo.right_btn_rects[0] = mk_rect(rx - uw, uy, uw, 26); // Detach
            rx -= uw + 6;
        } else {
            rx -= 2;
        }

        // Left browser-style chrome controls: [Home] [Back] [Reload] | [Tabs...] [+] ... [Right Pill] [Shield/Native] [Monitor] [Settings] [Min] [Max] [Close]
        lo.home_rect = mk_rect(8, 5, 32, 28);
        let nav_w = 28;
        lo.nav_back_rect = mk_rect(lo.home_rect.right + 4, uy, nav_w, 26);
        lo.nav_reload_rect = mk_rect(lo.nav_back_rect.right + 2, uy, nav_w, 26);
        let x = lo.nav_reload_rect.right + 10;
        let new_btn_w = 28;

        // Compact collapsible Address/Google Search toggle pill docked cleanly on the RIGHT side of the chrome strip
        let total_mid_space = (rx - new_btn_w - 8 - x).max(0);
        let tabs_reserve = if state.tabs.is_empty() {
            0
        } else {
            ((state.tabs.len() as i32).min(4)) * 84
        };
        let pill_w = if total_mid_space >= 40 {
            (total_mid_space - tabs_reserve)
                .clamp(30, 112)
                .min(total_mid_space - 8)
        } else {
            0
        };
        if pill_w >= 28 {
            lo.addr_toggle_rect = mk_rect(rx - pill_w, uy, pill_w, 26);
            rx = lo.addr_toggle_rect.left - 6;
        }
        let mut x = x;
        let max_tab_right = (rx - new_btn_w - 8).max(x);
        let avail = (max_tab_right - x).max(0);
        let n = state.tabs.len();
        if n > 0 && avail > 44 {
            // Sliding visible window with manual mouse-wheel scroll support + active-tab follow
            let max_vis = (((avail + 2) / 46).max(1) as usize).min(n);
            let max_start = n.saturating_sub(max_vis);
            let mut start_idx = state.tab_scroll_offset.min(max_start);
            if state.tab_scroll_follow_active {
                if let Some(act) = state.active_tab_idx {
                    if act < start_idx {
                        start_idx = act;
                    } else if act >= start_idx + max_vis {
                        start_idx = (act + 1 - max_vis).min(max_start);
                    }
                }
            }
            lo.tab_start_idx = start_idx;
            lo.max_visible_tabs = max_vis;
            let end_idx = (start_idx + max_vis).min(n);
            let vis_count = (end_idx - start_idx).max(1) as i32;
            let tab_w = ((avail - (vis_count - 1) * 2) / vis_count).clamp(44, 210);
            for (i, tab) in state.tabs.iter().enumerate() {
                if i < start_idx || i >= end_idx || x + 36 > max_tab_right {
                    // Outside active visible window or right-edge guard -> never spill over toolbar/caption buttons!
                    lo.tab_rects.push(RECT::default());
                    lo.tab_close_rects.push(RECT::default());
                    lo.tab_audio_rects.push(RECT::default());
                    continue;
                }
                let tw = tab_w.min(max_tab_right - x).max(36);
                let tr = mk_rect(x, 0, tw, bar_h);
                let cr = if tw >= 64 {
                    mk_rect(tr.right - 23, tr.top + ((tr.bottom - tr.top) - 18) / 2, 18, 18)
                } else {
                    RECT::default()
                };
                let ar = if tw >= 92 && (tab.has_active_audio || tab.is_audio_muted) {
                    mk_rect(cr.left - 22, cr.top, 20, 18)
                } else {
                    RECT::default()
                };
                lo.tab_rects.push(tr);
                lo.tab_close_rects.push(cr);
                lo.tab_audio_rects.push(ar);
                x += tw + 2;
            }
        }
        lo.new_tab_rect = mk_rect((x + 2).min(rx - new_btn_w - 4).max(lo.nav_reload_rect.right + 6), 6, new_btn_w, 26);

        // Collapsible Browser Address + Google Search bar directly beneath the tab strip (0 px when collapsed)
        if state.address_bar_open {
            let (fwd, bar, clear, go, newtab, collapse, edit_r) =
                Self::compute_addr_bar_rects(w);
            lo.addr_fwd_rect = fwd;
            lo.addr_bar_rect = bar;
            lo.addr_clear_rect = clear;
            lo.addr_go_rect = go;
            lo.addr_newtab_rect = newtab;
            lo.addr_collapse_rect = collapse;
            lo.addr_input_rect = edit_r;
        }

        let chrome_h = D2dTheme::chrome_top_h(state.address_bar_open);

        // If active tab has no overlay (embedded app is showing), canvas layout doesn't need cards
        if state.active_tab_idx.is_some() {
            if state.overlay_show_retry {
                let cx = w / 2;
                let cy = chrome_h + (state.height - chrome_h) / 2;
                lo.retry_btn_rect = mk_rect(cx - 56, cy + 28, 112, 32);
            }
            return lo;
        }

        // Home / Discover Dashboard Layout
        let pad_x = ((w - 1040) / 2).max(36);
        let content_w = (w - pad_x * 2).max(400);
        let mut y = chrome_h + 28 - state.scroll_y;

        // Segmented switcher (top-left under title) & action buttons (top-right)
        let header_y = y;
        let seg_y = header_y + 42;
        lo.seg_my_apps = mk_rect(pad_x, seg_y, 134, 30);
        lo.seg_discover = mk_rect(pad_x + 140, seg_y, 128, 30);
        lo.btn_history = mk_rect(pad_x + content_w - 116, seg_y, 116, 30);

        // Action buttons right-aligned on header row
        let mut bx = pad_x + content_w;
        if state.page_index == 0 {
            let bw4 = 84;
            lo.btn_action_4 = mk_rect(bx - bw4, header_y + 4, bw4, 30);
            bx -= bw4 + 8;
            let bw3 = 132;
            lo.btn_action_3 = mk_rect(bx - bw3, header_y + 4, bw3, 30);
            bx -= bw3 + 8;
            let bw2 = 96;
            lo.btn_action_2 = mk_rect(bx - bw2, header_y + 4, bw2, 30);
            bx -= bw2 + 8;
            let bw1 = 104;
            lo.btn_action_1 = mk_rect(bx - bw1, header_y + 4, bw1, 30);
        } else {
            let bw2 = 132;
            lo.btn_action_2 = mk_rect(bx - bw2, header_y + 4, bw2, 30);
            bx -= bw2 + 8;
            let bw1 = 128;
            lo.btn_action_1 = mk_rect(bx - bw1, header_y + 4, bw1, 30);
        }

        y = seg_y + 46;
        if !state.banner_notice.is_empty() {
            y += 42;
        }

        if state.page_index == 0 {
            // My Apps card grid
            let gap = 14;
            let cols = ((content_w + gap) / 270).clamp(1, 4);
            let card_w = (content_w - gap * (cols - 1)) / cols;
            let card_h = 98;
            let mut idx = 0i32;
            for card in state.app_cards {
                let col = idx % cols;
                let row = idx / cols;
                let cx = pad_x + col * (card_w + gap);
                let cy = y + row * (card_h + gap);
                let cr = mk_rect(cx, cy, card_w, card_h);
                let mr = mk_rect(cr.right - 32, cr.top + 8, 24, 24);
                let ur = if !card.update_ver.is_empty() && card.busy_text.is_empty() {
                    mk_rect(cr.right - 108, cr.bottom - 30, 96, 22)
                } else {
                    RECT::default()
                };
                lo.app_card_rects.push(cr);
                lo.app_more_rects.push(mr);
                lo.app_update_rects.push(ur);
                idx += 1;
            }
            // "+ Thêm ứng dụng" dashed card
            let col = idx % cols;
            let row = idx / cols;
            lo.add_card_rect = mk_rect(pad_x + col * (card_w + gap), y + row * (card_h + gap), card_w, card_h);
            let total_rows = (idx / cols) + 1;
            lo.total_content_height = (y + state.scroll_y) + total_rows * (card_h + gap) + 56;
        } else {
            // Discover category filter pills (separates Shared WebView2 vs Native Desktop + topic filters!)
            let filters = [
                ("All", "Tất cả", 62),
                ("WebView2", "WebView2 gộp", 108),
                ("Native", "App Native", 92),
                ("Video", "Video", 62),
                ("Music", "Âm nhạc", 76),
                ("Social", "Mạng xã hội", 98),
            ];
            let mut fx = pad_x;
            for (key, _label, fw) in filters {
                lo.filter_rects.push((key.to_string(), mk_rect(fx, y, fw, 26)));
                fx += fw + 8;
            }
            y += 38;

            let gap = 14;
            let cols = ((content_w + gap) / 310).clamp(1, 3);
            let card_w = (content_w - gap * (cols - 1)) / cols;
            let card_h = 122;

            // Group cards into clear visual sections (WebView2 Video/Music, WebView2 Social, Native Apps)
            let mut cur_group: Option<u8> = None;
            let mut col = 0i32;
            for cat in state.catalog_cards.iter() {
                let grp = discover_card_group(&cat.item);
                if cur_group != Some(grp) {
                    if cur_group.is_some() {
                        if col > 0 {
                            y += card_h + gap;
                            col = 0;
                        }
                        y += 8;
                    }
                    let (title, is_web_sec) = match grp {
                        0 => ("WebView2 gộp · Video & Âm nhạc (Chung 1 nhân · Không cần cài app)", true),
                        1 => ("WebView2 gộp · Mạng xã hội (Chung cookies · Chặn QC & tự ngủ nền)", true),
                        _ => ("Ứng dụng Native (Rust / Desktop · Nhẹ tối đa & Tự cập nhật GitHub)", false),
                    };
                    lo.cat_sections.push((title.to_string(), y, is_web_sec));
                    y += 26;
                    cur_group = Some(grp);
                }
                let cx = pad_x + col * (card_w + gap);
                let cy = y;
                let cr = mk_rect(cx, cy, card_w, card_h);
                let br = mk_rect(cr.right - 108, cr.bottom - 34, 94, 24);
                lo.cat_card_rects.push(cr);
                lo.cat_btn_rects.push(br);
                col += 1;
                if col >= cols {
                    col = 0;
                    y += card_h + gap;
                }
            }
            if col > 0 {
                y += card_h + gap;
            }
            lo.total_content_height = (y + state.scroll_y) + 56;
        }
        lo
    }

    /// Single source of truth for the expanded Address + Google Search bar DIP rectangles.
    pub fn compute_addr_bar_rects(w: i32) -> (RECT, RECT, RECT, RECT, RECT, RECT, RECT) {
        let ay = D2dTheme::TAB_BAR_H;
        let ah = D2dTheme::ADDR_BAR_H;
        let pad = 10;
        let fwd = mk_rect(pad, ay + (ah - 28) / 2, 28, 28);
        let mut bx = (w - pad).max(fwd.right + 180);
        let collapse = mk_rect(bx - 28, ay + (ah - 28) / 2, 28, 28);
        bx = collapse.left - 6;
        let newtab_btn_w = if w >= 920 { 80 } else { 64 };
        let newtab = mk_rect(bx - newtab_btn_w, ay + (ah - 28) / 2, newtab_btn_w, 28);
        bx = newtab.left - 6;
        let go_btn_w = if w >= 920 { 88 } else { 72 };
        let go = mk_rect(bx - go_btn_w, ay + (ah - 28) / 2, go_btn_w, 28);
        let cap_l = fwd.right + 8;
        let cap_r = (go.left - 8).max(cap_l + 80);
        let bar = mk_rect(cap_l, ay + 5, cap_r - cap_l, ah - 10);
        let has_clear = bar.right - bar.left >= 140;
        let clear = if has_clear {
            mk_rect(bar.right - 26, ay + 8, 20, ah - 16)
        } else {
            RECT::default()
        };
        let edit_l = bar.left + 30;
        let edit_r = if has_clear {
            (clear.left - 4).max(edit_l + 24)
        } else {
            (bar.right - 8).max(edit_l + 24)
        };
        let edit_r = RECT {
            left: edit_l,
            top: ay + 9,
            right: edit_r,
            bottom: bar.bottom - 5,
        };
        (fwd, bar, clear, go, newtab, collapse, edit_r)
    }

    pub fn render_hub(
        &mut self,
        state: &HubRenderState,
        lo: &HubLayoutRects,
        phys_w: i32,
        phys_h: i32,
    ) -> windows::core::Result<()> {
        let fgen = favicon::cache_generation();
        if fgen != self.favicon_gen {
            self.favicon_gen = fgen;
            let dirty = favicon::take_dirty_hosts();
            if dirty.is_empty() {
                self.icon_cache.retain(|k, _| !k.starts_with("web:"));
                self.favicon_miss_at.clear();
            } else {
                for h in dirty {
                    self.icon_cache.remove(&format!("web:{h}"));
                    self.favicon_miss_at.remove(&h);
                }
            }
        }
        let dpi = self.update_dpi();
        let scale = dpi / 96.0;
        let wi = phys_w.max(1);
        let hi = phys_h.max(1);
        // When an embedded child covers the canvas (no Home and no overlay), shrink backbuffer to top chrome strip only (saves ~8 MB!)
        let chrome_top_dip = D2dTheme::chrome_top_h(state.address_bar_open);
        let phys_bar_h = ((chrome_top_dip as f32) * scale).ceil() as i32;
        let paint_h = if state.active_tab_idx.is_some() && state.overlay_title.is_none() {
            phys_bar_h.min(hi)
        } else {
            hi
        };
        let mut ps = PAINTSTRUCT::default();
        let hdc = unsafe { BeginPaint(self.hwnd, &mut ps) };
        self.ensure_backbuffer(hdc, wi, paint_h);

        let bind_rect = RECT {
            left: 0,
            top: 0,
            right: wi,
            bottom: paint_h,
        };
        if let Err(e) = unsafe { self.rt.BindDC(self.mem_dc, &bind_rect) } {
            unsafe {
                let _ = EndPaint(self.hwnd, &ps);
            }
            return Err(e);
        }

        let w = state.width.max(1) as f32;
        let h = state.height.max(1) as f32;
        let bar_h = D2dTheme::TAB_BAR_H as f32;

        unsafe {
            self.rt.BeginDraw();
            self.rt.Clear(Some(&D2dTheme::BG_CANVAS));
        }

        // 1. Top Chrome TabBar background
        self.fill_rect(frect(0.0, 0.0, w, bar_h), D2dTheme::BG_CHROME);
        self.draw_line(0.0, bar_h - 0.5, w, bar_h - 0.5, D2dTheme::BORDER_HAIRLINE, 1.0);

        // Home button
        let home_active = state.active_tab_idx.is_none();
        if home_active || state.hover_home {
            self.fill_rrect(
                r2f(lo.home_rect),
                6.0,
                if home_active {
                    D2dTheme::BG_SURFACE_HOVER
                } else {
                    D2dTheme::BG_SURFACE
                },
            );
        }
        self.draw_hub_glyph(
            lo.home_rect,
            if home_active || state.hover_home {
                D2dTheme::TEXT_PRIMARY
            } else {
                D2dTheme::TEXT_SECONDARY
            },
            home_active || state.hover_home,
        );

        // Left browser-style navigation buttons: Back (Alt+←) & Reload (Ctrl+R) right next to Home
        let active_is_web = state
            .active_tab_idx
            .and_then(|i| state.tabs.get(i))
            .map(|t| t.is_web)
            .unwrap_or(false);
        for (idx, r, hovered) in [
            (0usize, lo.nav_back_rect, state.hover_nav_back),
            (1usize, lo.nav_reload_rect, state.hover_nav_reload),
        ] {
            if hovered && active_is_web {
                self.fill_rrect(r2f(r), 5.0, D2dTheme::BG_SURFACE_HOVER);
            }
            let col = if !active_is_web {
                D2dTheme::rgb(64, 64, 72)
            } else if hovered {
                D2dTheme::TEXT_PRIMARY
            } else {
                D2dTheme::TEXT_SECONDARY
            };
            let bg_col = if hovered && active_is_web {
                D2dTheme::BG_SURFACE_HOVER
            } else {
                D2dTheme::BG_CHROME
            };
            self.draw_right_btn_glyph(idx, r, col, bg_col, false, true);
        }
        // Hairline separator between browser nav controls and the tab strip
        let sep_x = lo.nav_reload_rect.right as f32 + 4.5;
        self.draw_line(sep_x, 10.0, sep_x, bar_h - 10.0, D2dTheme::BORDER_HAIRLINE, 1.0);

        // Subtle overflow indicators when more tabs exist left/right (mouse-wheel over tab bar scrolls smoothly)
        if lo.tab_start_idx > 0 {
            let left_ind_x = lo.nav_reload_rect.right as f32 + 6.5;
            self.fill_rrect(
                frect(left_ind_x, 11.0, left_ind_x + 2.5, (D2dTheme::TAB_BAR_H - 9) as f32),
                1.2,
                D2dTheme::PRIMARY_BG,
            );
        }
        if lo.max_visible_tabs > 0 && lo.tab_start_idx + lo.max_visible_tabs < state.tabs.len() {
            let rx_ind = lo.new_tab_rect.left as f32 - 3.5;
            self.fill_rrect(
                frect(rx_ind, 11.0, rx_ind + 2.5, (D2dTheme::TAB_BAR_H - 9) as f32),
                1.2,
                D2dTheme::PRIMARY_BG,
            );
        }

        // Tabs
        for (i, tab) in state.tabs.iter().enumerate() {
            let Some(&tr) = lo.tab_rects.get(i) else {
                continue;
            };
            if tr.right <= tr.left {
                continue;
            }
            let is_active = state.active_tab_idx == Some(i);
            let is_hover = state.hover_tab == Some(i);
            let tf = r2f(tr);

            if is_active {
                // Flush-to-top browser tab reaching y=0 (Fitts's Law infinite top-edge click target!)
                self.fill_rect(
                    frect(tf.left, 0.0, tf.right, bar_h + 1.0),
                    D2dTheme::BG_CANVAS,
                );
                // Crisp 2px top accent indicator along y=0 + 1px side hairlines
                self.fill_rect(
                    frect(tf.left + 1.0, 0.0, tf.right - 1.0, 2.0),
                    D2dTheme::DOT_WEB,
                );
                self.draw_line(tf.left + 0.5, 0.0, tf.left + 0.5, bar_h, D2dTheme::BORDER_HAIRLINE, 1.0);
                self.draw_line(tf.right - 0.5, 0.0, tf.right - 0.5, bar_h, D2dTheme::BORDER_HAIRLINE, 1.0);
            } else {
                if is_hover {
                    self.fill_rrect(
                        frect(tf.left + 1.0, 2.0, tf.right - 1.0, tf.bottom - 2.0),
                        5.0,
                        D2dTheme::BG_SURFACE,
                    );
                }
                if i + 1 < state.tabs.len() && state.active_tab_idx != Some(i + 1) && !is_hover {
                    self.draw_line(
                        tf.right + 0.5,
                        tf.top + 9.0,
                        tf.right + 0.5,
                        tf.bottom - 9.0,
                        D2dTheme::TAB_SEP,
                        1.0,
                    );
                }
            }

            // Icon
            let ico_y = tf.top + ((tf.bottom - tf.top) - 16.0) * 0.5;
            let ico_r = frect(tf.left + 9.0, ico_y, tf.left + 25.0, ico_y + 16.0);
            self.draw_app_icon_or_monogram(&tab.exe_path, &tab.web_url, &tab.name, tab.is_web, ico_r);

            // Status dot
            let dot_col = match tab.state {
                Some(TabState::Embedded) if tab.is_sleeping => D2dTheme::DOT_IDLE,
                Some(TabState::Embedded) if tab.is_web => D2dTheme::DOT_WEB,
                Some(TabState::Embedded) => D2dTheme::DOT_LIVE,
                Some(TabState::Launching) => D2dTheme::DOT_BUSY,
                Some(TabState::Error) => D2dTheme::DOT_ERROR,
                _ => D2dTheme::DOT_IDLE,
            };
            self.fill_circle(tf.left + 24.5, ico_y + 14.5, 3.0, dot_col);

            // Unread message / notification badge (top-right of tab icon — works for fMess, Messenger, FB, IG, Discord, etc.)
            if tab.unread_count > 0 {
                let badge_txt = if tab.unread_count > 9 {
                    "9+".to_string()
                } else {
                    tab.unread_count.to_string()
                };
                let bw = if badge_txt.len() > 1 { 15.0 } else { 12.0 };
                let br = frect(ico_r.right - bw + 4.5, ico_r.top - 3.5, ico_r.right + 4.5, ico_r.top + 7.5);
                self.fill_rrect(br, 5.5, D2dTheme::rgb(232, 68, 82));
                self.draw_text(&badge_txt, &self.fmt_badge_tiny, br, D2dTheme::PRIMARY_BG_HOVER);
            } else if tab.has_unread_dot {
                self.fill_circle(ico_r.right + 0.5, ico_r.top + 1.0, 3.5, D2dTheme::rgb(232, 68, 82));
            }

            // Audio indicator button
            let cr = lo.tab_close_rects[i];
            let mut text_right = if cr.right > cr.left {
                cr.left as f32 - 4.0
            } else {
                tf.right - 6.0
            };
            let ar = lo.tab_audio_rects[i];
            if ar.right > ar.left && (tab.has_active_audio || tab.is_audio_muted) {
                let ah = state.hover_tab_audio == Some(i);
                if ah {
                    self.fill_rrect(r2f(ar), 4.0, D2dTheme::MORE_HOVER);
                }
                self.draw_speaker_glyph(
                    ar,
                    tab.is_audio_muted,
                    if tab.is_audio_muted {
                        D2dTheme::DOT_ERROR
                    } else if ah || is_active {
                        D2dTheme::DOT_LIVE
                    } else {
                        D2dTheme::TEXT_SECONDARY
                    },
                );
                text_right = ar.left as f32 - 3.0;
            }

            // Title text (only if tab is wide enough beyond the icon)
            if text_right > tf.left + 36.0 {
                let mut label = if !tab.live_title.is_empty() {
                    tab.live_title.clone()
                } else {
                    tab.name.clone()
                };
                if tab.is_sleeping {
                    label.push_str(" · Ngủ");
                }
                let text_r = frect(tf.left + 31.0, tf.top, text_right, tf.bottom);
                let txt_col = if is_active {
                    D2dTheme::TEXT_PRIMARY
                } else if tab.is_sleeping {
                    D2dTheme::TEXT_MUTED
                } else {
                    D2dTheme::TEXT_SECONDARY
                };
                self.draw_text(
                    &label,
                    if is_active { &self.fmt_tab_bold } else { &self.fmt_tab },
                    text_r,
                    txt_col,
                );
            }

            // Close tab 'x'
            if cr.right > cr.left {
                let ch = state.hover_tab_close == Some(i);
                if ch {
                    self.fill_rrect(r2f(cr), 4.0, D2dTheme::MORE_HOVER);
                }
                if is_active || is_hover || ch {
                    let cx = (cr.left + cr.right) as f32 * 0.5;
                    let cy = (cr.top + cr.bottom) as f32 * 0.5;
                    let cc = if ch {
                        D2dTheme::TEXT_PRIMARY
                    } else {
                        D2dTheme::TEXT_MUTED
                    };
                    self.draw_line(cx - 3.2, cy - 3.2, cx + 3.2, cy + 3.2, cc, 1.3);
                    self.draw_line(cx + 3.2, cy - 3.2, cx - 3.2, cy + 3.2, cc, 1.3);
                }
            }
        }

        // '+' New Tab button
        if state.hover_new_tab {
            self.fill_rrect(r2f(lo.new_tab_rect), 6.0, D2dTheme::BG_SURFACE_HOVER);
        }
        {
            let r = lo.new_tab_rect;
            let cx = (r.left + r.right) as f32 * 0.5;
            let cy = (r.top + r.bottom) as f32 * 0.5;
            let c = if state.hover_new_tab {
                D2dTheme::TEXT_PRIMARY
            } else {
                D2dTheme::TEXT_SECONDARY
            };
            self.draw_line(cx - 4.5, cy, cx + 4.5, cy, c, 1.4);
            self.draw_line(cx, cy - 4.5, cx, cy + 4.5, c, 1.4);
        }

        // Right utility & window control buttons (0=Detach native, 1=Reattach native, 2=Settings, 3=Min, 4=Max, 5=Close)
        let has_active_tab = state.active_tab_idx.is_some();

        // AdBlock Shield + live blocked counter pill (WebView2 tabs)
        if active_is_web && lo.adblock_btn_rect.right > lo.adblock_btn_rect.left {
            let abr = r2f(lo.adblock_btn_rect);
            let ab_on = state.active_web_adblock_on;
            let ab_hov = state.hover_adblock_btn;
            let bg = if ab_on {
                if ab_hov {
                    D2dTheme::rgba(46, 168, 100, 0.30)
                } else {
                    D2dTheme::rgba(36, 138, 82, 0.18)
                }
            } else if ab_hov {
                D2dTheme::BG_SURFACE_HOVER
            } else {
                D2dTheme::BG_SURFACE
            };
            let border = if ab_on {
                D2dTheme::rgba(82, 206, 136, if ab_hov { 0.72 } else { 0.42 })
            } else {
                D2dTheme::BORDER_HAIRLINE
            };
            let fg = if ab_on {
                D2dTheme::rgb(112, 226, 158)
            } else if ab_hov {
                D2dTheme::TEXT_PRIMARY
            } else {
                D2dTheme::TEXT_MUTED
            };
            self.fill_rrect(abr, 6.0, bg);
            self.draw_rrect(
                frect(abr.left + 0.5, abr.top + 0.5, abr.right - 0.5, abr.bottom - 0.5),
                6.0,
                border,
                1.0,
                false,
            );
            let shield_cx = abr.left + 13.0;
            let shield_cy = (abr.top + abr.bottom) * 0.5;
            self.draw_shield_glyph(shield_cx, shield_cy, fg, !ab_on);
            let cnt_label = if !ab_on {
                "Tắt".to_string()
            } else if state.active_web_blocked_count > 99 {
                "99+".to_string()
            } else {
                state.active_web_blocked_count.to_string()
            };
            self.draw_text(
                &cnt_label,
                &self.fmt_shield_count,
                frect(abr.left + 21.0, abr.top, abr.right - 4.0, abr.bottom),
                if ab_on { D2dTheme::TEXT_PRIMARY } else { fg },
            );
        }
        // Browsing History clock icon button (always accessible from any tab, Ctrl+H)
        if lo.history_btn_rect.right > lo.history_btn_rect.left {
            let hr = r2f(lo.history_btn_rect);
            let h_hov = state.hover_history_btn;
            if h_hov {
                self.fill_rrect(hr, 5.0, D2dTheme::BG_SURFACE_HOVER);
            }
            let hcol = if h_hov {
                D2dTheme::TEXT_PRIMARY
            } else {
                D2dTheme::TEXT_SECONDARY
            };
            let cx = (hr.left + hr.right) * 0.5;
            let cy = (hr.top + hr.bottom) * 0.5;
            // Clean vector clock face + hands
            self.draw_rrect(
                frect(cx - 5.8, cy - 5.8, cx + 5.8, cy + 5.8),
                5.8,
                hcol,
                1.35,
                false,
            );
            self.draw_line(cx, cy - 3.4, cx, cy, hcol, 1.35);
            self.draw_line(cx, cy, cx + 2.7, cy + 1.5, hcol, 1.35);
        }
        // Live Resource Monitor pulse icon button (always accessible from any tab!)
        if lo.monitor_btn_rect.right > lo.monitor_btn_rect.left {
            let mr = r2f(lo.monitor_btn_rect);
            let m_open = state.monitor_open;
            let m_hov = state.hover_monitor_btn;
            if m_open || m_hov {
                self.fill_rrect(
                    mr,
                    5.0,
                    if m_open {
                        D2dTheme::rgba(46, 168, 100, if m_hov { 0.30 } else { 0.20 })
                    } else {
                        D2dTheme::BG_SURFACE_HOVER
                    },
                );
            }
            let mcol = if m_open {
                D2dTheme::rgb(112, 226, 158)
            } else if m_hov {
                D2dTheme::TEXT_PRIMARY
            } else {
                D2dTheme::TEXT_SECONDARY
            };
            let cx = (mr.left + mr.right) * 0.5;
            let cy = (mr.top + mr.bottom) * 0.5;
            // Activity heartbeat pulse glyph
            self.draw_line(cx - 6.5, cy, cx - 3.5, cy, mcol, 1.35);
            self.draw_line(cx - 3.5, cy, cx - 1.5, cy - 4.8, mcol, 1.35);
            self.draw_line(cx - 1.5, cy - 4.8, cx + 1.4, cy + 4.8, mcol, 1.35);
            self.draw_line(cx + 1.4, cy + 4.8, cx + 3.4, cy, mcol, 1.35);
            self.draw_line(cx + 3.4, cy, cx + 6.5, cy, mcol, 1.35);
        }
        for idx in 0..6 {
            let r = lo.right_btn_rects[idx];
            if r.right <= r.left {
                continue;
            }
            let hovered = state.hover_right_btn == Some(idx);
            let enabled = idx >= 2 || (has_active_tab && !active_is_web);
            if hovered && enabled {
                if idx == 5 {
                    self.fill_rect(r2f(r), D2dTheme::CLOSE_HOVER);
                } else if idx >= 3 {
                    self.fill_rect(r2f(r), D2dTheme::BG_SURFACE_HOVER);
                } else {
                    self.fill_rrect(r2f(r), 5.0, D2dTheme::BG_SURFACE_HOVER);
                }
            }
            let col = if idx == 5 && hovered {
                D2dTheme::PRIMARY_BG_HOVER
            } else if !enabled {
                D2dTheme::rgb(64, 64, 72)
            } else if hovered {
                D2dTheme::TEXT_PRIMARY
            } else {
                D2dTheme::TEXT_SECONDARY
            };
            let bg_col = if hovered && enabled {
                if idx == 5 {
                    D2dTheme::CLOSE_HOVER
                } else {
                    D2dTheme::BG_SURFACE_HOVER
                }
            } else {
                D2dTheme::BG_CHROME
            };
            self.draw_right_btn_glyph(idx, r, col, bg_col, state.is_maximized, active_is_web);
        }

        // Compact collapsible Address/Google Search toggle pill inside top tab chrome
        let atr = lo.addr_toggle_rect;
        if atr.right > atr.left {
            let open = state.address_bar_open;
            let hov = state.hover_addr_toggle;
            let fill = if open {
                D2dTheme::rgba(112, 168, 245, if hov { 0.24 } else { 0.17 })
            } else if hov {
                D2dTheme::BG_SURFACE_HOVER
            } else {
                D2dTheme::rgb(28, 29, 36)
            };
            let border = if open {
                D2dTheme::rgba(112, 168, 245, 0.60)
            } else if hov {
                D2dTheme::BORDER_HOVER
            } else {
                D2dTheme::rgb(54, 55, 66)
            };
            self.fill_rrect(r2f(atr), 6.0, fill);
            self.draw_rrect(r2f(atr), 6.0, border, 1.0, false);

            let icon_col = if open {
                D2dTheme::DOT_WEB
            } else if hov {
                D2dTheme::TEXT_PRIMARY
            } else {
                D2dTheme::TEXT_SECONDARY
            };
            let pw = atr.right - atr.left;
            if pw >= 62 {
                let gx = atr.left as f32 + 11.0;
                let gy = (atr.top + atr.bottom) as f32 * 0.5 - 0.5;
                self.draw_rrect(frect(gx - 3.6, gy - 3.6, gx + 3.6, gy + 3.6), 3.6, icon_col, 1.35, false);
                self.draw_line(gx + 2.7, gy + 2.7, gx + 5.0, gy + 5.0, icon_col, 1.4);

                let mut label = state.address_bar_text.trim().to_string();
                if label.is_empty() {
                    label = "Tìm · URL".into();
                } else {
                    if let Some(rest) = label.strip_prefix("https://") {
                        label = rest.to_string();
                    } else if let Some(rest) = label.strip_prefix("http://") {
                        label = rest.to_string();
                    }
                    if let Some(stripped) = label.strip_prefix("www.") {
                        label = stripped.to_string();
                    }
                    if let Some((host_only, _)) = label.split_once('/') {
                        if !host_only.is_empty() {
                            label = host_only.to_string();
                        }
                    }
                }
                self.draw_text(
                    &label,
                    &self.fmt_small,
                    frect(
                        atr.left as f32 + 19.0,
                        atr.top as f32,
                        atr.right as f32 - 14.0,
                        atr.bottom as f32,
                    ),
                    if open || hov {
                        D2dTheme::TEXT_PRIMARY
                    } else {
                        D2dTheme::TEXT_SECONDARY
                    },
                );
                let cx = atr.right as f32 - 8.5;
                let cy = (atr.top + atr.bottom) as f32 * 0.5;
                if open {
                    self.draw_line(cx - 2.6, cy + 1.3, cx, cy - 1.5, icon_col, 1.25);
                    self.draw_line(cx, cy - 1.5, cx + 2.6, cy + 1.3, icon_col, 1.25);
                } else {
                    self.draw_line(cx - 2.6, cy - 1.3, cx, cy + 1.5, icon_col, 1.25);
                    self.draw_line(cx, cy + 1.5, cx + 2.6, cy - 1.3, icon_col, 1.25);
                }
            } else {
                let gx = (atr.left + atr.right) as f32 * 0.5 - 1.0;
                let gy = (atr.top + atr.bottom) as f32 * 0.5 - 1.0;
                self.draw_rrect(frect(gx - 4.0, gy - 4.0, gx + 4.0, gy + 4.0), 4.0, icon_col, 1.4, false);
                self.draw_line(gx + 3.0, gy + 3.0, gx + 5.5, gy + 5.5, icon_col, 1.45);
            }
        }

        // Expanded Collapsible Browser Address + Google Search Bar (y = TAB_BAR_H .. TAB_BAR_H + ADDR_BAR_H)
        if state.address_bar_open {
            let ay = bar_h;
            let ab = ay + D2dTheme::ADDR_BAR_H as f32;
            self.fill_rect(frect(0.0, ay, w, ab), D2dTheme::BG_CHROME);
            self.draw_line(0.0, ay, w, ay, D2dTheme::BORDER_HAIRLINE, 1.0);
            self.draw_line(0.0, ab - 0.5, w, ab - 0.5, D2dTheme::BORDER_HAIRLINE, 1.0);

            // Forward [→] button
            let fr = lo.addr_fwd_rect;
            if fr.right > fr.left {
                if active_is_web && state.hover_addr_fwd {
                    self.fill_rrect(r2f(fr), 6.0, D2dTheme::BG_SURFACE_HOVER);
                }
                let fcol = if !active_is_web {
                    D2dTheme::rgb(64, 64, 72)
                } else if state.hover_addr_fwd {
                    D2dTheme::TEXT_PRIMARY
                } else {
                    D2dTheme::TEXT_SECONDARY
                };
                let cx = (fr.left + fr.right) as f32 * 0.5;
                let cy = (fr.top + fr.bottom) as f32 * 0.5;
                self.draw_line(cx - 5.0, cy, cx + 5.0, cy, fcol, 1.6);
                self.draw_line(cx + 1.0, cy - 4.0, cx + 5.0, cy, fcol, 1.6);
                self.draw_line(cx + 1.0, cy + 4.0, cx + 5.0, cy, fcol, 1.6);
            }

            // Rounded Omnibox capsule (exact #141418 dark well matching WM_CTLCOLOREDIT)
            let cr = lo.addr_bar_rect;
            if cr.right > cr.left {
                self.fill_rrect(r2f(cr), 8.0, D2dTheme::rgb(20, 20, 24));
                self.draw_rrect(r2f(cr), 8.0, D2dTheme::rgba(112, 168, 245, 0.55), 1.0, false);

                // Magnifying glass badge inside left of omnibox
                let gx = cr.left as f32 + 13.0;
                let gy = (cr.top + cr.bottom) as f32 * 0.5 - 0.5;
                self.draw_rrect(frect(gx - 4.4, gy - 4.4, gx + 4.4, gy + 4.4), 4.4, D2dTheme::DOT_WEB, 1.45, false);
                self.draw_line(gx + 3.2, gy + 3.2, gx + 6.0, gy + 6.0, D2dTheme::DOT_WEB, 1.55);

                // Clear (×) button inside right of capsule
                let xr = lo.addr_clear_rect;
                if xr.right > xr.left {
                    if state.hover_addr_clear {
                        self.fill_rrect(r2f(xr), 5.0, D2dTheme::BG_SURFACE_HOVER);
                    }
                    let xcol = if state.hover_addr_clear {
                        D2dTheme::TEXT_PRIMARY
                    } else {
                        D2dTheme::TEXT_MUTED
                    };
                    let cx = (xr.left + xr.right) as f32 * 0.5;
                    let cy = (xr.top + xr.bottom) as f32 * 0.5;
                    self.draw_line(cx - 3.5, cy - 3.5, cx + 3.5, cy + 3.5, xcol, 1.35);
                    self.draw_line(cx - 3.5, cy + 3.5, cx + 3.5, cy - 3.5, xcol, 1.35);
                }
            }

            // [Tìm / Đi] primary CTA button
            let gr = lo.addr_go_rect;
            if gr.right > gr.left {
                self.fill_rrect(
                    r2f(gr),
                    7.0,
                    if state.hover_addr_go {
                        D2dTheme::PRIMARY_BG_HOVER
                    } else {
                        D2dTheme::PRIMARY_BG
                    },
                );
                self.draw_text("Tìm / Đi", &self.fmt_small_center, r2f(gr), D2dTheme::PRIMARY_FG);
            }

            // [+ Tab mới] secondary button
            let nr = lo.addr_newtab_rect;
            if nr.right > nr.left {
                self.fill_rrect(
                    r2f(nr),
                    7.0,
                    if state.hover_addr_newtab {
                        D2dTheme::BG_SURFACE_HOVER
                    } else {
                        D2dTheme::BG_SURFACE
                    },
                );
                self.draw_rrect(
                    r2f(nr),
                    7.0,
                    if state.hover_addr_newtab {
                        D2dTheme::BORDER_HOVER
                    } else {
                        D2dTheme::BORDER_HAIRLINE
                    },
                    1.0,
                    false,
                );
                self.draw_text(
                    "+ Tab",
                    &self.fmt_small_center,
                    r2f(nr),
                    if state.hover_addr_newtab {
                        D2dTheme::TEXT_PRIMARY
                    } else {
                        D2dTheme::TEXT_SECONDARY
                    },
                );
            }

            // [▲] collapse button
            let kr = lo.addr_collapse_rect;
            if kr.right > kr.left {
                if state.hover_addr_collapse {
                    self.fill_rrect(r2f(kr), 6.0, D2dTheme::BG_SURFACE_HOVER);
                }
                let kcol = if state.hover_addr_collapse {
                    D2dTheme::TEXT_PRIMARY
                } else {
                    D2dTheme::TEXT_SECONDARY
                };
                let cx = (kr.left + kr.right) as f32 * 0.5;
                let cy = (kr.top + kr.bottom) as f32 * 0.5;
                self.draw_line(cx - 4.0, cy + 2.0, cx, cy - 2.5, kcol, 1.5);
                self.draw_line(cx, cy - 2.5, cx + 4.0, cy + 2.0, kcol, 1.5);
            }
        }

        let chrome_h = chrome_top_dip as f32;

        // 2. Workspace area (either Home/Discover OR Active Tab Overlay)
        if state.active_tab_idx.is_none() {
            unsafe {
                self.rt
                    .PushAxisAlignedClip(&frect(0.0, chrome_h, w, h), windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            }
            self.render_dashboard(state, lo);
            unsafe {
                self.rt.PopAxisAlignedClip();
            }
        } else if let Some(title) = state.overlay_title {
            let cy = chrome_h + (h - chrome_h) * 0.5;
            self.draw_text(
                title,
                &self.fmt_overlay_title,
                frect(40.0, cy - 52.0, (w - 40.0).max(80.0), cy - 18.0),
                D2dTheme::TEXT_PRIMARY,
            );
            if let Some(sub) = state.overlay_subtitle {
                self.draw_text(
                    sub,
                    &self.fmt_overlay_sub,
                    frect(40.0, cy - 16.0, (w - 40.0).max(80.0), cy + 16.0),
                    D2dTheme::TEXT_SECONDARY,
                );
            }
            if state.overlay_show_retry {
                let rr = r2f(lo.retry_btn_rect);
                self.fill_rrect(
                    rr,
                    7.0,
                    if state.hover_retry {
                        D2dTheme::PRIMARY_BG_HOVER
                    } else {
                        D2dTheme::PRIMARY_BG
                    },
                );
                self.draw_text("Thử lại", &self.fmt_btn, rr, D2dTheme::PRIMARY_FG);
            }
        }

        // Tooltips are rendered by FloatingTooltip TopMost popup (visible above both Home & docked tabs).
        let _ = (state.tooltip_text, state.tooltip_pos);

        let res = unsafe { self.rt.EndDraw(None, None) };
        unsafe {
            let _ = BitBlt(hdc, 0, 0, wi, paint_h, self.mem_dc, 0, 0, SRCCOPY);
            if paint_h < hi && !self.canvas_brush.0.is_null() {
                let rest = RECT {
                    left: 0,
                    top: paint_h,
                    right: wi,
                    bottom: hi,
                };
                let _ = FillRect(hdc, &rest, self.canvas_brush);
            }
            let _ = EndPaint(self.hwnd, &ps);
        }
        res
    }

    fn render_dashboard(&mut self, state: &HubRenderState, lo: &HubLayoutRects) {
        let w = state.width;
        let pad_x = ((w - 1040) / 2).max(36);
        let content_w = (w - pad_x * 2).max(400);
        let header_y = (D2dTheme::chrome_top_h(state.address_bar_open) + 28 - state.scroll_y) as f32;

        // Title + Subtitle (clamped strictly before right-aligned action buttons -> 0px overlap at 860px!)
        self.draw_text(
            "RustHub",
            &self.fmt_heading,
            frect(pad_x as f32, header_y - 2.0, (pad_x + 120) as f32, header_y + 34.0),
            D2dTheme::TEXT_PRIMARY,
        );
        let sub_left = pad_x as f32 + 114.0;
        let sub_right = ((lo.btn_action_1.left - 14) as f32).min(pad_x as f32 + 480.0);
        if sub_right - sub_left >= 90.0 {
            self.draw_text(
                "Native Rust · Direct2D · WebView2 gộp nhân",
                &self.fmt_small,
                frect(sub_left, header_y + 8.0, sub_right, header_y + 28.0),
                D2dTheme::TEXT_MUTED,
            );
        }

        // Segmented switcher pill container
        let seg_bg = frect(
            lo.seg_my_apps.left as f32 - 3.0,
            lo.seg_my_apps.top as f32 - 3.0,
            lo.seg_discover.right as f32 + 3.0,
            lo.seg_my_apps.bottom as f32 + 3.0,
        );
        self.fill_rrect(seg_bg, 8.0, D2dTheme::BG_CHROME);
        self.draw_rrect(seg_bg, 8.0, D2dTheme::BORDER_HAIRLINE, 1.0, false);

        for (i, (r, label)) in [
            (lo.seg_my_apps, "Ứng dụng của tôi"),
            (lo.seg_discover, "Khám phá & Cài"),
        ]
        .iter()
        .enumerate()
        {
            let active = state.page_index == i;
            let hov = state.hover_seg == Some(i);
            if active || hov {
                self.fill_rrect(
                    r2f(*r),
                    6.0,
                    if active {
                        D2dTheme::BG_SURFACE_HOVER
                    } else {
                        D2dTheme::BG_SURFACE
                    },
                );
            }
            self.draw_text(
                label,
                &self.fmt_small_center,
                r2f(*r),
                if active {
                    D2dTheme::TEXT_PRIMARY
                } else {
                    D2dTheme::TEXT_SECONDARY
                },
            );
        }

        // Top-right action buttons + visible History pill on switcher row
        self.draw_pill_btn(lo.btn_history, "Lịch sử duyệt", false, state.hover_btn_history);
        if state.page_index == 0 {
            self.draw_pill_btn(lo.btn_action_1, "+ Thêm app", true, state.hover_top_btn == Some(0));
            self.draw_pill_btn(lo.btn_action_2, "Gắn cửa sổ", false, state.hover_top_btn == Some(1));
            self.draw_pill_btn(
                lo.btn_action_3,
                if state.is_checking_updates {
                    "Đang kiểm tra..."
                } else {
                    "Kiểm tra cập nhật"
                },
                false,
                state.hover_top_btn == Some(2),
            );
            self.draw_pill_btn(lo.btn_action_4, "Mở tất cả", false, state.hover_top_btn == Some(3));
        } else {
            self.draw_pill_btn(lo.btn_action_1, "+ Cài từ GitHub", true, state.hover_top_btn == Some(0));
            self.draw_pill_btn(
                lo.btn_action_2,
                if state.is_checking_updates {
                    "Đang kiểm tra..."
                } else {
                    "Kiểm tra cập nhật"
                },
                false,
                state.hover_top_btn == Some(1),
            );
        }

        // Banner notice
        let mut cursor_y = lo.seg_my_apps.bottom + 14;
        if !state.banner_notice.is_empty() {
            let br = frect(
                pad_x as f32,
                cursor_y as f32,
                (pad_x + content_w) as f32,
                (cursor_y + 32) as f32,
            );
            self.fill_rrect(br, 7.0, D2dTheme::BG_SURFACE);
            self.draw_rrect(br, 7.0, D2dTheme::BORDER_HOVER, 1.0, false);
            self.draw_text(
                state.banner_notice,
                &self.fmt_small,
                frect(br.left + 12.0, br.top, br.right - 12.0, br.bottom),
                D2dTheme::TEXT_PRIMARY,
            );
            cursor_y += 42;
        }
        let _ = cursor_y;

        if state.page_index == 0 {
            // My Apps Cards
            for (i, card) in state.app_cards.iter().enumerate() {
                let Some(&cr) = lo.app_card_rects.get(i) else {
                    continue;
                };
                let hovered = state.hover_card == Some(i);
                let rf = r2f(cr);
                self.fill_rrect(
                    rf,
                    10.0,
                    if hovered {
                        D2dTheme::BG_SURFACE_HOVER
                    } else {
                        D2dTheme::BG_SURFACE
                    },
                );
                self.draw_rrect(
                    rf,
                    10.0,
                    if hovered {
                        D2dTheme::BORDER_HOVER
                    } else {
                        D2dTheme::BORDER_HAIRLINE
                    },
                    1.0,
                    false,
                );

                // Icon well
                let well = frect(rf.left + 14.0, rf.top + 16.0, rf.left + 52.0, rf.top + 54.0);
                self.fill_rrect(well, 9.0, D2dTheme::BG_ICON_WELL);
                let ico_r = frect(well.left + 7.0, well.top + 7.0, well.right - 7.0, well.bottom - 7.0);
                self.draw_app_icon_or_monogram(
                    &card.app.resolved_executable_path(),
                    &card.app.web_url,
                    &card.app.name,
                    card.app.is_web_app(),
                    ico_r,
                );

                // Title & subtitle
                self.draw_text(
                    &card.app.name,
                    &self.fmt_card_title,
                    frect(rf.left + 64.0, rf.top + 15.0, rf.right - 38.0, rf.top + 36.0),
                    D2dTheme::TEXT_PRIMARY,
                );
                let sub = if !card.app.subtitle.is_empty() {
                    card.app.subtitle.clone()
                } else if card.app.is_web_app() {
                    format!("WebView2 gộp · {}", card.app.web_url)
                } else {
                    card.app.category.clone()
                };
                self.draw_text(
                    &sub,
                    &self.fmt_sub,
                    frect(rf.left + 64.0, rf.top + 36.0, rf.right - 16.0, rf.top + 54.0),
                    D2dTheme::TEXT_SECONDARY,
                );

                // Bottom status row
                let dot_c = if !card.busy_text.is_empty() {
                    D2dTheme::DOT_BUSY
                } else if card.is_live && !card.is_sleeping {
                    D2dTheme::DOT_LIVE
                } else if !card.exists {
                    D2dTheme::DOT_ERROR
                } else if card.app.is_web_app() {
                    D2dTheme::DOT_WEB
                } else {
                    D2dTheme::DOT_IDLE
                };
                self.fill_circle(rf.left + 20.0, rf.bottom - 18.0, 3.5, dot_c);

                let status_str = if !card.busy_text.is_empty() {
                    card.busy_text.clone()
                } else if !card.app.is_web_app() && !card.installed_ver.is_empty() {
                    format!("{} · v{}", card.status_label, card.installed_ver)
                } else {
                    card.status_label.clone()
                };
                // Update pill if GitHub update found (use full card width for status when no pill is present!)
                let ur = lo.app_update_rects[i];
                let status_right = if ur.right > ur.left {
                    ur.left as f32 - 6.0
                } else {
                    rf.right - 14.0
                };
                self.draw_text(
                    &status_str,
                    &self.fmt_small,
                    frect(rf.left + 30.0, rf.bottom - 28.0, status_right, rf.bottom - 8.0),
                    D2dTheme::TEXT_MUTED,
                );

                if ur.right > ur.left {
                    let uh = state.hover_card_update == Some(i);
                    self.fill_rrect(
                        r2f(ur),
                        5.0,
                        if uh {
                            D2dTheme::PRIMARY_BG_HOVER
                        } else {
                            D2dTheme::PRIMARY_BG
                        },
                    );
                    self.draw_text(
                        &format!("↑ v{}", card.update_ver),
                        &self.fmt_small_center,
                        r2f(ur),
                        D2dTheme::PRIMARY_FG,
                    );
                }

                // "..." more menu button
                let mr = lo.app_more_rects[i];
                let mh = state.hover_more == Some(i);
                if mh {
                    self.fill_rrect(r2f(mr), 5.0, D2dTheme::MORE_HOVER);
                }
                let mcx = (mr.left + mr.right) as f32 * 0.5;
                let mcy = (mr.top + mr.bottom) as f32 * 0.5;
                let mc = if mh {
                    D2dTheme::TEXT_PRIMARY
                } else {
                    D2dTheme::TEXT_MUTED
                };
                self.fill_circle(mcx - 4.5, mcy, 1.4, mc);
                self.fill_circle(mcx, mcy, 1.4, mc);
                self.fill_circle(mcx + 4.5, mcy, 1.4, mc);
            }

            // "+ Thêm ứng dụng" dashed card
            let ar = r2f(lo.add_card_rect);
            if state.hover_add_card {
                self.fill_rrect(ar, 10.0, D2dTheme::BG_SURFACE);
            }
            self.draw_rrect(
                ar,
                10.0,
                if state.hover_add_card {
                    D2dTheme::BORDER_HOVER
                } else {
                    D2dTheme::BORDER_HAIRLINE
                },
                1.2,
                true,
            );
            self.draw_text(
                "+ Thêm app (.exe / Web URL) hoặc kéo thả vào đây",
                &self.fmt_small_center,
                ar,
                if state.hover_add_card {
                    D2dTheme::TEXT_PRIMARY
                } else {
                    D2dTheme::TEXT_SECONDARY
                },
            );
        } else {
            // Discover category filters
            let labels = [
                ("All", "Tất cả"),
                ("WebView2", "WebView2 gộp"),
                ("Native", "App Native"),
                ("Video", "Video"),
                ("Music", "Âm nhạc"),
                ("Social", "Mạng xã hội"),
            ];
            for (i, (key, fr)) in lo.filter_rects.iter().enumerate() {
                let active = state.discover_filter.eq_ignore_ascii_case(key);
                let hov = state.hover_filter == Some(i);
                let label = labels.iter().find(|(k, _)| *k == key.as_str()).map(|(_, l)| *l).unwrap_or(key);
                self.fill_rrect(
                    r2f(*fr),
                    13.0,
                    if active {
                        D2dTheme::PRIMARY_BG
                    } else if hov {
                        D2dTheme::BG_SURFACE_HOVER
                    } else {
                        D2dTheme::BG_SURFACE
                    },
                );
                if !active {
                    self.draw_rrect(r2f(*fr), 13.0, D2dTheme::BORDER_HAIRLINE, 1.0, false);
                }
                self.draw_text(
                    label,
                    &self.fmt_small_center,
                    r2f(*fr),
                    if active {
                        D2dTheme::PRIMARY_FG
                    } else {
                        D2dTheme::TEXT_SECONDARY
                    },
                );
            }

            // Discover visual section headers
            for (sec_title, sy, is_web_sec) in &lo.cat_sections {
                let syf = *sy as f32;
                let dot_c = if *is_web_sec {
                    D2dTheme::DOT_WEB
                } else {
                    D2dTheme::DOT_LIVE
                };
                self.fill_circle(pad_x as f32 + 5.0, syf + 10.0, 3.2, dot_c);
                self.draw_text(
                    sec_title,
                    &self.fmt_small,
                    frect(
                        (pad_x + 15) as f32,
                        syf,
                        (pad_x + content_w) as f32,
                        syf + 20.0,
                    ),
                    if *is_web_sec {
                        D2dTheme::DOT_WEB
                    } else {
                        D2dTheme::TEXT_PRIMARY
                    },
                );
            }

            // Discover cards
            for (i, cat) in state.catalog_cards.iter().enumerate() {
                let Some(&cr) = lo.cat_card_rects.get(i) else {
                    continue;
                };
                let rf = r2f(cr);
                self.fill_rrect(rf, 10.0, D2dTheme::BG_SURFACE);
                self.draw_rrect(rf, 10.0, D2dTheme::BORDER_HAIRLINE, 1.0, false);

                let is_shared = !cat.item.web_url.is_empty();
                let cat_ico_r = frect(rf.left + 14.0, rf.top + 12.0, rf.left + 34.0, rf.top + 32.0);
                self.draw_app_icon_or_monogram(
                    &cat.installed_exe_path,
                    &cat.item.web_url,
                    &cat.item.name,
                    is_shared,
                    cat_ico_r,
                );
                self.draw_text(
                    &cat.item.name,
                    &self.fmt_card_title,
                    frect(rf.left + 42.0, rf.top + 12.0, rf.right - 98.0, rf.top + 32.0),
                    D2dTheme::TEXT_PRIMARY,
                );
                // Stack badge top-right
                let badge_r = frect(rf.right - 94.0, rf.top + 12.0, rf.right - 12.0, rf.top + 30.0);
                self.fill_rrect(
                    badge_r,
                    5.0,
                    if is_shared {
                        D2dTheme::rgb(28, 38, 52)
                    } else {
                        D2dTheme::BG_ICON_WELL
                    },
                );
                self.draw_text(
                    &cat.item.stack_tag,
                    &self.fmt_small_center,
                    badge_r,
                    if is_shared {
                        D2dTheme::DOT_WEB
                    } else {
                        D2dTheme::TEXT_SECONDARY
                    },
                );

                // Description (2 lines wrap)
                self.draw_text(
                    &cat.item.description,
                    &self.fmt_wrap,
                    frect(rf.left + 14.0, rf.top + 36.0, rf.right - 14.0, rf.bottom - 38.0),
                    D2dTheme::TEXT_SECONDARY,
                );

                // Footer meta (repo or URL)
                let meta = if !cat.item.git_hub_repo.is_empty() {
                    cat.item.git_hub_repo.clone()
                } else {
                    cat.item.web_url.replace("https://", "")
                };
                self.draw_text(
                    &meta,
                    &self.fmt_small,
                    frect(rf.left + 14.0, rf.bottom - 30.0, rf.right - 116.0, rf.bottom - 10.0),
                    D2dTheme::TEXT_MUTED,
                );

                // Action button
                let br = lo.cat_btn_rects[i];
                let bh = state.hover_cat_btn == Some(i);
                let (btn_txt, primary) = if !cat.busy_text.is_empty() {
                    (cat.busy_text.as_str(), false)
                } else if !cat.update_ver.is_empty() {
                    ("Cập nhật", true)
                } else if cat.is_installed {
                    ("Mở ngay", false)
                } else if is_shared {
                    ("+ Thêm ngay", true)
                } else {
                    ("Tải & Cài", true)
                };
                self.draw_pill_btn(br, btn_txt, primary, bh);
            }
        }

        // Bottom shortcut & combined RAM footer bar
        let foot_y = (state.height - 30).max(lo.total_content_height - state.scroll_y - 26) as f32;
        self.draw_text(
            "Ctrl+T Trang chủ  ·  Ctrl+W Đóng tab  ·  Ctrl+Tab Chuyển tab  ·  Alt+←/→ Web  ·  Ctrl+Shift+D Tách",
            &self.fmt_small,
            frect(pad_x as f32, foot_y, (pad_x + content_w - 220) as f32, foot_y + 22.0),
            D2dTheme::TEXT_MUTED,
        );
        self.draw_text(
            state.total_ram_text,
            &self.fmt_small_right,
            frect((pad_x + content_w - 260) as f32, foot_y, (pad_x + content_w) as f32, foot_y + 22.0),
            D2dTheme::TEXT_SECONDARY,
        );
    }

    fn draw_pill_btn(&self, r: RECT, text: &str, primary: bool, hovered: bool) {
        let rf = r2f(r);
        let bg = if primary {
            if hovered {
                D2dTheme::PRIMARY_BG_HOVER
            } else {
                D2dTheme::PRIMARY_BG
            }
        } else if hovered {
            D2dTheme::BG_SURFACE_HOVER
        } else {
            D2dTheme::BG_SURFACE
        };
        self.fill_rrect(rf, 7.0, bg);
        if !primary {
            self.draw_rrect(
                rf,
                7.0,
                if hovered {
                    D2dTheme::BORDER_HOVER
                } else {
                    D2dTheme::BORDER_HAIRLINE
                },
                1.0,
                false,
            );
        }
        self.draw_text(
            text,
            &self.fmt_btn,
            rf,
            if primary {
                D2dTheme::PRIMARY_FG
            } else {
                D2dTheme::TEXT_PRIMARY
            },
        );
    }

    fn draw_hub_glyph(&self, r: RECT, col: D2D1_COLOR_F, accent: bool) {
        let cx = (r.left + r.right) as f32 * 0.5;
        let cy = (r.top + r.bottom) as f32 * 0.5;
        let s = 4.2;
        let ember = if accent {
            D2dTheme::rgb(249, 115, 22)
        } else {
            D2dTheme::rgb(214, 114, 52)
        };
        self.fill_rrect(frect(cx - 5.5, cy - 5.5, cx - 5.5 + s, cy - 5.5 + s), 1.2, col);
        self.fill_rrect(frect(cx + 1.3, cy - 5.5, cx + 1.3 + s, cy - 5.5 + s), 1.2, ember);
        self.fill_rrect(frect(cx - 5.5, cy + 1.3, cx - 5.5 + s, cy + 1.3 + s), 1.2, col);
        self.draw_rrect(frect(cx + 1.3, cy + 1.3, cx + 1.3 + s, cy + 1.3 + s), 1.2, col, 1.2, false);
    }

    fn draw_shield_glyph(&self, cx: f32, cy: f32, col: D2D1_COLOR_F, paused: bool) {
        // Crisp geometric shield: top peak + vertical flanks + tapered base
        let top_y = cy - 6.0;
        let sh_y = cy - 4.2;
        let mid_y = cy + 0.8;
        let bot_y = cy + 6.2;
        let hw = 4.8;
        self.draw_line(cx, top_y, cx - hw, sh_y, col, 1.3);
        self.draw_line(cx, top_y, cx + hw, sh_y, col, 1.3);
        self.draw_line(cx - hw, sh_y, cx - hw, mid_y, col, 1.3);
        self.draw_line(cx + hw, sh_y, cx + hw, mid_y, col, 1.3);
        self.draw_line(cx - hw, mid_y, cx, bot_y, col, 1.3);
        self.draw_line(cx + hw, mid_y, cx, bot_y, col, 1.3);
        if paused {
            self.draw_line(cx - 5.2, cy - 4.8, cx + 5.2, cy + 5.2, D2dTheme::DOT_ERROR, 1.4);
        } else {
            // Tiny crisp checkmark inside active shield
            self.draw_line(cx - 2.2, cy + 0.3, cx - 0.5, cy + 2.0, col, 1.3);
            self.draw_line(cx - 0.5, cy + 2.0, cx + 2.5, cy - 1.5, col, 1.3);
        }
    }

    fn draw_speaker_glyph(&self, r: RECT, muted: bool, col: D2D1_COLOR_F) {
        let cx = (r.left + r.right) as f32 * 0.5;
        let cy = (r.top + r.bottom) as f32 * 0.5;
        self.fill_rect(frect(cx - 5.0, cy - 2.0, cx - 2.2, cy + 2.0), col);
        self.draw_line(cx - 2.2, cy - 2.0, cx + 0.8, cy - 4.2, col, 1.4);
        self.draw_line(cx - 2.2, cy + 2.0, cx + 0.8, cy + 4.2, col, 1.4);
        self.draw_line(cx + 0.8, cy - 4.2, cx + 0.8, cy + 4.2, col, 1.4);
        if muted {
            self.draw_line(cx + 2.6, cy - 2.2, cx + 5.8, cy + 2.2, col, 1.3);
            self.draw_line(cx + 5.8, cy - 2.2, cx + 2.6, cy + 2.2, col, 1.3);
        } else {
            self.draw_line(cx + 3.0, cy - 2.2, cx + 3.8, cy, col, 1.3);
            self.draw_line(cx + 3.8, cy, cx + 3.0, cy + 2.2, col, 1.3);
            self.draw_line(cx + 5.0, cy - 3.6, cx + 6.0, cy, col, 1.2);
            self.draw_line(cx + 6.0, cy, cx + 5.0, cy + 3.6, col, 1.2);
        }
    }

    fn draw_right_btn_glyph(
        &self,
        idx: usize,
        r: RECT,
        col: D2D1_COLOR_F,
        bg_col: D2D1_COLOR_F,
        is_max: bool,
        active_is_web: bool,
    ) {
        let cx = (r.left + r.right) as f32 * 0.5;
        let cy = (r.top + r.bottom) as f32 * 0.5;
        match idx {
            0 => {
                if active_is_web {
                    // Browser Back arrow glyph (Alt+Left) for WebView2 tabs
                    self.draw_line(cx - 5.0, cy, cx + 5.0, cy, col, 1.35);
                    self.draw_line(cx - 5.0, cy, cx - 1.2, cy - 3.8, col, 1.35);
                    self.draw_line(cx - 5.0, cy, cx - 1.2, cy + 3.8, col, 1.35);
                } else {
                    // Detach / Pop-out glyph for native docked apps
                    self.draw_rrect(frect(cx - 5.0, cy - 4.0, cx + 4.0, cy + 5.0), 1.4, col, 1.2, false);
                    self.draw_line(cx, cy, cx + 5.5, cy - 5.5, col, 1.3);
                    self.draw_line(cx + 2.0, cy - 5.5, cx + 5.5, cy - 5.5, col, 1.3);
                    self.draw_line(cx + 5.5, cy - 5.5, cx + 5.5, cy - 2.0, col, 1.3);
                }
            }
            1 => {
                // Refresh / Reattach glyph (gap uses live button background -> zero dark square artifact on hover)
                self.draw_rrect(frect(cx - 4.5, cy - 4.5, cx + 4.5, cy + 4.5), 4.5, col, 1.25, false);
                self.fill_rect(frect(cx + 1.0, cy - 5.5, cx + 6.0, cy), bg_col);
                self.draw_line(cx + 2.0, cy - 4.5, cx + 5.0, cy - 4.5, col, 1.3);
                self.draw_line(cx + 5.0, cy - 4.5, cx + 5.0, cy - 1.5, col, 1.3);
            }
            2 => {
                // Settings sliders glyph
                self.draw_line(cx - 5.5, cy - 3.0, cx + 5.5, cy - 3.0, col, 1.25);
                self.draw_line(cx - 5.5, cy + 3.0, cx + 5.5, cy + 3.0, col, 1.25);
                self.fill_circle(cx - 2.0, cy - 3.0, 2.0, col);
                self.fill_circle(cx + 2.2, cy + 3.0, 2.0, col);
            }
            3 => {
                // Minimize
                self.draw_line(cx - 5.0, cy, cx + 5.0, cy, col, 1.2);
            }
            4 => {
                // Maximize / Restore
                if is_max {
                    self.draw_rrect(frect(cx - 4.5, cy - 2.5, cx + 2.5, cy + 4.5), 1.0, col, 1.2, false);
                    self.draw_line(cx - 2.5, cy - 4.5, cx + 4.5, cy - 4.5, col, 1.2);
                    self.draw_line(cx + 4.5, cy - 4.5, cx + 4.5, cy + 2.5, col, 1.2);
                } else {
                    self.draw_rrect(frect(cx - 4.5, cy - 4.5, cx + 4.5, cy + 4.5), 1.0, col, 1.2, false);
                }
            }
            5 => {
                // Close
                self.draw_line(cx - 4.5, cy - 4.5, cx + 4.5, cy + 4.5, col, 1.25);
                self.draw_line(cx + 4.5, cy - 4.5, cx - 4.5, cy + 4.5, col, 1.25);
            }
            _ => {}
        }
    }
}

unsafe fn make_fmt(
    dwrite: &IDWriteFactory,
    family: &str,
    weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
    size: f32,
    center: bool,
    wrap: bool,
) -> windows::core::Result<IDWriteTextFormat> {
    let fam = to_wide(family);
    let loc = to_wide("en-US");
    let fmt = dwrite.CreateTextFormat(
        PCWSTR(fam.as_ptr()),
        None,
        weight,
        DWRITE_FONT_STYLE_NORMAL,
        DWRITE_FONT_STRETCH_NORMAL,
        size,
        PCWSTR(loc.as_ptr()),
    )?;
    let _ = fmt.SetTextAlignment(if center {
        DWRITE_TEXT_ALIGNMENT_CENTER
    } else {
        DWRITE_TEXT_ALIGNMENT_LEADING
    });
    let _ = fmt.SetParagraphAlignment(if wrap {
        DWRITE_PARAGRAPH_ALIGNMENT_NEAR
    } else {
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER
    });
    let _ = fmt.SetWordWrapping(if wrap {
        DWRITE_WORD_WRAPPING_WRAP
    } else {
        DWRITE_WORD_WRAPPING_NO_WRAP
    });
    if !wrap {
        let trim = DWRITE_TRIMMING {
            granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
            delimiter: 0,
            delimiterCount: 0,
        };
        if let Ok(ellipsis) = dwrite.CreateEllipsisTrimmingSign(&fmt) {
            let _ = fmt.SetTrimming(&trim, &ellipsis);
        }
    }
    Ok(fmt)
}

pub fn mk_rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}

pub fn r2f(r: RECT) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.left as f32,
        top: r.top as f32,
        right: r.right as f32,
        bottom: r.bottom as f32,
    }
}

pub fn frect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: l,
        top: t,
        right: r,
        bottom: b,
    }
}

pub fn pt_in_rect(r: RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

/// Groups Discover catalog cards into visual sections:
/// `0` = Shared WebView2 (Video & Music), `1` = Shared WebView2 (Social), `2` = Native Desktop apps.
pub fn discover_card_group(item: &crate::store::CatalogAppItem) -> u8 {
    if !item.web_url.is_empty() {
        if item.category.eq_ignore_ascii_case("Social") {
            1
        } else {
            0
        }
    } else {
        2
    }
}
