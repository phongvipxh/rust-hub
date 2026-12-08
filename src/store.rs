use crate::config::{EnvEntry, HubAppEntry};
use crate::sys::to_wide;
use std::ffi::c_void;
use std::fs;
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::core::PCWSTR;
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpCrackUrl, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts, URL_COMPONENTS,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_DECOMPRESSION_FLAG_DEFLATE,
    WINHTTP_DECOMPRESSION_FLAG_GZIP, WINHTTP_FLAG_SECURE, WINHTTP_OPTION_DECOMPRESSION, WINHTTP_OPTION_REDIRECT_POLICY,
    WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP, WINHTTP_QUERY_CONTENT_LENGTH,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
pub struct CatalogAppItem {
    pub id: String,
    pub name: String,
    pub description: String,
    pub category: String,      // "Music", "Video", "Social"
    pub stack_tag: String,     // "Rust · egui", "Rust · Tauri", "Shared WebView2", "Native C++"
    pub git_hub_repo: String,  // empty for Shared WebView2 instant web apps
    pub asset_pattern: String,
    pub install_folder: String,
    pub preferred_exe: String,
    pub web_url: String,       // non-empty for Shared WebView2 instant web apps
    pub wake_arguments: String,
    pub sleep_policy: String,
    pub sleep_after_minutes: i32,
    pub default_env: Vec<EnvEntry>,
}

#[derive(Debug, Clone, Default)]
pub struct GitHubReleaseInfo {
    #[allow(dead_code)]
    pub repo: String,
    pub tag_name: String,
    pub normalized_version: String,
    pub asset_name: String,
    pub download_url: String,
    pub asset_size_bytes: u64,
    pub error: String,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateCheckResult {
    pub app_id: String,
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub release: GitHubReleaseInfo,
    pub error: String,
}

pub fn get_curated_catalog() -> Vec<CatalogAppItem> {
    vec![
        // --- Built-in Shared WebView2 Instant Apps (1 shared browser engine, ~0 MB when closed!) ---
        CatalogAppItem {
            id: "web-youtube".into(),
            name: "YouTube (WebView2)".into(),
            description: "Xem YouTube trong WebView2 gộp — chặn QC, SponsorBlock, Auto-HD thích ứng mạng & PiP gốc (không cần cài app).".into(),
            category: "Video".into(),
            stack_tag: "WebView2 gộp".into(),
            git_hub_repo: String::new(),
            asset_pattern: String::new(),
            install_folder: String::new(),
            preferred_exe: String::new(),
            web_url: "https://www.youtube.com".into(),
            wake_arguments: String::new(),
            sleep_policy: "WhenSilent".into(),
            sleep_after_minutes: 3,
            default_env: vec![],
        },
        CatalogAppItem {
            id: "web-ytmusic".into(),
            name: "YT Music (WebView2)".into(),
            description: "Nghe YouTube Music trên WebView2 gộp — chặn QC & upsell, SponsorBlock, 0% GPU animation nền & không ngủ khi phát nhạc.".into(),
            category: "Music".into(),
            stack_tag: "WebView2 gộp".into(),
            git_hub_repo: String::new(),
            asset_pattern: String::new(),
            install_folder: String::new(),
            preferred_exe: String::new(),
            web_url: "https://music.youtube.com".into(),
            wake_arguments: String::new(),
            sleep_policy: "WhenSilent".into(),
            sleep_after_minutes: 5,
            default_env: vec![],
        },
        CatalogAppItem {
            id: "web-spotify".into(),
            name: "Spotify (WebView2)".into(),
            description: "Spotify Web trong WebView2 gộp — chặn QC/telemetry, dừng video Canvas khi ẩn tab, giữ Widevine DRM & Spotify Connect mượt.".into(),
            category: "Music".into(),
            stack_tag: "WebView2 gộp".into(),
            git_hub_repo: String::new(),
            asset_pattern: String::new(),
            install_folder: String::new(),
            preferred_exe: String::new(),
            web_url: "https://open.spotify.com".into(),
            wake_arguments: String::new(),
            sleep_policy: "WhenSilent".into(),
            sleep_after_minutes: 5,
            default_env: vec![],
        },
        CatalogAppItem {
            id: "web-facebook".into(),
            name: "Facebook".into(),
            description: "Lướt Facebook gọn sạch trong cùng 1 nhân WebView2, chung cookies 100% với Messenger & tự ngủ sau 2 phút.".into(),
            category: "Social".into(),
            stack_tag: "WebView2 gộp".into(),
            git_hub_repo: String::new(),
            asset_pattern: String::new(),
            install_folder: String::new(),
            preferred_exe: String::new(),
            web_url: "https://www.facebook.com".into(),
            wake_arguments: String::new(),
            sleep_policy: "WhenSilent".into(),
            sleep_after_minutes: 2,
            default_env: vec![],
        },
        CatalogAppItem {
            id: "web-messenger".into(),
            name: "Messenger".into(),
            description: "Messenger Desktop chuẩn fMess trong WebView2 gộp — chung cookies 100% với Facebook, nhẹ hơn ~350 MB RAM, ghim chat, double-click trả lời, zoom ảnh & bảo mật.".into(),
            category: "Social".into(),
            stack_tag: "WebView2 gộp".into(),
            git_hub_repo: String::new(),
            asset_pattern: String::new(),
            install_folder: String::new(),
            preferred_exe: String::new(),
            web_url: "https://www.facebook.com/messages/".into(),
            wake_arguments: String::new(),
            sleep_policy: "Never".into(),
            sleep_after_minutes: 0,
            default_env: vec![],
        },
        CatalogAppItem {
            id: "web-instagram".into(),
            name: "Instagram".into(),
            description: "Instagram trong WebView2 gộp tối ưu RAM/tốc độ: chặn telemetry & bài tài trợ, giải mã ảnh async, tự ngắt video/animation nền và ngủ thông minh sau 2 phút.".into(),
            category: "Social".into(),
            stack_tag: "WebView2 gộp".into(),
            git_hub_repo: String::new(),
            asset_pattern: String::new(),
            install_folder: String::new(),
            preferred_exe: String::new(),
            web_url: "https://www.instagram.com".into(),
            wake_arguments: String::new(),
            sleep_policy: "WhenSilent".into(),
            sleep_after_minutes: 2,
            default_env: vec![],
        },
        CatalogAppItem {
            id: "web-threads".into(),
            name: "Threads".into(),
            description: "Lướt Threads tức thì, chung cookies Meta, chặn telemetry/bài tài trợ, giải mã ảnh async và tự đóng băng RAM sau 2 phút ẩn.".into(),
            category: "Social".into(),
            stack_tag: "WebView2 gộp".into(),
            git_hub_repo: String::new(),
            asset_pattern: String::new(),
            install_folder: String::new(),
            preferred_exe: String::new(),
            web_url: "https://www.threads.com".into(),
            wake_arguments: String::new(),
            sleep_policy: "WhenSilent".into(),
            sleep_after_minutes: 2,
            default_env: vec![],
        },
        CatalogAppItem {
            id: "web-tiktok".into(),
            name: "TikTok".into(),
            description: "Xem TikTok Web giữ nguyên chất lượng HD gốc, chặn telemetry/quảng cáo không tốn IPC, ẩn banner tải app và tự ngủ sau 2 phút im lặng.".into(),
            category: "Social".into(),
            stack_tag: "WebView2 gộp".into(),
            git_hub_repo: String::new(),
            asset_pattern: String::new(),
            install_folder: String::new(),
            preferred_exe: String::new(),
            web_url: "https://www.tiktok.com".into(),
            wake_arguments: String::new(),
            sleep_policy: "WhenSilent".into(),
            sleep_after_minutes: 2,
            default_env: vec![],
        },
        // --- Native Rust / C++ Desktop Apps (GitHub auto-install + manual update check) ---
        CatalogAppItem {
            id: "stream-tube".into(),
            name: "Stream Tube".into(),
            description: "YouTube native siêu nhẹ (Rust + GPUI + libmpv, không Chromium), không quảng cáo, sẵn SponsorBlock, DeArrow & Return YouTube Dislike.".into(),
            category: "Video".into(),
            stack_tag: "Rust · GPUI + mpv".into(),
            git_hub_repo: "Avaneesh-Inamdar/Stream-Tube-Desktop".into(),
            asset_pattern: "StreamTube-*-windows-x64.zip".into(),
            install_folder: "StreamTube".into(),
            preferred_exe: "streamtube.exe".into(),
            web_url: String::new(),
            wake_arguments: String::new(),
            sleep_policy: "WhenSilent".into(),
            sleep_after_minutes: 5,
            default_env: vec![],
        },
        CatalogAppItem {
            id: "ytm-rs".into(),
            name: "YT Music (Native)".into(),
            description: "Nghe nhạc YouTube Music native, lời karaoke đồng bộ, không Electron, tự cập nhật tích hợp.".into(),
            category: "Music".into(),
            stack_tag: "Rust · egui".into(),
            git_hub_repo: "grapedjuice/ytm-rs".into(),
            asset_pattern: "ytm-rs-portable-*.zip".into(),
            install_folder: "ytm-rs".into(),
            preferred_exe: "ytm-rs.exe".into(),
            web_url: String::new(),
            wake_arguments: String::new(),
            sleep_policy: "Never".into(),
            sleep_after_minutes: 0,
            default_env: vec![EnvEntry {
                key: "YTM_NATIVE_TITLEBAR".into(),
                value: "1".into(),
            }],
        },
        CatalogAppItem {
            id: "spotifast".into(),
            name: "Spotifast (Native)".into(),
            description: "Spotify native siêu nhanh, hỗ trợ Soloist & Spotify Connect, cập nhật trực tiếp từ GitHub.".into(),
            category: "Music".into(),
            stack_tag: "Rust · egui".into(),
            git_hub_repo: "crmne/spotifast".into(),
            asset_pattern: "spotifast-*-x86_64-pc-windows-msvc.zip".into(),
            install_folder: "Spotifast".into(),
            preferred_exe: "spotifast.exe".into(),
            web_url: String::new(),
            wake_arguments: "show".into(),
            sleep_policy: "Never".into(),
            sleep_after_minutes: 0,
            default_env: vec![],
        },
    ]
}

pub fn normalize_github_repo(input: &str) -> String {
    let mut s = input.trim();
    for prefix in [
        "https://github.com/",
        "http://github.com/",
        "github.com/",
    ] {
        if let Some(rest) = s
            .get(..prefix.len())
            .filter(|p| p.eq_ignore_ascii_case(prefix))
            .map(|_| &s[prefix.len()..])
        {
            s = rest;
            break;
        }
    }
    s = s.trim_matches('/');
    if s.as_bytes().len() > 4 && s.as_bytes()[s.len() - 4..].eq_ignore_ascii_case(b".git") {
        s = &s[..s.len() - 4];
    }
    let parts: Vec<&str> = s.split('/').filter(|p| !p.is_empty()).collect();
    if parts.len() >= 2 {
        format!("{}/{}", parts[0].trim(), parts[1].trim())
    } else {
        String::new()
    }
}

pub fn fetch_latest_release(repo: &str, asset_pattern: &str) -> GitHubReleaseInfo {
    let mut info = GitHubReleaseInfo {
        repo: repo.to_string(),
        ..Default::default()
    };
    if repo.is_empty() {
        info.error = "Thiếu đường dẫn GitHub repo.".into();
        return info;
    }
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let mut latest_404 = false;
    match winhttp_get_bytes(
        &url,
        Some("Accept: application/vnd.github+json\r\n"),
        None::<fn(u64, u64)>,
    ) {
        Ok((status, data)) => {
            if status == 403 {
                info.error = "GitHub giới hạn lượt API (thử lại sau ít phút).".into();
                return info;
            } else if status == 404 {
                latest_404 = true;
            } else if !(200..300).contains(&status) {
                info.error = format!("GitHub trả về mã lỗi HTTP {status}.");
                return info;
            } else if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&data) {
                if populate_release_from_json(&val, repo, asset_pattern, &mut info) {
                    return info;
                }
            }
        }
        Err(e) => {
            info.error = format!("Lỗi kết nối GitHub: {e}");
            return info;
        }
    }

    // Fallback for multi-platform repos (e.g. Stream-Tube-Desktop interleaving `android-v1.2.x` APK releases
    // with desktop `v1.0.x` Windows ZIP releases): scan recent 10 releases for the newest non-draft,
    // non-prerelease release that contains a matching Windows x64 asset!
    let list_url = format!("https://api.github.com/repos/{repo}/releases?per_page=10");
    if let Ok((status, data)) = winhttp_get_bytes(
        &list_url,
        Some("Accept: application/vnd.github+json\r\n"),
        None::<fn(u64, u64)>,
    ) {
        if status == 403 {
            info.error = "GitHub giới hạn lượt API (thử lại sau ít phút).".into();
            return info;
        }
        if (200..300).contains(&status) {
            if let Ok(serde_json::Value::Array(arr)) = serde_json::from_slice::<serde_json::Value>(&data) {
                if let Some(best) = select_best_windows_release(&arr, repo, asset_pattern) {
                    return best;
                }
            }
        }
    }

    if info.download_url.is_empty() {
        info.error = if latest_404 {
            "Không tìm thấy Releases cho repo này.".into()
        } else {
            "Không tìm thấy gói Windows x64 phù hợp trong các bản phát hành gần nhất.".into()
        };
    }
    info
}

fn populate_release_from_json(
    val: &serde_json::Value,
    repo: &str,
    asset_pattern: &str,
    info: &mut GitHubReleaseInfo,
) -> bool {
    let mut cand = GitHubReleaseInfo {
        repo: repo.to_string(),
        tag_name: val
            .get("tag_name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        ..Default::default()
    };
    cand.normalized_version = HubAppEntry::normalize_version(&cand.tag_name);
    if let Some(assets) = val.get("assets").and_then(|v| v.as_array()) {
        pick_best_asset(assets, asset_pattern, &mut cand);
    }
    if !cand.download_url.is_empty() {
        *info = cand;
        true
    } else {
        false
    }
}

fn select_best_windows_release(
    releases: &[serde_json::Value],
    repo: &str,
    asset_pattern: &str,
) -> Option<GitHubReleaseInfo> {
    for rel in releases {
        if rel.get("draft").and_then(|v| v.as_bool()).unwrap_or(false)
            || rel.get("prerelease").and_then(|v| v.as_bool()).unwrap_or(false)
        {
            continue;
        }
        let mut info = GitHubReleaseInfo::default();
        if populate_release_from_json(rel, repo, asset_pattern, &mut info) {
            return Some(info);
        }
    }
    None
}

fn pick_best_asset(assets: &[serde_json::Value], pattern: &str, info: &mut GitHubReleaseInfo) {
    // Only Windows installer/archive assets scoring > 0 (.zip/.exe/.msi) may match — never metadata like latest.yml or checksums.txt!
    let mut best_score = 0i32;
    for a in assets {
        let name = a.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let dl = a
            .get("browser_download_url")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let size = a.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
        if name.is_empty() || dl.is_empty() {
            continue;
        }
        let lower = name.to_lowercase();
        if lower.ends_with(".sha256")
            || lower.ends_with(".sig")
            || lower.ends_with(".blockmap")
            || lower.ends_with(".zsync")
            || lower.ends_with(".dmg")
            || lower.ends_with(".appimage")
            || lower.ends_with(".deb")
            || lower.ends_with(".rpm")
            || lower.ends_with(".flatpak")
            || lower.ends_with(".tar.gz")
            || lower.ends_with(".tar.zst")
            || lower.ends_with(".apk")
            || lower.ends_with(".aab")
            || lower.ends_with(".ipa")
            || lower.contains("arm64")
            || lower.contains("aarch64")
            || lower.contains("macos")
            || lower.contains("darwin")
            || lower.contains("linux")
            || lower.contains("android")
        {
            continue;
        }
        if !pattern.is_empty() && wildcard_match(name, pattern) {
            info.asset_name = name.to_string();
            info.download_url = dl.to_string();
            info.asset_size_bytes = size;
            return;
        }
        // Keep scoring heuristic Windows assets as automatic fallback if an upstream release renames its archive!
        let mut score = 0;
        if lower.ends_with(".zip") {
            score = 60;
            if lower.contains("portable") {
                score += 25;
            }
            if lower.contains("win")
                || lower.contains("x64")
                || lower.contains("x86_64")
                || lower.contains("msvc")
            {
                score += 15;
            }
        } else if lower.ends_with(".exe") {
            score = 40;
            if lower.contains("portable") {
                score += 30;
            } else if lower.contains("setup") || lower.contains("installer") {
                score -= 15;
            }
            if lower.contains("x64") || lower.contains("win") {
                score += 10;
            }
        } else if lower.ends_with(".msi") {
            score = 50;
            if lower.contains("x64") || lower.contains("x86_64") || lower.contains("win") {
                score += 10;
            }
        }
        if score > best_score {
            best_score = score;
            info.asset_name = name.to_string();
            info.download_url = dl.to_string();
            info.asset_size_bytes = size;
        }
    }
}

fn wildcard_match(text: &str, pattern: &str) -> bool {
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let (mut ti, mut pi) = (0usize, 0usize);
    let mut star_idx: Option<usize> = None;
    let mut match_idx = 0usize;
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            ti += 1;
            pi += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_idx = Some(pi);
            pi += 1;
            match_idx = ti;
        } else if let Some(si) = star_idx {
            pi = si + 1;
            match_idx += 1;
            ti = match_idx;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

pub fn is_version_newer(latest_raw: &str, current_raw: &str) -> bool {
    let latest = HubAppEntry::normalize_version(latest_raw);
    let current = HubAppEntry::normalize_version(current_raw);
    if latest.is_empty() {
        return false;
    }
    if current.is_empty() {
        return true;
    }
    if latest.eq_ignore_ascii_case(&current) {
        return false;
    }
    let a = parse_semver_parts(&latest);
    let b = parse_semver_parts(&current);
    for i in 0..4 {
        if a[i] != b[i] {
            return a[i] > b[i];
        }
    }
    false
}

fn parse_semver_parts(s: &str) -> [u32; 4] {
    let base = s.split('-').next().unwrap_or(s);
    let mut out = [0u32; 4];
    for (i, seg) in base.split('.').take(4).enumerate() {
        out[i] = seg.parse::<u32>().unwrap_or(0);
    }
    out
}

pub fn check_single_app_update(app: &HubAppEntry) -> UpdateCheckResult {
    let mut res = UpdateCheckResult {
        app_id: app.id.clone(),
        current_version: app.detect_installed_version(),
        ..Default::default()
    };
    if app.git_hub_repo.is_empty() {
        res.error = "Không có GitHub repo.".into();
        return res;
    }
    let rel = fetch_latest_release(&app.git_hub_repo, &app.asset_pattern);
    if !rel.error.is_empty() {
        res.error = rel.error.clone();
        res.release = rel;
        return res;
    }
    res.latest_version = rel.normalized_version.clone();
    res.has_update = is_version_newer(&rel.normalized_version, &res.current_version);
    res.release = rel;
    res
}

pub fn download_and_install<F: Fn(&str)>(
    release: &GitHubReleaseInfo,
    install_folder: &str,
    preferred_exe: &str,
    target_dir_override: Option<&Path>,
    on_progress: F,
) -> Result<String, String> {
    if release.download_url.is_empty() {
        return Err("Không có đường dẫn tải xuống hợp lệ.".into());
    }
    let install_dir = if let Some(ov) = target_dir_override {
        ov.to_path_buf()
    } else {
        let local = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
        PathBuf::from(local)
            .join("Programs")
            .join(sanitize_folder_name(install_folder))
    };
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(1);
    let temp_dir = std::env::temp_dir().join(format!("RustHub_DL_{stamp}"));
    fs::create_dir_all(&temp_dir).map_err(|e| e.to_string())?;
    fs::create_dir_all(&install_dir).map_err(|e| e.to_string())?;

    let fname = if release.asset_name.is_empty() {
        "download.bin"
    } else {
        &release.asset_name
    };
    let dl_path = temp_dir.join(fname);

    let res = (|| -> Result<String, String> {
        on_progress(&format!("Đang tải {fname}..."));
        let last_pct = std::cell::Cell::new(-1i32);
        let fallback_total = release.asset_size_bytes;
        winhttp_download_to_file(&release.download_url, &dl_path, fallback_total, |got, total| {
            if total > 0 {
                let pct = ((got * 100) / total) as i32;
                if pct != last_pct.get() && (pct % 5 == 0 || pct == 100) {
                    last_pct.set(pct);
                    on_progress(&format!("Đang tải {pct}%..."));
                }
            }
        })?;

        let lower = fname.to_lowercase();
        if lower.ends_with(".zip") {
            on_progress("Đang giải nén...");
            let extract_dir = temp_dir.join("unzipped");
            fs::create_dir_all(&extract_dir).map_err(|e| e.to_string())?;
            extract_zip(&dl_path, &extract_dir)?;

            let mut src_root = extract_dir.clone();
            if let Ok(rd) = fs::read_dir(&extract_dir) {
                let entries: Vec<_> = rd.flatten().collect();
                if entries.len() == 1 && entries[0].path().is_dir() {
                    src_root = entries[0].path();
                }
            }
            copy_dir_merge(&src_root, &install_dir)?;
        } else if lower.ends_with(".msi") {
            on_progress("Đang bung gói MSI...");
            let msi_out = temp_dir.join("msi_out");
            fs::create_dir_all(&msi_out).map_err(|e| e.to_string())?;
            let msi_out_clean = msi_out.to_string_lossy().replace('"', "");
            let status = Command::new("msiexec.exe")
                .args(["/a", &dl_path.to_string_lossy(), "/qn"])
                .raw_arg(format!("TARGETDIR=\"{msi_out_clean}\""))
                .creation_flags(CREATE_NO_WINDOW)
                .status()
                .map_err(|e| format!("Lỗi chạy msiexec: {e}"))?;
            if !status.success() {
                return Err(format!("msiexec trả mã lỗi {:?}", status.code()));
            }
            let found = find_primary_exe(&msi_out, preferred_exe)
                .ok_or_else(|| "Không tìm thấy file .exe sau khi bung MSI.".to_string())?;
            if let Some(parent) = found.parent() {
                copy_dir_merge(parent, &install_dir)?;
            }
        } else if lower.ends_with(".exe") {
            if lower.contains("setup") || lower.contains("installer") {
                on_progress("Đang chạy trình cài đặt...");
                let st = Command::new(&dl_path)
                    .status()
                    .map_err(|e| format!("Không chạy được trình cài đặt: {e}"))?;
                if !st.success() {
                    return Err(format!("Trình cài đặt thoát với mã lỗi {:?}", st.code()));
                }
                // Installer may place the binary under %LOCALAPPDATA%\Programs\<app> or Program Files
                if let Some(found) = find_primary_exe(&install_dir, preferred_exe) {
                    return Ok(found.to_string_lossy().into_owned());
                }
                let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
                let programs = PathBuf::from(&local).join("Programs");
                if !preferred_exe.is_empty() {
                    if let Some(found) = find_primary_exe(&programs, preferred_exe) {
                        return Ok(found.to_string_lossy().into_owned());
                    }
                }
                return Err("Trình cài đặt đã chạy xong — nếu app cài vào thư mục khác, hãy bấm '+ Thêm app' để trỏ tới file .exe.".into());
            } else {
                on_progress("Đang cài đặt...");
                let target_name = if preferred_exe.is_empty() {
                    fname
                } else {
                    preferred_exe
                };
                fs::copy(&dl_path, install_dir.join(target_name)).map_err(|e| e.to_string())?;
            }
        } else {
            return Err(format!("Định dạng gói cài đặt không được hỗ trợ: {fname}"));
        }

        let installed = find_primary_exe(&install_dir, preferred_exe)
            .ok_or_else(|| format!("Không tìm thấy .exe trong {}", install_dir.display()))?;
        Ok(installed.to_string_lossy().into_owned())
    })();

    let _ = fs::remove_dir_all(&temp_dir);
    res
}

fn extract_zip(zip_path: &Path, dest_dir: &Path) -> Result<(), String> {
    let sys_tar = PathBuf::from(r"C:\Windows\System32\tar.exe");
    if sys_tar.is_file() {
        if let Ok(st) = Command::new(&sys_tar)
            .args([
                "-xf",
                &zip_path.to_string_lossy(),
                "-C",
                &dest_dir.to_string_lossy(),
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .status()
        {
            if st.success() {
                return Ok(());
            }
        }
    }
    let ps = format!(
        "Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
        zip_path.to_string_lossy().replace('\'', "''"),
        dest_dir.to_string_lossy().replace('\'', "''")
    );
    let st = Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &ps])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| e.to_string())?;
    if st.success() {
        Ok(())
    } else {
        Err("Không thể giải nén file .zip.".into())
    }
}

fn copy_dir_merge(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    for entry in fs::read_dir(src).map_err(|e| e.to_string())?.flatten() {
        let p = entry.path();
        let target = dst.join(entry.file_name());
        if p.is_dir() {
            copy_dir_merge(&p, &target)?;
        } else {
            fs::copy(&p, &target).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn find_primary_exe(root: &Path, preferred: &str) -> Option<PathBuf> {
    let mut all = Vec::new();
    collect_exes(root, &mut all);
    if all.is_empty() {
        return None;
    }
    if !preferred.is_empty() {
        if let Some(m) = all.iter().find(|p| {
            p.file_name()
                .map(|n| n.to_string_lossy().eq_ignore_ascii_case(preferred))
                .unwrap_or(false)
        }) {
            return Some(m.clone());
        }
    }
    let mut best: Option<(u64, PathBuf)> = None;
    for p in &all {
        let fn_low = p
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if fn_low.starts_with("unins")
            || fn_low.contains("uninstall")
            || fn_low.contains("crash")
            || fn_low.contains("updater")
            || fn_low.contains("vc_redist")
            || fn_low == "soloist.exe"
        {
            continue;
        }
        let sz = fs::metadata(p).map(|m| m.len()).unwrap_or(0);
        if best.as_ref().map(|(bs, _)| sz > *bs).unwrap_or(true) {
            best = Some((sz, p.clone()));
        }
    }
    best.map(|(_, p)| p).or_else(|| all.into_iter().next())
}

fn collect_exes(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect_exes(&p, out);
        } else if p
            .extension()
            .map(|x| x.to_string_lossy().eq_ignore_ascii_case("exe"))
            .unwrap_or(false)
        {
            out.push(p);
        }
    }
}

fn sanitize_folder_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .filter(|c| !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'))
        .collect();
    let trimmed = clean.trim();
    if trimmed.is_empty() {
        "RustHubApp".into()
    } else {
        trimmed.into()
    }
}

pub fn winhttp_get_status_and_text(url: &str) -> Result<(u32, String), String> {
    winhttp_get_status_and_text_with_timeout(url, 10_000, 15_000, 15_000, 60_000)
}

pub fn winhttp_get_status_and_text_with_timeout(
    url: &str,
    resolve_ms: i32,
    connect_ms: i32,
    send_ms: i32,
    recv_ms: i32,
) -> Result<(u32, String), String> {
    let mut out = Vec::new();
    let status = winhttp_stream_with_timeouts(
        url,
        None,
        0,
        (resolve_ms, connect_ms, send_ms, recv_ms),
        |chunk, _, _| {
            out.extend_from_slice(chunk);
            Ok(())
        },
    )?;
    Ok((status, String::from_utf8_lossy(&out).into_owned()))
}

pub fn winhttp_get_text(url: &str) -> Result<String, String> {
    let (status, text) = winhttp_get_status_and_text(url)?;
    if !(200..300).contains(&status) {
        return Err(format!("HTTP {status}"));
    }
    Ok(text)
}

/// Zero-dependency native Windows WinHTTP GET (uses Windows TLS 1.2/1.3 & system proxy).
fn winhttp_get_bytes<F: Fn(u64, u64)>(
    url: &str,
    extra_headers: Option<&str>,
    on_progress: Option<F>,
) -> Result<(u32, Vec<u8>), String> {
    let mut out = Vec::new();
    let status = winhttp_stream(url, extra_headers, 0, |chunk, got, total| {
        out.extend_from_slice(chunk);
        if let Some(ref f) = on_progress {
            f(got, total);
        }
        Ok(())
    })?;
    Ok((status, out))
}

fn winhttp_download_to_file<F: Fn(u64, u64)>(
    url: &str,
    dest: &Path,
    fallback_total: u64,
    on_progress: F,
) -> Result<(), String> {
    let mut file = fs::File::create(dest).map_err(|e| e.to_string())?;
    let status = winhttp_stream(url, None, fallback_total, |chunk, got, total| {
        file.write_all(chunk).map_err(|e| e.to_string())?;
        on_progress(got, total);
        Ok(())
    })?;
    if !(200..300).contains(&status) {
        return Err(format!("Máy chủ tải về trả mã lỗi HTTP {status}"));
    }
    Ok(())
}

fn winhttp_stream<F: FnMut(&[u8], u64, u64) -> Result<(), String>>(
    url: &str,
    extra_headers: Option<&str>,
    fallback_total: u64,
    on_chunk: F,
) -> Result<u32, String> {
    winhttp_stream_with_timeouts(url, extra_headers, fallback_total, (10_000, 15_000, 15_000, 60_000), on_chunk)
}

fn winhttp_stream_with_timeouts<F: FnMut(&[u8], u64, u64) -> Result<(), String>>(
    url: &str,
    extra_headers: Option<&str>,
    fallback_total: u64,
    timeouts_ms: (i32, i32, i32, i32),
    mut on_chunk: F,
) -> Result<u32, String> {
    unsafe {
        let wurl = to_wide(url);
        let mut host_buf = vec![0u16; 256];
        let mut path_buf = vec![0u16; 2048];
        let mut comps: URL_COMPONENTS = std::mem::zeroed();
        comps.dwStructSize = std::mem::size_of::<URL_COMPONENTS>() as u32;
        comps.lpszHostName = windows::core::PWSTR(host_buf.as_mut_ptr());
        comps.dwHostNameLength = host_buf.len() as u32;
        comps.lpszUrlPath = windows::core::PWSTR(path_buf.as_mut_ptr());
        comps.dwUrlPathLength = path_buf.len() as u32;

        // Pass flag `0` (NOT ICU_DECODE) so percent-encoded query strings (e.g. SponsorBlock JSON)
        // and GitHub asset filenames with %20/special characters stay RFC-valid!
        WinHttpCrackUrl(&wurl[..wurl.len() - 1], 0, &mut comps)
            .map_err(|e| format!("URL không hợp lệ: {e}"))?;

        let host = String::from_utf16_lossy(&host_buf[..comps.dwHostNameLength as usize]);
        let path = String::from_utf16_lossy(&path_buf[..comps.dwUrlPathLength as usize]);
        let is_https = comps.nScheme
            == windows::Win32::Networking::WinHttp::WINHTTP_INTERNET_SCHEME(2); // HTTPS
        let port = comps.nPort;

        let ua = to_wide("RustHub/6.0");
        let h_session = WinHttpOpen(
            PCWSTR(ua.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if h_session.is_null() {
            return Err("WinHttpOpen thất bại.".into());
        }
        let _ = WinHttpSetTimeouts(
            h_session,
            timeouts_ms.0,
            timeouts_ms.1,
            timeouts_ms.2,
            timeouts_ms.3,
        );
        // Never silently downgrade HTTPS -> plaintext HTTP redirects (especially for installer/filter downloads!)
        let redir: u32 = WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP;
        let _ = WinHttpSetOption(
            Some(h_session),
            WINHTTP_OPTION_REDIRECT_POLICY,
            Some(std::slice::from_raw_parts(&redir as *const u32 as *const u8, 4)),
        );
        // Enable transparent gzip/deflate decompression -> 4-5x faster AdBlock filter & GitHub API fetches!
        let decomp: u32 = WINHTTP_DECOMPRESSION_FLAG_GZIP | WINHTTP_DECOMPRESSION_FLAG_DEFLATE;
        let _ = WinHttpSetOption(
            Some(h_session),
            WINHTTP_OPTION_DECOMPRESSION,
            Some(std::slice::from_raw_parts(&decomp as *const u32 as *const u8, 4)),
        );

        let whost = to_wide(&host);
        let h_connect = WinHttpConnect(h_session, PCWSTR(whost.as_ptr()), port, 0);
        if h_connect.is_null() {
            let _ = WinHttpCloseHandle(h_session);
            return Err("WinHttpConnect thất bại.".into());
        }

        let verb = to_wide("GET");
        let wpath = to_wide(if path.is_empty() { "/" } else { &path });
        let flags = if is_https {
            WINHTTP_FLAG_SECURE
        } else {
            windows::Win32::Networking::WinHttp::WINHTTP_OPEN_REQUEST_FLAGS(0)
        };
        let h_req = WinHttpOpenRequest(
            h_connect,
            PCWSTR(verb.as_ptr()),
            PCWSTR(wpath.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            flags,
        );
        if h_req.is_null() {
            let _ = WinHttpCloseHandle(h_connect);
            let _ = WinHttpCloseHandle(h_session);
            return Err("WinHttpOpenRequest thất bại.".into());
        }

        let hdr_w = extra_headers.map(to_wide);
        let hdr_slice = hdr_w.as_ref().map(|v| &v[..v.len() - 1]);

        let result = (|| -> Result<u32, String> {
            WinHttpSendRequest(h_req, hdr_slice, None, 0, 0, 0)
                .map_err(|e| format!("SendRequest: {e}"))?;
            WinHttpReceiveResponse(h_req, std::ptr::null_mut())
                .map_err(|e| format!("ReceiveResponse: {e}"))?;

            let mut status_code = 0u32;
            let mut sz = 4u32;
            let _ = WinHttpQueryHeaders(
                h_req,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some(&mut status_code as *mut u32 as *mut c_void),
                &mut sz,
                std::ptr::null_mut(),
            );

            let mut content_len = 0u32;
            let mut cl_sz = 4u32;
            let _ = WinHttpQueryHeaders(
                h_req,
                WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some(&mut content_len as *mut u32 as *mut c_void),
                &mut cl_sz,
                std::ptr::null_mut(),
            );
            let total = if content_len > 0 {
                content_len as u64
            } else {
                fallback_total
            };

            let mut received = 0u64;
            let mut buf = vec![0u8; 65536];
            loop {
                let mut avail = 0u32;
                WinHttpQueryDataAvailable(h_req, &mut avail)
                    .map_err(|e| format!("QueryData: {e}"))?;
                if avail == 0 {
                    break;
                }
                let to_read = (avail as usize).min(buf.len()) as u32;
                let mut read = 0u32;
                WinHttpReadData(
                    h_req,
                    buf.as_mut_ptr() as *mut c_void,
                    to_read,
                    &mut read,
                )
                .map_err(|e| format!("ReadData: {e}"))?;
                if read == 0 {
                    break;
                }
                received += read as u64;
                on_chunk(&buf[..read as usize], received, total)?;
            }
            Ok(status_code)
        })();

        let _ = WinHttpCloseHandle(h_req);
        let _ = WinHttpCloseHandle(h_connect);
        let _ = WinHttpCloseHandle(h_session);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_newest_windows_release_past_android_only_releases() {
        let releases = vec![
            serde_json::json!({
                "tag_name": "android-v1.2.1",
                "draft": false,
                "prerelease": false,
                "assets": [
                    {
                        "name": "StreamTube-android-1.2.1.apk",
                        "browser_download_url": "https://example.com/android.apk",
                        "size": 25000000
                    }
                ]
            }),
            serde_json::json!({
                "tag_name": "v1.0.7-beta",
                "draft": false,
                "prerelease": true,
                "assets": [
                    {
                        "name": "StreamTube-1.0.7-windows-x64.zip",
                        "browser_download_url": "https://example.com/beta.zip",
                        "size": 55000000
                    }
                ]
            }),
            serde_json::json!({
                "tag_name": "v1.0.6",
                "draft": false,
                "prerelease": false,
                "assets": [
                    {
                        "name": "StreamTube-1.0.6-linux-x64.tar.gz",
                        "browser_download_url": "https://example.com/linux.tar.gz",
                        "size": 45000000
                    },
                    {
                        "name": "StreamTube-1.0.6-windows-x64.zip",
                        "browser_download_url": "https://example.com/win.zip",
                        "size": 56000000
                    }
                ]
            }),
        ];
        let best = select_best_windows_release(
            &releases,
            "Avaneesh-Inamdar/Stream-Tube-Desktop",
            "StreamTube-*-windows-x64.zip",
        )
        .expect("should select desktop Windows v1.0.6 skipping android-v1.2.1 & prerelease");
        assert_eq!(best.tag_name, "v1.0.6");
        assert_eq!(best.normalized_version, "1.0.6");
        assert_eq!(best.asset_name, "StreamTube-1.0.6-windows-x64.zip");
        assert_eq!(best.download_url, "https://example.com/win.zip");
    }
}
