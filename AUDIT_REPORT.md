# Báo Cáo Hiện Trạng RustHub v6.0 — Sau 33 Vòng Blind Audit & Tối Ưu Độc Lập (`AUDIT_CLEAN`)

- **Ngày lập báo cáo:** 2026-12-07
- **Phiên bản:** `RustHub v6.0.0` (`rust-hub`)
- **Nền tảng mục tiêu:** Windows 11 x64 (`Win32` + `Direct2D/DirectWrite` + `Shared WebView2`)
- **Quy mô mã nguồn:** 16 file Rust (`build.rs` + 15 module dưới `src/`) · **23,552 dòng code** · **4 dependency trực tiếp** (`windows`, `windows-core`, `webview2-com`, `serde`/`serde_json`)
- **Phương pháp kiểm định:** **33 vòng Blind Independent QA & Performance Audit** chia làm 3 đợt (mỗi vòng khởi tạo một sub-agent kiểm định độc lập từ con số 0, **không gợi ý, không truyền lịch sử lỗi cũ** — chạy liên tục đến khi vòng độc lập mới nhất xác nhận **`AUDIT_CLEAN: 0 real issues found`**).

---

## 1. Tóm Tắt Điều Hành (Executive Summary)

Qua 3 đợt kiểm định mù độc lập (**Đợt 1:** Round 1–9 với `140` lỗi; **Đợt 2:** Round 11–22 với `91` lỗi -> `AUDIT_CLEAN` tại Round 22; **Đợt 3:** Round 23–33 với `47` lỗi -> `AUDIT_CLEAN` tại Round 33), tổng cộng **278 lỗi / nút thắt thực tế** đã được phát hiện, vá triệt để và xác minh bằng `cargo test --release` (**6/6 pass**), `cargo build --release` (**0 warnings · 0 errors**), chạy thực tế (`--multi` smoke test) và Windows Defender deep scan (**0 threats**).

| Chỉ số kiểm chứng (Đo trực tiếp trên `C:\Users\nctvi\RustHub\RustHub.exe`) | Kết quả đo được |
| --- | --- |
| **Kích thước `RustHub.exe` (có icon 16..256px + PE manifest)** | **`1,185,792 bytes` (`1.13 MB`)** (stripped, LTO, `opt-level = "s"`) |
| **Kích thước `WebView2Loader.dll` đi kèm** | **`165,968 bytes`** (tự động copy bởi `build.rs`) |
| **SHA-256 (`RustHub.exe`)** | `DDB90A59C4878A5909E00003FDF51A6A539AC34D4586999C1C165CA0B90C06F7` |
| **Compiler (`cargo build --release`)** | **`0 warnings · 0 errors`** |
| **Unit & Integration Tests (`cargo test --release`)** | **`6/6 passed`** (AdBlock whitelist/cosmetic, Unread parser, UNC normalization, Job Object detach, SponsorBlock live, AdBlock 6/6 lists + opt-in `$popup` + 0 `$` leak) |
| **RAM Idle thực tế (`--multi` 3s smoke test)** | **`10.26 MB` Private · `13.99 MB` Working Set** (`0.109s` CPU, `0 MB` host GPU VRAM) |
| **Tốc độ bộ lọc AdBlock (6 nguồn, 20,000 checks)** | **`0.346 µs / check`** (`59,104` network + `18,709` cosmetic = `77,813` rules) |
| **Windows Defender Deep Scan (`MpCmdRun -ScanType 3`)** | **`0 threats`** (`DEFENDER_EXIT=0`) |
| **Kết quả Blind Audit Vòng 33 (Cuối cùng)** | **`AUDIT_CLEAN: 0 real issues found`** |

---

## 2. Tính Năng Mới & Tối Ưu Hóa Đợt 3 (AdBlock Shield + fMess/Social + RAM/CPU)

### 2.1. Biểu Tượng Khiên Chặn Quảng Cáo (AdBlock Shield), Bộ Đếm & Bảng Công Cụ Chuyên Sâu
- **Biểu tượng Khiên vector trên TabBar (`src/d2d.rs`):** Hiện trực tiếp cho tab WebView2 đang mở với màu xanh ngọc + số lượng quảng cáo/tracker đã chặn trên tab (`0..99+`), tự chuyển trạng thái gạch chéo `Tắt` khi tên miền nằm trong Whitelist hoặc AdBlock toàn cục đang tắt; tích hợp trailing-edge repaint flush (`TIMER_ADBLOCK_BADGE`, `280 ms`) bảo đảm số đếm không bao giờ kẹt sau các đợt chặn dồn dập.
- **Bảng Công Cụ AdBlock Software Direct2D (`src/dialogs.rs`, `0 MB` GPU VRAM, `PerMonitorV2`):**
  - Thống kê trực quan: số QC đã chặn trên **tab hiện tại**, tổng **phiên chạy**, và tổng **số luật bộ lọc (`77,813`)** + chế độ lọc (`FastTargeted` / `FullAbp`).
  - Công tắc **Bật/Tắt riêng cho tên miền hiện tại (Whitelist theo subdomain)**, **Chặn quảng cáo toàn cục**, và **YouTube SponsorBlock**.
  - **Chọn ẩn phần tử (Element Picker):** Tấm chắn tương tác hỗ trợ cả `<iframe>` quảng cáo khác nguồn, tạo CSS selector chặt + lọc chống CSS injection + kiểm tra `args.Source()` & cờ one-shot `picker_armed` chống script trang web tự chèn rule, hủy nhanh bằng `Esc` hoặc chuột phải.
  - **Xóa quy tắc tự ẩn của trang**, **Cập nhật 6 bộ lọc trực tiếp** (tự động phát `WM_ADBLOCK_ENGINE_READY` áp luật mới ngay cả khi đóng bảng giữa chừng), **Nhật ký mục vừa chặn** cuộn mượt Precision Touchpad, và lối tắt mở **Cài đặt đầy đủ**.
- **Chặn sớm & chuẩn đặc tả ABP/uBO (`src/adblock.rs`, `src/webview.rs`):** Tiêm CSS ẩn phần tử ngay từ `ICoreWebView2_2::add_DOMContentLoaded` (loại bỏ nhấp nháy quảng cáo nhiều giây khi tải trang), phát từng rule CSS độc lập tránh hỏng cả gói khi một selector lỗi, từ chối `:has(:has(...))` lồng nhau, và chuẩn hóa `$popup`/`$popunder`/`$all` opt-in để không bao giờ chặn nhầm link `target="_blank"` hợp lệ do người dùng bấm (như `||meta.vn^$third-party`).

### 2.2. Tối Ưu Đặc Biệt Cho `fMess`, App Chat/Social & Thông Báo Đa Nền Tảng
- **Bảo vệ độ mượt `fMess` & app `Social` (`sleep_policy == "Never"`):** Miễn giới hạn CPU nền 15% và miễn `EmptyWorkingSet` cho `fMess`/app chat luôn thức, giúp nhận tin nhắn, gõ phím, cuộn hội thoại tức thì không khựng hay trễ push.
- **Thông báo & Huy hiệu tin chưa đọc đồng bộ toàn Hub (`src/dock.rs`, `src/d2d.rs`, `src/tray.rs`, `src/sys.rs`, `src/webview.rs`):**
  - Bộ phân tích tiêu đề hỗ trợ Unicode (`.to_lowercase()`) nhận diện `(N)` và cụm từ thông báo chưa đọc (`fMess`, Messenger, Facebook, Instagram, Threads...) -> hiển thị **huy hiệu đỏ (`1..9+`) / chấm đỏ** ngay trên tab, tự động cập nhật **tooltip System Tray**, và nhấp nháy nhẹ thanh tác vụ Windows (`FLASHW_TRAY | FLASHW_TIMERNOFG`) khi Hub đang ở nền.
  - **Bấm thông báo tự mở đúng tab:**
    - App native (`fMess`...): Ẩn đồng bộ `SW_HIDE` trước khi ẩn khay + `check_self_unhidden` + `WM_FG_CHANGED` bắt chính xác khoảnh khắc app con tự hiện lại khi người dùng bấm Windows Toast, lập tức khôi phục RustHub và chuyển đúng sang tab `fMess`.
    - App WebView2 (`Messenger`, `Facebook`, `YouTube`...): Tự động cấp quyền Notification HTTPS giới hạn chặt theo đúng `app_origin_host` của tab (cập nhật động khi đổi URL trong Edit App) + wrapper `Notification.onclick` gửi `WM_WEBVIEW_FOCUS_TAB` mở ngay tab phát thông báo.

### 2.3. Cải Thiện RAM & CPU Cho Shared WebView2 (YouTube) & Child WebView2 (`fMess`)
- **Mốc đo thực tế trước tối ưu (khi đang xem YouTube trực tiếp trên máy người dùng):**
  - `RustHub.exe` (host): `0.00% CPU`, `12.6 MB` WS / `29.0 MB` Private.
  - `msedgewebview2.exe` (YouTube đang phát): `browser` `46.3 MB` WS · `gpu-process` `5.47%` 1-core (`34.6 MB` WS / `249.3 MB` Private) · `renderer` `8.59%` 1-core (`393.9 MB` WS / `470.5 MB` Private) — trước đây dùng `--num-raster-threads=4`, `--js-flags=--max-old-space-size=512`, không giới hạn media cache và vẫn bật nhiều tính năng Edge thừa.
- **Tối ưu đã áp dụng cho Shared WebView2 & Child Tauri/WebView2 (`fMess`, `Spotifast`):**
  - Tắt triệt để các module Edge thừa (`msEdgeReadAloud`, `msEdgeWorkspaces`, `msEdgeSplitScreen`, `msEdgeDrop`, `msEdgeWallet`, `msEdgeHubApps`, `msWebOOUI`, `msPdfOOUI`, `LensOverlay`) + `--disable-extensions --disable-default-apps --disable-client-side-phishing-detection --disable-speech-api --no-first-run`.
  - Giới hạn hợp lý raster/cache/V8 heap: `--num-raster-threads=2`, `--disk-cache-size=160 MB`, `--media-cache-size=64 MB` (`48 MB` cho child WebView2), `--js-flags=--max-old-space-size=384` (trần V8 nhẹ hơn 25% mà vẫn giữ mượt YouTube 4K60/SPA).
  - Thêm `IntersectionObserver` tự động tạm dừng các `<video>` preview tự phát khi cuộn ngoài màn hình trên YouTube Home/Feed/Search (không đụng `#movie_player`, `#shorts-player`, hay PiP).
  - Chuyển toàn bộ lưu favicon WebView2 sang nền (0 disk I/O trên UI thread), chống ghi đè icon sạch bằng chấm đỏ unread, và chỉ xóa đúng khóa `web:{host}` thay vì xóa toàn bộ cache D2D.
  - **Host `RustHub.exe` sau tối ưu (`--multi` 3s):** giảm còn **`10.26 MB` Private / `13.99 MB` Working Set** (`0 MB` GPU VRAM host).

---

## 3. Diễn Tiến Đợt 3: 11 Vòng Blind Audit Độc Lập Liên Tiếp (Round 23 → Round 33 · 47 Lỗi Đã Vá)

| Vòng | Tổng lỗi | P0 | P1 | P2 | Trọng tâm các lỗi & nút thắt đã xử lý triệt để |
| :---: | :---: | :---: | :---: | :---: | --- |
| **Round 23** | **8** | 0 | 4 | 4 | Chặn lỗ hổng Element Picker (`picker_armed` + verify `args.Source()`); giữ `WS_VISIBLE` không lộ khi đóng/tách; tách COM call khỏi `RefCell` trong `WM_ADBLOCK_ENGINE_READY` & `WM_WEBVIEW_COSMETIC_PICKED`; bảo vệ `dialog_open` khi tab native launch xong giữa modal; cập nhật ghi chú V8 384 MB & đồng bộ `filters_updated` từ Settings; tự co vùng log AdBlock panel ở màn hình thấp (`768p@150%`/`1080p@200%`) |
| **Round 24** | **6** | 0 | 2 | 4 | Chặn ghi đè host đang tải lúc SPA redirect; khóa đồng bộ `PostScriptAction::Reload` sau `AddScriptToExecuteOnDocumentCreated`; giữ `pending_live_opts` khi tab đang ngủ trong `refresh_cosmetic_only_rc`; cô lập hoàn toàn ngoại lệ CSS theo host + chống selector phá vỡ gốc (`html`/`body`/`*`); fix `WM_LBUTTONDBLCLK` nuốt cú click nhanh; sửa `was_minimized` sau `restore_from_tray` |
| **Round 25** | **4** | 0 | 1 | 3 | Thêm `audio_scan_gen` chặn snapshot WASAPI cũ ghi đè thao tác Mute/Auto-Mute vừa bấm; chống race `WM_RUN_MODAL` khi chuyển tiếp từ AdBlock panel sang Settings; sửa `check_self_unhidden` khi ẩn khay bằng `SW_HIDE` đồng bộ cho cửa sổ không treo; chuẩn hóa `.to_lowercase()` Unicode & giới hạn fallback cụm từ cho tab `Social` |
| **Round 26** | **5** | 0 | 2 | 3 | Sửa `scaled_crop_px` theo DPI màn hình đích khi chuyển màn hình; loại bỏ quét `.exe` đồng bộ trên UI thread trong `attach_existing_window`; thêm `yt-player-updated` bind SponsorBlock; nâng cấp Element Picker bằng overlay shield hỗ trợ `<iframe>` khác nguồn & nuốt pointer/mouse capture-phase; sửa `AdblockPanel` cuộn log mượt theo Precision Touchpad |
| **Round 27** | **6** | 0 | 2 | 4 | Bảo đảm cập nhật 6 bộ lọc AdBlock vẫn bắn `WM_ADBLOCK_ENGINE_READY` về Hub khi đóng panel sớm; tự chữa `poll_health` khi tab native đang active bị ẩn nhầm; vá `is_host_adblock_whitelisted` khớp chính xác subdomain (`m.youtube.com` <-> `youtube.com`); tách từng rule CSS riêng biệt không để 1 selector hỏng vô hiệu cả gói; chặn `:has(:has(...))` lồng sâu; khóa quyền Notification đúng `app_origin_host` |
| **Round 28** | **4** | 0 | 0 | 4 | Sửa `WM_DPICHANGED` cho `AdblockPanelState` clamp trong work-area; dọn nhân đôi `pending_slots.clear()` khi release env; bổ sung `adblock_btn` & hover tooltip cho Khiên AdBlock; đồng bộ lại `unread` badge & tray tooltip sau khi đóng/tách tab hoặc đổi cấu hình |
| **Round 29** | **2** | 0 | 1 | 1 | Bảo toàn focus bàn phím khi Alt+Tab khôi phục từ thu nhỏ; thêm guard tránh leak/race khi đóng tab Web ngay giữa quá trình khởi tạo |
| **Round 30** | **3** | 0 | 1 | 2 | Sửa chuẩn ABP/uBO cho `RES_POPUP` là opt-in (`$popup`/`$popunder`/`$all`, không chặn nhầm link `target="_blank"` từ rule subresource như `||meta.vn^$third-party`); bật wrap + ellipsis trimming cho body của Tab Hover Preview (`src/preview.rs`); thêm trailing-edge timer `TIMER_ADBLOCK_BADGE` (`280 ms`) bảo đảm số đếm trên Khiên không bao giờ kẹt sau burst chặn |
| **Round 31** | **4** | 0 | 1 | 3 | Chặn `WM_CLOSE` trên Hub khi đang mở modal dialog/menu & bảo vệ `torn_down` sau modal (kèm guard `quit_code` ở 3 vòng lặp modal); chuyển lưu favicon WebView2 sang nền không ghi đè logo sạch bằng chấm đỏ unread & chỉ invalidate đúng `web:{host}`; ẩn đồng bộ app native trước khi xóa `GW_OWNER` & trả focus về Hub khi đóng tab cuối; giữ `WPF_RESTORETOMAXIMIZED` khi thoát HTML5 fullscreen lúc Hub đang thu nhỏ |
| **Round 32** | **5** | 0 | 0 | 5 | Kiểm tra đổi video trước `!segments.length` trong SponsorBlock `onTimeUpdate` + móc vào `playerObs`; bổ sung cache fast-path 0-thread + pool 4 worker gom mới nhất (không rớt Shorts) + timeout WinHTTP 5s cho SponsorBlock; bổ sung `WM_DPICHANGED` cho 3 form modal Win32; cập nhật động `app_origin_host` khi sửa URL tab Web đang mở; chuẩn hóa đường dẫn UNC (`\\?\UNC\` -> `\\`) khi tìm/gắn cửa sổ & tiến trình |
| **Round 33** | **0** | **0** | **0** | **0** | **`AUDIT_CLEAN: 0 real issues found`** — Xác nhận sạch toàn bộ `Cargo.toml`, `build.rs` và 15 module dưới `src/` |
| **Tổng Đợt 3** | **47** | **0** | **14** | **33** | **Hội tụ sạch về 0 lỗi thực tế sau 11 vòng kiểm định mù liên tiếp** |

*(Lũy kế toàn dự án: Đợt 1 Round 1–9 vá `140` lỗi + Đợt 2 Round 11–22 vá `91` lỗi + Đợt 3 Round 23–33 vá `47` lỗi = **278 lỗi thực tế đã vá** qua 33 vòng kiểm định độc lập).*

---

## 4. Trạng Thái Cuối Cùng

- **Triển khai sạch:** `C:\Users\nctvi\RustHub\RustHub.exe` (`1.13 MB`, `1,185,792 bytes`) + `WebView2Loader.dll` (`165,968 bytes`).
- **Kiểm định bảo mật & tính toàn vẹn:** `cargo test --release` **6/6 pass**, `cargo build --release` **0 warnings / 0 errors**, Windows Defender **0 threats**, Round 33 Blind Audit **`AUDIT_CLEAN: 0 real issues found`**.
