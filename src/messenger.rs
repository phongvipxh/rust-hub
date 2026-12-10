use crate::adblock;

fn split_http_host_and_path(trimmed_lower: &str) -> Option<(&str, &str)> {
    let rest = trimmed_lower
        .strip_prefix("https://")
        .or_else(|| trimmed_lower.strip_prefix("http://"))?;
    if rest.is_empty() {
        return None;
    }
    let host = adblock::extract_host(trimmed_lower);
    if host.is_empty() {
        return None;
    }
    let auth_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let after_auth = &rest[auth_end..];
    let path = if after_auth.starts_with('/') {
        let path_end = after_auth.find(['?', '#']).unwrap_or(after_auth.len());
        &after_auth[..path_end]
    } else {
        ""
    };
    Some((host, path))
}

fn is_messenger_app_host_and_path(host: &str, path: &str) -> bool {
    matches!(host, "messenger.com" | "www.messenger.com" | "m.messenger.com")
        && path != "/l.php"
        && !path.starts_with("/l.php/")
}

/// Returns `true` iff `url` targets Messenger (`messenger.com` or `facebook.com/messages*`).
/// Strictly excludes Meta outbound link shims (`l.messenger.com`, `/l.php`), general Facebook feed URLs
/// (`facebook.com`, `/watch`, `/reels`, etc.), and RFC 3986 userinfo / query-string spoofs.
pub fn is_messenger_url(url: &str) -> bool {
    let trimmed = url.trim().to_ascii_lowercase();
    let Some((host, path)) = split_http_host_and_path(&trimmed) else {
        return false;
    };
    if is_messenger_app_host_and_path(host, path) {
        return true;
    }
    if adblock::host_matches_domain(host, "facebook.com") {
        return path == "/messages" || path.starts_with("/messages/");
    }
    false
}

/// Returns `true` iff `url` is an in-app Messenger/call/auth route that should stay inside the
/// dedicated Messenger tab rather than opening in the external browser.
pub fn is_messenger_in_app_url(url: &str) -> bool {
    let trimmed = url.trim().to_ascii_lowercase();
    if !trimmed.starts_with("https://") && !trimmed.starts_with("http://") {
        return true;
    }
    let Some((host, path)) = split_http_host_and_path(&trimmed) else {
        return false;
    };
    if is_messenger_app_host_and_path(host, path) {
        return true;
    }
    if !adblock::host_matches_domain(host, "facebook.com") {
        return false;
    }
    matches!(
        path,
        "/messages" | "/messenger_media" | "/groupcall" | "/videocall" | "/call" | "/login" | "/login.php" | "/checkpoint" | "/two_step_verification"
    ) || path.starts_with("/messages/")
        || path.starts_with("/messenger_media/")
        || path.starts_with("/groupcall/")
        || path.starts_with("/videocall/")
        || path.starts_with("/call/")
        || path.starts_with("/login/")
        || path.starts_with("/checkpoint/")
        || path.starts_with("/two_step_verification/")
}

/// Minimal document-start helper for Shared WebView2 Messenger tabs:
/// Zero polling timers, zero MutationObservers, zero Meta module hooks, zero background chat pre-warming.
/// Keeps only clean slim scrollbars for an uncluttered window.
pub fn build_messenger_script() -> &'static str {
    MESSENGER_LIGHT_SCRIPT
}

const MESSENGER_LIGHT_SCRIPT: &str = r####"(function(){
  if (window.__RH_MESSENGER_LIGHT_BOOT || window !== window.top) return;
  var host = (location.hostname || '').toLowerCase();
  var isFb = host === 'facebook.com' || host.endsWith('.facebook.com');
  var isMsgr = host === 'messenger.com' || host.endsWith('.messenger.com');
  if (!isFb && !isMsgr) return;
  window.__RH_MESSENGER_LIGHT_BOOT = true;
  var injectCss = function(){
    if (document.getElementById('rh-msgr-light-css')) return;
    var st = document.createElement('style');
    st.id = 'rh-msgr-light-css';
    st.textContent = '::-webkit-scrollbar{width:6px;height:6px}::-webkit-scrollbar-thumb{background:rgba(130,130,145,.32);border-radius:999px}::-webkit-scrollbar-track{background:transparent}';
    (document.head || document.documentElement).appendChild(st);
  };
  if (document.head || document.documentElement) injectCss();
  else document.addEventListener('DOMContentLoaded', injectCss, { once: true });
})();"####;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_messenger_urls_without_affecting_facebook_feed() {
        assert!(is_messenger_url("https://www.facebook.com/messages/"));
        assert!(is_messenger_url("https://www.facebook.com/messages"));
        assert!(is_messenger_url("https://www.facebook.com/messages/t/123456"));
        assert!(is_messenger_url("https://www.messenger.com"));
        assert!(is_messenger_url("https://messenger.com/t/987654"));
        assert!(is_messenger_url("https://m.messenger.com/t/123"));
        assert!(!is_messenger_url("https://l.messenger.com/l.php?u=https%3A%2F%2Fwww.youtube.com%2Fwatch%3Fv%3D1"));
        assert!(!is_messenger_url("https://www.messenger.com/l.php?u=https%3A%2F%2Fexample.com"));
        assert!(!is_messenger_url("https://www.facebook.com"));
        assert!(!is_messenger_url("https://www.facebook.com/"));
        assert!(!is_messenger_url("https://www.facebook.com/reels/123"));
        assert!(!is_messenger_url("https://www.youtube.com"));
        assert!(!is_messenger_url("https://messenger.com:x@evil.com/"));
        assert!(!is_messenger_url("https://facebook.com:x@evil.com/messages/"));
        assert!(!is_messenger_url("https://www.facebook.com?x=/messages/"));
    }

    #[test]
    fn classifies_in_app_vs_external_messenger_links() {
        assert!(is_messenger_in_app_url("https://www.facebook.com/messages/t/123"));
        assert!(is_messenger_in_app_url("https://www.facebook.com/messenger_media/?thread_id=1"));
        assert!(is_messenger_in_app_url("https://www.facebook.com/groupcall/ROOM:123"));
        assert!(is_messenger_in_app_url("https://www.messenger.com/t/42"));
        assert!(!is_messenger_in_app_url("https://l.messenger.com/l.php?u=https%3A%2F%2Fwww.youtube.com%2Fwatch%3Fv%3D1"));
        assert!(!is_messenger_in_app_url("https://www.messenger.com/l.php?u=https%3A%2F%2Fexample.com"));
        assert!(!is_messenger_in_app_url("https://www.facebook.com/reel/999"));
        assert!(!is_messenger_in_app_url("https://www.facebook.com/zuck/posts/123"));
        assert!(!is_messenger_in_app_url("https://www.youtube.com/watch?v=dQw4w9WgXcQ"));
        assert!(!is_messenger_in_app_url("https://messenger.com:x@evil.com/"));
        assert!(!is_messenger_in_app_url("https://www.facebook.com?x=/messages/"));
    }

    #[test]
    fn messenger_script_is_minimal_without_heavy_hooks() {
        let js = build_messenger_script();
        assert!(js.len() < 2048, "script bloated: {} bytes", js.len());
        assert!(!js.contains("MWThreadList"));
        assert!(!js.contains("createTreeWalker"));
        assert!(!js.contains("MessagePort"));
        assert!(!js.contains("setInterval"));
        assert!(!js.contains("MutationObserver"));
    }
}
