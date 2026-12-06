use crate::d2d::{D2dTheme, PipRenderState, Renderer};
use crate::preview::FloatingTooltip;
use crate::sys::{
    apply_dwm_dark_chrome, monitor_full_rect_for_window, monitor_work_area_for_window,
    rect_visible_on_any_monitor, to_wide, window_dpi_scale, DWMWCP_ROUND,
};
use std::cell::RefCell;
use std::rc::Rc;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, ClientToScreen, CreateSolidBrush, EndPaint, InvalidateRect, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetWindowLongPtrW,
    GetWindowRect, LoadCursorW, PostMessageW, RegisterClassExW, SendMessageW, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA,
    GWL_EXSTYLE, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT, HTRIGHT,
    HTTOP, HTTOPLEFT, HTTOPRIGHT, HWND_NOTOPMOST, HWND_TOPMOST, IDC_ARROW, MINMAXINFO,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOZORDER, SW_HIDE, SW_SHOWNOACTIVATE, WM_CLOSE, WM_DPICHANGED, WM_ERASEBKGND, WM_GETMINMAXINFO,
    WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_NCDESTROY, WM_NCHITTEST, WM_NCLBUTTONDBLCLK,
    WM_NCLBUTTONDOWN, WM_PAINT, WM_SIZE, WM_USER, WM_WINDOWPOSCHANGED, WNDCLASSEXW, WS_CLIPCHILDREN,
    WS_CLIPSIBLINGS, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

pub const PIP_TOP_BAR_H: i32 = 26;
const RESIZE_BORDER: i32 = 6;
const MIN_W: i32 = 300;
const MIN_H: i32 = 196;

pub const WM_PIP_RETURN: u32 = WM_USER + 210;
pub const WM_PIP_CLOSE: u32 = WM_USER + 211;
pub const WM_PIP_MUTE: u32 = WM_USER + 212;
pub const WM_PIP_SYNC: u32 = WM_USER + 213;
pub const WM_PIP_CROP: u32 = WM_USER + 214;

static mut LAST_PIP_RECT: RECT = RECT {
    left: 0,
    top: 0,
    right: 0,
    bottom: 0,
};

pub struct PipInner {
    pub hwnd: HWND,
    pub hub_hwnd: HWND,
    #[allow(dead_code)]
    pub tab_id: String,
    pub title: String,
    pub exe_path: String,
    pub is_muted: bool,
    pub is_cropped: bool,
    pub is_fullscreen: bool,
    pub pre_fs_rect: RECT,
    pub hover_btn: i32, // -1 none, 0 mute, 1 return, 2 close, 3 crop/focus video
    pub renderer: Option<Renderer>,
    pub tooltip: FloatingTooltip,
    pub tracking_mouse: bool,
}

impl PipInner {
    fn dpi_scale(&self) -> f32 {
        window_dpi_scale(self.hwnd)
    }

    fn bar_phys_h(&self) -> i32 {
        if self.is_fullscreen {
            0
        } else {
            ((PIP_TOP_BAR_H as f32) * self.dpi_scale()).round() as i32
        }
    }

    fn phys_to_dip(&self, px: i32, py: i32) -> (i32, i32) {
        let s = self.dpi_scale();
        (((px as f32) / s).round() as i32, ((py as f32) / s).round() as i32)
    }

    fn compute_bar_rects(&self, width_dip: i32) -> (RECT, RECT, RECT, RECT) {
        let btn_w = 26;
        let mut rx = width_dip - 4;
        let close_r = RECT {
            left: rx - btn_w,
            top: 2,
            right: rx,
            bottom: PIP_TOP_BAR_H - 2,
        };
        rx -= btn_w + 2;
        let ret_r = RECT {
            left: rx - btn_w,
            top: 2,
            right: rx,
            bottom: PIP_TOP_BAR_H - 2,
        };
        rx -= btn_w + 2;
        let mute_r = RECT {
            left: rx - btn_w,
            top: 2,
            right: rx,
            bottom: PIP_TOP_BAR_H - 2,
        };
        rx -= btn_w + 2;
        let crop_r = RECT {
            left: rx - btn_w,
            top: 2,
            right: rx,
            bottom: PIP_TOP_BAR_H - 2,
        };
        (crop_r, mute_r, ret_r, close_r)
    }

    pub fn video_screen_rect(&self) -> RECT {
        if self.hwnd.0.is_null() {
            return RECT {
                left: 0,
                top: 0,
                right: 480,
                bottom: 270,
            };
        }
        unsafe {
            let mut cr = RECT::default();
            let _ = GetClientRect(self.hwnd, &mut cr);
            let pad = if self.is_fullscreen {
                0
            } else {
                (2.0 * self.dpi_scale()).round() as i32
            };
            let bar_h = self.bar_phys_h();
            let mut tl = POINT { x: pad, y: bar_h };
            let _ = ClientToScreen(self.hwnd, &mut tl);
            let w = (cr.right - cr.left - pad * 2).max(1);
            let h = (cr.bottom - cr.top - bar_h - pad).max(1);
            RECT {
                left: tl.x,
                top: tl.y,
                right: tl.x + w,
                bottom: tl.y + h,
            }
        }
    }

    pub fn video_client_rect(&self) -> RECT {
        unsafe {
            let mut cr = RECT::default();
            let _ = GetClientRect(self.hwnd, &mut cr);
            let pad = if self.is_fullscreen {
                0
            } else {
                (2.0 * self.dpi_scale()).round() as i32
            };
            let bar_h = self.bar_phys_h();
            RECT {
                left: pad,
                top: bar_h,
                right: (cr.right - pad).max(pad + 1),
                bottom: (cr.bottom - pad).max(bar_h + 1),
            }
        }
    }

    pub fn paint(&mut self) {
        unsafe {
            let mut cr = RECT::default();
            let _ = GetClientRect(self.hwnd, &mut cr);
            let phys_w = (cr.right - cr.left).max(1);
            let phys_h = (cr.bottom - cr.top).max(1);
            let scale = self.dpi_scale();
            let w_dip = ((phys_w as f32) / scale).round().max(1.0) as i32;
            let h_dip = ((phys_h as f32) / scale).round().max(1.0) as i32;
            let (crop_r, mute_r, ret_r, close_r) = self.compute_bar_rects(w_dip);
            if self.renderer.is_none() {
                self.renderer = Renderer::new(self.hwnd).ok();
            }
            if let Some(ref mut r) = self.renderer {
                let state = PipRenderState {
                    width: w_dip,
                    height: h_dip,
                    top_bar_h: if self.is_fullscreen { 0 } else { PIP_TOP_BAR_H },
                    title: &self.title,
                    exe_path: &self.exe_path,
                    is_muted: self.is_muted,
                    is_cropped: self.is_cropped,
                    hover_btn: self.hover_btn,
                    crop_rect: crop_r,
                    mute_rect: mute_r,
                    return_rect: ret_r,
                    close_rect: close_r,
                };
                if r.render_pip(&state, phys_w, phys_h).is_err() {
                    self.renderer = None;
                }
            } else {
                // Always validate WM_PAINT update region if renderer failed so Windows never spins 100% CPU
                let mut ps = PAINTSTRUCT::default();
                let _ = BeginPaint(self.hwnd, &mut ps);
                let _ = EndPaint(self.hwnd, &ps);
            }
        }
    }
}

pub struct PipHostWindow {
    inner: Rc<RefCell<PipInner>>,
}

static PIP_CLASS_INIT: std::sync::Once = std::sync::Once::new();
const PIP_CLASS_NAME: &str = "RustHubPipHostV6";

impl PipHostWindow {
    pub fn create(
        hub_hwnd: HWND,
        tab_id: &str,
        title: &str,
        exe_path: &str,
        is_muted: bool,
    ) -> Option<Self> {
        unsafe {
            let hinst = GetModuleHandleW(PCWSTR::null()).ok()?;
            let cls_w = to_wide(PIP_CLASS_NAME);
            PIP_CLASS_INIT.call_once(|| {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
                    lpfnWndProc: Some(pip_wnd_proc),
                    hInstance: hinst.into(),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    hbrBackground: CreateSolidBrush(windows::Win32::Foundation::COLORREF(0x0013_1111)),
                    lpszClassName: PCWSTR(cls_w.as_ptr()),
                    ..Default::default()
                };
                let _ = RegisterClassExW(&wc);
            });

            let scale = window_dpi_scale(hub_hwnd);
            let min_w_phys = (MIN_W as f32 * scale).round() as i32;
            let min_h_phys = (MIN_H as f32 * scale).round() as i32;
            let (x, y, w, h) = {
                let lr = LAST_PIP_RECT;
                if (lr.right - lr.left) >= min_w_phys
                    && (lr.bottom - lr.top) >= min_h_phys
                    && rect_visible_on_any_monitor(lr)
                {
                    (lr.left, lr.top, lr.right - lr.left, lr.bottom - lr.top)
                } else {
                    let wa = monitor_work_area_for_window(hub_hwnd);
                    let w = (484.0 * scale).round() as i32;
                    let h = (298.0 * scale).round() as i32;
                    let pad_r = (24.0 * scale).round() as i32;
                    let pad_b = (24.0 * scale).round() as i32;
                    let x = (wa.right - w - pad_r).clamp(wa.left + 8, (wa.right - w - 8).max(wa.left + 8));
                    let y = (wa.bottom - h - pad_b).clamp(wa.top + 8, (wa.bottom - h - 8).max(wa.top + 8));
                    (x, y, w, h)
                }
            };

            let win_title = to_wide(&format!("{title} — PiP"));
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                PCWSTR(cls_w.as_ptr()),
                PCWSTR(win_title.as_ptr()),
                WS_POPUP | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                x,
                y,
                w,
                h,
                None,
                None,
                hinst,
                None,
            )
            .ok()?;

            apply_dwm_dark_chrome(hwnd, DWMWCP_ROUND, Some(D2dTheme::BORDER_BGR));

            let inner = Rc::new(RefCell::new(PipInner {
                hwnd,
                hub_hwnd,
                tab_id: tab_id.to_string(),
                title: title.to_string(),
                exe_path: exe_path.to_string(),
                is_muted,
                is_cropped: false,
                is_fullscreen: false,
                pre_fs_rect: RECT::default(),
                hover_btn: -1,
                renderer: None,
                tooltip: FloatingTooltip::new(),
                tracking_mouse: false,
            }));

            let raw = Rc::into_raw(inner.clone()) as isize;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw);

            Some(Self { inner })
        }
    }

    pub fn hwnd(&self) -> HWND {
        self.inner.borrow().hwnd
    }

    pub fn show(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd(), SW_SHOWNOACTIVATE);
            let _ = InvalidateRect(self.hwnd(), None, false);
        }
    }

    #[allow(dead_code)]
    pub fn hide(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd(), SW_HIDE);
        }
    }

    pub fn update_meta(&self, title: &str, is_muted: bool, is_cropped: bool) {
        let mut b = self.inner.borrow_mut();
        let changed = b.title != title || b.is_muted != is_muted || b.is_cropped != is_cropped;
        if changed {
            b.title = title.to_string();
            b.is_muted = is_muted;
            b.is_cropped = is_cropped;
            let hwnd = b.hwnd;
            drop(b);
            unsafe {
                let _ = InvalidateRect(hwnd, None, false);
            }
        }
    }

    pub fn set_fullscreen(&self, enter: bool) {
        let (hwnd, changed, target_r) = {
            let mut b = self.inner.borrow_mut();
            if b.is_fullscreen == enter {
                return;
            }
            if enter {
                let mut r = RECT::default();
                unsafe {
                    let _ = GetWindowRect(b.hwnd, &mut r);
                }
                b.pre_fs_rect = r;
                b.is_fullscreen = true;
                let mon = monitor_full_rect_for_window(b.hwnd);
                (b.hwnd, true, mon)
            } else {
                b.is_fullscreen = false;
                let r = if (b.pre_fs_rect.right - b.pre_fs_rect.left) >= MIN_W
                    && (b.pre_fs_rect.bottom - b.pre_fs_rect.top) >= MIN_H
                {
                    b.pre_fs_rect
                } else {
                    let wa = monitor_work_area_for_window(b.hwnd);
                    let s = b.dpi_scale();
                    let w = (484.0 * s).round() as i32;
                    let h = (298.0 * s).round() as i32;
                    RECT {
                        left: (wa.right - w - 24).max(wa.left + 8),
                        top: (wa.bottom - h - 24).max(wa.top + 8),
                        right: (wa.right - 24).max(wa.left + 8 + w),
                        bottom: (wa.bottom - 24).max(wa.top + 8 + h),
                    }
                };
                (b.hwnd, true, r)
            }
        };
        if changed && !hwnd.0.is_null() {
            unsafe {
                // Strip WS_EX_TOOLWINDOW while in fullscreen so Windows 11 Shell detects monitor fullscreen
                // (auto-demoting the taskbar behind video controls) and lists the window cleanly in Alt+Tab!
                let cur_ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
                let next_ex = if enter {
                    cur_ex & !(WS_EX_TOOLWINDOW.0 as isize)
                } else {
                    cur_ex | (WS_EX_TOOLWINDOW.0 as isize)
                };
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next_ex);
                let z_order = if enter { HWND_NOTOPMOST } else { HWND_TOPMOST };
                let flags = if enter {
                    SWP_FRAMECHANGED
                } else {
                    SWP_NOACTIVATE | SWP_FRAMECHANGED
                };
                let _ = SetWindowPos(
                    hwnd,
                    z_order,
                    target_r.left,
                    target_r.top,
                    (target_r.right - target_r.left).max(1),
                    (target_r.bottom - target_r.top).max(1),
                    flags,
                );
                if enter {
                    let _ = SetForegroundWindow(hwnd);
                }
                let _ = InvalidateRect(hwnd, None, false);
            }
        }
    }

    pub fn video_screen_rect(&self) -> RECT {
        self.inner.borrow().video_screen_rect()
    }

    pub fn video_client_rect(&self) -> RECT {
        self.inner.borrow().video_client_rect()
    }

    fn destroy_inner(&self) {
        let (hwnd, is_fs, pre_fs, scale) = {
            let mut b = self.inner.borrow_mut();
            b.tooltip.hide();
            let scale = b.dpi_scale();
            let h = b.hwnd;
            b.hwnd = HWND::default();
            (h, b.is_fullscreen, b.pre_fs_rect, scale)
        };
        if hwnd.0.is_null() {
            return;
        }
        let min_w = (MIN_W as f32 * scale).round() as i32;
        let min_h = (MIN_H as f32 * scale).round() as i32;
        unsafe {
            if !is_fs {
                let mut r = RECT::default();
                if GetWindowRect(hwnd, &mut r).is_ok()
                    && (r.right - r.left) >= min_w
                    && (r.bottom - r.top) >= min_h
                {
                    LAST_PIP_RECT = r;
                }
            } else if (pre_fs.right - pre_fs.left) >= min_w
                && (pre_fs.bottom - pre_fs.top) >= min_h
            {
                // Never poison LAST_PIP_RECT with full-monitor dimensions if destroyed while in HTML5 fullscreen!
                LAST_PIP_RECT = pre_fs;
            }
            let ptr = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            if ptr != 0 {
                let _ = Rc::from_raw(ptr as *const RefCell<PipInner>);
            }
            let _ = DestroyWindow(hwnd);
        }
    }

    pub fn destroy(self) {
        self.destroy_inner();
    }
}

impl Drop for PipHostWindow {
    fn drop(&mut self) {
        self.destroy_inner();
    }
}

fn pt_in_rect(r: RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

unsafe extern "system" fn pip_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
    if ptr == 0 {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let rc_ref = &*(ptr as *const RefCell<PipInner>);

    match msg {
        WM_ERASEBKGND => return LRESULT(1),
        WM_CLOSE => {
            // Intercept Alt+F4 cleanly: return tab to main Hub instead of letting DefWindowProcW destroy child HWNDs!
            if let Ok(inner) = rc_ref.try_borrow() {
                let _ = PostMessageW(
                    inner.hub_hwnd,
                    WM_PIP_RETURN,
                    WPARAM(hwnd.0 as usize),
                    LPARAM(0),
                );
            }
            return LRESULT(0);
        }
        WM_NCDESTROY => {
            let p = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            if p != 0 {
                let _ = Rc::from_raw(p as *const RefCell<PipInner>);
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        WM_PAINT => {
            if let Ok(mut inner) = rc_ref.try_borrow_mut() {
                inner.paint();
            } else {
                let mut ps = PAINTSTRUCT::default();
                let _ = BeginPaint(hwnd, &mut ps);
                let _ = EndPaint(hwnd, &ps);
            }
            return LRESULT(0);
        }
        WM_DPICHANGED => {
            let suggested = &*(lparam.0 as *const RECT);
            let _ = SetWindowPos(
                hwnd,
                HWND::default(),
                suggested.left,
                suggested.top,
                (suggested.right - suggested.left).max(MIN_W),
                (suggested.bottom - suggested.top).max(MIN_H),
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            let _ = InvalidateRect(hwnd, None, false);
            if let Some(hub) = rc_ref.try_borrow().ok().map(|i| i.hub_hwnd) {
                let _ = SendMessageW(hub, WM_PIP_SYNC, WPARAM(hwnd.0 as usize), LPARAM(0));
            }
            return LRESULT(0);
        }
        WM_GETMINMAXINFO => {
            let mmi = &mut *(lparam.0 as *mut MINMAXINFO);
            let scale = window_dpi_scale(hwnd);
            mmi.ptMinTrackSize.x = (MIN_W as f32 * scale).round() as i32;
            mmi.ptMinTrackSize.y = (MIN_H as f32 * scale).round() as i32;
            return LRESULT(0);
        }
        WM_SIZE => {
            let res = DefWindowProcW(hwnd, msg, wparam, lparam);
            let _ = InvalidateRect(hwnd, None, false);
            return res;
        }
        WM_WINDOWPOSCHANGED => {
            let res = DefWindowProcW(hwnd, msg, wparam, lparam);
            let is_fs = rc_ref.try_borrow().ok().map(|i| i.is_fullscreen).unwrap_or(false);
            if !is_fs {
                let mut r = RECT::default();
                let scale = window_dpi_scale(hwnd);
                let min_w = (MIN_W as f32 * scale).round() as i32;
                let min_h = (MIN_H as f32 * scale).round() as i32;
                if GetWindowRect(hwnd, &mut r).is_ok()
                    && (r.right - r.left) >= min_w
                    && (r.bottom - r.top) >= min_h
                {
                    LAST_PIP_RECT = r;
                }
            }
            let hub_opt = rc_ref.try_borrow().ok().map(|inner| inner.hub_hwnd);
            if let Some(hub) = hub_opt {
                // Single post-commit sync per move/resize step (WM_SIZE no longer fires a duplicate WM_PIP_SYNC!)
                let _ = SendMessageW(hub, WM_PIP_SYNC, WPARAM(hwnd.0 as usize), LPARAM(0));
            }
            return res;
        }
        WM_NCHITTEST => {
            if rc_ref.try_borrow().ok().map(|i| i.is_fullscreen).unwrap_or(false) {
                return LRESULT(HTCLIENT as isize);
            }
            let sx = (lparam.0 & 0xFFFF) as i16 as i32;
            let sy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut wr = RECT::default();
            let _ = GetWindowRect(hwnd, &mut wr);
            let x = sx - wr.left;
            let y = sy - wr.top;
            let w = wr.right - wr.left;
            let h = wr.bottom - wr.top;
            let scale = window_dpi_scale(hwnd);
            // Check top-bar chrome buttons BEFORE resize borders so clicking near the top/right edge
            // of any PiP button triggers the button cleanly instead of starting a resize!
            if let Ok(inner) = rc_ref.try_borrow() {
                let (dx, dy) = inner.phys_to_dip(x, y);
                let w_dip = ((w as f32) / scale).round() as i32;
                if dy < PIP_TOP_BAR_H {
                    let (crp, mr, rr, cr) = inner.compute_bar_rects(w_dip);
                    if pt_in_rect(crp, dx, dy)
                        || pt_in_rect(mr, dx, dy)
                        || pt_in_rect(rr, dx, dy)
                        || pt_in_rect(cr, dx, dy)
                    {
                        return LRESULT(HTCLIENT as isize);
                    }
                }
            }
            let border = (RESIZE_BORDER as f32 * scale).round().max(4.0) as i32;

            let left = x <= border;
            let right = x >= w - border;
            let top = y <= border;
            let bottom = y >= h - border;
            if top && left {
                return LRESULT(HTTOPLEFT as isize);
            }
            if top && right {
                return LRESULT(HTTOPRIGHT as isize);
            }
            if bottom && left {
                return LRESULT(HTBOTTOMLEFT as isize);
            }
            if bottom && right {
                return LRESULT(HTBOTTOMRIGHT as isize);
            }
            if left {
                return LRESULT(HTLEFT as isize);
            }
            if right {
                return LRESULT(HTRIGHT as isize);
            }
            if top {
                return LRESULT(HTTOP as isize);
            }
            if bottom {
                return LRESULT(HTBOTTOM as isize);
            }
            if let Ok(inner) = rc_ref.try_borrow() {
                let (_, dy) = inner.phys_to_dip(x, y);
                if dy < PIP_TOP_BAR_H {
                    return LRESULT(HTCAPTION as isize);
                }
            }
            return LRESULT(HTCLIENT as isize);
        }
        WM_NCLBUTTONDBLCLK => {
            if wparam.0 as u32 == HTCAPTION {
                if let Ok(inner) = rc_ref.try_borrow() {
                    if !inner.is_fullscreen {
                        let _ = PostMessageW(
                            inner.hub_hwnd,
                            WM_PIP_RETURN,
                            WPARAM(hwnd.0 as usize),
                            LPARAM(0),
                        );
                    }
                }
                return LRESULT(0);
            }
        }
        WM_MOUSEMOVE => {
            let px = (lparam.0 & 0xFFFF) as i16 as i32;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut cr = RECT::default();
            let _ = GetClientRect(hwnd, &mut cr);
            if let Ok(mut inner) = rc_ref.try_borrow_mut() {
                if !inner.tracking_mouse {
                    inner.tracking_mouse = true;
                    let mut tme = windows::Win32::UI::Input::KeyboardAndMouse::TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<
                            windows::Win32::UI::Input::KeyboardAndMouse::TRACKMOUSEEVENT,
                        >() as u32,
                        dwFlags: windows::Win32::UI::Input::KeyboardAndMouse::TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = windows::Win32::UI::Input::KeyboardAndMouse::TrackMouseEvent(&mut tme);
                }
                let scale = inner.dpi_scale();
                let (x, y) = inner.phys_to_dip(px, py);
                let w_dip = (((cr.right - cr.left) as f32) / scale).round() as i32;
                let (crp, mr, rr, cr_b) = inner.compute_bar_rects(w_dip);
                let hb = if inner.is_fullscreen {
                    -1
                } else if pt_in_rect(crp, x, y) {
                    3
                } else if pt_in_rect(mr, x, y) {
                    0
                } else if pt_in_rect(rr, x, y) {
                    1
                } else if pt_in_rect(cr_b, x, y) {
                    2
                } else {
                    -1
                };
                if hb != inner.hover_btn {
                    inner.hover_btn = hb;
                    if hb == -1 {
                        inner.tooltip.hide();
                    } else {
                        let tip = match hb {
                            3 => if inner.is_cropped { "Hiện lại đầy đủ trang" } else { "Chỉ hiện khung video" },
                            0 => if inner.is_muted { "Bật tiếng tab này" } else { "Tắt tiếng tab này" },
                            1 => "Đưa trở lại tab chính",
                            _ => "Đóng tab",
                        };
                        let mut pt = POINT { x: px, y: inner.bar_phys_h() + 4 };
                        let _ = ClientToScreen(hwnd, &mut pt);
                        inner.tooltip.show(tip, pt.x, pt.y);
                    }
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            return LRESULT(0);
        }
        WM_MOUSELEAVE => {
            if let Ok(mut inner) = rc_ref.try_borrow_mut() {
                inner.tracking_mouse = false;
                inner.tooltip.hide();
                if inner.hover_btn != -1 {
                    inner.hover_btn = -1;
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => {
            let px = (lparam.0 & 0xFFFF) as i16 as i32;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut cr = RECT::default();
            let _ = GetClientRect(hwnd, &mut cr);
            let mut drag_caption = false;
            if let Ok(mut inner) = rc_ref.try_borrow_mut() {
                inner.tooltip.hide();
                if inner.is_fullscreen {
                    return LRESULT(0);
                }
                let scale = inner.dpi_scale();
                let (x, y) = inner.phys_to_dip(px, py);
                let w_dip = (((cr.right - cr.left) as f32) / scale).round() as i32;
                let (crp, mr, rr, cr_b) = inner.compute_bar_rects(w_dip);
                let hub = inner.hub_hwnd;
                if pt_in_rect(crp, x, y) {
                    let _ = PostMessageW(hub, WM_PIP_CROP, WPARAM(hwnd.0 as usize), LPARAM(0));
                    return LRESULT(0);
                }
                if pt_in_rect(mr, x, y) {
                    let _ = PostMessageW(hub, WM_PIP_MUTE, WPARAM(hwnd.0 as usize), LPARAM(0));
                    return LRESULT(0);
                }
                if pt_in_rect(rr, x, y) {
                    let _ = PostMessageW(hub, WM_PIP_RETURN, WPARAM(hwnd.0 as usize), LPARAM(0));
                    return LRESULT(0);
                }
                if pt_in_rect(cr_b, x, y) {
                    let _ = PostMessageW(hub, WM_PIP_CLOSE, WPARAM(hwnd.0 as usize), LPARAM(0));
                    return LRESULT(0);
                }
                if y < PIP_TOP_BAR_H {
                    drag_caption = true;
                }
            }
            // Release borrow BEFORE entering Windows modal drag loop!
            if drag_caption {
                let _ = ReleaseCapture();
                let _ = SendMessageW(hwnd, WM_NCLBUTTONDOWN, WPARAM(HTCAPTION as usize), LPARAM(0));
                return LRESULT(0);
            }
        }
        WM_LBUTTONDBLCLK => {
            let px = (lparam.0 & 0xFFFF) as i16 as i32;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            if let Ok(inner) = rc_ref.try_borrow() {
                if !inner.is_fullscreen {
                    let scale = inner.dpi_scale();
                    let (x, y) = inner.phys_to_dip(px, py);
                    if y < PIP_TOP_BAR_H {
                        let mut cr = RECT::default();
                        let _ = GetClientRect(hwnd, &mut cr);
                        let w_dip = (((cr.right - cr.left) as f32) / scale).round() as i32;
                        let (crp, mr, rr, cr_b) = inner.compute_bar_rects(w_dip);
                        if !pt_in_rect(crp, x, y)
                            && !pt_in_rect(mr, x, y)
                            && !pt_in_rect(rr, x, y)
                            && !pt_in_rect(cr_b, x, y)
                        {
                            let _ = PostMessageW(
                                inner.hub_hwnd,
                                WM_PIP_RETURN,
                                WPARAM(hwnd.0 as usize),
                                LPARAM(0),
                            );
                        }
                        return LRESULT(0);
                    }
                }
            }
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}
