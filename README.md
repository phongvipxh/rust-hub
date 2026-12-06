# RustHub v6.0

Ultra-light native **Windows 11** desktop application hub written in pure **Rust + Win32 + Direct2D + WebView2** (`1.23 MB` single stripped binary with embedded multi-res logo, `0.00 ms` idle CPU, `~14.6 MB` Working Set RAM).

RustHub unifies **docked native Windows apps** (such as `ytm-rs`, `Spotifast`, `fMess`, or any attached desktop window) and **shared-process WebView2 web apps** (`YouTube`, `Facebook`, `Messenger`, `Instagram`, `Threads`, or custom URLs) inside one frameless, GPU-accelerated tabbed shell.

---

## Core Architecture & Highlights

| Layer | Implementation |
| --- | --- |
| **UI & Rendering** | Pure Win32 + Direct2D / DirectWrite dark frameless chrome, dynamic strip-only backbuffer (drops to tab bar height when a child covers the canvas), per-monitor DPI aware (`96–288 DPI`), embedded multi-res `.exe` logo (`16..256px`) via pure-Rust `build.rs` PE `.rsrc` |
| **Icons & Web Favicons** | Real web logos fetched asynchronously (`google.com/s2/favicons` + `/favicon.ico`) AND captured live via `ICoreWebView2_15::add_FaviconChanged`/`GetFavicon(PNG)`, cached atomically in `%LOCALAPPDATA%\RustHub\favicons\`, plus crisp `64×64` `.exe` icon extraction (`PrivateExtractIconsW`) on Home, Discover & Tab Bar |
| **Native App Docking** | Owned borderless top-level docking (`GWLP_HWNDPARENT`, NVIDIA OpenGL & WebView2 safe), `WM_WINDOWPOSCHANGING` lockstep sync (0-frame drag lag), top-crop `HRGN`, UIPI Administrator detection with full style rollback |
| **Resource & Process Control** | Per-tab nested Win32 Job Object (`15%` OS-kernel background CPU cap + crash-safe `KILL_ON_JOB_CLOSE` cleanly disarmed on detach/quit), EcoQoS + `MEMORY_PRIORITY_LOW` + smart per-app auto-sleep (`Never` / `WhenSilent` / `AfterIdle`), graceful `WM_CLOSE` shutdown |
| **Audio Intelligence** | Live WASAPI session polling across child process trees, per-tab Mute/Unmute, Auto-Mute Other Audio Tabs, System Tray quick media controls |
| **Shared WebView2 Engine & SSO** | Single lazy-loaded `ICoreWebView2Environment` shared across all web tabs (saves `400–800 MB` RAM) with native Chromium HTML5 PiP, `TrackingPrevention=NONE`, `3PCD`/`ThirdPartyStoragePartitioning` disabled, OS Primary Account SSO, and Google/YouTube/Meta OAuth whitelist so logins share seamlessly across tabs |
| **Built-in AdBlock (WebView2 only)** | 3-layer Rust engine (`ABPVN List`, `uBlock Origin Quick Fixes / Filters / Privacy`, `Peter Lowe`, `EasyList`) — `56,297` network rules + `18,702` cosmetic selectors, `0.347 µs/check` latency, zero CPU overhead on native apps |
| **YouTube SponsorBlock** | Privacy-preserving SHA-256 4-hex k-anonymity lookup (`sponsor.ajay.app`) proxied through Rust WinHTTP IPC, chapter-accurate timeline markers, auto-skip with Undo (`Hoàn tác`) toast, live Settings toggle |
| **YouTube Codec & Media Opt** | Synchronous `MediaSource` / `canPlayType` / `mediaCapabilities` codec selector (`Auto`, `BlockAv1`, `H264Only`, `H264_30fps`), YouTube Ambient Mode killer, off-screen social feed video pauser (WebRTC calls excluded) |
| **Zero-Copy Live Tab Preview** | DWM Thumbnail live preview popup on inactive tab hover |
| **GitHub Store & Updater** | Curated catalog + custom `owner/repo` installer & manual update checker with `.zip` / `.msi` / `.exe` extraction |

---

## Keyboard Shortcuts (Active Only When RustHub Is Foreground)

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

## Module Structure (`build.rs` + `src/` — 16 Files, 16,664 LOC)

| File | LOC | Responsibility |
| --- | ---: | --- |
| `build.rs` | 405 | Pure-Rust multi-resolution logo renderer (`16..256px`), `assets/rusthub.ico` emitter, and x86-64 COFF `.rsrc` resource linker |
| `src/main.rs` | 92 | Single-instance mutex (`--multi` override), `WM_COPYDATA` handoff, Per-Monitor DPI v2, `OleInitialize` |
| `src/app.rs` | 3,482 | Main Win32 event loop, tab/modal/hotkey/tray/fullscreen orchestration, lockstep move/resize sync |
| `src/dialogs.rs` | 2,081 | Hardware-clean Direct2D Settings dialog (9 cards + live AdBlock updater) & dark owner-drawn Win32 form modals |
| `src/webview.rs` | 2,017 | Shared WebView2 environment, SSO cookie sharing, live favicon capture, AdBlock/SponsorBlock/Codec scripts |
| `src/d2d.rs` | 1,679 | Direct2D/DirectWrite renderer for Home, Discover, Tab Bar, WIC web favicons & `64×64` `.exe` icons |
| `src/dock.rs` | 1,466 | Native & Web `TabInstance` lifecycle, owned Win32 docking, UIPI guard, EcoQoS/sleep, graceful shutdown |
| `src/adblock.rs` | 1,355 | Multi-list ABP/uBO filter parser, host-indexed matcher, `$options` splitter, Google/Meta SSO safe-list, cosmetic CSS |
| `src/sys.rs` | 1,082 | Win32 process tree snapshots, per-tab nested `TabCpuCapJob`, EcoQoS, suspend/resume, DPI & monitor helpers |
| `src/preview.rs` | 856 | Zero-copy DWM Live Tab Preview popup & TopMost floating tooltip |
| `src/store.rs` | 814 | GitHub Releases API client, curated catalog, asset scorer, `.zip`/`.msi`/`.exe` installer |
| `src/config.rs` | 383 | Atomic `config.json` persistence, defaults, curated web/native app definitions |
| `src/favicon.rs` | 280 | Async deduplicated WinHTTP favicon fetcher, WIC magic validator, atomic `%LOCALAPPDATA%\RustHub\favicons\` disk cache |
| `src/tray.rs` | 268 | Embedded `IDI_APP_ICON` loader (`LoadImageW`), System Tray icon, `TaskbarCreated` recovery, quick media & mute menu |
| `src/sponsorblock.rs` | 242 | SHA-256 pure-Rust hasher & k-anonymity SponsorBlock WinHTTP client with in-memory LRU cache |
| `src/audio.rs` | 162 | WASAPI `IAudioSessionManager2` audio activity & mute control across process trees |

---

## Build & Test

### Requirements
- Windows 10/11 (x64) with Microsoft Edge WebView2 Runtime (pre-installed on Windows 11)
- Rust toolchain (`rustc` / `cargo` stable, GNU or MSVC x86-64 target — zero external `rc.exe`/`windres` needed)

### Commands

```powershell
# Run release unit & integration tests (Job Object detach safety, SponsorBlock k-anonymity, AdBlock 6-list sync & bench)
cargo test --release -- --nocapture

# Build optimized stripped single-file executable (~1.23 MB with embedded icon)
cargo build --release
```

Output binary: `target/release/RustHub.exe` (keep `WebView2Loader.dll` next to it if running on systems without static loader fallback).

---

## Audit & Status Report

See **[AUDIT_REPORT.md](./AUDIT_REPORT.md)** for the full engineering status report covering all **9 blind independent QA audit rounds (140 verified fixes)**, live benchmark metrics, and verification results.
