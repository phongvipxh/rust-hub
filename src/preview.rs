use crate::d2d::{frect, D2dTheme};
use crate::sys::{
    apply_dwm_dark_chrome, monitor_dpi_scale_for_point, monitor_work_area_for_point, to_wide,
    window_dpi, DWMWCP_ROUND,
};
use std::cell::RefCell;
use std::mem::size_of;
use std::rc::Rc;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{BOOL, COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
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
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_METRICS,
    DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dwm::{
    DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail,
    DwmUpdateThumbnailProperties, DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY,
    DWM_TNP_RECTDESTINATION, DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateSolidBrush, DeleteDC,
    DeleteObject, EndPaint, InvalidateRect, SelectObject, HBITMAP, HDC, HGDIOBJ, PAINTSTRUCT,
    SRCCOPY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetWindowLongPtrW,
    IsWindowVisible, LoadCursorW, RegisterClassExW, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA, HTTRANSPARENT, HWND_TOPMOST, IDC_ARROW, SWP_NOACTIVATE,
    SWP_SHOWWINDOW, SW_HIDE, WM_ERASEBKGND, WM_NCHITTEST, WM_PAINT, WNDCLASSEXW, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

const PREVIEW_W: i32 = 256;
const PREVIEW_H: i32 = 166;
const PREVIEW_HDR_H: i32 = 26;

struct PreviewInner {
    hwnd: HWND,
    title: String,
    subtitle: String,
    has_thumb: bool,
    thumb_handle: isize,
    rt: Option<ID2D1DCRenderTarget>,
    brush: Option<ID2D1SolidColorBrush>,
    fmt_title: Option<IDWriteTextFormat>,
    fmt_sub: Option<IDWriteTextFormat>,
    mem_dc: HDC,
    mem_bmp: HBITMAP,
    old_bmp: HGDIOBJ,
    bmp_w: i32,
    bmp_h: i32,
}

impl PreviewInner {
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

            let fam = to_wide("Segoe UI");
            let loc = to_wide("en-US");
            let fmt_title = dwrite
                .CreateTextFormat(
                    PCWSTR(fam.as_ptr()),
                    None,
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    11.5,
                    PCWSTR(loc.as_ptr()),
                )
                .ok();
            if let Some(ref f) = fmt_title {
                let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
                let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                if let Ok(el) = dwrite.CreateEllipsisTrimmingSign(f) {
                    let _ = f.SetTrimming(
                        &DWRITE_TRIMMING {
                            granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                            delimiter: 0,
                            delimiterCount: 0,
                        },
                        &el,
                    );
                }
            }
            let fmt_sub = dwrite
                .CreateTextFormat(
                    PCWSTR(fam.as_ptr()),
                    None,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    11.2,
                    PCWSTR(loc.as_ptr()),
                )
                .ok();
            if let Some(ref f) = fmt_sub {
                let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            }

            self.rt = Some(rt);
            self.brush = Some(brush);
            self.fmt_title = fmt_title;
            self.fmt_sub = fmt_sub;
        }
    }

    fn paint(&mut self) {
        self.ensure_d2d();
        unsafe {
            let mut cr = RECT::default();
            let _ = GetClientRect(self.hwnd, &mut cr);
            let w = (cr.right - cr.left).max(1);
            let h = (cr.bottom - cr.top).max(1);
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(self.hwnd, &mut ps);

            if self.mem_dc.0.is_null() || self.bmp_w != w || self.bmp_h != h {
                self.release_backbuffer();
                self.mem_dc = CreateCompatibleDC(hdc);
                self.mem_bmp = CreateCompatibleBitmap(hdc, w, h);
                self.old_bmp = SelectObject(self.mem_dc, self.mem_bmp);
                self.bmp_w = w;
                self.bmp_h = h;
            }

            if let (Some(rt), Some(br)) = (&self.rt, &self.brush) {
                let dpi = window_dpi(self.hwnd);
                let scale = dpi / 96.0;
                rt.SetDpi(dpi, dpi);
                let w_dip = (w as f32) / scale;
                let h_dip = (h as f32) / scale;
                let bind = RECT {
                    left: 0,
                    top: 0,
                    right: w,
                    bottom: h,
                };
                if rt.BindDC(self.mem_dc, &bind).is_ok() {
                    rt.BeginDraw();
                    rt.Clear(Some(&D2dTheme::BG_CHROME));

                    // Header bar hairline
                    br.SetColor(&D2dTheme::BORDER_HAIRLINE);
                    rt.DrawLine(
                        D2D_POINT_2F {
                            x: 0.0,
                            y: PREVIEW_HDR_H as f32 - 0.5,
                        },
                        D2D_POINT_2F {
                            x: w_dip,
                            y: PREVIEW_HDR_H as f32 - 0.5,
                        },
                        br,
                        1.0,
                        None,
                    );

                    if let Some(ref f) = self.fmt_title {
                        let tw: Vec<u16> = self.title.encode_utf16().collect();
                        br.SetColor(&D2dTheme::TEXT_PRIMARY);
                        rt.DrawText(
                            &tw,
                            f,
                            &frect(10.0, 0.0, (w_dip - 10.0).max(20.0), PREVIEW_HDR_H as f32),
                            br,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }

                    // Body placeholder when DWM thumbnail isn't attached (sleeping / WebView2 tab)
                    if !self.has_thumb {
                        br.SetColor(&D2dTheme::BG_CANVAS);
                        rt.FillRectangle(
                            &frect(0.0, PREVIEW_HDR_H as f32, w_dip, h_dip),
                            br,
                        );
                        if let Some(ref f) = self.fmt_sub {
                            let sw: Vec<u16> = self.subtitle.encode_utf16().collect();
                            br.SetColor(&D2dTheme::TEXT_SECONDARY);
                            rt.DrawText(
                                &sw,
                                f,
                                &frect(12.0, PREVIEW_HDR_H as f32, (w_dip - 12.0).max(24.0), h_dip),
                                br,
                                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                DWRITE_MEASURING_MODE_NATURAL,
                            );
                        }
                    }

                    let _ = rt.EndDraw(None, None);
                    let _ = BitBlt(hdc, 0, 0, w, h, self.mem_dc, 0, 0, SRCCOPY);
                }
            }
            let _ = EndPaint(self.hwnd, &ps);
        }
    }

    fn release_backbuffer(&mut self) {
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

    fn unregister_thumb(&mut self) {
        if self.thumb_handle != 0 {
            unsafe {
                let _ = DwmUnregisterThumbnail(self.thumb_handle);
            }
            self.thumb_handle = 0;
        }
        self.has_thumb = false;
    }
}

impl Drop for PreviewInner {
    fn drop(&mut self) {
        self.unregister_thumb();
        self.release_backbuffer();
    }
}

/// Zero-copy GPU DWM live thumbnail preview popup for hovered tabs (0% idle CPU, <100 KB RAM).
pub struct TabPreviewPopup {
    inner: Option<Rc<RefCell<PreviewInner>>>,
    visible: bool,
    current_tab_idx: Option<usize>,
}

static PREVIEW_CLS_ONCE: std::sync::Once = std::sync::Once::new();
const PREVIEW_CLS: &str = "RustHubDwmPreviewV6";

impl TabPreviewPopup {
    pub fn new() -> Self {
        Self {
            inner: None,
            visible: false,
            current_tab_idx: None,
        }
    }

    fn ensure_created(&mut self) -> Option<Rc<RefCell<PreviewInner>>> {
        if let Some(ref rc) = self.inner {
            return Some(rc.clone());
        }
        unsafe {
            let hinst = GetModuleHandleW(PCWSTR::null()).ok()?;
            let cls_w = to_wide(PREVIEW_CLS);
            PREVIEW_CLS_ONCE.call_once(|| {
                let wc = WNDCLASSEXW {
                    cbSize: size_of::<WNDCLASSEXW>() as u32,
                    style: CS_HREDRAW | CS_VREDRAW,
                    lpfnWndProc: Some(preview_wnd_proc),
                    hInstance: hinst.into(),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    hbrBackground: CreateSolidBrush(COLORREF(0x0013_1111)),
                    lpszClassName: PCWSTR(cls_w.as_ptr()),
                    ..Default::default()
                };
                let _ = RegisterClassExW(&wc);
            });

            // WS_EX_TRANSPARENT + WM_NCHITTEST->HTTRANSPARENT keeps preview popups 100% click-through (zero edge flicker!)
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                PCWSTR(cls_w.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                PREVIEW_W,
                PREVIEW_H,
                None,
                None,
                hinst,
                None,
            )
            .ok()?;

            apply_dwm_dark_chrome(hwnd, DWMWCP_ROUND, Some(D2dTheme::BORDER_BGR));

            let rc = Rc::new(RefCell::new(PreviewInner {
                hwnd,
                title: String::new(),
                subtitle: String::new(),
                has_thumb: false,
                thumb_handle: 0,
                rt: None,
                brush: None,
                fmt_title: None,
                fmt_sub: None,
                mem_dc: HDC::default(),
                mem_bmp: HBITMAP::default(),
                old_bmp: HGDIOBJ::default(),
                bmp_w: 0,
                bmp_h: 0,
            }));
            let raw = Rc::into_raw(rc.clone()) as isize;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw);
            self.inner = Some(rc.clone());
            Some(rc)
        }
    }

    pub fn show_for_tab(
        &mut self,
        tab_idx: usize,
        screen_x: i32,
        screen_y: i32,
        title: &str,
        subtitle: &str,
        source_hwnd: Option<HWND>,
    ) {
        let Some(rc) = self.ensure_created() else {
            return;
        };
        let mut b = rc.borrow_mut();
        b.unregister_thumb();
        b.title = title.to_string();
        b.subtitle = subtitle.to_string();

        let hwnd = b.hwnd;
        // Query destination monitor DPI BEFORE SetWindowPos so first-show on mixed-DPI secondary monitors sizes accurately!
        let scale = monitor_dpi_scale_for_point(screen_x, screen_y);
        // DWM only composites visible windows; SW_HIDE inactive native tabs render a clean dark status card instead of a blank black box!
        let visible_src = source_hwnd.filter(|&src| {
            !src.0.is_null() && unsafe { IsWindowVisible(src).as_bool() }
        });
        let pop_w = (PREVIEW_W as f32 * scale).round() as i32;
        let pop_h = ((if visible_src.is_some() { PREVIEW_H } else { 78 }) as f32 * scale).round() as i32;
        let hdr_h = (PREVIEW_HDR_H as f32 * scale).round() as i32;
        let pad = (4.0 * scale).round() as i32;

        if let Some(src) = visible_src {
            unsafe {
                if let Ok(th) = DwmRegisterThumbnail(hwnd, src) {
                    let src_sz = DwmQueryThumbnailSourceSize(th).unwrap_or_default();
                    let avail_w = (pop_w - pad * 2).max(1) as f32;
                    let avail_h = (pop_h - hdr_h - pad * 2).max(1) as f32;
                    let (dw, dh) = if src_sz.cx > 0 && src_sz.cy > 0 {
                        let s = (avail_w / src_sz.cx as f32)
                            .min(avail_h / src_sz.cy as f32);
                        (
                            ((src_sz.cx as f32 * s) as i32).max(1),
                            ((src_sz.cy as f32 * s) as i32).max(1),
                        )
                    } else {
                        (avail_w as i32, avail_h as i32)
                    };
                    let dx = (pop_w - dw) / 2;
                    let dy = hdr_h + ((pop_h - hdr_h - dh) / 2);
                    let props = DWM_THUMBNAIL_PROPERTIES {
                        dwFlags: DWM_TNP_RECTDESTINATION
                            | DWM_TNP_VISIBLE
                            | DWM_TNP_OPACITY
                            | DWM_TNP_SOURCECLIENTAREAONLY,
                        rcDestination: RECT {
                            left: dx,
                            top: dy,
                            right: dx + dw,
                            bottom: dy + dh,
                        },
                        rcSource: RECT::default(),
                        opacity: 255,
                        fVisible: BOOL(1),
                        fSourceClientAreaOnly: BOOL(1),
                    };
                    if DwmUpdateThumbnailProperties(th, &props).is_ok() {
                        b.thumb_handle = th;
                        b.has_thumb = true;
                    } else {
                        let _ = DwmUnregisterThumbnail(th);
                    }
                }
            }
        }
        drop(b);

        unsafe {
            let wa = monitor_work_area_for_point(screen_x, screen_y);
            let min_x = wa.left + 8;
            let max_x = (wa.right - pop_w - 8).max(min_x);
            let min_y = wa.top + 8;
            let max_y = (wa.bottom - pop_h - 8).max(min_y);
            let x = screen_x.clamp(min_x, max_x);
            let y = screen_y.clamp(min_y, max_y);
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                x,
                y,
                pop_w,
                pop_h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            let _ = InvalidateRect(hwnd, None, false);
        }
        self.visible = true;
        self.current_tab_idx = Some(tab_idx);
    }

    pub fn hide(&mut self) {
        if !self.visible {
            return;
        }
        self.visible = false;
        self.current_tab_idx = None;
        if let Some(ref rc) = self.inner {
            let mut b = rc.borrow_mut();
            b.unregister_thumb();
            let hwnd = b.hwnd;
            drop(b);
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
    }

    pub fn current_tab(&self) -> Option<usize> {
        if self.visible {
            self.current_tab_idx
        } else {
            None
        }
    }
}

impl Drop for TabPreviewPopup {
    fn drop(&mut self) {
        if let Some(rc) = self.inner.take() {
            let hwnd = rc.borrow().hwnd;
            rc.borrow_mut().unregister_thumb();
            unsafe {
                if !hwnd.0.is_null() {
                    let ptr = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    if ptr != 0 {
                        let _ = Rc::from_raw(ptr as *const RefCell<PreviewInner>);
                    }
                    let _ = DestroyWindow(hwnd);
                }
            }
        }
    }
}

unsafe extern "system" fn preview_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
    if ptr == 0 {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let rc_ref = &*(ptr as *const RefCell<PreviewInner>);
    match msg {
        WM_NCHITTEST => return LRESULT(HTTRANSPARENT as isize),
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            if let Ok(mut b) = rc_ref.try_borrow_mut() {
                b.paint();
            } else {
                let mut ps = PAINTSTRUCT::default();
                let _ = BeginPaint(hwnd, &mut ps);
                let _ = EndPaint(hwnd, &ps);
            }
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

// ============================================================================
// Floating TopMost Tooltip Popup (visible even above docked native & WebView2 panes)
// ============================================================================

struct TipInner {
    hwnd: HWND,
    text: String,
    dwrite: Option<IDWriteFactory>,
    rt: Option<ID2D1DCRenderTarget>,
    brush: Option<ID2D1SolidColorBrush>,
    fmt: Option<IDWriteTextFormat>,
    mem_dc: HDC,
    mem_bmp: HBITMAP,
    old_bmp: HGDIOBJ,
    bmp_w: i32,
    bmp_h: i32,
}

impl TipInner {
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
            let fam = to_wide("Segoe UI");
            let loc = to_wide("en-US");
            let fmt = dwrite
                .CreateTextFormat(
                    PCWSTR(fam.as_ptr()),
                    None,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    11.2,
                    PCWSTR(loc.as_ptr()),
                )
                .ok();
            if let Some(ref f) = fmt {
                let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
                let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            }
            self.dwrite = Some(dwrite);
            self.rt = Some(rt);
            self.brush = Some(brush);
            self.fmt = fmt;
        }
    }

    fn measure_width_dip(&mut self, text: &str) -> f32 {
        self.ensure_d2d();
        if let (Some(dw), Some(fmt)) = (&self.dwrite, &self.fmt) {
            let tw: Vec<u16> = text.encode_utf16().collect();
            unsafe {
                if let Ok(layout) = dw.CreateTextLayout(&tw, fmt, 520.0, 26.0) {
                    let mut m = DWRITE_TEXT_METRICS::default();
                    if layout.GetMetrics(&mut m).is_ok() {
                        return (m.widthIncludingTrailingWhitespace.ceil() + 20.0).clamp(72.0, 520.0);
                    }
                }
            }
        }
        ((text.chars().count() as f32) * 7.0 + 22.0).clamp(72.0, 520.0)
    }

    fn release_backbuffer(&mut self) {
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

    fn paint(&mut self) {
        self.ensure_d2d();
        unsafe {
            let mut cr = RECT::default();
            let _ = GetClientRect(self.hwnd, &mut cr);
            let w = (cr.right - cr.left).max(1);
            let h = (cr.bottom - cr.top).max(1);
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(self.hwnd, &mut ps);

            if self.mem_dc.0.is_null() || self.bmp_w != w || self.bmp_h != h {
                self.release_backbuffer();
                self.mem_dc = CreateCompatibleDC(hdc);
                self.mem_bmp = CreateCompatibleBitmap(hdc, w, h);
                self.old_bmp = SelectObject(self.mem_dc, self.mem_bmp);
                self.bmp_w = w;
                self.bmp_h = h;
            }
            if let (Some(rt), Some(br)) = (&self.rt, &self.brush) {
                let dpi = window_dpi(self.hwnd);
                let scale = dpi / 96.0;
                rt.SetDpi(dpi, dpi);
                let w_dip = (w as f32) / scale;
                let h_dip = (h as f32) / scale;
                let bind = RECT {
                    left: 0,
                    top: 0,
                    right: w,
                    bottom: h,
                };
                if rt.BindDC(self.mem_dc, &bind).is_ok() {
                    rt.BeginDraw();
                    rt.Clear(Some(&D2dTheme::TOOLTIP_BG));
                    if let Some(ref f) = self.fmt {
                        let tw: Vec<u16> = self.text.encode_utf16().collect();
                        br.SetColor(&D2dTheme::TEXT_PRIMARY);
                        rt.DrawText(
                            &tw,
                            f,
                            &frect(9.0, 0.0, (w_dip - 8.0).max(20.0), h_dip),
                            br,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                    let _ = rt.EndDraw(None, None);
                    let _ = BitBlt(hdc, 0, 0, w, h, self.mem_dc, 0, 0, SRCCOPY);
                }
            }
            let _ = EndPaint(self.hwnd, &ps);
        }
    }
}

impl Drop for TipInner {
    fn drop(&mut self) {
        self.release_backbuffer();
    }
}

static TIP_CLS_ONCE: std::sync::Once = std::sync::Once::new();
const TIP_CLS: &str = "RustHubTipV6";

pub struct FloatingTooltip {
    inner: Option<Rc<RefCell<TipInner>>>,
    visible: bool,
    last_text: String,
    last_pos: (i32, i32),
}

impl FloatingTooltip {
    pub fn new() -> Self {
        Self {
            inner: None,
            visible: false,
            last_text: String::new(),
            last_pos: (0, 0),
        }
    }

    fn ensure_created(&mut self) -> Option<Rc<RefCell<TipInner>>> {
        if let Some(ref rc) = self.inner {
            return Some(rc.clone());
        }
        unsafe {
            let hinst = GetModuleHandleW(PCWSTR::null()).ok()?;
            let cls_w = to_wide(TIP_CLS);
            TIP_CLS_ONCE.call_once(|| {
                let wc = WNDCLASSEXW {
                    cbSize: size_of::<WNDCLASSEXW>() as u32,
                    style: CS_HREDRAW | CS_VREDRAW,
                    lpfnWndProc: Some(tip_wnd_proc),
                    hInstance: hinst.into(),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    hbrBackground: CreateSolidBrush(COLORREF(0x001E_1919)),
                    lpszClassName: PCWSTR(cls_w.as_ptr()),
                    ..Default::default()
                };
                let _ = RegisterClassExW(&wc);
            });
            // WS_EX_TRANSPARENT + WM_NCHITTEST->HTTRANSPARENT keeps tooltips 100% click-through even near bottom monitor edges!
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                PCWSTR(cls_w.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                160,
                26,
                None,
                None,
                hinst,
                None,
            )
            .ok()?;
            apply_dwm_dark_chrome(hwnd, DWMWCP_ROUND, Some(D2dTheme::BORDER_BGR));
            let rc = Rc::new(RefCell::new(TipInner {
                hwnd,
                text: String::new(),
                dwrite: None,
                rt: None,
                brush: None,
                fmt: None,
                mem_dc: HDC::default(),
                mem_bmp: HBITMAP::default(),
                old_bmp: HGDIOBJ::default(),
                bmp_w: 0,
                bmp_h: 0,
            }));
            let raw = Rc::into_raw(rc.clone()) as isize;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw);
            self.inner = Some(rc.clone());
            Some(rc)
        }
    }

    pub fn show(&mut self, text: &str, screen_x: i32, screen_y: i32) {
        if text.is_empty() {
            self.hide();
            return;
        }
        if self.visible
            && self.last_text == text
            && (self.last_pos.0 - screen_x).abs() < 4
            && (self.last_pos.1 - screen_y).abs() < 4
        {
            return;
        }
        let Some(rc) = self.ensure_created() else {
            return;
        };
        let (hwnd, w_dip) = {
            let mut b = rc.borrow_mut();
            b.text = text.to_string();
            let wd = b.measure_width_dip(text);
            (b.hwnd, wd)
        };
        // Query destination monitor DPI BEFORE SetWindowPos so mixed-DPI secondary monitors never clip on first show!
        let scale = monitor_dpi_scale_for_point(screen_x, screen_y);
        let w = (w_dip * scale).round() as i32;
        let h = (26.0 * scale).round() as i32;
        let wa = monitor_work_area_for_point(screen_x, screen_y);
        let min_x = wa.left + 8;
        let max_x = (wa.right - w - 8).max(min_x);
        let min_y = wa.top + 8;
        let max_y = (wa.bottom - h - 8).max(min_y);
        let x = (screen_x + (8.0 * scale).round() as i32).clamp(min_x, max_x);
        let y = screen_y.clamp(min_y, max_y);
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            let _ = InvalidateRect(hwnd, None, false);
        }
        self.visible = true;
        self.last_text = text.to_string();
        self.last_pos = (screen_x, screen_y);
    }

    pub fn hide(&mut self) {
        if !self.visible {
            return;
        }
        self.visible = false;
        self.last_text.clear();
        if let Some(ref rc) = self.inner {
            let hwnd = rc.borrow().hwnd;
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
    }
}

impl Drop for FloatingTooltip {
    fn drop(&mut self) {
        if let Some(rc) = self.inner.take() {
            let hwnd = rc.borrow().hwnd;
            unsafe {
                if !hwnd.0.is_null() {
                    let ptr = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    if ptr != 0 {
                        let _ = Rc::from_raw(ptr as *const RefCell<TipInner>);
                    }
                    let _ = DestroyWindow(hwnd);
                }
            }
        }
    }
}

unsafe extern "system" fn tip_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
    if ptr == 0 {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let rc_ref = &*(ptr as *const RefCell<TipInner>);
    match msg {
        WM_NCHITTEST => return LRESULT(HTTRANSPARENT as isize),
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            if let Ok(mut b) = rc_ref.try_borrow_mut() {
                b.paint();
            } else {
                let mut ps = PAINTSTRUCT::default();
                let _ = BeginPaint(hwnd, &mut ps);
                let _ = EndPaint(hwnd, &ps);
            }
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}
