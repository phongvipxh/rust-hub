# Báo Cáo Hiện Trạng RustHub v6.0 — Sau 42 Vòng Blind Audit & Tối Ưu Độc Lập (`AUDIT_CLEAN`)

- **Ngày lập báo cáo:** 2026-12-07
- **Phiên bản:** `RustHub v6.0.0` (`rust-hub`)
- **Nền tảng mục tiêu:** Windows 11 x64 (`Win32` + `Direct2D/DirectWrite` + `Shared WebView2`)
- **Quy mô mã nguồn:** 17 file Rust (`build.rs` + 16 module dưới `src/`, bổ sung `src/messenger.rs`) · **27,641 dòng code** · **4 dependency trực tiếp** (`windows`, `windows-core`, `webview2-com`, `serde`/`serde_json`)
- **Phương pháp kiểm định:** **42 vòng Blind Independent QA & Performance Audit** chia làm 4 đợt (mỗi vòng khởi tạo một sub-agent kiểm định độc lập từ con số 0, **không gợi ý, không truyền lịch sử lỗi cũ** — chạy liên tục đến khi vòng độc lập mới nhất xác nhận **`AUDIT_CLEAN: 0 real issues found`**).

---

## 1. Tóm Tắt Điều Hành (Executive Summary)

Qua 4 đợt kiểm định mù độc lập (**Đợt 1:** Round 1–9 với `140` lỗi; **Đợt 2:** Round 11–22 với `91` lỗi -> `AUDIT_CLEAN` tại Round 22; **Đợt 3:** Round 23–33 với `47` lỗi -> `AUDIT_CLEAN` tại Round 33; **Đợt 4 — Messenger Desktop Mode + Gỡ `fMess` + Tối ưu ngôn ngữ & Shared WebView2:** Round 34–42 với `20` lỗi -> `AUDIT_CLEAN` tại Round 42), tổng cộng **298 lỗi / nút thắt thực tế** đã được phát hiện, vá triệt để và xác minh bằng `node --check`, `cargo test --release` (**11/11 pass**), `cargo build --release` (**0 warnings · 0 errors**), chạy thực tế (`--multi` smoke test) và Windows Defender deep scan (**0 threats**).

| Chỉ số kiểm chứng (Đo trực tiếp trên `C:\Users\nctvi\RustHub\RustHub.exe`) | Kết quả đo được |
| --- | --- |
| **Kích thước `RustHub.exe` (có icon 16..256px + PE manifest + Messenger engine)** | **`1,356,800 bytes` (`1.29 MB`)** (stripped, LTO, `opt-level = "s"`) |
| **Kích thước `WebView2Loader.dll` đi kèm** | **`165,968 bytes`** (tự động copy bởi `build.rs`) |
| **SHA-256 (`RustHub.exe`)** | `8A929079D8EE60AA3DB87D24523294D83631AEB7AA8182012BD04672E43CD289` |
| **Compiler (`cargo build --release`)** | **`0 warnings · 0 errors`** |
| **Unit & Integration Tests (`cargo test --release`)** | **`11/11 passed`** (AdBlock whitelist/cosmetic, Legacy `fMess` -> Shared Messenger migration, WebView2 Vietnamese locale sync, Messenger URL/link/script engine, Unread parser, UNC normalization, Job Object detach, SponsorBlock live, AdBlock 6/6 lists) |
| **RAM Idle thực tế (`--multi` 3s smoke test)** | **`11.88 MB` Private · `19.00 MB` Working Set** (`140.6 ms` CPU, `0 MB` host GPU VRAM) |
| **Tốc độ bộ lọc AdBlock (6 nguồn, 20,000 checks)** | **`0.346 µs / check`** (`59,261` network + `18,709` cosmetic = `77,970` rules) |
| **Windows Defender Deep Scan (`MpCmdRun -ScanType 3`)** | **`0 threats`** (`DEFENDER_EXIT=0`) |
| **Kết quả Blind Audit Vòng 42 (Cuối cùng)** | **`AUDIT_CLEAN: 0 real issues found`** |

---

## 2. Đợt 4: Messenger Desktop Mode Trong Shared WebView2 & Loại Bỏ Hoàn Toàn `fMess`

### 2.1. Messenger WebView2 Chuẩn Desktop (Đủ Tính Năng `fMess`, Nhẹ Hơn ~350–450 MB RAM)
- **Dùng chung 1 nhân Chromium + 100% cookie đăng nhập với Facebook:** Mở `https://www.facebook.com/messages/` trong cùng `SharedWebView2` (`src/messenger.rs` chỉ tiêm vào tab Messenger chuyên dụng, không ảnh hưởng tab News Feed `facebook.com`), tự ánh xạ logo chuẩn Messenger (`www.messenger.com.icon`) mà không bao giờ ghi đè `www.facebook.com.icon`.
- **Kiến trúc hướng sự kiện siêu nhẹ:** Không chạy timer polling 1s, không tải code macOS/WebKit thừa, giảm một nửa tải pre-warm E2EE LightSpeed (top 6 hội thoại) và chỉ gắn listener `wheel` khi cửa sổ xem ảnh đang mở.
- **Đầy đủ tính năng desktop:**
  1. **Giao diện Desktop gọn cạnh-tới-cạnh:** Ẩn thanh top bar 56px của Facebook, bỏ bo góc/bóng card, thêm đường phân chia 1px, chỉnh gọn nút đóng photo/video viewer, hỗ trợ cuộn overlay 6px mượt GPU, bật/tắt sống không cần tải lại trang.
  2. **Kéo đổi độ rộng cột Chat List & Details** (lưu `localStorage`, nhấp đúp để khôi phục mặc định).
  3. **Ghim hội thoại (Pinned Chats):** Hỗ trợ đồng bộ ghim từ di động (`cr:34927` + `MWLSPinnedThreadUtils`) kết hợp ghim cục bộ theo tài khoản, chèn trực tiếp mục **Ghim / Bỏ ghim / Di chuyển ghim** vào menu `⋯` & chuột phải.
  4. **Trình xem ảnh Zoom & Pan:** `Ctrl+Cuộn` / pinch tới 8×, nhấp đúp 2.5×, kéo chuột để di chuyển (an toàn cả khi nhả chuột ngoài cửa sổ hoặc nhấn `Esc`).
  5. **Thao tác chat tốc độ cao:** Tự động focus ô nhập tin khi chuyển hội thoại, **nhấp đúp khoảng trống trên dòng tin nhắn để Trả lời (Reply)**, menu chuột phải chuẩn cho cả hội thoại & bong bóng tin nhắn, phím tắt `Ctrl+K` (tìm), `Ctrl+N` (tin mới), `Ctrl+Shift+[` / `]` (chuyển hội thoại), `Esc` (hủy ghi âm/thoát zoom), tắt kiểm tra chính tả tiếng Anh mặc định cho tiếng Việt.
  6. **Âm báo & Thông báo Desktop tách bạch:** Tách chuông báo qua `Web Audio API` (tự suspend sau khi phát xong -> không chiếm Windows SMTC và không kích hoạt Auto-Mute tab nhạc), tự động xin quyền `Notification` hợp lệ ngay trên profile mới, đếm tin chưa đọc **chính xác theo hội thoại không tắt thông báo** (`messenger_unread` -> huy hiệu đỏ tab + tooltip khay + nháy taskbar), bấm thông báo mở ngay đúng hội thoại; link Facebook không phải chat tự mở ra trình duyệt ngoài.
  7. **Bộ công cụ Quyền riêng tư (bật/tắt sống bằng chuột phải lên tab Messenger — 0 reload):** Ẩn trạng thái đang gõ (`/ws/lightspeed` + E2EE `MessagePort`), Ẩn ảnh đại diện (chữ cái đầu màu), Chế độ ẩn nội dung (Redact Mode che tin nhắn/ảnh/thông báo).

### 2.2. Gỡ Bỏ Hoàn Toàn `fMess` & Di Trú Tự Động
- Xóa `fMess` khỏi danh mục Discover (`src/store.rs`), cấu hình mặc định và auto-discovery (`src/config.rs`).
- Tự động di trú 1 lần trong `config.json` (`MigratedFmessToShared`): thay thế nguyên vị trí mục `fmess` cũ sang `web-messenger` (`https://www.facebook.com/messages/`) mà giữ nguyên toàn bộ các app và cài đặt khác.
- Gỡ sạch bản cài `fMess` cục bộ (`%LOCALAPPDATA%\Programs\fMess`, `io.github.toanbku.fmess`, và thư mục trùng lặp `%LOCALAPPDATA%\RustHub\ChildSharedWebView2`) — thu hồi **90.75 MB** ổ cứng và giữ nguyên toàn bộ cookie đăng nhập trong `%LOCALAPPDATA%\RustHub\SharedWebView2`.

---

## 3. Diễn Tiến Đợt 4: 9 Vòng Blind Audit Độc Lập Liên Tiếp (Round 34 → Round 42 · 20 Lỗi Đã Vá)

| Vòng | Tổng lỗi | P0 | P1 | P2 | Trọng tâm các lỗi & nút thắt đã xử lý triệt để |
| :---: | :---: | :---: | :---: | :---: | --- |
| **Round 34** | **6** | 1 | 3 | 2 | Chống ghi đè mất Pinned Chats `localStorage` trước khi `syncServerPins()` hoàn tất (`ensureLocalPinsLoaded`); tự gắn lại `gridObs` khi `[role="grid"]` remount/đăng nhập chậm; khóa tuyệt đối favicon `facebook.com/messages/` vào `www.messenger.com.icon`; giữ cờ `reload_after` cho tab Messenger đang ngủ & đồng bộ đủ mọi tab Messenger; đồng bộ lại ngôn ngữ `lang` khi đổi Cài đặt; xử lý đủ `xlink:href` khi bật/tắt Hide Avatars |
| **Round 35** | **3** | 0 | 1 | 2 | Vá vòng lặp đồng bộ `MutationObserver` ~1.8s 100% CPU khi chuyển menu `⋯` giữa hai hội thoại (`prev` guard + `takeRecords()`); sửa bộ tiết kiệm video nền chỉ tạm dừng video đã tắt tiếng (`v.muted \|\| v.volume === 0`, không cắt ngang video có tiếng trên Meta/Messenger); đồng bộ lại `TabInstance.app` sau khi cài mới/cập nhật từ Discover cho tab đang ở trạng thái Error/Idle |
| **Round 36** | **2** | 0 | 0 | 2 | Ẩn thẻ Tab Preview & Floating Tooltip `WS_EX_TOPMOST` khi chuyển tab bằng phím tắt (`select_tab_internal`); dời thao tác reset `messenger_unread_override` & `picker_armed` từ `NavigationStarting` sang `ICoreWebView2::add_ContentLoading` để tải tệp đính kèm (`cdn.fbsbx.com`) không làm hỏng bộ đếm tin chưa đọc của hội thoại đã tắt tiếng |
| **Round 37** | **4** | 0 | 2 | 2 | Snapshot `IsWindowVisible`/`IsIconic` **trước** `SetWindowLongPtrW` khi thoát HTML5 fullscreen để không tự bật cửa sổ đang thu nhỏ/ẩn khay; thêm 60s backoff `mark_decode_failed` chặn vòng lặp tải/xóa/vẽ vô hạn khi gặp favicon hỏng; thêm `is_env_language_stale()` giải phóng ngay WebView2 env cũ khi đóng tab web cuối sau khi đổi ngôn ngữ; giữ `lastHref = location.href` trong `yt-navigate-start` tránh SponsorBlock skip lại video cũ lúc chuyển trang SPA |
| **Round 38** | **2** | 0 | 1 | 1 | Bổ sung `ensureNotifPermission()` xin quyền `Notification` thực ngay trên profile WebView2 mới & mở rộng `attach_permission_handler` cho cặp tên miền `messenger.com` <-> `facebook.com` trên tab Messenger; thêm `stopDrag()` cho `pointercancel` / `blur` / `resetZoom` / `(ev.buttons & 1) === 0` tránh kẹt trạng thái kéo ảnh khi nhả chuột ngoài cửa sổ |
| **Round 39** | **2** | 0 | 0 | 2 | Đọc chính xác `getAttributeNS` & không ghi đè `data-rh-href-kind` khi React tái sử dụng SVG `xlink:href` + giữ đồng bộ invalidation khi tab Messenger đang ẩn trong `Hide Avatars`; cho `useFilterPinnedThreads` đăng ký `PinBoundary` `failL` để không làm biến mất các hội thoại đã ghim nếu `PinnedRow` lỗi |
| **Round 40** | **1** | 0 | 0 | 1 | Bổ sung bộ nhớ root tiến trình `CHILD_SHARED_WV2_ROOTS` (xác thực theo `GetProcessTimes` chống PID reuse) để ứng dụng Tauri/Pake dùng chung `ChildSharedWebView2` không bị kẹt EcoQoS sau khi ứng dụng khởi tạo đầu tiên đóng trước |
| **Round 41** | **2** | 0 | 1 | 1 | Cô lập triệt để đo âm thanh & Mute/Auto-Mute giữa nhiều tab `ChildSharedWebView2` chạy song song (`exclude_webview2` + `shared_wv2_audio_active` bảo vệ `WhenSilent` auto-sleep); đồng bộ lại EcoQoS cho `ChildSharedWebView2` khi có âm thanh nền, đổi danh mục Music, hoặc ngủ/thức |
| **Round 42** | **0** | **0** | **0** | **0** | **`AUDIT_CLEAN: 0 real issues found`** — Xác nhận sạch toàn bộ `Cargo.toml`, `build.rs` và toàn bộ 16 module dưới `src/` |
| **Tổng Đợt 4** | **20** | **1** | **8** | **11** | **Hội tụ sạch về 0 lỗi thực tế sau 9 vòng kiểm định mù liên tiếp** |

*(Lũy kế toàn dự án: Đợt 1 Round 1–9 vá `140` lỗi + Đợt 2 Round 11–22 vá `91` lỗi + Đợt 3 Round 23–33 vá `47` lỗi + Đợt 4 Round 34–42 vá `20` lỗi = **298 lỗi thực tế đã vá** qua 42 vòng kiểm định độc lập).*

---

## 4. Tóm Tắt Các Đợt Trước (Đợt 1–3 · Round 1 → Round 33 · 278 Lỗi Đã Vá)

- **AdBlock Shield & Control Panel (`src/adblock.rs`, `src/dialogs.rs`, `src/d2d.rs`):** 6 danh sách live (`77,970` luật, `0.346 µs/check`), tiêm CSS sớm tại `DOMContentLoaded`, Element Picker an toàn xuyên `<iframe>`, Whitelist theo subdomain, opt-in `$popup`/`$all`, 2-pass `$badfilter`.
- **Shared WebView2 & YouTube Media (`src/webview.rs`, `src/sponsorblock.rs`):** Tắt 9 module Edge thừa, trần V8 `384 MB`, `LOW` memory target nền, PiP-safe `TrySuspend`, SponsorBlock k-anonymity 64-entry LRU + 4-worker pool không rớt Shorts, `IntersectionObserver` tạm dừng preview ngoài màn hình.
- **Native Docking & Audio (`src/dock.rs`, `src/sys.rs`, `src/audio.rs`, `src/tray.rs`):** Gắn cửa sổ không độ trễ kéo, DPI crop màn hình đích, Job Object giới hạn 15% CPU nền an toàn khi tách/thoát, WASAPI worker cố định chống race `audio_scan_gen`, đóng song song mượt mà.

---

## 5. Trạng Thái Cuối Cùng

- **Triển khai sạch:** `C:\Users\nctvi\RustHub\RustHub.exe` (`1.29 MB`, `1,356,800 bytes`) + `WebView2Loader.dll` (`165,968 bytes`).
- **Kiểm định bảo mật & tính toàn vẹn:** `node --check` pass, `cargo test --release` **11/11 pass**, `cargo build --release` **0 warnings / 0 errors**, Windows Defender **0 threats**, Round 42 Blind Audit **`AUDIT_CLEAN: 0 real issues found`**.
