# RustHub v6.0

Ultra-light native **Windows 11** desktop application hub written in pure **Rust + Win32 + Direct2D + WebView2** (`974 KB` single stripped binary, `0.00 ms` idle CPU, `~12 MB` Private RAM).

RustHub unifies **docked native Windows apps** (such as `ytm-rs`, `Spotifast`, `fMess`, or any attached desktop window) and **shared-process WebView2 web apps** (`YouTube`, `Facebook`, `Messenger`, `Instagram`, `Threads`, or custom URLs) inside one frameless, GPU-accelerated tabbed shell.

---

## Core Architecture & Highlights

| Layer | Implementation |
| --- | --- |
| **UI & Rendering** | Pure Win32 + Direct2D / DirectWrite dark frameless chrome, dynamic strip-only backbuffer (drops to tab bar height when a child covers the canvas; `0 MB` software buffer in fullscreen PiP), per-monitor DPI aware (`96–288 DPI`) |
| **Native App Docking** | Owned borderless top-level docking (`GWLP_HWNDPARENT`, NVIDIA OpenGL & WebView2 safe), `WM_WINDOWPOSCHANGING` lockstep sync (0-frame drag lag), top-crop `HRGN`, UIPI Administrator detection with full style rollback |
| **Resource & Process Control** | Per-tab nested Win32 Job Object (`15%` OS-kernel background CPU cap + crash-safe `KILL_ON_JOB_CLOSE` cleanly disarmed on detach/quit), EcoQoS + `MEMORY_PRIORITY_LOW` + smart per-app auto-sleep (`Never` / `WhenSilent` / `AfterIdle`), graceful `WM_CLOSE` shutdown |
| **Audio Intelligence** | Live WASAPI session polling across child process trees, per-tab Mute/Unmute, Auto-Mute Other Audio Tabs, System Tray quick media controls |
| **Shared WebView2 Engine** | Single lazy-loaded `ICoreWebView2Environment` shared across all web tabs (saves `400–800 MB` RAM), GPU rasterization + zero-copy + `--process-per-site`, `ICoreWebView2_19` Low-Memory target for inactive tabs, `ICoreWebView2_3::TrySuspend`/`Resume` with generation-guarded race protection |
| **Built-in AdBlock (WebView2 only)** | 3-layer Rust engine (`ABPVN List`, `uBlock Origin Quick Fixes / Filters / Privacy`, `Peter Lowe`, `EasyList`) — `56,286` network rules + `18,702` cosmetic selectors, `0.345 µs/check` latency, zero CPU overhead on native apps |
| **YouTube SponsorBlock** | Privacy-preserving SHA-256 4-hex k-anonymity lookup (`sponsor.ajay.app`) proxied through Rust WinHTTP IPC, chapter-accurate timeline markers, auto-skip with Undo (`Hoàn tác`) toast, live Settings toggle |
| **YouTube Codec & Media Opt** | Synchronous `MediaSource` / `canPlayType` / `mediaCapabilities` codec selector (`Auto`, `BlockAv1`, `H264Only`, `H264_30fps`), YouTube Ambient Mode killer, off-screen social feed video pauser (WebRTC calls excluded) |
| **Picture-in-Picture (PiP)** | Floating TopMost window with Video Focus mode (WebView2 pure-video overlay & native top-crop), monitor fullscreen with Windows 11 taskbar auto-hide + Alt+Tab visibility, per-tab mute, return-to-tab on `Alt+F4` |
| **Zero-Copy Live Tab Preview** | DWM Thumbnail live preview popup on inactive tab hover |
| **GitHub Store & Updater** | Curated catalog + custom `owner/repo` installer & manual update checker with `.zip` / `.msi` / `.exe` extraction |

---

## Keyboard Shortcuts (Active Only When RustHub Is Foreground)

| Shortcut | Action |
| --- | --- |
| `Ctrl + T` | Open Home / New Tab dashboard |
| `Ctrl + W` | Close active tab (or focused PiP tab) |
| `Ctrl + Tab` / `Ctrl + Shift + Tab` | Cycle tabs (skips floating PiP windows) |
| `Ctrl + 1..9` | Jump directly to tab 1–9 |
| `Ctrl + Shift + P` | Toggle Picture-in-Picture |
| `Ctrl + Shift + D` | Detach native app to standalone window (or return WebView2 PiP) |
| `Alt + ←` / `Alt + →` | WebView2 Back / Forward (unbound on native apps) |
| `Ctrl + R` | WebView2 Reload (unbound on native apps) |

---

## Module Structure (`src/` — 15 Modules, 18,127 LOC)

| File | LOC | Responsibility |
| --- | ---: | --- |
| `src/main.rs` | 100 | Single-instance mutex (`--multi` override), `WM_COPYDATA` handoff, Per-Monitor DPI v2, `OleInitialize` |
| `src/app.rs` | 3,827 | Main Win32 event loop, tab/modal/hotkey/tray/fullscreen orchestration, lockstep move/resize sync |
| `src/dialogs.rs` | 2,194 | Hardware-clean Direct2D Settings dialog (9 cards + live AdBlock updater) & dark owner-drawn Win32 form modals |
| `src/webview.rs` | 2,136 | Shared WebView2 environment, COM STA re-entrancy-safe `WebTabSlot`, AdBlock/SponsorBlock/Codec/VideoFocus scripts |
| `src/dock.rs` | 1,849 | Native & Web `TabInstance` lifecycle, owned Win32 docking, UIPI guard, EcoQoS/sleep, graceful shutdown |
| `src/d2d.rs` | 1,826 | Direct2D/DirectWrite renderer for Home, Discover, Tab Bar, Overlays, and strip-optimized PiP chrome |
| `src/adblock.rs` | 1,407 | Multi-list ABP/uBO filter parser, host-indexed matcher, `$options` splitter, cosmetic CSS generator |
| `src/sys.rs` | 1,157 | Win32 process tree snapshots, per-tab nested `TabCpuCapJob`, EcoQoS, suspend/resume, DPI & monitor helpers |
| `src/preview.rs` | 902 | Zero-copy DWM Live Tab Preview popup & TopMost floating tooltip |
| `src/store.rs` | 857 | GitHub Releases API client, curated catalog, asset scorer, `.zip`/`.msi`/`.exe` installer |
| `src/pip.rs` | 782 | Floating Picture-in-Picture TopMost host window, DPI-aware geometry, fullscreen taskbar/Alt+Tab handling |
| `src/config.rs` | 408 | Atomic `config.json` persistence, defaults, curated web/native app definitions |
| `src/sponsorblock.rs` | 266 | SHA-256 pure-Rust hasher & k-anonymity SponsorBlock WinHTTP client with in-memory LRU cache |
| `src/tray.rs` | 246 | System Tray icon, `TaskbarCreated` recovery, quick media & mute context menu |
| `src/audio.rs` | 170 | WASAPI `IAudioSessionManager2` audio activity & mute control across process trees |

---

## Build & Test

### Requirements
- Windows 10/11 (x64) with Microsoft Edge WebView2 Runtime (pre-installed on Windows 11)
- Rust toolchain (`rustc` / `cargo` stable, MSVC target)

### Commands

```powershell
# Run release unit & integration tests (Job Object detach safety, SponsorBlock k-anonymity, AdBlock 6-list sync & bench)
cargo test --release -- --nocapture

# Build optimized stripped single-file executable (~974 KB)
cargo build --release
```

Output binary: `target/release/RustHub.exe` (keep `WebView2Loader.dll` next to it if running on systems without static loader fallback).

---

## Audit & Status Report

See **[AUDIT_REPORT.md](./AUDIT_REPORT.md)** for the full engineering status report covering all **9 blind independent QA audit rounds (140 verified fixes)**, live benchmark metrics, and verification results.
