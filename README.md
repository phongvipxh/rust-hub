# RustHub v6.0

Ultra-light native **Windows 11** desktop application hub written in pure **Rust + Win32 + Direct2D + WebView2** (`1.55 MB` stripped binary (`1,629,696 bytes`) with compressed PNG multi-res icon & PerMonitorV2/CommonControls6 PE manifest, `0` idle timers when empty, `14.8–25.3 MB` host RAM at Overview, `0 MB` host GPU VRAM).

RustHub mirrors **Microsoft Edge Phoenix Dark** chrome (`#202020` tab strip, `#3B3B3B` seamless active tab + toolbar, `#2B2B2B` omnibox pill & `#60CDFF` focus accent) while unifying **native Rust/desktop apps** (**Stream Tube** native YouTube client, **YT Music (`ytm-rs`)**, **Spotifast**, or any attached desktop window) and **shared-process WebView2 web apps** (**YouTube (WebView2)**, **YT Music (WebView2)**, **Spotify (WebView2)**, **Messenger**, `Facebook`, `Instagram`, `TikTok`, `Threads`, or custom URLs) inside a two-row browser shell featuring an always-visible **URL & Google Search pill**, pinned **Extensions Tray (AdBlock Shield + Filters)**, integrated **History Page (`Ctrl+H`)**, a full **Auto-Sleep Control Center**, and a streamlined **4-category Software Direct2D Settings UI**.

---

## Core Architecture & Highlights

| Layer | Implementation |
| --- | --- |
| **Edge Phoenix Dark Chrome, Omnibox & Extensions Tray** | Pure Win32 + software Direct2D/DirectWrite (`0 MB` host GPU VRAM) matching Edge Dark: **Row 1 (`y = 0..38 DIP`, `#202020`)** rounded-top active tabs merging seamlessly into **Row 2 (`y = 38..80 DIP`, `#3B3B3B`)** toolbar (`[←] [→] [↻] [🏠]`), wide centered **URL & Google Search pill (`#2B2B2B` always-mounted `EDIT` + `EM_SETCUEBANNER`, `#60CDFF` focus ring, HTTPS lock, frequency-sorted `HistoryPopup`, `Alt+Enter` new tab)**, right **Extensions Tray (`AdBlock Shield` + `Extensions Puzzle`)**, **`[🕒 History]`**, **`[📈 Monitor]`**, and **`⋯` Settings & More**, hiding cleanly (`0 DIP`) in fullscreen |
| **Integrated History Page (`Ctrl+H`)** | Built-in `Trang Lịch sử` canvas (`page_index == 2`, reachable via toolbar `[🕒]`, 3-segment switcher `"Lịch sử duyệt"`, `Ctrl+H`, or popup `"Tất cả"`) with `"Mới nhất"` / `"Hay truy cập"` filter pills, live Vietnamese diacritic-insensitive `EDIT` filter box, visit-count badges, relative timestamps, click/middle-click open, per-item `✕` removal & Clear All |
| **General Websites & Process Tuning** | Dedicated `isGeneralWeb` optimizer (`sendBeacon` analytics drop, `speculationrules`/`prerender`/`prefetch` removal, `img.decoding="async"` + below-fold lazy `img`/`iframe`, off-screen muted `<video>` `IntersectionObserver` + `preload="metadata"`, 0%-GPU hidden animation freeze) alongside tightened Shared WebView2 resource limits (`--renderer-process-limit=3`, `--js-flags=--max-old-space-size=256`, `128 MB` disk / `64 MB` media cache, `4s` silent-tab EcoQoS + `MEMORY_USAGE_LEVEL_LOW` trim) |
| **Live Resource Monitor (`src/monitor.rs`)** | Built-in zero-GPU-VRAM software Direct2D real-time profiler (`Ctrl+Shift+M` or TabBar pulse button; `0%` CPU when closed) tracking live **RAM (Working Set & Private Commit)**, **CPU %**, **GPU 3D & Video Decode %**, and **Dedicated/Shared GPU VRAM MB** via locale-independent `pdh.dll` (`PdhAddEnglishCounterW`) + `ICoreWebView2Environment13::GetProcessExtendedInfos` per-tab attribution + instant **"Giải phóng RAM ngay"** & **"Ngủ các tab nền"** actions |
| **Native YouTube Replacement (`Stream Tube`)** | Empirically benchmarked on RTX 3070: **`Stream Tube` (`Rust + GPUI + libmpv`, 1 process, `119.1 MB` WS / `147.8 MB` Private / `49 MB` VRAM)** beats `YouTube (Shared WebView2)` (`400.8 MB` WS / `633.0 MB` Private / `223.5 MB` VRAM + shared processes) by **3.4×–5.7×** with native DXVA2/D3D11VA hardware 4K decode, zero ads, built-in SponsorBlock, DeArrow, Return YouTube Dislike, and built-in 1-click SHA-256 + `yt-dlp` self-updater. One-time auto-migration replaces `web-youtube` in-place when installed (keeping `YouTube (Shared)` available in Discover) |
| **Adaptive Network-Aware Auto-HD Video (`src/webview.rs`)** | Eliminates social/web video quality drops (removed `--enable-zero-copy`, raised media cache `128 MB` / disk cache `256 MB` / V8 heap `512 MB` / renderer limit `6`, restricted codec policy strictly to YouTube & auto-migrated legacy `H264Only` -> `Auto` unlocking hardware VP9/AV1 4K). Adds live **Adaptive Auto-HD** (`WebAutoHdVideo`): auto-selects HD/1440p/4K up to display height on fast links (with 1-tier ABR cushion so micro-dips never freeze), respects manual 60fps (`1080p60`/`2160p60`) selections, ignores seek/SponsorBlock `waiting` bursts, steps down smoothly on real stalls with automatic 61s recovery, and applies Bandwidth Focus + dynamic `preload` on social feeds |
| **Categorized Discover & Music/Video WebView2 (`src/store.rs`, `src/d2d.rs`, `src/webview.rs`)** | Discover clearly separates **Shared WebView2** vs **Native Desktop** via 6 filter chips (`Tất cả`, `WebView2 gộp`, `App Native`, `Video`, `Âm nhạc`, `Mạng xã hội`) and 3 visual section headers (`WebView2 gộp · Video & Âm nhạc`, `WebView2 gộp · Mạng xã hội`, `Ứng dụng Native`), adding **YouTube (WebView2)**, **YT Music (WebView2)**, and **Spotify (WebView2)** alongside native apps with zero install-detection collisions. Dedicated YT Music & Spotify WebView2 optimizers apply 0-IPC `FastTargeted` ad/telemetry blocking + `sendBeacon` drop, protect Widevine DRM (`/widevine-license/`, `scdn.co`, `spotifycdn.com`, Spotify Connect, lyrics), pause hidden muted looping Canvas `<video>` decoders & CSS visualizers (`__rh_music_hidden`, 0% GPU) while keeping audio 100% continuous, decode album art asynchronously, and keep YT Music light in song mode |
| **Global & Per-App Auto-Sleep Center (`src/config.rs`, `src/dock.rs`, `src/webview.rs`, `src/dialogs.rs`)** | Full Sleep configuration inside the streamlined **4-category Software Direct2D Settings UI** (`Chung & Cửa sổ`, `Ngủ tab & Hiệu năng`, `WebView2 & Video`, `Chặn quảng cáo` — left navigation rail, precision touchpad scroll accumulator, full keyboard navigation across inline buttons): global Auto-Sleep master toggle, **"Không ngủ khi đang phát media / cuộc gọi / PiP"** (protects unmuted `<video>`/`<audio>`, Picture-in-Picture, and live WebRTC `srcObject` calls while cleanly allowing muted-tab sleep), hidden-Hub/Tray active-tab sleep toggle, global default timeout presets (`1p..30p`) + 1-click `"Áp dụng tất cả"`, and live per-app `"Không ngủ"` exceptions + custom timeouts synced immediately to running/sleeping tabs without restart |
| **Optimized Social Web Engines (`FB · Messenger · IG · TikTok · Threads`)** | Zero-bloat **Messenger (`src/messenger.rs`)** (`facebook.com/messages/`, 100% shared cookies with Facebook, outbound-link browser isolation, zero JS polling/observers/hooks) + dedicated **Instagram / TikTok / Threads / Facebook** optimizers: 0-IPC `FastTargeted` telemetry/ad pruning + `sendBeacon` drop, sponsored card & ad-video killer, `decoding="async"` + below-fold `loading="lazy"`, CSS containment, 0%-GPU background animation freeze (`__rh_social_hidden`), off-screen `IntersectionObserver` video pauser, 2-min `WhenSilent` `TrySuspend` (`1.4 MB` WS suspended!) |
| **AdBlock Shield & Custom Filter Manager (`src/adblock.rs`, `src/dialogs.rs`)** | Dual-mode 3-layer Rust engine (`FastTargeted` = 0 Mojo IPC on media CDNs + dynamic custom network pattern sync; `FullAbp` elsewhere) using **6 live lists** (**ABPVN**, **uBlock Origin Quick Fixes / Filters / Privacy**, **Peter Lowe**, **EasyList**) — `59,447` network + `18,710` cosmetic = **`78,157` rules**, **`0.358 µs/check`**, plus **Custom Filter Manager** to **Add & Delete** custom ABP/uBO rules (`||domain^`, `||host/path`, `@@exception`, `site##selector`, `##selector`), **HTTPS filter list subscriptions** (validated & downloaded off-UI-thread), and **Element Picker** rules with priority cosmetic emission (never evicted by upstream caps), deferred post-compile tab reload, and live non-blocking hot-reload |
| **GitHub Multi-Platform Store & Built-in Self-Updater Support (`src/store.rs`, `src/dock.rs`)** | Curated catalog + custom `owner/repo` installer, single-app `"Kiểm tra bản mới (GitHub)"` in card `⋯` menu, automatic `/releases?per_page=10` Windows x64 fallback for multi-platform repos (like `Stream-Tube-Desktop` interleaving `android-v1.2.x` APK releases with desktop `v1.0.6`), AND **20s automatic re-docking** when native apps (`Stream Tube`, `ytm-rs`) restart themselves via their built-in self-updaters |
| **Browser-Grade Middle-Click & `Ctrl+Click` Tabs (`src/webview.rs`, `src/app.rs`)** | Native browser new-tab opening on every Shared WebView2 tab via **OS-level Win32 Raw Mouse Input (`WM_INPUT` + `WM_MOUSEACTIVATE`)** — supports middle-click, `Ctrl+Click`, `Ctrl+Enter`, Precision Touchpad 3-finger tap, `Shift` foreground open, `SM_SWAPBUTTON` left-handed mice, and Home card middle-click background launch with **0% background overhead** (`RIDEV_INPUTSINK` active strictly while a foreground WebView2 tab is focused). New background tabs insert in reading order next to the active tab, share `SharedWebView2` cookies/AdBlock/SponsorBlock/Auto-HD/Smart Sleep, auto-scroll overflowing tab strips, stay silent until first viewed (without poisoning profile permissions or muting Messenger chimes), and refresh live favicons across redirects |
| **Native Docking, Job CPU Cap & Audio (`src/dock.rs`, `src/sys.rs`, `src/audio.rs`)** | Owned borderless top-level docking (`GWLP_HWNDPARENT`), 0-frame `WM_WINDOWPOSCHANGING` drag sync, UIPI rollback, per-tab nested Job Object (`15%` background CPU cap on silent tabs, `0%` cap on active/audio/Music/Video-playing tabs, `KILL_ON_JOB_CLOSE` cleanly disarmed on detach/exit), single persistent MTA WASAPI worker (`audio_scan_gen`), per-tab Mute & Auto-Mute, System Tray media controls |

---

## Keyboard Shortcuts (Foreground-Scoped to Hub & Owned Docked Windows Only)

| Shortcut | Action |
| --- | --- |
| `Ctrl + Shift + M` | Toggle Live Resource Monitor (RAM / CPU / GPU / VRAM) |
| `Ctrl + L` | Focus Edge URL & Google Search pill (shows frequency-sorted History dropdown) |
| `Ctrl + H` (or **Toolbar clock icon** / **"Lịch sử duyệt"** segment) | Open integrated Edge History Page (`Lịch sử duyệt`) inside the main canvas |
| `Ctrl + T` | Open Home / New Tab dashboard |
| `Ctrl + W` | Close active tab |
| `Ctrl + Tab` / `Ctrl + Shift + Tab` | Cycle tabs |
| `Ctrl + 1..9` | Jump directly to tab 1–9 |
| `Ctrl + Shift + D` | Detach native app to standalone window |
| `Alt + ←` / `Alt + →` | WebView2 Back / Forward (unbound on native apps) |
| `Ctrl + R` | WebView2 Reload (unbound on native apps) |

---

## Module Structure (`build.rs` + `src/` — 19 Files, 36,298 LOC)

| File | LOC | Responsibility |
| --- | ---: | --- |
| `build.rs` | 698 | Pure-Rust multi-res logo renderer (`16..256px`), fixed-Huffman LZ77 PNG encoder, `RT_MANIFEST` + x86-64 COFF `.rsrc` linker, auto-copy `WebView2Loader.dll` |
| `src/main.rs` | 106 | Single-instance mutex (`--multi` + `--udf=<dir>` override), `WM_COPYDATA` handoff, Per-Monitor DPI v2, `OleInitialize` |
| `src/app.rs` | 8,038 | Main Win32 event loop with non-spinning COM STA deferred queue, unified `HWND_TOP` monitor fullscreen for WebView2 + native apps & `F11` hotkey, 8s-debounced Alt-Tab-friendly **Game-Mode** (silent `EcoQoS` + trim without sleeping/hiding active tabs, honoring per-app `Never` & media protection exception rules), Windows DND-aware taskbar flash suppression, collapsible right omnibox (`EDIT` subclass) + live frequency-sorted history dropdown + visible History buttons (`history_btn_rect` & `btn_history`) & `Ctrl+H` manager, flush-top tab bar, `WM_INPUT` Raw Mouse tracking & `WM_WEBVIEW_NEW_TAB`, Discover grouping/filtering, Resource Monitor integration, live Sleep sync & tab wake, Custom AdBlock Filter modal |
| `src/webview.rs` | 6,366 | Shared WebView2 environment (64 MB media / 128 MB disk / 256 MB V8 / 3 renderers + `--process-per-site`), `ICoreWebView2_24::add_NotificationReceived` Windows DND popup suppression (preserving notification chimes) + 5s notification auto-dismiss (`requireInteraction = false`), OS Win32 Raw Input middle-click/`Ctrl+Click` new-tab routing, YouTube anti-adblock bypass + hardened SponsorBlock (`music_offtopic`), `navigator.connection` network-adaptive Auto-HD & general-web lazy-load/preload optimizer, `TrySuspend` guard, dynamic `FastTargeted` filter diffing |
| `src/dialogs.rs` | 5,275 | **4-category Software Direct2D Settings UI** (left navigation rail, full Auto-Sleep Center with per-app exceptions/presets, WebView2 & Video controls, AdBlock whitelist & custom filter chaining, touchpad wheel accumulator, full keyboard focus stops), **AdBlock Shield Control Panel**, **Custom AdBlock Filter Manager**, searchable **Browsing History Manager (`Ctrl+H`)**, and PerMonitorV2 dark Win32 form modals |
| `src/messenger.rs` | 150 | Ultra-light Messenger URL & outbound-shim isolation (`l.messenger.com`, `l.php`, non-chat FB routes) plus slim scrollbar helper (`0` timers, `0` MutationObservers, `0` Meta module hooks) |
| `src/dock.rs` | 2,596 | Native & Web `TabInstance` lifecycle (including ephemeral middle-clicked web tabs), monitor-wide native app fullscreen detection (`native_fullscreen`, zero crop/clamping) & `F11` toggle, 50ms-bounded cross-process `ShowWindow`/`SetWindowPos` responsiveness probing with automatic stale `SetWindowRgn` crop recovery, 15s-debounced in-Hub background EcoQoS/Working Set trim (respecting universal `Never` exceptions), `SleepGlobalConfig` auto-sleep engine, owned Win32 docking, 20s built-in self-updater auto-redocking, Unicode unread title parser, graceful shutdown |
| `src/history.rs` | 1,241 | Persistent atomic `history.json` (`1,500` URL cap, visit-frequency ranking, Vietnamese diacritic-insensitive search) + Software Direct2D non-activating Omnibox suggestion dropdown (`↑`/`↓`/`Enter`/`Shift+Del`, per-row delete, quick clear) |
| `src/adblock.rs` | 2,173 | Async-warmed 6+ list ABP/uBO engine with RFC 3986 authority parsing, `$popup`-isolated safelists & Case B host+path matching, Spotify Widevine DRM safelist + ad/telemetry rules, custom rule validator, priority custom cosmetics, custom HTTPS list caching & orphan pruning, `FastTargeted` pattern extractor, `~0.45 µs/check` |
| `src/d2d.rs` | 2,305 | Software Direct2D/DirectWrite renderer for Home, categorized Discover, flush-top Tab Bar (`y = 0..38 DIP`), left nav `[Home] [←] [↻]`, compact right-side `addr_toggle_rect` pill (`30..112 DIP`), vector AdBlock Shield pill & Resource Monitor pulse icon, unread pills, cached icons |
| `src/sys.rs` | 2,073 | `GetProcessTimes`-validated process trees, `is_windows_dnd_active()` (`WNF_SHEL_QUIETHOURS_ACTIVE_PROFILE_CHANGED`, `SHQueryUserNotificationState` excluding `QUNS_BUSY`, Registry `ToastEnabled` / `NOC_GLOBAL_SETTING_TOASTS_ENABLED`) + async `Notification.Default` audio chime helper, `is_fullscreen_game_active` (`QUNS_RUNNING_D3D_FULL_SCREEN` + non-overlay/non-snipper borderless check), 50ms `SendMessageTimeoutW` (`SMTO_ABORTIFHUNG`) responsiveness probe & `< 0.05 ms` synchronous `restore_pid_normal_fast`, per-PID Private/WS/CPU% sampler, `CHILD_SHARED_WV2_ROOTS`, per-tab `TabCpuCapJob`, EcoQoS, suspend/resume, DPI & monitor helpers |
| `src/monitor.rs` | 1,515 | Software Direct2D Live Resource Monitor tool window (`0 MB` VRAM, `0%` CPU when closed), dynamic `pdh.dll` (`PdhAddEnglishCounterW`) GPU 3D/Video Decode % & Dedicated/Shared VRAM sampler, per-tab WebView2 attribution, Trim RAM & Sleep BG actions |
| `src/config.rs` | 1,362 | Atomic `config.json` persistence, `--multi --udf` / `RUSTHUB_MULTI_UDF` isolated profiling support, global & per-app Sleep config, custom AdBlock rule/list validation helpers, Vietnamese default locale + WebView2 `Preferences` sync, one-time migrations |
| `src/store.rs` | 1,046 | GitHub Releases API client with automatic multi-platform `/releases?per_page=10` Windows x64 fallback, curated catalog, `.zip`/`.msi`/`.exe` installer |
| `src/preview.rs` | 796 | Software Direct2D zero-GPU-overhead Tab Preview status card & TopMost floating tooltip |
| `src/favicon.rs` | 428 | Async deduplicated WinHTTP & off-UI-thread live favicon persistence (RFC 3986 host extraction, Messenger/Facebook host separation, 60s decode-fail backoff) |
| `src/tray.rs` | 288 | Embedded `IDI_APP_ICON` loader, System Tray icon with unread-count tooltip, `TaskbarCreated` recovery, quick media & mute menu |
| `src/sponsorblock.rs` | 278 | Pure-Rust SHA-256 & k-anonymity SponsorBlock WinHTTP client (5s timeout, 64-entry zero-thread LRU cache) |
| `src/audio.rs` | 207 | Reusable `IMMDeviceEnumerator` WASAPI `IAudioSessionManager2` audio activity & mute control across process trees |

---

## Build & Test

```powershell
# Run release unit & integration tests (28 suites)
cargo test --release -- --nocapture

# Build optimized stripped executable (~1.55 MB with embedded icon & PE manifest)
cargo build --release
```

Deployed binary: `RustHub.exe` (`1,629,696 bytes`, SHA-256 `3E93F20C358C09706D5866F8D6F54315C1B5CB913A5D9CE51E7D1518C8393E8D`).

---

## Audit & Status Report

See **[AUDIT_REPORT.md](./AUDIT_REPORT.md)** for the full engineering status report covering all **66 audit rounds (383 verified fixes across 11 waves)**, compact right-side omnibox, automatic Game-Mode zero-lag protection, network-adaptive throttling, empirical `Stream Tube` vs `YouTube (Shared WebView2)` & `Edge` comparisons, and live verification results.
