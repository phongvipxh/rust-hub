# Báo Cáo Hiện Trạng RustHub v6.0 — Sau 47 Vòng Blind Audit & Tối Ưu Chuyên Sâu (`AUDIT_CLEAN`)

- **Ngày lập báo cáo:** 2026-12-08
- **Phiên bản:** `RustHub v6.0.0` (`rust-hub`)
- **Nền tảng mục tiêu:** Windows 11 x64 (`Win32` + `Direct2D/DirectWrite` + `Shared WebView2` + `PDH GPU Telemetry`)
- **Quy mô mã nguồn:** 18 file Rust (`build.rs` + 17 module dưới `src/`, bổ sung `src/monitor.rs`) · **31,761 dòng code** (`31,063` trong `src/` + `698` trong `build.rs`) · **4 dependency trực tiếp** (`windows`, `windows-core`, `webview2-com`, `serde`/`serde_json`)
- **Phương pháp kiểm định:** **47 vòng Blind Independent QA & Performance Audit** (mỗi vòng khởi tạo sub-agent kiểm định độc lập từ đầu, **không gợi ý, không truyền lịch sử lỗi cũ** — kết luận bằng **`AUDIT_CLEAN: 0 real issues found`** tại Round 47).

---

## 1. Tóm Tắt Điều Hành (Executive Summary)

Qua 5 đợt kiểm định mù độc lập (**Đợt 1:** Round 1–9 · `140` lỗi; **Đợt 2:** Round 11–22 · `91` lỗi -> `AUDIT_CLEAN`; **Đợt 3:** Round 23–33 · `47` lỗi -> `AUDIT_CLEAN`; **Đợt 4:** Round 34–43 · `20` lỗi -> `AUDIT_CLEAN`; **Đợt 5 — Resource Monitor Thực Tế, Flush-Top Tabs, Adaptive Auto-HD, TikTok/Threads, Custom AdBlock Filter Manager & Thay Thế YouTube Bằng Stream Tube:** Round 45–47 · `12` lỗi -> **`AUDIT_CLEAN`** tại Round 47), tổng cộng **310 lỗi / nút thắt hiệu năng thực tế** đã được phát hiện, vá triệt để và kiểm chứng bằng `node --check`, `cargo test --release` (**17/17 pass**), `cargo build --release` (**0 warnings · 0 errors**), `--multi` smoke test và Windows Defender deep scan (**0 threats**).

| Chỉ số kiểm chứng (Đo trực tiếp trên `C:\Users\nctvi\RustHub\RustHub.exe`) | Kết quả đo được |
| --- | --- |
| **Kích thước `RustHub.exe` (icon 16..256px + PE manifest + Monitor + AdBlock + Messenger)** | **`1,511,424 bytes` (`1.44 MB`)** (stripped, LTO, `opt-level = "s"`) |
| **SHA-256 (`RustHub.exe`)** | `CB363CECFE5138499AF55DAC2111A003DD5B27E49B6D92BFBA35B80942C736E2` |
| **Compiler (`cargo build --release`)** | **`0 warnings · 0 errors`** |
| **Unit & Integration Tests (`cargo test --release`)** | **`17/17 passed`** (bao gồm PDH GPU live sampling `15` PID, multi-platform GitHub release selection, custom AdBlock rules/lists, Stream Tube & video quality migrations, SponsorBlock live, AdBlock 6/6 lists) |
| **RAM Idle Host thực tế (`--multi` 3s smoke test)** | **`12.74 MB` Private · `14.04 MB` Working Set** (`78 ms` CPU, `0 MB` host GPU VRAM) |
| **Tốc độ bộ lọc AdBlock (6 nguồn + custom engine, 20,000 checks)** | **`0.340 µs / check`** (`59,419` network + `18,710` cosmetic = `78,129` rules) |
| **Windows Defender Deep Scan (`MpCmdRun -ScanType 3`)** | **`0 threats`** trên cả `RustHub.exe` và `streamtube.exe` |
| **Kết quả Blind Audit Vòng 47 (Cuối cùng)** | **`AUDIT_CLEAN: 0 real issues found`** |

---

## 2. Benchmark Thực Nghiệm Trên Máy Thực Tế (RTX 3070 8 GB): `Stream Tube` vs `YouTube (Shared WebView2)`

Đo trực tiếp trong trạng thái chạy thật trên máy người dùng (Windows 11, NVIDIA GeForce RTX 3070):

| Chỉ số thực đo | `Stream Tube v1.0.6` (`Rust + GPUI + libmpv`) | `YouTube (Shared WebView2)` (Chromium) | Chênh lệch |
| --- | ---: | ---: | --- |
| **Số tiến trình chạy nền** | **1 tiến trình duy nhất** (`0` child) | `1` renderer + `gpu-process` + `browser` + `network` | **Gọn hơn nhiều lần** |
| **RAM Working Set (hoạt động)** | **`119.1 MB`** | **`400.8 MB`** (riêng renderer) + **`431.9 MB`** (shared GPU/browser) | **Nhẹ hơn 3.4× – 7.0×** |
| **RAM Private Commit** | **`147.8 MB`** | **`633.0 MB`** (riêng renderer) + **`405.9 MB`** (GPU) | **Nhẹ hơn 4.3× – 7.0×** |
| **GPU Dedicated VRAM** | **`49.0 MB`** (+ `2.5 MB` Shared) | **`223.5 MB`** (WebView2 GPU process) | **Tiết kiệm 4.6× VRAM** |
| **Giải mã 4K60 / Quảng cáo / Tiện ích** | `libmpv` DXVA2/D3D11VA cứng, 0 quảng cáo, sẵn SponsorBlock + DeArrow + Return YouTube Dislike + tự cập nhật SHA-256 & `yt-dlp` | MSE/Chromium + bộ lọc RustHub AdBlock & SponsorBlock | **Stream Tube vượt trội** |
| **Khi ngủ tab nền (`TrySuspend`)** | Nén Working Set + EcoQoS -> treo kernel sau 5 phút im lặng | `1.4 MB` WS / `29.9 MB` Private (đã đo trên PID suspended) | Đều rất nhẹ khi ngủ |

**Kết luận & hành động:** Đã cài đặt `Stream Tube v1.0.6` sạch tại `%LOCALAPPDATA%\Programs\StreamTube\streamtube.exe` (`0 threats` Defender) và di trú tự động 1 lần (`MigratedYoutubeToStreamtube`) thay `web-youtube` sang `Stream Tube` (vẫn giữ `YouTube (Shared)` trong mục Discover nếu cần dùng song song).

---

## 3. Đợt 5: Các Nâng Cấp & Tối Ưu Chuyên Sâu Đã Hoàn Thiện

1. **Thanh chọn tab chạm sát mép trên cùng (`src/d2d.rs`, `src/app.rs`):**
   - Toàn bộ thẻ tab giãn `y = 0..38 DIP` sát mép trên (chuẩn Fitts's Law khi phóng to tối đa — đẩy chuột chạm cạnh trên bấm trúng tab ngay lập tức), viền nhấn 2px trên đầu tab đang chọn và vùng kéo chỉnh kích thước mép trên gọn `3px` khi ở chế độ cửa sổ.
2. **Xử lý triệt để giảm chất lượng video MXH + Động cơ Adaptive Auto-HD theo tốc độ mạng (`src/webview.rs`, `src/config.rs`, `src/dialogs.rs`):**
   - Gỡ bỏ `--enable-zero-copy`, nâng `--media-cache-size=128 MB`, `--disk-cache-size=256 MB`, `--js-flags=--max-old-space-size=512`, `--renderer-process-limit=6`.
   - Khóa `yt_codec_mode` **chỉ áp dụng riêng cho YouTube** (không bao giờ hạ VP9/AV1 của Facebook/Instagram/Threads/TikTok), bỏ ép `preload="metadata"` trên video Instagram, và tự di trú 1 lần `H264Only` -> `Auto` (`MigratedVideoQualityV6`) mở khóa giải mã cứng VP9/AV1 4K trên RTX 3070.
   - Bổ sung công tắc **Adaptive Auto-HD (`WebAutoHdVideo`)**: tự chọn tới 1440p/4K theo độ phân giải màn hình khi mạng khỏe (tương thích giới hạn bảo mật `10 Mbps` của Chromium `navigator.connection.downlink`, giữ đệm ABR 1 bậc tránh đứng hình), tôn trọng tuyệt đối lựa chọn thủ công kể cả các mức 60fps (`720p60`/`1080p60`/`1440p60`/`2160p60`), không nhầm tua video/SponsorBlock là lag mạng, tự hạ bậc chống giật khi stall thực sự và tự hồi phục sau 61 giây; đồng thời tập trung băng thông & điều phối `preload` trên các trang MXH.
3. **Thêm & tối ưu riêng từng trang WebView2 gộp (`TikTok`, `Threads`, `Instagram`, `Facebook`, `Messenger`):**
   - Tự thêm `TikTok` (`https://www.tiktok.com`) & `Threads` (`https://www.threads.com`), đồng bộ tự ngủ `WhenSilent / 2 phút` cho cả `Facebook`, `Instagram`, `TikTok`, `Threads` (riêng `Messenger` giữ `Never` để không lỡ tin nhắn/cuộc gọi).
   - Chặn telemetry & quảng cáo `FastTargeted` 0-IPC + `sendBeacon` drop, ẩn bài/video tài trợ & nút tải app TikTok, giải mã ảnh `async` + `loading="lazy"`, `contain: layout style`, đóng băng 0%-GPU animation khi tab ẩn (`__rh_social_hidden`), tự tách sạch luồng Messenger khỏi observer News Feed Facebook (`isMessengerTab`).
4. **Cửa sổ Theo dõi Tài nguyên Thực tế tích hợp (`src/monitor.rs`, `Ctrl+Shift+M`):**
   - Dựng bằng Software Direct2D (`0 MB` VRAM, `0%` CPU khi đóng), đọc trực tiếp RAM (Private/WS), CPU %, GPU 3D & Video Decode %, GPU Dedicated/Shared VRAM qua `pdh.dll` (`PdhAddEnglishCounterW`), phân tách từng tab WebView2 (`GetProcessExtendedInfos`) + app Native, kèm chẩn đoán tối ưu trực tiếp và 2 nút hành động nhanh **"Giải phóng RAM ngay"** & **"Ngủ các tab nền"**.
5. **Quản lý Bộ lọc AdBlock tùy chỉnh (`src/adblock.rs`, `src/config.rs`, `src/dialogs.rs`, `src/app.rs`):**
   - Thêm & xóa tự do luật ABP/uBO (`||domain^`, `||host/path`, `@@ngoại lệ`, `site.com##.ad`, `##.ad`), danh sách lọc `https://...` (tải & kiểm định bất đồng bộ ở luồng nền, `0 ms` đứng giao diện) và luật Element Picker.
   - Kiểm định chặt cú pháp hỗ trợ (`validate_custom_rule_supported`), cấp kho ưu tiên `custom_cosmetic_by_domain` (không bao giờ bị tràn giới hạn EasyList 160 luật trên YouTube/Facebook), đồng bộ động pattern tùy chỉnh vào cả chế độ `FastTargeted` (bảo vệ nguyên vẹn lõi `FAST_TARGETED_AD_PATTERNS`), và nạp lại engine hoàn toàn ở luồng nền.
6. **Cập nhật GitHub thông minh & tận dụng bộ tự cập nhật sẵn có (`src/store.rs`, `src/dock.rs`, `src/app.rs`):**
   - Nâng cấp `fetch_latest_release` tự quét `/releases?per_page=10` chọn đúng bản Windows x64 mới nhất khi repo đa nền tảng phát hành bản Android/Linux mới hơn (như `Stream-Tube-Desktop` xen kẽ `android-v1.2.1` với desktop `v1.0.6`).
   - Thêm mục `"Kiểm tra bản mới (GitHub)"` trực tiếp trong menu `⋯` từng thẻ app.
   - Thêm cửa sổ tự động gắn lại **20 giây (`self_restart_until`)** trong `dock.rs`: khi người dùng cập nhật ngay bằng bộ tự cập nhật tích hợp bên trong `Stream Tube` hoặc `ytm-rs`, cửa sổ phiên bản mới mở lại sẽ tự gắn mượt về đúng tab cũ.

---

## 4. Diễn Tiến Đợt 5: Blind Audit Độc Lập (Round 45 → Round 47 · 12 Lỗi Đã Vá)

| Vòng | Tổng lỗi | Trọng tâm các lỗi & nút thắt đã xử lý triệt để |
| :---: | :---: | --- |
| **Round 45** | **7** | Sửa trần `navigator.connection.downlink <= 10 Mbps` trên Chromium khiến Auto-HD bị kẹt 1080p + đệm ABR + hẹn giờ hồi phục 61s sau stall; sửa regex nhận diện 60fps (`720p60`/`1080p60`/`2160p60`) khi người dùng chỉnh tay; tạo kho ưu tiên `custom_cosmetic_by_domain` tránh tràn 160 luật EasyList trên YT/FB; loại trừ pattern trùng `FAST_TARGETED_AD_PATTERNS` khi xóa luật tùy chỉnh; nạp danh sách tùy chỉnh offline qua `has_any_disk_lists()`; chặn sớm cú pháp chưa hỗ trợ (`##+js`, `#?#`, `#$#`, regex) tại `validate_custom_rule_supported`; chuyển tải danh sách HTTPS & reload engine sang luồng nền không khóa UI |
| **Round 46** | **5** | Gắn `HWND` vào `WM_MONITOR_CLOSED` + re-post khi bận + `stop_and_join_worker()` trong `MonitorController::toggle` triệt tiêu race đóng/mở nhanh & ghi đè cờ `alive`; mở rộng trích xuất pattern `FastTargeted` cho cả danh sách HTTPS tùy chỉnh, `|https://...`, Case-C `/ads/...` và ký tự `^`; truyền `isMessengerTab` từ Rust tránh chạy trùng observer News Feed Facebook trên tab Messenger; bỏ qua sự kiện `waiting` trong 1.6s sau khi tua video/SponsorBlock để không hạ nhầm chất lượng Auto-HD; chuyển `ProcessTreeMap::capture()` của nút "Giải phóng RAM ngay" sang chạy đúng 1 lần trên luồng nền |
| **Round 47** | **0** | **`AUDIT_CLEAN: 0 real issues found`** — Xác nhận sạch toàn bộ `Cargo.toml`, `build.rs` và toàn bộ 17 module dưới `src/` |

*(Lũy kế toàn dự án: Đợt 1 `140` + Đợt 2 `91` + Đợt 3 `47` + Đợt 4 `20` + Đợt 5 `12` = **310 lỗi thực tế đã vá** qua 47 vòng Blind Audit độc lập).*
