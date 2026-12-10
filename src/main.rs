#![windows_subsystem = "windows"]

mod adblock;
mod app;
mod audio;
mod config;
mod d2d;
mod dialogs;
mod dock;
mod favicon;
mod history;
mod messenger;
mod monitor;
mod preview;
mod sponsorblock;
mod store;
mod sys;
mod tray;
mod webview;

use app::{HubApp, HUB_CLASS_NAME};
use sys::{
    cleanup_old_hotswap_binaries, enable_dark_mode_menus, set_process_aumid, to_wide,
    APP_USER_MODEL_ID,
};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, LPARAM, WPARAM};
use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, IsIconic, IsWindowVisible, SendMessageTimeoutW, SetForegroundWindow, ShowWindow,
    SMTO_ABORTIFHUNG, SMTO_BLOCK, SW_RESTORE, SW_SHOW, WM_COPYDATA,
};

fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = OleInitialize(None);
    }

    set_process_aumid(APP_USER_MODEL_ID);
    enable_dark_mode_menus();
    cleanup_old_hotswap_binaries();

    let args: Vec<String> = std::env::args().skip(1).collect();
    let allow_multi = args.iter().any(|a| a.eq_ignore_ascii_case("--multi"));
    let file_args: Vec<String> = args
        .into_iter()
        .filter(|a| {
            !a.eq_ignore_ascii_case("--multi")
                && !a.to_ascii_lowercase().starts_with("--udf=")
        })
        .collect();

    // Per-session single-instance guard + handoff via WM_COPYDATA (Local\ works across Fast User Switching / RDP sessions)
    let _mutex = if !allow_multi {
        let mname = to_wide("Local\\RustHub_SingleInstance_v1");
        unsafe {
            let m = CreateMutexW(None, true, PCWSTR(mname.as_ptr())).ok();
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let cls_w = to_wide(HUB_CLASS_NAME);
                let existing = FindWindowW(PCWSTR(cls_w.as_ptr()), PCWSTR::null())
                    .or_else(|_| {
                        let title_w = to_wide("RustHub");
                        FindWindowW(PCWSTR::null(), PCWSTR(title_w.as_ptr()))
                    });
                if let Ok(hwnd) = existing {
                    if IsIconic(hwnd).as_bool() {
                        let _ = ShowWindow(hwnd, SW_RESTORE);
                    } else if !IsWindowVisible(hwnd).as_bool() {
                        let _ = ShowWindow(hwnd, SW_SHOW);
                    }
                    let _ = SetForegroundWindow(hwnd);
                    let payload = file_args.join("\n");
                    let bytes = payload.as_bytes();
                    let cds = COPYDATASTRUCT {
                        dwData: 1,
                        cbData: bytes.len() as u32,
                        lpData: bytes.as_ptr() as *mut _,
                    };
                    let mut res = 0usize;
                    let _ = SendMessageTimeoutW(
                        hwnd,
                        WM_COPYDATA,
                        WPARAM(0),
                        LPARAM(&cds as *const _ as isize),
                        SMTO_ABORTIFHUNG | SMTO_BLOCK,
                        1500,
                        Some(&mut res),
                    );
                }
                OleUninitialize();
                return;
            }
            m
        }
    } else {
        None
    };

    HubApp::run(file_args);

    unsafe {
        OleUninitialize();
    }
}
