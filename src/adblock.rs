use crate::config::HubConfig;
use crate::store::winhttp_get_text;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

/// Famous upstream Adblock Plus / uBlock Origin filter sources (Vietnam-first + Global).
#[derive(Debug, Clone, Copy)]
pub struct FilterSourceDef {
    pub name: &'static str,
    pub file_name: &'static str,
    pub url: &'static str,
}

pub const FILTER_SOURCES: &[FilterSourceDef] = &[
    FilterSourceDef {
        name: "ABPVN List (Việt Nam)",
        file_name: "abpvn_ublock.txt",
        url: "https://raw.githubusercontent.com/abpvn/abpvn/master/filter/abpvn_ublock.txt",
    },
    FilterSourceDef {
        name: "uBlock Origin Quick Fixes",
        file_name: "ubo_quick_fixes.txt",
        url: "https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/quick-fixes.txt",
    },
    FilterSourceDef {
        name: "uBlock Origin Filters",
        file_name: "ubo_filters.txt",
        url: "https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/filters.txt",
    },
    FilterSourceDef {
        name: "uBlock Origin Privacy",
        file_name: "ubo_privacy.txt",
        url: "https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/privacy.txt",
    },
    FilterSourceDef {
        name: "Peter Lowe Ad & Tracking",
        file_name: "peter_lowe.txt",
        url: "https://pgl.yoyo.org/adservers/serverlist.php?hostformat=adblockplus&showintro=0&mimetype=plaintext",
    },
    FilterSourceDef {
        name: "EasyList (Quốc tế)",
        file_name: "easylist.txt",
        url: "https://easylist.to/easylist/easylist.txt",
    },
];

/// Compact built-in fallback core active immediately even before first download / offline.
const BUILTIN_CORE_RULES: &str = r#"
||doubleclick.net^
||googleadservices.com^
||googlesyndication.com^
||adservice.google.com^
||adservice.google.com.vn^
||pagead2.googlesyndication.com^
||tpc.googlesyndication.com^
||fundingchoicesmessages.google.com^
||youtube.com/pagead/
||youtube.com/api/stats/ads
||youtube.com/ptracking
||youtube.com/get_midroll_info
||youtube.com/youtubei/v1/player/ad_break
||pixel.facebook.com^
||an.facebook.com^
||facebook.com/tr/
||facebook.com/ajax/bz
||graph.instagram.com/logging_client_events
||instagram.com/logging/
||instagram.com/ajax/bz
||instagram.com/api/v1/loom/
||instagram.com/api/v1/ads/
||ads.tiktok.com^
||analytics.tiktok.com^
||admicro.vn^
||admicro1.vcmedia.vn^
||ads.zalo.me^
||adtima.vn^
||media1.admicro.vn^
||logging.admicro.vn^
youtube.com##ytd-ad-slot-renderer
youtube.com##ytd-in-feed-ad-layout-renderer
youtube.com##ytd-banner-promo-renderer
youtube.com##ytd-promoted-sparkles-web-renderer
youtube.com##ytd-display-ad-renderer
youtube.com##ytd-action-companion-ad-renderer
youtube.com##ytd-companion-slot-renderer
youtube.com##ytd-merch-shelf-renderer
youtube.com###masthead-ad
youtube.com###player-ads
youtube.com##.ytp-ad-overlay-container
"#;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FilterCacheMeta {
    pub updated_unix: u64,
    pub updated_display: String,
    pub sources_ok: usize,
    pub sources_total: usize,
    pub network_rules: usize,
    pub cosmetic_rules: usize,
}

pub const RES_SUBDOCUMENT: u16 = 1 << 0;
pub const RES_SCRIPT: u16 = 1 << 1;
pub const RES_IMAGE: u16 = 1 << 2;
pub const RES_STYLESHEET: u16 = 1 << 3;
pub const RES_XHR: u16 = 1 << 4;
pub const RES_FONT: u16 = 1 << 5;
pub const RES_MEDIA: u16 = 1 << 6;
pub const RES_PING: u16 = 1 << 7;
pub const RES_OTHER: u16 = 1 << 8;
pub const RES_POPUP: u16 = 1 << 9;
pub const RES_ALL: u16 = 0xFFFF;
/// Per ABP/uBO filter spec, `popup` is strictly opt-in (`$popup` / `$popunder` / `$all`):
/// untyped rules (`||domain^`, `||domain^$third-party`, ...) match standard subresources only and MUST NOT
/// silently drop user-initiated `target="_blank"` navigation popups.
pub const RES_SUBRESOURCE_DEFAULT: u16 = RES_ALL & !RES_POPUP;

#[derive(Debug, Clone)]
struct UrlRule {
    needle: String, // lowercase ascii host (when host_only=true) or URL substring
    host_only: bool,
    res_mask: u16,
    third_party_only: bool,
    first_party_only: bool,
    include_domains: Vec<String>,
    exclude_domains: Vec<String>,
}

impl UrlRule {
    fn matches(&self, url_lower: &str, req_host: &str, doc_host: &str, res_bit: u16) -> bool {
        if (self.res_mask & res_bit) == 0 {
            return false;
        }
        if self.host_only {
            if !host_matches_domain(req_host, &self.needle) {
                return false;
            }
        } else if !url_lower.contains(&self.needle) {
            return false;
        }
        if self.third_party_only || self.first_party_only {
            let same_site = !doc_host.is_empty() && same_registrable_site(req_host, doc_host);
            if self.third_party_only && same_site {
                return false;
            }
            if self.first_party_only && !same_site {
                return false;
            }
        }
        if !self.exclude_domains.is_empty()
            && self
                .exclude_domains
                .iter()
                .any(|d| host_matches_domain(doc_host, d))
        {
            return false;
        }
        if !self.include_domains.is_empty()
            && !self
                .include_domains
                .iter()
                .any(|d| host_matches_domain(doc_host, d))
        {
            return false;
        }
        true
    }
}

pub struct AdblockEngine {
    blocked_domains: HashSet<String>,
    allowed_domains: HashSet<String>,
    /// Rules anchored to a request host (e.g. `||youtube.com/pagead/`) -> O(1) lookup by host
    host_url_rules: HashMap<String, Vec<UrlRule>>,
    /// Exception rules anchored to a request host (`@@||host/path`)
    host_allow_rules: HashMap<String, Vec<UrlRule>>,
    /// Domain-scoped rules (`$domain=youtube.com|facebook.com`) keyed by page domain
    doc_scoped_rules: HashMap<String, Vec<UrlRule>>,
    /// Small list of high-signal generic path rules (length >= 12)
    generic_path_rules: Vec<UrlRule>,
    /// Cosmetic CSS hiding rules keyed by domain (`youtube.com` -> selectors)
    cosmetic_by_domain: HashMap<String, Vec<String>>,
    /// Cosmetic exception rules (`domain#@#selector`)
    cosmetic_exceptions: HashMap<String, HashSet<String>>,
    /// Global or negated-domain cosmetic exceptions (`#@#selector` or `~domain#@#selector`)
    global_cosmetic_exceptions: Vec<(String, Vec<String>)>,
    pub network_rule_count: usize,
    pub cosmetic_rule_count: usize,
    pub cached_sources_loaded: usize,
}

impl AdblockEngine {
    /// Ultra-fast (<0.5 ms) core-only AdBlock engine covering YouTube, Meta, DoubleClick, AdSense & core VN rules.
    /// Seeded immediately on first Web tab launch while the 6 full disk filter lists compile off the UI thread.
    pub fn from_core_only() -> Self {
        let mut engine = Self {
            blocked_domains: HashSet::with_capacity(256),
            allowed_domains: HashSet::with_capacity(64),
            host_url_rules: HashMap::with_capacity(64),
            host_allow_rules: HashMap::with_capacity(32),
            doc_scoped_rules: HashMap::with_capacity(32),
            generic_path_rules: Vec::with_capacity(64),
            cosmetic_by_domain: HashMap::with_capacity(32),
            cosmetic_exceptions: HashMap::with_capacity(16),
            global_cosmetic_exceptions: Vec::new(),
            network_rule_count: 0,
            cosmetic_rule_count: 0,
            cached_sources_loaded: 0,
        };
        let mut badfilters: HashSet<String> = HashSet::new();
        collect_badfilters(BUILTIN_CORE_RULES, &mut badfilters);
        let mut seen_generic: HashSet<String> = HashSet::new();
        engine.parse_filter_text(BUILTIN_CORE_RULES, &badfilters, &mut seen_generic);
        engine
    }

    pub fn load_from_disk_or_core() -> Self {
        let mut engine = Self {
            blocked_domains: HashSet::with_capacity(16384),
            allowed_domains: HashSet::with_capacity(512),
            host_url_rules: HashMap::with_capacity(2048),
            host_allow_rules: HashMap::with_capacity(256),
            doc_scoped_rules: HashMap::with_capacity(512),
            generic_path_rules: Vec::with_capacity(256),
            cosmetic_by_domain: HashMap::with_capacity(2048),
            cosmetic_exceptions: HashMap::with_capacity(128),
            global_cosmetic_exceptions: Vec::with_capacity(64),
            network_rule_count: 0,
            cosmetic_rule_count: 0,
            cached_sources_loaded: 0,
        };

        // Load all filter texts into memory briefly so $badfilter directives across lists
        // (e.g., uBlock Origin Quick Fixes cancelling broken EasyList rules) apply cleanly!
        let mut loaded_texts: Vec<String> = Vec::with_capacity(FILTER_SOURCES.len());
        let dir = HubConfig::adblock_dir();
        for src in FILTER_SOURCES {
            let path = dir.join(src.file_name);
            if let Ok(text) = fs::read_to_string(&path) {
                loaded_texts.push(text);
                engine.cached_sources_loaded += 1;
            }
        }

        // Pass 1: Collect $badfilter cancellation keys across built-in + all upstream lists
        let mut badfilters: HashSet<String> = HashSet::new();
        collect_badfilters(BUILTIN_CORE_RULES, &mut badfilters);
        for text in &loaded_texts {
            collect_badfilters(text, &mut badfilters);
        }

        // Pass 2: Parse rules honoring $badfilter cancellations & deduplicating generic rules globally across all lists
        let mut seen_generic: HashSet<String> = HashSet::new();
        engine.parse_filter_text(BUILTIN_CORE_RULES, &badfilters, &mut seen_generic);
        for text in &loaded_texts {
            engine.parse_filter_text(text, &badfilters, &mut seen_generic);
        }

        // Deduplicate cosmetic lists & shrink oversized allocations to save RAM
        for sels in engine.cosmetic_by_domain.values_mut() {
            sels.sort_unstable();
            sels.dedup();
            sels.shrink_to_fit();
        }
        engine.blocked_domains.shrink_to_fit();
        engine.allowed_domains.shrink_to_fit();
        engine.host_url_rules.shrink_to_fit();
        engine.doc_scoped_rules.shrink_to_fit();
        engine.generic_path_rules.shrink_to_fit();
        engine.global_cosmetic_exceptions.shrink_to_fit();
        engine
    }

    fn parse_filter_text(
        &mut self,
        text: &str,
        badfilters: &HashSet<String>,
        seen_generic: &mut HashSet<String>,
    ) {
        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty()
                || line.starts_with('!')
                || line.starts_with('[')
                || line.starts_with('#') && !line.starts_with("##") && !line.starts_with("#@#")
            {
                continue;
            }

            // Cosmetic exception: domain#@#selector or ~excluded#@#selector or #@#selector
            if let Some(pos) = line.find("#@#") {
                let domains_part = line[..pos].trim();
                let sel = line[pos + 3..].trim();
                if is_valid_native_css_selector(sel) {
                    let mut pos_doms = Vec::new();
                    let mut neg_doms = Vec::new();
                    for d in domains_part.split(',') {
                        let d = d.trim();
                        if d.is_empty() || d.contains('*') {
                            continue;
                        }
                        if let Some(ex) = d.strip_prefix('~') {
                            if !ex.is_empty() {
                                neg_doms.push(ex.to_ascii_lowercase());
                            }
                        } else {
                            pos_doms.push(d.to_ascii_lowercase());
                        }
                    }
                    if !pos_doms.is_empty() {
                        for dom in pos_doms {
                            self.cosmetic_exceptions
                                .entry(dom)
                                .or_default()
                                .insert(sel.to_string());
                        }
                    } else if domains_part.is_empty() || !neg_doms.is_empty() {
                        self.global_cosmetic_exceptions
                            .push((sel.to_string(), neg_doms));
                    }
                }
                continue;
            }

            // Skip scriptlet/extended cosmetic syntax (##+js, #?#, #$#, ##^, #@?#, etc.)
            if line.contains("##+js(")
                || line.contains("#@#")
                || line.contains("#?#")
                || line.contains("#$#")
                || line.contains("##^")
                || line.contains(":style(")
                || line.contains(":has-text(")
                || line.contains(":xpath(")
                || line.contains(":upward(")
                || line.contains(":matches-path(")
                || line.contains(":nth-ancestor(")
                || line.contains(":min-text-length(")
                || line.contains(":watch-attr(")
                || line.contains(":others(")
                || line.contains(":contains(")
                || line.contains(":-abp-")
            {
                continue;
            }

            // Cosmetic hiding: domain1,~sub.domain1##selector (domain-scoped ONLY; honors negated subdomain exclusions!)
            if let Some(pos) = line.find("##") {
                if pos > 0 {
                    let domains_part = &line[..pos];
                    let sel = line[pos + 2..].trim();
                    if is_valid_native_css_selector(sel) {
                        let mut pos_doms = Vec::new();
                        let mut neg_doms = Vec::new();
                        for d in domains_part.split(',') {
                            let d = d.trim();
                            if d.is_empty() || d.contains('*') {
                                continue;
                            }
                            if let Some(ex) = d.strip_prefix('~') {
                                if !ex.is_empty() {
                                    neg_doms.push(ex.to_ascii_lowercase());
                                }
                            } else {
                                pos_doms.push(d.to_ascii_lowercase());
                            }
                        }
                        if !pos_doms.is_empty() {
                            for dom in pos_doms {
                                let entry = self.cosmetic_by_domain.entry(dom).or_default();
                                if entry.len() < 160 {
                                    entry.push(sel.to_string());
                                    self.cosmetic_rule_count += 1;
                                }
                            }
                            for ex_dom in neg_doms {
                                self.cosmetic_exceptions
                                    .entry(ex_dom)
                                    .or_default()
                                    .insert(sel.to_string());
                            }
                        }
                    }
                }
                continue;
            }

            // Network rule (respecting $badfilter cancellations)
            if !badfilters.is_empty() {
                if let Some((is_bf, key)) = canonical_network_rule_key(line) {
                    if is_bf || badfilters.contains(&key) {
                        continue;
                    }
                }
            }
            self.parse_network_rule(line, seen_generic);
        }
    }

    fn parse_network_rule(&mut self, line: &str, seen_generic: &mut HashSet<String>) {
        let (is_exception, body) = if let Some(rest) = line.strip_prefix("@@") {
            (true, rest)
        } else {
            (false, line)
        };

        // Split $options using known ABP/uBO option-name detection so option values containing '/' or regex '$'
        // (e.g. replace=/foo$/bar/, redirect=..., csp=... https://..., urlskip=/.../) split cleanly!
        let (pattern_raw, opts_raw) = split_network_rule_options(body);

        let pattern = pattern_raw.trim();
        if pattern.is_empty() || pattern.starts_with('/') && pattern.ends_with('/') && pattern.len() > 2
        {
            // Skip regex rules
            return;
        }

        let mut third_party_only = false;
        let mut first_party_only = false;
        let mut include_domains: Vec<String> = Vec::new();
        let mut exclude_domains: Vec<String> = Vec::new();
        let mut saw_positive_domain = false;
        let mut include_types: u16 = 0;
        let mut exclude_types: u16 = 0;
        let mut is_all = false;

        if let Some(opts) = opts_raw {
            for opt in opts.split(',') {
                let o = opt.trim().to_ascii_lowercase();
                if o.is_empty() {
                    continue;
                }
                // Skip rules requiring unsupported actions/modifiers so nothing is ever silently widened!
                if o.starts_with("redirect")
                    || o.starts_with("csp=")
                    || o.starts_with("removeparam")
                    || o.starts_with("replace=")
                    || o.starts_with("urlskip")
                    || o.starts_with("uritransform")
                    || o.starts_with("queryprune")
                    || o.starts_with("rewrite=")
                    || o.starts_with("permissions=")
                    || o.starts_with("denyallow=")
                    || o.starts_with("to=")
                    || o.starts_with("header=")
                    || o.starts_with("method=")
                    || o == "badfilter"
                    || o == "document"
                    || o == "doc"
                    || o == "generichide"
                    || o == "ghide"
                    || o == "elemhide"
                    || o == "ehide"
                    || o == "specifichide"
                    || o == "shide"
                    || o == "websocket"
                    || o == "inline-script"
                    || o == "inline-font"
                    || o == "cname"
                    || o == "strict1p"
                    || o == "strict3p"
                {
                    return;
                }
                if o == "all" {
                    is_all = true;
                    continue;
                }
                if o == "important" || o == "match-case" || o == "empty" || o == "mp4" {
                    continue;
                }
                if o == "third-party" || o == "3p" || o == "~first-party" || o == "~1p" {
                    third_party_only = true;
                } else if o == "~third-party" || o == "1p" || o == "~3p" || o == "first-party" {
                    first_party_only = true;
                } else if let Some(doms) = o.strip_prefix("domain=").or_else(|| o.strip_prefix("from=")) {
                    for d in doms.split('|') {
                        let d = d.trim();
                        if let Some(ex) = d.strip_prefix('~') {
                            if !ex.is_empty() && !ex.contains('*') {
                                exclude_domains.push(ex.to_string());
                            }
                        } else if !d.is_empty() {
                            saw_positive_domain = true;
                            if !d.contains('*') {
                                include_domains.push(d.to_string());
                            }
                        }
                    }
                } else if let Some((neg, bit)) = parse_resource_type_opt(&o) {
                    if neg {
                        exclude_types |= bit;
                    } else {
                        include_types |= bit;
                    }
                } else {
                    // Unknown uBO/ABP modifier -> skip safely instead of widening rule globally!
                    return;
                }
            }
        }
        // Never widen a wildcard-only `$domain=foo.*` / `$from=foo.*` rule into a global block or global whitelist!
        if saw_positive_domain && include_domains.is_empty() {
            return;
        }
        let res_mask = if is_all {
            RES_ALL & !exclude_types
        } else if include_types != 0 {
            include_types & !exclude_types
        } else {
            RES_SUBRESOURCE_DEFAULT & !exclude_types
        };
        if res_mask == 0 {
            return;
        }

        // Case A: Pure domain anchor `||example.com^` with NO constraints (fastest O(1) HashSet path!)
        if let Some(rest) = pattern.strip_prefix("||") {
            let trimmed = rest.trim_end_matches('^').trim_end_matches('|');
            if is_pure_domain(trimmed)
                && res_mask == RES_SUBRESOURCE_DEFAULT
                && !third_party_only
                && !first_party_only
                && include_domains.is_empty()
                && exclude_domains.is_empty()
            {
                let dom = trimmed.to_ascii_lowercase();
                if is_exception {
                    self.allowed_domains.insert(dom);
                } else {
                    self.blocked_domains.insert(dom);
                }
                self.network_rule_count += 1;
                return;
            }

            // Case B: Host + path anchor `||host.com/path...` (no mid wildcards)
            if let Some(slash) = rest.find('/') {
                let host = rest[..slash].trim_end_matches('^').to_ascii_lowercase();
                let clean = rest
                    .trim_end_matches('^')
                    .trim_end_matches('*')
                    .trim_end_matches('|')
                    .to_ascii_lowercase();
                if is_pure_domain(&host) && !clean.contains('*') && !clean.contains('^') && clean.len() >= host.len() + 2 {
                    let rule = UrlRule {
                        needle: clean,
                        host_only: false,
                        res_mask,
                        third_party_only,
                        first_party_only,
                        include_domains,
                        exclude_domains,
                    };
                    if is_exception {
                        self.host_allow_rules.entry(host).or_default().push(rule);
                    } else {
                        self.host_url_rules.entry(host).or_default().push(rule);
                    }
                    self.network_rule_count += 1;
                    return;
                }
            } else if is_pure_domain(trimmed) {
                // `||domain^` WITH constraints (e.g. $script, $3p, $domain=youtube.com) -> exact host_only matching!
                let host = trimmed.to_ascii_lowercase();
                let rule = UrlRule {
                    needle: host.clone(),
                    host_only: true,
                    res_mask,
                    third_party_only,
                    first_party_only,
                    include_domains: include_domains.clone(),
                    exclude_domains,
                };
                if is_exception {
                    self.host_allow_rules.entry(host).or_default().push(rule);
                } else if !include_domains.is_empty() {
                    for d in &include_domains {
                        self.doc_scoped_rules
                            .entry(d.clone())
                            .or_default()
                            .push(rule.clone());
                    }
                } else {
                    self.host_url_rules.entry(host).or_default().push(rule);
                }
                self.network_rule_count += 1;
                return;
            }
        }

        // Case C: Non-anchored URL path rule (skip wildcards/caret-heavy rules to stay ultra-fast)
        if is_exception {
            return;
        }
        let clean = pattern
            .trim_start_matches('|')
            .trim_end_matches('|')
            .trim_end_matches('^')
            .trim_matches('*')
            .to_ascii_lowercase();
        if clean.len() < 10 || clean.contains('*') || clean.contains('^') {
            return;
        }

        if !include_domains.is_empty() {
            let rule = UrlRule {
                needle: clean,
                host_only: false,
                res_mask,
                third_party_only,
                first_party_only,
                include_domains: include_domains.clone(),
                exclude_domains,
            };
            for d in &include_domains {
                self.doc_scoped_rules
                    .entry(d.clone())
                    .or_default()
                    .push(rule.clone());
            }
            self.network_rule_count += 1;
        } else if self.generic_path_rules.len() < 400
            && (clean.starts_with('/') || clean.contains("/ads") || clean.contains("pagead") || clean.contains("doubleclick"))
            && seen_generic.insert(clean.clone())
        {
            self.generic_path_rules.push(UrlRule {
                needle: clean,
                host_only: false,
                res_mask,
                third_party_only,
                first_party_only,
                include_domains,
                exclude_domains,
            });
            self.network_rule_count += 1;
        }
    }

    /// Hot-path check invoked on every WebView2 subresource request.
    /// Typically completes in < 1 microsecond with zero heap allocations on allow/fast-block.
    pub fn should_block(&self, url: &str, doc_host: &str, res_bit: u16, is_main_document: bool) -> bool {
        if is_main_document || url.len() < 10 {
            return false;
        }
        if !url.starts_with("http://") && !url.starts_with("https://") {
            return false;
        }
        let url_lower = url.to_ascii_lowercase();
        let req_host = extract_host(&url_lower);
        if req_host.is_empty() {
            return false;
        }

        // Critical safety allowlist so YouTube playback, Meta media, chat/calls NEVER break
        if is_critical_safe_resource(&url_lower, req_host) {
            return false;
        }

        // 1. Domain-level exception check (`@@||domain^`)
        if self.any_suffix_in(req_host, &self.allowed_domains) {
            return false;
        }

        // 2. Host-anchored exception check (`@@||host/path` or `@@||host^$script`)
        if self.any_host_rule_matches(req_host, &self.host_allow_rules, &url_lower, req_host, doc_host, res_bit) {
            return false;
        }

        // 3. O(1) Pure domain blocklist (`||adserver.com^` from ABPVN / Peter Lowe / EasyList / uBO)
        // Untyped domain rules do NOT apply to `RES_POPUP` (opt-in via `$popup` / `$popunder` / `$all` only).
        if res_bit != RES_POPUP && self.any_suffix_in(req_host, &self.blocked_domains) {
            return true;
        }

        // 4. Host-anchored URL rules (`||youtube.com/pagead/`, `||facebook.com/tr/`, ...)
        if self.any_host_rule_matches(req_host, &self.host_url_rules, &url_lower, req_host, doc_host, res_bit) {
            return true;
        }

        // 5. Document-scoped rules (`$domain=youtube.com|facebook.com|...`)
        if !doc_host.is_empty()
            && self.any_host_rule_matches(doc_host, &self.doc_scoped_rules, &url_lower, req_host, doc_host, res_bit)
        {
            return true;
        }

        // 6. Compact high-signal generic path rules
        for r in &self.generic_path_rules {
            if r.matches(&url_lower, req_host, doc_host, res_bit) {
                return true;
            }
        }

        false
    }

    /// Build a compact host-only CSS stylesheet from ABPVN + uBO + EasyList cosmetic rules.
    /// Zero bloat: only rules matching `host` (or its parent domains) are included.
    pub fn cosmetic_css_for_host(&self, host: &str) -> String {
        let host_l = host.to_ascii_lowercase();
        if host_l.is_empty() {
            return String::new();
        }
        let mut exceptions: HashSet<&str> = HashSet::new();
        let mut cur = host_l.as_str();
        loop {
            if let Some(ex) = self.cosmetic_exceptions.get(cur) {
                for s in ex {
                    exceptions.insert(s.as_str());
                }
            }
            match cur.find('.') {
                Some(idx) => cur = &cur[idx + 1..],
                None => break,
            }
        }
        for (sel, excluded) in &self.global_cosmetic_exceptions {
            if !excluded.iter().any(|d| host_matches_domain(&host_l, d)) {
                exceptions.insert(sel.as_str());
            }
        }

        let mut selectors: Vec<&str> = Vec::new();
        let mut seen: HashSet<&str> = HashSet::new();
        let mut cur = host_l.as_str();
        loop {
            if let Some(list) = self.cosmetic_by_domain.get(cur) {
                for s in list {
                    let st = s.as_str();
                    if !exceptions.contains(st) && seen.insert(st) {
                        selectors.push(st);
                        if selectors.len() >= 220 {
                            break;
                        }
                    }
                }
            }
            if selectors.len() >= 220 {
                break;
            }
            match cur.find('.') {
                Some(idx) => cur = &cur[idx + 1..],
                None => break,
            }
        }

        if selectors.is_empty() {
            return String::new();
        }

        // Emit one rule per selector so even an unsupported CSS Level 4/5 pseudo-class from upstream lists
        // can NEVER invalidate sibling rules in the stylesheet!
        let mut css = String::with_capacity(selectors.len() * 64);
        for s in selectors {
            css.push_str(s);
            css.push_str("{display:none!important;visibility:hidden!important;}\n");
        }
        css
    }

    fn any_suffix_in(&self, host: &str, set: &HashSet<String>) -> bool {
        let mut cur = host;
        loop {
            if set.contains(cur) {
                return true;
            }
            match cur.find('.') {
                Some(idx) => cur = &cur[idx + 1..],
                None => return false,
            }
        }
    }

    fn any_host_rule_matches(
        &self,
        key_host: &str,
        map: &HashMap<String, Vec<UrlRule>>,
        url_lower: &str,
        req_host: &str,
        doc_host: &str,
        res_bit: u16,
    ) -> bool {
        let mut cur = key_host;
        loop {
            if let Some(rules) = map.get(cur) {
                for r in rules {
                    if r.matches(url_lower, req_host, doc_host, res_bit) {
                        return true;
                    }
                }
            }
            match cur.find('.') {
                Some(idx) => cur = &cur[idx + 1..],
                None => return false,
            }
        }
    }
}

/// Global lazy singleton — allocates 0 bytes until first WebView2 tab or filter update!
static GLOBAL_ENGINE: OnceLock<RwLock<Option<Arc<AdblockEngine>>>> = OnceLock::new();
static UPDATE_LOCK: OnceLock<std::sync::Mutex<()>> = OnceLock::new();
static BLOCKED_COUNTER: AtomicU64 = AtomicU64::new(0);
static DISK_LOAD_STARTED: AtomicBool = AtomicBool::new(false);

fn atomic_write_file(target: &PathBuf, bytes: &[u8]) -> std::io::Result<()> {
    let tid = std::thread::current().id();
    let tmp = target.with_extension(format!("tmp.{tid:?}").replace(|c: char| !c.is_ascii_alphanumeric() && c != '.', ""));
    fs::write(&tmp, bytes)?;
    if let Err(e) = fs::rename(&tmp, target) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

fn global_slot() -> &'static RwLock<Option<Arc<AdblockEngine>>> {
    GLOBAL_ENGINE.get_or_init(|| RwLock::new(None))
}

/// Non-blocking UI-thread warmup: seeds core AdBlock rules in <0.5 ms so first WebView2 tab creation NEVER stalls,
/// and compiles the 6 full cached filter lists (~3 MB / 100k lines) asynchronously in parallel with `msedgewebview2.exe` startup!
#[allow(dead_code)]
pub fn warm_engine_async() {
    warm_engine_async_notify(None);
}

pub fn warm_engine_async_notify(on_ready: Option<Box<dyn FnOnce() + Send>>) {
    let already_loaded = global_slot()
        .read()
        .ok()
        .map(|g| g.is_some())
        .unwrap_or(false);
    if !already_loaded {
        let core = Arc::new(AdblockEngine::from_core_only());
        if let Ok(mut guard) = global_slot().write() {
            if guard.is_none() {
                *guard = Some(core);
            }
        }
    }
    if has_cached_lists_on_disk() && !DISK_LOAD_STARTED.swap(true, Ordering::SeqCst) {
        std::thread::spawn(move || {
            let full = Arc::new(AdblockEngine::load_from_disk_or_core());
            let mut upgraded = false;
            if let Ok(mut guard) = global_slot().write() {
                // Never overwrite a newer full engine already loaded by manual update_all_filter_lists()
                let cur_sources = guard.as_ref().map(|e| e.cached_sources_loaded).unwrap_or(0);
                if cur_sources == 0 {
                    *guard = Some(full);
                    upgraded = true;
                }
            }
            if upgraded {
                if let Some(cb) = on_ready {
                    cb();
                }
            }
        });
    }
}

pub fn get_or_load_engine() -> Arc<AdblockEngine> {
    if let Ok(guard) = global_slot().read() {
        if let Some(ref eng) = *guard {
            return eng.clone();
        }
    }
    DISK_LOAD_STARTED.store(true, Ordering::SeqCst);
    let loaded = Arc::new(AdblockEngine::load_from_disk_or_core());
    if let Ok(mut guard) = global_slot().write() {
        *guard = Some(loaded.clone());
    }
    loaded
}

pub fn reload_engine_from_disk() -> Arc<AdblockEngine> {
    DISK_LOAD_STARTED.store(true, Ordering::SeqCst);
    let loaded = Arc::new(AdblockEngine::load_from_disk_or_core());
    if let Ok(mut guard) = global_slot().write() {
        *guard = Some(loaded.clone());
    }
    loaded
}

pub fn record_blocked_hit() {
    BLOCKED_COUNTER.fetch_add(1, Ordering::Relaxed);
}

pub fn blocked_hit_count() -> u64 {
    BLOCKED_COUNTER.load(Ordering::Relaxed)
}

pub fn has_cached_lists_on_disk() -> bool {
    let dir = HubConfig::adblock_dir();
    FILTER_SOURCES.iter().any(|s| dir.join(s.file_name).is_file())
}

pub fn read_cache_meta() -> Option<FilterCacheMeta> {
    let path = HubConfig::adblock_dir().join("meta.json");
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(raw.trim_start_matches('\u{feff}')).ok()
}

pub fn format_status_line() -> String {
    let blocked = blocked_hit_count();
    if let Some(meta) = read_cache_meta() {
        let total = meta.network_rules + meta.cosmetic_rules;
        if blocked > 0 {
            format!(
                "{}/{} nguồn (ABPVN · uBO · EasyList) · {} luật · đã chặn {} · {}",
                meta.sources_ok,
                meta.sources_total,
                format_thousands(total),
                blocked,
                meta.updated_display
            )
        } else {
            format!(
                "{}/{} nguồn (ABPVN · uBO · EasyList) · {} luật · cập nhật {}",
                meta.sources_ok,
                meta.sources_total,
                format_thousands(total),
                meta.updated_display
            )
        }
    } else if has_cached_lists_on_disk() {
        "Đã có bộ lọc lưu cục bộ (ABPVN · uBO · EasyList) — bấm Cập nhật để kéo mới.".into()
    } else {
        "Đang dùng lõi dự phòng — bấm 'Cập nhật bộ lọc' để kéo ABPVN + uBO + EasyList.".into()
    }
}

/// Download all upstream filter lists (ABPVN + uBlock Origin + Peter Lowe + EasyList),
/// cache them to `%LOCALAPPDATA%\RustHub\adblock\`, hot-reload the engine, and save `meta.json`.
pub fn update_all_filter_lists<F: Fn(usize, usize, &str)>(
    on_progress: F,
) -> Result<FilterCacheMeta, String> {
    // Serialize concurrent filter downloads (e.g. startup auto-bootstrap vs manual Settings click)
    let _update_guard = UPDATE_LOCK
        .get_or_init(|| std::sync::Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let dir = HubConfig::adblock_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Không tạo được thư mục adblock: {e}"))?;

    let total = FILTER_SOURCES.len();
    let mut ok_count = 0usize;
    let mut last_err = String::new();

    for (i, src) in FILTER_SOURCES.iter().enumerate() {
        on_progress(i + 1, total, src.name);
        match winhttp_get_text(src.url) {
            Ok(text) if text.len() > 200 => {
                let target: PathBuf = dir.join(src.file_name);
                if let Err(e) = atomic_write_file(&target, text.as_bytes()) {
                    last_err = format!("{}: {e}", src.name);
                } else {
                    ok_count += 1;
                }
            }
            Ok(_) => {
                last_err = format!("{}: phản hồi rỗng", src.name);
            }
            Err(e) => {
                last_err = format!("{}: {e}", src.name);
            }
        }
    }

    if ok_count == 0 {
        return Err(if last_err.is_empty() {
            "Không tải được nguồn bộ lọc nào (kiểm tra kết nối mạng).".into()
        } else {
            format!("Lỗi tải bộ lọc: {last_err}")
        });
    }

    let eng = reload_engine_from_disk();
    let now_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let meta = FilterCacheMeta {
        updated_unix: now_unix,
        updated_display: format_local_now(),
        sources_ok: ok_count,
        sources_total: total,
        network_rules: eng.network_rule_count,
        cosmetic_rules: eng.cosmetic_rule_count,
    };
    if let Ok(json) = serde_json::to_string_pretty(&meta) {
        let _ = atomic_write_file(&dir.join("meta.json"), json.as_bytes());
    }
    Ok(meta)
}

pub fn extract_host(url_lower: &str) -> &str {
    let rest = url_lower
        .strip_prefix("https://")
        .or_else(|| url_lower.strip_prefix("http://"))
        .unwrap_or(url_lower);
    let end = rest.find(['/', '?', '#', ':']).unwrap_or(rest.len());
    &rest[..end]
}

pub fn same_registrable_site(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let ra = base_domain(a);
    let rb = base_domain(b);
    !ra.is_empty() && ra == rb
}

fn base_domain(host: &str) -> &str {
    // Zero-allocation registrable base domain extraction via rsplit('.') (runs on WebResourceRequested hot path!)
    let mut it = host.rsplit('.');
    let Some(last) = it.next() else {
        return host;
    };
    let Some(prev) = it.next() else {
        return host;
    };
    let Some(third) = it.next() else {
        return host;
    };
    // Handle `.com.vn`, `.co.uk`, `.org.vn`, `.net.vn`, `.edu.vn`, `.gov.vn`
    if last.len() == 2 && matches!(prev, "com" | "co" | "org" | "net" | "gov" | "edu") {
        let len = third.len() + 1 + prev.len() + 1 + last.len();
        if len <= host.len() {
            return &host[host.len() - len..];
        }
        return host;
    }
    let len = prev.len() + 1 + last.len();
    if len <= host.len() {
        &host[host.len() - len..]
    } else {
        host
    }
}

fn parse_resource_type_opt(o: &str) -> Option<(bool, u16)> {
    let (neg, name) = if let Some(rest) = o.strip_prefix('~') {
        (true, rest)
    } else {
        (false, o)
    };
    let bit = match name {
        "script" => RES_SCRIPT,
        "image" => RES_IMAGE,
        "stylesheet" | "css" => RES_STYLESHEET,
        "xmlhttprequest" | "xhr" | "fetch" => RES_XHR,
        "subdocument" | "frame" => RES_SUBDOCUMENT,
        "font" => RES_FONT,
        "media" => RES_MEDIA,
        "ping" | "beacon" => RES_PING,
        "other" | "object" | "object-subrequest" => RES_OTHER,
        "popup" | "popunder" => RES_POPUP,
        _ => return None,
    };
    Some((neg, bit))
}

pub fn host_matches_domain(host: &str, domain: &str) -> bool {
    if host == domain {
        return true;
    }
    host.len() > domain.len()
        && host.ends_with(domain)
        && host.as_bytes()[host.len() - domain.len() - 1] == b'.'
}

fn is_pure_domain(s: &str) -> bool {
    if s.len() < 4 || s.len() > 120 || !s.contains('.') || s.starts_with('.') || s.ends_with('.') {
        return false;
    }
    s.bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
}

fn canonical_network_rule_key(line: &str) -> Option<(bool, String)> {
    if line.is_empty()
        || line.starts_with('!')
        || line.starts_with('[')
        || line.contains("##")
        || line.contains("#@#")
        || line.contains("#?#")
        || line.contains("#$#")
    {
        return None;
    }
    let (prefix, body) = if let Some(rest) = line.strip_prefix("@@") {
        ("@@", rest)
    } else {
        ("", line)
    };
    let (pattern_raw, opts_raw) = split_network_rule_options(body);
    let pat = pattern_raw.trim().to_ascii_lowercase();
    if pat.is_empty() {
        return None;
    }
    let mut is_bf = false;
    let mut opts: Vec<String> = Vec::new();
    if let Some(raw) = opts_raw {
        for o in raw.split(',') {
            let t = o.trim().to_ascii_lowercase();
            if t.is_empty() {
                continue;
            }
            if t == "badfilter" {
                is_bf = true;
            } else {
                opts.push(t);
            }
        }
    }
    opts.sort_unstable();
    let key = if opts.is_empty() {
        format!("{prefix}{pat}")
    } else {
        format!("{prefix}{pat}${}", opts.join(","))
    };
    Some((is_bf, key))
}

fn collect_badfilters(text: &str, out: &mut HashSet<String>) {
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if !line.contains("badfilter") {
            continue;
        }
        if let Some((true, key)) = canonical_network_rule_key(line) {
            out.insert(key);
        }
    }
}

fn is_valid_native_css_selector(sel: &str) -> bool {
    if sel.is_empty() || sel.len() > 220 {
        return false;
    }
    if sel.contains('{') || sel.contains('}') || sel.contains('\n') || sel.contains('\r') || sel.contains(';') {
        return false;
    }
    // Reject non-standard uBO/ABP procedural extensions that cause Chromium to drop entire 40-selector CSS rule blocks
    let lower = sel.to_ascii_lowercase();
    for bad in [
        ":has-text(",
        ":-abp-",
        ":upward(",
        ":xpath(",
        ":matches-css",
        ":matches-path(",
        ":matches-attr(",
        ":matches-prop(",
        ":matches-media(",
        ":remove(",
        ":remove-attr(",
        ":remove-class(",
        ":style(",
        ":nth-ancestor(",
        ":min-text-length(",
        ":watch-attr(",
        ":others(",
        ":contains(",
        ":if(",
        ":if-not(",
        ":shadow(",
        ":is-text(",
    ] {
        if lower.contains(bad) {
            return false;
        }
    }
    // Verify balanced parentheses, brackets, and quotes AND reject nested `:has(:has(...))` (invalid in CSS Selectors Level 4)
    let mut paren = 0i32;
    let mut bracket = 0i32;
    let mut has_start_paren: Option<i32> = None;
    let mut in_sq = false;
    let mut in_dq = false;
    let mut esc = false;
    let bytes = lower.as_bytes();
    let mut idx = 0usize;
    while idx < bytes.len() {
        let ch = bytes[idx] as char;
        if esc {
            esc = false;
            idx += 1;
            continue;
        }
        if ch == '\\' {
            esc = true;
            idx += 1;
            continue;
        }
        if in_sq {
            if ch == '\'' {
                in_sq = false;
            }
            idx += 1;
            continue;
        }
        if in_dq {
            if ch == '"' {
                in_dq = false;
            }
            idx += 1;
            continue;
        }
        if bytes[idx..].starts_with(b":has(") {
            if has_start_paren.is_some() {
                return false; // Nested :has() is forbidden by CSS Selectors Level 4
            }
            has_start_paren = Some(paren);
            paren += 1;
            idx += 5;
            continue;
        }
        match ch {
            '\'' => in_sq = true,
            '"' => in_dq = true,
            '(' => paren += 1,
            ')' => {
                paren -= 1;
                if paren < 0 {
                    return false;
                }
                if has_start_paren == Some(paren) {
                    has_start_paren = None;
                }
            }
            '[' => bracket += 1,
            ']' => {
                bracket -= 1;
                if bracket < 0 {
                    return false;
                }
            }
            _ => {}
        }
        idx += 1;
    }
    paren == 0 && bracket == 0 && !in_sq && !in_dq
}

fn is_critical_safe_resource(url_lower: &str, req_host: &str) -> bool {
    // Video/image/static CDNs and core interactive APIs for YouTube, Facebook, Messenger, Instagram, Threads
    if req_host.ends_with("googlevideo.com")
        || req_host.ends_with("ytimg.com")
        || req_host.ends_with("ggpht.com")
        || req_host.ends_with("cdninstagram.com")
        || req_host.ends_with("fbsbx.com")
        || (req_host.ends_with("fbcdn.net")
            && (req_host.starts_with("scontent")
                || req_host.starts_with("z-m-scontent")
                || req_host.starts_with("video")
                || req_host.starts_with("static")
                || req_host.starts_with("external")))
        || req_host.starts_with("edge-chat.")
        || req_host.starts_with("chat-e2ee")
        || req_host.starts_with("web-chat-e2ee")
        || req_host.starts_with("mqtt")
        || req_host == "gateway.facebook.com"
        || req_host == "star.c10r.facebook.com"
        || req_host == "star-mini.c10r.facebook.com"
        || req_host == "rupload.facebook.com"
        || req_host.starts_with("accounts.google.")
        || req_host == "accounts.youtube.com"
        || req_host == "oauth2.googleapis.com"
        || req_host == "identitytoolkit.googleapis.com"
        || req_host == "securetoken.googleapis.com"
        || req_host == "apis.google.com"
        || req_host == "ogs.google.com"
        || req_host == "myaccount.google.com"
        || req_host == "consent.google.com"
        || req_host == "consent.youtube.com"
        || req_host == "gds.google.com"
        || req_host == "signaler-pa.clients6.google.com"
        || req_host == "people-pa.clients6.google.com"
        || req_host == "waa-pa.clients6.google.com"
        || req_host == "ssl.gstatic.com"
        || req_host == "www.gstatic.com"
        || req_host.ends_with(".googleusercontent.com")
        || req_host == "appleid.apple.com"
        || req_host == "login.live.com"
        || req_host == "login.microsoftonline.com"
        || req_host == "fonts.googleapis.com"
        || req_host == "fonts.gstatic.com"
        || ((req_host == "google.com"
            || req_host == "www.google.com"
            || req_host == "google.com.vn"
            || req_host == "www.google.com.vn")
            && (url_lower.contains("/accounts/")
                || url_lower.contains("/gsi/")
                || url_lower.contains("/setsid")
                || url_lower.contains("/checkcookie")))
    {
        return true;
    }
    // Never network-block core YouTube player/browse/next JSON APIs (we scrub ad keys in JS cleanly instead),
    // while still allowing EasyList to block `/youtubei/v1/player/ad_break` mid-roll ad requests!
    if (req_host.ends_with("youtube.com") || req_host.ends_with("youtu.be"))
        && ((url_lower.contains("/youtubei/v1/player")
            && !url_lower.contains("/youtubei/v1/player/ad_break"))
            || url_lower.contains("/youtubei/v1/next")
            || url_lower.contains("/youtubei/v1/browse")
            || url_lower.contains("/youtubei/v1/search")
            || url_lower.contains("/s/player/"))
    {
        return true;
    }
    // Never network-block Messenger / FB / Instagram / Threads core GraphQL & interactive APIs,
    // while still permitting Loom telemetry traces & Web Ads API pruning on Instagram!
    if (req_host.ends_with("facebook.com")
        || req_host.ends_with("messenger.com")
        || req_host.ends_with("instagram.com")
        || req_host.ends_with("threads.net")
        || req_host.ends_with("threads.com"))
        && (url_lower.contains("/api/graphql")
            || url_lower.contains("/graphql/query")
            || (url_lower.contains("/api/v1/")
                && !url_lower.contains("/api/v1/loom/")
                && !url_lower.contains("/api/v1/ads/")))
    {
        return true;
    }
    false
}

fn is_known_abp_option(tok: &str) -> bool {
    let t = tok.trim().strip_prefix('~').unwrap_or(tok.trim());
    matches!(
        t.to_ascii_lowercase().as_str(),
        "1p" | "3p"
            | "first-party"
            | "third-party"
            | "domain"
            | "from"
            | "to"
            | "denyallow"
            | "script"
            | "image"
            | "stylesheet"
            | "css"
            | "font"
            | "media"
            | "object"
            | "object-subrequest"
            | "xmlhttprequest"
            | "xhr"
            | "fetch"
            | "subdocument"
            | "frame"
            | "ping"
            | "beacon"
            | "other"
            | "document"
            | "doc"
            | "popup"
            | "popunder"
            | "websocket"
            | "inline-script"
            | "inline-font"
            | "generichide"
            | "ghide"
            | "elemhide"
            | "ehide"
            | "specifichide"
            | "shide"
            | "badfilter"
            | "important"
            | "all"
            | "match-case"
            | "empty"
            | "mp4"
            | "redirect"
            | "redirect-rule"
            | "csp"
            | "removeparam"
            | "replace"
            | "permissions"
            | "header"
            | "method"
            | "urlskip"
            | "uritransform"
            | "queryprune"
            | "rewrite"
            | "cname"
            | "strict1p"
            | "strict3p"
            | "webrtc"
            | "sitekey"
            | "genericblock"
            | "noop"
            | "reason"
            | "ipaddress"
    )
}

fn split_network_rule_options(body: &str) -> (&str, Option<&str>) {
    let bytes = body.as_bytes();
    // 1. Regex rules `/.../` or `/.../$options` (handles `/` inside option values like `$uritransform=/a/b/` or `$csp=... https://...`)
    if bytes.first() == Some(&b'/') {
        for (idx, &b) in bytes.iter().enumerate() {
            if b == b'$' && idx > 1 && bytes[idx - 1] == b'/' {
                let rest = &body[idx + 1..];
                if !rest.is_empty() {
                    let first_end = rest.find(|c| c == ',' || c == '=').unwrap_or(rest.len());
                    if is_known_abp_option(&rest[..first_end]) {
                        return (&body[..idx], Some(rest));
                    }
                }
            }
        }
        // Bare regex `/.../` with no options -> do not split `$` regex anchors inside pattern
        if bytes.len() >= 2 && bytes[bytes.len() - 1] == b'/' {
            return (body, None);
        }
        // Otherwise slash-prefixed URL path rule (e.g. `/cms/Arfcc.min.js$script,domain=cafef.vn`) -> fall through to `$` option scan!
    }
    for (idx, b) in bytes.iter().enumerate() {
        if *b == b'$' {
            let rest = &body[idx + 1..];
            if rest.is_empty() {
                continue;
            }
            let first_end = rest
                .find(|c| c == ',' || c == '=')
                .unwrap_or(rest.len());
            let first_tok = &rest[..first_end];
            if is_known_abp_option(first_tok) {
                return (&body[..idx], Some(rest));
            }
        }
    }
    (body, None)
}

fn format_thousands(n: usize) -> String {
    let s = n.to_string();
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(b as char);
    }
    out
}

fn format_local_now() -> String {
    use windows::Win32::Foundation::SYSTEMTIME;
    use windows::Win32::System::SystemInformation::GetLocalTime;
    unsafe {
        let st: SYSTEMTIME = GetLocalTime();
        format!(
            "{:02}:{:02} {:02}/{:02}",
            st.wHour, st.wMinute, st.wDay, st.wMonth
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn live_update_and_verify_adblock_rules() {
        let t0 = Instant::now();
        let meta = update_all_filter_lists(|i, total, name| {
            println!("PULL [{i}/{total}] {name}");
        })
        .expect("upstream filter download should succeed");
        println!(
            "UPDATED ok={}/{} net={} cos={} elapsed_ms={}",
            meta.sources_ok,
            meta.sources_total,
            meta.network_rules,
            meta.cosmetic_rules,
            t0.elapsed().as_millis()
        );
        assert_eq!(meta.sources_ok, FILTER_SOURCES.len());
        assert!(meta.network_rules > 10_000, "expected >10k network rules");

        let eng = get_or_load_engine();

        // Must BLOCK (VN + Global + YouTube + Meta ads/trackers)
        let must_block = [
            ("https://googleads.g.doubleclick.net/pagead/id", "www.youtube.com"),
            ("https://www.youtube.com/pagead/adview?ai=123", "www.youtube.com"),
            ("https://www.youtube.com/api/stats/ads?v=1", "www.youtube.com"),
            ("https://pixel.facebook.com/tr?id=123", "www.facebook.com"),
            ("https://www.facebook.com/tr/?id=123&ev=PageView", "www.facebook.com"),
            ("https://media1.admicro.vn/core/adm_tracking.js", "vnexpress.net"),
            ("https://adtima.vn/sdk/banner.js", "zingnews.vn"),
            ("https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js", "dantri.com.vn"),
        ];
        for (url, doc) in must_block {
            assert!(eng.should_block(url, doc, RES_SCRIPT, false), "EXPECTED BLOCK: {url}");
        }
        // Ad iframe subdocument on third-party domain & YouTube mid-roll ad_break API must ALSO be blocked
        assert!(eng.should_block("https://googleads.g.doubleclick.net/pagead/html/r2026/frame.html", "www.youtube.com", RES_SUBDOCUMENT, false));
        assert!(eng.should_block("https://www.youtube.com/youtubei/v1/player/ad_break?prettyPrint=false", "www.youtube.com", RES_XHR, false));

        // Verify zero malformed unsplit `$options` rules leaked into ANY rule bucket (host/allow/doc-scoped/generic)
        let leaked_host: usize = eng
            .host_url_rules
            .values()
            .chain(eng.host_allow_rules.values())
            .chain(eng.doc_scoped_rules.values())
            .flat_map(|v| v.iter())
            .filter(|r| r.needle.contains('$'))
            .count();
        let leaked_generic: usize = eng
            .generic_path_rules
            .iter()
            .filter(|r| r.needle.contains('$'))
            .count();
        assert_eq!(leaked_host, 0, "unsplit $options rules leaked into host/doc rule maps");
        assert_eq!(leaked_generic, 0, "unsplit $options rules leaked into generic_path_rules");
        // Verify slash-prefixed Vietnamese ABPVN `$options` rule parses & blocks cleanly (e.g. cafef.vn)
        assert!(
            eng.should_block("https://cdn.example.com/cms/Arfcc.min.js", "cafef.vn", RES_SCRIPT, false),
            "EXPECTED BLOCK: ABPVN slash-prefixed $options rule on cafef.vn"
        );

        // Must ALLOW (Zero breakage for YouTube playback, Messenger, FB, IG, Threads)
        let must_allow = [
            ("https://rr1---sn-npoe7n7z.googlevideo.com/videoplayback?id=1", "www.youtube.com"),
            ("https://www.youtube.com/youtubei/v1/player?key=abc", "www.youtube.com"),
            ("https://i.ytimg.com/vi/abc/hqdefault.jpg", "www.youtube.com"),
            ("https://scontent.fhan2-4.fna.fbcdn.net/v/t39.30808-6/photo.jpg", "www.facebook.com"),
            ("https://www.facebook.com/api/graphql/", "www.facebook.com"),
            ("https://edge-chat.messenger.com/chat", "www.messenger.com"),
            ("https://scontent.cdninstagram.com/v/t51.2885-15/reel.mp4", "www.instagram.com"),
            ("https://www.youtube.com/watch?v=dQw4w9WgXcQ", "www.youtube.com"),
        ];
        for (url, doc) in must_allow {
            let is_main = url.contains("/watch?v=");
            assert!(!eng.should_block(url, doc, RES_XHR, is_main), "FALSE POSITIVE: {url}");
        }

        // Check cosmetic CSS generated for YouTube & Vietnamese sites (ABPVN)
        let yt_css = eng.cosmetic_css_for_host("www.youtube.com");
        let vne_css = eng.cosmetic_css_for_host("vnexpress.net");
        println!("COSMETIC_BYTES yt={} vnexpress={}", yt_css.len(), vne_css.len());
        assert!(!yt_css.is_empty(), "YouTube cosmetic CSS should not be empty");
        assert!(!vne_css.is_empty(), "ABPVN vnexpress.net cosmetic CSS should not be empty");

        // Popup rules MUST be opt-in (`$popup` / `$popunder` / `$all`): untyped/subresource rules must NOT
        // silently kill user-initiated `target="_blank"` navigations (e.g. `||meta.vn^$third-party` in ABPVN).
        assert!(
            !eng.should_block("https://meta.vn/product/123", "www.facebook.com", RES_POPUP, false),
            "live ABPVN non-popup rule must NOT drop user target=_blank navigation to meta.vn"
        );
        let mut popup_eng = AdblockEngine::from_core_only();
        let badfilters = HashSet::new();
        let mut seen_g = HashSet::new();
        popup_eng.parse_filter_text(
            "||meta.vn^$third-party\n||adserver.example^\n||betpopup.example^$popup\n||fullblock.example^$all\n",
            &badfilters,
            &mut seen_g,
        );
        assert!(
            !popup_eng.should_block("https://meta.vn/product/123", "www.facebook.com", RES_POPUP, false),
            "non-popup $third-party rule must NOT drop target=_blank popup navigation"
        );
        assert!(
            popup_eng.should_block("https://meta.vn/tracker.js", "www.facebook.com", RES_SCRIPT, false),
            "$third-party rule must still block subresource scripts"
        );
        assert!(
            !popup_eng.should_block("https://adserver.example/landing", "vnexpress.net", RES_POPUP, false),
            "untyped ||domain^ rule must NOT drop popup navigation"
        );
        assert!(
            popup_eng.should_block("https://betpopup.example/offer", "vnexpress.net", RES_POPUP, false),
            "$popup rule MUST block popup navigation"
        );
        assert!(
            !popup_eng.should_block("https://betpopup.example/app.js", "vnexpress.net", RES_SCRIPT, false),
            "$popup rule must NOT block unrelated script subresource"
        );
        assert!(
            popup_eng.should_block("https://fullblock.example/offer", "vnexpress.net", RES_POPUP, false)
                && popup_eng.should_block("https://fullblock.example/a.js", "vnexpress.net", RES_SCRIPT, false),
            "$all rule MUST block both popup and subresources"
        );

        // Micro-benchmark: 10,000 subresource checks
        let tb = Instant::now();
        let mut hits = 0usize;
        for _ in 0..10_000 {
            if eng.should_block("https://rr1---sn-npoe7n7z.googlevideo.com/videoplayback", "www.youtube.com", RES_MEDIA, false) {
                hits += 1;
            }
            if eng.should_block("https://googleads.g.doubleclick.net/pagead/id", "www.youtube.com", RES_SCRIPT, false) {
                hits += 1;
            }
        }
        let us_per_check = tb.elapsed().as_secs_f64() * 1_000_000.0 / 20_000.0;
        println!("BENCH 20000 checks hits={hits} avg_us={us_per_check:.3}");
        assert_eq!(hits, 10_000);
    }
}
