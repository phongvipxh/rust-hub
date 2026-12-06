use crate::sys::to_wide;
use std::mem::{size_of, zeroed};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos,
    PostMessageW, SetForegroundWindow, TrackPopupMenuEx, HICON, ICONINFO, MF_GRAYED, MF_SEPARATOR,
    MF_STRING, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_NULL, WM_USER,
};

pub const WM_TRAY_ICON: u32 = WM_USER + 150;
const TRAY_UID: u32 = 0x5248;

pub const CMD_TRAY_MEDIA_PLAY: u32 = 4001;
pub const CMD_TRAY_MEDIA_NEXT: u32 = 4002;
pub const CMD_TRAY_MEDIA_PREV: u32 = 4003;
pub const CMD_TRAY_MUTE_AUDIO: u32 = 4004;
pub const CMD_TRAY_OPEN_HUB: u32 = 4010;
pub const CMD_TRAY_SETTINGS: u32 = 4011;
pub const CMD_TRAY_EXIT: u32 = 4012;

pub struct TrayHost {
    hwnd: HWND,
    icon: HICON,
    added: bool,
}

impl TrayHost {
    pub fn new(hwnd: HWND) -> Self {
        let icon = create_hub_hicon(32);
        let mut s = Self {
            hwnd,
            icon,
            added: false,
        };
        s.add();
        s
    }

    pub fn icon(&self) -> HICON {
        self.icon
    }

    pub fn readd(&mut self) {
        self.add();
    }

    fn add(&mut self) {
        unsafe {
            let mut nid: NOTIFYICONDATAW = zeroed();
            nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = self.hwnd;
            nid.uID = TRAY_UID;
            nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            nid.uCallbackMessage = WM_TRAY_ICON;
            nid.hIcon = self.icon;
            let tip = to_wide("RustHub");
            let n = tip.len().min(nid.szTip.len());
            nid.szTip[..n].copy_from_slice(&tip[..n]);
            self.added = Shell_NotifyIconW(NIM_ADD, &nid).as_bool();
        }
    }

    #[allow(dead_code)]
    pub fn show_context_menu(
        &self,
        now_playing_label: Option<&str>,
        audio_muted: Option<bool>,
    ) -> u32 {
        show_tray_context_menu(self.hwnd, now_playing_label, audio_muted)
    }
}

/// Standalone modal Tray menu helper so callers drop ALL `RefCell<HubApp>` borrows before `TrackPopupMenuEx`.
pub fn show_tray_context_menu(
    hwnd: HWND,
    now_playing_label: Option<&str>,
    audio_muted: Option<bool>,
) -> u32 {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return 0;
        };
        if let Some(title) = now_playing_label {
            let mut trimmed: String = title.chars().take(34).collect();
            if title.chars().count() > 34 {
                trimmed.push('…');
            }
            let lbl = to_wide(&format!("♪  {trimmed}"));
            let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, PCWSTR(lbl.as_ptr()));
        }
        append_item(menu, CMD_TRAY_MEDIA_PLAY, "⏯  Phát / Tạm dừng");
        append_item(menu, CMD_TRAY_MEDIA_NEXT, "⏭  Bài tiếp theo");
        append_item(menu, CMD_TRAY_MEDIA_PREV, "⏮  Bài trước");
        if let Some(is_muted) = audio_muted {
            append_item(
                menu,
                CMD_TRAY_MUTE_AUDIO,
                if is_muted {
                    "🔊  Bật tiếng tab đang phát"
                } else {
                    "🔇  Tắt tiếng tab đang phát"
                },
            );
        }
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        append_item(menu, CMD_TRAY_OPEN_HUB, "Mở RustHub");
        append_item(menu, CMD_TRAY_SETTINGS, "Cài đặt");
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        append_item(menu, CMD_TRAY_EXIT, "Thoát hoàn toàn");

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenuEx(
            menu,
            (TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD | TPM_RIGHTBUTTON).0,
            pt.x,
            pt.y,
            hwnd,
            None,
        );
        // Win32 KB135788: post WM_NULL after TrackPopupMenuEx so consecutive hidden tray menu opens work cleanly
        let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        if cmd.0 > 0 {
            cmd.0 as u32
        } else {
            0
        }
    }
}

impl Drop for TrayHost {
    fn drop(&mut self) {
        unsafe {
            if self.added {
                let mut nid: NOTIFYICONDATAW = zeroed();
                nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
                nid.hWnd = self.hwnd;
                nid.uID = TRAY_UID;
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
                self.added = false;
            }
            if !self.icon.0.is_null() {
                let _ = DestroyIcon(self.icon);
            }
        }
    }
}

unsafe fn append_item(menu: windows::Win32::UI::WindowsAndMessaging::HMENU, id: u32, text: &str) {
    let w = to_wide(text);
    let _ = AppendMenuW(menu, MF_STRING, id as usize, PCWSTR(w.as_ptr()));
}

/// Procedurally generates the clean 32x32 monochrome geometric RustHub app/tray HICON (zero .ico file dependency).
pub fn create_hub_hicon(size: i32) -> HICON {
    unsafe {
        let mut bi: BITMAPINFO = zeroed();
        bi.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            biHeight: -size,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let Ok(hbm_color) = CreateDIBSection(None, &bi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            return HICON::default();
        };
        if !bits.is_null() {
            let pixels = std::slice::from_raw_parts_mut(bits as *mut u32, (size * size) as usize);
            let s = size as f32;
            for y in 0..size {
                for x in 0..size {
                    let fx = x as f32 + 0.5;
                    let fy = y as f32 + 0.5;
                    // Rounded dark square background
                    let rad = s * 0.22;
                    let dx = (fx - s * 0.5).abs() - (s * 0.5 - rad - 1.0);
                    let dy = (fy - s * 0.5).abs() - (s * 0.5 - rad - 1.0);
                    let dist = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - rad;
                    if dist > 0.5 {
                        pixels[(y * size + x) as usize] = 0x0000_0000;
                        continue;
                    }
                    let mut col = 0xFF18_181B_u32; // #18181B
                    if dist > -1.3 {
                        col = 0xFF3E_3E48; // hairline border
                    }
                    // 2x2 hub grid squares
                    let p0 = s * 0.22;
                    let q = s * 0.24;
                    let gap = s * 0.08;
                    let p1 = p0 + q + gap;
                    let in_tl = fx >= p0 && fx <= p0 + q && fy >= p0 && fy <= p0 + q;
                    let in_tr = fx >= p1 && fx <= p1 + q && fy >= p0 && fy <= p0 + q;
                    let in_bl = fx >= p0 && fx <= p0 + q && fy >= p1 && fy <= p1 + q;
                    let in_br = fx >= p1 && fx <= p1 + q && fy >= p1 && fy <= p1 + q;
                    if in_tl || in_tr || in_bl {
                        col = 0xFFF2_F2F4;
                    } else if in_br {
                        let edge = fx < p1 + 1.8
                            || fx > p1 + q - 1.8
                            || fy < p1 + 1.8
                            || fy > p1 + q - 1.8;
                        if edge {
                            col = 0xFF9C_9CA6;
                        }
                    }
                    pixels[(y * size + x) as usize] = col;
                }
            }
        }
        let stride = (((size + 15) / 16) * 2) as usize;
        let mask_bits = vec![0u8; stride * (size as usize)];
        let hbm_mask: HBITMAP = CreateBitmap(
            size,
            size,
            1,
            1,
            Some(mask_bits.as_ptr() as *const std::ffi::c_void),
        );
        let ii = ICONINFO {
            fIcon: windows::Win32::Foundation::BOOL(1),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbm_mask,
            hbmColor: hbm_color,
        };
        let icon = CreateIconIndirect(&ii).unwrap_or_default();
        let _ = DeleteObject(hbm_color);
        let _ = DeleteObject(hbm_mask);
        icon
    }
}
