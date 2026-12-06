# RustHub v6.0

Ultra-light native **Windows 11** desktop application hub written in pure **Rust + Win32 + Direct2D + WebView2** (`1.02 MB` stripped binary with compressed PNG multi-res icon & PerMonitorV2/CommonControls6 PE manifest, `0` idle timers when empty, `10.34 MB` Private / `17.29 MB` Working Set RAM).

RustHub unifies **docked native Windows apps** (such as `ytm-rs`, `Spotifast`, Tauri/Pake apps, or any attached desktop window) and **shared-process WebView2 web apps** (`YouTube`, `Facebook`, `Messenger`, `Instagram`, `Threads`, or custom URLs) inside one frameless, hardware-clean tabbed shell.

---

## Core Architecture & Highlights

| Layer | Implementation |
| --- | --- |
| **UI & Rendering** | Pure Win32 + software Direct2D/DirectWrite (`0 MB` host GPU VRAM) dark frameless chrome, dynamic TabBar-only backbuffer shrinking (`38 DIP` strip when a child tab is active; released on minimize/tray), per-monitor DPI aware (`96–288 DPI`), DPI-scaled `4 DIP` frameless resize frame, mouse-wheel tab-strip scrolling with overflow indicators, embedded multi-res `.exe` logo (`16..256px` fixed-Huffman LZ77 PNG) + `RT_MANIFEST` (`Common Controls v6`, `Win10/11`, `PerMonitorV2`) via pure-Rust `build.rs` PE `.rsrc` |
| **Icons & Web Favicons** | Real web logos fetched asynchronously (`google.com/s2/favicons` + `/favicon.ico`) AND captured live via `ICoreWebView2_15::add_FaviconChanged`/`GetFavicon(PNG)`, byte-deduped & cached atomically in `%LOCALAPPDATA%\RustHub\favicons\`, host-alias-scoped mirroring (`www.`/`m.`/`web.` only so multi-service subdomains like Gmail/Drive/YT Music Web never overwrite each other), plus zero-syscall cached `64×64` `.exe` icons (`PrivateExtractIconsW`) |
| **Native App Docking** | Owned borderless top-level docking (`GWLP_HWNDPARENT`, NVIDIA OpenGL & WebView2 safe), `WM_WINDOWPOSCHANGING` lockstep sync (0-frame drag lag), automatic recovery of self-minimized/maximized children, `WS_EX_TOOLWINDOW` + `SWP_FRAMECHANGED` re-assertion, UIPI Administrator detection with full style rollback, hung-window (`IsHungAppWindow`) deadlock guards |
| **Resource & Process Control** | Per-tab nested Win32 Job Object (`15%` OS-kernel background CPU cap + crash-safe `KILL_ON_JOB_CLOSE` cleanly disarmed on detach/quit), serialized per-tab EcoQoS + `MEMORY_PRIORITY_LOW` + smart per-app auto-sleep (`Never` / `WhenSilent` / `AfterIdle`, active on tray/minimize too while protecting active audio & Music apps), `GetProcessTimes` PID-reuse verification, `PENDING_CLOSE_PIDS` rapid-reopen protection, static-MSVC + loose-DLL WebView2 probing for `share_child_webview2_data`, graceful `WM_CLOSE` shutdown (even for sleeping apps & Windows `WM_ENDSESSION`) |
| **Audio Intelligence** | Single persistent parked MTA WASAPI worker thread (spawned only when live native tabs exist), push-event WebView2 audio/mute/title (`WM_WEBVIEW_TAB_STATE` — 0 polling COM IPC), per-tab Mute/Unmute, Auto-Mute Other Audio Tabs, System Tray quick media controls |
| **Shared WebView2 Engine & SSO** | Single lazy-loaded `ICoreWebView2Environment` shared across all web tabs (saves `400–800 MB` RAM) with `12s` idle release + off-thread PID-exit wait (zero `0x8007139F` UDF lock races), `ICoreWebView2_19` `LOW` memory pressure on inactive tabs, `TrySuspend` with active PiP deferral & audio teardown retry, native Chromium HTML5 PiP, `TrackingPrevention=NONE`, `3PCD`/`ThirdPartyStoragePartitioning` disabled, OS Primary Account SSO, and OAuth/sized-dialog popup preservation |
| **Built-in AdBlock (WebView2 only)** | Dual-mode 3-layer Rust engine (`FastTargeted` on YouTube/Facebook/Messenger/Instagram/Threads = **0 Mojo IPC** on `googlevideo.com`/`ytimg.com`/`fbcdn.net`; `FullAbp` skipping MEDIA/FONT/STYLESHEET elsewhere) using **ABPVN List**, **uBlock Origin Quick Fixes / Filters / Privacy**, **Peter Lowe**, and **EasyList** — `56,371` network rules + `18,702` cosmetic selectors, `0.347 µs/check`, non-blocking async off-thread warmup (`<0.5 ms` core seed), zero `$options` rule leaks, zero CPU overhead on native apps |
| **YouTube SponsorBlock** | Privacy-preserving SHA-256 4-hex k-anonymity lookup (`sponsor.ajay.app`) proxied through Rust WinHTTP IPC (max 4 concurrent fetches, 64-entry LRU cache), chapter-accurate `.ytp-chapters-container` timeline markers, SPA `yt-navigate-start` clean reset, auto-skip with overlap-safe & EOF-resuming Undo (`Hoàn tác`) toast |
| **YouTube Codec & Media Opt** | Default `"Auto"` preserves HW AV1/VP9/H.264 decoding (e.g. NVIDIA NVDEC); optional `"BlockAv1"`, `"H264Only"`, `"H264_30fps"` hooks guaranteed to run before initial `Navigate()`, YouTube Ambient Mode killer, subtree-scoped Meta `MutationObserver` & off-screen video pauser (WebRTC `srcObject` & active PiP excluded) |
| **Lightweight Tab Preview** | Zero-GPU-overhead software Direct2D hover status card & TopMost floating tooltip |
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

## Module Structure (`build.rs` + `src/` — 16 Files, 19,875 LOC)

| File | LOC | Responsibility |
| --- | ---: | --- |
| `build.rs` | 698 | Pure-Rust multi-res logo renderer (`16..256px`), fixed-Huffman LZ77 PNG encoder (`28.1 KB` `.ico`), `RT_MANIFEST` + x86-64 COFF `.rsrc` linker, auto-copy `WebView2Loader.dll` |
| `src/main.rs` | 100 | Single-instance mutex (`--multi` override), `WM_COPYDATA` handoff, Per-Monitor DPI v2, `OleInitialize` |
| `src/app.rs` | 4,218 | Main Win32 event loop, persistent WASAPI worker, COM STA re-entrancy guards, tab/modal/hotkey/tray/fullscreen/multi-monitor orchestration |
| `src/webview.rs` | 2,814 | Shared WebView2 environment, 12s idle release + UDF wait, SSO cookie sharing, live favicon capture, dual-mode AdBlock/SponsorBlock/Codec scripts, PiP-safe `TrySuspend` |
| `src/dialogs.rs` | 2,214 | Software Direct2D Settings dialog (9 cards + live AdBlock updater) & dark owner-drawn Win32 form modals with validation & DirectWrite ellipsis trimming |
| `src/dock.rs` | 1,948 | Native & Web `TabInstance` lifecycle, owned Win32 docking, static-MSVC WebView2 probing, UIPI guard, serialized EcoQoS/sleep, rapid-reopen kill cancel, graceful shutdown |
| `src/d2d.rs` | 1,846 | Software Direct2D/DirectWrite renderer for Home, Discover, sliding Tab Bar, WIC web favicons (with miss cooldown & corrupt self-heal) & cached `64×64` `.exe` icons |
| `src/adblock.rs` | 1,521 | Async-warmed 6-list ABP/uBO filter parser, zero-alloc `base_domain`, slash-path & regex `$options` splitter, Google/Meta SSO safe-list, cosmetic CSS |
| `src/sys.rs` | 1,302 | `GetProcessTimes`-validated process tree snapshots, per-tab nested `TabCpuCapJob`, serialized EcoQoS, suspend/resume, DPI, autohide taskbar & monitor helpers |
| `src/store.rs` | 864 | GitHub Releases API client (gzip/deflate + HTTPS-only redirect guard), curated catalog, heuristic asset scorer, `.zip`/`.msi`/`.exe` installer |
| `src/preview.rs` | 824 | Software Direct2D zero-GPU-overhead Tab Preview status card & TopMost floating tooltip |
| `src/config.rs` | 447 | Atomic `config.json` persistence, passive-save disk lock protection, corrupt backup, legacy URL migration |
| `src/favicon.rs` | 347 | Async deduplicated WinHTTP favicon fetcher (60s backoff), byte-equality dedup, WIC magic validator, atomic `%LOCALAPPDATA%\RustHub\favicons\` cache |
| `src/tray.rs` | 283 | Embedded `IDI_APP_ICON` loader (`LoadImageW`), System Tray icon, `TaskbarCreated` recovery, quick media & mute menu |
| `src/sponsorblock.rs` | 266 | SHA-256 pure-Rust hasher & k-anonymity SponsorBlock WinHTTP client with 64-entry LRU cache |
| `src/audio.rs` | 183 | Reusable `IMMDeviceEnumerator` WASAPI `IAudioSessionManager2` audio activity & mute control across process trees |

---

## Build & Test

### Requirements
- Windows 10/11 (x64) with Microsoft Edge WebView2 Runtime (pre-installed on Windows 11)
- Rust toolchain (`rustc` / `cargo` stable, GNU or MSVC x86-64 target — zero external `rc.exe`/`windres` needed)

### Commands

```powershell
# Run release unit & integration tests (Job Object detach safety, SponsorBlock k-anonymity, AdBlock 6-list sync & zero-$ leak verify)
cargo test --release -- --nocapture

# Build optimized stripped executable (~1.02 MB with embedded icon, manifest & auto-copied WebView2Loader.dll)
cargo build --release
```

Output binaries: `target/release/RustHub.exe` + `target/release/WebView2Loader.dll` (auto-copied by `build.rs`).

---

## Audit & Status Report

See **[AUDIT_REPORT.md](./AUDIT_REPORT.md)** for the full engineering status report covering all **22 blind independent QA & performance audit rounds (231 verified fixes, concluding with `AUDIT_CLEAN: 0 real issues found` on Round 22)**, live benchmark metrics, and verification results.
