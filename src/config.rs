use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "PascalCase")]
pub struct EnvEntry {
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct HubAppEntry {
    #[serde(default = "default_app_id")]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub subtitle: String,
    /// Local .exe path for native docked apps; empty when `WebUrl` is set.
    #[serde(default)]
    pub executable_path: String,
    /// Optional URL for built-in Shared-WebView2 tabs (e.g. Facebook, Instagram, Threads, YouTube).
    #[serde(default)]
    pub web_url: String,
    #[serde(default)]
    pub arguments: String,
    #[serde(default)]
    pub wake_arguments: String,
    #[serde(default)]
    pub open_on_startup: bool,
    #[serde(default)]
    pub top_crop_px: i32,
    #[serde(default = "default_category")]
    pub category: String,
    #[serde(default = "default_sleep_policy")]
    pub sleep_policy: String,
    #[serde(default = "default_sleep_minutes")]
    pub sleep_after_minutes: i32,
    #[serde(default)]
    pub git_hub_repo: String,
    #[serde(default)]
    pub asset_pattern: String,
    #[serde(default)]
    pub installed_version: String,
    #[serde(default)]
    pub environment: Vec<EnvEntry>,
}

fn default_app_id() -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};
    static COUNTER: AtomicU32 = AtomicU32::new(1);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(1);
    format!("{:08x}{:04x}", (n & 0xFFFF_FFFF) as u32, seq & 0xFFFF)
}

fn default_category() -> String {
    "Other".to_string()
}

fn default_sleep_policy() -> String {
    "WhenSilent".to_string()
}

fn default_sleep_minutes() -> i32 {
    5
}

impl Default for HubAppEntry {
    fn default() -> Self {
        Self {
            id: default_app_id(),
            name: String::new(),
            subtitle: String::new(),
            executable_path: String::new(),
            web_url: String::new(),
            arguments: String::new(),
            wake_arguments: String::new(),
            open_on_startup: false,
            top_crop_px: 0,
            category: default_category(),
            sleep_policy: default_sleep_policy(),
            sleep_after_minutes: default_sleep_minutes(),
            git_hub_repo: String::new(),
            asset_pattern: String::new(),
            installed_version: String::new(),
            environment: Vec::new(),
        }
    }
}

impl HubAppEntry {
    pub fn is_web_app(&self) -> bool {
        !self.web_url.trim().is_empty()
    }

    /// Returns `true` when this app is explicitly exempted from auto-sleeping (`SleepPolicy == "Never"`).
    pub fn is_sleep_exempt(&self) -> bool {
        self.sleep_policy.eq_ignore_ascii_case("Never")
    }

    /// Returns whether active audio/media/PiP/WebRTC should defer auto-sleep for this app:
    /// - `"AfterIdle"` explicitly forces idle sleep even during media (per-app override).
    /// - `"WhenSilent"` and standard policies obey the global `sleep_never_with_media` toggle.
    pub fn should_protect_media(&self, global_never_with_media: bool) -> bool {
        if self.sleep_policy.eq_ignore_ascii_case("AfterIdle") {
            false
        } else {
            global_never_with_media
        }
    }

    /// Effective auto-sleep idle delay in minutes (`0` inherits `global_default_minutes`, clamped `1..=180`).
    pub fn effective_sleep_minutes(&self, global_default_minutes: i32) -> i32 {
        if self.sleep_after_minutes > 0 {
            self.sleep_after_minutes.clamp(1, 180)
        } else {
            global_default_minutes.clamp(1, 180)
        }
    }

    pub fn resolved_executable_path(&self) -> String {
        expand_env_vars(&self.executable_path)
    }

    pub fn exists_or_web(&self) -> bool {
        if self.is_web_app() {
            return true;
        }
        let exe = self.resolved_executable_path();
        !exe.is_empty() && Path::new(&exe).is_file()
    }

    pub fn detect_installed_version(&self) -> String {
        if self.is_web_app() {
            return "Web".to_string();
        }
        let exe = self.resolved_executable_path();
        if !exe.is_empty() && Path::new(&exe).is_file() {
            if let Some(v) = crate::sys::get_file_version(&exe) {
                let norm = Self::normalize_version(&v);
                if !norm.is_empty() && norm != "0.0.0.0" && norm != "0.0.0" {
                    return norm;
                }
            }
        }
        Self::normalize_version(&self.installed_version)
    }

    pub fn normalize_version(raw: &str) -> String {
        let mut s = raw.trim();
        if let Some(rest) = s.strip_prefix('v').or_else(|| s.strip_prefix('V')) {
            s = rest;
        }
        if let Some(idx) = s.find(|c| c == ' ' || c == '+') {
            s = &s[..idx];
        }
        s.trim().to_string()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct HubConfig {
    #[serde(default = "default_true")]
    pub close_to_tray: bool,
    #[serde(default = "default_true")]
    pub close_children_on_quit: bool,
    #[serde(default)]
    pub auto_mute_other_audio: bool,
    #[serde(default = "default_true")]
    pub cap_background_cpu: bool,
    /// Global Auto-Sleep master toggle (suspends inactive background tabs to 0% CPU after idle).
    #[serde(default = "default_true")]
    pub sleep_enabled: bool,
    /// Never auto-sleep tabs while audio, video, Picture-in-Picture, or live WebRTC calls are active.
    #[serde(default = "default_true")]
    pub sleep_never_with_media: bool,
    /// Also allow auto-sleeping the active tab when RustHub is minimized or hidden in the System Tray.
    #[serde(default = "default_true")]
    pub sleep_when_hub_hidden: bool,
    /// Global default idle minutes before auto-sleeping non-exempt apps whose per-app delay is `0` (Default).
    #[serde(default = "default_global_sleep_minutes")]
    pub sleep_default_minutes: i32,
    #[serde(default)]
    pub share_child_webview2_data: bool,
    #[serde(default = "default_true")]
    pub web_adblock_enabled: bool,
    #[serde(default = "default_true")]
    pub web_sponsorblock_enabled: bool,
    /// YouTube video codec policy: "Auto" | "BlockAv1" | "H264Only" | "H264_30fps"
    #[serde(default = "default_yt_codec")]
    pub yt_codec_mode: String,
    /// Default language for Shared WebView2 & child apps: "vi-VN" (Tiếng Việt) | "en-US" | "system"
    #[serde(default = "default_app_language")]
    pub app_language: String,
    #[serde(default = "default_true")]
    pub web_optimize_media: bool,
    /// Network-aware adaptive HD video quality enhancer (auto HD/4K on fast networks, anti-stutter step-down on weak links).
    #[serde(default = "default_true")]
    pub web_auto_hd_video: bool,
    /// Built-in Shared WebView2 Messenger Desktop Mode options (replaces standalone fMess with ~350 MB less RAM).
    #[serde(default = "default_true")]
    pub messenger_desktop_layout: bool,
    #[serde(default = "default_true")]
    pub messenger_pinned_chats: bool,
    #[serde(default)]
    pub messenger_block_typing: bool,
    #[serde(default)]
    pub messenger_hide_avatars: bool,
    #[serde(default)]
    pub messenger_redact_mode: bool,
    #[serde(default)]
    pub messenger_spellcheck: bool,
    /// Per-site AdBlock allowlist / pause list (normalized lowercase host without leading `www.`).
    #[serde(default)]
    pub adblock_whitelisted_hosts: Vec<String>,
    /// Permanent per-host custom element-hiding CSS selectors created via the interactive Element Picker.
    #[serde(default)]
    pub adblock_custom_cosmetic: HashMap<String, Vec<String>>,
    /// User-added custom AdBlock filter rules (ABP/uBO network or cosmetic syntax).
    #[serde(default)]
    pub adblock_custom_rules: Vec<String>,
    /// User-added custom HTTPS filter list subscription URLs (synced alongside built-in lists).
    #[serde(default)]
    pub adblock_custom_lists: Vec<String>,
    #[serde(default = "default_neg_one")]
    pub window_x: i32,
    #[serde(default = "default_neg_one")]
    pub window_y: i32,
    #[serde(default = "default_win_w")]
    pub window_width: i32,
    #[serde(default = "default_win_h")]
    pub window_height: i32,
    #[serde(default)]
    pub window_maximized: bool,
    #[serde(default)]
    pub apps: Vec<HubAppEntry>,
    /// One-time migration marker replacing legacy standalone `fMess` with built-in Shared WebView2 `Messenger`.
    #[serde(default)]
    pub migrated_fmess_to_shared: bool,
    /// One-time migration marker adding built-in optimized Shared WebView2 `Instagram` to My Apps.
    #[serde(default)]
    pub migrated_default_instagram: bool,
    /// One-time migration marker adding built-in optimized Shared WebView2 `TikTok` & `Threads` to My Apps.
    #[serde(default)]
    pub migrated_default_tiktok_threads: bool,
    /// One-time migration marker unlocking hardware VP9/AV1 (`Auto`) from legacy `H264Only` for sharp HD/4K video.
    #[serde(default)]
    pub migrated_video_quality_v6: bool,
    /// One-time migration marker replacing `YouTube (Shared)` with native Rust `Stream Tube` when installed.
    #[serde(default)]
    pub migrated_youtube_to_streamtube: bool,
    /// Set when `config.json` existed on disk but transiently failed to read (e.g. AV lock);
    /// blocks passive saves (`save_window_placement`) from wiping the user's real config!
    #[serde(skip)]
    pub preserve_disk_on_passive_save: bool,
}

fn default_true() -> bool {
    true
}
fn default_global_sleep_minutes() -> i32 {
    3
}
fn default_yt_codec() -> String {
    "Auto".to_string()
}
fn default_app_language() -> String {
    "vi-VN".to_string()
}
fn default_neg_one() -> i32 {
    i32::MIN
}
fn default_win_w() -> i32 {
    1280
}
fn default_win_h() -> i32 {
    820
}

impl Default for HubConfig {
    fn default() -> Self {
        Self {
            close_to_tray: true,
            close_children_on_quit: true,
            auto_mute_other_audio: false,
            cap_background_cpu: true,
            sleep_enabled: true,
            sleep_never_with_media: true,
            sleep_when_hub_hidden: true,
            sleep_default_minutes: default_global_sleep_minutes(),
            share_child_webview2_data: false,
            web_adblock_enabled: true,
            web_sponsorblock_enabled: true,
            yt_codec_mode: default_yt_codec(),
            app_language: default_app_language(),
            web_optimize_media: true,
            web_auto_hd_video: true,
            messenger_desktop_layout: true,
            messenger_pinned_chats: true,
            messenger_block_typing: false,
            messenger_hide_avatars: false,
            messenger_redact_mode: false,
            messenger_spellcheck: false,
            adblock_whitelisted_hosts: Vec::new(),
            adblock_custom_cosmetic: HashMap::new(),
            adblock_custom_rules: Vec::new(),
            adblock_custom_lists: Vec::new(),
            window_x: i32::MIN,
            window_y: i32::MIN,
            window_width: 1280,
            window_height: 820,
            window_maximized: false,
            apps: Vec::new(),
            migrated_fmess_to_shared: false,
            migrated_default_instagram: false,
            migrated_default_tiktok_threads: false,
            migrated_video_quality_v6: false,
            migrated_youtube_to_streamtube: false,
            preserve_disk_on_passive_save: false,
        }
    }
}

impl HubConfig {
    pub fn config_dir() -> PathBuf {
        let appdata = std::env::var("APPDATA").unwrap_or_else(|_| ".".to_string());
        PathBuf::from(appdata).join("RustHub")
    }

    pub fn config_path() -> PathBuf {
        Self::config_dir().join("config.json")
    }

    pub fn multi_udf_override() -> Option<PathBuf> {
        if !std::env::args().any(|a| a.eq_ignore_ascii_case("--multi")) {
            return None;
        }
        if let Some(arg) = std::env::args().find(|a| a.to_ascii_lowercase().starts_with("--udf=")) {
            let trimmed = arg[6..].trim().trim_matches('"');
            if !trimmed.is_empty() {
                return Some(PathBuf::from(trimmed));
            }
        }
        if let Ok(udf) = std::env::var("RUSTHUB_MULTI_UDF") {
            let trimmed = udf.trim();
            if !trimmed.is_empty() {
                return Some(PathBuf::from(trimmed));
            }
        }
        None
    }

    pub fn shared_webview_data_dir() -> PathBuf {
        if let Some(p) = Self::multi_udf_override() {
            return p;
        }
        let local = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".to_string());
        PathBuf::from(local).join("RustHub").join("SharedWebView2")
    }

    /// Separate UDF for standalone child Tauri/Pake WebView2 apps so they NEVER collide with RustHub's SharedWebView2.
    pub fn child_shared_webview_data_dir() -> PathBuf {
        let local = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".to_string());
        PathBuf::from(local).join("RustHub").join("ChildSharedWebView2")
    }

    pub fn adblock_dir() -> PathBuf {
        let local = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".to_string());
        PathBuf::from(local).join("RustHub").join("adblock")
    }

    /// Maps `app_language` ("vi-VN" | "en-US" | "system") to:
    /// `(webview2_set_language, chromium_cli_lang, accept_languages_csv, posix_locale, language_env)`.
    /// Returns `None` for `"system"` so WebView2 & child apps inherit Windows OS locale natively.
    pub fn webview_language_spec_for(
        lang: &str,
    ) -> Option<(&'static str, &'static str, &'static str, &'static str, &'static str)> {
        let low = lang.trim().to_ascii_lowercase();
        if low == "system" || low == "auto" {
            None
        } else if low.starts_with("en") {
            Some(("en-US", "en-US", "en-US,en", "en_US.UTF-8", "en_US:en"))
        } else {
            // Default Vietnamese ("vi-VN") so YouTube/Facebook/Messenger/fMess/etc. render in Vietnamese
            // even on English-UI Windows 11 installations!
            Some(("vi-VN", "vi", "vi-VN,vi,en-US,en", "vi_VN.UTF-8", "vi_VN:vi"))
        }
    }

    /// Atomically syncs `EBWebView\Default\Preferences` `intl.selected_languages` & `intl.accept_languages`
    /// BEFORE WebView2 launches so existing profiles switch language immediately without losing any cookies/logins.
    /// Safely skips if any live `msedgewebview2.exe` currently holds the profile lockfile.
    pub fn sync_webview_profile_language(
        user_data_dir: &Path,
        accept_langs: Option<&str>,
        clear_when_none: bool,
    ) -> bool {
        use std::os::windows::fs::OpenOptionsExt;
        use std::sync::atomic::{AtomicU64, Ordering};
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING};

        if accept_langs.is_none() && !clear_when_none {
            return false;
        }
        let eb = user_data_dir.join("EBWebView");
        let pref_path = eb.join("Default").join("Preferences");
        if !pref_path.is_file() {
            return false;
        }
        let Ok(raw) = fs::read_to_string(&pref_path) else {
            return false;
        };
        let Ok(mut doc) = serde_json::from_str::<serde_json::Value>(&raw) else {
            return false;
        };
        let Some(root) = doc.as_object_mut() else {
            return false;
        };

        let needs_write = match accept_langs {
            Some(langs) => {
                let cur_sel = root
                    .get("intl")
                    .and_then(|v| v.get("selected_languages"))
                    .and_then(|v| v.as_str());
                let cur_acc = root
                    .get("intl")
                    .and_then(|v| v.get("accept_languages"))
                    .and_then(|v| v.as_str());
                cur_sel != Some(langs) || cur_acc != Some(langs)
            }
            None => root
                .get("intl")
                .and_then(|v| v.as_object())
                .map(|m| m.contains_key("selected_languages") || m.contains_key("accept_languages"))
                .unwrap_or(false),
        };
        if !needs_write {
            return false;
        }

        // Never fight a live msedgewebview2.exe process holding this UDF lock!
        for lock_p in [eb.join("lockfile"), eb.join("Default").join("LOCK")] {
            if lock_p.exists() {
                if fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .share_mode(0)
                    .open(&lock_p)
                    .is_err()
                {
                    return false;
                }
            }
        }

        match accept_langs {
            Some(langs) => {
                let intl = root
                    .entry("intl")
                    .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
                if !intl.is_object() {
                    *intl = serde_json::Value::Object(serde_json::Map::new());
                }
                if let Some(m) = intl.as_object_mut() {
                    m.insert("selected_languages".to_string(), serde_json::Value::String(langs.to_string()));
                    m.insert("accept_languages".to_string(), serde_json::Value::String(langs.to_string()));
                }
            }
            None => {
                if let Some(m) = root.get_mut("intl").and_then(|v| v.as_object_mut()) {
                    m.remove("selected_languages");
                    m.remove("accept_languages");
                }
            }
        }

        let Ok(bytes) = serde_json::to_vec(&doc) else {
            return false;
        };
        static TMP_SEQ: AtomicU64 = AtomicU64::new(1);
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp_path = pref_path.with_file_name(format!(
            "Preferences.{}.{seq}.rh.tmp",
            std::process::id()
        ));
        if fs::write(&tmp_path, bytes).is_err() {
            return false;
        }
        let w_tmp = crate::sys::to_wide(&tmp_path.to_string_lossy());
        let w_dst = crate::sys::to_wide(&pref_path.to_string_lossy());
        let moved = unsafe {
            MoveFileExW(
                PCWSTR(w_tmp.as_ptr()),
                PCWSTR(w_dst.as_ptr()),
                MOVEFILE_REPLACE_EXISTING,
            )
            .is_ok()
        };
        if !moved {
            let _ = fs::remove_file(&tmp_path);
            return false;
        }
        true
    }

    pub fn normalize_host_key(host: &str) -> String {
        let low = host.trim().to_ascii_lowercase();
        low.strip_prefix("www.").unwrap_or(&low).to_string()
    }

    pub fn is_host_adblock_whitelisted(&self, host: &str) -> bool {
        let key = Self::normalize_host_key(host);
        if key.is_empty() {
            return false;
        }
        self.adblock_whitelisted_hosts.iter().any(|h| {
            let norm = Self::normalize_host_key(h);
            !norm.is_empty() && crate::adblock::host_matches_domain(&key, &norm)
        })
    }

    /// Toggles per-site AdBlock whitelist for `host`. Returns `true` if the host is now whitelisted (paused).
    pub fn toggle_host_adblock_whitelist(&mut self, host: &str) -> bool {
        let key = Self::normalize_host_key(host);
        if key.is_empty() {
            return false;
        }
        let before = self.adblock_whitelisted_hosts.len();
        self.adblock_whitelisted_hosts.retain(|h| {
            let norm = Self::normalize_host_key(h);
            norm.is_empty() || !crate::adblock::host_matches_domain(&key, &norm)
        });
        if self.adblock_whitelisted_hosts.len() != before {
            false
        } else {
            self.adblock_whitelisted_hosts.push(key);
            true
        }
    }

    pub fn add_custom_cosmetic_rule(&mut self, host: &str, selector: &str) -> bool {
        let key = Self::normalize_host_key(host);
        let sel = selector.trim();
        let low = sel.to_ascii_lowercase();
        let has_specificity = sel.contains('#')
            || sel.contains('.')
            || sel.contains('[')
            || sel.contains(':');
        if key.is_empty()
            || sel.is_empty()
            || sel.len() > 256
            || !has_specificity
            || sel.contains('{')
            || sel.contains('}')
            || sel.contains(';')
            || sel.contains(',')
            || sel.contains('<')
            || sel.contains('@')
            || sel.contains("/*")
            || sel.contains("*/")
            || sel.contains('\n')
            || sel.contains('\r')
            || matches!(
                low.as_str(),
                "*" | "html" | "body" | "head" | ":root" | "html > body" | "html>body"
            )
        {
            return false;
        }
        let list = self.adblock_custom_cosmetic.entry(key).or_default();
        if list.len() >= 64 || list.iter().any(|s| s == sel) {
            return false;
        }
        list.push(sel.to_string());
        true
    }

    pub fn custom_cosmetic_count_for_host(&self, host: &str) -> usize {
        let key = Self::normalize_host_key(host);
        if key.is_empty() {
            return 0;
        }
        self.adblock_custom_cosmetic
            .iter()
            .filter(|(d, _)| {
                let dk = Self::normalize_host_key(d);
                !dk.is_empty() && crate::adblock::host_matches_domain(&key, &dk)
            })
            .map(|(_, v)| v.len())
            .sum()
    }

    #[allow(dead_code)]
    pub fn clear_custom_cosmetic_for_host(&mut self, host: &str) -> usize {
        let key = Self::normalize_host_key(host);
        if key.is_empty() {
            return 0;
        }
        let keys: Vec<String> = self
            .adblock_custom_cosmetic
            .keys()
            .filter(|d| {
                let dk = Self::normalize_host_key(d);
                !dk.is_empty() && crate::adblock::host_matches_domain(&key, &dk)
            })
            .cloned()
            .collect();
        let mut removed = 0;
        for k in keys {
            if let Some(v) = self.adblock_custom_cosmetic.remove(&k) {
                removed += v.len();
            }
        }
        removed
    }

    pub fn remove_custom_cosmetic_rule(&mut self, host_key: &str, selector: &str) -> bool {
        let key = Self::normalize_host_key(host_key);
        let Some(list) = self.adblock_custom_cosmetic.get_mut(&key) else {
            return false;
        };
        let before = list.len();
        list.retain(|s| s != selector);
        let changed = list.len() != before;
        if list.is_empty() {
            self.adblock_custom_cosmetic.remove(&key);
        }
        changed
    }

    /// Validates and adds a user custom ABP/uBO filter rule (network or cosmetic `##`).
    pub fn add_custom_adblock_rule(&mut self, raw: &str) -> Result<String, &'static str> {
        let rule = raw.trim();
        if rule.is_empty() {
            return Err("Luật lọc không được để trống.");
        }
        if rule.len() > 512 {
            return Err("Luật lọc quá dài (tối đa 512 ký tự).");
        }
        if rule.starts_with('!') || rule.starts_with('[') {
            return Err("Dòng ghi chú (! hoặc [...]) không phải luật lọc.");
        }
        if rule.chars().any(|c| c == '\n' || c == '\r' || c == '\0') {
            return Err("Luật lọc chỉ được nằm trên một dòng hợp lệ.");
        }
        crate::adblock::validate_custom_rule_supported(rule)?;
        if self.adblock_custom_rules.len() >= 2048 {
            return Err("Đã đạt giới hạn 2048 luật tùy chỉnh.");
        }
        if self.adblock_custom_rules.iter().any(|r| r == rule) {
            return Err("Luật lọc này đã tồn tại.");
        }
        self.adblock_custom_rules.push(rule.to_string());
        Ok(rule.to_string())
    }

    pub fn remove_custom_adblock_rule(&mut self, rule: &str) -> bool {
        let before = self.adblock_custom_rules.len();
        self.adblock_custom_rules.retain(|r| r != rule);
        self.adblock_custom_rules.len() != before
    }

    /// Validates and adds a user custom HTTPS filter list subscription URL.
    pub fn add_custom_adblock_list(&mut self, raw: &str) -> Result<String, &'static str> {
        let url = raw.trim();
        if !url.starts_with("https://") {
            return Err("Danh sách bộ lọc tùy chỉnh bắt buộc dùng giao thức https://.");
        }
        if url.len() > 512 || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err("URL danh sách bộ lọc không hợp lệ.");
        }
        let url_low = url.to_ascii_lowercase();
        let host = crate::adblock::extract_host(&url_low);
        if host.is_empty() || !host.contains('.') {
            return Err("Tên miền trong URL danh sách bộ lọc không hợp lệ.");
        }
        if self.adblock_custom_lists.len() >= 32 {
            return Err("Đã đạt giới hạn 32 danh sách bộ lọc tùy chỉnh.");
        }
        if self
            .adblock_custom_lists
            .iter()
            .any(|u| u.eq_ignore_ascii_case(url))
        {
            return Err("Danh sách bộ lọc này đã có trong danh sách.");
        }
        self.adblock_custom_lists.push(url.to_string());
        Ok(url.to_string())
    }

    pub fn remove_custom_adblock_list(&mut self, url: &str) -> bool {
        let before = self.adblock_custom_lists.len();
        self.adblock_custom_lists
            .retain(|u| !u.eq_ignore_ascii_case(url));
        self.adblock_custom_lists.len() != before
    }

    pub fn total_custom_adblock_count(&self, host: &str) -> usize {
        self.adblock_custom_rules.len()
            + self.adblock_custom_lists.len()
            + self.custom_cosmetic_count_for_host(host)
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if !path.exists() {
            let mut defaults = Self::create_default();
            defaults.save();
            return defaults;
        }
        let raw = match fs::read_to_string(&path) {
            Ok(s) => s,
            Err(_) => {
                // Transient I/O lock or permission error -> NEVER allow passive close/resize saves to wipe disk!
                let mut fallback = Self::create_default();
                fallback.preserve_disk_on_passive_save = true;
                return fallback;
            }
        };
        let clean = raw.trim_start_matches('\u{feff}');
        if let Ok(mut cfg) = serde_json::from_str::<HubConfig>(clean) {
            if Self::ensure_known_repo_metadata(&mut cfg) {
                cfg.save();
            }
            return cfg;
        }
        // Corrupt JSON -> preserve a timestamped backup before regenerating defaults
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let backup = path.with_file_name(format!("config.json.bak.{ts}"));
        let _ = fs::copy(&path, &backup);
        let mut defaults = Self::create_default();
        defaults.save();
        defaults
    }

    fn ensure_known_repo_metadata(cfg: &mut HubConfig) -> bool {
        let mut changed = false;
        for a in &mut cfg.apps {
            if a.id.eq_ignore_ascii_case("ytm-rs") {
                if a.git_hub_repo.is_empty() {
                    a.git_hub_repo = "grapedjuice/ytm-rs".into();
                    changed = true;
                }
                if a.asset_pattern.is_empty() {
                    a.asset_pattern = "ytm-rs-portable-*.zip".into();
                    changed = true;
                }
                if a.category.is_empty() || a.category == "Other" {
                    a.category = "Music".into();
                    a.sleep_policy = "Never".into();
                    a.sleep_after_minutes = 0;
                    changed = true;
                }
            } else if a.id.eq_ignore_ascii_case("spotifast") {
                if a.git_hub_repo.is_empty() {
                    a.git_hub_repo = "crmne/spotifast".into();
                    changed = true;
                }
                if a.asset_pattern.is_empty() {
                    a.asset_pattern = "spotifast-*-x86_64-pc-windows-msvc.zip".into();
                    changed = true;
                }
                if a.category.is_empty() || a.category == "Other" {
                    a.category = "Music".into();
                    a.sleep_policy = "Never".into();
                    a.sleep_after_minutes = 0;
                    changed = true;
                }
            } else if a.id.eq_ignore_ascii_case("stream-tube") {
                if a.git_hub_repo.is_empty() {
                    a.git_hub_repo = "Avaneesh-Inamdar/Stream-Tube-Desktop".into();
                    changed = true;
                }
                if a.asset_pattern.is_empty() {
                    a.asset_pattern = "StreamTube-*-windows-x64.zip".into();
                    changed = true;
                }
                if a.category.is_empty() || a.category == "Other" {
                    a.category = "Video".into();
                    a.sleep_policy = "WhenSilent".into();
                    a.sleep_after_minutes = 5;
                    changed = true;
                }
            } else if a.id.eq_ignore_ascii_case("web-messenger")
                && (a.web_url.eq_ignore_ascii_case("https://www.messenger.com")
                    || a.web_url.eq_ignore_ascii_case("https://messenger.com")
                    || a.web_url.eq_ignore_ascii_case("https://www.messenger.com/")
                    || a.web_url.eq_ignore_ascii_case("https://messenger.com/"))
            {
                // Upgrade Messenger URL to facebook.com/messages/ so cookies share 100% natively with Facebook (zero re-login!)
                a.web_url = "https://www.facebook.com/messages/".into();
                a.subtitle = "Messenger Desktop · WebView2 gộp · chung cookies với Facebook".into();
                a.sleep_policy = "Never".into();
                a.sleep_after_minutes = 0;
                changed = true;
            } else if a.id.eq_ignore_ascii_case("web-threads")
                && (a.web_url.eq_ignore_ascii_case("https://www.threads.net")
                    || a.web_url.eq_ignore_ascii_case("https://threads.net"))
            {
                // Migrate legacy threads.net URL to threads.com to avoid 301 redirect & favicon host mismatch
                a.web_url = "https://www.threads.com".into();
                changed = true;
            }
        }
        if !cfg.migrated_fmess_to_shared {
            cfg.migrated_fmess_to_shared = true;
            changed = true;
            let is_fmess = |a: &HubAppEntry| {
                a.id.eq_ignore_ascii_case("fmess")
                    || a.git_hub_repo.eq_ignore_ascii_case("toanbku/fmess")
                    || a.executable_path
                        .to_ascii_lowercase()
                        .ends_with("fmess.exe")
            };
            let first_fmess_pos = cfg.apps.iter().position(is_fmess);
            if let Some(pos) = first_fmess_pos {
                cfg.apps.retain(|a| !is_fmess(a));
                let has_messenger = cfg.apps.iter().any(|a| {
                    a.id.eq_ignore_ascii_case("web-messenger")
                        || crate::messenger::is_messenger_url(&a.web_url)
                });
                if !has_messenger {
                    let insert_at = pos.min(cfg.apps.len());
                    cfg.apps.insert(insert_at, Self::default_messenger_entry());
                }
            }
        }
        if !cfg.migrated_default_instagram {
            cfg.migrated_default_instagram = true;
            changed = true;
            let has_ig = cfg.apps.iter().any(|a| {
                a.id.eq_ignore_ascii_case("web-instagram")
                    || crate::adblock::host_matches_domain(
                        &crate::favicon::host_from_url(&a.web_url),
                        "instagram.com",
                    )
            });
            if !has_ig {
                cfg.apps.push(Self::default_instagram_entry());
            }
        }
        if !cfg.migrated_default_tiktok_threads {
            cfg.migrated_default_tiktok_threads = true;
            changed = true;
            let has_tiktok = cfg.apps.iter().any(|a| {
                a.id.eq_ignore_ascii_case("web-tiktok")
                    || crate::adblock::host_matches_domain(
                        &crate::favicon::host_from_url(&a.web_url),
                        "tiktok.com",
                    )
            });
            if !has_tiktok {
                cfg.apps.push(Self::default_tiktok_entry());
            }
            let has_threads = cfg.apps.iter().any(|a| {
                a.id.eq_ignore_ascii_case("web-threads")
                    || crate::adblock::host_matches_domain(
                        &crate::favicon::host_from_url(&a.web_url),
                        "threads.com",
                    )
                    || crate::adblock::host_matches_domain(
                        &crate::favicon::host_from_url(&a.web_url),
                        "threads.net",
                    )
            });
            if !has_threads {
                cfg.apps.push(Self::default_threads_entry());
            }
        }
        if !cfg.migrated_video_quality_v6 {
            cfg.migrated_video_quality_v6 = true;
            changed = true;
            // Unlock hardware VP9/AV1 (`Auto`) from legacy `H264Only` so 1080p/1440p/4K video stays razor sharp!
            if cfg.yt_codec_mode.eq_ignore_ascii_case("H264Only") {
                cfg.yt_codec_mode = "Auto".into();
            }
        }
        if Self::migrate_youtube_to_streamtube_inner(cfg, Self::default_streamtube_entry().exists_or_web()) {
            changed = true;
        }
        changed
    }

    fn migrate_youtube_to_streamtube_inner(cfg: &mut HubConfig, streamtube_installed: bool) -> bool {
        if cfg.migrated_youtube_to_streamtube {
            return false;
        }
        // Only lock the migration once Stream Tube is actually installed on disk (or if no YouTube Web exists & not installed, still tighten FB sleep once)
        if !streamtube_installed {
            return false;
        }
        cfg.migrated_youtube_to_streamtube = true;
        let has_streamtube = cfg.apps.iter().any(|a| {
            a.id.eq_ignore_ascii_case("stream-tube")
                || a.git_hub_repo
                    .eq_ignore_ascii_case("Avaneesh-Inamdar/Stream-Tube-Desktop")
                || a.executable_path
                    .to_ascii_lowercase()
                    .ends_with("streamtube.exe")
        });
        if !has_streamtube {
            let is_web_yt = |a: &HubAppEntry| {
                a.id.eq_ignore_ascii_case("web-youtube")
                    || (a.is_web_app()
                        && crate::adblock::host_matches_domain(
                            &crate::favicon::host_from_url(&a.web_url),
                            "youtube.com",
                        ))
            };
            if let Some(pos) = cfg.apps.iter().position(is_web_yt) {
                cfg.apps.retain(|a| !is_web_yt(a));
                let insert_at = pos.min(cfg.apps.len());
                cfg.apps.insert(insert_at, Self::default_streamtube_entry());
            } else {
                cfg.apps.push(Self::default_streamtube_entry());
            }
        }
        // Tighten untouched default Facebook tab auto-sleep (5 -> 2 min) for lighter background RAM
        for a in &mut cfg.apps {
            if a.id.eq_ignore_ascii_case("web-facebook") && a.sleep_after_minutes == 5 {
                a.sleep_policy = "WhenSilent".into();
                a.sleep_after_minutes = 2;
            }
        }
        true
    }

    pub fn default_streamtube_entry() -> HubAppEntry {
        let local = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".to_string());
        let exe = PathBuf::from(local)
            .join("Programs")
            .join("StreamTube")
            .join("streamtube.exe")
            .to_string_lossy()
            .into_owned();
        HubAppEntry {
            id: "stream-tube".into(),
            name: "Stream Tube".into(),
            subtitle: "YouTube native (Rust · GPUI + libmpv) · nhẹ hơn WebView2 3.4×, sẵn SponsorBlock".into(),
            executable_path: exe,
            web_url: String::new(),
            arguments: String::new(),
            wake_arguments: String::new(),
            open_on_startup: false,
            top_crop_px: 0,
            category: "Video".into(),
            sleep_policy: "WhenSilent".into(),
            sleep_after_minutes: 5,
            git_hub_repo: "Avaneesh-Inamdar/Stream-Tube-Desktop".into(),
            asset_pattern: "StreamTube-*-windows-x64.zip".into(),
            installed_version: "1.0.6".into(),
            environment: Vec::new(),
        }
    }

    pub fn default_tiktok_entry() -> HubAppEntry {
        HubAppEntry {
            id: "web-tiktok".into(),
            name: "TikTok".into(),
            subtitle: "TikTok Web · WebView2 gộp · video HD gốc, chặn telemetry".into(),
            executable_path: String::new(),
            web_url: "https://www.tiktok.com".into(),
            arguments: String::new(),
            wake_arguments: String::new(),
            open_on_startup: false,
            top_crop_px: 0,
            category: "Social".into(),
            sleep_policy: "WhenSilent".into(),
            sleep_after_minutes: 2,
            git_hub_repo: String::new(),
            asset_pattern: String::new(),
            installed_version: String::new(),
            environment: Vec::new(),
        }
    }

    pub fn default_threads_entry() -> HubAppEntry {
        HubAppEntry {
            id: "web-threads".into(),
            name: "Threads".into(),
            subtitle: "Threads · WebView2 gộp · chung cookies, tối ưu RAM & cuộn mượt".into(),
            executable_path: String::new(),
            web_url: "https://www.threads.com".into(),
            arguments: String::new(),
            wake_arguments: String::new(),
            open_on_startup: false,
            top_crop_px: 0,
            category: "Social".into(),
            sleep_policy: "WhenSilent".into(),
            sleep_after_minutes: 2,
            git_hub_repo: String::new(),
            asset_pattern: String::new(),
            installed_version: String::new(),
            environment: Vec::new(),
        }
    }

    pub fn default_instagram_entry() -> HubAppEntry {
        HubAppEntry {
            id: "web-instagram".into(),
            name: "Instagram".into(),
            subtitle: "Instagram · WebView2 gộp · tối ưu RAM, Reels & chặn telemetry".into(),
            executable_path: String::new(),
            web_url: "https://www.instagram.com".into(),
            arguments: String::new(),
            wake_arguments: String::new(),
            open_on_startup: false,
            top_crop_px: 0,
            category: "Social".into(),
            sleep_policy: "WhenSilent".into(),
            sleep_after_minutes: 2,
            git_hub_repo: String::new(),
            asset_pattern: String::new(),
            installed_version: String::new(),
            environment: Vec::new(),
        }
    }

    pub fn default_messenger_entry() -> HubAppEntry {
        HubAppEntry {
            id: "web-messenger".into(),
            name: "Messenger".into(),
            subtitle: "Messenger Desktop · WebView2 gộp · chung cookies với Facebook".into(),
            executable_path: String::new(),
            web_url: "https://www.facebook.com/messages/".into(),
            arguments: String::new(),
            wake_arguments: String::new(),
            open_on_startup: false,
            top_crop_px: 0,
            category: "Social".into(),
            sleep_policy: "Never".into(),
            sleep_after_minutes: 0,
            git_hub_repo: String::new(),
            asset_pattern: String::new(),
            installed_version: String::new(),
            environment: Vec::new(),
        }
    }

    /// Passive save (e.g. window placement on close): refuses to overwrite disk if initial load hit a transient I/O lock!
    pub fn save_passive(&self) {
        if self.preserve_disk_on_passive_save {
            return;
        }
        self.write_atomic();
    }

    /// Explicit save after user edit: backs up any unreadable prior config first before writing.
    pub fn save(&mut self) {
        if self.preserve_disk_on_passive_save {
            let path = Self::config_path();
            if path.exists() {
                let ts = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let backup = path.with_file_name(format!("config.json.locked.{ts}.bak"));
                let _ = fs::copy(&path, &backup);
            }
            self.preserve_disk_on_passive_save = false;
        }
        self.write_atomic();
    }

    fn write_atomic(&self) {
        let dir = Self::config_dir();
        let _ = fs::create_dir_all(&dir);
        let path = Self::config_path();
        let tmp = dir.join("config.json.tmp");
        if let Ok(json) = serde_json::to_string_pretty(self) {
            if fs::write(&tmp, json.as_bytes()).is_ok() {
                if fs::rename(&tmp, &path).is_err() {
                    let _ = fs::copy(&tmp, &path);
                    let _ = fs::remove_file(&tmp);
                }
            }
        }
    }

    pub fn create_default() -> Self {
        let local = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".to_string());
        let programs = PathBuf::from(local).join("Programs");
        let mut cfg = Self::default();
        cfg.apps.push(HubAppEntry {
            id: "ytm-rs".into(),
            name: "YT Music".into(),
            subtitle: "ytm-rs · YouTube Music".into(),
            executable_path: programs
                .join("ytm-rs")
                .join("ytm-rs.exe")
                .to_string_lossy()
                .into_owned(),
            web_url: String::new(),
            arguments: String::new(),
            wake_arguments: String::new(),
            open_on_startup: false,
            top_crop_px: 0,
            category: "Music".into(),
            sleep_policy: "Never".into(),
            sleep_after_minutes: 0,
            git_hub_repo: "grapedjuice/ytm-rs".into(),
            asset_pattern: "ytm-rs-portable-*.zip".into(),
            installed_version: String::new(),
            environment: vec![EnvEntry {
                key: "YTM_NATIVE_TITLEBAR".into(),
                value: "1".into(),
            }],
        });
        cfg.apps.push(HubAppEntry {
            id: "spotifast".into(),
            name: "Spotifast".into(),
            subtitle: "Spotifast · Spotify".into(),
            executable_path: programs
                .join("Spotifast")
                .join("spotifast.exe")
                .to_string_lossy()
                .into_owned(),
            web_url: String::new(),
            arguments: String::new(),
            wake_arguments: "show".into(),
            open_on_startup: false,
            top_crop_px: 0,
            category: "Music".into(),
            sleep_policy: "Never".into(),
            sleep_after_minutes: 0,
            git_hub_repo: "crmne/spotifast".into(),
            asset_pattern: "spotifast-*-x86_64-pc-windows-msvc.zip".into(),
            installed_version: String::new(),
            environment: Vec::new(),
        });
        let st = Self::default_streamtube_entry();
        if st.exists_or_web() {
            cfg.apps.push(st);
            cfg.migrated_youtube_to_streamtube = true;
        }
        cfg.apps.push(Self::default_messenger_entry());
        cfg.apps.push(Self::default_instagram_entry());
        cfg.apps.push(Self::default_tiktok_entry());
        cfg.apps.push(Self::default_threads_entry());
        cfg.migrated_fmess_to_shared = true;
        cfg.migrated_default_instagram = true;
        cfg.migrated_default_tiktok_threads = true;
        cfg.migrated_video_quality_v6 = true;
        cfg
    }
}

pub fn expand_env_vars(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if let Some(end_rel) = input[i + 1..].find('%') {
                let var_name = &input[i + 1..i + 1 + end_rel];
                if !var_name.is_empty() {
                    if let Ok(val) = std::env::var(var_name) {
                        out.push_str(&val);
                        i += end_rel + 2;
                        continue;
                    }
                }
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::HubConfig;

    #[test]
    fn adblock_whitelist_and_custom_cosmetic_sanitize() {
        let mut cfg = HubConfig::default();
        assert!(!cfg.is_host_adblock_whitelisted("www.youtube.com"));
        assert!(cfg.toggle_host_adblock_whitelist("www.youtube.com"));
        assert!(cfg.is_host_adblock_whitelisted("m.youtube.com"));
        assert!(cfg.is_host_adblock_whitelisted("youtube.com"));
        assert!(!cfg.is_host_adblock_whitelisted("notyoutube.com"));
        assert!(!cfg.toggle_host_adblock_whitelist("youtube.com"));
        assert!(!cfg.is_host_adblock_whitelisted("www.youtube.com"));

        // Valid child combinator CSS selector allowed
        assert!(cfg.add_custom_cosmetic_rule("www.vnexpress.net", "div.sidebar > div.ads-box"));
        assert_eq!(cfg.custom_cosmetic_count_for_host("vnexpress.net"), 1);
        // Duplicate rejected
        assert!(!cfg.add_custom_cosmetic_rule("vnexpress.net", "div.sidebar > div.ads-box"));
        // Injection & destructive root/wildcard patterns rejected
        assert!(!cfg.add_custom_cosmetic_rule("vnexpress.net", "div{background:url(x)}"));
        assert!(!cfg.add_custom_cosmetic_rule("vnexpress.net", "div</style><script>alert(1)"));
        assert!(!cfg.add_custom_cosmetic_rule("vnexpress.net", "@import url(evil)"));
        assert!(!cfg.add_custom_cosmetic_rule("vnexpress.net", "body"));
        assert!(!cfg.add_custom_cosmetic_rule("vnexpress.net", "html"));
        assert!(!cfg.add_custom_cosmetic_rule("vnexpress.net", "*"));
        assert!(!cfg.add_custom_cosmetic_rule("vnexpress.net", ":root"));
        assert!(!cfg.add_custom_cosmetic_rule("vnexpress.net", "div.ad, body"));
        assert!(!cfg.add_custom_cosmetic_rule("vnexpress.net", "div"));
        assert!(!cfg.add_custom_cosmetic_rule("vnexpress.net", "div > div > div"));
        assert!(cfg.add_custom_cosmetic_rule("vnexpress.net", "body > div:nth-of-type(2) > aside:nth-of-type(1)"));
        assert_eq!(cfg.clear_custom_cosmetic_for_host("www.vnexpress.net"), 2);
        assert_eq!(cfg.custom_cosmetic_count_for_host("vnexpress.net"), 0);
    }

    #[test]
    fn webview_language_defaults_to_vietnamese_and_syncs_preferences() {
        let cfg = HubConfig::default();
        assert_eq!(cfg.app_language, "vi-VN");
        let spec = HubConfig::webview_language_spec_for(&cfg.app_language).expect("vi-VN spec");
        assert_eq!(spec.0, "vi-VN");
        assert_eq!(spec.1, "vi");
        assert_eq!(spec.2, "vi-VN,vi,en-US,en");
        assert!(HubConfig::webview_language_spec_for("system").is_none());

        let base = std::env::temp_dir().join(format!("rusthub_lang_test_{}", std::process::id()));
        let def = base.join("EBWebView").join("Default");
        let _ = std::fs::create_dir_all(&def);
        let pref = def.join("Preferences");
        std::fs::write(&pref, r#"{"intl":{"selected_languages":"en-US,en"},"other":42}"#).unwrap();

        assert!(HubConfig::sync_webview_profile_language(&base, Some("vi-VN,vi,en-US,en"), false));
        // Second call is idempotent -> 0 redundant writes
        assert!(!HubConfig::sync_webview_profile_language(&base, Some("vi-VN,vi,en-US,en"), false));
        let updated: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&pref).unwrap()).unwrap();
        assert_eq!(updated["intl"]["selected_languages"], "vi-VN,vi,en-US,en");
        assert_eq!(updated["intl"]["accept_languages"], "vi-VN,vi,en-US,en");
        assert_eq!(updated["other"], 42);

        // Switching to "system" clears forced keys cleanly without losing other prefs
        assert!(HubConfig::sync_webview_profile_language(&base, None, true));
        let cleared: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&pref).unwrap()).unwrap();
        assert!(cleared["intl"].get("selected_languages").is_none());
        assert_eq!(cleared["other"], 42);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn migrates_legacy_fmess_to_shared_messenger_in_place() {
        let mut cfg = HubConfig::default();
        cfg.migrated_default_instagram = true;
        cfg.migrated_default_tiktok_threads = true;
        cfg.migrated_video_quality_v6 = true;
        cfg.migrated_youtube_to_streamtube = true;
        cfg.apps.push(super::HubAppEntry {
            id: "ytm-rs".into(),
            name: "YT Music".into(),
            ..Default::default()
        });
        cfg.apps.push(super::HubAppEntry {
            id: "fmess".into(),
            name: "fMess".into(),
            executable_path: r"C:\Users\test\AppData\Local\Programs\fMess\fMess.exe".into(),
            git_hub_repo: "toanbku/fmess".into(),
            ..Default::default()
        });
        cfg.apps.push(super::HubAppEntry {
            id: "web-facebook".into(),
            name: "Facebook".into(),
            web_url: "https://www.facebook.com".into(),
            ..Default::default()
        });
        assert!(HubConfig::ensure_known_repo_metadata(&mut cfg));
        assert!(cfg.migrated_fmess_to_shared);
        assert_eq!(cfg.apps.len(), 3);
        assert_eq!(cfg.apps[0].id, "ytm-rs");
        assert_eq!(cfg.apps[1].id, "web-messenger");
        assert_eq!(cfg.apps[1].web_url, "https://www.facebook.com/messages/");
        assert_eq!(cfg.apps[1].sleep_policy, "Never");
        assert_eq!(cfg.apps[2].id, "web-facebook");
        // Second call is idempotent -> never resurrects removed apps
        assert!(!HubConfig::ensure_known_repo_metadata(&mut cfg));
    }

    #[test]
    fn adds_default_instagram_once_and_respects_removal() {
        let mut cfg = HubConfig::default();
        cfg.migrated_fmess_to_shared = true;
        cfg.migrated_default_tiktok_threads = true;
        cfg.migrated_video_quality_v6 = true;
        cfg.migrated_youtube_to_streamtube = true;
        assert!(HubConfig::ensure_known_repo_metadata(&mut cfg));
        assert!(cfg.migrated_default_instagram);
        assert_eq!(cfg.apps.len(), 1);
        assert_eq!(cfg.apps[0].id, "web-instagram");
        assert_eq!(cfg.apps[0].web_url, "https://www.instagram.com");
        assert_eq!(cfg.apps[0].sleep_policy, "WhenSilent");
        assert_eq!(cfg.apps[0].sleep_after_minutes, 2);

        // Removing Instagram afterwards must stay removed (one-time migration!)
        cfg.apps.clear();
        assert!(!HubConfig::ensure_known_repo_metadata(&mut cfg));
        assert!(cfg.apps.is_empty());
    }

    #[test]
    fn adds_default_tiktok_and_threads_once_and_respects_removal() {
        let mut cfg = HubConfig::default();
        cfg.migrated_fmess_to_shared = true;
        cfg.migrated_default_instagram = true;
        cfg.migrated_video_quality_v6 = true;
        cfg.migrated_youtube_to_streamtube = true;
        assert!(HubConfig::ensure_known_repo_metadata(&mut cfg));
        assert!(cfg.migrated_default_tiktok_threads);
        assert_eq!(cfg.apps.len(), 2);
        assert_eq!(cfg.apps[0].id, "web-tiktok");
        assert_eq!(cfg.apps[0].web_url, "https://www.tiktok.com");
        assert_eq!(cfg.apps[1].id, "web-threads");
        assert_eq!(cfg.apps[1].web_url, "https://www.threads.com");

        cfg.apps.clear();
        assert!(!HubConfig::ensure_known_repo_metadata(&mut cfg));
        assert!(cfg.apps.is_empty());
    }

    #[test]
    fn migrates_video_quality_and_replaces_web_youtube_with_streamtube_in_place() {
        let mut cfg = HubConfig::default();
        cfg.yt_codec_mode = "H264Only".into();
        cfg.migrated_fmess_to_shared = true;
        cfg.migrated_default_instagram = true;
        cfg.migrated_default_tiktok_threads = true;
        cfg.migrated_youtube_to_streamtube = true;
        assert!(HubConfig::ensure_known_repo_metadata(&mut cfg));
        assert!(cfg.migrated_video_quality_v6);
        assert_eq!(cfg.yt_codec_mode, "Auto");
        // User explicitly sets H264Only later -> must NOT be overwritten again!
        cfg.yt_codec_mode = "H264Only".into();
        assert!(!HubConfig::ensure_known_repo_metadata(&mut cfg));
        assert_eq!(cfg.yt_codec_mode, "H264Only");

        // Stream Tube replacement replaces web-youtube in-place and tightens Facebook default sleep
        cfg.migrated_youtube_to_streamtube = false;
        cfg.apps.push(super::HubAppEntry {
            id: "ytm-rs".into(),
            name: "YT Music".into(),
            ..Default::default()
        });
        cfg.apps.push(super::HubAppEntry {
            id: "web-youtube".into(),
            name: "YouTube".into(),
            web_url: "https://www.youtube.com".into(),
            ..Default::default()
        });
        cfg.apps.push(super::HubAppEntry {
            id: "web-facebook".into(),
            name: "Facebook".into(),
            web_url: "https://www.facebook.com".into(),
            sleep_after_minutes: 5,
            ..Default::default()
        });
        assert!(HubConfig::migrate_youtube_to_streamtube_inner(&mut cfg, true));
        assert!(cfg.migrated_youtube_to_streamtube);
        assert_eq!(cfg.apps.len(), 3);
        assert_eq!(cfg.apps[1].id, "stream-tube");
        assert_eq!(cfg.apps[1].git_hub_repo, "Avaneesh-Inamdar/Stream-Tube-Desktop");
        assert_eq!(cfg.apps[2].sleep_after_minutes, 2);
        // Second call is idempotent
        assert!(!HubConfig::migrate_youtube_to_streamtube_inner(&mut cfg, true));
    }

    #[test]
    fn custom_adblock_rules_and_lists_validate_and_remove() {
        let mut cfg = HubConfig::default();
        assert!(cfg.add_custom_adblock_rule("||tracker.example.com^").is_ok());
        assert!(cfg.add_custom_adblock_rule("||tracker.example.com^").is_err()); // duplicate
        assert!(cfg.add_custom_adblock_rule("! comment").is_err());
        assert!(cfg.add_custom_adblock_rule("##body").is_err()); // dangerous root
        assert!(cfg.add_custom_adblock_rule("example.com##+js(set, x, 1)").is_err()); // unsupported scriptlet
        assert!(cfg.add_custom_adblock_rule("example.com#?#div:has-text(Ad)").is_err()); // unsupported extended cosmetic
        assert!(cfg.add_custom_adblock_rule("example.com#$#.ad { display: none; }").is_err()); // unsupported snippet
        assert!(cfg.add_custom_adblock_rule("example.com##^script:has-text(ad)").is_err()); // unsupported HTML filter
        assert!(cfg.add_custom_adblock_rule("/^https:\\/\\/ads\\./").is_err()); // unsupported regex
        assert!(cfg.add_custom_adblock_rule("||foo.com^$csp=default-src 'none'").is_err()); // unsupported modifier
        assert!(cfg.add_custom_adblock_rule("example.com##.promo-box").is_ok());
        assert_eq!(cfg.adblock_custom_rules.len(), 2);

        assert!(cfg.add_custom_adblock_list("http://insecure.example/list.txt").is_err());
        assert!(cfg.add_custom_adblock_list("https://filters.example.com/custom.txt").is_ok());
        assert!(cfg.add_custom_adblock_list("https://filters.example.com/custom.txt").is_err());
        assert_eq!(cfg.total_custom_adblock_count("example.com"), 3);

        assert!(cfg.remove_custom_adblock_rule("||tracker.example.com^"));
        assert!(cfg.remove_custom_adblock_list("https://filters.example.com/custom.txt"));
        assert_eq!(cfg.total_custom_adblock_count("example.com"), 1);
    }

    #[test]
    fn global_and_per_app_sleep_policy_and_defaults() {
        // Legacy JSON missing the 4 new Sleep fields must cleanly inherit safe defaults!
        let legacy: HubConfig = serde_json::from_str(r#"{"CloseToTray":true}"#).unwrap();
        assert!(legacy.sleep_enabled);
        assert!(legacy.sleep_never_with_media);
        assert!(legacy.sleep_when_hub_hidden);
        assert_eq!(legacy.sleep_default_minutes, 3);

        let mut app = super::HubAppEntry {
            name: "Demo".into(),
            sleep_policy: "WhenSilent".into(),
            sleep_after_minutes: 0,
            ..Default::default()
        };
        assert!(!app.is_sleep_exempt());
        assert!(app.should_protect_media(true));
        assert!(!app.should_protect_media(false)); // Turning off global toggle must take effect on WhenSilent apps!
        assert_eq!(app.effective_sleep_minutes(legacy.sleep_default_minutes), 3);
        assert_eq!(app.effective_sleep_minutes(10), 10);
        assert_eq!(app.effective_sleep_minutes(0), 1); // clamped lower bound
        assert_eq!(app.effective_sleep_minutes(999), 180); // clamped upper bound

        app.sleep_after_minutes = 7;
        assert_eq!(app.effective_sleep_minutes(15), 7);
        app.sleep_policy = "AfterIdle".into();
        assert!(!app.should_protect_media(true)); // Per-app AfterIdle forces sleep even when global toggle is ON
        app.sleep_policy = "Never".into();
        assert!(app.is_sleep_exempt());
    }
}
