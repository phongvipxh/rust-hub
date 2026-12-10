use crate::adblock;
use crate::config::{HubAppEntry, HubConfig};
use crate::d2d::{frect, mk_rect, pt_in_rect, r2f, D2dTheme};
use crate::dock::RunningWindowInfo;
use crate::sys::{
    adjust_window_rect_for_dpi, apply_dwm_dark_chrome, monitor_work_area_for_rect,
    monitor_work_area_for_window, to_wide, window_dpi, window_dpi_scale, DWMWCP_ROUND,
};
use std::cell::RefCell;
use std::mem::{size_of, zeroed};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_IGNORE, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, ID2D1SolidColorBrush,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen,
    CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect, InvalidateRect,
    RoundRect, SelectObject, SetBkColor, SetBkMode, SetTextColor, DT_CENTER, DT_SINGLELINE,
    DT_VCENTER, HBITMAP, HBRUSH, HDC, HFONT, HGDIOBJ, PAINTSTRUCT, PS_SOLID, SRCCOPY, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, WM_MOUSELEAVE};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetFocus, GetKeyState, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    VK_DOWN, VK_ESCAPE, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE,
    VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GetClassNameW, GetClientRect, GetCursorPos, GetDlgCtrlID, GetDlgItem,
    GetMessageW, GetNextDlgTabItem, GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW,
    GetWindowTextW, IsChild, IsDialogMessageW, LoadCursorW, MessageBoxW, PostMessageW,
    PostQuitMessage, RegisterClassExW,
    SendMessageW, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow,
    TrackPopupMenuEx, TranslateMessage, BS_OWNERDRAW, CB_ADDSTRING, CB_GETCURSEL,
    MB_ICONINFORMATION, MB_OK,
    CB_GETDROPPEDSTATE, CB_SETCURSEL, CBS_DROPDOWNLIST, CS_HREDRAW, CS_VREDRAW, ES_AUTOHSCROLL,
    GWLP_USERDATA, HMENU, IDC_ARROW, LBN_DBLCLK, LB_ADDSTRING, LB_GETCURSEL,
    LB_RESETCONTENT, LB_SETCURSEL, LBS_NOTIFY,
    MF_GRAYED, MF_SEPARATOR, MF_STRING, MSG, SWP_NOACTIVATE, SWP_NOZORDER, SW_SHOW, TPM_LEFTALIGN,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, WINDOW_STYLE, WM_CLOSE, WM_COMMAND, WM_CTLCOLORBTN,
    WM_CTLCOLORDLG, WM_CTLCOLOREDIT, WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC, WM_DPICHANGED,
    WM_DRAWITEM, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NULL,
    WM_PAINT, WM_SETFONT, WM_USER, WNDCLASSEXW, WS_BORDER, WS_CAPTION, WS_CHILD,
    WS_EX_DLGMODALFRAME, WS_HSCROLL, WS_POPUP, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

const BG_DARK_BGR: u32 = 0x001B_1818; // #18181B
const BG_SURFACE_BGR: u32 = 0x0024_1E1E; // #1E1E24
const BG_INPUT_BGR: u32 = 0x002A_2424; // #24242A
const BORDER_BGR: u32 = 0x0038_3030; // #303038
const FG_TEXT_BGR: u32 = 0x00F4_F2F2; // #F2F2F4
const PRIMARY_BG_BGR: u32 = 0x00F0_ECEC; // #ECECF0
const PRIMARY_FG_BGR: u32 = 0x0014_1212; // #121214
const ACCENT_GREEN_BGR: u32 = 0x0082_C452; // #52C482

pub fn show_popup_menu(hwnd: HWND, items: &[(u32, &str, bool)], at_pos: Option<POINT>) -> u32 {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return 0;
        };
        for &(id, text, enabled) in items {
            if id == 0 && text.is_empty() {
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            } else {
                let w = to_wide(text);
                let flags = if enabled {
                    MF_STRING
                } else {
                    MF_STRING | MF_GRAYED
                };
                let _ = AppendMenuW(menu, flags, id as usize, PCWSTR(w.as_ptr()));
            }
        }
        let pt = at_pos.unwrap_or_else(|| {
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            p
        });
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenuEx(
            menu,
            (TPM_LEFTALIGN | TPM_RETURNCMD | TPM_RIGHTBUTTON).0,
            pt.x,
            pt.y,
            hwnd,
            None,
        );
        // Win32 KB135788: post WM_NULL so consecutive menu triggers dismiss reliably
        let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        if cmd.0 > 0 {
            cmd.0 as u32
        } else {
            0
        }
    }
}

pub fn browse_exe_file(owner: HWND) -> Option<String> {
    unsafe {
        let mut buf = vec![0u16; 1024];
        let filter: Vec<u16> = "Ứng dụng (*.exe)\0*.exe\0Tất cả (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
        let title = to_wide("Chọn file thực thi (.exe)");
        let mut ofn: OPENFILENAMEW = zeroed();
        ofn.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        ofn.hwndOwner = owner;
        ofn.lpstrFilter = PCWSTR(filter.as_ptr());
        ofn.lpstrFile = PWSTR(buf.as_mut_ptr());
        ofn.nMaxFile = buf.len() as u32;
        ofn.lpstrTitle = PCWSTR(title.as_ptr());
        // OFN_NOCHANGEDIR prevents locking the browsed directory/external drive while RustHub runs in tray
        ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
        if GetOpenFileNameW(&mut ofn).as_bool() {
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            let s = String::from_utf16_lossy(&buf[..end]);
            if !s.is_empty() {
                return Some(s);
            }
        }
    }
    None
}

// ============================================================================
// 1. Direct2D Modern 5-Category Dark Settings Dialog (0 MB GPU VRAM, PerMonitorV2)
// ============================================================================

const WM_ADBLOCK_UI: u32 = WM_USER + 290;

#[derive(Debug, Clone, Copy, Default)]
pub struct SettingsDialogResult {
    pub saved: bool,
    pub filters_updated: bool,
    pub open_custom_adblock_filters: bool,
}

enum AdblockUiMsg {
    Progress(String),
    Done(bool, String),
}

struct SettingsCategoryMeta {
    title: &'static str,
    short_sub: &'static str,
    heading: &'static str,
    desc: &'static str,
}

const SETTINGS_CATEGORIES: [SettingsCategoryMeta; 5] = [
    SettingsCategoryMeta {
        title: "Chung & Cửa sổ",
        short_sub: "Khay · Ngôn ngữ",
        heading: "Chung & Cửa sổ",
        desc: "Hành vi đóng/ẩn khay hệ thống, âm thanh độc quyền và ngôn ngữ mặc định.",
    },
    SettingsCategoryMeta {
        title: "Ngủ tab & Hiệu năng",
        short_sub: "Sleep · Ngoại lệ",
        heading: "Ngủ tab (Sleep) & Hiệu năng nền",
        desc: "Cài thời gian tự ngủ 0% CPU, bảo vệ media/cuộc gọi và danh sách app ngoại lệ.",
    },
    SettingsCategoryMeta {
        title: "WebView2 & Video",
        short_sub: "HD · Codec · Media",
        heading: "WebView2 gộp & Chất lượng Video",
        desc: "Tối ưu mượt nhẹ cho YouTube, YT Music, Spotify, FB, IG, Threads và TikTok.",
    },
    SettingsCategoryMeta {
        title: "Chặn quảng cáo",
        short_sub: "6+ nguồn · Lọc",
        heading: "Chặn quảng cáo & Bộ lọc tùy chỉnh",
        desc: "ABPVN, uBlock Origin, EasyList, bộ lọc người dùng và trang web ngoại lệ.",
    },
    SettingsCategoryMeta {
        title: "Messenger Desktop",
        short_sub: "fMess · Riêng tư",
        heading: "Messenger Desktop (kiểu fMess)",
        desc: "Bố cục gọn, ghim đoạn chat và các tùy chọn riêng tư cho tab Messenger gộp.",
    },
];

const YT_CODEC_MODES: [&str; 4] = ["Auto", "BlockAv1", "H264Only", "H264_30fps"];
const APP_LANG_MODES: [&str; 3] = ["vi-VN", "en-US", "system"];
const GLOBAL_SLEEP_PRESETS: [i32; 7] = [1, 2, 3, 5, 10, 15, 30];
const APP_SLEEP_PRESETS: [i32; 8] = [0, 1, 2, 3, 5, 10, 15, 30]; // 0 = follow global default

fn next_in_presets(presets: &[i32], cur: i32) -> i32 {
    if let Some(pos) = presets.iter().position(|&v| v == cur) {
        presets[(pos + 1) % presets.len()]
    } else {
        presets
            .iter()
            .copied()
            .find(|&v| v > cur)
            .unwrap_or(presets[0])
    }
}

fn app_lang_label(mode: &str) -> &'static str {
    match mode {
        "en-US" => "English",
        "system" => "Theo Windows",
        _ => "Tiếng Việt ★",
    }
}

fn app_lang_desc(mode: &str) -> &'static str {
    match mode {
        "en-US" => "Ép giao diện & Accept-Language tiếng Anh (en-US) cho WebView2 gộp và app con.",
        "system" => "Giữ nguyên ngôn ngữ hiển thị mặc định của Windows cho WebView2 & app con.",
        _ => "Mặc định Tiếng Việt (vi-VN) cho YouTube, Facebook, Messenger & app WebView2.",
    }
}

fn yt_codec_label(mode: &str) -> &'static str {
    match mode {
        "Auto" => "Tự động ★",
        "H264Only" => "Chỉ H.264",
        "H264_30fps" => "H.264 · 30fps",
        _ => "Chặn AV1",
    }
}

fn yt_codec_desc(mode: &str) -> &'static str {
    match mode {
        "Auto" => "Nhanh nhất trên GPU hiện đại (RTX 30/40, Intel Xe) — giải mã cứng AV1/VP9/H.264.",
        "H264Only" => "Dành cho máy/GPU cũ không hỗ trợ VP9/AV1 (tối đa 1080p, nhẹ CPU hơn).",
        "H264_30fps" => "Dành cho máy yếu/pin (1080p 30fps, chặn 60fps + AV1 + VP9).",
        _ => "Giữ VP9/H.264 4K — chỉ bật nếu GPU cũ không có giải mã cứng AV1 (tránh CPU dav1d).",
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ToggleKey {
    CloseToTray,
    CloseChildrenOnQuit,
    AutoMuteOtherAudio,
    SleepEnabled,
    SleepNeverWithMedia,
    SleepWhenHubHidden,
    CapBackgroundCpu,
    ShareChildWebView2Data,
    WebAutoHdVideo,
    WebOptimizeMedia,
    WebSponsorblockEnabled,
    WebAdblockEnabled,
    MessengerDesktopLayout,
    MessengerPinnedChats,
    MessengerBlockTyping,
    MessengerHideAvatars,
    MessengerRedactMode,
    MessengerSpellcheck,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CycleKey {
    AppLanguage,
    SleepDefaultMinutes,
    YtCodec,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ActionKey {
    ApplyDefaultSleepAll,
    UpdateFilters,
    OpenCustomFilters,
}

#[derive(Clone)]
struct AppSleepEditRow {
    id: String,
    name: String,
    is_web: bool,
    exempt: bool,
    minutes: i32,
    prev_non_never_policy: String,
}

#[derive(Clone)]
enum SettingsItem {
    SectionHeader {
        title: String,
        accent: bool,
    },
    Toggle {
        key: ToggleKey,
        title: String,
        subtitle: String,
        dimmed: bool,
    },
    Cycle {
        key: CycleKey,
        title: String,
        subtitle: String,
        pill_label: String,
        pill_accent: bool,
        extra_btn: Option<(ActionKey, String)>,
        dimmed: bool,
    },
    ActionRow {
        title: String,
        subtitle: String,
        buttons: Vec<(ActionKey, String, bool)>,
    },
    AppSleepRow {
        app_idx: usize,
        name: String,
        is_web: bool,
        exempt: bool,
        after_idle: bool,
        minutes: i32,
        dimmed: bool,
    },
    WhitelistRow {
        wl_idx: usize,
        host: String,
    },
    InfoBanner {
        text: String,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsHoverTarget {
    Nav(usize),
    Item(usize),
    ItemSub(usize, u8), // sub-button inside a row: 0 = extra/first btn, 1 = second btn
    FooterSave,
    FooterCancel,
}

struct SettingsD2dState {
    hwnd: HWND,
    owner: HWND,
    active_cat: usize,

    // Live editable settings values
    close_to_tray: bool,
    close_children_on_quit: bool,
    auto_mute_other_audio: bool,
    sleep_enabled: bool,
    sleep_never_with_media: bool,
    sleep_when_hub_hidden: bool,
    sleep_default_minutes: i32,
    cap_background_cpu: bool,
    share_child_webview2_data: bool,
    web_adblock_enabled: bool,
    web_sponsorblock_enabled: bool,
    web_optimize_media: bool,
    web_auto_hd_video: bool,
    messenger_desktop_layout: bool,
    messenger_pinned_chats: bool,
    messenger_block_typing: bool,
    messenger_hide_avatars: bool,
    messenger_redact_mode: bool,
    messenger_spellcheck: bool,
    yt_codec_idx: usize,
    app_lang_idx: usize,
    app_sleep_rows: Vec<AppSleepEditRow>,
    whitelisted_hosts: Vec<String>,
    custom_rules_count: usize,
    custom_lists_count: usize,
    custom_cosmetic_count: usize,

    adblock_status: String,
    footer_hint: String,
    updating_filters: bool,
    filters_updated: bool,
    open_custom_adblock_filters: bool,
    adblock_rx: Option<Receiver<AdblockUiMsg>>,

    // Layout & interaction state
    items: Vec<SettingsItem>,
    item_rects: Vec<RECT>,
    item_sub0_rects: Vec<RECT>,
    item_sub1_rects: Vec<RECT>,
    nav_rects: [RECT; 5],
    hover: Option<SettingsHoverTarget>,
    focused_item: Option<usize>,
    focused_sub: Option<u8>,
    tracking_mouse: bool,
    done: bool,
    accepted: bool,
    scroll_y: i32,
    wheel_rem: i32,
    max_scroll: i32,
    sidebar_w: i32,
    viewport_top: i32,
    viewport_bottom: i32,
    btn_save: RECT,
    btn_cancel: RECT,

    rt: Option<ID2D1DCRenderTarget>,
    brush: Option<ID2D1SolidColorBrush>,
    fmt_heading: Option<IDWriteTextFormat>,
    fmt_nav_title: Option<IDWriteTextFormat>,
    fmt_nav_sub: Option<IDWriteTextFormat>,
    fmt_section: Option<IDWriteTextFormat>,
    fmt_title: Option<IDWriteTextFormat>,
    fmt_sub: Option<IDWriteTextFormat>,
    fmt_note: Option<IDWriteTextFormat>,
    fmt_btn: Option<IDWriteTextFormat>,
    fmt_badge: Option<IDWriteTextFormat>,
    mem_dc: HDC,
    mem_bmp: HBITMAP,
    old_bmp: HGDIOBJ,
    bmp_w: i32,
    bmp_h: i32,
    dpi_scale: f32,
}

impl SettingsD2dState {
    fn get_toggle(&self, key: ToggleKey) -> bool {
        match key {
            ToggleKey::CloseToTray => self.close_to_tray,
            ToggleKey::CloseChildrenOnQuit => self.close_children_on_quit,
            ToggleKey::AutoMuteOtherAudio => self.auto_mute_other_audio,
            ToggleKey::SleepEnabled => self.sleep_enabled,
            ToggleKey::SleepNeverWithMedia => self.sleep_never_with_media,
            ToggleKey::SleepWhenHubHidden => self.sleep_when_hub_hidden,
            ToggleKey::CapBackgroundCpu => self.cap_background_cpu,
            ToggleKey::ShareChildWebView2Data => self.share_child_webview2_data,
            ToggleKey::WebAutoHdVideo => self.web_auto_hd_video,
            ToggleKey::WebOptimizeMedia => self.web_optimize_media,
            ToggleKey::WebSponsorblockEnabled => self.web_sponsorblock_enabled,
            ToggleKey::WebAdblockEnabled => self.web_adblock_enabled,
            ToggleKey::MessengerDesktopLayout => self.messenger_desktop_layout,
            ToggleKey::MessengerPinnedChats => self.messenger_pinned_chats,
            ToggleKey::MessengerBlockTyping => self.messenger_block_typing,
            ToggleKey::MessengerHideAvatars => self.messenger_hide_avatars,
            ToggleKey::MessengerRedactMode => self.messenger_redact_mode,
            ToggleKey::MessengerSpellcheck => self.messenger_spellcheck,
        }
    }

    fn flip_toggle(&mut self, key: ToggleKey) {
        match key {
            ToggleKey::CloseToTray => self.close_to_tray = !self.close_to_tray,
            ToggleKey::CloseChildrenOnQuit => self.close_children_on_quit = !self.close_children_on_quit,
            ToggleKey::AutoMuteOtherAudio => self.auto_mute_other_audio = !self.auto_mute_other_audio,
            ToggleKey::SleepEnabled => self.sleep_enabled = !self.sleep_enabled,
            ToggleKey::SleepNeverWithMedia => self.sleep_never_with_media = !self.sleep_never_with_media,
            ToggleKey::SleepWhenHubHidden => self.sleep_when_hub_hidden = !self.sleep_when_hub_hidden,
            ToggleKey::CapBackgroundCpu => self.cap_background_cpu = !self.cap_background_cpu,
            ToggleKey::ShareChildWebView2Data => self.share_child_webview2_data = !self.share_child_webview2_data,
            ToggleKey::WebAutoHdVideo => self.web_auto_hd_video = !self.web_auto_hd_video,
            ToggleKey::WebOptimizeMedia => self.web_optimize_media = !self.web_optimize_media,
            ToggleKey::WebSponsorblockEnabled => self.web_sponsorblock_enabled = !self.web_sponsorblock_enabled,
            ToggleKey::WebAdblockEnabled => self.web_adblock_enabled = !self.web_adblock_enabled,
            ToggleKey::MessengerDesktopLayout => self.messenger_desktop_layout = !self.messenger_desktop_layout,
            ToggleKey::MessengerPinnedChats => self.messenger_pinned_chats = !self.messenger_pinned_chats,
            ToggleKey::MessengerBlockTyping => self.messenger_block_typing = !self.messenger_block_typing,
            ToggleKey::MessengerHideAvatars => self.messenger_hide_avatars = !self.messenger_hide_avatars,
            ToggleKey::MessengerRedactMode => self.messenger_redact_mode = !self.messenger_redact_mode,
            ToggleKey::MessengerSpellcheck => self.messenger_spellcheck = !self.messenger_spellcheck,
        }
    }

    fn cycle_value(&mut self, key: CycleKey) {
        match key {
            CycleKey::AppLanguage => {
                self.app_lang_idx = (self.app_lang_idx + 1) % APP_LANG_MODES.len();
            }
            CycleKey::SleepDefaultMinutes => {
                self.sleep_default_minutes =
                    next_in_presets(&GLOBAL_SLEEP_PRESETS, self.sleep_default_minutes);
            }
            CycleKey::YtCodec => {
                self.yt_codec_idx = (self.yt_codec_idx + 1) % YT_CODEC_MODES.len();
            }
        }
    }

    fn run_action(&mut self, act: ActionKey) {
        match act {
            ActionKey::ApplyDefaultSleepAll => {
                let mut count = 0usize;
                for row in &mut self.app_sleep_rows {
                    if !row.exempt {
                        row.minutes = 0;
                        count += 1;
                    }
                }
                self.footer_hint = format!(
                    "Đã đưa {count} app về mặc định ({}p) — bấm 'Lưu cài đặt' để áp dụng.",
                    self.sleep_default_minutes
                );
            }
            ActionKey::UpdateFilters => {
                self.start_filter_update();
            }
            ActionKey::OpenCustomFilters => {
                self.accepted = true;
                self.open_custom_adblock_filters = true;
                self.done = true;
            }
        }
    }

    fn is_item_interactive(item: &SettingsItem) -> bool {
        !matches!(
            item,
            SettingsItem::SectionHeader { .. } | SettingsItem::InfoBanner { .. }
        )
    }

    /// Returns ordered keyboard focus stops `(item_idx, sub_btn)` across the active category,
    /// exposing EVERY inline action button (`Áp dụng tất cả`, `Bộ lọc tùy chỉnh...`, per-app sleep presets).
    fn focus_stops(&self) -> Vec<(usize, Option<u8>)> {
        let mut out = Vec::new();
        for (i, item) in self.items.iter().enumerate() {
            match item {
                SettingsItem::SectionHeader { .. } | SettingsItem::InfoBanner { .. } => {}
                SettingsItem::Toggle { .. } | SettingsItem::WhitelistRow { .. } => {
                    out.push((i, None));
                }
                SettingsItem::Cycle { extra_btn, .. } => {
                    if extra_btn.is_some() {
                        out.push((i, Some(1))); // primary cycle pill first
                        out.push((i, Some(0))); // secondary action ("Áp dụng tất cả")
                    } else {
                        out.push((i, Some(1)));
                    }
                }
                SettingsItem::ActionRow { buttons, .. } => {
                    for b in 0..buttons.len().min(2) {
                        out.push((i, Some(b as u8)));
                    }
                }
                SettingsItem::AppSleepRow { exempt, .. } => {
                    if !*exempt {
                        out.push((i, Some(0))); // per-app timeout preset
                    }
                    out.push((i, Some(1))); // "Không ngủ" exemption toggle
                }
            }
        }
        out
    }

    /// Keeps `(focused_item, focused_sub)` valid whenever dynamic lists mutate (e.g. removing WhitelistRow
    /// or toggling AppSleepRow exemption so timeout sub-button disables).
    fn clamp_focus(&mut self) {
        let Some(fi) = self.focused_item else {
            self.focused_sub = None;
            return;
        };
        let stops = self.focus_stops();
        if stops.is_empty() {
            self.focused_item = None;
            self.focused_sub = None;
            return;
        }
        if stops.iter().any(|&(idx, sub)| idx == fi && sub == self.focused_sub) {
            return;
        }
        if let Some(&(idx, sub)) = stops.iter().find(|&&(idx, _)| idx == fi) {
            self.focused_item = Some(idx);
            self.focused_sub = sub;
            return;
        }
        // Item removed (e.g. bottom WhitelistRow) -> move cleanly to nearest preceding interactive stop!
        if let Some(&(idx, sub)) = stops.iter().rev().find(|&&(idx, _)| idx < fi) {
            self.focused_item = Some(idx);
            self.focused_sub = sub;
        } else {
            self.focused_item = Some(stops[0].0);
            self.focused_sub = stops[0].1;
        }
    }

    fn rebuild_items(&mut self) {
        let mut items = Vec::new();
        match self.active_cat {
            0 => {
                // Chung & Cửa sổ
                items.push(SettingsItem::SectionHeader {
                    title: "Cửa sổ, khay hệ thống & âm thanh".into(),
                    accent: false,
                });
                items.push(SettingsItem::Toggle {
                    key: ToggleKey::CloseToTray,
                    title: "Thu nhỏ vào System Tray khi đóng".into(),
                    subtitle: "Bấm nút × chỉ ẩn RustHub xuống khay hệ thống thay vì thoát hẳn.".into(),
                    dimmed: false,
                });
                items.push(SettingsItem::Toggle {
                    key: ToggleKey::CloseChildrenOnQuit,
                    title: "Đóng toàn bộ ứng dụng con khi thoát RustHub".into(),
                    subtitle: "Tắt sạch mọi tiến trình con khi thoát hẳn, không để app chạy ngầm tốn RAM.".into(),
                    dimmed: false,
                });
                items.push(SettingsItem::Toggle {
                    key: ToggleKey::AutoMuteOtherAudio,
                    title: "Tự tắt tiếng tab cũ khi tab mới phát âm thanh".into(),
                    subtitle: "Giữ chỉ một nguồn âm thanh phát cùng lúc (WASAPI & WebView2).".into(),
                    dimmed: false,
                });
                items.push(SettingsItem::SectionHeader {
                    title: "Ngôn ngữ hiển thị mặc định".into(),
                    accent: true,
                });
                let lang_mode = APP_LANG_MODES[self.app_lang_idx % APP_LANG_MODES.len()];
                items.push(SettingsItem::Cycle {
                    key: CycleKey::AppLanguage,
                    title: "Ngôn ngữ mặc định cho ứng dụng & WebView2".into(),
                    subtitle: app_lang_desc(lang_mode).into(),
                    pill_label: app_lang_label(lang_mode).into(),
                    pill_accent: lang_mode != "vi-VN",
                    extra_btn: None,
                    dimmed: false,
                });
                items.push(SettingsItem::InfoBanner {
                    text: "Đổi ngôn ngữ có hiệu lực khi mở lại tab WebView2 hoặc khởi động lại ứng dụng con. Cookies và phiên đăng nhập được giữ nguyên 100%.".into(),
                });
            }
            1 => {
                // Ngủ tab & Hiệu năng
                let sleep_dim = !self.sleep_enabled;
                items.push(SettingsItem::SectionHeader {
                    title: "Cơ chế Tự động ngủ tab (Auto-Sleep · 0% CPU · nén RAM)".into(),
                    accent: true,
                });
                items.push(SettingsItem::Toggle {
                    key: ToggleKey::SleepEnabled,
                    title: "Bật tự động ngủ tab chạy nền".into(),
                    subtitle: "Đóng băng tab ẩn bằng TrySuspend (WebView2) & NtSuspend (app native) sau thời gian chờ.".into(),
                    dimmed: false,
                });
                items.push(SettingsItem::Toggle {
                    key: ToggleKey::SleepNeverWithMedia,
                    title: "Không ngủ khi đang phát media / cuộc gọi / PiP".into(),
                    subtitle: "Giữ thức mọi tab đang phát nhạc, video, Picture-in-Picture hoặc cuộc gọi WebRTC.".into(),
                    dimmed: sleep_dim,
                });
                items.push(SettingsItem::Toggle {
                    key: ToggleKey::SleepWhenHubHidden,
                    title: "Cho phép ngủ cả tab đang mở khi thu nhỏ xuống khay".into(),
                    subtitle: "Khi ẩn RustHub xuống Taskbar/Tray, tab hiện tại cũng tự ngủ nếu đang im lặng.".into(),
                    dimmed: sleep_dim,
                });
                items.push(SettingsItem::Cycle {
                    key: CycleKey::SleepDefaultMinutes,
                    title: "Thời gian chờ ngủ mặc định (toàn cục)".into(),
                    subtitle: "Áp dụng cho app đặt 'Mặc định' (bấm đổi: 1p · 2p · 3p · 5p · 10p · 15p · 30p).".into(),
                    pill_label: format!("{} phút", self.sleep_default_minutes),
                    pill_accent: true,
                    extra_btn: Some((ActionKey::ApplyDefaultSleepAll, "Áp dụng tất cả".into())),
                    dimmed: sleep_dim,
                });
                items.push(SettingsItem::SectionHeader {
                    title: "Giới hạn CPU & Bộ nhớ nền".into(),
                    accent: false,
                });
                items.push(SettingsItem::Toggle {
                    key: ToggleKey::CapBackgroundCpu,
                    title: "Giới hạn trần CPU 15% cho tab chạy nền".into(),
                    subtitle: "Khóa trần bằng Windows Job Object (0% CPU kiểm tra · miễn cho app âm nhạc & chat).".into(),
                    dimmed: false,
                });
                items.push(SettingsItem::Toggle {
                    key: ToggleKey::ShareChildWebView2Data,
                    title: "Gộp thư mục WebView2 cho các app Tauri/Pake rời".into(),
                    subtitle: "Dùng chung nhân WebView2 nếu bạn cài thêm nhiều app Tauri/Pake độc lập.".into(),
                    dimmed: false,
                });
                let exempt_cnt = self.app_sleep_rows.iter().filter(|a| a.exempt).count();
                items.push(SettingsItem::SectionHeader {
                    title: format!(
                        "Ngoại lệ & Thời gian ngủ từng app ({} app · {} ngoại lệ Không ngủ)",
                        self.app_sleep_rows.len(),
                        exempt_cnt
                    ),
                    accent: true,
                });
                if self.app_sleep_rows.is_empty() {
                    items.push(SettingsItem::InfoBanner {
                        text: "Chưa có ứng dụng nào trong 'Ứng dụng của tôi'.".into(),
                    });
                } else {
                    for (idx, a) in self.app_sleep_rows.iter().enumerate() {
                        items.push(SettingsItem::AppSleepRow {
                            app_idx: idx,
                            name: a.name.clone(),
                            is_web: a.is_web,
                            exempt: a.exempt,
                            after_idle: !a.exempt && a.prev_non_never_policy.eq_ignore_ascii_case("AfterIdle"),
                            minutes: a.minutes,
                            dimmed: sleep_dim,
                        });
                    }
                }
                items.push(SettingsItem::InfoBanner {
                    text: "Luôn chạy tự động: Windows 11 EcoQoS từng tab ẩn + xả Working Set + V8 512 MB + Cache 256/128 MB giữ nguyên chất lượng HD/4K.".into(),
                });
            }
            2 => {
                // WebView2 & Video
                items.push(SettingsItem::SectionHeader {
                    title: "Video HD thích ứng mạng & Tối ưu tài nguyên WebView2".into(),
                    accent: true,
                });
                items.push(SettingsItem::Toggle {
                    key: ToggleKey::WebAutoHdVideo,
                    title: "Tự động cải thiện chất lượng video HD theo tốc độ mạng".into(),
                    subtitle: "Tự nâng HD/FullHD/4K trên YouTube khi mạng khỏe và tự hạ mượt chống giật lag khi mạng yếu.".into(),
                    dimmed: false,
                });
                items.push(SettingsItem::Toggle {
                    key: ToggleKey::WebOptimizeMedia,
                    title: "Tối ưu GPU/RAM media (YT · YT Music · Spotify · FB · IG · Threads · TikTok)".into(),
                    subtitle: "Tắt Ambient/Gradient nặng, dừng video ẩn & Canvas Spotify, đóng băng animation khi ẩn tab.".into(),
                    dimmed: false,
                });
                items.push(SettingsItem::Toggle {
                    key: ToggleKey::WebSponsorblockEnabled,
                    title: "SponsorBlock cho YouTube & YouTube Music".into(),
                    subtitle: "Tự bỏ qua đoạn tài trợ, tự quảng bá, nhắc tương tác, intro/outro + nút Hoàn tác.".into(),
                    dimmed: false,
                });
                let codec_mode = YT_CODEC_MODES[self.yt_codec_idx % YT_CODEC_MODES.len()];
                items.push(SettingsItem::Cycle {
                    key: CycleKey::YtCodec,
                    title: "Codec video YouTube (giải mã phần cứng GPU / giảm tải CPU)".into(),
                    subtitle: yt_codec_desc(codec_mode).into(),
                    pill_label: yt_codec_label(codec_mode).into(),
                    pill_accent: codec_mode != "Auto",
                    extra_btn: None,
                    dimmed: false,
                });
                items.push(SettingsItem::InfoBanner {
                    text: "Tất cả trang WebView2 gộp (YouTube, YT Music, Spotify, Facebook, Messenger, Instagram, Threads, TikTok) chạy chung 1 nhân trình duyệt & cookies. Đổi Codec có hiệu lực sau khi Ctrl+R.".into(),
                });
            }
            3 => {
                // Chặn quảng cáo
                items.push(SettingsItem::SectionHeader {
                    title: "Bộ chặn quảng cáo WebView2 (ABPVN · uBlock Origin · EasyList)".into(),
                    accent: true,
                });
                items.push(SettingsItem::Toggle {
                    key: ToggleKey::WebAdblockEnabled,
                    title: "Bật chặn quảng cáo & tracker trên WebView2".into(),
                    subtitle: self.adblock_status.clone(),
                    dimmed: false,
                });
                items.push(SettingsItem::ActionRow {
                    title: "Nguồn bộ lọc & Luật tùy chỉnh của người dùng".into(),
                    subtitle: format!(
                        "{} luật tùy chỉnh · {} danh sách HTTPS ngoài · {} phần tử ẩn thủ công.",
                        self.custom_rules_count,
                        self.custom_lists_count,
                        self.custom_cosmetic_count
                    ),
                    buttons: vec![
                        (
                            ActionKey::UpdateFilters,
                            if self.updating_filters {
                                "Đang cập nhật...".into()
                            } else {
                                "Cập nhật bộ lọc".into()
                            },
                            false,
                        ),
                        (
                            ActionKey::OpenCustomFilters,
                            "Bộ lọc tùy chỉnh...".into(),
                            true,
                        ),
                    ],
                });
                items.push(SettingsItem::SectionHeader {
                    title: format!(
                        "Trang web đang tạm tắt AdBlock ({})",
                        self.whitelisted_hosts.len()
                    ),
                    accent: false,
                });
                if self.whitelisted_hosts.is_empty() {
                    items.push(SettingsItem::InfoBanner {
                        text: "Chưa có trang nào trong danh sách ngoại lệ. Bấm biểu tượng Khiên trên thanh tab WebView2 để tạm tắt nhanh theo từng trang.".into(),
                    });
                } else {
                    for (idx, host) in self.whitelisted_hosts.iter().enumerate() {
                        items.push(SettingsItem::WhitelistRow {
                            wl_idx: idx,
                            host: host.clone(),
                        });
                    }
                }
            }
            _ => {
                // Messenger Desktop
                items.push(SettingsItem::SectionHeader {
                    title: "Giao diện & Tiện ích Messenger Desktop (kiểu fMess)".into(),
                    accent: true,
                });
                items.push(SettingsItem::Toggle {
                    key: ToggleKey::MessengerDesktopLayout,
                    title: "Giao diện Desktop gọn kiểu fMess".into(),
                    subtitle: "Ẩn thanh điều hướng Facebook, mở rộng khung chat, double-click trả lời & zoom ảnh.".into(),
                    dimmed: false,
                });
                items.push(SettingsItem::Toggle {
                    key: ToggleKey::MessengerPinnedChats,
                    title: "Ghim đoạn chat lên đầu danh sách".into(),
                    subtitle: "Hiển thị thanh ghim cuộc trò chuyện quan trọng (tự tải lại tab Messenger khi đổi).".into(),
                    dimmed: false,
                });
                items.push(SettingsItem::SectionHeader {
                    title: "Quyền riêng tư & Soạn thảo".into(),
                    accent: false,
                });
                items.push(SettingsItem::Toggle {
                    key: ToggleKey::MessengerBlockTyping,
                    title: "Ẩn trạng thái đang gõ (Block Typing)".into(),
                    subtitle: "Chặn gửi tín hiệu 'đang nhập...' cho đối phương khi bạn soạn tin nhắn.".into(),
                    dimmed: false,
                });
                items.push(SettingsItem::Toggle {
                    key: ToggleKey::MessengerHideAvatars,
                    title: "Ẩn ảnh đại diện (chỉ hiện chữ cái đầu)".into(),
                    subtitle: "Thay ảnh đại diện bằng chữ cái viết tắt gọn mắt & riêng tư hơn.".into(),
                    dimmed: false,
                });
                items.push(SettingsItem::Toggle {
                    key: ToggleKey::MessengerRedactMode,
                    title: "Chế độ che mờ nội dung (Redact Mode)".into(),
                    subtitle: "Làm mờ danh sách chat và nội dung tin nhắn, chỉ hiện rõ khi di chuột vào.".into(),
                    dimmed: false,
                });
                items.push(SettingsItem::Toggle {
                    key: ToggleKey::MessengerSpellcheck,
                    title: "Kiểm tra chính tả khi gõ".into(),
                    subtitle: "Bật/tắt gạch chân đỏ kiểm tra chính tả của trình duyệt trong ô nhập tin nhắn.".into(),
                    dimmed: false,
                });
            }
        }
        self.items = items;
    }

    fn init_d2d(&mut self) {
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
            self.dpi_scale = dpi / 96.0;
            rt.SetDpi(dpi, dpi);
            let Ok(brush) = rt.CreateSolidColorBrush(&D2dTheme::TEXT_PRIMARY, None) else {
                return;
            };

            self.fmt_heading = make_dlg_fmt(&dwrite, DWRITE_FONT_WEIGHT_SEMI_BOLD, 16.0, false, false);
            self.fmt_nav_title = make_dlg_fmt(&dwrite, DWRITE_FONT_WEIGHT_SEMI_BOLD, 12.6, false, false);
            self.fmt_nav_sub = make_dlg_fmt(&dwrite, DWRITE_FONT_WEIGHT_NORMAL, 10.4, false, false);
            self.fmt_section = make_dlg_fmt(&dwrite, DWRITE_FONT_WEIGHT_SEMI_BOLD, 11.4, false, false);
            self.fmt_title = make_dlg_fmt(&dwrite, DWRITE_FONT_WEIGHT_SEMI_BOLD, 12.6, false, false);
            self.fmt_sub = make_dlg_fmt(&dwrite, DWRITE_FONT_WEIGHT_NORMAL, 11.0, false, false);
            self.fmt_note = make_dlg_fmt(&dwrite, DWRITE_FONT_WEIGHT_NORMAL, 11.0, false, true);
            self.fmt_btn = make_dlg_fmt(&dwrite, DWRITE_FONT_WEIGHT_SEMI_BOLD, 11.6, true, false);
            self.fmt_badge = make_dlg_fmt(&dwrite, DWRITE_FONT_WEIGHT_SEMI_BOLD, 10.0, true, false);
            self.rt = Some(rt);
            self.brush = Some(brush);
        }
    }

    fn compute_layout(&mut self, w: i32, h: i32) {
        self.rebuild_items();
        self.sidebar_w = 186;
        let pad_x = 18;
        let content_x = self.sidebar_w + pad_x;
        let row_w = (w - content_x - pad_x).max(260);
        self.viewport_top = 56;
        self.viewport_bottom = (h - 54).max(self.viewport_top + 100);

        // Sidebar category tabs
        let mut ny = 60;
        for i in 0..5 {
            self.nav_rects[i] = mk_rect(10, ny, self.sidebar_w - 20, 42);
            ny += 48;
        }

        // First pass: measure unshifted content height
        let mut total_h = 4;
        for item in &self.items {
            total_h += match item {
                SettingsItem::SectionHeader { .. } => 26,
                SettingsItem::Toggle { .. } => 58,
                SettingsItem::Cycle { extra_btn, .. } => {
                    if extra_btn.is_some() { 94 } else { 60 }
                }
                SettingsItem::ActionRow { .. } => 94,
                SettingsItem::AppSleepRow { .. } => 50,
                SettingsItem::WhitelistRow { .. } => 42,
                SettingsItem::InfoBanner { .. } => 48,
            };
        }
        total_h += 10;

        let vp_h = (self.viewport_bottom - self.viewport_top).max(1);
        self.max_scroll = (total_h - vp_h).max(0);
        self.scroll_y = self.scroll_y.clamp(0, self.max_scroll);

        // Second pass: compute item rects + inline sub-button rects
        self.item_rects.clear();
        self.item_sub0_rects.clear();
        self.item_sub1_rects.clear();
        let mut y = self.viewport_top + 4 - self.scroll_y;
        for item in &self.items {
            match item {
                SettingsItem::SectionHeader { .. } => {
                    self.item_rects.push(mk_rect(content_x, y + 4, row_w, 20));
                    self.item_sub0_rects.push(RECT::default());
                    self.item_sub1_rects.push(RECT::default());
                    y += 26;
                }
                SettingsItem::Toggle { .. } => {
                    self.item_rects.push(mk_rect(content_x, y, row_w, 52));
                    self.item_sub0_rects.push(RECT::default());
                    self.item_sub1_rects.push(RECT::default());
                    y += 58;
                }
                SettingsItem::Cycle { extra_btn, .. } => {
                    if extra_btn.is_some() {
                        // Two-tier spacious card so title & full-length subtitle NEVER clip at 728 DIP!
                        let r = mk_rect(content_x, y, row_w, 88);
                        let by = r.bottom - 36;
                        let pill_r = mk_rect(r.left + 13, by, 108, 26);
                        let extra_r = mk_rect(pill_r.right + 10, by, 128, 26);
                        self.item_rects.push(r);
                        self.item_sub0_rects.push(extra_r);
                        self.item_sub1_rects.push(pill_r);
                        y += 94;
                    } else {
                        let r = mk_rect(content_x, y, row_w, 54);
                        let pill_w = 108;
                        let pill_r = mk_rect(r.right - 12 - pill_w, r.top + 14, pill_w, 26);
                        self.item_rects.push(r);
                        self.item_sub0_rects.push(RECT::default());
                        self.item_sub1_rects.push(pill_r);
                        y += 60;
                    }
                }
                SettingsItem::ActionRow { buttons, .. } => {
                    // Two-tier spacious card so title & custom filter/list/element counts span 100% width with 0 truncation!
                    let r = mk_rect(content_x, y, row_w, 88);
                    let by = r.bottom - 36;
                    let b0_w = 148;
                    let b1_w = 156;
                    let b0 = if !buttons.is_empty() {
                        mk_rect(r.left + 13, by, b0_w, 26)
                    } else {
                        RECT::default()
                    };
                    let b1 = if buttons.len() >= 2 {
                        mk_rect(b0.right + 10, by, b1_w, 26)
                    } else {
                        RECT::default()
                    };
                    self.item_rects.push(r);
                    self.item_sub0_rects.push(b0);
                    self.item_sub1_rects.push(b1);
                    y += 94;
                }
                SettingsItem::AppSleepRow { .. } => {
                    let r = mk_rect(content_x, y, row_w, 44);
                    let ex_w = 88;
                    let tm_w = 104;
                    let ex_r = mk_rect(r.right - 10 - ex_w, r.top + 9, ex_w, 26);
                    let tm_r = mk_rect(ex_r.left - 8 - tm_w, r.top + 9, tm_w, 26);
                    self.item_rects.push(r);
                    self.item_sub0_rects.push(tm_r); // sub0 = timeout cycle
                    self.item_sub1_rects.push(ex_r); // sub1 = Không ngủ exception toggle
                    y += 50;
                }
                SettingsItem::WhitelistRow { .. } => {
                    let r = mk_rect(content_x, y, row_w, 36);
                    let rm_w = 78;
                    let rm_r = mk_rect(r.right - 10 - rm_w, r.top + 6, rm_w, 24);
                    self.item_rects.push(r);
                    self.item_sub0_rects.push(rm_r);
                    self.item_sub1_rects.push(RECT::default());
                    y += 42;
                }
                SettingsItem::InfoBanner { .. } => {
                    self.item_rects.push(mk_rect(content_x, y + 2, row_w, 42));
                    self.item_sub0_rects.push(RECT::default());
                    self.item_sub1_rects.push(RECT::default());
                    y += 48;
                }
            }
        }

        // Footer buttons (pinned bottom right)
        let btn_y = h - 43;
        self.btn_cancel = mk_rect(w - pad_x - 78, btn_y, 78, 32);
        self.btn_save = mk_rect(self.btn_cancel.left - 118, btn_y, 110, 32);
        self.clamp_focus();
    }

    fn recompute_layout_from_client(&mut self) {
        unsafe {
            let mut cr = RECT::default();
            let _ = GetClientRect(self.hwnd, &mut cr);
            let scale = self.dpi_scale.max(1.0);
            let w = (((cr.right - cr.left).max(1) as f32) / scale).round() as i32;
            let h = (((cr.bottom - cr.top).max(1) as f32) / scale).round() as i32;
            self.compute_layout(w, h);
        }
    }

    fn switch_category(&mut self, cat: usize) {
        let next = cat % SETTINGS_CATEGORIES.len();
        if next != self.active_cat {
            self.active_cat = next;
            self.scroll_y = 0;
            self.wheel_rem = 0;
            self.focused_item = None;
            self.focused_sub = None;
            self.hover = None;
            self.recompute_layout_from_client();
            unsafe {
                let _ = InvalidateRect(self.hwnd, None, false);
            }
        }
    }

    fn hit_test(&self, x: i32, y: i32) -> Option<SettingsHoverTarget> {
        if pt_in_rect(self.btn_save, x, y) {
            return Some(SettingsHoverTarget::FooterSave);
        }
        if pt_in_rect(self.btn_cancel, x, y) {
            return Some(SettingsHoverTarget::FooterCancel);
        }
        for i in 0..5 {
            if pt_in_rect(self.nav_rects[i], x, y) {
                return Some(SettingsHoverTarget::Nav(i));
            }
        }
        if x >= self.sidebar_w && y >= self.viewport_top && y < self.viewport_bottom {
            for (i, item) in self.items.iter().enumerate() {
                if !Self::is_item_interactive(item) {
                    continue;
                }
                if let Some(&r) = self.item_rects.get(i) {
                    if pt_in_rect(r, x, y) {
                        if let Some(&s0) = self.item_sub0_rects.get(i) {
                            if s0.right > s0.left && pt_in_rect(s0, x, y) {
                                return Some(SettingsHoverTarget::ItemSub(i, 0));
                            }
                        }
                        if let Some(&s1) = self.item_sub1_rects.get(i) {
                            if s1.right > s1.left && pt_in_rect(s1, x, y) {
                                return Some(SettingsHoverTarget::ItemSub(i, 1));
                            }
                        }
                        return Some(SettingsHoverTarget::Item(i));
                    }
                }
            }
        }
        None
    }

    fn activate_item(&mut self, idx: usize, sub: Option<u8>) {
        let Some(item) = self.items.get(idx).cloned() else {
            return;
        };
        match item {
            SettingsItem::Toggle { key, .. } => {
                self.flip_toggle(key);
            }
            SettingsItem::Cycle { key, extra_btn, .. } => {
                if sub == Some(0) {
                    if let Some((act, _)) = extra_btn {
                        self.run_action(act);
                        return;
                    }
                }
                self.cycle_value(key);
            }
            SettingsItem::ActionRow { buttons, .. } => {
                if let Some(btn_idx) = sub.map(usize::from) {
                    if let Some((act, _, _)) = buttons.get(btn_idx) {
                        self.run_action(*act);
                    }
                }
            }
            SettingsItem::AppSleepRow { app_idx, .. } => {
                if let Some(row) = self.app_sleep_rows.get_mut(app_idx) {
                    if sub == Some(0) && !row.exempt {
                        row.minutes = next_in_presets(&APP_SLEEP_PRESETS, row.minutes);
                    } else {
                        // Clicking the Exception pill (sub1) or the row body toggles "Không ngủ" exemption!
                        row.exempt = !row.exempt;
                    }
                }
            }
            SettingsItem::WhitelistRow { wl_idx, .. } => {
                if wl_idx < self.whitelisted_hosts.len() {
                    let removed = self.whitelisted_hosts.remove(wl_idx);
                    self.footer_hint = format!("Đã bật lại AdBlock cho {removed} — bấm 'Lưu cài đặt'.");
                }
            }
            SettingsItem::SectionHeader { .. } | SettingsItem::InfoBanner { .. } => {}
        }
    }

    fn start_filter_update(&mut self) {
        if self.updating_filters {
            return;
        }
        self.updating_filters = true;
        self.adblock_status = "Đang kết nối kéo bộ lọc (ABPVN · uBlock · EasyList)...".into();
        let (tx, rx) = mpsc::channel();
        self.adblock_rx = Some(rx);
        let hwnd_raw = self.hwnd.0 as isize;
        let owner_raw = self.owner.0 as isize;
        std::thread::spawn(move || {
            let tx_p = tx.clone();
            let res = adblock::update_all_filter_lists(move |cur, total, name| {
                let _ = tx_p.send(AdblockUiMsg::Progress(format!(
                    "Đang tải {cur}/{total}: {name}..."
                )));
                unsafe {
                    let _ = PostMessageW(HWND(hwnd_raw as *mut _), WM_ADBLOCK_UI, WPARAM(0), LPARAM(0));
                }
            });
            let (ok, msg) = match res {
                Ok(_) => (true, adblock::format_status_line()),
                Err(e) => (false, e),
            };
            if ok && owner_raw != 0 {
                unsafe {
                    let _ = PostMessageW(
                        HWND(owner_raw as *mut _),
                        crate::webview::WM_ADBLOCK_ENGINE_READY,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
            let _ = tx.send(AdblockUiMsg::Done(ok, msg));
            unsafe {
                let _ = PostMessageW(HWND(hwnd_raw as *mut _), WM_ADBLOCK_UI, WPARAM(0), LPARAM(0));
            }
        });
        unsafe {
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }

    fn drain_adblock_msgs(&mut self) {
        let mut clear_rx = false;
        if let Some(ref rx) = self.adblock_rx {
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    AdblockUiMsg::Progress(s) => {
                        self.adblock_status = s;
                    }
                    AdblockUiMsg::Done(ok, s) => {
                        self.adblock_status = s;
                        self.updating_filters = false;
                        if ok {
                            self.filters_updated = true;
                            self.footer_hint = "Đã cập nhật & áp dụng toàn bộ bộ lọc AdBlock mới nhất.".into();
                        }
                        clear_rx = true;
                    }
                }
            }
        }
        if clear_rx {
            self.adblock_rx = None;
        }
        unsafe {
            let _ = InvalidateRect(self.hwnd, None, false);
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

    fn paint(&mut self) {
        self.init_d2d();
        unsafe {
            let mut cr = RECT::default();
            let _ = GetClientRect(self.hwnd, &mut cr);
            let phys_w = (cr.right - cr.left).max(1);
            let phys_h = (cr.bottom - cr.top).max(1);
            let dpi = window_dpi(self.hwnd);
            let scale = (dpi / 96.0).max(1.0);
            if (scale - self.dpi_scale).abs() > 0.01 {
                self.dpi_scale = scale;
                if let Some(ref rt) = self.rt {
                    rt.SetDpi(dpi, dpi);
                }
                self.release_backbuffer();
            }
            let w = ((phys_w as f32) / scale).round().max(1.0) as i32;
            let h = ((phys_h as f32) / scale).round().max(1.0) as i32;
            self.compute_layout(w, h);

            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(self.hwnd, &mut ps);

            if self.bmp_w != phys_w || self.bmp_h != phys_h || self.mem_dc.0.is_null() {
                self.release_backbuffer();
                self.mem_dc = CreateCompatibleDC(hdc);
                self.mem_bmp = CreateCompatibleBitmap(hdc, phys_w, phys_h);
                self.old_bmp = SelectObject(self.mem_dc, self.mem_bmp);
                self.bmp_w = phys_w;
                self.bmp_h = phys_h;
            }

            if let (Some(rt), Some(br)) = (&self.rt, &self.brush) {
                let bind = RECT {
                    left: 0,
                    top: 0,
                    right: phys_w,
                    bottom: phys_h,
                };
                if rt.BindDC(self.mem_dc, &bind).is_ok() {
                    rt.BeginDraw();
                    rt.Clear(Some(&D2dTheme::BG_CANVAS));

                    // 1. Left Sidebar Rail
                    let sb_w = self.sidebar_w as f32;
                    br.SetColor(&D2dTheme::BG_CHROME);
                    rt.FillRectangle(&frect(0.0, 0.0, sb_w, h as f32), br);
                    br.SetColor(&D2dTheme::BORDER_HAIRLINE);
                    rt.DrawLine(
                        D2D_POINT_2F { x: sb_w - 0.5, y: 0.0 },
                        D2D_POINT_2F { x: sb_w - 0.5, y: h as f32 },
                        br,
                        1.0,
                        None,
                    );

                    if let Some(ref fmt) = self.fmt_heading {
                        draw_d2d_txt(
                            rt,
                            br,
                            "Cài đặt",
                            fmt,
                            frect(16.0, 12.0, sb_w - 12.0, 34.0),
                            D2dTheme::TEXT_PRIMARY,
                        );
                    }
                    if let Some(ref fmt) = self.fmt_nav_sub {
                        draw_d2d_txt(
                            rt,
                            br,
                            "RustHub · Phân loại khoa học",
                            fmt,
                            frect(16.0, 33.0, sb_w - 10.0, 48.0),
                            D2dTheme::TEXT_MUTED,
                        );
                    }

                    for (i, meta) in SETTINGS_CATEGORIES.iter().enumerate() {
                        let nr = r2f(self.nav_rects[i]);
                        let active = self.active_cat == i;
                        let hov = self.hover == Some(SettingsHoverTarget::Nav(i));
                        if active || hov {
                            br.SetColor(&if active {
                                D2dTheme::BG_SURFACE_HOVER
                            } else {
                                D2dTheme::BG_SURFACE
                            });
                            rt.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: nr,
                                    radiusX: 8.0,
                                    radiusY: 8.0,
                                },
                                br,
                            );
                        }
                        if active {
                            br.SetColor(&D2dTheme::DOT_WEB);
                            rt.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: frect(nr.left + 2.0, nr.top + 8.0, nr.left + 5.0, nr.bottom - 8.0),
                                    radiusX: 1.5,
                                    radiusY: 1.5,
                                },
                                br,
                            );
                        }
                        if let Some(ref fmt) = self.fmt_nav_title {
                            draw_d2d_txt(
                                rt,
                                br,
                                meta.title,
                                fmt,
                                frect(nr.left + 12.0, nr.top + 5.0, nr.right - 8.0, nr.top + 22.0),
                                if active {
                                    D2dTheme::TEXT_PRIMARY
                                } else {
                                    D2dTheme::TEXT_SECONDARY
                                },
                            );
                        }
                        if let Some(ref fmt) = self.fmt_nav_sub {
                            draw_d2d_txt(
                                rt,
                                br,
                                meta.short_sub,
                                fmt,
                                frect(nr.left + 12.0, nr.top + 22.0, nr.right - 8.0, nr.bottom - 4.0),
                                if active {
                                    D2dTheme::DOT_WEB
                                } else {
                                    D2dTheme::TEXT_MUTED
                                },
                            );
                        }
                    }

                    // Bottom left keyboard shortcut legend
                    if let Some(ref fmt) = self.fmt_nav_sub {
                        draw_d2d_txt(
                            rt,
                            br,
                            "←/→ Đổi mục · Space Bật/Tắt",
                            fmt,
                            frect(14.0, (h - 32) as f32, sb_w - 8.0, (h - 14) as f32),
                            D2dTheme::TEXT_MUTED,
                        );
                    }

                    // 2. Right Content Header (pinned)
                    let cat_meta = &SETTINGS_CATEGORIES[self.active_cat % SETTINGS_CATEGORIES.len()];
                    if let Some(ref fmt) = self.fmt_heading {
                        draw_d2d_txt(
                            rt,
                            br,
                            cat_meta.heading,
                            fmt,
                            frect(sb_w + 18.0, 10.0, (w - 18) as f32, 33.0),
                            D2dTheme::TEXT_PRIMARY,
                        );
                    }
                    if let Some(ref fmt) = self.fmt_sub {
                        draw_d2d_txt(
                            rt,
                            br,
                            cat_meta.desc,
                            fmt,
                            frect(sb_w + 18.0, 32.0, (w - 18) as f32, 49.0),
                            D2dTheme::TEXT_MUTED,
                        );
                    }
                    br.SetColor(&D2dTheme::BORDER_HAIRLINE);
                    rt.DrawLine(
                        D2D_POINT_2F { x: sb_w, y: self.viewport_top as f32 - 0.5 },
                        D2D_POINT_2F { x: w as f32, y: self.viewport_top as f32 - 0.5 },
                        br,
                        1.0,
                        None,
                    );

                    // 3. Scrollable Content Viewport
                    rt.PushAxisAlignedClip(
                        &frect(
                            sb_w,
                            self.viewport_top as f32,
                            w as f32,
                            self.viewport_bottom as f32,
                        ),
                        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    );

                    for (i, item) in self.items.iter().enumerate() {
                        let Some(&rect_i) = self.item_rects.get(i) else {
                            continue;
                        };
                        if rect_i.bottom < self.viewport_top - 4 || rect_i.top > self.viewport_bottom + 4 {
                            continue;
                        }
                        let rr = r2f(rect_i);
                        let is_row_hov = matches!(
                            self.hover,
                            Some(SettingsHoverTarget::Item(k)) | Some(SettingsHoverTarget::ItemSub(k, _)) if k == i
                        );
                        let is_foc = self.focused_item == Some(i);

                        match item {
                            SettingsItem::SectionHeader { title, accent } => {
                                if let Some(ref fmt) = self.fmt_section {
                                    draw_d2d_txt(
                                        rt,
                                        br,
                                        title,
                                        fmt,
                                        rr,
                                        if *accent {
                                            D2dTheme::DOT_WEB
                                        } else {
                                            D2dTheme::TEXT_SECONDARY
                                        },
                                    );
                                }
                            }
                            SettingsItem::InfoBanner { text } => {
                                br.SetColor(&D2dTheme::rgb(26, 26, 33));
                                rt.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: rr,
                                        radiusX: 7.0,
                                        radiusY: 7.0,
                                    },
                                    br,
                                );
                                if let Some(ref fmt) = self.fmt_note {
                                    draw_d2d_txt(
                                        rt,
                                        br,
                                        text,
                                        fmt,
                                        frect(rr.left + 10.0, rr.top + 5.0, rr.right - 10.0, rr.bottom - 4.0),
                                        D2dTheme::TEXT_MUTED,
                                    );
                                }
                            }
                            SettingsItem::Toggle {
                                key,
                                title,
                                subtitle,
                                dimmed,
                            } => {
                                draw_settings_card_bg(rt, br, rr, is_row_hov, is_foc);
                                let title_col = if *dimmed {
                                    D2dTheme::TEXT_SECONDARY
                                } else {
                                    D2dTheme::TEXT_PRIMARY
                                };
                                let sub_col = if *key == ToggleKey::WebAdblockEnabled && self.updating_filters {
                                    D2dTheme::DOT_WEB
                                } else if *dimmed {
                                    D2dTheme::TEXT_MUTED
                                } else {
                                    D2dTheme::TEXT_SECONDARY
                                };
                                if let Some(ref fmt) = self.fmt_title {
                                    draw_d2d_txt(
                                        rt,
                                        br,
                                        title,
                                        fmt,
                                        frect(rr.left + 13.0, rr.top + 6.0, rr.right - 68.0, rr.top + 25.0),
                                        title_col,
                                    );
                                }
                                if let Some(ref fmt) = self.fmt_sub {
                                    draw_d2d_txt(
                                        rt,
                                        br,
                                        subtitle,
                                        fmt,
                                        frect(rr.left + 13.0, rr.top + 26.0, rr.right - 68.0, rr.bottom - 5.0),
                                        sub_col,
                                    );
                                }
                                draw_toggle_pill(rt, br, rr, self.get_toggle(*key), *dimmed);
                            }
                            SettingsItem::Cycle {
                                title,
                                subtitle,
                                pill_label,
                                pill_accent,
                                extra_btn,
                                dimmed,
                                ..
                            } => {
                                draw_settings_card_bg(rt, br, rr, is_row_hov, is_foc);
                                let s0 = self.item_sub0_rects[i];
                                let s1 = self.item_sub1_rects[i];
                                let two_tier = extra_btn.is_some();
                                let text_right = if two_tier {
                                    rr.right - 13.0
                                } else {
                                    s1.left as f32 - 10.0
                                };
                                let sub_bottom = if two_tier { rr.top + 46.0 } else { rr.bottom - 5.0 };
                                if let Some(ref fmt) = self.fmt_title {
                                    draw_d2d_txt(
                                        rt,
                                        br,
                                        title,
                                        fmt,
                                        frect(rr.left + 13.0, rr.top + 7.0, text_right, rr.top + 26.0),
                                        if *dimmed {
                                            D2dTheme::TEXT_SECONDARY
                                        } else {
                                            D2dTheme::TEXT_PRIMARY
                                        },
                                    );
                                }
                                if let Some(ref fmt) = self.fmt_sub {
                                    draw_d2d_txt(
                                        rt,
                                        br,
                                        subtitle,
                                        fmt,
                                        frect(rr.left + 13.0, rr.top + 27.0, text_right, sub_bottom),
                                        if *dimmed {
                                            D2dTheme::TEXT_MUTED
                                        } else {
                                            D2dTheme::TEXT_SECONDARY
                                        },
                                    );
                                }
                                if let Some(ref fmt) = self.fmt_btn {
                                    if let Some((_, lbl)) = extra_btn {
                                        let hov0 = self.hover == Some(SettingsHoverTarget::ItemSub(i, 0));
                                        let foc0 = is_foc && self.focused_sub == Some(0);
                                        draw_small_pill(rt, br, fmt, r2f(s0), lbl, false, hov0, false, foc0);
                                    }
                                    let hov1 = self.hover == Some(SettingsHoverTarget::ItemSub(i, 1));
                                    let foc1 = is_foc && self.focused_sub == Some(1);
                                    draw_small_pill(
                                        rt,
                                        br,
                                        fmt,
                                        r2f(s1),
                                        pill_label,
                                        *pill_accent && !*dimmed,
                                        hov1,
                                        false,
                                        foc1,
                                    );
                                }
                            }
                            SettingsItem::ActionRow {
                                title,
                                subtitle,
                                buttons,
                            } => {
                                draw_settings_card_bg(rt, br, rr, is_row_hov, is_foc);
                                let s0 = self.item_sub0_rects[i];
                                let s1 = self.item_sub1_rects[i];
                                let text_right = rr.right - 13.0;
                                if let Some(ref fmt) = self.fmt_title {
                                    draw_d2d_txt(
                                        rt,
                                        br,
                                        title,
                                        fmt,
                                        frect(rr.left + 13.0, rr.top + 7.0, text_right, rr.top + 26.0),
                                        D2dTheme::TEXT_PRIMARY,
                                    );
                                }
                                if let Some(ref fmt) = self.fmt_sub {
                                    draw_d2d_txt(
                                        rt,
                                        br,
                                        subtitle,
                                        fmt,
                                        frect(rr.left + 13.0, rr.top + 27.0, text_right, rr.top + 46.0),
                                        D2dTheme::TEXT_SECONDARY,
                                    );
                                }
                                if let Some(ref fmt) = self.fmt_btn {
                                    if let Some((_, lbl, prim)) = buttons.first() {
                                        let h0 = self.hover == Some(SettingsHoverTarget::ItemSub(i, 0));
                                        let foc0 = is_foc && self.focused_sub == Some(0);
                                        draw_small_pill(rt, br, fmt, r2f(s0), lbl, *prim, h0, *prim, foc0);
                                    }
                                    if let Some((_, lbl, prim)) = buttons.get(1) {
                                        let h1 = self.hover == Some(SettingsHoverTarget::ItemSub(i, 1));
                                        let foc1 = is_foc && self.focused_sub == Some(1);
                                        draw_small_pill(rt, br, fmt, r2f(s1), lbl, *prim, h1, *prim, foc1);
                                    }
                                }
                            }
                            SettingsItem::AppSleepRow {
                                name,
                                is_web,
                                exempt,
                                after_idle,
                                minutes,
                                dimmed,
                                ..
                            } => {
                                draw_settings_card_bg(rt, br, rr, is_row_hov, is_foc);
                                let tm_r = self.item_sub0_rects[i];
                                let ex_r = self.item_sub1_rects[i];
                                let text_right = tm_r.left as f32 - 8.0;

                                // Left badge: WebView2 vs Native
                                let tag_r = frect(rr.left + 10.0, rr.top + 12.0, rr.left + 64.0, rr.top + 32.0);
                                br.SetColor(&if *is_web {
                                    D2dTheme::rgb(28, 40, 56)
                                } else {
                                    D2dTheme::rgb(30, 44, 36)
                                });
                                rt.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: tag_r,
                                        radiusX: 5.0,
                                        radiusY: 5.0,
                                    },
                                    br,
                                );
                                if let Some(ref fmt) = self.fmt_badge {
                                    draw_d2d_txt(
                                        rt,
                                        br,
                                        if *is_web { "WebView2" } else { "Native" },
                                        fmt,
                                        tag_r,
                                        if *is_web {
                                            D2dTheme::DOT_WEB
                                        } else {
                                            D2dTheme::DOT_LIVE
                                        },
                                    );
                                }

                                if let Some(ref fmt) = self.fmt_title {
                                    draw_d2d_txt(
                                        rt,
                                        br,
                                        name,
                                        fmt,
                                        frect(tag_r.right + 9.0, rr.top + 4.0, text_right, rr.top + 22.0),
                                        if *dimmed {
                                            D2dTheme::TEXT_SECONDARY
                                        } else {
                                            D2dTheme::TEXT_PRIMARY
                                        },
                                    );
                                }
                                let eff_mins = if *minutes == 0 { self.sleep_default_minutes } else { *minutes };
                                let sub_line = if *exempt {
                                    "Ngoại lệ — Luôn giữ thức".to_string()
                                } else if *dimmed {
                                    "Auto-Sleep toàn cục đang tắt".to_string()
                                } else if *after_idle {
                                    format!("Ngủ ép sau {} phút (kể cả media)", eff_mins)
                                } else if *minutes == 0 {
                                    format!("Theo mặc định ({} phút)", self.sleep_default_minutes)
                                } else {
                                    format!("Ngủ riêng sau {} phút", minutes)
                                };
                                if let Some(ref fmt) = self.fmt_sub {
                                    draw_d2d_txt(
                                        rt,
                                        br,
                                        &sub_line,
                                        fmt,
                                        frect(tag_r.right + 9.0, rr.top + 22.0, text_right, rr.bottom - 4.0),
                                        if *exempt {
                                            D2dTheme::DOT_LIVE
                                        } else {
                                            D2dTheme::TEXT_MUTED
                                        },
                                    );
                                }

                                if let Some(ref fmt) = self.fmt_btn {
                                    let tm_lbl = if *exempt {
                                        "—".to_string()
                                    } else if *minutes == 0 {
                                        format!("Mặc định ({}p)", self.sleep_default_minutes)
                                    } else {
                                        format!("{} phút", minutes)
                                    };
                                    let hov_tm =
                                        !*exempt && self.hover == Some(SettingsHoverTarget::ItemSub(i, 0));
                                    let foc_tm = !*exempt && is_foc && self.focused_sub == Some(0);
                                    draw_small_pill(
                                        rt,
                                        br,
                                        fmt,
                                        r2f(tm_r),
                                        &tm_lbl,
                                        !*exempt && *minutes > 0 && !*dimmed,
                                        hov_tm,
                                        false,
                                        foc_tm,
                                    );

                                    let hov_ex = self.hover == Some(SettingsHoverTarget::ItemSub(i, 1));
                                    let foc_ex = is_foc && self.focused_sub == Some(1);
                                    draw_exempt_pill(rt, br, fmt, r2f(ex_r), *exempt, hov_ex, foc_ex);
                                }
                            }
                            SettingsItem::WhitelistRow { host, .. } => {
                                draw_settings_card_bg(rt, br, rr, is_row_hov, is_foc);
                                let rm_r = self.item_sub0_rects[i];
                                if let Some(ref fmt) = self.fmt_title {
                                    draw_d2d_txt(
                                        rt,
                                        br,
                                        host,
                                        fmt,
                                        frect(rr.left + 12.0, rr.top, rm_r.left as f32 - 8.0, rr.bottom),
                                        D2dTheme::TEXT_PRIMARY,
                                    );
                                }
                                if let Some(ref fmt) = self.fmt_btn {
                                    let hov_rm = self.hover == Some(SettingsHoverTarget::ItemSub(i, 0));
                                    draw_small_pill(rt, br, fmt, r2f(rm_r), "Bật lại", true, hov_rm, false, is_foc);
                                }
                            }
                        }
                    }

                    // Slim overlay scrollbar
                    if self.max_scroll > 0 {
                        let vp_t = self.viewport_top as f32 + 2.0;
                        let vp_h = (self.viewport_bottom - self.viewport_top) as f32 - 4.0;
                        let total_h = vp_h + self.max_scroll as f32;
                        let thumb_h = ((vp_h / total_h) * vp_h).clamp(28.0, vp_h);
                        let thumb_y =
                            vp_t + ((self.scroll_y as f32) / (self.max_scroll as f32)) * (vp_h - thumb_h);
                        br.SetColor(&D2dTheme::rgb(82, 82, 96));
                        rt.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: frect((w - 8) as f32, thumb_y, (w - 4) as f32, thumb_y + thumb_h),
                                radiusX: 2.0,
                                radiusY: 2.0,
                            },
                            br,
                        );
                    }

                    rt.PopAxisAlignedClip();

                    // 4. Pinned Footer Bar
                    br.SetColor(&D2dTheme::BORDER_HAIRLINE);
                    rt.DrawLine(
                        D2D_POINT_2F { x: sb_w, y: self.viewport_bottom as f32 + 0.5 },
                        D2D_POINT_2F { x: w as f32, y: self.viewport_bottom as f32 + 0.5 },
                        br,
                        1.0,
                        None,
                    );

                    if let Some(ref fmt) = self.fmt_sub {
                        let hint = if !self.footer_hint.is_empty() {
                            self.footer_hint.as_str()
                        } else if self.updating_filters {
                            self.adblock_status.as_str()
                        } else {
                            "Mọi thay đổi có hiệu lực ngay khi bấm 'Lưu cài đặt'."
                        };
                        draw_d2d_txt(
                            rt,
                            br,
                            hint,
                            fmt,
                            frect(
                                sb_w + 18.0,
                                (self.viewport_bottom + 2) as f32,
                                self.btn_save.left as f32 - 12.0,
                                (h - 4) as f32,
                            ),
                            if !self.footer_hint.is_empty() || self.updating_filters {
                                D2dTheme::DOT_WEB
                            } else {
                                D2dTheme::TEXT_MUTED
                            },
                        );
                    }

                    if let Some(ref fmt) = self.fmt_btn {
                        // Save (primary)
                        let sr = r2f(self.btn_save);
                        br.SetColor(&if self.hover == Some(SettingsHoverTarget::FooterSave) {
                            D2dTheme::PRIMARY_BG_HOVER
                        } else {
                            D2dTheme::PRIMARY_BG
                        });
                        rt.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: sr,
                                radiusX: 7.0,
                                radiusY: 7.0,
                            },
                            br,
                        );
                        draw_d2d_txt(rt, br, "Lưu cài đặt", fmt, sr, D2dTheme::PRIMARY_FG);

                        // Cancel (ghost)
                        let cr_f = r2f(self.btn_cancel);
                        br.SetColor(&if self.hover == Some(SettingsHoverTarget::FooterCancel) {
                            D2dTheme::BG_SURFACE_HOVER
                        } else {
                            D2dTheme::BG_SURFACE
                        });
                        rt.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: cr_f,
                                radiusX: 7.0,
                                radiusY: 7.0,
                            },
                            br,
                        );
                        br.SetColor(&D2dTheme::BORDER_HAIRLINE);
                        rt.DrawRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: cr_f,
                                radiusX: 7.0,
                                radiusY: 7.0,
                            },
                            br,
                            1.0,
                            None,
                        );
                        draw_d2d_txt(rt, br, "Hủy", fmt, cr_f, D2dTheme::TEXT_PRIMARY);
                    }

                    let _ = rt.EndDraw(None, None);
                    let _ = BitBlt(hdc, 0, 0, phys_w, phys_h, self.mem_dc, 0, 0, SRCCOPY);
                }
            }

            let _ = EndPaint(self.hwnd, &ps);
        }
    }
}

unsafe fn draw_settings_card_bg(
    rt: &ID2D1DCRenderTarget,
    br: &ID2D1SolidColorBrush,
    rr: D2D_RECT_F,
    hov: bool,
    foc: bool,
) {
    br.SetColor(&if hov || foc {
        D2dTheme::BG_SURFACE_HOVER
    } else {
        D2dTheme::BG_SURFACE
    });
    rt.FillRoundedRectangle(
        &D2D1_ROUNDED_RECT {
            rect: rr,
            radiusX: 8.5,
            radiusY: 8.5,
        },
        br,
    );
    br.SetColor(&if foc {
        D2dTheme::DOT_WEB
    } else if hov {
        D2dTheme::BORDER_HOVER
    } else {
        D2dTheme::BORDER_HAIRLINE
    });
    rt.DrawRoundedRectangle(
        &D2D1_ROUNDED_RECT {
            rect: rr,
            radiusX: 8.5,
            radiusY: 8.5,
        },
        br,
        if foc { 1.4 } else { 1.0 },
        None,
    );
}

unsafe fn draw_toggle_pill(
    rt: &ID2D1DCRenderTarget,
    br: &ID2D1SolidColorBrush,
    rr: D2D_RECT_F,
    on: bool,
    dimmed: bool,
) {
    let sw_w = 42.0;
    let sw_h = 22.0;
    let sw_l = rr.right - 13.0 - sw_w;
    let sw_t = rr.top + (rr.bottom - rr.top - sw_h) * 0.5;
    let sw_r = frect(sw_l, sw_t, sw_l + sw_w, sw_t + sw_h);
    br.SetColor(&if on {
        if dimmed {
            D2dTheme::rgb(52, 86, 68)
        } else {
            D2dTheme::DOT_LIVE
        }
    } else {
        D2dTheme::rgb(56, 56, 66)
    });
    rt.FillRoundedRectangle(
        &D2D1_ROUNDED_RECT {
            rect: sw_r,
            radiusX: 11.0,
            radiusY: 11.0,
        },
        br,
    );
    let thumb_x = if on { sw_r.right - 11.0 } else { sw_r.left + 11.0 };
    let thumb_y = sw_r.top + 11.0;
    br.SetColor(&if on {
        D2dTheme::PRIMARY_BG_HOVER
    } else {
        D2dTheme::TEXT_PRIMARY
    });
    rt.FillEllipse(
        &D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: thumb_x, y: thumb_y },
            radiusX: 7.8,
            radiusY: 7.8,
        },
        br,
    );
}

unsafe fn draw_small_pill(
    rt: &ID2D1DCRenderTarget,
    br: &ID2D1SolidColorBrush,
    fmt: &IDWriteTextFormat,
    pr: D2D_RECT_F,
    label: &str,
    accent: bool,
    hovered: bool,
    solid_primary: bool,
    focused: bool,
) {
    let fill = if solid_primary {
        if hovered {
            D2dTheme::PRIMARY_BG_HOVER
        } else {
            D2dTheme::PRIMARY_BG
        }
    } else if accent {
        if hovered {
            D2dTheme::rgb(38, 62, 88)
        } else {
            D2dTheme::rgb(30, 48, 68)
        }
    } else if hovered {
        D2dTheme::rgb(52, 52, 62)
    } else {
        D2dTheme::rgb(40, 40, 48)
    };
    br.SetColor(&fill);
    rt.FillRoundedRectangle(
        &D2D1_ROUNDED_RECT {
            rect: pr,
            radiusX: 6.5,
            radiusY: 6.5,
        },
        br,
    );
    if !solid_primary || focused {
        br.SetColor(&if focused {
            D2dTheme::DOT_WEB
        } else if accent || hovered {
            D2dTheme::DOT_WEB
        } else {
            D2dTheme::BORDER_HOVER
        });
        rt.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: pr,
                radiusX: 6.5,
                radiusY: 6.5,
            },
            br,
            if focused { 1.6 } else { 1.0 },
            None,
        );
    }
    let fg = if solid_primary {
        D2dTheme::PRIMARY_FG
    } else if accent {
        D2dTheme::DOT_WEB
    } else {
        D2dTheme::TEXT_PRIMARY
    };
    draw_d2d_txt(rt, br, label, fmt, pr, fg);
}

unsafe fn draw_exempt_pill(
    rt: &ID2D1DCRenderTarget,
    br: &ID2D1SolidColorBrush,
    fmt: &IDWriteTextFormat,
    pr: D2D_RECT_F,
    exempt: bool,
    hovered: bool,
    focused: bool,
) {
    let fill = if exempt {
        if hovered {
            D2dTheme::rgb(42, 82, 58)
        } else {
            D2dTheme::rgb(32, 66, 46)
        }
    } else if hovered {
        D2dTheme::rgb(52, 52, 62)
    } else {
        D2dTheme::rgb(38, 38, 46)
    };
    br.SetColor(&fill);
    rt.FillRoundedRectangle(
        &D2D1_ROUNDED_RECT {
            rect: pr,
            radiusX: 6.5,
            radiusY: 6.5,
        },
        br,
    );
    br.SetColor(&if focused {
        D2dTheme::DOT_WEB
    } else if exempt {
        D2dTheme::DOT_LIVE
    } else if hovered {
        D2dTheme::BORDER_HOVER
    } else {
        D2dTheme::BORDER_HAIRLINE
    });
    rt.DrawRoundedRectangle(
        &D2D1_ROUNDED_RECT {
            rect: pr,
            radiusX: 6.5,
            radiusY: 6.5,
        },
        br,
        if focused { 1.6 } else { 1.0 },
        None,
    );
    draw_d2d_txt(
        rt,
        br,
        if exempt { "✓ Không ngủ" } else { "Tự ngủ" },
        fmt,
        pr,
        if exempt {
            D2dTheme::DOT_LIVE
        } else {
            D2dTheme::TEXT_SECONDARY
        },
    );
}

impl Drop for SettingsD2dState {
    fn drop(&mut self) {
        self.release_backbuffer();
    }
}

unsafe fn make_dlg_fmt(
    dwrite: &IDWriteFactory,
    weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
    size: f32,
    center: bool,
    wrap: bool,
) -> Option<IDWriteTextFormat> {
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
    Some(fmt)
}

unsafe fn draw_d2d_txt(
    rt: &ID2D1DCRenderTarget,
    br: &ID2D1SolidColorBrush,
    text: &str,
    fmt: &IDWriteTextFormat,
    rect: D2D_RECT_F,
    col: D2D1_COLOR_F,
) {
    let w: Vec<u16> = text.encode_utf16().collect();
    br.SetColor(&col);
    rt.DrawText(
        &w,
        fmt,
        &rect,
        br,
        D2D1_DRAW_TEXT_OPTIONS_CLIP,
        DWRITE_MEASURING_MODE_NATURAL,
    );
}

static SETTINGS_CLS_ONCE: std::sync::Once = std::sync::Once::new();
const SETTINGS_CLS: &str = "RustHubSettingsD2dV7";

pub fn show_settings_dialog(owner: HWND, cfg: &mut HubConfig) -> SettingsDialogResult {
    unsafe {
        let Ok(hinst) = GetModuleHandleW(PCWSTR::null()) else {
            return SettingsDialogResult::default();
        };
        let cls_w = to_wide(SETTINGS_CLS);
        SETTINGS_CLS_ONCE.call_once(|| {
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(settings_d2d_wnd_proc),
                hInstance: hinst.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                hbrBackground: CreateSolidBrush(COLORREF(BG_DARK_BGR)),
                lpszClassName: PCWSTR(cls_w.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassExW(&wc);
        });

        let dpi = window_dpi(owner);
        let scale = dpi / 96.0;
        let style = WS_POPUP | WS_CAPTION | WS_SYSMENU;
        let ex_style = WS_EX_DLGMODALFRAME;
        let wa = monitor_work_area_for_window(owner);
        let max_win_h = (wa.bottom - wa.top - 24).max(400);
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: (728.0 * scale).round() as i32,
            bottom: (590.0 * scale).round() as i32,
        };
        adjust_window_rect_for_dpi(&mut rc, style, ex_style, dpi as u32);
        let w = (rc.right - rc.left).min((wa.right - wa.left - 24).max(540));
        let h = (rc.bottom - rc.top).min(max_win_h);
        let mut pr = RECT::default();
        let _ = GetWindowRect(owner, &mut pr);
        let x = (pr.left + ((pr.right - pr.left) - w) / 2)
            .clamp(wa.left + 8, (wa.right - w - 8).max(wa.left + 8));
        let y = (pr.top + ((pr.bottom - pr.top) - h) / 2)
            .clamp(wa.top + 8, (wa.bottom - h - 8).max(wa.top + 8));

        let title_w = to_wide("Cài đặt RustHub");
        let Ok(dlg) = CreateWindowExW(
            ex_style,
            PCWSTR(cls_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            style,
            x,
            y,
            w,
            h,
            owner,
            None,
            hinst,
            None,
        ) else {
            return SettingsDialogResult::default();
        };

        apply_dwm_dark_chrome(dlg, DWMWCP_ROUND, Some(0x003E_3636));

        let yt_codec_idx = YT_CODEC_MODES
            .iter()
            .position(|&m| m.eq_ignore_ascii_case(&cfg.yt_codec_mode))
            .unwrap_or(0);
        let app_lang_idx = APP_LANG_MODES
            .iter()
            .position(|&m| m.eq_ignore_ascii_case(&cfg.app_language))
            .unwrap_or(0);
        let app_sleep_rows: Vec<AppSleepEditRow> = cfg
            .apps
            .iter()
            .map(|a| {
                let exempt = a.is_sleep_exempt();
                let prev_pol = if exempt {
                    "WhenSilent".to_string()
                } else {
                    a.sleep_policy.clone()
                };
                AppSleepEditRow {
                    id: a.id.clone(),
                    name: a.name.clone(),
                    is_web: a.is_web_app(),
                    exempt,
                    minutes: a.sleep_after_minutes.clamp(0, 180),
                    prev_non_never_policy: prev_pol,
                }
            })
            .collect();
        let custom_cosmetic_count: usize = cfg.adblock_custom_cosmetic.values().map(|v| v.len()).sum();

        let st = Box::new(RefCell::new(SettingsD2dState {
            hwnd: dlg,
            owner,
            active_cat: 0,
            close_to_tray: cfg.close_to_tray,
            close_children_on_quit: cfg.close_children_on_quit,
            auto_mute_other_audio: cfg.auto_mute_other_audio,
            sleep_enabled: cfg.sleep_enabled,
            sleep_never_with_media: cfg.sleep_never_with_media,
            sleep_when_hub_hidden: cfg.sleep_when_hub_hidden,
            sleep_default_minutes: cfg.sleep_default_minutes.clamp(1, 180),
            cap_background_cpu: cfg.cap_background_cpu,
            share_child_webview2_data: cfg.share_child_webview2_data,
            web_adblock_enabled: cfg.web_adblock_enabled,
            web_sponsorblock_enabled: cfg.web_sponsorblock_enabled,
            web_optimize_media: cfg.web_optimize_media,
            web_auto_hd_video: cfg.web_auto_hd_video,
            messenger_desktop_layout: cfg.messenger_desktop_layout,
            messenger_pinned_chats: cfg.messenger_pinned_chats,
            messenger_block_typing: cfg.messenger_block_typing,
            messenger_hide_avatars: cfg.messenger_hide_avatars,
            messenger_redact_mode: cfg.messenger_redact_mode,
            messenger_spellcheck: cfg.messenger_spellcheck,
            yt_codec_idx,
            app_lang_idx,
            app_sleep_rows,
            whitelisted_hosts: cfg.adblock_whitelisted_hosts.clone(),
            custom_rules_count: cfg.adblock_custom_rules.len(),
            custom_lists_count: cfg.adblock_custom_lists.len(),
            custom_cosmetic_count,
            adblock_status: adblock::format_status_line(),
            footer_hint: String::new(),
            updating_filters: false,
            filters_updated: false,
            open_custom_adblock_filters: false,
            adblock_rx: None,
            items: Vec::new(),
            item_rects: Vec::new(),
            item_sub0_rects: Vec::new(),
            item_sub1_rects: Vec::new(),
            nav_rects: [RECT::default(); 5],
            hover: None,
            focused_item: None,
            focused_sub: None,
            tracking_mouse: false,
            done: false,
            accepted: false,
            scroll_y: 0,
            wheel_rem: 0,
            max_scroll: 0,
            sidebar_w: 186,
            viewport_top: 56,
            viewport_bottom: 536,
            btn_save: RECT::default(),
            btn_cancel: RECT::default(),
            rt: None,
            brush: None,
            fmt_heading: None,
            fmt_nav_title: None,
            fmt_nav_sub: None,
            fmt_section: None,
            fmt_title: None,
            fmt_sub: None,
            fmt_note: None,
            fmt_btn: None,
            fmt_badge: None,
            mem_dc: HDC::default(),
            mem_bmp: HBITMAP::default(),
            old_bmp: HGDIOBJ::default(),
            bmp_w: 0,
            bmp_h: 0,
            dpi_scale: scale,
        }));
        let ptr = Box::into_raw(st);
        SetWindowLongPtrW(dlg, GWLP_USERDATA, ptr as isize);

        let _ = EnableWindow(owner, false);
        let _ = ShowWindow(dlg, SW_SHOW);
        let _ = SetForegroundWindow(dlg);
        let _ = SetFocus(dlg);

        let mut msg = MSG::default();
        let mut quit_code: Option<i32> = None;
        while !(*ptr).borrow().done {
            let gm = GetMessageW(&mut msg, None, 0, 0).0;
            if gm == 0 {
                quit_code = Some(msg.wParam.0 as i32);
                break;
            } else if gm < 0 {
                break;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if let Some(code) = quit_code {
            PostQuitMessage(code);
        }

        let _ = EnableWindow(owner, true);
        SetWindowLongPtrW(dlg, GWLP_USERDATA, 0);
        let _ = DestroyWindow(dlg);
        if quit_code.is_none() {
            let _ = SetForegroundWindow(owner);
        }
        let state = Box::from_raw(ptr).into_inner();

        let accepted = quit_code.is_none() && state.accepted;
        let filters_updated = quit_code.is_none() && state.filters_updated;
        let open_custom_adblock_filters = quit_code.is_none() && state.open_custom_adblock_filters;

        if accepted {
            cfg.close_to_tray = state.close_to_tray;
            cfg.close_children_on_quit = state.close_children_on_quit;
            cfg.auto_mute_other_audio = state.auto_mute_other_audio;
            cfg.sleep_enabled = state.sleep_enabled;
            cfg.sleep_never_with_media = state.sleep_never_with_media;
            cfg.sleep_when_hub_hidden = state.sleep_when_hub_hidden;
            cfg.sleep_default_minutes = state.sleep_default_minutes.clamp(1, 180);
            cfg.cap_background_cpu = state.cap_background_cpu;
            cfg.share_child_webview2_data = state.share_child_webview2_data;
            cfg.web_adblock_enabled = state.web_adblock_enabled;
            cfg.web_sponsorblock_enabled = state.web_sponsorblock_enabled;
            cfg.web_optimize_media = state.web_optimize_media;
            cfg.web_auto_hd_video = state.web_auto_hd_video;
            cfg.messenger_desktop_layout = state.messenger_desktop_layout;
            cfg.messenger_pinned_chats = state.messenger_pinned_chats;
            cfg.messenger_block_typing = state.messenger_block_typing;
            cfg.messenger_hide_avatars = state.messenger_hide_avatars;
            cfg.messenger_redact_mode = state.messenger_redact_mode;
            cfg.messenger_spellcheck = state.messenger_spellcheck;
            cfg.yt_codec_mode =
                YT_CODEC_MODES[state.yt_codec_idx % YT_CODEC_MODES.len()].to_string();
            cfg.app_language =
                APP_LANG_MODES[state.app_lang_idx % APP_LANG_MODES.len()].to_string();
            cfg.adblock_whitelisted_hosts = state.whitelisted_hosts.clone();
            for row in &state.app_sleep_rows {
                if let Some(a) = cfg.apps.iter_mut().find(|x| x.id == row.id) {
                    a.sleep_policy = if row.exempt {
                        "Never".to_string()
                    } else if row.prev_non_never_policy.is_empty()
                        || row.prev_non_never_policy.eq_ignore_ascii_case("Never")
                    {
                        "WhenSilent".to_string()
                    } else {
                        row.prev_non_never_policy.clone()
                    };
                    a.sleep_after_minutes = row.minutes.clamp(0, 180);
                }
            }
            SettingsDialogResult {
                saved: true,
                filters_updated,
                open_custom_adblock_filters,
            }
        } else {
            SettingsDialogResult {
                saved: false,
                filters_updated,
                open_custom_adblock_filters: false,
            }
        }
    }
}

unsafe extern "system" fn settings_d2d_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
    if ptr == 0 {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let cell = &*(ptr as *const RefCell<SettingsD2dState>);
    match msg {
        WM_ERASEBKGND => return LRESULT(1),
        WM_DPICHANGED => {
            let suggested = &*(lparam.0 as *const RECT);
            let wa = monitor_work_area_for_rect(*suggested);
            let sw = (suggested.right - suggested.left).min((wa.right - wa.left - 24).max(540));
            let sh = (suggested.bottom - suggested.top).min((wa.bottom - wa.top - 24).max(400));
            let _ = SetWindowPos(
                hwnd,
                HWND::default(),
                suggested.left,
                suggested.top,
                sw,
                sh,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            if let Ok(mut st) = cell.try_borrow_mut() {
                let dpi = window_dpi(hwnd);
                st.dpi_scale = dpi / 96.0;
                if let Some(ref rt) = st.rt {
                    rt.SetDpi(dpi, dpi);
                }
                st.release_backbuffer();
            }
            let _ = InvalidateRect(hwnd, None, false);
            return LRESULT(0);
        }
        WM_PAINT => {
            if let Ok(mut st) = cell.try_borrow_mut() {
                st.paint();
            } else {
                let mut ps = PAINTSTRUCT::default();
                let _ = BeginPaint(hwnd, &mut ps);
                let _ = EndPaint(hwnd, &ps);
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let px = (lparam.0 & 0xFFFF) as i16 as i32;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            if let Ok(mut st) = cell.try_borrow_mut() {
                let scale = st.dpi_scale.max(1.0);
                let x = ((px as f32) / scale).round() as i32;
                let y = ((py as f32) / scale).round() as i32;
                if !st.tracking_mouse {
                    st.tracking_mouse = true;
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                }
                let next = st.hit_test(x, y);
                if next != st.hover {
                    st.hover = next;
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            return LRESULT(0);
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as i32;
            if let Ok(mut st) = cell.try_borrow_mut() {
                if st.max_scroll > 0 {
                    // Precision Touchpad / high-res wheel accumulator (never drops |delta| < 3!)
                    st.wheel_rem += delta;
                    let step = (st.wheel_rem * 40) / 120;
                    if step != 0 {
                        st.wheel_rem -= step * 3;
                        let next = (st.scroll_y - step).clamp(0, st.max_scroll);
                        if next == 0 || next == st.max_scroll {
                            st.wheel_rem = 0;
                        }
                        if next != st.scroll_y {
                            st.scroll_y = next;
                            st.recompute_layout_from_client();
                            let _ = InvalidateRect(hwnd, None, false);
                        }
                    }
                }
            }
            return LRESULT(0);
        }
        WM_MOUSELEAVE => {
            if let Ok(mut st) = cell.try_borrow_mut() {
                st.tracking_mouse = false;
                if st.hover.is_some() {
                    st.hover = None;
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => {
            let px = (lparam.0 & 0xFFFF) as i16 as i32;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            if let Ok(mut st) = cell.try_borrow_mut() {
                let scale = st.dpi_scale.max(1.0);
                let x = ((px as f32) / scale).round() as i32;
                let y = ((py as f32) / scale).round() as i32;
                match st.hit_test(x, y) {
                    Some(SettingsHoverTarget::Nav(i)) => {
                        st.switch_category(i);
                    }
                    Some(SettingsHoverTarget::Item(i)) => {
                        st.focused_item = Some(i);
                        st.focused_sub = None;
                        st.activate_item(i, None);
                        st.recompute_layout_from_client();
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                    Some(SettingsHoverTarget::ItemSub(i, sub)) => {
                        st.focused_item = Some(i);
                        st.focused_sub = Some(sub);
                        st.activate_item(i, Some(sub));
                        st.recompute_layout_from_client();
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                    Some(SettingsHoverTarget::FooterSave) => {
                        st.accepted = true;
                        st.done = true;
                    }
                    Some(SettingsHoverTarget::FooterCancel) => {
                        st.accepted = false;
                        st.done = true;
                    }
                    None => {}
                }
            }
            return LRESULT(0);
        }
        WM_ADBLOCK_UI => {
            if let Ok(mut st) = cell.try_borrow_mut() {
                st.drain_adblock_msgs();
            }
            return LRESULT(0);
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            if vk == VK_ESCAPE.0 {
                cell.borrow_mut().done = true;
                return LRESULT(0);
            } else if vk == VK_RETURN.0 {
                let mut st = cell.borrow_mut();
                st.accepted = true;
                st.done = true;
                return LRESULT(0);
            } else if vk == VK_LEFT.0 || vk == VK_RIGHT.0 {
                let mut st = cell.borrow_mut();
                let n = SETTINGS_CATEGORIES.len();
                let next = if vk == VK_LEFT.0 {
                    (st.active_cat + n - 1) % n
                } else {
                    (st.active_cat + 1) % n
                };
                st.switch_category(next);
                return LRESULT(0);
            } else if vk == VK_DOWN.0 || vk == VK_UP.0 || vk == VK_TAB.0 {
                let mut st = cell.borrow_mut();
                let stops = st.focus_stops();
                if !stops.is_empty() {
                    let reverse = vk == VK_UP.0
                        || (vk == VK_TAB.0 && (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0);
                    let cur_pos = st.focused_item.and_then(|fi| {
                        stops
                            .iter()
                            .position(|&(idx, sub)| idx == fi && sub == st.focused_sub)
                            .or_else(|| stops.iter().position(|&(idx, _)| idx == fi))
                    });
                    let (next_i, next_sub) = match cur_pos {
                        None => if reverse { stops[stops.len() - 1] } else { stops[0] },
                        Some(pos) => {
                            if reverse {
                                stops[(pos + stops.len() - 1) % stops.len()]
                            } else {
                                stops[(pos + 1) % stops.len()]
                            }
                        }
                    };
                    st.focused_item = Some(next_i);
                    st.focused_sub = next_sub;
                    if let Some(&r) = st.item_rects.get(next_i) {
                        if r.top < st.viewport_top {
                            st.scroll_y = (st.scroll_y - (st.viewport_top - r.top + 8)).clamp(0, st.max_scroll);
                            st.recompute_layout_from_client();
                        } else if r.bottom > st.viewport_bottom {
                            st.scroll_y = (st.scroll_y + (r.bottom - st.viewport_bottom + 8)).clamp(0, st.max_scroll);
                            st.recompute_layout_from_client();
                        }
                    }
                    let _ = InvalidateRect(hwnd, None, false);
                }
                return LRESULT(0);
            } else if vk == VK_SPACE.0 {
                let mut st = cell.borrow_mut();
                if let Some(i) = st.focused_item {
                    let sub = st.focused_sub;
                    st.activate_item(i, sub);
                    st.recompute_layout_from_client();
                    let _ = InvalidateRect(hwnd, None, false);
                }
                return LRESULT(0);
            } else if vk == VK_PRIOR.0 || vk == VK_NEXT.0 {
                let mut st = cell.borrow_mut();
                if st.max_scroll > 0 {
                    let step = ((st.viewport_bottom - st.viewport_top) / 2).max(60);
                    st.scroll_y = if vk == VK_PRIOR.0 {
                        (st.scroll_y - step).clamp(0, st.max_scroll)
                    } else {
                        (st.scroll_y + step).clamp(0, st.max_scroll)
                    };
                    st.recompute_layout_from_client();
                    let _ = InvalidateRect(hwnd, None, false);
                }
                return LRESULT(0);
            }
        }
        WM_CLOSE => {
            cell.borrow_mut().done = true;
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

// ============================================================================
// 2. Dark Owner-Drawn Win32 Form Dialogs (Add/Edit App, Attach, Custom GitHub)
// ============================================================================

struct ModalState {
    bg_brush: HBRUSH,
    input_brush: HBRUSH,
    font: HFONT,
    dpi_scale: f32,
    client_w_dip: i32,
    client_h_dip: i32,
    child_layouts: Vec<(HWND, i32, i32, i32, i32)>,
    done: bool,
    accepted: bool,
    primary_ids: Vec<u16>,
    toggle_states: Vec<(u16, bool)>,
    on_cmd: Option<Box<dyn FnMut(HWND, u16, &mut bool, &mut bool)>>,
}

const DM_GETDEFID_MSG: u32 = WM_USER; // 0x0400
const DC_HASDEFID_HI: usize = 0x534B;

fn sc_px(v: i32, scale: f32) -> i32 {
    ((v as f32) * scale).round() as i32
}

unsafe fn modal_scale(dlg: HWND) -> f32 {
    let ptr = GetWindowLongPtrW(dlg, GWLP_USERDATA);
    if ptr != 0 {
        let cell = &*(ptr as *const RefCell<ModalState>);
        if let Ok(st) = cell.try_borrow() {
            return st.dpi_scale;
        }
    }
    window_dpi_scale(dlg)
}

unsafe fn record_modal_child(parent: HWND, ctl: HWND, x: i32, y: i32, w: i32, h: i32) {
    if ctl.0.is_null() {
        return;
    }
    let ptr = GetWindowLongPtrW(parent, GWLP_USERDATA);
    if ptr != 0 {
        let cell = &*(ptr as *const RefCell<ModalState>);
        if let Ok(mut st) = cell.try_borrow_mut() {
            st.child_layouts.push((ctl, x, y, w, h));
        }
    }
}

unsafe fn focused_class_eq(hwnd: HWND, expected: &str) -> bool {
    if hwnd.0.is_null() {
        return false;
    }
    let mut buf = [0u16; 64];
    let n = GetClassNameW(hwnd, &mut buf);
    if n <= 0 {
        return false;
    }
    String::from_utf16_lossy(&buf[..n as usize]).eq_ignore_ascii_case(expected)
}

unsafe fn is_focused_combo_dropped() -> bool {
    let f = GetFocus();
    if f.0.is_null() {
        return false;
    }
    if focused_class_eq(f, "ComboBox") {
        return SendMessageW(f, CB_GETDROPPEDSTATE, WPARAM(0), LPARAM(0)).0 != 0;
    }
    false
}

static DLG_CLS_ONCE: std::sync::Once = std::sync::Once::new();
const DLG_CLS: &str = "RustHubDarkModalV6";

fn run_modal_dialog<FBuild, FCmd>(
    owner: HWND,
    title: &str,
    w: i32,
    h: i32,
    primary_ids: Vec<u16>,
    init_toggles: Vec<(u16, bool)>,
    build: FBuild,
    on_cmd: FCmd,
) -> (bool, Vec<(u16, bool)>)
where
    FBuild: FnOnce(HWND, HFONT),
    FCmd: FnMut(HWND, u16, &mut bool, &mut bool) + 'static,
{
    unsafe {
        let Ok(hinst) = GetModuleHandleW(PCWSTR::null()) else {
            return (false, init_toggles);
        };
        let cls_w = to_wide(DLG_CLS);
        DLG_CLS_ONCE.call_once(|| {
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(modal_wnd_proc),
                hInstance: hinst.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                hbrBackground: CreateSolidBrush(COLORREF(BG_DARK_BGR)),
                lpszClassName: PCWSTR(cls_w.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassExW(&wc);
        });

        let style = WS_POPUP | WS_CAPTION | WS_SYSMENU;
        let ex_style = WS_EX_DLGMODALFRAME;
        let dpi = window_dpi(owner);
        let raw_scale = dpi / 96.0;
        let wa = monitor_work_area_for_window(owner);
        let wa_w = (wa.right - wa.left - 32).max(360);
        let wa_h = (wa.bottom - wa.top - 48).max(240);
        let client_w_dip = (w - 16).max(320);
        let client_h_dip = (h - 34).max(160);
        // Scale to real monitor DPI while clamping proportionally if screen height is tight (e.g. 768p / 1080p@200%)
        let max_sx = (wa_w as f32) / (client_w_dip as f32);
        let max_sy = ((wa_h - 40).max(180) as f32) / (client_h_dip as f32);
        let scale = raw_scale.min(max_sx).min(max_sy).clamp(0.85, 2.5);

        let mut rc = RECT {
            left: 0,
            top: 0,
            right: sc_px(client_w_dip, scale),
            bottom: sc_px(client_h_dip, scale),
        };
        adjust_window_rect_for_dpi(&mut rc, style, ex_style, dpi as u32);
        let ow = rc.right - rc.left;
        let oh = rc.bottom - rc.top;
        let mut pr = RECT::default();
        let _ = GetWindowRect(owner, &mut pr);
        let x = (pr.left + ((pr.right - pr.left) - ow) / 2).clamp(wa.left + 8, (wa.right - ow - 8).max(wa.left + 8));
        let y = (pr.top + ((pr.bottom - pr.top) - oh) / 2).clamp(wa.top + 8, (wa.bottom - oh - 8).max(wa.top + 8));

        let title_w = to_wide(title);
        let Ok(dlg) = CreateWindowExW(
            ex_style,
            PCWSTR(cls_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            style,
            x,
            y,
            ow,
            oh,
            owner,
            None,
            hinst,
            None,
        ) else {
            return (false, init_toggles);
        };

        apply_dwm_dark_chrome(dlg, DWMWCP_ROUND, Some(0x003E_3636));

        let face = to_wide("Segoe UI");
        let font = CreateFontW(
            -sc_px(14, scale).max(11),
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            PCWSTR(face.as_ptr()),
        );
        let bg_brush = CreateSolidBrush(COLORREF(BG_DARK_BGR));
        let input_brush = CreateSolidBrush(COLORREF(BG_INPUT_BGR));

        let state = Box::new(RefCell::new(ModalState {
            bg_brush,
            input_brush,
            font,
            dpi_scale: scale,
            client_w_dip,
            client_h_dip,
            child_layouts: Vec::new(),
            done: false,
            accepted: false,
            primary_ids,
            toggle_states: init_toggles,
            on_cmd: Some(Box::new(on_cmd)),
        }));
        let state_ptr = Box::into_raw(state);
        SetWindowLongPtrW(dlg, GWLP_USERDATA, state_ptr as isize);

        build(dlg, font);

        let _ = EnableWindow(owner, false);
        let _ = ShowWindow(dlg, SW_SHOW);
        let _ = SetForegroundWindow(dlg);
        // Set initial keyboard focus to first WS_TABSTOP control so users can type/paste/navigate immediately
        if let Ok(first) = GetNextDlgTabItem(dlg, HWND::default(), false) {
            if !first.0.is_null() {
                let _ = SetFocus(first);
            }
        }

        let mut msg = MSG::default();
        let mut quit_code: Option<i32> = None;
        while !(*state_ptr).borrow().done {
            let gm = GetMessageW(&mut msg, None, 0, 0).0;
            if gm == 0 {
                quit_code = Some(msg.wParam.0 as i32);
                break;
            } else if gm < 0 {
                break;
            }
            let in_dlg = msg.hwnd == dlg || IsChild(dlg, msg.hwnd).as_bool();
            if in_dlg && msg.message == WM_KEYDOWN {
                let vk = msg.wParam.0 as u16;
                if vk == VK_ESCAPE.0 && !is_focused_combo_dropped() {
                    (*state_ptr).borrow_mut().done = true;
                    continue;
                }
                if vk == VK_RETURN.0 && !is_focused_combo_dropped() {
                    let foc = GetFocus();
                    // BS_OWNERDRAW buttons return only DLGC_BUTTON (not UNDEFPUSHBUTTON), so dispatch their exact ID directly!
                    if focused_class_eq(foc, "Button") {
                        let ctrl_id = GetDlgCtrlID(foc);
                        if ctrl_id > 0 {
                            let _ = SendMessageW(
                                dlg,
                                WM_COMMAND,
                                WPARAM(ctrl_id as usize),
                                LPARAM(foc.0 as isize),
                            );
                            continue;
                        }
                    } else if !focused_class_eq(foc, "ComboBox") {
                        let _ = SendMessageW(dlg, WM_COMMAND, WPARAM(1), LPARAM(0));
                        continue;
                    }
                }
            }
            if in_dlg && IsDialogMessageW(dlg, &msg).as_bool() {
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if let Some(code) = quit_code {
            PostQuitMessage(code);
        }

        let accepted = quit_code.is_none() && (*state_ptr).borrow().accepted;
        let final_toggles = (*state_ptr).borrow().toggle_states.clone();
        let _ = EnableWindow(owner, true);
        SetWindowLongPtrW(dlg, GWLP_USERDATA, 0);
        let _ = DestroyWindow(dlg);
        if quit_code.is_none() {
            let _ = SetForegroundWindow(owner);
        }

        let boxed = Box::from_raw(state_ptr);
        let st = boxed.into_inner();
        let _ = DeleteObject(st.bg_brush);
        let _ = DeleteObject(st.input_brush);
        let _ = DeleteObject(st.font);
        (accepted, final_toggles)
    }
}

unsafe extern "system" fn modal_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
    if ptr == 0 {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let cell = &*(ptr as *const RefCell<ModalState>);
    match msg {
        DM_GETDEFID_MSG => return LRESULT(((DC_HASDEFID_HI << 16) | 1) as isize),
        WM_ERASEBKGND => {
            let hdc = HDC(wparam.0 as *mut _);
            let mut cr = RECT::default();
            let _ = GetClientRect(hwnd, &mut cr);
            let _ = FillRect(hdc, &cr, cell.borrow().bg_brush);
            return LRESULT(1);
        }
        WM_CTLCOLORDLG | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let hdc = HDC(wparam.0 as *mut _);
            SetTextColor(hdc, COLORREF(FG_TEXT_BGR));
            SetBkColor(hdc, COLORREF(BG_DARK_BGR));
            return LRESULT(cell.borrow().bg_brush.0 as isize);
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            let hdc = HDC(wparam.0 as *mut _);
            SetTextColor(hdc, COLORREF(FG_TEXT_BGR));
            SetBkColor(hdc, COLORREF(BG_INPUT_BGR));
            return LRESULT(cell.borrow().input_brush.0 as isize);
        }
        WM_DRAWITEM => {
            let dis = &*(lparam.0 as *const DRAWITEMSTRUCT);
            let id = dis.CtlID as u16;
            let st = cell.borrow();
            let hdc = dis.hDC;
            let r = dis.rcItem;
            let _ = FillRect(hdc, &r, st.bg_brush);

            let has_focus = (dis.itemState.0 & 0x0010) != 0; // ODS_FOCUS
            let is_pressed = (dis.itemState.0 & 0x0001) != 0; // ODS_SELECTED
            let focus_border_bgr = 0x00FA_A560; // #60A5FA blue accent focus ring

            if let Some((_, on)) = st.toggle_states.iter().find(|&&(tid, _)| tid == id) {
                let sc = st.dpi_scale;
                // Sleek custom owner-drawn pill toggle row (text on left, pill switch on right -> ZERO overlap!)
                let bg = CreateSolidBrush(COLORREF(if is_pressed { 0x002E_2828 } else { BG_SURFACE_BGR }));
                let pen = CreatePen(
                    PS_SOLID,
                    if has_focus { 2 } else { 1 },
                    COLORREF(if has_focus { focus_border_bgr } else { BORDER_BGR }),
                );
                let old_b = SelectObject(hdc, bg);
                let old_p = SelectObject(hdc, pen);
                let rad = sc_px(10, sc);
                let _ = RoundRect(hdc, r.left, r.top, r.right, r.bottom, rad, rad);
                let _ = SelectObject(hdc, old_b);
                let _ = SelectObject(hdc, old_p);
                let _ = DeleteObject(bg);
                let _ = DeleteObject(pen);

                let txt = get_ctl_text(dis.hwndItem);
                let mut wtxt = to_wide(&txt);
                let mut tr = RECT {
                    left: r.left + sc_px(12, sc),
                    top: r.top,
                    right: r.right - sc_px(64, sc),
                    bottom: r.bottom,
                };
                let old_f = SelectObject(hdc, st.font);
                SetBkMode(hdc, TRANSPARENT);
                SetTextColor(hdc, COLORREF(FG_TEXT_BGR));
                let len = wtxt.len().saturating_sub(1);
                let _ = DrawTextW(hdc, &mut wtxt[..len], &mut tr, DT_VCENTER | DT_SINGLELINE);
                let _ = SelectObject(hdc, old_f);

                // Right pill switch (DPI-scaled 40x20)
                let sw_w = sc_px(40, sc);
                let sw_h = sc_px(20, sc);
                let sw_l = r.right - sc_px(52, sc);
                let sw_t = r.top + ((r.bottom - r.top) - sw_h) / 2;
                let sw_br = CreateSolidBrush(COLORREF(if *on { ACCENT_GREEN_BGR } else { 0x0042_3838 }));
                let sw_pen = CreatePen(PS_SOLID, 1, COLORREF(if *on { ACCENT_GREEN_BGR } else { 0x0042_3838 }));
                let ob2 = SelectObject(hdc, sw_br);
                let op2 = SelectObject(hdc, sw_pen);
                let _ = RoundRect(hdc, sw_l, sw_t, sw_l + sw_w, sw_t + sw_h, sw_h, sw_h);
                let _ = SelectObject(hdc, ob2);
                let _ = SelectObject(hdc, op2);
                let _ = DeleteObject(sw_br);
                let _ = DeleteObject(sw_pen);

                let pad_k = sc_px(3, sc).max(2);
                let knob_sz = (sw_h - pad_k * 2).max(8);
                let knob_l = if *on { sw_l + sw_w - pad_k - knob_sz } else { sw_l + pad_k };
                let k_br = CreateSolidBrush(COLORREF(0x00FF_FFFF));
                let k_pen = CreatePen(PS_SOLID, 1, COLORREF(0x00FF_FFFF));
                let ob3 = SelectObject(hdc, k_br);
                let op3 = SelectObject(hdc, k_pen);
                let _ = RoundRect(hdc, knob_l, sw_t + pad_k, knob_l + knob_sz, sw_t + pad_k + knob_sz, knob_sz, knob_sz);
                let _ = SelectObject(hdc, ob3);
                let _ = SelectObject(hdc, op3);
                let _ = DeleteObject(k_br);
                let _ = DeleteObject(k_pen);
                return LRESULT(1);
            }

            // Modern rounded dark / primary owner-drawn button with crisp Tab keyboard focus & pressed state
            let is_primary = st.primary_ids.contains(&id);
            let fill_col = if is_primary {
                if is_pressed { 0x00D8_D4D4 } else { PRIMARY_BG_BGR }
            } else if is_pressed {
                0x002E_2828
            } else {
                BG_SURFACE_BGR
            };
            let txt_col = if is_primary { PRIMARY_FG_BGR } else { FG_TEXT_BGR };
            let b_col = if has_focus {
                focus_border_bgr
            } else if is_primary {
                PRIMARY_BG_BGR
            } else {
                BORDER_BGR
            };

            let bg = CreateSolidBrush(COLORREF(fill_col));
            let pen = CreatePen(PS_SOLID, if has_focus { 2 } else { 1 }, COLORREF(b_col));
            let old_b = SelectObject(hdc, bg);
            let old_p = SelectObject(hdc, pen);
            let rad = sc_px(12, st.dpi_scale);
            let _ = RoundRect(hdc, r.left, r.top, r.right, r.bottom, rad, rad);
            let _ = SelectObject(hdc, old_b);
            let _ = SelectObject(hdc, old_p);
            let _ = DeleteObject(bg);
            let _ = DeleteObject(pen);

            let txt = get_ctl_text(dis.hwndItem);
            let mut wtxt = to_wide(&txt);
            let mut tr = r;
            let old_f = SelectObject(hdc, st.font);
            SetBkMode(hdc, TRANSPARENT);
            SetTextColor(hdc, COLORREF(txt_col));
            let len = wtxt.len().saturating_sub(1);
            let _ = DrawTextW(
                hdc,
                &mut wtxt[..len],
                &mut tr,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
            let _ = SelectObject(hdc, old_f);
            return LRESULT(1);
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as u16;
            let notify = ((wparam.0 >> 16) & 0xFFFF) as u16;
            let ctl_hwnd = HWND(lparam.0 as *mut _);
            // Double-clicking a ListBox row (e.g. "Gắn cửa sổ") triggers the primary confirm action (ID 1)
            let eff_id = if notify == (LBN_DBLCLK as u16) && focused_class_eq(ctl_hwnd, "ListBox") {
                1
            } else {
                id
            };
            // Toggle switches update cleanly inside borrow
            {
                let mut st = cell.borrow_mut();
                if let Some((_, val)) = st.toggle_states.iter_mut().find(|(tid, _)| *tid == eff_id) {
                    *val = !*val;
                    if let Ok(ctl) = GetDlgItem(hwnd, eff_id as i32) {
                        let _ = InvalidateRect(ctl, None, false);
                    }
                    return LRESULT(0);
                }
            }
            // Temporarily move `on_cmd` out BEFORE invoking so nested Win32 modal loops
            // (such as `GetOpenFileNameW` on "Chọn...") NEVER re-enter a borrowed `RefCell`!
            let mut cb = cell.borrow_mut().on_cmd.take();
            let (mut done, mut accepted) = (false, false);
            if let Some(ref mut f) = cb {
                f(hwnd, eff_id, &mut done, &mut accepted);
            }
            let mut st = cell.borrow_mut();
            st.on_cmd = cb;
            if done {
                st.done = true;
                st.accepted = accepted;
            }
            return LRESULT(0);
        }
        WM_ADBLOCK_UI => {
            // Async background task completion notification routed to `on_cmd` with synthetic ID `0xFFFE`
            let mut cb = cell.borrow_mut().on_cmd.take();
            let (mut done, mut accepted) = (false, false);
            if let Some(ref mut f) = cb {
                f(hwnd, 0xFFFE, &mut done, &mut accepted);
            }
            let mut st = cell.borrow_mut();
            st.on_cmd = cb;
            if done {
                st.done = true;
                st.accepted = accepted;
            }
            return LRESULT(0);
        }
        WM_DPICHANGED => {
            let new_dpi = (wparam.0 & 0xFFFF) as f32;
            let sug = &*(lparam.0 as *const RECT);
            if new_dpi > 0.0 {
                let (new_scale, nx, ny, ow, oh, new_font, old_font, layouts) = {
                    let mut st = cell.borrow_mut();
                    let raw_scale = (new_dpi / 96.0).max(0.5);
                    let wa = monitor_work_area_for_rect(*sug);
                    let wa_w = (wa.right - wa.left - 32).max(360);
                    let wa_h = (wa.bottom - wa.top - 48).max(240);
                    let max_sx = (wa_w as f32) / (st.client_w_dip as f32);
                    let max_sy = ((wa_h - 40).max(180) as f32) / (st.client_h_dip as f32);
                    let new_scale = raw_scale.min(max_sx).min(max_sy).clamp(0.85, 2.5);

                    let mut rc = RECT {
                        left: 0,
                        top: 0,
                        right: sc_px(st.client_w_dip, new_scale),
                        bottom: sc_px(st.client_h_dip, new_scale),
                    };
                    adjust_window_rect_for_dpi(
                        &mut rc,
                        WS_POPUP | WS_CAPTION | WS_SYSMENU,
                        WS_EX_DLGMODALFRAME,
                        new_dpi as u32,
                    );
                    let ow = rc.right - rc.left;
                    let oh = rc.bottom - rc.top;
                    let nx = sug.left.clamp(wa.left + 8, (wa.right - ow - 8).max(wa.left + 8));
                    let ny = sug.top.clamp(wa.top + 8, (wa.bottom - oh - 8).max(wa.top + 8));

                    let face = to_wide("Segoe UI");
                    let nf = CreateFontW(
                        -sc_px(14, new_scale).max(11),
                        0,
                        0,
                        0,
                        400,
                        0,
                        0,
                        0,
                        1,
                        0,
                        0,
                        5,
                        0,
                        PCWSTR(face.as_ptr()),
                    );
                    let old_f = st.font;
                    if !nf.0.is_null() {
                        st.font = nf;
                    }
                    st.dpi_scale = new_scale;
                    (
                        new_scale,
                        nx,
                        ny,
                        ow,
                        oh,
                        st.font,
                        if !nf.0.is_null() { old_f } else { HFONT::default() },
                        st.child_layouts.clone(),
                    )
                };
                let _ = SetWindowPos(
                    hwnd,
                    HWND::default(),
                    nx,
                    ny,
                    ow,
                    oh,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                for (ctl, x, y, w, h) in layouts {
                    if !ctl.0.is_null() {
                        let _ = SendMessageW(ctl, WM_SETFONT, WPARAM(new_font.0 as usize), LPARAM(0));
                        let _ = SetWindowPos(
                            ctl,
                            HWND::default(),
                            sc_px(x, new_scale),
                            sc_px(y, new_scale),
                            sc_px(w, new_scale),
                            sc_px(h, new_scale),
                            SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                    }
                }
                if !old_font.0.is_null() && old_font != new_font {
                    let _ = DeleteObject(old_font);
                }
                let _ = InvalidateRect(hwnd, None, true);
            }
            return LRESULT(0);
        }
        WM_CLOSE => {
            cell.borrow_mut().done = true;
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe fn mk_label(parent: HWND, font: HFONT, text: &str, x: i32, y: i32, w: i32, h: i32) {
    let sc = modal_scale(parent);
    let cls = to_wide("STATIC");
    let t = to_wide(text);
    if let Ok(ctl) = CreateWindowExW(
        Default::default(),
        PCWSTR(cls.as_ptr()),
        PCWSTR(t.as_ptr()),
        WS_CHILD | WS_VISIBLE,
        sc_px(x, sc),
        sc_px(y, sc),
        sc_px(w, sc),
        sc_px(h, sc),
        parent,
        None,
        None,
        None,
    ) {
        let _ = SendMessageW(ctl, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
        record_modal_child(parent, ctl, x, y, w, h);
    }
}

unsafe fn mk_edit(
    parent: HWND,
    font: HFONT,
    id: u16,
    text: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> HWND {
    let sc = modal_scale(parent);
    let cls = to_wide("EDIT");
    let t = to_wide(text);
    let ctl = CreateWindowExW(
        Default::default(),
        PCWSTR(cls.as_ptr()),
        PCWSTR(t.as_ptr()),
        WS_CHILD | WS_VISIBLE | WS_BORDER | WS_TABSTOP | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
        sc_px(x, sc),
        sc_px(y, sc),
        sc_px(w, sc),
        sc_px(h, sc),
        parent,
        HMENU(id as usize as *mut _),
        None,
        None,
    )
    .unwrap_or_default();
    let _ = SendMessageW(ctl, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
    record_modal_child(parent, ctl, x, y, w, h);
    ctl
}

unsafe fn mk_owner_btn(
    parent: HWND,
    font: HFONT,
    id: u16,
    text: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> HWND {
    let sc = modal_scale(parent);
    let cls = to_wide("BUTTON");
    let t = to_wide(text);
    let ctl = CreateWindowExW(
        Default::default(),
        PCWSTR(cls.as_ptr()),
        PCWSTR(t.as_ptr()),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_OWNERDRAW as u32),
        sc_px(x, sc),
        sc_px(y, sc),
        sc_px(w, sc),
        sc_px(h, sc),
        parent,
        HMENU(id as usize as *mut _),
        None,
        None,
    )
    .unwrap_or_default();
    let _ = SendMessageW(ctl, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
    record_modal_child(parent, ctl, x, y, w, h);
    ctl
}

unsafe fn mk_combo(
    parent: HWND,
    font: HFONT,
    id: u16,
    items: &[&str],
    sel_idx: usize,
    x: i32,
    y: i32,
    w: i32,
) -> HWND {
    let sc = modal_scale(parent);
    let cls = to_wide("COMBOBOX");
    let ctl = CreateWindowExW(
        Default::default(),
        PCWSTR(cls.as_ptr()),
        PCWSTR::null(),
        WS_CHILD
            | WS_VISIBLE
            | WS_TABSTOP
            | WS_VSCROLL
            | WINDOW_STYLE(CBS_DROPDOWNLIST as u32),
        sc_px(x, sc),
        sc_px(y, sc),
        sc_px(w, sc),
        sc_px(160, sc),
        parent,
        HMENU(id as usize as *mut _),
        None,
        None,
    )
    .unwrap_or_default();
    let _ = SendMessageW(ctl, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
    record_modal_child(parent, ctl, x, y, w, 160);
    for item in items {
        let w = to_wide(item);
        let _ = SendMessageW(ctl, CB_ADDSTRING, WPARAM(0), LPARAM(w.as_ptr() as isize));
    }
    let _ = SendMessageW(ctl, CB_SETCURSEL, WPARAM(sel_idx), LPARAM(0));
    ctl
}

unsafe fn get_ctl_text(hwnd: HWND) -> String {
    let len = GetWindowTextLengthW(hwnd);
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; (len as usize) + 2];
    let n = GetWindowTextW(hwnd, &mut buf);
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

pub fn show_app_editor_dialog(owner: HWND, existing: Option<&HubAppEntry>) -> Option<HubAppEntry> {
    let base = existing.cloned().unwrap_or_default();
    let result = Rc::new(RefCell::new(None::<HubAppEntry>));
    let res_out = result.clone();

    let handles = Rc::new(RefCell::new([HWND::default(); 9]));
    let h_build = handles.clone();
    let h_cmd = handles.clone();
    let base_build = base.clone();
    let base_cmd = base.clone();

    let title = if existing.is_some() {
        "Chỉnh sửa ứng dụng"
    } else {
        "Thêm ứng dụng (.exe hoặc Web URL)"
    };

    let cats = ["Music", "Video", "Social", "Other"];
    let sleeps = ["Never", "WhenSilent", "AfterIdle"];

    let (ok, toggles) = run_modal_dialog(
        owner,
        title,
        556,
        502,
        vec![1],
        vec![(111, base.open_on_startup)],
        move |dlg, font| unsafe {
            let mut y = 16;
            mk_label(dlg, font, "Tên hiển thị:", 20, y, 500, 18);
            y += 22;
            let e_name = mk_edit(dlg, font, 101, &base_build.name, 20, y, 498, 26);
            y += 34;

            mk_label(dlg, font, "Đường dẫn .exe (để trống nếu dùng Web URL gộp nhân bên dưới):", 20, y, 500, 18);
            y += 22;
            let e_exe = mk_edit(dlg, font, 102, &base_build.executable_path, 20, y, 408, 26);
            mk_owner_btn(dlg, font, 201, "Chọn...", 436, y, 82, 26);
            y += 34;

            mk_label(dlg, font, "Hoặc Web URL (chạy chung 1 nhân WebView2, vd: https://www.facebook.com):", 20, y, 500, 18);
            y += 22;
            let e_url = mk_edit(dlg, font, 103, &base_build.web_url, 20, y, 498, 26);
            y += 34;

            mk_label(dlg, font, "Mô tả ngắn:", 20, y, 240, 18);
            mk_label(dlg, font, "GitHub Repo (tùy chọn, owner/repo):", 276, y, 242, 18);
            y += 22;
            let e_sub = mk_edit(dlg, font, 104, &base_build.subtitle, 20, y, 244, 26);
            let e_repo = mk_edit(dlg, font, 105, &base_build.git_hub_repo, 276, y, 242, 26);
            y += 34;

            mk_label(dlg, font, "Danh mục:", 20, y, 150, 18);
            mk_label(dlg, font, "Chính sách Ngủ tab:", 184, y, 174, 18);
            mk_label(dlg, font, "Phút chờ ngủ (0=mặc định):", 374, y, 160, 18);
            y += 22;
            let cat_idx = cats
                .iter()
                .position(|c| c.eq_ignore_ascii_case(&base_build.category))
                .unwrap_or(3);
            let c_cat = mk_combo(dlg, font, 106, &cats, cat_idx, 20, y, 150);
            let slp_idx = sleeps
                .iter()
                .position(|s| s.eq_ignore_ascii_case(&base_build.sleep_policy))
                .unwrap_or(2);
            let c_slp = mk_combo(dlg, font, 107, &sleeps, slp_idx, 184, y, 176);
            let e_min = mk_edit(
                dlg,
                font,
                108,
                &base_build.sleep_after_minutes.to_string(),
                374,
                y,
                144,
                26,
            );
            y += 36;

            mk_label(dlg, font, "Tham số dòng lệnh (.exe):", 20, y, 330, 18);
            mk_label(dlg, font, "Cắt thanh tiêu đề (px):", 374, y, 144, 18);
            y += 22;
            let e_args = mk_edit(dlg, font, 109, &base_build.arguments, 20, y, 340, 26);
            let _ = mk_edit(
                dlg,
                font,
                110,
                &base_build.top_crop_px.to_string(),
                374,
                y,
                144,
                26,
            );
            y += 38;

            mk_owner_btn(
                dlg,
                font,
                111,
                "Tự động mở tab này khi khởi động RustHub",
                20,
                y,
                498,
                34,
            );
            y += 46;

            mk_owner_btn(dlg, font, 1, "Lưu ứng dụng", 316, y, 114, 32);
            mk_owner_btn(dlg, font, 2, "Hủy", 438, y, 80, 32);

            *h_build.borrow_mut() = [
                e_name, e_exe, e_url, e_sub, e_repo, c_cat, c_slp, e_min, e_args,
            ];
        },
        move |dlg, id, done, accepted| unsafe {
            if id == 201 {
                if let Some(p) = browse_exe_file(dlg) {
                    let h = h_cmd.borrow();
                    let wp = to_wide(&p);
                    let empty = to_wide("");
                    let _ = SetWindowTextW(h[1], PCWSTR(wp.as_ptr()));
                    // Clear Web URL when picking a local .exe so hybrid exe+url entries can never be created!
                    let _ = SetWindowTextW(h[2], PCWSTR(empty.as_ptr()));
                    if get_ctl_text(h[0]).trim().is_empty() {
                        if let Some(stem) = std::path::Path::new(&p).file_stem() {
                            let wn = to_wide(&stem.to_string_lossy());
                            let _ = SetWindowTextW(h[0], PCWSTR(wn.as_ptr()));
                        }
                    }
                }
            } else if id == 1 {
                let h = h_cmd.borrow();
                let mut entry = base_cmd.clone();
                entry.name = get_ctl_text(h[0]).trim().to_string();
                entry.executable_path = get_ctl_text(h[1]).trim().to_string();
                entry.web_url = get_ctl_text(h[2]).trim().to_string();
                // Enforce strict mutual exclusivity between local .exe and Web URL
                if !entry.executable_path.is_empty() && !entry.web_url.is_empty() {
                    if base_cmd.is_web_app() {
                        entry.web_url.clear();
                    } else {
                        entry.executable_path.clear();
                    }
                }
                entry.subtitle = get_ctl_text(h[3]).trim().to_string();
                entry.git_hub_repo = crate::store::normalize_github_repo(&get_ctl_text(h[4]));
                let ci = SendMessageW(h[5], CB_GETCURSEL, WPARAM(0), LPARAM(0)).0.max(0) as usize;
                let si = SendMessageW(h[6], CB_GETCURSEL, WPARAM(0), LPARAM(0)).0.max(0) as usize;
                entry.category = cats.get(ci).copied().unwrap_or("Other").to_string();
                entry.sleep_policy = sleeps.get(si).copied().unwrap_or("AfterIdle").to_string();
                entry.sleep_after_minutes = get_ctl_text(h[7]).trim().parse().unwrap_or(5).clamp(0, 180);
                entry.arguments = get_ctl_text(h[8]).trim().to_string();
                if let Ok(crop_ctl) = GetDlgItem(dlg, 110) {
                    entry.top_crop_px = get_ctl_text(crop_ctl).trim().parse().unwrap_or(0).clamp(0, 120);
                }
                let lower_url = entry.web_url.to_ascii_lowercase();
                if !entry.web_url.is_empty()
                    && !lower_url.starts_with("http://")
                    && !lower_url.starts_with("https://")
                {
                    entry.web_url = format!("https://{}", entry.web_url);
                }
                if entry.name.is_empty() {
                    if !entry.executable_path.is_empty() {
                        entry.name = std::path::Path::new(&entry.executable_path)
                            .file_stem()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "App".into());
                    } else if !entry.web_url.is_empty() {
                        entry.name = entry.web_url.replace("https://", "").replace("www.", "");
                    }
                }
                if !entry.executable_path.is_empty() || !entry.web_url.is_empty() {
                    *res_out.borrow_mut() = Some(entry);
                    *done = true;
                    *accepted = true;
                } else {
                    let msg = to_wide("Vui lòng chọn đường dẫn file .exe hoặc nhập Web URL trước khi lưu.");
                    let cap = to_wide("Thiếu thông tin ứng dụng");
                    let _ = MessageBoxW(dlg, PCWSTR(msg.as_ptr()), PCWSTR(cap.as_ptr()), MB_OK | MB_ICONINFORMATION);
                }
            } else if id == 2 {
                *done = true;
                *accepted = false;
            }
        },
    );

    if ok {
        if let Some(mut entry) = result.borrow_mut().take() {
            entry.open_on_startup = toggles.iter().find(|&&(id, _)| id == 111).map(|&(_, v)| v).unwrap_or(false);
            return Some(entry);
        }
    }
    None
}

pub fn show_attach_window_dialog(owner: HWND, windows_list: &[RunningWindowInfo]) -> Option<usize> {
    let labels: Vec<String> = windows_list
        .iter()
        .map(|w| format!("{}  —  [{}]", w.title, w.process_name))
        .collect();
    let lb_cell = Rc::new(RefCell::new(HWND::default()));
    let lb_b = lb_cell.clone();
    let lb_c = lb_cell.clone();
    let sel_cell = Rc::new(RefCell::new(None::<usize>));
    let sel_c = sel_cell.clone();

    let (ok, _) = run_modal_dialog(
        owner,
        "Gắn cửa sổ đang mở vào RustHub",
        560,
        370,
        vec![1],
        vec![],
        move |dlg, font| unsafe {
            mk_label(dlg, font, "Chọn một cửa sổ đang chạy để gắn thành tab:", 18, 16, 510, 20);
            let sc = modal_scale(dlg);
            let cls = to_wide("LISTBOX");
            let lb = CreateWindowExW(
                Default::default(),
                PCWSTR(cls.as_ptr()),
                PCWSTR::null(),
                WS_CHILD
                    | WS_VISIBLE
                    | WS_BORDER
                    | WS_VSCROLL
                    | WS_TABSTOP
                    | WINDOW_STYLE(LBS_NOTIFY as u32),
                sc_px(18, sc),
                sc_px(42, sc),
                sc_px(506, sc),
                sc_px(228, sc),
                dlg,
                HMENU(101usize as *mut _),
                None,
                None,
            )
            .unwrap_or_default();
            let _ = SendMessageW(lb, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
            record_modal_child(dlg, lb, 18, 42, 506, 228);
            for l in &labels {
                let w = to_wide(l);
                let _ = SendMessageW(lb, LB_ADDSTRING, WPARAM(0), LPARAM(w.as_ptr() as isize));
            }
            if !labels.is_empty() {
                let _ = SendMessageW(lb, LB_SETCURSEL, WPARAM(0), LPARAM(0));
            }
            *lb_b.borrow_mut() = lb;
            mk_owner_btn(dlg, font, 1, "Gắn vào tab", 326, 284, 110, 32);
            mk_owner_btn(dlg, font, 2, "Hủy", 444, 284, 80, 32);
        },
        move |_dlg, id, done, accepted| unsafe {
            if id == 1 {
                let idx = SendMessageW(*lb_c.borrow(), LB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
                if idx >= 0 {
                    *sel_c.borrow_mut() = Some(idx as usize);
                    *done = true;
                    *accepted = true;
                }
            } else if id == 2 {
                *done = true;
            }
        },
    );
    if ok {
        *sel_cell.borrow()
    } else {
        None
    }
}

pub fn show_github_install_dialog(owner: HWND) -> Option<String> {
    let edit_cell = Rc::new(RefCell::new(HWND::default()));
    let eb = edit_cell.clone();
    let ec = edit_cell.clone();
    let out = Rc::new(RefCell::new(String::new()));
    let oc = out.clone();

    let (ok, _) = run_modal_dialog(
        owner,
        "Cài ứng dụng từ GitHub Releases",
        490,
        180,
        vec![1],
        vec![],
        move |dlg, font| unsafe {
            mk_label(
                dlg,
                font,
                "Nhập GitHub repo (ví dụ: owner/repo hoặc https://github.com/owner/repo):",
                20,
                18,
                440,
                20,
            );
            let e = mk_edit(dlg, font, 101, "", 20, 46, 434, 28);
            *eb.borrow_mut() = e;
            mk_owner_btn(dlg, font, 1, "Tải & Cài", 268, 94, 100, 32);
            mk_owner_btn(dlg, font, 2, "Hủy", 376, 94, 78, 32);
        },
        move |dlg, id, done, accepted| unsafe {
            if id == 1 {
                let txt = get_ctl_text(*ec.borrow()).trim().to_string();
                if !txt.is_empty() {
                    *oc.borrow_mut() = txt;
                    *done = true;
                    *accepted = true;
                } else {
                    let msg = to_wide("Vui lòng nhập GitHub repo (ví dụ: owner/repo).");
                    let cap = to_wide("Thiếu tên repository");
                    let _ = MessageBoxW(dlg, PCWSTR(msg.as_ptr()), PCWSTR(cap.as_ptr()), MB_OK | MB_ICONINFORMATION);
                }
            } else if id == 2 {
                *done = true;
            }
        },
    );
    if ok {
        let s = out.borrow().clone();
        if !s.is_empty() {
            return Some(s);
        }
    }
    None
}

// ============================================================================
// 3. Direct2D Software AdBlock Shield Control Panel (0 MB GPU VRAM, PerMonitorV2)
// ============================================================================

#[derive(Clone, Debug)]
pub struct AdblockPanelInfo {
    pub host: String,
    pub tab_blocked: u32,
    pub session_blocked: u64,
    pub total_rules: usize,
    pub filter_mode: String,
    pub recent_blocked: Vec<String>,
    pub custom_rules_count: usize,
}

#[derive(Clone, Debug, Default)]
pub struct AdblockPanelResult {
    pub changed: bool,
    pub reload_tab: bool,
    pub start_picker: bool,
    pub open_custom_filters: bool,
    pub open_full_settings: bool,
}

#[derive(Clone, Debug)]
enum CustomFilterRow {
    Rule(String),
    List(String),
    Cosmetic(String, String),
}

struct CustomFilterModel {
    cfg: HubConfig,
    current_host: String,
    rows: Vec<CustomFilterRow>,
    changed: bool,
    downloading: bool,
    dl_rx: Option<Receiver<(String, Result<usize, String>)>>,
}

impl CustomFilterModel {
    fn rebuild_rows(&mut self) -> Vec<String> {
        self.rows.clear();
        let mut labels = Vec::new();
        for u in &self.cfg.adblock_custom_lists {
            self.rows.push(CustomFilterRow::List(u.clone()));
            labels.push(format!("[Danh sách] {u}"));
        }
        for r in &self.cfg.adblock_custom_rules {
            self.rows.push(CustomFilterRow::Rule(r.clone()));
            labels.push(format!("[Luật] {r}"));
        }
        let mut hosts: Vec<String> = self.cfg.adblock_custom_cosmetic.keys().cloned().collect();
        let cur = HubConfig::normalize_host_key(&self.current_host);
        hosts.sort_by(|a, b| {
            let a_cur = !cur.is_empty() && crate::adblock::host_matches_domain(&cur, &HubConfig::normalize_host_key(a));
            let b_cur = !cur.is_empty() && crate::adblock::host_matches_domain(&cur, &HubConfig::normalize_host_key(b));
            b_cur.cmp(&a_cur).then_with(|| a.cmp(b))
        });
        for h in hosts {
            if let Some(sels) = self.cfg.adblock_custom_cosmetic.get(&h) {
                for s in sels {
                    self.rows.push(CustomFilterRow::Cosmetic(h.clone(), s.clone()));
                    labels.push(format!("[Ẩn #{h}] {s}"));
                }
            }
        }
        labels
    }
}

/// Dark PerMonitorV2 modal for adding/deleting custom ABP/uBO filter rules, HTTPS filter list subscriptions,
/// and Element Picker cosmetic rules with instant validation & live hot-reload.
pub fn show_custom_adblock_filters_dialog(
    owner: HWND,
    current_host: &str,
    cfg: &mut HubConfig,
) -> bool {
    let model = Rc::new(RefCell::new(CustomFilterModel {
        cfg: cfg.clone(),
        current_host: current_host.to_string(),
        rows: Vec::new(),
        changed: false,
        downloading: false,
        dl_rx: None,
    }));
    let handles = Rc::new(RefCell::new([HWND::default(); 4])); // [e_input, lbl_status, lbl_list, lb]
    let m_build = model.clone();
    let h_build = handles.clone();
    let m_cmd = model.clone();
    let h_cmd = handles.clone();

    unsafe fn refresh_lb(
        model: &Rc<RefCell<CustomFilterModel>>,
        lb: HWND,
        lbl_list: HWND,
        keep_sel: Option<usize>,
    ) {
        let labels = model.borrow_mut().rebuild_rows();
        let _ = SendMessageW(lb, LB_RESETCONTENT, WPARAM(0), LPARAM(0));
        for l in &labels {
            let w = to_wide(l);
            let _ = SendMessageW(lb, LB_ADDSTRING, WPARAM(0), LPARAM(w.as_ptr() as isize));
        }
        if !labels.is_empty() {
            let sel = keep_sel.unwrap_or(0).min(labels.len() - 1);
            let _ = SendMessageW(lb, LB_SETCURSEL, WPARAM(sel), LPARAM(0));
        }
        let header = format!(
            "Bộ lọc tùy chỉnh đang kích hoạt ({} mục · Luật / Danh sách / Ẩn phần tử):",
            labels.len()
        );
        let wh = to_wide(&header);
        let _ = SetWindowTextW(lbl_list, PCWSTR(wh.as_ptr()));
    }

    let _ = run_modal_dialog(
        owner,
        "Quản lý Bộ lọc tùy chỉnh · AdBlock",
        616,
        466,
        vec![201, 2],
        vec![],
        move |dlg, font| unsafe {
            mk_label(
                dlg,
                font,
                "Nhập luật ABP/uBO (vd: ||ads.site.com^, site.com##.banner) hoặc URL danh sách https://...:",
                20,
                16,
                560,
                20,
            );
            let e_in = mk_edit(dlg, font, 101, "", 20, 42, 466, 28);
            mk_owner_btn(dlg, font, 201, "+ Thêm", 494, 42, 86, 28);

            let sc = modal_scale(dlg);
            let cls_static = to_wide("STATIC");
            let init_st = to_wide("Gợi ý: ||domain.com^ chặn tên miền · @@||domain.com^ ngoại lệ · https://... đăng ký list.");
            let lbl_status = CreateWindowExW(
                Default::default(),
                PCWSTR(cls_static.as_ptr()),
                PCWSTR(init_st.as_ptr()),
                WS_CHILD | WS_VISIBLE,
                sc_px(20, sc),
                sc_px(76, sc),
                sc_px(560, sc),
                sc_px(20, sc),
                dlg,
                HMENU(102usize as *mut _),
                None,
                None,
            )
            .unwrap_or_default();
            let _ = SendMessageW(lbl_status, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
            record_modal_child(dlg, lbl_status, 20, 76, 560, 20);

            let init_lh = to_wide("Bộ lọc tùy chỉnh đang kích hoạt:");
            let lbl_list = CreateWindowExW(
                Default::default(),
                PCWSTR(cls_static.as_ptr()),
                PCWSTR(init_lh.as_ptr()),
                WS_CHILD | WS_VISIBLE,
                sc_px(20, sc),
                sc_px(102, sc),
                sc_px(560, sc),
                sc_px(20, sc),
                dlg,
                HMENU(104usize as *mut _),
                None,
                None,
            )
            .unwrap_or_default();
            let _ = SendMessageW(lbl_list, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
            record_modal_child(dlg, lbl_list, 20, 102, 560, 20);

            let cls_lb = to_wide("LISTBOX");
            let lb = CreateWindowExW(
                Default::default(),
                PCWSTR(cls_lb.as_ptr()),
                PCWSTR::null(),
                WS_CHILD
                    | WS_VISIBLE
                    | WS_BORDER
                    | WS_VSCROLL
                    | WS_HSCROLL
                    | WS_TABSTOP
                    | WINDOW_STYLE(LBS_NOTIFY as u32),
                sc_px(20, sc),
                sc_px(126, sc),
                sc_px(560, sc),
                sc_px(244, sc),
                dlg,
                HMENU(103usize as *mut _),
                None,
                None,
            )
            .unwrap_or_default();
            let _ = SendMessageW(lb, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
            record_modal_child(dlg, lb, 20, 126, 560, 244);

            mk_owner_btn(dlg, font, 202, "Xóa mục chọn", 20, 384, 122, 32);
            mk_owner_btn(dlg, font, 203, "Xóa tất cả", 150, 384, 108, 32);
            mk_owner_btn(dlg, font, 2, "Xong & Áp dụng", 442, 384, 138, 32);

            *h_build.borrow_mut() = [e_in, lbl_status, lbl_list, lb];
            refresh_lb(&m_build, lb, lbl_list, Some(0));
        },
        move |dlg, id, done, accepted| unsafe {
            let [e_in, lbl_status, lbl_list, lb] = *h_cmd.borrow();
            let set_status = |msg: &str| {
                let w = to_wide(msg);
                let _ = SetWindowTextW(lbl_status, PCWSTR(w.as_ptr()));
            };
            // Enter in Edit box fires ID 1 -> add filter if non-empty, else close; ignore ListBox dbl-click!
            let eff_id = if id == 1 {
                let foc = GetFocus();
                if foc == e_in {
                    if get_ctl_text(e_in).trim().is_empty() {
                        2
                    } else {
                        201
                    }
                } else {
                    0
                }
            } else {
                id
            };

            match eff_id {
                0xFFFE => {
                    // Async HTTPS filter list download completed on background thread (0 ms UI stall!)
                    let completed = {
                        let mut m = m_cmd.borrow_mut();
                        let got = m.dl_rx.as_ref().and_then(|rx| rx.try_recv().ok());
                        if got.is_some() {
                            m.downloading = false;
                            m.dl_rx = None;
                        }
                        got
                    };
                    if let Some((u, dl_res)) = completed {
                        match dl_res {
                            Ok(lines) => {
                                let add_res = {
                                    let mut m = m_cmd.borrow_mut();
                                    let r = m.cfg.add_custom_adblock_list(&u);
                                    if r.is_ok() {
                                        m.changed = true;
                                    }
                                    r
                                };
                                match add_res {
                                    Ok(_) => {
                                        let empty = to_wide("");
                                        let _ = SetWindowTextW(e_in, PCWSTR(empty.as_ptr()));
                                        refresh_lb(&m_cmd, lb, lbl_list, Some(0));
                                        set_status(&format!(
                                            "Đã tải & thêm danh sách bộ lọc (~{lines} dòng luật)."
                                        ));
                                    }
                                    Err(e) => set_status(&format!("Lỗi: {e}")),
                                }
                            }
                            Err(err) => set_status(&format!("Lỗi: {err}")),
                        }
                    }
                }
                201 => {
                    if m_cmd.borrow().downloading {
                        set_status("Đang tải danh sách bộ lọc trước đó, vui lòng chờ giây lát...");
                        return;
                    }
                    let raw = get_ctl_text(e_in).trim().to_string();
                    if raw.is_empty() {
                        set_status("Vui lòng nhập luật lọc hoặc URL https:// trước khi bấm + Thêm.");
                        let _ = SetFocus(e_in);
                        return;
                    }
                    let low = raw.to_ascii_lowercase();
                    if low.starts_with("http://") {
                        set_status("Lỗi: Danh sách bộ lọc tùy chỉnh bắt buộc dùng https:// (không dùng http://).");
                        return;
                    }
                    if low.starts_with("https://") {
                        // Validate URL against a dry-run clone BEFORE spawning background WinHTTP fetch
                        let validated = {
                            let m = m_cmd.borrow();
                            let mut probe = m.cfg.clone();
                            probe.add_custom_adblock_list(&raw)
                        };
                        match validated {
                            Ok(u) => {
                                let (tx, rx) = mpsc::channel();
                                {
                                    let mut m = m_cmd.borrow_mut();
                                    m.downloading = true;
                                    m.dl_rx = Some(rx);
                                }
                                set_status("Đang tải và kiểm tra danh sách bộ lọc HTTPS ở nền...");
                                let dlg_raw = dlg.0 as isize;
                                let u_bg = u.clone();
                                std::thread::spawn(move || {
                                    let res = adblock::download_and_validate_custom_list_file(&u_bg);
                                    let _ = tx.send((u_bg, res));
                                    let _ = PostMessageW(
                                        HWND(dlg_raw as *mut _),
                                        WM_ADBLOCK_UI,
                                        WPARAM(0),
                                        LPARAM(0),
                                    );
                                });
                            }
                            Err(e) => set_status(&format!("Lỗi: {e}")),
                        }
                    } else {
                        let res = {
                            let mut m = m_cmd.borrow_mut();
                            let r = m.cfg.add_custom_adblock_rule(&raw);
                            if r.is_ok() {
                                m.changed = true;
                            }
                            r
                        };
                        match res {
                            Ok(added) => {
                                let empty = to_wide("");
                                let _ = SetWindowTextW(e_in, PCWSTR(empty.as_ptr()));
                                refresh_lb(&m_cmd, lb, lbl_list, Some(0));
                                set_status(&format!("Đã thêm luật: {added}"));
                                let _ = SetFocus(e_in);
                            }
                            Err(e) => set_status(&format!("Lỗi: {e}")),
                        }
                    }
                }
                202 => {
                    let sel = SendMessageW(lb, LB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
                    if sel < 0 {
                        set_status("Hãy chọn một mục trong danh sách để xóa.");
                        return;
                    }
                    let idx = sel as usize;
                    let removed_desc = {
                        let mut m = m_cmd.borrow_mut();
                        if idx >= m.rows.len() {
                            None
                        } else {
                            let item = m.rows[idx].clone();
                            let ok = match &item {
                                CustomFilterRow::Rule(r) => m.cfg.remove_custom_adblock_rule(r),
                                CustomFilterRow::List(u) => m.cfg.remove_custom_adblock_list(u),
                                CustomFilterRow::Cosmetic(h, s) => m.cfg.remove_custom_cosmetic_rule(h, s),
                            };
                            if ok {
                                m.changed = true;
                                Some(match item {
                                    CustomFilterRow::Rule(r) => format!("Đã xóa luật: {r}"),
                                    CustomFilterRow::List(u) => format!("Đã xóa danh sách: {u}"),
                                    CustomFilterRow::Cosmetic(h, s) => format!("Đã xóa luật ẩn #{h}: {s}"),
                                })
                            } else {
                                None
                            }
                        }
                    };
                    if let Some(desc) = removed_desc {
                        refresh_lb(&m_cmd, lb, lbl_list, Some(idx));
                        set_status(&desc);
                    }
                }
                203 => {
                    let cleared = {
                        let mut m = m_cmd.borrow_mut();
                        let count = m.rows.len();
                        if count > 0 {
                            m.cfg.adblock_custom_rules.clear();
                            m.cfg.adblock_custom_lists.clear();
                            m.cfg.adblock_custom_cosmetic.clear();
                            m.changed = true;
                        }
                        count
                    };
                    if cleared > 0 {
                        refresh_lb(&m_cmd, lb, lbl_list, None);
                        set_status(&format!("Đã xóa toàn bộ {cleared} bộ lọc tùy chỉnh."));
                    } else {
                        set_status("Chưa có bộ lọc tùy chỉnh nào để xóa.");
                    }
                }
                2 => {
                    *done = true;
                    *accepted = true;
                }
                _ => {}
            }
        },
    );

    let m = model.borrow();
    if m.changed {
        cfg.adblock_custom_rules = m.cfg.adblock_custom_rules.clone();
        cfg.adblock_custom_lists = m.cfg.adblock_custom_lists.clone();
        cfg.adblock_custom_cosmetic = m.cfg.adblock_custom_cosmetic.clone();
        true
    } else {
        false
    }
}

struct AdblockPanelState {
    hwnd: HWND,
    owner: HWND,
    host: String,
    tab_blocked: u32,
    session_blocked: u64,
    total_rules: usize,
    filter_mode: String,
    recent_blocked: Vec<String>,
    custom_rules_count: usize,
    open_custom_filters: bool,

    site_enabled: bool,
    global_adblock: bool,
    sponsorblock: bool,
    initial_site_enabled: bool,
    initial_global_adblock: bool,
    initial_sponsorblock: bool,

    status_line: String,
    updating_filters: bool,
    filters_updated: bool,
    update_rx: Option<Receiver<AdblockUiMsg>>,

    log_scroll: i32,
    max_log_scroll: i32,
    hover_toggle: Option<usize>, // 0=site, 1=global, 2=sponsorblock
    hover_btn: Option<usize>,    // 0=picker, 1=clear_custom, 2=update, 3=settings, 4=close
    tracking_mouse: bool,
    done: bool,
    start_picker: bool,
    open_full_settings: bool,

    toggle_rects: [RECT; 3],
    cards_top: i32,
    cards_h: i32,
    status_y: i32,
    btn_picker: RECT,
    btn_clear_custom: RECT,
    btn_update: RECT,
    log_rect: RECT,
    btn_settings: RECT,
    btn_close: RECT,

    dpi: f32,
    _d2d: Option<ID2D1Factory>,
    _dwrite: Option<IDWriteFactory>,
    rt: Option<ID2D1DCRenderTarget>,
    brush: Option<ID2D1SolidColorBrush>,
    fmt_head: Option<IDWriteTextFormat>,
    fmt_stat_val: Option<IDWriteTextFormat>,
    fmt_stat_lbl: Option<IDWriteTextFormat>,
    fmt_title: Option<IDWriteTextFormat>,
    fmt_sub: Option<IDWriteTextFormat>,
    fmt_btn: Option<IDWriteTextFormat>,
    fmt_log: Option<IDWriteTextFormat>,
    mem_dc: HDC,
    mem_bmp: HBITMAP,
    old_bmp: HGDIOBJ,
    bmp_w: i32,
    bmp_h: i32,
}

impl AdblockPanelState {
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
            }
            self.bmp_w = 0;
            self.bmp_h = 0;
        }
    }

    fn init_d2d(&mut self) {
        unsafe {
            let Ok(d2d) = D2D1CreateFactory::<ID2D1Factory>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) else {
                return;
            };
            let Ok(dwrite) = DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) else {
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
            let Ok(rt) = d2d.CreateDCRenderTarget(&props) else {
                return;
            };
            let dpi = window_dpi(self.hwnd);
            self.dpi = dpi;
            rt.SetDpi(dpi, dpi);
            let Ok(brush) = rt.CreateSolidColorBrush(&D2dTheme::TEXT_PRIMARY, None) else {
                return;
            };
            self.fmt_head = make_dlg_fmt(&dwrite, DWRITE_FONT_WEIGHT_SEMI_BOLD, 16.0, false, false);
            self.fmt_stat_val = make_dlg_fmt(&dwrite, DWRITE_FONT_WEIGHT_SEMI_BOLD, 19.0, true, false);
            self.fmt_stat_lbl = make_dlg_fmt(&dwrite, DWRITE_FONT_WEIGHT_NORMAL, 10.8, true, false);
            self.fmt_title = make_dlg_fmt(&dwrite, DWRITE_FONT_WEIGHT_SEMI_BOLD, 12.6, false, false);
            self.fmt_sub = make_dlg_fmt(&dwrite, DWRITE_FONT_WEIGHT_NORMAL, 11.2, false, false);
            self.fmt_btn = make_dlg_fmt(&dwrite, DWRITE_FONT_WEIGHT_SEMI_BOLD, 11.8, true, false);
            self.fmt_log = make_dlg_fmt(&dwrite, DWRITE_FONT_WEIGHT_NORMAL, 11.2, false, false);
            self._d2d = Some(d2d);
            self._dwrite = Some(dwrite);
            self.rt = Some(rt);
            self.brush = Some(brush);
        }
    }

    fn update_layout(&mut self, w: i32, h: i32) {
        let pad = 18;
        let cw = (w - pad * 2).max(260);
        let compact = h < 480;
        let cards_top = if compact { 54 } else { 64 };
        let cards_h = if compact { 52 } else { 60 };
        let toggle_h = if compact { 40 } else { 44 };
        let toggle_step = if compact { 44 } else { 50 };
        let tool_h = if compact { 30 } else { 32 };
        let footer_h = if compact { 42 } else { 48 };
        self.cards_top = cards_top;
        self.cards_h = cards_h;

        let mut y = cards_top + cards_h + if compact { 8 } else { 12 };
        for i in 0..3 {
            self.toggle_rects[i] = mk_rect(pad, y, cw, toggle_h);
            y += toggle_step;
        }
        // Tools row (3 proportional buttons)
        let ty = y + if compact { 2 } else { 4 };
        let gap = 8;
        let w_pick = ((cw - gap * 2) * 38) / 100;
        let w_clr = ((cw - gap * 2) * 32) / 100;
        let w_upd = (cw - gap * 2 - w_pick - w_clr).max(80);
        self.btn_picker = mk_rect(pad, ty, w_pick, tool_h);
        self.btn_clear_custom = mk_rect(self.btn_picker.right + gap, ty, w_clr, tool_h);
        self.btn_update = mk_rect(self.btn_clear_custom.right + gap, ty, w_upd, tool_h);

        self.status_y = self.btn_picker.bottom + 4;
        let log_top = self.status_y + 20;
        // Pin footer strictly inside the visible client height so buttons NEVER clip off-screen on 1366x768@150% / 1080p@200%!
        let footer_y = (h - footer_h).max(self.status_y + 22);
        let log_h = footer_y - log_top - 10;
        if log_h >= 48 {
            self.log_rect = mk_rect(pad, log_top, cw, log_h);
            let item_h = 20;
            let content_h = (self.recent_blocked.len() as i32) * item_h + 10;
            let inner_h = (log_h - 28).max(16);
            self.max_log_scroll = (content_h - inner_h).max(0);
            self.log_scroll = self.log_scroll.clamp(0, self.max_log_scroll);
        } else {
            self.log_rect = RECT::default();
            self.max_log_scroll = 0;
            self.log_scroll = 0;
        }

        self.btn_settings = mk_rect(pad, footer_y, 136, tool_h);
        let close_w = if self.needs_reload() { 148 } else { 96 };
        self.btn_close = mk_rect(w - pad - close_w, footer_y, close_w, tool_h);
    }

    fn needs_reload(&self) -> bool {
        self.site_enabled != self.initial_site_enabled
            || self.global_adblock != self.initial_global_adblock
    }

    fn effective_site_active(&self) -> bool {
        self.global_adblock && self.site_enabled
    }

    fn start_filter_update(&mut self) {
        if self.updating_filters {
            return;
        }
        self.updating_filters = true;
        self.status_line = "Đang tải 6 bộ lọc (ABPVN, uBO, EasyList, EasyPrivacy)...".into();
        let (tx, rx) = mpsc::channel();
        self.update_rx = Some(rx);
        let hwnd_raw = self.hwnd.0 as isize;
        let owner_raw = self.owner.0 as isize;
        std::thread::spawn(move || {
            let res = adblock::update_all_filter_lists(|idx, total, name| {
                let _ = tx.send(AdblockUiMsg::Progress(format!(
                    "Đang cập nhật ({idx}/{total}): {name}..."
                )));
                unsafe {
                    let _ = PostMessageW(HWND(hwnd_raw as *mut _), WM_ADBLOCK_UI, WPARAM(0), LPARAM(0));
                }
            });
            let (ok, summary) = match res {
                Ok(meta) => (
                    true,
                    format!(
                        "Cập nhật xong {}/{} nguồn ({} mạng · {} ẩn QC · {}).",
                        meta.sources_ok,
                        meta.sources_total,
                        meta.network_rules,
                        meta.cosmetic_rules,
                        meta.updated_display
                    ),
                ),
                Err(err) => (false, format!("Lỗi cập nhật: {err}")),
            };
            if ok && owner_raw != 0 {
                // Refresh open/sleeping WebView2 tabs even if user closed the panel mid-download!
                unsafe {
                    let _ = PostMessageW(
                        HWND(owner_raw as *mut _),
                        crate::webview::WM_ADBLOCK_ENGINE_READY,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
            let _ = tx.send(AdblockUiMsg::Done(ok, summary));
            unsafe {
                let _ = PostMessageW(HWND(hwnd_raw as *mut _), WM_ADBLOCK_UI, WPARAM(0), LPARAM(0));
            }
        });
        unsafe {
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }

    fn drain_update_msgs(&mut self) {
        let mut finished = false;
        if let Some(ref rx) = self.update_rx {
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    AdblockUiMsg::Progress(s) => self.status_line = s,
                    AdblockUiMsg::Done(ok, s) => {
                        self.status_line = s;
                        self.updating_filters = false;
                        if ok {
                            self.filters_updated = true;
                        }
                        let eng = adblock::get_or_load_engine();
                        self.total_rules = eng.network_rule_count + eng.cosmetic_rule_count;
                        finished = true;
                    }
                }
            }
        }
        if finished {
            self.update_rx = None;
        }
    }

    fn paint(&mut self) {
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(self.hwnd, &mut ps);
            let mut cr = RECT::default();
            let _ = GetClientRect(self.hwnd, &mut cr);
            let phys_w = (cr.right - cr.left).max(1);
            let phys_h = (cr.bottom - cr.top).max(1);
            let scale = (self.dpi / 96.0).max(1.0);
            let w = ((phys_w as f32) / scale).round() as i32;
            let h = ((phys_h as f32) / scale).round() as i32;
            self.update_layout(w, h);

            if self.bmp_w != phys_w || self.bmp_h != phys_h || self.mem_dc.0.is_null() {
                self.release_backbuffer();
                self.mem_dc = CreateCompatibleDC(hdc);
                self.mem_bmp = CreateCompatibleBitmap(hdc, phys_w, phys_h);
                self.old_bmp = SelectObject(self.mem_dc, self.mem_bmp);
                self.bmp_w = phys_w;
                self.bmp_h = phys_h;
            }

            if let (Some(ref rt), Some(ref br)) = (&self.rt, &self.brush) {
                let bind_rc = RECT {
                    left: 0,
                    top: 0,
                    right: phys_w,
                    bottom: phys_h,
                };
                if rt.BindDC(self.mem_dc, &bind_rc).is_ok() {
                    rt.BeginDraw();
                    rt.Clear(Some(&D2dTheme::BG_CANVAS));

                    let active_now = self.effective_site_active();
                    let pad = 18.0f32;
                    let cw = (w as f32 - pad * 2.0).max(260.0);

                    // 1. Header (tightens smoothly in compact mode so zero overlap with stat cards!)
                    let compact_hdr = self.cards_top < 60;
                    let hdr_t = if compact_hdr { 8.0 } else { 14.0 };
                    let dot_col = if active_now {
                        D2dTheme::DOT_LIVE
                    } else {
                        D2dTheme::DOT_ERROR
                    };
                    br.SetColor(&dot_col);
                    rt.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: pad + 6.0, y: hdr_t + 12.0 },
                            radiusX: 5.0,
                            radiusY: 5.0,
                        },
                        br,
                    );
                    let host_disp = if self.host.is_empty() {
                        "Tab WebView2".to_string()
                    } else {
                        self.host.clone()
                    };
                    if let Some(ref fmt) = self.fmt_head {
                        draw_d2d_txt(
                            rt,
                            br,
                            &format!("Khiên AdBlock · {host_disp}"),
                            fmt,
                            frect(pad + 18.0, hdr_t, w as f32 - pad, hdr_t + 22.0),
                            D2dTheme::TEXT_PRIMARY,
                        );
                    }
                    if let Some(ref fmt) = self.fmt_sub {
                        let mode_txt = if !active_now {
                            "Trạng thái: Đang tạm tắt trên trang này".to_string()
                        } else {
                            format!("Chế độ lọc: {}", self.filter_mode)
                        };
                        draw_d2d_txt(
                            rt,
                            br,
                            &mode_txt,
                            fmt,
                            frect(pad + 18.0, hdr_t + 22.0, w as f32 - pad, hdr_t + 40.0),
                            if active_now { D2dTheme::DOT_LIVE } else { D2dTheme::TEXT_MUTED },
                        );
                    }

                    // 2. 3-column live telemetry cards
                    let card_gap = 8.0;
                    let card_w = (cw - card_gap * 2.0) / 3.0;
                    let rules_str = if self.total_rules >= 1000 {
                        format!("{:.1}K", (self.total_rules as f64) / 1000.0)
                    } else {
                        self.total_rules.to_string()
                    };
                    let cards = [
                        (
                            self.tab_blocked.to_string(),
                            "Chặn trên tab này",
                            if active_now { D2dTheme::DOT_LIVE } else { D2dTheme::TEXT_MUTED },
                        ),
                        (
                            self.session_blocked.to_string(),
                            "Tổng phiên này",
                            D2dTheme::TEXT_PRIMARY,
                        ),
                        (rules_str, "Luật lọc đang nạp", D2dTheme::DOT_WEB),
                    ];
                    let cards_t = self.cards_top as f32;
                    let cards_b = (self.cards_top + self.cards_h) as f32;
                    let stat_mid = cards_t + (self.cards_h as f32) * 0.56;
                    for (ci, (val, lbl, col)) in cards.iter().enumerate() {
                        let x0 = pad + (ci as f32) * (card_w + card_gap);
                        let cr_f = frect(x0, cards_t, x0 + card_w, cards_b);
                        br.SetColor(&D2dTheme::BG_SURFACE);
                        rt.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT { rect: cr_f, radiusX: 8.0, radiusY: 8.0 },
                            br,
                        );
                        br.SetColor(&D2dTheme::BORDER_HAIRLINE);
                        rt.DrawRoundedRectangle(
                            &D2D1_ROUNDED_RECT { rect: cr_f, radiusX: 8.0, radiusY: 8.0 },
                            br,
                            1.0,
                            None,
                        );
                        if let Some(ref fmt) = self.fmt_stat_val {
                            draw_d2d_txt(rt, br, val, fmt, frect(cr_f.left + 6.0, cr_f.top + 5.0, cr_f.right - 6.0, stat_mid), *col);
                        }
                        if let Some(ref fmt) = self.fmt_stat_lbl {
                            draw_d2d_txt(rt, br, lbl, fmt, frect(cr_f.left + 6.0, stat_mid, cr_f.right - 6.0, cr_f.bottom - 4.0), D2dTheme::TEXT_SECONDARY);
                        }
                    }

                    // 3. 3 Toggle rows
                    let site_title = if self.host.is_empty() {
                        "Bảo vệ trang hiện tại".to_string()
                    } else {
                        format!("Bảo vệ trang {}", self.host)
                    };
                    let site_sub = if !self.global_adblock {
                        "Đang tạm tắt do Chặn quảng cáo toàn cục đang tắt — bấm để bật lại."
                    } else if self.site_enabled {
                        "Đang bật chặn quảng cáo & tracker riêng cho tên miền này."
                    } else {
                        "Đã đưa vào danh sách ngoại lệ (Whitelist) — bấm để bật lại."
                    };
                    let rows: [(&str, &str, bool); 3] = [
                        (&site_title, site_sub, self.site_enabled && self.global_adblock),
                        (
                            "Chặn quảng cáo toàn cục (6 bộ lọc ABPVN/uBO/EasyList)",
                            "Bật hoặc tạm tắt bộ lọc mạng + ẩn phần tử cho toàn bộ tab web.",
                            self.global_adblock,
                        ),
                        (
                            "YouTube SponsorBlock (tự bỏ qua đoạn tài trợ)",
                            "Bỏ qua tài trợ, tự quảng bá, nhắc tương tác, intro/outro + Hoàn tác.",
                            self.sponsorblock,
                        ),
                    ];
                    for (i, (title, sub, on)) in rows.iter().enumerate() {
                        let rr = r2f(self.toggle_rects[i]);
                        let hov = self.hover_toggle == Some(i);
                        br.SetColor(&if hov { D2dTheme::BG_SURFACE_HOVER } else { D2dTheme::BG_SURFACE });
                        rt.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT { rect: rr, radiusX: 8.0, radiusY: 8.0 },
                            br,
                        );
                        br.SetColor(&if hov { D2dTheme::BORDER_HOVER } else { D2dTheme::BORDER_HAIRLINE });
                        rt.DrawRoundedRectangle(
                            &D2D1_ROUNDED_RECT { rect: rr, radiusX: 8.0, radiusY: 8.0 },
                            br,
                            1.0,
                            None,
                        );
                        let tr = rr.right - 64.0;
                        if let Some(ref fmt) = self.fmt_title {
                            draw_d2d_txt(rt, br, title, fmt, frect(rr.left + 12.0, rr.top + 4.0, tr, rr.top + 22.0), D2dTheme::TEXT_PRIMARY);
                        }
                        if let Some(ref fmt) = self.fmt_sub {
                            draw_d2d_txt(rt, br, sub, fmt, frect(rr.left + 12.0, rr.top + 22.0, tr, rr.bottom - 4.0), D2dTheme::TEXT_SECONDARY);
                        }
                        let sw_w = 40.0;
                        let sw_h = 22.0;
                        let sw_l = rr.right - 12.0 - sw_w;
                        let sw_t = rr.top + (rr.bottom - rr.top - sw_h) * 0.5;
                        let sw_r = frect(sw_l, sw_t, sw_l + sw_w, sw_t + sw_h);
                        br.SetColor(&if *on { D2dTheme::DOT_LIVE } else { D2dTheme::rgb(56, 56, 66) });
                        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: sw_r, radiusX: 11.0, radiusY: 11.0 }, br);
                        let kx = if *on { sw_r.right - 11.0 } else { sw_r.left + 11.0 };
                        br.SetColor(&D2dTheme::PRIMARY_BG_HOVER);
                        rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: kx, y: sw_r.top + 11.0 }, radiusX: 7.5, radiusY: 7.5 }, br);
                    }

                    // 4. Tool buttons (Element Picker, Custom Filter Manager, Update Filters)
                    let custom_lbl = format!("Filter tùy chỉnh ({})", self.custom_rules_count);
                    let upd_lbl = if self.updating_filters { "Đang tải..." } else { "Cập nhật bộ lọc" };
                    let tool_defs: [(usize, RECT, &str, bool, bool); 3] = [
                        (0, self.btn_picker, "Chọn & ẩn phần tử", !self.host.is_empty(), false),
                        (1, self.btn_clear_custom, &custom_lbl, true, false),
                        (2, self.btn_update, upd_lbl, !self.updating_filters, self.updating_filters),
                    ];
                    if let Some(ref fmt) = self.fmt_btn {
                        for (bi, r, lbl, enabled, busy) in tool_defs {
                            let rf = r2f(r);
                            let hov = self.hover_btn == Some(bi) && enabled;
                            br.SetColor(&if busy {
                                D2dTheme::rgb(32, 46, 62)
                            } else if hov {
                                D2dTheme::BG_SURFACE_HOVER
                            } else {
                                D2dTheme::BG_SURFACE
                            });
                            rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rf, radiusX: 7.0, radiusY: 7.0 }, br);
                            br.SetColor(&if busy || hov { D2dTheme::DOT_WEB } else { D2dTheme::BORDER_HAIRLINE });
                            rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rf, radiusX: 7.0, radiusY: 7.0 }, br, 1.0, None);
                            let col = if busy {
                                D2dTheme::DOT_WEB
                            } else if enabled {
                                D2dTheme::TEXT_PRIMARY
                            } else {
                                D2dTheme::TEXT_MUTED
                            };
                            draw_d2d_txt(rt, br, lbl, fmt, rf, col);
                        }
                    }

                    // Status line
                    if let Some(ref fmt) = self.fmt_sub {
                        draw_d2d_txt(
                            rt,
                            br,
                            &self.status_line,
                            fmt,
                            frect(pad, self.status_y as f32, w as f32 - pad, (self.status_y + 18) as f32),
                            if self.updating_filters { D2dTheme::DOT_WEB } else { D2dTheme::TEXT_MUTED },
                        );
                    }

                    // 5. Recent Blocked Log Box (auto-collapsed cleanly on ultra-compact heights so footer stays visible!)
                    if self.log_rect.bottom > self.log_rect.top {
                        let lr = r2f(self.log_rect);
                        br.SetColor(&D2dTheme::BG_CHROME);
                        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: lr, radiusX: 8.0, radiusY: 8.0 }, br);
                        br.SetColor(&D2dTheme::BORDER_HAIRLINE);
                        rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: lr, radiusX: 8.0, radiusY: 8.0 }, br, 1.0, None);
                        if let Some(ref fmt) = self.fmt_title {
                            draw_d2d_txt(
                                rt,
                                br,
                                &format!("Nhật ký chặn gần đây ({} mục)", self.recent_blocked.len()),
                                fmt,
                                frect(lr.left + 12.0, lr.top + 4.0, lr.right - 12.0, lr.top + 24.0),
                                D2dTheme::TEXT_SECONDARY,
                            );
                        }
                        let list_clip = frect(lr.left + 4.0, lr.top + 26.0, lr.right - 4.0, lr.bottom - 4.0);
                        rt.PushAxisAlignedClip(&list_clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                        if let Some(ref fmt) = self.fmt_log {
                            if self.recent_blocked.is_empty() {
                                draw_d2d_txt(
                                    rt,
                                    br,
                                    "Chưa có yêu cầu quảng cáo hoặc tracker nào bị chặn trên trang này.",
                                    fmt,
                                    frect(lr.left + 12.0, lr.top + 30.0, lr.right - 12.0, lr.top + 52.0),
                                    D2dTheme::TEXT_MUTED,
                                );
                            } else {
                                for (idx, item) in self.recent_blocked.iter().enumerate() {
                                    let iy = lr.top + 28.0 + (idx as f32) * 20.0 - (self.log_scroll as f32);
                                    if iy + 20.0 < list_clip.top || iy > list_clip.bottom {
                                        continue;
                                    }
                                    br.SetColor(&D2dTheme::DOT_ERROR);
                                    rt.FillEllipse(
                                        &D2D1_ELLIPSE {
                                            point: D2D_POINT_2F { x: lr.left + 14.0, y: iy + 10.0 },
                                            radiusX: 2.5,
                                            radiusY: 2.5,
                                        },
                                        br,
                                    );
                                    draw_d2d_txt(
                                        rt,
                                        br,
                                        item,
                                        fmt,
                                        frect(lr.left + 23.0, iy, lr.right - 14.0, iy + 20.0),
                                        D2dTheme::TEXT_PRIMARY,
                                    );
                                }
                            }
                        }
                        rt.PopAxisAlignedClip();
                    }

                    // 6. Footer buttons
                    if let Some(ref fmt) = self.fmt_btn {
                        // Settings ghost button
                        let sr = r2f(self.btn_settings);
                        br.SetColor(&if self.hover_btn == Some(3) { D2dTheme::BG_SURFACE_HOVER } else { D2dTheme::BG_SURFACE });
                        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: sr, radiusX: 7.0, radiusY: 7.0 }, br);
                        br.SetColor(&D2dTheme::BORDER_HAIRLINE);
                        rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: sr, radiusX: 7.0, radiusY: 7.0 }, br, 1.0, None);
                        draw_d2d_txt(rt, br, "Cài đặt đầy đủ...", fmt, sr, D2dTheme::TEXT_PRIMARY);

                        // Close / Apply & Reload primary button
                        let cr_b = r2f(self.btn_close);
                        br.SetColor(&if self.hover_btn == Some(4) { D2dTheme::PRIMARY_BG_HOVER } else { D2dTheme::PRIMARY_BG });
                        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: cr_b, radiusX: 7.0, radiusY: 7.0 }, br);
                        let close_txt = if self.needs_reload() { "Áp dụng & Tải lại" } else { "Đóng" };
                        draw_d2d_txt(rt, br, close_txt, fmt, cr_b, D2dTheme::PRIMARY_FG);
                    }

                    let _ = rt.EndDraw(None, None);
                    let _ = BitBlt(hdc, 0, 0, phys_w, phys_h, self.mem_dc, 0, 0, SRCCOPY);
                }
            }
            let _ = EndPaint(self.hwnd, &ps);
        }
    }
}

impl Drop for AdblockPanelState {
    fn drop(&mut self) {
        self.release_backbuffer();
    }
}

static ADBLOCK_PANEL_CLS_ONCE: std::sync::Once = std::sync::Once::new();
const ADBLOCK_PANEL_CLS: &str = "RustHubAdblockPanelD2dV1";

pub fn show_adblock_panel(
    owner: HWND,
    info: &AdblockPanelInfo,
    cfg: &mut HubConfig,
) -> AdblockPanelResult {
    unsafe {
        let Ok(hinst) = GetModuleHandleW(PCWSTR::null()) else {
            return AdblockPanelResult::default();
        };
        let cls_w = to_wide(ADBLOCK_PANEL_CLS);
        ADBLOCK_PANEL_CLS_ONCE.call_once(|| {
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(adblock_panel_wnd_proc),
                hInstance: hinst.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                hbrBackground: CreateSolidBrush(COLORREF(BG_DARK_BGR)),
                lpszClassName: PCWSTR(cls_w.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassExW(&wc);
        });

        let dpi = window_dpi(owner);
        let scale = dpi / 96.0;
        let style = WS_POPUP | WS_CAPTION | WS_SYSMENU;
        let ex_style = WS_EX_DLGMODALFRAME;
        let wa = monitor_work_area_for_window(owner);
        let max_win_h = (wa.bottom - wa.top - 24).max(380);
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: (504.0 * scale).round() as i32,
            bottom: (556.0 * scale).round() as i32,
        };
        adjust_window_rect_for_dpi(&mut rc, style, ex_style, dpi as u32);
        let ow = (rc.right - rc.left).min((wa.right - wa.left - 16).max(380));
        let oh = (rc.bottom - rc.top).min(max_win_h);
        let mut pr = RECT::default();
        let _ = GetWindowRect(owner, &mut pr);
        let x = (pr.left + ((pr.right - pr.left) - ow) / 2)
            .clamp(wa.left + 8, (wa.right - ow - 8).max(wa.left + 8));
        let y = (pr.top + ((pr.bottom - pr.top) - oh) / 2)
            .clamp(wa.top + 8, (wa.bottom - oh - 8).max(wa.top + 8));

        let title_w = to_wide("Khiên Chặn Quảng Cáo · RustHub");
        let Ok(dlg) = CreateWindowExW(
            ex_style,
            PCWSTR(cls_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            style,
            x,
            y,
            ow,
            oh,
            owner,
            None,
            hinst,
            None,
        ) else {
            return AdblockPanelResult::default();
        };

        apply_dwm_dark_chrome(dlg, DWMWCP_ROUND, Some(0x003E_3636));

        let host_norm = HubConfig::normalize_host_key(&info.host);
        let site_enabled = !cfg.is_host_adblock_whitelisted(&host_norm);
        let st = Box::new(RefCell::new(AdblockPanelState {
            hwnd: dlg,
            owner,
            host: host_norm,
            tab_blocked: info.tab_blocked,
            session_blocked: info.session_blocked,
            total_rules: info.total_rules,
            filter_mode: info.filter_mode.clone(),
            recent_blocked: info.recent_blocked.clone(),
            custom_rules_count: info.custom_rules_count,
            open_custom_filters: false,
            site_enabled,
            global_adblock: cfg.web_adblock_enabled,
            sponsorblock: cfg.web_sponsorblock_enabled,
            initial_site_enabled: site_enabled,
            initial_global_adblock: cfg.web_adblock_enabled,
            initial_sponsorblock: cfg.web_sponsorblock_enabled,
            status_line: "6 bộ lọc: ABPVN · uBlock Origin · EasyList · EasyPrivacy · Peter Lowe".into(),
            updating_filters: false,
            filters_updated: false,
            update_rx: None,
            log_scroll: 0,
            max_log_scroll: 0,
            hover_toggle: None,
            hover_btn: None,
            tracking_mouse: false,
            done: false,
            start_picker: false,
            open_full_settings: false,
            toggle_rects: [RECT::default(); 3],
            cards_top: 64,
            cards_h: 60,
            status_y: 324,
            btn_picker: RECT::default(),
            btn_clear_custom: RECT::default(),
            btn_update: RECT::default(),
            log_rect: RECT::default(),
            btn_settings: RECT::default(),
            btn_close: RECT::default(),
            dpi,
            _d2d: None,
            _dwrite: None,
            rt: None,
            brush: None,
            fmt_head: None,
            fmt_stat_val: None,
            fmt_stat_lbl: None,
            fmt_title: None,
            fmt_sub: None,
            fmt_btn: None,
            fmt_log: None,
            mem_dc: HDC::default(),
            mem_bmp: HBITMAP::default(),
            old_bmp: HGDIOBJ::default(),
            bmp_w: 0,
            bmp_h: 0,
        }));
        st.borrow_mut().init_d2d();
        let st_ptr = Box::into_raw(st);
        SetWindowLongPtrW(dlg, GWLP_USERDATA, st_ptr as isize);

        let _ = EnableWindow(owner, false);
        let _ = ShowWindow(dlg, SW_SHOW);
        let _ = SetForegroundWindow(dlg);

        let mut msg = MSG::default();
        let mut quit_code: Option<i32> = None;
        while !(*st_ptr).borrow().done {
            let gm = GetMessageW(&mut msg, None, 0, 0).0;
            if gm == 0 {
                quit_code = Some(msg.wParam.0 as i32);
                break;
            } else if gm < 0 {
                break;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if let Some(code) = quit_code {
            PostQuitMessage(code);
        }

        let final_state = {
            let s = (*st_ptr).borrow();
            (
                s.host.clone(),
                s.site_enabled,
                s.initial_site_enabled,
                s.global_adblock,
                s.initial_global_adblock,
                s.sponsorblock,
                s.initial_sponsorblock,
                s.open_custom_filters,
                s.filters_updated,
                s.start_picker,
                s.open_full_settings,
            )
        };

        let _ = EnableWindow(owner, true);
        SetWindowLongPtrW(dlg, GWLP_USERDATA, 0);
        let _ = DestroyWindow(dlg);
        if quit_code.is_none() {
            let _ = SetForegroundWindow(owner);
        }
        drop(Box::from_raw(st_ptr));

        if quit_code.is_some() {
            return AdblockPanelResult::default();
        }

        let (
            host,
            site_en,
            init_site_en,
            glob_ab,
            init_glob_ab,
            sb,
            init_sb,
            open_custom_filters,
            filters_updated,
            start_picker,
            open_full_settings,
        ) = final_state;

        let mut res = AdblockPanelResult {
            changed: filters_updated,
            reload_tab: false,
            start_picker,
            open_custom_filters,
            open_full_settings,
        };
        if site_en != init_site_en && !host.is_empty() {
            let currently_wl = cfg.is_host_adblock_whitelisted(&host);
            let want_wl = !site_en;
            if currently_wl != want_wl {
                cfg.toggle_host_adblock_whitelist(&host);
            }
            res.changed = true;
            if !start_picker {
                res.reload_tab = true;
            }
        }
        if glob_ab != init_glob_ab {
            cfg.web_adblock_enabled = glob_ab;
            res.changed = true;
            if !start_picker {
                res.reload_tab = true;
            }
        }
        if sb != init_sb {
            cfg.web_sponsorblock_enabled = sb;
            res.changed = true;
        }
        res
    }
}

unsafe extern "system" fn adblock_panel_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
    if ptr == 0 {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let cell = &*(ptr as *const RefCell<AdblockPanelState>);
    match msg {
        WM_ERASEBKGND => return LRESULT(1),
        WM_ADBLOCK_UI => {
            cell.borrow_mut().drain_update_msgs();
            let _ = InvalidateRect(hwnd, None, false);
            return LRESULT(0);
        }
        WM_DPICHANGED => {
            let new_dpi = (wparam.0 & 0xFFFF) as f32;
            let suggested = *(lparam.0 as *const RECT);
            let wa = monitor_work_area_for_rect(suggested);
            let max_w = (wa.right - wa.left - 16).max(360);
            let max_h = (wa.bottom - wa.top - 16).max(360);
            let sw = (suggested.right - suggested.left).min(max_w);
            let sh = (suggested.bottom - suggested.top).min(max_h);
            let sx = suggested.left.clamp(wa.left + 8, (wa.right - sw - 8).max(wa.left + 8));
            let sy = suggested.top.clamp(wa.top + 8, (wa.bottom - sh - 8).max(wa.top + 8));
            {
                let mut st = cell.borrow_mut();
                if new_dpi > 10.0 {
                    st.dpi = new_dpi;
                    if let Some(ref rt) = st.rt {
                        rt.SetDpi(new_dpi, new_dpi);
                    }
                    st.release_backbuffer();
                }
            }
            let _ = SetWindowPos(
                hwnd,
                HWND::default(),
                sx,
                sy,
                sw,
                sh,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            let _ = InvalidateRect(hwnd, None, false);
            return LRESULT(0);
        }
        WM_PAINT => {
            cell.borrow_mut().paint();
            return LRESULT(0);
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as i16) as i32;
            let mut st = cell.borrow_mut();
            if st.max_log_scroll > 0 && delta != 0 {
                // Smooth sub-detent Precision Touchpad scrolling (never truncates |delta| < 120 to 0!)
                let step = {
                    let s = (delta * 32) / 120;
                    if s == 0 { delta.signum() * 4 } else { s }
                };
                let next = (st.log_scroll - step).clamp(0, st.max_log_scroll);
                if next != st.log_scroll {
                    st.log_scroll = next;
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let px = (lparam.0 & 0xFFFF) as i16 as f32;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let mut st = cell.borrow_mut();
            let scale = (st.dpi / 96.0).max(1.0);
            let x = (px / scale).round() as i32;
            let y = (py / scale).round() as i32;
            if !st.tracking_mouse {
                st.tracking_mouse = true;
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut tme);
            }
            let mut ht = None;
            for i in 0..3 {
                if pt_in_rect(st.toggle_rects[i], x, y) {
                    ht = Some(i);
                    break;
                }
            }
            let hb = if pt_in_rect(st.btn_picker, x, y) {
                Some(0)
            } else if pt_in_rect(st.btn_clear_custom, x, y) {
                Some(1)
            } else if pt_in_rect(st.btn_update, x, y) {
                Some(2)
            } else if pt_in_rect(st.btn_settings, x, y) {
                Some(3)
            } else if pt_in_rect(st.btn_close, x, y) {
                Some(4)
            } else {
                None
            };
            if ht != st.hover_toggle || hb != st.hover_btn {
                st.hover_toggle = ht;
                st.hover_btn = hb;
                let _ = InvalidateRect(hwnd, None, false);
            }
            return LRESULT(0);
        }
        WM_MOUSELEAVE => {
            let mut st = cell.borrow_mut();
            st.tracking_mouse = false;
            if st.hover_toggle.is_some() || st.hover_btn.is_some() {
                st.hover_toggle = None;
                st.hover_btn = None;
                let _ = InvalidateRect(hwnd, None, false);
            }
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => {
            let px = (lparam.0 & 0xFFFF) as i16 as f32;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let mut st = cell.borrow_mut();
            let scale = (st.dpi / 96.0).max(1.0);
            let x = (px / scale).round() as i32;
            let y = (py / scale).round() as i32;
            for i in 0..3 {
                if pt_in_rect(st.toggle_rects[i], x, y) {
                    match i {
                        0 => {
                            if !st.host.is_empty() {
                                if !st.global_adblock {
                                    st.global_adblock = true;
                                    st.site_enabled = true;
                                } else {
                                    st.site_enabled = !st.site_enabled;
                                }
                            }
                        }
                        1 => st.global_adblock = !st.global_adblock,
                        2 => st.sponsorblock = !st.sponsorblock,
                        _ => {}
                    }
                    let _ = InvalidateRect(hwnd, None, false);
                    return LRESULT(0);
                }
            }
            if pt_in_rect(st.btn_picker, x, y) && !st.host.is_empty() {
                // Ensure AdBlock is active on this site if the user explicitly picks an element to hide
                if !st.global_adblock {
                    st.global_adblock = true;
                }
                if !st.site_enabled {
                    st.site_enabled = true;
                }
                st.start_picker = true;
                st.done = true;
                return LRESULT(0);
            }
            if pt_in_rect(st.btn_clear_custom, x, y) {
                st.open_custom_filters = true;
                st.done = true;
                return LRESULT(0);
            }
            if pt_in_rect(st.btn_update, x, y) {
                st.start_filter_update();
                return LRESULT(0);
            }
            if pt_in_rect(st.btn_settings, x, y) {
                st.open_full_settings = true;
                st.done = true;
                return LRESULT(0);
            }
            if pt_in_rect(st.btn_close, x, y) {
                st.done = true;
                return LRESULT(0);
            }
            return LRESULT(0);
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            if vk == VK_ESCAPE.0 || vk == VK_RETURN.0 {
                cell.borrow_mut().done = true;
                return LRESULT(0);
            }
        }
        WM_CLOSE => {
            cell.borrow_mut().done = true;
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HistoryDialogAction {
    None,
    Navigate(String, bool),
}

pub fn show_history_dialog(
    owner: HWND,
    history: &mut crate::history::BrowsingHistory,
) -> HistoryDialogAction {
    struct HistModel {
        rows: Vec<crate::history::HistoryEntry>,
        last_q: String,
        action: HistoryDialogAction,
    }
    let model = Rc::new(RefCell::new(HistModel {
        rows: history.suggest("", 400),
        last_q: String::new(),
        action: HistoryDialogAction::None,
    }));
    let hist_cell = Rc::new(RefCell::new(history as *mut crate::history::BrowsingHistory));
    let handles = Rc::new(RefCell::new([HWND::default(); 3])); // [e_search, lbl_count, lb]

    unsafe fn refresh_hist_lb(
        hist_ptr: *mut crate::history::BrowsingHistory,
        model: &Rc<RefCell<HistModel>>,
        e_search: HWND,
        lbl_count: HWND,
        lb: HWND,
        keep_sel: Option<usize>,
    ) {
        let q = get_ctl_text(e_search);
        let rows = (*hist_ptr).suggest(&q, 400);
        let labels: Vec<String> = rows
            .iter()
            .map(|e| {
                let title = if e.title.trim().is_empty() {
                    crate::history::clean_url_display(&e.url)
                } else {
                    e.title.as_str()
                };
                format!(
                    "[{}×]  {}  —  {}",
                    e.visit_count,
                    title,
                    crate::history::clean_url_display(&e.url)
                )
            })
            .collect();
        {
            let mut m = model.borrow_mut();
            m.last_q = q;
            m.rows = rows;
        }
        let _ = SendMessageW(lb, LB_RESETCONTENT, WPARAM(0), LPARAM(0));
        for l in &labels {
            let w = to_wide(l);
            let _ = SendMessageW(lb, LB_ADDSTRING, WPARAM(0), LPARAM(w.as_ptr() as isize));
        }
        if !labels.is_empty() {
            let sel = keep_sel.unwrap_or(0).min(labels.len() - 1);
            let _ = SendMessageW(lb, LB_SETCURSEL, WPARAM(sel), LPARAM(0));
        }
        let header = format!(
            "Trang đã truy cập ({} mục · Ưu tiên truy cập nhiều lên trên):",
            labels.len()
        );
        let wh = to_wide(&header);
        let _ = SetWindowTextW(lbl_count, PCWSTR(wh.as_ptr()));
    }

    let m_build = model.clone();
    let hc_build = hist_cell.clone();
    let h_build = handles.clone();
    let m_cmd = model.clone();
    let hc_cmd = hist_cell.clone();
    let h_cmd = handles.clone();

    let _ = run_modal_dialog(
        owner,
        "Lịch sử duyệt web · RustHub",
        660,
        480,
        vec![1, 2],
        vec![],
        move |dlg, font| unsafe {
            mk_label(
                dlg,
                font,
                "Tìm kiếm trong lịch sử (tên trang, tên miền, URL):",
                20,
                16,
                580,
                20,
            );
            let e_search = mk_edit(dlg, font, 101, "", 20, 40, 606, 28);

            let sc = modal_scale(dlg);
            let cls_static = to_wide("STATIC");
            let init_lh = to_wide("Trang đã truy cập:");
            let lbl_count = CreateWindowExW(
                Default::default(),
                PCWSTR(cls_static.as_ptr()),
                PCWSTR(init_lh.as_ptr()),
                WS_CHILD | WS_VISIBLE,
                sc_px(20, sc),
                sc_px(76, sc),
                sc_px(606, sc),
                sc_px(20, sc),
                dlg,
                HMENU(102usize as *mut _),
                None,
                None,
            )
            .unwrap_or_default();
            let _ = SendMessageW(lbl_count, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
            record_modal_child(dlg, lbl_count, 20, 76, 606, 20);

            let cls_lb = to_wide("LISTBOX");
            let lb = CreateWindowExW(
                Default::default(),
                PCWSTR(cls_lb.as_ptr()),
                PCWSTR::null(),
                WS_CHILD
                    | WS_VISIBLE
                    | WS_BORDER
                    | WS_VSCROLL
                    | WS_HSCROLL
                    | WS_TABSTOP
                    | WINDOW_STYLE(LBS_NOTIFY as u32),
                sc_px(20, sc),
                sc_px(100, sc),
                sc_px(606, sc),
                sc_px(282, sc),
                dlg,
                HMENU(103usize as *mut _),
                None,
                None,
            )
            .unwrap_or_default();
            let _ = SendMessageW(lb, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
            record_modal_child(dlg, lb, 20, 100, 606, 282);

            mk_owner_btn(dlg, font, 1, "Mở URL", 20, 396, 98, 32);
            mk_owner_btn(dlg, font, 201, "Mở tab mới", 126, 396, 112, 32);
            mk_owner_btn(dlg, font, 202, "Xóa mục", 246, 396, 96, 32);
            mk_owner_btn(dlg, font, 203, "Xóa tất cả", 350, 396, 106, 32);
            mk_owner_btn(dlg, font, 2, "Đóng", 538, 396, 88, 32);

            *h_build.borrow_mut() = [e_search, lbl_count, lb];
            refresh_hist_lb(*hc_build.borrow(), &m_build, e_search, lbl_count, lb, Some(0));
        },
        move |_dlg, id, done, accepted| unsafe {
            let [e_search, lbl_count, lb] = *h_cmd.borrow();
            let hist_ptr = *hc_cmd.borrow();
            match id {
                101 => {
                    let cur_q = get_ctl_text(e_search);
                    if cur_q != m_cmd.borrow().last_q {
                        refresh_hist_lb(hist_ptr, &m_cmd, e_search, lbl_count, lb, Some(0));
                    }
                }
                1 | 201 => {
                    let new_tab = id == 201;
                    let idx = SendMessageW(lb, LB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
                    let sel_url = if idx >= 0 {
                        m_cmd.borrow().rows.get(idx as usize).map(|e| e.url.clone())
                    } else {
                        m_cmd.borrow().rows.first().map(|e| e.url.clone())
                    };
                    if let Some(u) = sel_url {
                        m_cmd.borrow_mut().action = HistoryDialogAction::Navigate(u, new_tab);
                        *done = true;
                        *accepted = true;
                    }
                }
                202 => {
                    let idx = SendMessageW(lb, LB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
                    if idx >= 0 {
                        let url_opt = m_cmd.borrow().rows.get(idx as usize).map(|e| e.url.clone());
                        if let Some(u) = url_opt {
                            (*hist_ptr).remove_url(&u);
                            refresh_hist_lb(
                                hist_ptr,
                                &m_cmd,
                                e_search,
                                lbl_count,
                                lb,
                                Some(idx as usize),
                            );
                        }
                    }
                }
                203 => {
                    (*hist_ptr).clear();
                    refresh_hist_lb(hist_ptr, &m_cmd, e_search, lbl_count, lb, None);
                }
                2 => {
                    *done = true;
                }
                _ => {}
            }
        },
    );

    let act = model.borrow().action.clone();
    act
}
