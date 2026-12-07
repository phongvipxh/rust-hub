# RustHub v6.0

Ultra-light native **Windows 11** desktop application hub written in pure **Rust + Win32 + Direct2D + WebView2** (`1.30 MB` stripped binary with compressed PNG multi-res icon & PerMonitorV2/CommonControls6 PE manifest, `0` idle timers when empty, `11.75 MB` Private / `18.96 MB` Working Set RAM).

RustHub unifies **docked native Windows apps** (such as `ytm-rs`, `Spotifast`, Tauri/Pake apps, or any attached desktop window) and **shared-process WebView2 web apps** (`YouTube`, **Messenger Desktop Mode**, `Facebook`, `Instagram`, `Threads`, or custom URLs) inside one frameless, hardware-clean tabbed shell.

---

## Core Architecture & Highlights

| Layer | Implementation |
| --- | --- |
| **UI & Rendering** | Pure Win32 + software Direct2D/DirectWrite (`0 MB` host GPU VRAM) dark frameless chrome, browser-style top-left `[Home] [← Back] [↻ Reload]` controls (zero tab-strip jitter, right side cleanly dedicated to **AdBlock Shield** on web tabs or `Detach`/`Reattach` on native tabs), dynamic TabBar-only backbuffer shrinking (`38 DIP` strip when a child tab is active; released on minimize/tray), per-monitor DPI aware (`96–288 DPI`) with full `WM_DPICHANGED` handling across main window, D2D panels, and Win32 form modals, crisp vector **AdBlock Shield + live blocked badge** (`0..99+`) in TabBar, **unread count pills (`1..9+`) / dots** on chat/social tabs, embedded multi-res `.exe` logo (`16..256px` fixed-Huffman LZ77 PNG) + `RT_MANIFEST` via pure-Rust `build.rs` PE `.rsrc` |
| **Built-in Messenger Desktop Mode (`src/messenger.rs`)** | Native desktop Messenger experience running directly inside RustHub's **single Shared WebView2** (`https://www.facebook.com/messages/`, sharing 100% live cookies & login session with `Facebook`/`Instagram`/`Threads` while showing the official Messenger logo — saving `~350–450 MB` RAM vs standalone wrapper apps): clean edge-to-edge desktop layout (hides Facebook top banner), resizable chat list & details panes, **Pinned Chats** (server-synced mobile pins + local pins + native thread menu actions), **Photo Viewer Zoom & Pan** (`Ctrl+Wheel` up to 8×, dblclick 2.5×, drag-to-pan), **double-click message row to Reply**, native right-click menus, desktop shortcuts (`Ctrl+K`, `Ctrl+N`, `Ctrl+Shift+[`/`]`, `Esc`), Vietnamese-friendly spellcheck toggle, isolated Web Audio notification chimes (never hijacks Windows SMTC or triggers Auto-Mute), rich native notifications with click-to-focus + non-muted unread counter, **Live Privacy Suite** (Block Typing via `/ws/lightspeed` + E2EE `MessagePort`, Hide Avatars with colored initials, Redact Mode — zero reload via right-click tab menu), and external non-chat link handoff |
| **Optimized Instagram Engine (`src/webview.rs`, `src/adblock.rs`)** | Built-in default Shared WebView2 `Instagram` tab (`https://www.instagram.com`, sharing one Chromium engine & cookies with Facebook/Messenger/Threads) engineered for low RAM & fast scrolling while preserving 100% of Feed, Reels, Stories, Explore, Direct Messages & Uploads: zero-IPC `FastTargeted` telemetry/ads pruning (`/logging*`, `/ajax/bz`, `/api/v1/loom/`, `/api/v1/ads/`, `fbevents.js`) + `navigator.sendBeacon` short-circuit, header-scoped Sponsored post hider that immediately pauses ad `<video>` decoders, `preload="metadata"` + `IntersectionObserver` off-screen `<video>` pauser, `decoding="async"` + below-the-fold `loading="lazy"` on feed/explore images, `article { contain: layout style; }`, 0%-GPU background CSS animation freeze (`__rh_ig_hidden`), optional AV1/VP9 codec controller for Reels, DM notification auto-grant, plus 2.5s `LOW` memory target & 2-min `WhenSilent` `TrySuspend` |
| **Built-in AdBlock Shield & Control Panel (WebView2)** | Dual-mode 3-layer Rust engine (`FastTargeted` on YouTube/Facebook/Messenger/Instagram/Threads = **0 Mojo IPC** on `googlevideo.com`/`ytimg.com`/`fbcdn.net`/`cdninstagram.com`; `FullAbp` skipping MEDIA/FONT/STYLESHEET elsewhere) using **6 live lists** (**ABPVN List**, **uBlock Origin Quick Fixes / Filters / Privacy**, **Peter Lowe**, **EasyList**) — `59,277` network rules + `18,710` cosmetic selectors (`77,987` total), **`0.355 µs/check`**, early `DOMContentLoaded` cosmetic CSS injection (zero multi-second ad FOUC), opt-in `$popup`/`$popunder`/`$all`, 2-pass `$badfilter`, plus a dedicated **Software Direct2D AdBlock Control Panel** featuring per-site Whitelist toggle, global & SponsorBlock switches, interactive **Element Picker** (cross-origin `<iframe>` safe, sanitized CSS rules), custom rule reset, live 6-list Filter Updater, and scrollable Recent Blocked Log |
| **Social & Notification Pipeline** | Dedicated smoothness & notification pipeline for both native chat apps and WebView2 social apps (`Messenger`, `Facebook`, `Instagram`, `Threads`): exempts `Social` + `sleep_policy == "Never"` apps from aggressive background CPU capping and `EmptyWorkingSet` trimming; event-driven non-muted unread counter for Messenger + Unicode unread title parser (`(N)` + localized fallback) syncing TabBar red badges, System Tray tooltip summary, and subtle taskbar flash (`FLASHW_TRAY \| FLASHW_TIMERNOFG`); clicking a Windows Toast or Web Notification restores RustHub and jumps straight to the exact tab; same-site HTTPS notification permission auto-grant strictly scoped to each tab's configured app origin (including `messenger.com` <-> `facebook.com/messages/`) |
| **Shared WebView2 Engine, Locale & SSO** | Single lazy-loaded `ICoreWebView2Environment` shared across all web tabs (saves `400–800 MB` RAM) with `12s` idle release (immediate release on language change) + off-thread PID-exit wait (zero `0x8007139F` UDF lock races), Vietnamese (`vi-VN`) default locale synced across Chromium flags + `Preferences`, trimmed Edge runtime bloat (`msEdgeReadAloud`, `msEdgeWorkspaces`, `msEdgeSplitScreen`, `msEdgeDrop`, `msEdgeWallet`, `msEdgeHubApps`, `msWebOOUI`, `msPdfOOUI`, `LensOverlay` disabled), `--num-raster-threads=2`, `--disk-cache-size=160 MB`, `--media-cache-size=64 MB`, `--js-flags=--max-old-space-size=384`, `ICoreWebView2_19` `LOW` memory target on background tabs, PiP-safe `TrySuspend`, `TrackingPrevention=NONE` + OS Primary Account SSO, and OAuth/sized-dialog popup preservation |
| **YouTube SponsorBlock & Media Opt** | Privacy-preserving SHA-256 4-hex k-anonymity lookup (`sponsor.ajay.app`) via Rust WinHTTP IPC (5s interactive timeout, 64-entry zero-thread LRU fast-path, coalesced 4-worker pool that never drops rapid Shorts swipes), chapter-accurate `.ytp-chapters-container` timeline markers, `yt-player-updated` + `onTimeUpdate` Shorts/SPA detection, overlap-safe & EOF-resuming Undo (`Hoàn tác`) toast, off-screen hover-preview `<video>` `IntersectionObserver` pauser, muted-only background video shedder (never interrupts active unmuted audio), and optional YouTube codec controller (`Auto` / `BlockAv1` / `H264Only` / `H264_30fps`) |
| **Native App Docking & Process Control** | Owned borderless top-level docking (`GWLP_HWNDPARENT`), `WM_WINDOWPOSCHANGING` lockstep sync (0-frame drag lag), destination-monitor DPI crop scaling, UIPI Administrator detection with full style rollback, UNC network-share path normalization, per-tab nested Win32 Job Object (`15%` OS-kernel background CPU cap + crash-safe `KILL_ON_JOB_CLOSE` cleanly disarmed on detach/quit), serialized EcoQoS + `MEMORY_PRIORITY_LOW`, creation-time-validated `CHILD_SHARED_WV2_ROOTS` tracking, `PENDING_CLOSE_PIDS` rapid-reopen protection, static-MSVC WebView2 probing, and graceful parallel `WM_CLOSE` shutdown |
| **Audio Intelligence** | Single persistent parked MTA WASAPI worker thread with `audio_scan_gen` stale-snapshot protection, isolated shared-child WebView2 audio/mute arbitration, push-event WebView2 audio/mute/title (`WM_WEBVIEW_TAB_STATE` — 0 polling COM IPC), per-tab Mute/Unmute, Auto-Mute Other Audio Tabs, System Tray quick media controls |
| **Icons, Favicons & Tab Preview** | Async deduplicated WinHTTP + live `ICoreWebView2_15` favicon capture (strictly off-UI-thread, never overwrites clean cached logos with transient unread-dot badges, Messenger/Facebook host separation, 60s decode-failure backoff, per-host D2D cache invalidation), zero-syscall cached `64×64` `.exe` icons, and software Direct2D hover preview cards with wrapped ellipsis trimming |
| **GitHub Store & Updater** | Curated catalog + custom `owner/repo` installer & manual update checker with heuristic Windows asset fallback and `.zip` / `.msi` / `.exe` extraction |

---

## Keyboard Shortcuts (Foreground-Scoped to Hub & Owned Docked Windows Only)

| Shortcut | Action |
| --- | --- |
| `Ctrl + T` | Open Home / New Tab dashboard |
| `Ctrl + W` | Close active tab |
| `Ctrl + Tab` / `Ctrl + Shift + Tab` | Cycle tabs |
| `Ctrl + 1..9` | Jump directly to tab 1–9 |
| `Ctrl + Shift + D` | Detach native app to standalone window |
| `Alt + ←` / `Alt + →` | WebView2 Back / Forward (unbound on native apps) |
| `Ctrl + R` | WebView2 Reload (unbound on native apps) |
| `Ctrl + K` / `Ctrl + N` / `Ctrl + Shift + [` / `]` | Messenger Desktop Mode: Search / New Message / Prev & Next Chat |

---

## Module Structure (`build.rs` + `src/` — 17 Files, 27,863 LOC)

| File | LOC | Responsibility |
| --- | ---: | --- |
| `build.rs` | 698 | Pure-Rust multi-res logo renderer (`16..256px`), fixed-Huffman LZ77 PNG encoder (`28.1 KB` `.ico`), `RT_MANIFEST` + x86-64 COFF `.rsrc` linker, auto-copy `WebView2Loader.dll` |
| `src/main.rs` | 101 | Single-instance mutex (`--multi` override), `WM_COPYDATA` handoff, Per-Monitor DPI v2, `OleInitialize` |
| `src/app.rs` | 5,197 | Main Win32 event loop, browser-style left nav (`Back`/`Reload`) hit-testing, persistent WASAPI worker (`audio_scan_gen`), COM STA re-entrancy guards, AdBlock Shield & Messenger quick toggles, notification activation & taskbar flash, fullscreen/multi-monitor orchestration |
| `src/webview.rs` | 4,323 | Shared WebView2 environment, tuned Chromium flags & locale sync, 12s idle release (immediate on language change), SSO cookie sharing, Messenger Desktop Mode injection & external link handoff, Instagram RAM/speed/telemetry/media optimizer, live per-tab AdBlock counter/picker, early `DOMContentLoaded` cosmetic CSS, SponsorBlock coalesced pool, Notification click-to-focus bridge, off-screen preview pauser |
| `src/dialogs.rs` | 3,459 | Software Direct2D Settings dialog (12 rows incl. Messenger Desktop Mode & privacy), **AdBlock Shield Control Panel** (toggles, Element Picker, live 6-list updater, smooth-scrolling log), and PerMonitorV2-aware dark owner-drawn Win32 form modals |
| `src/messenger.rs` | 2,614 | Built-in lightweight Messenger Desktop Mode engine (event-driven Meta `__d` hooks, clean desktop layout, resizable panes, Pinned Chats synced + local, Photo Viewer zoom/pan, dblclick-to-reply, right-click menus, Web Audio chime isolation, Live Privacy Suite, non-muted unread counter & DOM fallback notifications) |
| `src/dock.rs` | 2,261 | Native & Web `TabInstance` lifecycle, owned Win32 docking, authoritative Messenger unread override, Social smoothness protection, Unicode unread title parser, Toast self-unhide activation, destination-monitor DPI crop, graceful shutdown |
| `src/d2d.rs` | 2,015 | Software Direct2D/DirectWrite renderer for Home, Discover, sliding Tab Bar with top-left `[Home] [←] [↻]` browser controls, vector AdBlock Shield pill + count badge, unread count pills/dots, per-host WIC web favicons (with decode-fail backoff) & cached `64×64` `.exe` icons |
| `src/sys.rs` | 1,618 | `GetProcessTimes`-validated process tree snapshots, `CHILD_SHARED_WV2_ROOTS` tracking, UNC/extended path normalization, per-tab nested `TabCpuCapJob`, serialized EcoQoS, suspend/resume, subtle taskbar flash, DPI & monitor helpers |
| `src/adblock.rs` | 1,614 | Async-warmed 6-list ABP/uBO filter parser, 2-pass `$badfilter`, opt-in `$popup`/`$all`, zero-alloc `base_domain`, per-selector CSS emission, Google/Meta SSO safe-list with Instagram Loom/Ads pruning |
| `src/store.rs` | 900 | GitHub Releases API client (gzip/deflate, configurable timeouts, HTTPS-only redirect guard), curated catalog (Shared WebView2 Messenger & optimized Instagram), heuristic asset scorer, `.zip`/`.msi`/`.exe` installer |
| `src/config.rs` | 954 | Atomic `config.json` persistence, passive-save lock protection, Vietnamese default locale + WebView2 `Preferences` sync, Messenger Desktop Mode settings, one-time legacy `fmess` -> Messenger & default `Instagram` migrations, subdomain-aware AdBlock whitelist & custom cosmetic rules |
| `src/preview.rs` | 840 | Software Direct2D zero-GPU-overhead Tab Preview status card (wrapped + ellipsis-trimmed) & TopMost floating tooltip |
| `src/favicon.rs` | 461 | Async deduplicated WinHTTP & off-UI-thread live favicon persistence (Messenger/Facebook host mapping, anti-unread-dot overwrite, 60s decode-fail backoff, per-host dirty cache invalidation) |
| `src/tray.rs` | 304 | Embedded `IDI_APP_ICON` loader, System Tray icon with cached unread-count tooltip, `TaskbarCreated` recovery, quick media & mute menu |
| `src/sponsorblock.rs` | 286 | SHA-256 pure-Rust hasher & k-anonymity SponsorBlock WinHTTP client (5s interactive timeout, 64-entry zero-thread LRU cache) |
| `src/audio.rs` | 218 | Reusable `IMMDeviceEnumerator` WASAPI `IAudioSessionManager2` audio activity & mute control across process trees with shared-WebView2 isolation |

---

## Build & Test

### Requirements
- Windows 10/11 (x64) with Microsoft Edge WebView2 Runtime (pre-installed on Windows 11)
- Rust toolchain (`rustc` / `cargo` stable, GNU or MSVC x86-64 target — zero external `rc.exe`/`windres` needed)

### Commands

```powershell
# Run release unit & integration tests (12 suites: AdBlock whitelist/cosmetic, legacy fMess->Messenger & default Instagram migrations, WebView2 Vietnamese locale sync, Messenger URL/link/script engine, unread parser, UNC normalization, Job Object detach, SponsorBlock live, AdBlock 6-list sync)
cargo test --release -- --nocapture

# Build optimized stripped executable (~1.30 MB with embedded icon, manifest & auto-copied WebView2Loader.dll)
cargo build --release
```

Output binaries: `target/release/RustHub.exe` + `target/release/WebView2Loader.dll` (auto-copied by `build.rs`).

---

## Audit & Status Report

See **[AUDIT_REPORT.md](./AUDIT_REPORT.md)** for the full engineering status report covering all **43 blind independent QA & performance audit rounds (298 verified fixes across 4 waves + clean Round 43 verification, concluding with `AUDIT_CLEAN: 0 real issues found`)**, live RAM/CPU telemetry, and verification results.
