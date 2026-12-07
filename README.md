# RustHub v6.0

Ultra-light native **Windows 11** desktop application hub written in pure **Rust + Win32 + Direct2D + WebView2** (`1.13 MB` stripped binary with compressed PNG multi-res icon & PerMonitorV2/CommonControls6 PE manifest, `0` idle timers when empty, `10.26 MB` Private / `13.99 MB` Working Set RAM).

RustHub unifies **docked native Windows apps** (such as `fMess`, `ytm-rs`, `Spotifast`, Tauri/Pake apps, or any attached desktop window) and **shared-process WebView2 web apps** (`YouTube`, `Facebook`, `Messenger`, `Instagram`, `Threads`, or custom URLs) inside one frameless, hardware-clean tabbed shell.

---

## Core Architecture & Highlights

| Layer | Implementation |
| --- | --- |
| **UI & Rendering** | Pure Win32 + software Direct2D/DirectWrite (`0 MB` host GPU VRAM) dark frameless chrome, dynamic TabBar-only backbuffer shrinking (`38 DIP` strip when a child tab is active; released on minimize/tray), per-monitor DPI aware (`96–288 DPI`) with full `WM_DPICHANGED` handling across main window, D2D panels, and Win32 form modals, crisp vector **AdBlock Shield + live blocked badge** (`0..99+`) in TabBar, **unread count pills (`1..9+`) / dots** on chat/social tabs, embedded multi-res `.exe` logo (`16..256px` fixed-Huffman LZ77 PNG) + `RT_MANIFEST` via pure-Rust `build.rs` PE `.rsrc` |
| **Built-in AdBlock Shield & Control Panel (WebView2)** | Dual-mode 3-layer Rust engine (`FastTargeted` on YouTube/Facebook/Messenger/Instagram/Threads = **0 Mojo IPC** on `googlevideo.com`/`ytimg.com`/`fbcdn.net`; `FullAbp` skipping MEDIA/FONT/STYLESHEET elsewhere) using **6 live lists** (**ABPVN List**, **uBlock Origin Quick Fixes / Filters / Privacy**, **Peter Lowe**, **EasyList**) — `59,104` network rules + `18,709` cosmetic selectors (`77,813` total), **`0.346 µs/check`**, early `DOMContentLoaded` cosmetic CSS injection (zero multi-second ad FOUC), opt-in `$popup`/`$popunder`/`$all`, 2-pass `$badfilter`, plus a dedicated **Software Direct2D AdBlock Control Panel** featuring per-site Whitelist toggle, global & SponsorBlock switches, interactive **Element Picker** (cross-origin `<iframe>` safe, sanitized CSS rules), custom rule reset, live 6-list Filter Updater, and scrollable Recent Blocked Log |
| **fMess, Social & Notification Pipeline** | Dedicated smoothness & notification pipeline for both native chat apps (`fMess`) and WebView2 social apps (`Messenger`, `Facebook`, `Instagram`, `Threads`): exempts `Social` + `sleep_policy == "Never"` apps from aggressive background CPU capping and `EmptyWorkingSet` trimming; real-time Unicode unread title parser (`(N)` + localized phrase fallback) syncing TabBar red badges, System Tray tooltip summary, and subtle taskbar flash (`FLASHW_TRAY \| FLASHW_TIMERNOFG`); clicking a Windows Toast or Web Notification restores RustHub and jumps straight to the exact tab (`check_self_unhidden` + `WM_WEBVIEW_FOCUS_TAB`); same-site HTTPS notification permission auto-grant strictly scoped to each tab's configured app origin |
| **Shared WebView2 Engine, RAM/CPU & SSO** | Single lazy-loaded `ICoreWebView2Environment` shared across all web tabs (saves `400–800 MB` RAM) with `12s` idle release + off-thread PID-exit wait (zero `0x8007139F` UDF lock races), trimmed Edge runtime bloat (`msEdgeReadAloud`, `msEdgeWorkspaces`, `msEdgeSplitScreen`, `msEdgeDrop`, `msEdgeWallet`, `msEdgeHubApps`, `msWebOOUI`, `msPdfOOUI`, `LensOverlay` disabled), `--num-raster-threads=2`, `--disk-cache-size=160 MB`, `--media-cache-size=64 MB`, `--js-flags=--max-old-space-size=384`, `ICoreWebView2_19` `LOW` memory target on background tabs, PiP-safe `TrySuspend`, `TrackingPrevention=NONE` + OS Primary Account SSO, and OAuth/sized-dialog popup preservation |
| **YouTube SponsorBlock & Media Opt** | Privacy-preserving SHA-256 4-hex k-anonymity lookup (`sponsor.ajay.app`) via Rust WinHTTP IPC (5s interactive timeout, 64-entry zero-thread LRU fast-path, coalesced 4-worker pool that never drops rapid Shorts swipes), chapter-accurate `.ytp-chapters-container` timeline markers, `yt-player-updated` + `onTimeUpdate` Shorts/SPA detection, overlap-safe & EOF-resuming Undo (`Hoàn tác`) toast, off-screen hover-preview `<video>` `IntersectionObserver` pauser, and optional YouTube codec controller (`Auto` / `BlockAv1` / `H264Only` / `H264_30fps`) |
| **Native App Docking & Process Control** | Owned borderless top-level docking (`GWLP_HWNDPARENT`), `WM_WINDOWPOSCHANGING` lockstep sync (0-frame drag lag), destination-monitor DPI crop scaling, UIPI Administrator detection with full style rollback, UNC network-share path normalization, per-tab nested Win32 Job Object (`15%` OS-kernel background CPU cap + crash-safe `KILL_ON_JOB_CLOSE` cleanly disarmed on detach/quit), serialized EcoQoS + `MEMORY_PRIORITY_LOW`, `GetProcessTimes` PID-reuse verification, `PENDING_CLOSE_PIDS` rapid-reopen protection, static-MSVC WebView2 probing for shared child WebView2, and graceful parallel `WM_CLOSE` shutdown |
| **Audio Intelligence** | Single persistent parked MTA WASAPI worker thread with `audio_scan_gen` stale-snapshot protection, push-event WebView2 audio/mute/title (`WM_WEBVIEW_TAB_STATE` — 0 polling COM IPC), per-tab Mute/Unmute, Auto-Mute Other Audio Tabs, System Tray quick media controls |
| **Icons, Favicons & Tab Preview** | Async deduplicated WinHTTP + live `ICoreWebView2_15` favicon capture (strictly off-UI-thread, never overwrites clean cached logos with transient unread-dot badges, per-host D2D cache invalidation), zero-syscall cached `64×64` `.exe` icons, and software Direct2D hover preview cards with wrapped ellipsis trimming |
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

---

## Module Structure (`build.rs` + `src/` — 16 Files, 23,552 LOC)

| File | LOC | Responsibility |
| --- | ---: | --- |
| `build.rs` | 698 | Pure-Rust multi-res logo renderer (`16..256px`), fixed-Huffman LZ77 PNG encoder (`28.1 KB` `.ico`), `RT_MANIFEST` + x86-64 COFF `.rsrc` linker, auto-copy `WebView2Loader.dll` |
| `src/main.rs` | 100 | Single-instance mutex (`--multi` override), `WM_COPYDATA` handoff, Per-Monitor DPI v2, `OleInitialize` |
| `src/app.rs` | 4,788 | Main Win32 event loop, persistent WASAPI worker (`audio_scan_gen`), COM STA re-entrancy guards, AdBlock Shield & modal chaining, notification activation & taskbar flash, fullscreen/multi-monitor orchestration |
| `src/webview.rs` | 3,818 | Shared WebView2 environment, tuned Chromium flags, 12s idle release, SSO cookie sharing, live per-tab AdBlock counter/picker, early `DOMContentLoaded` cosmetic CSS, SponsorBlock coalesced pool, Notification click-to-focus bridge, off-screen preview pauser |
| `src/dialogs.rs` | 3,406 | Software Direct2D Settings dialog, **AdBlock Shield Control Panel** (toggles, Element Picker, live 6-list updater, smooth-scrolling log), and PerMonitorV2-aware dark owner-drawn Win32 form modals |
| `src/dock.rs` | 2,158 | Native & Web `TabInstance` lifecycle, owned Win32 docking, `fMess`/Social smoothness protection, Unicode unread title parser, Toast self-unhide activation, destination-monitor DPI crop, graceful shutdown |
| `src/d2d.rs` | 1,973 | Software Direct2D/DirectWrite renderer for Home, Discover, sliding Tab Bar, vector AdBlock Shield pill + count badge, unread count pills/dots, per-host WIC web favicons & cached `64×64` `.exe` icons |
| `src/adblock.rs` | 1,607 | Async-warmed 6-list ABP/uBO filter parser, 2-pass `$badfilter`, opt-in `$popup`/`$all`, zero-alloc `base_domain`, per-selector CSS emission, Google/Meta SSO safe-list |
| `src/sys.rs` | 1,352 | `GetProcessTimes`-validated process tree snapshots, UNC/extended path normalization, per-tab nested `TabCpuCapJob`, serialized EcoQoS, suspend/resume, subtle taskbar flash, DPI & monitor helpers |
| `src/store.rs` | 916 | GitHub Releases API client (gzip/deflate, configurable timeouts, HTTPS-only redirect guard), curated catalog, heuristic asset scorer, `.zip`/`.msi`/`.exe` installer |
| `src/preview.rs` | 840 | Software Direct2D zero-GPU-overhead Tab Preview status card (wrapped + ellipsis-trimmed) & TopMost floating tooltip |
| `src/config.rs` | 684 | Atomic `config.json` persistence, passive-save lock protection, subdomain-aware AdBlock whitelist & sanitized per-host custom cosmetic rules |
| `src/favicon.rs` | 439 | Async deduplicated WinHTTP & off-UI-thread live favicon persistence (anti-unread-dot overwrite + per-host dirty cache invalidation) |
| `src/tray.rs` | 304 | Embedded `IDI_APP_ICON` loader, System Tray icon with cached unread-count tooltip, `TaskbarCreated` recovery, quick media & mute menu |
| `src/sponsorblock.rs` | 286 | SHA-256 pure-Rust hasher & k-anonymity SponsorBlock WinHTTP client (5s interactive timeout, 64-entry zero-thread LRU cache) |
| `src/audio.rs` | 183 | Reusable `IMMDeviceEnumerator` WASAPI `IAudioSessionManager2` audio activity & mute control across process trees |

---

## Build & Test

### Requirements
- Windows 10/11 (x64) with Microsoft Edge WebView2 Runtime (pre-installed on Windows 11)
- Rust toolchain (`rustc` / `cargo` stable, GNU or MSVC x86-64 target — zero external `rc.exe`/`windres` needed)

### Commands

```powershell
# Run release unit & integration tests (6 suites: AdBlock whitelist/cosmetic, unread parser, UNC normalization, Job Object detach, SponsorBlock live, AdBlock 6-list sync + opt-in $popup + 0 $ leak)
cargo test --release -- --nocapture

# Build optimized stripped executable (~1.13 MB with embedded icon, manifest & auto-copied WebView2Loader.dll)
cargo build --release
```

Output binaries: `target/release/RustHub.exe` + `target/release/WebView2Loader.dll` (auto-copied by `build.rs`).

---

## Audit & Status Report

See **[AUDIT_REPORT.md](./AUDIT_REPORT.md)** for the full engineering status report covering all **33 blind independent QA & performance audit rounds (278 verified fixes across 3 waves, concluding with `AUDIT_CLEAN: 0 real issues found` on Round 33)**, live RAM/CPU telemetry, and verification results.
