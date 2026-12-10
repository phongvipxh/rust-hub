use crate::adblock;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessengerOptions {
    pub desktop_layout: bool,
    pub pinned_chats: bool,
    pub block_typing: bool,
    pub hide_avatars: bool,
    pub redact_mode: bool,
    pub spellcheck: bool,
    pub app_language: String,
}

impl Default for MessengerOptions {
    fn default() -> Self {
        Self {
            desktop_layout: true,
            pinned_chats: true,
            block_typing: false,
            hide_avatars: false,
            redact_mode: false,
            spellcheck: false,
            app_language: "vi-VN".to_string(),
        }
    }
}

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
/// (`facebook.com`, `/watch`, `/reels`, etc.), and RFC 3986 userinfo / query-string spoofs so Messenger
/// Desktop Mode NEVER applies to untrusted or outbound sites.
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

fn lang_short(app_lang: &str) -> &'static str {
    if app_lang.trim().to_ascii_lowercase().starts_with("en") {
        "en"
    } else {
        "vi"
    }
}

/// Generates a lightweight live-update JS snippet for pushing Messenger option changes
/// immediately into an already-open Messenger WebView2 tab with ZERO page reload.
pub fn build_live_update_js(opt: &MessengerOptions) -> String {
    format!(
        "if(window.__rhMessengerApply){{window.__rhMessengerApply({{desktopLayout:{},pinnedChats:{},blockTyping:{},hideAvatars:{},redactMode:{},spellCheck:{},lang:{:?}}});}}",
        opt.desktop_layout,
        opt.pinned_chats,
        opt.block_typing,
        opt.hide_avatars,
        opt.redact_mode,
        opt.spellcheck,
        lang_short(&opt.app_language),
    )
}

/// Builds the full event-driven Messenger Desktop Mode document-start script for dedicated
/// Shared WebView2 Messenger tabs. Engineered lighter than standalone fMess:
/// - Zero duplicate WebView2 engine (shares 100% cookies & engine with Facebook/YouTube)
/// - Event-driven route/pane/unread/avatar observers (0 continuous 1s polling timers!)
/// - Full fMess desktop UX: edge-to-edge layout, rich notifications (useMWLSChatPopperUpper +
///   MWDesktopNotifications + chat-row fallback), Web Audio SoundPlayer isolation (never hijacks
///   SMTC or Auto-Mute), mobile-synced + local Pinned Chats, auto-focus composer, double-click
///   empty space to Reply, right-click thread/message menus, resizable panes, photo viewer
///   zoom & pan, slim overlay scrollbars, Ctrl+K/Ctrl+N/Ctrl+Shift+[/] shortcuts, Vietnamese
///   spellcheck off by default, external FB link isolation, live Privacy controls (block typing,
///   hide avatars, redact mode), top-6 chat LightSpeed pre-warming, and auto-recovery.
pub fn build_messenger_script(opt: &MessengerOptions) -> String {
    let init_cfg = format!(
        "{{desktopLayout:{},pinnedChats:{},blockTyping:{},hideAvatars:{},redactMode:{},spellCheck:{},lang:{:?}}}",
        opt.desktop_layout,
        opt.pinned_chats,
        opt.block_typing,
        opt.hide_avatars,
        opt.redact_mode,
        opt.spellcheck,
        lang_short(&opt.app_language),
    );
    let mut out = String::with_capacity(MESSENGER_SCRIPT_TEMPLATE.len() + 256);
    out.push_str("(function(){window.__RH_MESSENGER_CFG=");
    out.push_str(&init_cfg);
    out.push_str(";\n");
    out.push_str(MESSENGER_SCRIPT_TEMPLATE);
    out.push_str("\n})();");
    out
}

const MESSENGER_SCRIPT_TEMPLATE: &str = r####"
  var cfg = window.__RH_MESSENGER_CFG || {};
  if (window.__RH_MESSENGER_BOOT) {
    if (window.__rhMessengerApply) window.__rhMessengerApply(cfg);
    return;
  }
  if (window !== window.top) return;
  var host = (location.hostname || '').toLowerCase();
  var isFb = host === 'facebook.com' || host.endsWith('.facebook.com');
  var isMsgr = host === 'messenger.com' || host.endsWith('.messenger.com');
  if (!isFb && !isMsgr) return;
  window.__RH_MESSENGER_BOOT = true;

  var isPopup = Boolean(window.opener);
  var opt = {
    desktopLayout: cfg.desktopLayout !== false,
    pinnedChats: cfg.pinnedChats !== false,
    blockTyping: Boolean(cfg.blockTyping),
    hideAvatars: Boolean(cfg.hideAvatars),
    redactMode: Boolean(cfg.redactMode),
    spellCheck: Boolean(cfg.spellCheck),
    lang: cfg.lang === 'en' ? 'en' : 'vi',
  };
  var say = function (en, vi) { return opt.lang === 'en' ? en : vi; };
  var postToHub = function (payload) {
    try {
      if (window.chrome && window.chrome.webview && window.chrome.webview.postMessage) {
        window.chrome.webview.postMessage(payload);
      }
    } catch {}
  };
  var withRoot = function (fn) {
    if (document.documentElement) return fn(document.documentElement);
    var obs = new MutationObserver(function () {
      if (!document.documentElement) return;
      obs.disconnect();
      fn(document.documentElement);
    });
    obs.observe(document, { childList: true });
  };
  var onChatsPage = function () {
    return isMsgr || /^\/(messages|messenger_media)(\/|$)/.test(location.pathname);
  };

  // --- Helpers for Meta LightSpeed / Bootloader modules ---
  var loadModules = function (names) {
    return new Promise(function (resolve, reject) {
      var timer = setTimeout(function () { reject(new Error('timeout')); }, 10000);
      try {
        window.require('Bootloader').loadModules(names, function () {
          clearTimeout(timer);
          resolve();
        }, 'rusthub');
      } catch (e) {
        clearTimeout(timer);
        reject(e);
      }
    });
  };
  var moduleFunction = function (m) { return typeof m === 'function' ? m : (m && m.default); };
  var int64 = function (v) {
    return Array.isArray(v) ? (BigInt(v[0]) << 32n) + BigInt(v[1] >>> 0) : BigInt(v ?? 0);
  };
  var int64Key = function (id) {
    var b = BigInt(id);
    return [Number(b >> 32n), Number(b & 0xffffffffn)];
  };
  var currentUserId = function () {
    try { return window.require('CurrentUserInitialData').USER_ID || null; } catch { return null; }
  };
  var serverNow = function () {
    try { return window.require('ServerTime').getMillis(); } catch { return Date.now(); }
  };
  var LATE_MS = 2 * 60 * 1000;

  // --- 1. Meta __d Loader Interception (Notifications, SoundPlayer, Error Recovery, Pinned Chats) ---
  var soundPlayerCalls = 0;
  var pageMessages = new Map();
  var pageNotifiedUpTo = new Map();
  var wrapPinnedThreadListFactory = function (factory) { return factory; };
  var scheduleRecover = function () {};

  async function isOldNews(db, message) {
    try {
      var sent = int64(message && message.timestampMs);
      if (sent && serverNow() - Number(sent) > LATE_MS) return true;
      var ReQL = window.require('ReQL');
      var chat = await ReQL.firstAsync(ReQL.fromTableAscending(db.tables.threads).getKeyRange(message.threadKey));
      return Boolean(chat && sent) && int64(chat.lastReadWatermarkTimestampMs) >= sent;
    } catch {
      return false;
    }
  }

  var MODULE_PATCHES = {
    SoundPlayer: function (exports) {
      var play = exports.play;
      if (typeof play !== 'function') return false;
      exports.play = function () {
        soundPlayerCalls += 1;
        try {
          return play.apply(this, arguments);
        } finally {
          soundPlayerCalls -= 1;
        }
      };
      return true;
    },
    getMWErrorDefinition: function (exports) {
      var define = exports.default;
      if (typeof define !== 'function') return false;
      exports.default = function (error) {
        var def = define.apply(this, arguments);
        try {
          if (def && def.action) scheduleRecover('chats error');
        } catch {}
        return def;
      };
      return true;
    },
    useHideNotificationsToasts: function (exports) {
      if (typeof exports.default !== 'function') return false;
      var orig = exports.default;
      exports.default = function () {
        return onChatsPage() ? true : orig.apply(this, arguments);
      };
      return true;
    },
    MWDesktopNotifications: function (exports) {
      var trigger = exports.triggerLocalNotification;
      if (typeof trigger !== 'function') return false;
      exports.triggerLocalNotification = function (db, message) {
        var self = this;
        var args = arguments;
        var notify = function () {
          try {
            pageMessages.set(String(message && message.messageId), {
              thread: String(int64(message.threadKey)),
              sent: Number(int64(message.timestampMs)),
            });
            if (pageMessages.size > 60) pageMessages.delete(pageMessages.keys().next().value);
          } catch {}
          return trigger.apply(self, args);
        };
        return isOldNews(db, message).then(function (old) { return old ? undefined : notify(); }, notify);
      };
      return true;
    },
  };

  // Enables full native Messenger desktop notifications (sender, body, avatar, click-to-open-chat)
  // whenever the tab is hidden OR the window lacks focus — identical to fMess without slowing down VisibilityAPI!
  var FACTORY_REWRITES = {
    useMWLSChatPopperUpper: [
      [/(\w+)\("VisibilityAPI"\)\.isVisibilityHidden\(\)===!0/, '($1("VisibilityAPI").isVisibilityHidden()===!0||!document.hasFocus())'],
      [/\w+\("isMessengerPWA"\)\(\)&&\w+\("justknobx"\)\._\("1465"\)/, '!0'],
    ],
  };
  var rewrittenFactories = {};
  var rewriteFactory = function (name, factory) {
    try {
      var source = factory.toString();
      var rules = FACTORY_REWRITES[name];
      for (var i = 0; i < rules.length; i++) {
        var m = source.match(new RegExp(rules[i][0].source, 'g'));
        if (!m || m.length !== 1) return;
        source = source.replace(rules[i][0], rules[i][1]);
      }
      var key = 'rh_msgr_' + name;
      var script = document.createElement('script');
      var blobUrl = URL.createObjectURL(new Blob(['window[' + JSON.stringify(key) + ']=(' + source + ');'], { type: 'text/javascript' }));
      script.src = blobUrl;
      var cleanup = function () {
        URL.revokeObjectURL(blobUrl);
        script.remove();
      };
      script.onload = function () {
        if (typeof window[key] === 'function') rewrittenFactories[name] = window[key];
        delete window[key];
        cleanup();
      };
      script.onerror = cleanup;
      (document.head || document.documentElement).appendChild(script);
    } catch {}
  };

  try {
    var defineModule;
    Object.defineProperty(window, '__d', {
      configurable: true,
      get: function () { return defineModule; },
      set: function (loaderDefine) {
        defineModule = function (name, deps, factory) {
          var args = Array.prototype.slice.call(arguments);
          if (typeof factory === 'function') {
            if (Object.prototype.hasOwnProperty.call(FACTORY_REWRITES, name)) {
              var origF = factory;
              rewriteFactory(name, origF);
              args[2] = function () {
                return (rewrittenFactories[name] || origF).apply(this, arguments);
              };
              try { Object.defineProperty(args[2], 'length', { value: origF.length }); } catch {}
            } else if (name === 'MWThreadList.react' && opt.pinnedChats && !isPopup) {
              args[2] = wrapPinnedThreadListFactory(factory);
            } else if (Object.prototype.hasOwnProperty.call(MODULE_PATCHES, name)) {
              var patch = MODULE_PATCHES[name];
              var origP = factory;
              args[2] = function () {
                var res = origP.apply(this, arguments);
                for (var k = 0; k < arguments.length; k++) {
                  var a = arguments[k];
                  if (a && typeof a === 'object' && a !== window && patch(a)) break;
                }
                return res;
              };
              try { Object.defineProperty(args[2], 'length', { value: origP.length }); } catch {}
            }
          }
          return loaderDefine.apply(this, args);
        };
      },
    });
  } catch {}

  // --- 2. Web Audio Chime Isolation (SoundPlayer -> AudioContext) ---
  // Plays short Messenger "ding" sounds via suspended-when-idle AudioContext so they NEVER hijack
  // Windows SMTC Media Controls or trigger RustHub's AutoMuteOtherAudio on YT Music / Spotifast!
  var nativePlay = HTMLMediaElement.prototype.play;
  var nativePause = HTMLMediaElement.prototype.pause;
  var soundCtx = null;
  var soundsPlaying = 0;
  var soundBuffers = new Map();
  var soundSources = new WeakMap();
  var soundPauses = new WeakMap();
  var pausesOf = function (el) { return soundPauses.get(el) || 0; };

  var playSoundWebAudio = async function (el) {
    var pauses = pausesOf(el);
    var src = el.currentSrc || el.src;
    var AC = window.AudioContext || window.webkitAudioContext;
    if (!AC) throw new Error('no AudioContext');
    if (!soundCtx) soundCtx = new AC();
    var bufP = soundBuffers.get(src);
    if (!bufP) {
      bufP = fetch(src)
        .then(function (r) { return r.ok ? r.arrayBuffer() : Promise.reject(new Error('http')); })
        .then(function (ab) { return soundCtx.decodeAudioData(ab); });
      soundBuffers.set(src, bufP);
      if (soundBuffers.size > 16) soundBuffers.delete(soundBuffers.keys().next().value);
      bufP.catch(function () { soundBuffers.delete(src); });
    }
    var awake = Promise.race([soundCtx.resume(), new Promise(function (res) { setTimeout(res, 800); })]);
    var resArr = await Promise.all([bufP, awake]);
    var data = resArr[0];
    if (pausesOf(el) !== pauses) return;
    if (soundCtx.state !== 'running') throw new Error('suspended');
    var source = soundCtx.createBufferSource();
    var gain = soundCtx.createGain();
    source.buffer = data;
    gain.gain.value = el.muted ? 0 : el.volume;
    source.connect(gain).connect(soundCtx.destination);
    var set = soundSources.get(el);
    if (!set) { set = new Set(); soundSources.set(el, set); }
    set.add(source);
    soundsPlaying += 1;
    source.onended = function () {
      set.delete(source);
      if (--soundsPlaying <= 0) {
        soundsPlaying = 0;
        soundCtx.suspend().catch(function () {});
      }
    };
    source.start();
  };

  HTMLMediaElement.prototype.play = function () {
    var isSound = soundPlayerCalls > 0 && this instanceof HTMLAudioElement && this.src && !this.loop && !this.srcObject;
    if (!isSound) return nativePlay.apply(this, arguments);
    var self = this;
    var args = arguments;
    var pauses = pausesOf(self);
    return playSoundWebAudio(self).catch(function () {
      return pausesOf(self) === pauses ? nativePlay.apply(self, args) : undefined;
    });
  };
  HTMLMediaElement.prototype.pause = function () {
    if (this instanceof HTMLAudioElement) {
      soundPauses.set(this, pausesOf(this) + 1);
      var set = soundSources.get(this);
      if (set) {
        set.forEach(function (src) { try { src.stop(); } catch {} });
      }
    }
    return nativePause.apply(this, arguments);
  };

  // --- 3. Privacy: Block Typing Indicator (/ws/lightspeed binary frame editor + E2EE MessagePort) ---
  var parseJsonSafe = function (text) { try { return JSON.parse(text); } catch { return null; } };
  var editJson = function (text, edit) {
    var val = parseJsonSafe(text);
    if (!val || typeof val !== 'object' || JSON.stringify(val) !== text) return null;
    return edit(val) ? JSON.stringify(val) : null;
  };
  var editNested = function (obj, key, edit) {
    var val = obj && obj[key];
    if (val && typeof val === 'object') return edit(val);
    var edited = typeof val === 'string' ? editJson(val, edit) : null;
    if (edited === null) return false;
    obj[key] = edited;
    return true;
  };
  var editTypingRequest = function (req) {
    if (req.type === 4 && opt.blockTyping) {
      return editNested(req, 'payload', function (upd) {
        return upd.label === '3' && editNested(upd, 'payload', function (typing) {
          if (!typing.is_typing) return false;
          typing.is_typing = 0;
          return true;
        });
      });
    }
    return false;
  };
  var td = new TextDecoder();
  var te = new TextEncoder();
  var editLightspeedFrame = function (bytes) {
    var parts = [];
    var edited = false;
    for (var pos = 0; pos < bytes.length;) {
      if (bytes[pos] === 0x0e) {
        parts.push(bytes.subarray(pos, pos + 3));
        pos += 3;
        continue;
      }
      if (pos + 6 > bytes.length) return null;
      var end = pos + 6 + (bytes[pos + 3] | (bytes[pos + 4] << 8) | (bytes[pos + 5] << 16));
      if (end > bytes.length) return null;
      var part = bytes.subarray(pos, end);
      if (bytes[pos] === 0x0d && end > pos + 8) {
        var json = td.decode(bytes.subarray(pos + 8, end));
        var req = editJson(json, editTypingRequest);
        if (req) {
          var enc = te.encode(req);
          var len = enc.length + 2;
          part = new Uint8Array(8 + enc.length);
          part.set(bytes.subarray(pos, pos + 3));
          part.set([len & 0xff, (len >> 8) & 0xff, len >> 16], 3);
          part.set(bytes.subarray(pos + 6, pos + 8), 6);
          part.set(enc, 8);
          edited = true;
        }
      }
      parts.push(part);
      pos = end;
    }
    if (!edited) return null;
    var total = 0;
    for (var i = 0; i < parts.length; i++) total += parts[i].length;
    var out = new Uint8Array(total);
    var off = 0;
    for (var j = 0; j < parts.length; j++) { out.set(parts[j], off); off += parts[j].length; }
    return out;
  };

  // Track gateway WebSockets for lightweight auto-recovery AND edit lightspeed typing frames
  var trackedSockets = new Map();
  var NativeWebSocket = window.WebSocket;
  if (typeof NativeWebSocket === 'function') {
    var nativeWsSend = NativeWebSocket.prototype.send;
    NativeWebSocket.prototype.send = function (data) {
      var bytes = (!opt.blockTyping || String(this.url || '').indexOf('/ws/lightspeed') === -1)
        ? null
        : (data instanceof ArrayBuffer
            ? new Uint8Array(data)
            : (ArrayBuffer.isView(data) ? new Uint8Array(data.buffer, data.byteOffset, data.byteLength) : null));
      return nativeWsSend.call(this, (bytes && editLightspeedFrame(bytes)) || data);
    };
    window.WebSocket = new Proxy(NativeWebSocket, {
      construct: function (target, args, newTarget) {
        var ws = Reflect.construct(target, args, newTarget);
        try {
          var u = new URL(String(args[0] || ''), location.href);
          if (u.hostname.endsWith('facebook.com') && u.pathname.indexOf('/ws/') === 0) {
            var kind = u.pathname.slice(4);
            var info = { ws: ws, everOpened: false, closedAt: 0 };
            trackedSockets.set(kind, info);
            ws.addEventListener('open', function () { info.everOpened = true; info.closedAt = 0; });
            ws.addEventListener('close', function () { if (info.everOpened) info.closedAt = Date.now(); });
          }
        } catch {}
        return ws;
      },
    });
  }
  if (window.MessagePort && MessagePort.prototype.postMessage) {
    var nativePortPost = MessagePort.prototype.postMessage;
    MessagePort.prototype.postMessage = function (message) {
      if (opt.blockTyping && Array.isArray(message) && message.some(function (it) { return it && it.content && it.content.name === 'sendChatStateFromComposer'; })) {
        var edited = message.map(function (it) {
          if (it && it.content && it.content.name === 'sendChatStateFromComposer' && it.content.arg && it.content.arg.state !== 'idle') {
            return Object.assign({}, it, {
              content: Object.assign({}, it.content, { arg: Object.assign({}, it.content.arg, { state: 'idle' }) }),
            });
          }
          return it;
        });
        var rest = Array.prototype.slice.call(arguments, 1);
        return nativePortPost.apply(this, [edited].concat(rest));
      }
      return nativePortPost.apply(this, arguments);
    };
  }

  // --- 4. Privacy: Hide Avatars (Deterministic Initial SVGs) & Redact Mode (0 CSS cost when off) ---
  var UI_ATTR = 'data-rh-ui';
  var AVATARS_HIDDEN = 'data-rh-hide-avatars';
  var AVATAR_ATTR = 'data-rh-avatar';
  var AVATAR_PLACES = ':is([role="navigation"] [role="row"], [data-rh-ui="chat-header"], [role="log"], [data-rh-ui="details"])';
  var AVATAR_COLORS = ['#c4314b', '#e3008c', '#8764b8', '#4f6bed', '#0078d4', '#038387', '#498205', '#ca5010'];
  var avatarStyle = document.createElement('style');
  avatarStyle.id = '__rh_msgr_avatar_css';
  avatarStyle.textContent = 'html[' + AVATARS_HIDDEN + '] ' + AVATAR_PLACES + ' :is(img:not([src*="emoji.php"]), svg image):not([' + AVATAR_ATTR + ']){visibility:hidden!important;}';
  var initialSvgCache = new Map();
  var initialPicture = function (name) {
    var m = String(name || '').match(/[\p{L}\p{N}]/u);
    var letter = m ? m[0].toLocaleUpperCase() : '';
    var hash = 7;
    var chars = Array.from(String(name || ''));
    for (var i = 0; i < chars.length; i++) hash = ((hash * 31) + chars[i].codePointAt(0)) >>> 0;
    var color = letter ? AVATAR_COLORS[hash % AVATAR_COLORS.length] : '#bcc0c4';
    var key = letter + color;
    if (!initialSvgCache.has(key)) {
      var txt = letter
        ? '<text x="20" y="20" dy=".35em" text-anchor="middle" font-family="Segoe UI,system-ui,sans-serif" font-size="18" font-weight="600" fill="white">' + letter + '</text>'
        : '';
      var svg = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 40"><circle cx="20" cy="20" r="20" fill="' + color + '"/>' + txt + '</svg>';
      initialSvgCache.set(key, 'data:image/svg+xml,' + encodeURIComponent(svg));
    }
    return initialSvgCache.get(key);
  };
  var pictureName = function (pic) {
    var box = pic.getBoundingClientRect();
    if (!box.width || Math.abs(box.width - box.height) > 2 || box.width > 100) return box.width ? null : undefined;
    var row = pic.closest('[role="navigation"] [role="row"]');
    if (row) {
      if (pic.tagName === 'IMG') {
        var sp = row.querySelector('a[role="link"] span[dir="auto"]');
        return (sp && sp.textContent) || '';
      }
      var s = pic.closest('svg');
      return (s && s.getAttribute('aria-label')) || '';
    }
    var hdr = pic.closest('[data-rh-ui="chat-header"]');
    if (hdr) {
      var h = hdr.querySelector('h1, h2, h3');
      return (h && h.textContent) || '';
    }
    if (pic.closest('[role="log"]')) return box.width > 40 ? null : (box.width > 20 ? (pic.getAttribute('alt') || '') : '');
    var svgP = pic.closest('svg');
    return (svgP && svgP.getAttribute('aria-label')) || pic.getAttribute('alt') || '';
  };
  var coverPicture = function (pic) {
    var name = pictureName(pic);
    if (name === undefined) return;
    if (name === null) { pic.setAttribute(AVATAR_ATTR, 'none'); return; }
    var url = initialPicture(name);
    if (pic.tagName === 'IMG') {
      pic.style.setProperty('content', 'url("' + url + '")', 'important');
    } else {
      if (!pic.hasAttribute('data-rh-href')) {
        var hasHref = pic.hasAttribute('href');
        pic.setAttribute('data-rh-href-kind', hasHref ? 'href' : 'xlink');
        pic.setAttribute('data-rh-href', (hasHref ? pic.getAttribute('href') : (pic.getAttributeNS('http://www.w3.org/1999/xlink', 'href') || pic.getAttribute('xlink:href'))) || '');
      }
      pic.setAttribute('href', url);
    }
    pic.setAttribute(AVATAR_ATTR, 'initial');
  };
  var uncoverPicture = function (pic) {
    if (pic.tagName === 'IMG') {
      pic.style.removeProperty('content');
    } else if (pic.hasAttribute('data-rh-href')) {
      if (pic.getAttribute('data-rh-href-kind') === 'xlink') {
        pic.removeAttribute('href');
      } else {
        pic.setAttribute('href', pic.getAttribute('data-rh-href') || '');
      }
      pic.removeAttribute('data-rh-href');
      pic.removeAttribute('data-rh-href-kind');
    }
    pic.removeAttribute(AVATAR_ATTR);
  };
  var coverPicturesIn = function (root) {
    if (!opt.hideAvatars || document.hidden) return;
    var list = (root || document).querySelectorAll(AVATAR_PLACES + ' :is(img:not([src*="emoji.php"]), svg image):not([' + AVATAR_ATTR + '])');
    for (var i = 0; i < list.length; i++) coverPicture(list[i]);
  };
  var avatarFrame = 0;
  var avatarObs = new MutationObserver(function (records) {
    if (!opt.hideAvatars) return;
    for (var i = 0; i < records.length; i++) {
      var r = records[i];
      if (r.type !== 'attributes' || !r.target || !r.target.hasAttribute || !r.target.hasAttribute(AVATAR_ATTR)) continue;
      var attr = r.attributeName || 'src';
      var src = r.attributeNamespace
        ? (r.target.getAttributeNS(r.attributeNamespace, attr) || '')
        : (r.target.getAttribute(attr) || '');
      if (!src) src = r.target.getAttribute('href') || r.target.getAttributeNS('http://www.w3.org/1999/xlink', 'href') || r.target.getAttribute('xlink:href') || r.target.getAttribute('src') || '';
      if (src.indexOf('data:image/svg+xml') === 0) continue;
      if (r.target.hasAttribute('data-rh-href')) {
        if (attr === 'href' && !r.attributeNamespace) r.target.setAttribute('data-rh-href-kind', 'href');
        r.target.setAttribute('data-rh-href', src);
      }
      r.target.removeAttribute(AVATAR_ATTR);
    }
    if (!document.hidden && !avatarFrame) {
      avatarFrame = requestAnimationFrame(function () { avatarFrame = 0; coverPicturesIn(document); });
    }
  });
  var applyHideAvatars = function (hide) {
    opt.hideAvatars = Boolean(hide);
    withRoot(function (root) {
      root.toggleAttribute(AVATARS_HIDDEN, opt.hideAvatars);
      if (opt.hideAvatars && !avatarStyle.isConnected) root.appendChild(avatarStyle);
      else if (!opt.hideAvatars && avatarStyle.isConnected) avatarStyle.remove();
    });
    avatarObs.disconnect();
    cancelAnimationFrame(avatarFrame);
    avatarFrame = 0;
    if (opt.hideAvatars) {
      withRoot(function (root) {
        avatarObs.observe(root, { childList: true, subtree: true, attributes: true, attributeFilter: ['src', 'href', 'xlink:href'] });
      });
      coverPicturesIn(document);
    } else {
      var covered = document.querySelectorAll('[' + AVATAR_ATTR + ']');
      for (var i = 0; i < covered.length; i++) uncoverPicture(covered[i]);
    }
  };

  var REDACT = 'data-rh-redact';
  var UNREDACT = 'data-rh-unredact';
  var redactStyle = document.createElement('style');
  redactStyle.id = '__rh_msgr_redact_css';
  redactStyle.textContent = [
    'html[' + REDACT + ']{--rh-redact-pill:#484a4d;--rh-redact-media:brightness(0.35);--rh-redact-avatar:brightness(0.8);}',
    'html[' + REDACT + '].__fb-dark-mode{--rh-redact-pill:#000000;--rh-redact-media:brightness(0.12);--rh-redact-avatar:brightness(0.35);}',
    'html[' + REDACT + '] [role="navigation"] [role="row"] [dir="auto"],',
    'html[' + REDACT + '] [data-rh-ui="chat-header"] [dir="auto"]:not([role="button"] *),',
    'html[' + REDACT + '] [role="main"] :is([role="banner"],[data-rh-ui="pinned-banner"]) :is([dir="auto"],span):not(:has([dir="auto"])):not(:has(span)):not([role="button"]):not([role="button"] *),',
    'html[' + REDACT + '] [role="main"] [role="log"] [dir="auto"]:not(:has([dir="auto"])),',
    'html[' + REDACT + '] [role="main"] [data-rh-ui="details"] > div:first-child [dir="auto"]:not([role="button"] *):not([role="tab"] *):not([role="listitem"] *):not([' + UNREDACT + ']),',
    'html[' + REDACT + '] [role="dialog"] :is([role="article"],[role="listitem"],[dir="auto"],time):not([role="dialog"] h2 *):not([role="dialog"] [role="heading"] *):not([role="button"] *),',
    'html[' + REDACT + '] [role="tooltip"]{background:var(--rh-redact-pill)!important;color:transparent!important;-webkit-text-fill-color:transparent!important;text-shadow:none!important;border-radius:4px!important;box-decoration-break:clone!important;padding:2px 4px!important;user-select:none!important;}',
    'html[' + REDACT + '] :is([role="navigation"] [role="row"],[role="main"] :is([role="banner"],[data-rh-ui="pinned-banner"]),[role="main"] [role="log"],[data-rh-ui="chat-header"]) [dir="auto"]:not([' + UNREDACT + ']) *,',
    'html[' + REDACT + '] [role="tooltip"] *,',
    'html[' + REDACT + '] [role="main"] [data-rh-ui="details"] > div:first-child [dir="auto"]:not([role="button"] *):not([role="tab"] *):not([role="listitem"] *):not([' + UNREDACT + ']) *,',
    'html[' + REDACT + '] [role="dialog"] [dir="auto"]:not([role="dialog"] h2 *):not([role="dialog"] [role="heading"] *):not([role="button"] *) *{color:transparent!important;-webkit-text-fill-color:transparent!important;text-shadow:none!important;}',
    'html[' + REDACT + '] :is([role="navigation"] [role="row"],[role="main"] [role="log"],[data-rh-ui="chat-header"]) [dir="auto"]:not([' + UNREDACT + ']) img{opacity:0!important;visibility:hidden!important;}',
    'html[' + REDACT + '] [role="main"] [role="log"] [role="button"]:is(:has(img[src*="emoji.php"]),[aria-label*="reaction" i],[aria-label*="cảm xúc" i]){filter:grayscale(1) contrast(0) brightness(0.6)!important;}',
    'html[' + REDACT + '] :is([role="textbox"],[role="textbox"] *,input,textarea,[data-rh-ui="composer"],[data-rh-ui="composer"] *){color:inherit!important;-webkit-text-fill-color:initial!important;user-select:auto!important;}',
    'html[' + REDACT + '] [' + UNREDACT + '],html[' + REDACT + '] [' + UNREDACT + '] *{background:transparent!important;color:var(--primary-text,inherit)!important;-webkit-text-fill-color:currentColor!important;user-select:auto!important;}',
    'html[' + REDACT + '] :is(img:not([src*="emoji.php"]),video){filter:contrast(0) var(--rh-redact-media)!important;user-select:none!important;}',
    'html[' + REDACT + '] :is([role="navigation"] [role="row"],[data-rh-ui="chat-header"],[role="log"],[data-rh-ui="details"] > div:first-child,[role="dialog"],[role="complementary"]) :is(img:not([src*="emoji.php"]),svg image,[role="img"]:not([aria-label*="emoji"])){filter:grayscale(1) contrast(0) var(--rh-redact-avatar)!important;}',
  ].join('\n');

  var updateRedactions = function () {
    if (!opt.redactMode || document.hidden) return;
    var detailsTop = document.querySelector('[data-rh-ui="details"] > div:first-child');
    if (detailsTop) {
      var btns = detailsTop.querySelectorAll('[role="button"]:not([aria-expanded])');
      for (var i = 0; i < btns.length; i++) {
        if (btns[i].querySelector('[dir="auto"]')) continue;
        var lbl = btns[i].parentElement && btns[i].parentElement.querySelector('[dir="auto"]');
        if (lbl && !lbl.hasAttribute(UNREDACT)) lbl.setAttribute(UNREDACT, '');
      }
      var spans = detailsTop.querySelectorAll('[dir="auto"]');
      var keepWords = ['profile', 'trang cá nhân', 'notifications', 'thông báo', 'mute', 'tắt thông báo', 'search', 'tìm kiếm'];
      for (var j = 0; j < spans.length; j++) {
        var txt = (spans[j].textContent || '').trim().toLowerCase();
        if (keepWords.indexOf(txt) !== -1 && !spans[j].hasAttribute(UNREDACT)) spans[j].setAttribute(UNREDACT, '');
      }
    }
    var main = document.querySelector('[role="main"]');
    if (main) {
      var header = main.querySelector('[data-rh-ui="chat-header"]');
      var log = main.querySelector('[role="log"]');
      if (header && log) {
        var next = header.nextElementSibling;
        while (next && !next.contains(log)) {
          if (!next.hasAttribute(UI_ATTR)) next.setAttribute(UI_ATTR, 'pinned-banner');
          next = next.nextElementSibling;
        }
      }
    }
  };
  var redactFrame = 0;
  var redactObs = new MutationObserver(function () {
    if (!opt.redactMode || document.hidden) return;
    if (!redactFrame) redactFrame = requestAnimationFrame(function () { redactFrame = 0; updateRedactions(); });
  });
  var applyRedactMode = function (on) {
    opt.redactMode = Boolean(on);
    withRoot(function (root) {
      root.toggleAttribute(REDACT, opt.redactMode);
      if (opt.redactMode && !redactStyle.isConnected) root.appendChild(redactStyle);
      else if (!opt.redactMode && redactStyle.isConnected) redactStyle.remove();
    });
    redactObs.disconnect();
    cancelAnimationFrame(redactFrame);
    redactFrame = 0;
    if (opt.redactMode) {
      withRoot(function (root) { redactObs.observe(root, { childList: true, subtree: true, characterData: true }); });
      updateRedactions();
    } else {
      var un = document.querySelectorAll('[' + UNREDACT + ']');
      for (var i = 0; i < un.length; i++) un[i].removeAttribute(UNREDACT);
      var pb = document.querySelectorAll('[data-rh-ui="pinned-banner"]');
      for (var j = 0; j < pb.length; j++) pb[j].removeAttribute(UI_ATTR);
    }
  };

  // --- 5. Clean Edge-to-Edge Desktop Layout + Photo Viewer Close Button + Native Selection ---
  var DESKTOP = 'data-rh-desktop';
  var CHATS = 'data-rh-chats';
  var MEDIA = 'data-rh-media';
  var LIST_PANE = 'data-rh-list';
  var CHAT_ROW = 'data-rh-chat-row';
  var RESIZING = 'data-rh-resizing';
  var OVERLAY_SCROLL = 'data-rh-overlay-scroll';

  var layoutStyle = document.createElement('style');
  layoutStyle.id = '__rh_msgr_layout_css';
  layoutStyle.textContent = [
    'html[' + DESKTOP + '][' + CHATS + '] div[role="banner"]{display:none!important;}',
    'html[' + DESKTOP + '][' + CHATS + '],html[' + DESKTOP + '][' + CHATS + '] *{--header-height:0px!important;--messenger-card-spacing:0px!important;--messenger-card-corner-radius:0px!important;--messenger-card-box-shadow:none!important;}',
    'html[' + DESKTOP + '][' + CHATS + '] body{background:var(--surface-background)!important;}',
    'html[' + DESKTOP + '][' + CHATS + '] [role="main"]{box-shadow:-1px 0 0 var(--divider,var(--card-border-color));}',
    'html[' + DESKTOP + '][' + CHATS + '] [role="main"] [data-rh-ui="details"]{box-shadow:-1px 0 0 var(--divider,var(--card-border-color));}',
    'html[' + DESKTOP + '][' + CHATS + '] [role="main"] :is([data-scope="messages_table"],[role="row"],[role="gridcell"]):focus,',
    'html[' + DESKTOP + '][' + CHATS + '] [role="main"] :is([data-scope="messages_table"],[role="row"],[role="gridcell"]):focus-visible{outline:none!important;box-shadow:none!important;}',
    'html[' + DESKTOP + '][' + MEDIA + '] [role="dialog"],html[' + DESKTOP + '][' + MEDIA + '] [role="dialog"] *{--header-height:56px!important;}',
    'html[' + DESKTOP + '][' + MEDIA + '] [role="dialog"] > div:has(> a[href="/"]){opacity:1!important;z-index:2147483000!important;}',
    'html[' + DESKTOP + '][' + MEDIA + '] [role="dialog"] > div:has(> a[href="/"]) > a[href="/"]{display:none!important;}',
    'html[' + DESKTOP + '][' + MEDIA + '] [role="dialog"] > div:has(> a[href="/"]) [role="button"] svg{display:none!important;}',
    'html[' + DESKTOP + '][' + MEDIA + '] [role="dialog"] > div:has(> a[href="/"]) [role="button"]::after{content:"";width:20px;height:20px;background:url("data:image/svg+xml,%3Csvg xmlns=\'http://www.w3.org/2000/svg\' viewBox=\'0 0 20 20\'%3E%3Cpath d=\'M5.5 5.5l9 9M14.5 5.5l-9 9\' stroke=\'white\' stroke-width=\'6\' stroke-linecap=\'round\'/%3E%3C/svg%3E") center / contain no-repeat;}',
    'html[' + DESKTOP + '][' + MEDIA + '] [role="dialog"] > div:has(> a[href="/"]) [role="button"]::before{content:attr(aria-label);position:absolute;top:calc(100% + 8px);left:50%;transform:translateX(-50%);padding:6px 10px;border-radius:6px;background:rgba(0,0,0,0.82);color:#fff;font:12px/16px "Segoe UI",system-ui,sans-serif;white-space:nowrap;opacity:0;pointer-events:none;transition:opacity .15s;}',
    'html[' + DESKTOP + '][' + MEDIA + '] [role="dialog"] > div:has(> a[href="/"]) [role="button"]:hover::before{opacity:1;}',
    // Native-app text selection
    'html[' + DESKTOP + '][' + CHATS + '] body,html[' + DESKTOP + '][' + CHATS + '] body *{-webkit-user-select:none!important;user-select:none!important;}',
    'html[' + DESKTOP + '][' + CHATS + '] :is([role="main"],[role="dialog"]) [dir="auto"],html[' + DESKTOP + '][' + CHATS + '] :is([role="main"],[role="dialog"]) [dir="auto"] *,html[' + DESKTOP + '][' + CHATS + '] :is(input,textarea,[contenteditable="true"],[contenteditable="true"] *){-webkit-user-select:text!important;user-select:text!important;}',
    // Resizable pane handles
    '[' + LIST_PANE + '],[' + CHAT_ROW + '] > :nth-child(2){position:relative;}',
    '.rh-pane-edge{position:absolute;top:0;bottom:0;width:9px;z-index:5;cursor:col-resize;touch-action:none;}',
    '.rh-pane-edge[data-pane="list"]{right:-6px;}',
    '.rh-pane-edge[data-pane="details"]{left:0;}',
    '.rh-pane-edge::after{content:"";position:absolute;top:0;bottom:0;width:2px;background:var(--primary-button-background,#0866ff);opacity:0;transition:opacity .15s;}',
    '.rh-pane-edge[data-pane="list"]::after{left:5px;}',
    '.rh-pane-edge[data-pane="details"]::after{left:0;}',
    '.rh-pane-edge:hover::after{opacity:.65;transition-delay:.12s;}',
    '.rh-pane-edge.dragging::after{opacity:.75;transition-delay:0s;}',
    'html[' + RESIZING + '],html[' + RESIZING + '] *{cursor:col-resize!important;-webkit-user-select:none!important;user-select:none!important;}',
    // Slim overlay scrollbars (replaces bulky always-on Windows grey tracks inside Messenger)
    'html[' + DESKTOP + '][' + CHATS + ']:not([' + OVERLAY_SCROLL + ']),html[' + DESKTOP + '][' + CHATS + ']:not([' + OVERLAY_SCROLL + ']) *{scrollbar-width:none!important;}',
    'html[' + DESKTOP + '][' + CHATS + ']:not([' + OVERLAY_SCROLL + ']) ::-webkit-scrollbar,html[' + DESKTOP + '][' + CHATS + ']:not([' + OVERLAY_SCROLL + '])::-webkit-scrollbar{width:0;height:0;}',
    '#rh-scroll-indicator{position:fixed;z-index:2147483645;top:0;left:0;width:6px;border-radius:3px;background:rgba(136,136,148,0.52);pointer-events:none;opacity:0;transition:opacity .28s;will-change:transform,opacity;}',
  ].join('\n');
  withRoot(function (root) {
    root.appendChild(layoutStyle);
    root.toggleAttribute(DESKTOP, opt.desktopLayout && !isPopup);
  });

  // Measure whether OS uses overlay scrollbars once
  var osOverlayScroll = false;
  if (!isPopup) {
    withRoot(function (root) {
      try {
        var hostEl = document.createElement('div');
        hostEl.style.cssText = 'position:absolute;top:-200px;left:0;width:0;height:0;overflow:hidden;';
        var box = document.createElement('div');
        box.style.cssText = 'width:100px;height:100px;overflow:scroll;';
        hostEl.attachShadow({ mode: 'closed' }).appendChild(box);
        root.appendChild(hostEl);
        osOverlayScroll = box.offsetWidth === box.clientWidth;
        hostEl.remove();
        root.toggleAttribute(OVERLAY_SCROLL, osOverlayScroll);
      } catch {}
    });
  }

  var scrollIndicator = document.createElement('div');
  scrollIndicator.id = 'rh-scroll-indicator';
  withRoot(function (root) { root.appendChild(scrollIndicator); });
  var lastScrollAt = -Infinity;
  var hideIndTimer = 0;
  var scrolledEl = null;
  var indFrame = 0;
  var indHeight = 0;
  var drawIndicator = function () {
    indFrame = 0;
    var scroller = scrolledEl;
    scrolledEl = null;
    if (!opt.desktopLayout || osOverlayScroll || isPopup || !onChatsPage() || !scroller || !scroller.isConnected) return;
    var range = scroller.scrollHeight - scroller.clientHeight;
    if (range <= 1) return;
    var box = scroller.getBoundingClientRect();
    if (box.height <= 20) return;
    var h = Math.max(24, (box.height * scroller.clientHeight) / scroller.scrollHeight);
    var top = box.top + ((box.height - h) * scroller.scrollTop) / range;
    clearTimeout(hideIndTimer);
    if (Math.abs(h - indHeight) > 0.5) {
      indHeight = h;
      scrollIndicator.style.height = h + 'px';
    }
    scrollIndicator.style.transform = 'translate(' + (box.right - 9) + 'px,' + top + 'px)';
    scrollIndicator.style.opacity = '1';
    hideIndTimer = setTimeout(function () { scrollIndicator.style.opacity = '0'; }, 750);
  };
  document.addEventListener('scroll', function (ev) {
    lastScrollAt = performance.now();
    if (!opt.desktopLayout || osOverlayScroll || isPopup || !onChatsPage() || !(ev.target instanceof Element)) return;
    scrolledEl = ev.target;
    if (!indFrame) indFrame = requestAnimationFrame(drawIndicator);
  }, { capture: true, passive: true });

  // --- 6. Resizable Panes & UI Landmarks (Event-Driven, Zero 1s Polling!) ---
  var MIN_CHAT_WIDTH = 360;
  var PANE_STORAGE_KEY = 'rh.messenger.paneWidths';
  var paneWidths = {};
  try {
    var savedW = JSON.parse(localStorage.getItem(PANE_STORAGE_KEY) || '{}');
    if (savedW && typeof savedW === 'object') paneWidths = savedW;
  } catch {}
  var paneSelectors = {
    list: 'html[' + DESKTOP + '][' + CHATS + '] [' + LIST_PANE + ']',
    details: 'html[' + DESKTOP + '][' + CHATS + '] [' + CHAT_ROW + '] > :nth-child(2)',
  };
  var paneCaps = {
    list: 'calc(100% - ' + (MIN_CHAT_WIDTH + 300) + 'px)',
    details: 'calc(100% - ' + MIN_CHAT_WIDTH + 'px)',
  };
  var widthStyle = document.createElement('style');
  widthStyle.id = '__rh_msgr_widths_css';
  var renderPaneWidths = function () {
    var rules = [];
    ['list', 'details'].forEach(function (pane) {
      var w = Number(paneWidths[pane]);
      if (w > 120 && w < 1400) {
        rules.push(paneSelectors[pane] + '{flex:0 0 ' + w + 'px!important;width:' + w + 'px!important;max-width:' + paneCaps[pane] + '!important;}');
      }
    });
    widthStyle.textContent = rules.join('\n');
  };
  renderPaneWidths();
  withRoot(function (root) { root.appendChild(widthStyle); });
  var savePaneWidths = function () {
    renderPaneWidths();
    try { localStorage.setItem(PANE_STORAGE_KEY, JSON.stringify(paneWidths)); } catch {}
  };

  var chatRow = function () { return document.querySelector('[' + CHAT_ROW + ']'); };
  var startPaneDrag = function (ev, edge) {
    if (ev.button !== 0 || !opt.desktopLayout) return;
    var pane = edge.dataset.pane;
    var el = edge.parentElement;
    if (!el) return;
    ev.preventDefault();
    ev.stopPropagation();
    try { edge.setPointerCapture(ev.pointerId); } catch {}
    var startX = ev.clientX;
    var startW = el.getBoundingClientRect().width;
    var cr = chatRow();
    var chat = (cr && cr.firstElementChild) || document.querySelector('[role="main"]');
    var room = Math.max(0, ((chat && chat.getBoundingClientRect().width) || 0) - MIN_CHAT_WIDTH);
    var minW = parseFloat(getComputedStyle(el).minWidth) || 200;
    var maxW = Math.max(minW, startW + room);
    var dir = pane === 'details' ? -1 : 1;
    var width = startW;
    var raf = 0;
    document.documentElement.setAttribute(RESIZING, '');
    edge.classList.add('dragging');
    var onMove = function (me) {
      width = Math.round(Math.min(maxW, Math.max(minW, startW + dir * (me.clientX - startX))));
      if (!raf) {
        raf = requestAnimationFrame(function () {
          raf = 0;
          el.style.setProperty('flex', '0 0 ' + width + 'px', 'important');
          el.style.setProperty('width', width + 'px', 'important');
          el.style.setProperty('max-width', paneCaps[pane], 'important');
        });
      }
    };
    var onEnd = function () {
      edge.removeEventListener('pointermove', onMove);
      edge.removeEventListener('lostpointercapture', onEnd);
      cancelAnimationFrame(raf);
      document.documentElement.removeAttribute(RESIZING);
      edge.classList.remove('dragging');
      if (width !== startW) {
        paneWidths[pane] = width;
        savePaneWidths();
      }
      el.style.removeProperty('flex');
      el.style.removeProperty('width');
      el.style.removeProperty('max-width');
    };
    edge.addEventListener('pointermove', onMove);
    edge.addEventListener('lostpointercapture', onEnd);
  };
  var makePaneEdge = function (pane) {
    var edge = document.createElement('div');
    edge.className = 'rh-pane-edge';
    edge.dataset.pane = pane;
    edge.addEventListener('pointerdown', function (ev) { startPaneDrag(ev, edge); });
    edge.addEventListener('dblclick', function (ev) {
      ev.stopPropagation();
      delete paneWidths[pane];
      savePaneWidths();
    });
    return edge;
  };
  var listEdge = makePaneEdge('list');
  var detailsEdge = makePaneEdge('details');

  var findChatRow = function (log, main) {
    for (var el = log; el && el !== main; el = el.parentElement) {
      var row = el.parentElement;
      if (!row || row.children.length < 2 || row.firstElementChild !== el) continue;
      var det = el.nextElementSibling;
      var st = getComputedStyle(row);
      if (st.display === 'flex' && st.flexDirection === 'row' && parseFloat(getComputedStyle(det).minWidth) >= 200) return row;
    }
    return null;
  };
  var markAttr = function (el, val) { if (el && el.getAttribute(UI_ATTR) !== val) el.setAttribute(UI_ATTR, val); };
  var RECORD_CANCEL_PATH = 'M8 .5a7.5 7.5 0 1 0 0 15 7.5 7.5 0 0 0 0-15zm2.78 4.72';
  var markedInfo = null;
  var searchedLog = null;

  var markUi = function (main, log, details) {
    if (!main) return;
    var tb = main.querySelector('[role="textbox"][contenteditable="true"]');
    var reg = tb && tb.closest('[role="region"]');
    var comp = (reg && !reg.contains(log)) ? reg : null;
    if (comp) {
      markAttr(comp, 'composer');
      markAttr(comp.previousElementSibling, 'composer-bar');
      var cBtns = comp.querySelectorAll('[role="button"]');
      for (var i = 0; i < cBtns.length; i++) {
        var p = cBtns[i].querySelector('svg path');
        var d = (p && p.getAttribute('d')) || '';
        if (d.indexOf(RECORD_CANCEL_PATH) === 0) markAttr(cBtns[i], 'record-cancel');
      }
    }
    if (details) markAttr(details, 'details');
    if (log && !(markedInfo && markedInfo.isConnected && main.contains(markedInfo))) {
      var cand = main.querySelectorAll('[role="button"][aria-expanded]');
      for (var j = 0; j < cand.length; j++) {
        var btn = cand[j];
        if (!log.contains(btn) && !(comp && comp.contains(btn)) && !(details && details.contains(btn))) {
          markedInfo = btn;
          var hdr = btn;
          while (hdr.parentElement && !hdr.parentElement.contains(log)) hdr = hdr.parentElement;
          markAttr(hdr, 'chat-header');
          break;
        }
      }
    }
    var menus = document.querySelectorAll('[role="menu"]');
    for (var m = 0; m < menus.length; m++) {
      if (menus[m].querySelector('[role="menuitemradio"] img[alt]')) markAttr(menus[m], 'reactions');
    }
  };

  var ensureGridObserver = function () {};
  var refreshPinsLocale = function () {};

  var syncPanes = function () {
    if (isPopup || !onChatsPage() || document.hidden) return;
    var main = document.querySelector('[role="main"]');
    var list = main && main.parentElement && main.parentElement.querySelector(':scope > [role="navigation"]');
    if (list && !list.hasAttribute(LIST_PANE)) {
      var prev = document.querySelector('[' + LIST_PANE + ']');
      if (prev) prev.removeAttribute(LIST_PANE);
      list.setAttribute(LIST_PANE, '');
    }
    if (list && opt.desktopLayout && listEdge.parentElement !== list) list.appendChild(listEdge);
    else if (!opt.desktopLayout && listEdge.parentElement) listEdge.remove();

    var log = main && main.querySelector('[role="log"]');
    var row = chatRow();
    if (log && !(row && row.contains(log)) && log !== searchedLog) {
      searchedLog = log;
      var found = findChatRow(log, main);
      if (found) {
        if (row) row.removeAttribute(CHAT_ROW);
        found.setAttribute(CHAT_ROW, '');
        row = found;
      }
    }
    var details = (row && row.contains(log) && row.children.length > 1) ? row.children[1] : null;
    if (details && opt.desktopLayout && detailsEdge.parentElement !== details) details.appendChild(detailsEdge);
    else if ((!details || !opt.desktopLayout) && detailsEdge.parentElement) detailsEdge.remove();
    markUi(main, log, details);
    ensureGridObserver();
    if (opt.hideAvatars) coverPicturesIn(document);
    if (opt.redactMode) updateRedactions();
  };

  // --- 7. Photo Viewer Close Alignment + Smooth Zoom & Pan (Wheel listener ONLY while viewer open!) ---
  var setImpStyle = function (el, prop, val) {
    if (el.style.getPropertyValue(prop) !== val) el.style.setProperty(prop, val, 'important');
  };
  var viewerCloseBox = function () {
    var logos = document.querySelectorAll('[role="dialog"] > div > a[href="/"]');
    for (var i = 0; i < logos.length; i++) {
      var box = logos[i].parentElement;
      if (box && box.getBoundingClientRect().width > 0 && box.querySelector('[role="button"]')) return box;
    }
    return null;
  };
  var viewerBar = function () {
    var links = document.querySelectorAll('a[download]');
    for (var i = 0; i < links.length; i++) {
      var a = links[i];
      if (a.closest('[role="main"]')) continue;
      var b = a.getBoundingClientRect();
      if (b.width > 0 && b.top < 120) return a.closest('div:has([role="button"])');
    }
    return null;
  };
  var viewerLayer = function () {
    for (var el = viewerBar(); el; el = el.parentElement) {
      if (el.getBoundingClientRect().width >= innerWidth - 1 && el.querySelector('img, video')) return el;
    }
    return null;
  };
  var isViewerOpen = function () {
    return location.pathname.indexOf('/messenger_media') === 0 || Boolean(viewerCloseBox() || viewerBar());
  };
  var placeViewerClose = function () {
    if (!opt.desktopLayout) return;
    var closeBox = viewerCloseBox();
    var dialog = closeBox && closeBox.parentElement;
    var close = closeBox && closeBox.querySelector('[role="button"]');
    if (!close || !dialog) return;
    var cand = dialog.querySelectorAll('a[role="link"], [role="button"]');
    var best = null;
    for (var i = 0; i < cand.length; i++) {
      var el = cand[i];
      if (closeBox.contains(el)) continue;
      var box = el.getBoundingClientRect();
      if (box.width > 0 && box.height <= 48 && box.top < 120) {
        if (!best || box.right > best[1].right) best = [el, box];
      }
    }
    if (!best) return;
    var looks = getComputedStyle(best[0]);
    ['width', 'height', 'background-color', 'color', 'opacity'].forEach(function (p) {
      setImpStyle(close, p, looks.getPropertyValue(p));
    });
    setImpStyle(closeBox, 'left', Math.round(best[1].right + 8) + 'px');
    setImpStyle(closeBox, 'right', 'auto');
    setImpStyle(closeBox, 'top', Math.round(best[1].top) + 'px');
  };

  var ZOOM_MAX = 8;
  var ZOOM_DBL = 2.5;
  var viewerOpen = false;
  var viewerTimer = 0;
  var zoom = null;
  var drag = null;
  var dragged = false;
  var ctrlKeyDown = false;
  ['keydown', 'keyup', 'mousemove'].forEach(function (evName) {
    window.addEventListener(evName, function (e) { ctrlKeyDown = Boolean(e.ctrlKey); }, { capture: true, passive: true });
  });
  var stopDrag = function () {
    if (!drag) return;
    drag = null;
    if (zoom) zoom.img.style.cursor = 'grab';
  };
  window.addEventListener('blur', function () { ctrlKeyDown = false; stopDrag(); });

  var viewerPhoto = function () {
    var layer = viewerLayer();
    var imgs = Array.prototype.slice.call((layer || document).querySelectorAll(layer ? 'img' : '[role="dialog"] img'));
    imgs = imgs.filter(function (img) { return img.getBoundingClientRect().width > 100; });
    imgs.sort(function (a, b) {
      var ca = getComputedStyle(a).objectFit === 'cover' ? 1 : 0;
      var cb = getComputedStyle(b).objectFit === 'cover' ? 1 : 0;
      return (ca - cb) || ((b.naturalWidth * b.naturalHeight) - (a.naturalWidth * a.naturalHeight));
    });
    return imgs[0] || null;
  };
  var isPointOn = function (el, x, y) {
    var b = el.getBoundingClientRect();
    return x >= b.left && x <= b.right && y >= b.top && y <= b.bottom;
  };
  var resetZoom = function (animate) {
    stopDrag();
    if (!zoom) return;
    zoom.img.style.transition = animate ? 'transform 0.2s' : '';
    zoom.img.style.transform = '';
    zoom.img.style.cursor = '';
    zoom = null;
  };
  var dropStaleZoom = function () {
    if (zoom && (!zoom.img.isConnected || zoom.page !== location.href || zoom.src !== zoom.img.src)) resetZoom(false);
  };
  var startZoom = function () {
    if (zoom) return zoom;
    var img = viewerPhoto();
    if (!img) return null;
    var stage = { left: 0, top: 0, right: innerWidth, bottom: innerHeight };
    for (var el = img.parentElement; el; el = el.parentElement) {
      if (getComputedStyle(el).overflow === 'visible') continue;
      var b = el.getBoundingClientRect();
      stage.left = Math.max(stage.left, b.left);
      stage.top = Math.max(stage.top, b.top);
      stage.right = Math.min(stage.right, b.right);
      stage.bottom = Math.min(stage.bottom, b.bottom);
    }
    img.style.transformOrigin = '0 0';
    zoom = { img: img, src: img.src, page: location.href, base: img.getBoundingClientRect(), stage: stage, scale: 1, x: 0, y: 0 };
    return zoom;
  };
  var clampOff = function (off, start, size, sStart, sEnd) {
    var a = sStart - start;
    var b = sEnd - size - start;
    return Math.min(Math.max(off, Math.min(a, b)), Math.max(a, b));
  };
  var applyZoom = function (scale, x, y, animate) {
    zoom.scale = Math.min(Math.max(scale, 1), ZOOM_MAX);
    if (zoom.scale <= 1.001) { resetZoom(animate); return; }
    zoom.x = clampOff(x, zoom.base.left, zoom.base.width * zoom.scale, zoom.stage.left, zoom.stage.right);
    zoom.y = clampOff(y, zoom.base.top, zoom.base.height * zoom.scale, zoom.stage.top, zoom.stage.bottom);
    zoom.img.style.transition = animate ? 'transform 0.2s' : '';
    zoom.img.style.transform = 'translate(' + zoom.x + 'px,' + zoom.y + 'px) scale(' + zoom.scale + ')';
    zoom.img.style.cursor = drag ? 'grabbing' : 'grab';
  };
  var zoomAt = function (scale, x, y, animate) {
    var px = (x - zoom.base.left - zoom.x) / zoom.scale;
    var py = (y - zoom.base.top - zoom.y) / zoom.scale;
    var next = Math.min(Math.max(scale, 1), ZOOM_MAX);
    applyZoom(next, x - zoom.base.left - next * px, y - zoom.base.top - next * py, animate);
  };
  var zoomFactor = function (ev) {
    var px = ev.deltaY * (ev.deltaMode === 1 ? 40 : (ev.deltaMode === 2 ? 800 : 1));
    if (!ctrlKeyDown && Math.abs(px) < 50) return Math.exp(-px / 100);
    return Math.pow(2, -Math.min(Math.max(px, -120), 120) * 0.002);
  };
  var onViewerWheel = function (ev) {
    if (!viewerOpen) return;
    if (ev.ctrlKey) {
      ev.preventDefault();
      if (!startZoom()) return;
      zoomAt(zoom.scale * zoomFactor(ev), ev.clientX, ev.clientY, false);
    } else if (zoom) {
      ev.preventDefault();
      applyZoom(zoom.scale, zoom.x - ev.deltaX, zoom.y - ev.deltaY, false);
    } else {
      return;
    }
    ev.stopPropagation();
  };
  var syncViewerState = function () {
    var inV = isViewerOpen();
    if (document.documentElement) document.documentElement.toggleAttribute(MEDIA, inV);
    if (inV !== viewerOpen) {
      viewerOpen = inV;
      clearInterval(viewerTimer);
      viewerTimer = 0;
      if (inV) {
        window.addEventListener('wheel', onViewerWheel, { capture: true, passive: false });
        placeViewerClose();
        viewerTimer = setInterval(function () {
          if (!isViewerOpen()) { syncViewerState(); return; }
          placeViewerClose();
          dropStaleZoom();
        }, 160);
      } else {
        window.removeEventListener('wheel', onViewerWheel, { capture: true });
        resetZoom(false);
      }
    }
  };

  document.addEventListener('keydown', function (ev) {
    if (!zoom || ev.key !== 'Escape' || ev.isComposing) return;
    dropStaleZoom();
    if (!zoom || !isViewerOpen()) return;
    ev.preventDefault();
    ev.stopPropagation();
    resetZoom(true);
  }, true);
  document.addEventListener('dblclick', function (ev) {
    syncViewerState();
    var photo = viewerOpen && viewerPhoto();
    if (!photo || !isPointOn(photo, ev.clientX, ev.clientY)) return;
    ev.preventDefault();
    if (zoom) { resetZoom(true); return; }
    startZoom();
    zoomAt(ZOOM_DBL, ev.clientX, ev.clientY, true);
  }, true);
  document.addEventListener('pointerdown', function (ev) {
    if (!zoom || ev.button !== 0 || !isPointOn(zoom.img, ev.clientX, ev.clientY)) return;
    if (!ev.target || !ev.target.contains || !ev.target.contains(zoom.img)) return;
    ev.preventDefault();
    drag = { x: ev.clientX - zoom.x, y: ev.clientY - zoom.y, fromX: ev.clientX, fromY: ev.clientY };
    dragged = false;
    zoom.img.style.cursor = 'grabbing';
  }, true);
  document.addEventListener('pointermove', function (ev) {
    if (!drag || !zoom) { stopDrag(); return; }
    if ((ev.buttons & 1) === 0) { stopDrag(); return; }
    if (Math.hypot(ev.clientX - drag.fromX, ev.clientY - drag.fromY) > 3) dragged = true;
    applyZoom(zoom.scale, ev.clientX - drag.x, ev.clientY - drag.y, false);
  }, true);
  document.addEventListener('pointerup', function () {
    if (!drag) return;
    stopDrag();
    setTimeout(function () { dragged = false; }, 0);
  }, true);
  document.addEventListener('pointercancel', function () {
    stopDrag();
    dragged = false;
  }, true);
  document.addEventListener('click', function (ev) {
    if (!dragged) return;
    dragged = false;
    ev.preventDefault();
    ev.stopPropagation();
  }, true);
  document.addEventListener('dragstart', function (ev) { if (zoom) ev.preventDefault(); }, true);
  window.addEventListener('resize', function () { resetZoom(false); searchedLog = null; setTimeout(syncPanes, 80); }, { passive: true });

  // --- 8. Route Sync & Auto-Focus Composer ---
  var composer = function () { return document.querySelector('[role="main"] [contenteditable="true"][role="textbox"]'); };
  var activeField = function () { return document.activeElement && document.activeElement.closest ? document.activeElement.closest('input, textarea, [contenteditable="true"]') : null; };
  var focusTimer = 0;
  var focusComposer = function () {
    clearInterval(focusTimer);
    var prev = composer();
    var startedIn = activeField();
    var tries = 0;
    focusTimer = setInterval(function () {
      tries += 1;
      var box = composer();
      var field = activeField();
      if (field && field !== box && field !== prev && field !== startedIn) {
        clearInterval(focusTimer);
        return;
      }
      if ((box && (box !== prev || tries > 8)) || tries > 45) {
        clearInterval(focusTimer);
        if (box && document.activeElement !== box) box.focus();
      }
    }, 50);
  };

  var lastPath = null;
  var syncRoute = function () {
    if (document.documentElement) {
      document.documentElement.toggleAttribute(CHATS, onChatsPage());
    }
    syncViewerState();
    if (location.pathname !== lastPath) {
      lastPath = location.pathname;
      if (/^\/messages\/(e2ee\/)?t\//.test(lastPath) || (isMsgr && /^\/(e2ee\/)?t\//.test(lastPath))) {
        focusComposer();
      }
      searchedLog = null;
      setTimeout(function () { syncPanes(); ensureGridObserver(); }, 80);
      setTimeout(function () { syncPanes(); ensureGridObserver(); }, 450);
    }
  };
  ['pushState', 'replaceState'].forEach(function (m) {
    var orig = history[m];
    history[m] = function () {
      var res = orig.apply(this, arguments);
      syncRoute();
      return res;
    };
  });
  window.addEventListener('popstate', syncRoute);
  if (window.navigation && window.navigation.addEventListener) {
    window.navigation.addEventListener('currententrychange', syncRoute);
  }
  withRoot(syncRoute);

  // Trigger pane & viewer checks purely on user clicks/navigation/visibility (0 idle polling!)
  document.addEventListener('click', function () {
    searchedLog = null;
    setTimeout(function () { syncViewerState(); syncPanes(); }, 60);
    setTimeout(function () { syncViewerState(); syncPanes(); }, 380);
  }, { capture: true, passive: true });
  document.addEventListener('visibilitychange', function () {
    if (!document.hidden) {
      syncRoute();
      syncPanes();
      if (opt.hideAvatars) coverPicturesIn(document);
      if (opt.redactMode) updateRedactions();
    }
  });

  // --- 9. External Non-Chat Facebook Links Stay Out of Messenger ---
  var IN_APP_PATHS = ['/messages', '/messenger_media', '/groupcall', '/videocall', '/call', '/login', '/checkpoint'];
  document.addEventListener('click', function (ev) {
    if (!onChatsPage() || ev.button !== 0 || ev.metaKey || ev.ctrlKey || ev.shiftKey) return;
    var link = ev.target instanceof Element ? ev.target.closest('a[href]') : null;
    if (!link) return;
    try {
      var u = new URL(link.href, location.href);
      var h = u.hostname.toLowerCase();
      var fbHost = h === 'facebook.com' || h.endsWith('.facebook.com') || h === 'messenger.com' || h.endsWith('.messenger.com');
      if (!fbHost) return;
      if (h === 'messenger.com' || h.endsWith('.messenger.com')) return;
      if (IN_APP_PATHS.some(function (p) { return u.pathname === p || u.pathname.indexOf(p + '/') === 0; })) return;
      ev.preventDefault();
      ev.stopImmediatePropagation();
      window.open(u.href, '_blank', 'noopener');
    } catch {}
  }, true);

  // --- 10. Spellcheck Toggle (Default OFF for clean Vietnamese typing on English Windows!) + Ctrl+A Guard ---
  var UNCHECKED = 'data-rh-unchecked';
  var FIELDS_SEL = 'input, textarea, [contenteditable="true"]';
  var uncheckField = function (el) {
    if (!el || !el.spellcheck) return;
    el.spellcheck = false;
    el.setAttribute(UNCHECKED, '');
  };
  document.addEventListener('focusin', function (ev) {
    if (!opt.spellCheck && ev.target instanceof Element) uncheckField(ev.target.closest(FIELDS_SEL));
  }, true);
  var applySpellCheck = function (on) {
    opt.spellCheck = Boolean(on);
    if (!opt.spellCheck) {
      var cur = document.activeElement && document.activeElement.closest ? document.activeElement.closest(FIELDS_SEL) : null;
      if (cur) uncheckField(cur);
      return;
    }
    var list = document.querySelectorAll('[' + UNCHECKED + ']');
    for (var i = 0; i < list.length; i++) {
      list[i].removeAttribute(UNCHECKED);
      list[i].spellcheck = true;
    }
  };
  document.addEventListener('keydown', function (ev) {
    if (ev.code !== 'KeyA' || !(ev.metaKey || ev.ctrlKey) || ev.altKey || ev.shiftKey) return;
    if (!opt.desktopLayout || !onChatsPage()) return;
    if (ev.target instanceof Element && ev.target.closest(FIELDS_SEL)) return;
    ev.preventDefault();
  }, true);

  // --- 11. Right-Click Context Menu for Thread Rows & Message Bubbles ---
  var activeCtxTarget = null;
  var ctxInvoking = false;
  var selectedBeforeCtx = false;
  document.addEventListener('mousedown', function (ev) {
    if (ev.button === 2) {
      var sel = window.getSelection();
      selectedBeforeCtx = Boolean(sel && sel.toString().trim());
    }
  }, { capture: true, passive: true });
  var isCtxMenuOpen = function () {
    var menus = document.querySelectorAll('[role="menu"]:not([data-rh-ui="reactions"])');
    for (var i = 0; i < menus.length; i++) {
      if (menus[i].offsetWidth > 0 || menus[i].getBoundingClientRect().width > 0) return true;
    }
    return false;
  };
  var dismissMenu = function () {
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', code: 'Escape', keyCode: 27, which: 27, bubbles: true, cancelable: true }));
  };
  var messageMoreBtn = function (row) {
    var btns = Array.prototype.slice.call(row.querySelectorAll('[role="toolbar"] [role="button"]'));
    for (var i = 0; i < btns.length; i++) {
      if (btns[i].getAttribute('aria-haspopup') === 'menu') return btns[i];
      var p = btns[i].querySelector('svg path');
      if (p && /^M456[,\s]410|^M8\.25 4a1\.75/i.test(p.getAttribute('d') || '')) return btns[i];
    }
    return btns.length >= 2 ? btns[btns.length - 1] : null;
  };
  var waitForMessageMore = function (row, ms) {
    return new Promise(function (resolve) {
      var btn = messageMoreBtn(row);
      if (btn) return resolve(btn);
      row.dispatchEvent(new MouseEvent('mouseover', { bubbles: true, cancelable: true, view: window }));
      row.dispatchEvent(new MouseEvent('mouseenter', { bubbles: false, cancelable: true, view: window }));
      var start = Date.now();
      var step = function () {
        btn = messageMoreBtn(row);
        if (btn) return resolve(btn);
        if (Date.now() - start >= (ms || 220)) return resolve(null);
        setTimeout(step, 20);
      };
      setTimeout(step, 20);
    });
  };
  var clickCtxBtn = function (btn) {
    ctxInvoking = true;
    try { btn.click(); } finally { ctxInvoking = false; }
  };

  var THREAD_ROW_SEL = '[' + LIST_PANE + '] [role="row"], [role="navigation"] [role="grid"] [role="row"]';
  var onThreadMenuOpening = function () {};
  document.addEventListener('contextmenu', function (ev) {
    if (!onChatsPage() || document.documentElement.hasAttribute(RESIZING)) return;
    if (!(ev.target instanceof Element)) return;
    if (ev.target.closest(FIELDS_SEL)) return;
    if (selectedBeforeCtx) return;

    var threadRow = ev.target.closest(THREAD_ROW_SEL);
    if (threadRow) {
      if (activeCtxTarget === threadRow && isCtxMenuOpen()) {
        activeCtxTarget = null;
        dismissMenu();
        return;
      }
      var tbtn = threadRow.querySelector('[role="button"][aria-haspopup="menu"]');
      if (tbtn) {
        ev.preventDefault();
        activeCtxTarget = threadRow;
        onThreadMenuOpening(threadRow);
        clickCtxBtn(tbtn);
        return;
      }
    }
    if (ev.target.closest('a[href], img, video, svg image')) return;
    var msgRow = ev.target.closest('[role="main"] [data-scope="messages_table"], [role="main"] [data-message-id]');
    if (msgRow && !ev.target.closest('[data-scope="date_break"], [data-rh-ui="composer"], [data-rh-ui="chat-header"], [data-rh-ui="details"]')) {
      if (activeCtxTarget === msgRow && isCtxMenuOpen()) {
        activeCtxTarget = null;
        dismissMenu();
        return;
      }
      ev.preventDefault();
      var sel = window.getSelection();
      if (sel) sel.removeAllRanges();
      activeCtxTarget = msgRow;
      waitForMessageMore(msgRow, 220).then(function (btn) {
        if (btn) clickCtxBtn(btn);
        else if (activeCtxTarget === msgRow) activeCtxTarget = null;
      });
    }
  }, true);
  document.addEventListener('click', function (ev) { if (!ctxInvoking && ev.isTrusted !== false) activeCtxTarget = null; }, { capture: true, passive: true });
  document.addEventListener('keydown', function (ev) { if (ev.key === 'Escape') activeCtxTarget = null; }, { capture: true, passive: true });

  // --- 12. Double-Click Empty Space in Message Row to Reply (Zalo PC / fMess UX) ---
  var REPLY_LABEL_RE = /(?:^|\s|\b)(?:reply|trả lời|répondre|responder|antworten|rispondi)/i;
  var isReactBtn = function (b) {
    if (!(b instanceof Element) || b.getAttribute('role') !== 'button') return false;
    var ps = b.querySelectorAll('svg path');
    for (var i = 0; i < ps.length; i++) {
      if (/^M13\.5 10a1\.5|^M10 \.5a9\.5|^M111 203a9\.5/i.test(ps[i].getAttribute('d') || '')) return true;
    }
    return /react|cảm xúc/i.test(b.getAttribute('aria-label') || '');
  };
  var isReplyBtn = function (b) {
    if (!(b instanceof Element) || b.getAttribute('role') !== 'button') return false;
    if (b.getAttribute('aria-haspopup') === 'menu' || isReactBtn(b)) return false;
    var ps = b.querySelectorAll('svg path');
    for (var i = 0; i < ps.length; i++) {
      if (/^M6\.497 1\.035|^m101 936\.5c/i.test(ps[i].getAttribute('d') || '')) return true;
    }
    return REPLY_LABEL_RE.test(b.getAttribute('aria-label') || '');
  };
  var isVisibleEl = function (el) {
    var r = el && el.getBoundingClientRect ? el.getBoundingClientRect() : null;
    return Boolean(r && r.width > 0 && r.height > 0);
  };
  var findMsgRowForDbl = function (target) {
    if (!(target instanceof Element) || !target.closest('[role="main"]')) return null;
    if (target.closest('[data-rh-ui="composer"], [data-rh-ui="composer-bar"], [data-rh-ui="details"], [data-rh-ui="chat-header"], [role="navigation"]')) return null;
    var row = target.closest('[data-scope="messages_table"], [role="log"] [role="article"], [role="row"]');
    if (!row || row.matches('[data-scope="date_break"]') || row.querySelector('[data-scope="date_break"]')) return null;
    if (!row.matches('[data-message-id]') && !row.querySelector('[data-message-id]')) return null;
    return row;
  };
  var isRowChrome = function (el, rect, row, rowRect) {
    if (el.closest('[role="toolbar"]')) return true;
    var btn = el.closest('[role="button"], button');
    if (btn && btn !== row) {
      var br = btn.getBoundingClientRect();
      if (br.width > 0 && br.height > 0) {
        if (rect.height > br.height * 2 || rect.width > br.width * 2) return true;
        if (br.width <= 36 && br.height <= 36 && rowRect.right - br.right <= 32) return true;
      }
    }
    var tag = (el.tagName || '').toUpperCase();
    if (tag === 'IMG' && rect.width <= 20 && rect.height <= 20 && !el.closest('[dir="auto"]')) return true;
    if (tag === 'SVG' && rect.width < 28 && rect.height < 28) return true;
    return false;
  };
  var isEmptySpaceInRow = function (row, x, y) {
    var rr = row.getBoundingClientRect();
    if (y < rr.top || y > rr.bottom || x < rr.left || x > rr.right) return false;
    var inter = row.querySelectorAll('[role="button"], [role="toolbar"], [role="slider"], [role="progressbar"]');
    for (var i = 0; i < inter.length; i++) {
      var r = inter[i].getBoundingClientRect();
      if (x >= r.left && x <= r.right && y >= r.top && y <= r.bottom) return false;
    }
    var targets = Array.prototype.slice.call(row.querySelectorAll('[data-message-id], [dir="auto"], blockquote, img, [role="img"], video, audio, canvas, svg, a[href]'));
    if (row.matches('[data-message-id]')) targets.unshift(row);
    var rects = [];
    for (var j = 0; j < targets.length; j++) {
      var rc = targets[j].getBoundingClientRect();
      if (rc.width > 0 && rc.height > 0 && rc.width < rr.width * 0.95 && !isRowChrome(targets[j], rc, row, rr)) {
        rects.push(rc);
      }
    }
    if (!rects.length) return false;
    var minL = Infinity;
    var maxR = -Infinity;
    for (var k = 0; k < rects.length; k++) {
      if (x >= rects[k].left && x <= rects[k].right && y >= rects[k].top && y <= rects[k].bottom) return false;
      if (rects[k].left < minL) minL = rects[k].left;
      if (rects[k].right > maxR) maxR = rects[k].right;
    }
    var rowMid = (rr.left + rr.right) / 2;
    var contentMid = (minL + maxR) / 2;
    return contentMid > rowMid ? x < minL : x > maxR;
  };
  var waitForDom = function (root, check, ms) {
    return new Promise(function (resolve) {
      var imm = check();
      if (imm !== undefined) return resolve(imm);
      var obs = new MutationObserver(function () {
        var f = check();
        if (f !== undefined) { clearTimeout(t); obs.disconnect(); resolve(f); }
      });
      obs.observe(root, { childList: true, subtree: true });
      var t = setTimeout(function () { obs.disconnect(); resolve(check()); }, ms || 400);
    });
  };
  var replyBusy = false;
  var triggerReply = async function (row) {
    if (replyBusy) return;
    replyBusy = true;
    try {
      var getBtns = function () { return Array.prototype.slice.call(row.querySelectorAll('[role="toolbar"] [role="button"]')); };
      if (!getBtns().length) {
        var target = row.querySelector('[data-message-id]') || row;
        target.dispatchEvent(new MouseEvent('mouseover', { bubbles: true, cancelable: true, view: window }));
        target.dispatchEvent(new MouseEvent('mouseenter', { bubbles: false, cancelable: true, view: window }));
        await waitForDom(row, function () { return getBtns().length ? true : undefined; }, 400);
      }
      var direct = getBtns().find(isReplyBtn);
      if (direct) {
        direct.click();
        var c = composer();
        if (c) c.focus();
        return;
      }
      var more = messageMoreBtn(row);
      if (!more) return;
      var existing = new Set(Array.prototype.slice.call(document.querySelectorAll('[role="menu"]:not([data-rh-ui="reactions"])')).filter(isVisibleEl));
      more.click();
      var item = await waitForDom(document.body || document.documentElement, function () {
        var menus = document.querySelectorAll('[role="menu"]:not([data-rh-ui="reactions"])');
        var sawNew = false;
        for (var i = 0; i < menus.length; i++) {
          if (existing.has(menus[i]) || !isVisibleEl(menus[i])) continue;
          var items = menus[i].querySelectorAll('[role="menuitem"]');
          if (items.length) sawNew = true;
          for (var j = 0; j < items.length; j++) {
            if (!isVisibleEl(items[j])) continue;
            var txt = ((items[j].getAttribute('aria-label') || '') + ' ' + (items[j].textContent || '')).trim();
            if (REPLY_LABEL_RE.test(txt)) return items[j];
          }
        }
        return sawNew ? null : undefined;
      }, 420);
      if (item) {
        item.click();
        var c2 = composer();
        if (c2) c2.focus();
      } else {
        dismissMenu();
      }
    } finally {
      replyBusy = false;
    }
  };
  document.addEventListener('dblclick', function (ev) {
    if (!onChatsPage() || viewerOpen) return;
    if (!(ev.target instanceof Element)) return;
    if (ev.target.closest('a[href], button, [role="button"], [role="slider"], [role="progressbar"], img, [role="img"], video, audio, canvas, svg, blockquote, [role="toolbar"], [dir="auto"], [data-scope="date_break"], input, textarea, [contenteditable="true"]')) return;
    var row = findMsgRowForDbl(ev.target);
    if (!row || !isEmptySpaceInRow(row, ev.clientX, ev.clientY)) return;
    ev.preventDefault();
    var sel = window.getSelection();
    if (sel) sel.removeAllRanges();
    triggerReply(row).catch(function () {});
  }, true);

  // --- 13. Desktop Keyboard Shortcuts (Zero Conflict with RustHub's Ctrl+1..9 / Ctrl+Tab / Ctrl+W / Ctrl+T) ---
  var chatLinks = function () {
    return Array.prototype.slice.call(document.querySelectorAll('[role="grid"] [role="row"] a[href*="/messages/"], [role="grid"] [role="row"] a[href*="/t/"]')).filter(isVisibleEl);
  };
  window.addEventListener('keydown', function (ev) {
    if (!onChatsPage() || ev.isComposing || ev.defaultPrevented) return;
    if (ev.key === 'Escape' && ev.isTrusted && !viewerOpen && !document.querySelector('[role="dialog"], [role="menu"]')) {
      var cancel = Array.prototype.slice.call(document.querySelectorAll('[data-rh-ui="record-cancel"]')).find(isVisibleEl);
      if (cancel) {
        ev.preventDefault();
        ev.stopPropagation();
        cancel.click();
      }
      return;
    }
    if (!ev.ctrlKey || ev.altKey || ev.metaKey) return;
    if (!ev.shiftKey && ev.code === 'KeyK') {
      var inputs = Array.prototype.slice.call(document.querySelectorAll('input[type="search"]'));
      var inp = inputs.find(isVisibleEl) || inputs.find(function (el) { return Boolean(el.closest('[role="navigation"]')); });
      if (inp) { ev.preventDefault(); ev.stopPropagation(); inp.focus(); inp.select(); }
    } else if (!ev.shiftKey && ev.code === 'KeyN') {
      var newBtn = document.querySelector('a[href="/messages/new/"], a[href="/new/"]');
      if (newBtn) { ev.preventDefault(); ev.stopPropagation(); newBtn.click(); }
    } else if (ev.shiftKey && (ev.code === 'BracketRight' || ev.code === 'BracketLeft')) {
      var links = chatLinks();
      if (!links.length) return;
      var step = ev.code === 'BracketRight' ? 1 : -1;
      var cur = links.findIndex(function (l) { try { return new URL(l.href).pathname === location.pathname; } catch { return false; } });
      var target = links[Math.max(0, Math.min(links.length - 1, (cur < 0 ? 0 : cur) + step))];
      if (target) { ev.preventDefault(); ev.stopPropagation(); target.click(); }
    }
  }, true);

  // --- 14. Rich Native Notifications Enhancement + Non-Muted Unread Counter + DOM Chat-Row Fallback ---
  var shownTags = new Set();
  var lastPageNotifTs = 0;
  var raisingFallback = false;
  var BaseNotif = typeof window.Notification === 'function' ? window.Notification : null;
  var notifPermPromise = null;
  var ensureNotifPermission = function () {
    if (!BaseNotif) return Promise.resolve('denied');
    if (BaseNotif.permission !== 'default') return Promise.resolve(BaseNotif.permission);
    if (typeof BaseNotif.requestPermission !== 'function') return Promise.resolve('default');
    if (!notifPermPromise) {
      try {
        notifPermPromise = Promise.resolve(BaseNotif.requestPermission()).catch(function () {
          return BaseNotif.permission || 'default';
        }).then(function (res) {
          notifPermPromise = null;
          return res || BaseNotif.permission || 'default';
        });
      } catch {
        notifPermPromise = null;
        return Promise.resolve(BaseNotif.permission || 'default');
      }
    }
    return notifPermPromise;
  };
  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', function () { ensureNotifPermission(); }, { once: true });
  } else {
    ensureNotifPermission();
  }

  // Keep navigator.permissions in sync AND proactively obtain real WebView2 Notification grant on fresh profiles
  if (navigator.permissions && navigator.permissions.query) {
    var origPermQuery = navigator.permissions.query.bind(navigator.permissions);
    navigator.permissions.query = function (desc) {
      if (desc && desc.name === 'notifications') {
        ensureNotifPermission();
        return Promise.resolve({ name: 'notifications', state: 'granted', onchange: null, addEventListener: function () {}, removeEventListener: function () {} });
      }
      return origPermQuery(desc);
    };
  }

  // Wrap Notification (stacks cleanly on RustHub's base focus_tab wrapper) for dedup + privacy avatar hiding + pageNotifiedUpTo tracking
  if (BaseNotif) {
    var spawnNativeNotif = function (title, opts, fromFallback) {
      if (!fromFallback) lastPageNotifTs = Date.now();
      if (opts.tag) {
        var tagKey = String(opts.tag);
        if (shownTags.has(tagKey)) {
          return { close: function () {}, addEventListener: function () {}, removeEventListener: function () {} };
        }
        shownTags.add(tagKey);
        if (shownTags.size > 400) shownTags.delete(shownTags.values().next().value);
        var pm = pageMessages.get(tagKey);
        if (pm && !fromFallback && pm.sent > (pageNotifiedUpTo.get(pm.thread) || 0)) {
          pageNotifiedUpTo.set(pm.thread, pm.sent);
        }
      }
      var n = new BaseNotif(title, opts);
      try {
        n.addEventListener('click', function () {
          postToHub({ type: 'focus_tab' });
          window.focus();
        });
      } catch {}
      return n;
    };
    var MsgrNotif = function (title, options) {
      var opts = options ? Object.assign({}, options) : {};
      opts.requireInteraction = false;
      var fromFallback = raisingFallback;
      if (opt.hideAvatars || opt.redactMode) {
        delete opts.icon;
      }
      if (opt.redactMode) {
        delete opts.image;
        title = 'Messenger';
        opts.body = say('New message', 'Tin nhắn mới');
      }
      if (BaseNotif.permission === 'default') {
        var cancelled = false;
        var real = null;
        var queued = [];
        var stub = {
          onclick: null,
          close: function () { cancelled = true; if (real && real.close) real.close(); },
          addEventListener: function (t, fn, o) {
            if (real && real.addEventListener) real.addEventListener(t, fn, o);
            else queued.push([t, fn, o]);
          },
          removeEventListener: function (t, fn, o) {
            if (real && real.removeEventListener) real.removeEventListener(t, fn, o);
          }
        };
        ensureNotifPermission().then(function (perm) {
          if (cancelled || perm !== 'granted') return;
          real = spawnNativeNotif(title, opts, fromFallback);
          if (typeof stub.onclick === 'function' && real && real.addEventListener) {
            try { real.addEventListener('click', stub.onclick); } catch {}
          }
          for (var i = 0; i < queued.length; i++) {
            try { if (real && real.addEventListener) real.addEventListener(queued[i][0], queued[i][1], queued[i][2]); } catch {}
          }
          queued.length = 0;
        });
        return stub;
      }
      if (BaseNotif.permission !== 'granted') {
        return { close: function () {}, addEventListener: function () {}, removeEventListener: function () {} };
      }
      return spawnNativeNotif(title, opts, fromFallback);
    };
    MsgrNotif.prototype = BaseNotif.prototype;
    Object.defineProperty(MsgrNotif, 'permission', { get: function () { return BaseNotif.permission; } });
    if (BaseNotif.requestPermission) MsgrNotif.requestPermission = BaseNotif.requestPermission.bind(BaseNotif);
    if ('maxActions' in BaseNotif) Object.defineProperty(MsgrNotif, 'maxActions', { get: function () { return BaseNotif.maxActions; } });
    window.Notification = MsgrNotif;
    if (window.ServiceWorkerRegistration && ServiceWorkerRegistration.prototype) {
      ServiceWorkerRegistration.prototype.showNotification = function (title, options) {
        new window.Notification(title, options);
        return Promise.resolve();
      };
    }
  }

  var rowTexts = function (row) {
    var out = [];
    var walker = document.createTreeWalker(row, NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT);
    for (var node = walker.nextNode(); node; node = walker.nextNode()) {
      var isEmoji = node instanceof HTMLImageElement && node.alt && node.getBoundingClientRect().width <= 24;
      if (node.nodeType !== Node.TEXT_NODE && !isEmoji) continue;
      var text = isEmoji ? node.alt : (node.textContent || '').trim();
      var box = (isEmoji ? node : node.parentElement);
      var rect = box && box.getBoundingClientRect ? box.getBoundingClientRect() : null;
      if (text && rect) out.push({ text: text, visible: rect.width > 1 && rect.height > 1 });
    }
    return out;
  };
  var isUnreadDomRow = function (row) {
    var texts = rowTexts(row);
    var nameIdx = texts.findIndex(function (p) { return p.visible; });
    return nameIdx >= 0 && texts.slice(nameIdx + 1).some(function (p) { return !p.visible; });
  };
  var chatSummary = function (row) {
    var vis = rowTexts(row).filter(function (p) { return p.visible; }).map(function (p) { return p.text; });
    var dot = vis.lastIndexOf('·');
    var prev = (dot > 0 ? vis.slice(1, dot) : vis.slice(1)).join(' ').replace(/\s+/g, ' ');
    return { name: vis[0] || '', preview: prev };
  };
  var isMutedThread = function (chat) {
    var until = int64(chat && chat.muteExpireTimeMs);
    return until === -1n || until > BigInt(Math.floor(serverNow()));
  };
  var getUnreadRows = async function (rows) {
    var isUnreadFn = null;
    try {
      await loadModules(['ReQL', 'LSDatabaseSingleton', 'MWPIsThreadUnread']);
      var ReQL = window.require('ReQL');
      var db = await window.require('LSDatabaseSingleton').LSDatabaseSingleton;
      var checker = window.require('MWPIsThreadUnread').isThreadUnreadForViewer;
      if (typeof checker === 'function') {
        isUnreadFn = async function (tid) {
          var chat = await ReQL.firstAsync(ReQL.fromTableAscending(db.tables.threads).getKeyRange(int64Key(tid)));
          return chat ? (checker(chat) && !isMutedThread(chat)) : undefined;
        };
      }
    } catch {}
    var seen = new Set();
    var unread = [];
    for (var i = 0; i < rows.length; i++) {
      var href = rows[i].getAttribute('href') || '';
      if (seen.has(href)) continue;
      seen.add(href);
      var m = href.match(/\/t\/(\d+)/);
      var known = (m && isUnreadFn) ? await isUnreadFn(m[1]).catch(function () { return undefined; }) : undefined;
      if (known === true || (known === undefined && isUnreadDomRow(rows[i]))) unread.push(rows[i]);
    }
    unread.fromMessenger = Boolean(isUnreadFn);
    return unread;
  };

  var fallbackShown = new Map();
  var notifyNewestFallback = async function () {
    if (Date.now() - lastPageNotifTs < 4000) return;
    if (typeof window.Notification !== 'function') return;
    if (window.Notification.permission === 'default') await ensureNotifPermission();
    if (window.Notification.permission !== 'granted') return;
    var links = chatLinks();
    if (!links.length) return;
    var unread = await getUnreadRows(links);
    var cand = unread.length || unread.fromMessenger ? unread : links.slice(0, 1);
    var picked = null;
    var pickedRecord = null;
    var me = currentUserId();
    for (var i = 0; i < cand.length; i++) {
      var row = cand[i];
      var m = (row.getAttribute('href') || '').match(/\/t\/(\d+)/);
      var rec = null;
      if (m) {
        try {
          await loadModules(['ReQL', 'LSDatabaseSingleton']);
          var ReQL = window.require('ReQL');
          var db = await window.require('LSDatabaseSingleton').LSDatabaseSingleton;
          var ch = await ReQL.firstAsync(ReQL.fromTableAscending(db.tables.threads).getKeyRange(int64Key(m[1])));
          if (ch) rec = { thread: m[1], chat: ch };
        } catch {}
      }
      if (rec && me) {
        var act = Number(int64(rec.chat.lastActivityTimestampMs));
        var isOwn = int64(rec.chat.snippetSenderContactId) === BigInt(me);
        var tooOld = serverNow() - act > LATE_MS;
        var alreadyPage = act <= (pageNotifiedUpTo.get(rec.thread) || -1);
        if (isOwn || tooOld || alreadyPage) continue;
      }
      picked = row;
      pickedRecord = rec;
      break;
    }
    if (!picked || Date.now() - lastPageNotifTs < 4000) return;
    var sum = chatSummary(picked);
    var href = picked.getAttribute('href') || '';
    var said = sum.name + '\n' + sum.preview;
    var actTs = pickedRecord ? Number(int64(pickedRecord.chat.lastActivityTimestampMs)) : null;
    var prev = fallbackShown.get(href);
    if (prev) {
      if (actTs !== null && actTs === prev.act) return;
      if (said === prev.said) return;
    }
    fallbackShown.set(href, { said: said, act: actTs });
    if (fallbackShown.size > 100) fallbackShown.delete(fallbackShown.keys().next().value);
    raisingFallback = true;
    try {
      var img = picked.querySelector('img');
      var n = new window.Notification(sum.name || 'Messenger', {
        body: sum.preview || say('New message', 'Tin nhắn mới'),
        icon: (!opt.hideAvatars && img) ? img.currentSrc : undefined,
        __rhSynth: true,
      });
      n.onclick = function () {
        postToHub({ type: 'focus_tab' });
        window.focus();
        var target = chatLinks().find(function (l) { return l.getAttribute('href') === href; });
        if (target) target.click();
      };
    } finally {
      raisingFallback = false;
    }
  };

  // Event-driven unread badge observer (fires ONLY when the chat list grid mutates; 0 idle polling!)
  if (!isPopup) {
    var lastUnreadSent = -1;
    var unreadTimer = 0;
    var fallbackNotifTimer = 0;
    var unreadRunning = false;
    var watchedGrid = null;
    var runUnreadCheck = async function () {
      if (unreadRunning || !onChatsPage() || performance.now() - lastScrollAt < 900) return;
      unreadRunning = true;
      try {
        var links = chatLinks();
        if (!links.length) return;
        var cnt = (await getUnreadRows(links)).length;
        if (cnt === lastUnreadSent) return;
        var rose = lastUnreadSent >= 0 && cnt > lastUnreadSent && performance.now() > 8000;
        lastUnreadSent = cnt;
        postToHub({ type: 'messenger_unread', count: cnt });
        if (rose && (!document.hasFocus() || document.hidden)) {
          clearTimeout(fallbackNotifTimer);
          fallbackNotifTimer = setTimeout(function () { notifyNewestFallback().catch(function () {}); }, 1400);
        }
      } finally {
        unreadRunning = false;
      }
    };
    var scheduleUnreadCheck = function (delay) {
      clearTimeout(unreadTimer);
      unreadTimer = setTimeout(function () { runUnreadCheck().catch(function () {}); }, delay || 1100);
    };
    var gridObs = new MutationObserver(function () { scheduleUnreadCheck(1100); });
    var attachGridObs = function () {
      if (!onChatsPage()) return;
      if (watchedGrid && !watchedGrid.isConnected) {
        gridObs.disconnect();
        watchedGrid = null;
      }
      var firstLink = document.querySelector('[role="grid"] [role="row"] a[href*="/messages/"], [role="grid"] [role="row"] a[href*="/t/"]');
      var grid = firstLink && firstLink.closest('[role="grid"]');
      if (grid && (!watchedGrid || !watchedGrid.isConnected || grid !== watchedGrid)) {
        gridObs.disconnect();
        watchedGrid = grid;
        gridObs.observe(grid, { subtree: true, childList: true, characterData: true, attributes: true });
        scheduleUnreadCheck(800);
      }
    };
    ensureGridObserver = attachGridObs;
    var bootGridTries = 0;
    var bootGridInt = setInterval(function () {
      attachGridObs();
      syncPanes();
      bootGridTries += 1;
      if (watchedGrid || bootGridTries >= 24) clearInterval(bootGridInt);
    }, 500);
    document.addEventListener('visibilitychange', function () {
      if (!document.hidden) { attachGridObs(); scheduleUnreadCheck(600); }
    });
  }

  // --- 15. Pinned Chats (Server-Synced Mobile Pins + Per-Account Local Pins in localStorage) ---
  if (opt.pinnedChats && !isPopup) {
    var PIN_SLOT = 'cr:34927';
    var PIN_UTILS = 'MWLSPinnedThreadUtils';
    var PIN_BIT = 16384n;
    var MAX_PINS = 40;
    var TID_RE = /^\d{1,32}$/;
    var PIN_SVG = 'M16 3a1 1 0 0 1 .7 1.7L15 6.4v3.2l2.4 2.4a1 1 0 0 1-.7 1.7H13v5.8a1 1 0 1 1-2 0v-5.8H7.3a1 1 0 0 1-.7-1.7L9 9.6V6.4L7.3 4.7A1 1 0 0 1 8 3h8Z';

    var sanitizeIds = function (arr, limit) {
      if (!Array.isArray(arr)) return [];
      var seen = new Set();
      var out = [];
      for (var i = 0; i < arr.length && out.length < (limit || MAX_PINS); i++) {
        var s = typeof arr[i] === 'string' ? arr[i] : '';
        if (TID_RE.test(s) && !seen.has(s)) { seen.add(s); out.push(s); }
      }
      return out;
    };
    var normPins = function (raw) {
      if (!raw || typeof raw !== 'object') return { pinned: [], hidden: [], order: [] };
      var hidden = sanitizeIds(raw.hidden, MAX_PINS);
      var hset = new Set(hidden);
      var pinned = sanitizeIds(raw.pinned, MAX_PINS).filter(function (id) { return !hset.has(id); });
      var order = sanitizeIds(raw.order, MAX_PINS * 2).filter(function (id) { return !hset.has(id); });
      return { pinned: pinned, hidden: hidden, order: order };
    };
    var acctId = function () {
      var id = currentUserId();
      return (id && TID_RE.test(String(id)) && String(id) !== '0') ? String(id) : null;
    };
    var pinStoreKey = function (aid) { return 'rh.messenger.pins.' + aid; };
    var loadedAcct = null;
    var localPins = { pinned: [], hidden: [], order: [] };
    var serverPins = [];
    var pinSnap = [];
    var pinIdSet = new Set();
    var serverPinSet = new Set();
    var pinListeners = new Set();

    var loadLocalPinsFor = function (aid) {
      if (!aid || aid === loadedAcct) return;
      loadedAcct = aid;
      try {
        localPins = normPins(JSON.parse(localStorage.getItem(pinStoreKey(aid)) || 'null'));
      } catch {
        localPins = { pinned: [], hidden: [], order: [] };
      }
    };
    var ensureLocalPinsLoaded = function () {
      var aid = acctId();
      if (aid && aid !== loadedAcct) {
        loadLocalPinsFor(aid);
      }
      return aid;
    };
    var computePins = function () {
      var aid = ensureLocalPinsLoaded();
      if (!aid) return [];
      var hset = new Set(localPins.hidden);
      var sset = new Set();
      var byId = new Map();
      var defs = [];
      for (var i = 0; i < serverPins.length; i++) {
        var e = serverPins[i];
        if (!e || !TID_RE.test(e.id)) continue;
        sset.add(e.id);
        if (hset.has(e.id) || byId.has(e.id)) continue;
        var it = { id: e.id, source: 'synced' };
        byId.set(e.id, it);
        defs.push(it);
      }
      for (var j = 0; j < localPins.pinned.length; j++) {
        var id = localPins.pinned[j];
        if (sset.has(id) || hset.has(id) || byId.has(id)) continue;
        var lit = { id: id, source: 'local' };
        byId.set(id, lit);
        defs.push(lit);
      }
      if (!localPins.order.length) return defs;
      var ord = [];
      var placed = new Set();
      for (var k = 0; k < localPins.order.length; k++) {
        var oid = localPins.order[k];
        var item = byId.get(oid);
        if (item && !placed.has(oid)) { placed.add(oid); ord.push(item); }
      }
      for (var d = 0; d < defs.length; d++) {
        if (!placed.has(defs[d].id)) ord.push(defs[d]);
      }
      return ord;
    };
    var emitPins = function (force) {
      var next = computePins();
      var same = !force && next.length === pinSnap.length && next.every(function (it, idx) {
        return pinSnap[idx] && it.id === pinSnap[idx].id && it.source === pinSnap[idx].source;
      });
      if (same) return;
      pinSnap = next;
      pinIdSet = new Set(next.map(function (it) { return it.id; }));
      pinListeners.forEach(function (fn) { try { fn(); } catch {} });
    };
    var saveLocalPins = function (next) {
      var aid = ensureLocalPinsLoaded();
      if (!aid) return;
      localPins = normPins(next);
      try { localStorage.setItem(pinStoreKey(aid), JSON.stringify(localPins)); } catch {}
      emitPins(true);
    };
    var pinThread = function (tid) {
      if (!ensureLocalPinsLoaded() || !TID_RE.test(tid)) return;
      if (localPins.hidden.indexOf(tid) !== -1 && serverPinSet.has(tid)) {
        saveLocalPins({ pinned: localPins.pinned, hidden: localPins.hidden.filter(function (x) { return x !== tid; }), order: localPins.order });
        return;
      }
      if (pinIdSet.has(tid) || localPins.pinned.length >= MAX_PINS) return;
      saveLocalPins({
        pinned: localPins.pinned.concat([tid]),
        hidden: localPins.hidden.filter(function (x) { return x !== tid; }),
        order: localPins.order.length ? localPins.order.concat([tid]) : [],
      });
    };
    var unpinThread = function (tid) {
      if (!ensureLocalPinsLoaded() || !TID_RE.test(tid)) return;
      var isSrv = serverPinSet.has(tid);
      saveLocalPins({
        pinned: localPins.pinned.filter(function (x) { return x !== tid; }),
        hidden: (isSrv && localPins.hidden.indexOf(tid) === -1) ? localPins.hidden.concat([tid]) : localPins.hidden,
        order: localPins.order.filter(function (x) { return x !== tid; }),
      });
    };
    var movePin = function (tid, delta) {
      if (!ensureLocalPinsLoaded()) return;
      var ids = pinSnap.map(function (x) { return x.id; });
      var i = ids.indexOf(tid);
      var t = i + delta;
      if (i < 0 || t < 0 || t >= ids.length) return;
      var tmp = ids[i]; ids[i] = ids[t]; ids[t] = tmp;
      saveLocalPins({ pinned: localPins.pinned, hidden: localPins.hidden, order: ids });
    };

    var pinnedStore = {
      subscribe: function (fn) {
        pinListeners.add(fn);
        if (acctId() && acctId() !== loadedAcct) {
          Promise.resolve().then(function () { emitPins(false); });
        }
        return function () { pinListeners.delete(fn); };
      },
      getSnapshot: function () { return pinSnap; },
      getIds: function () { return pinIdSet; },
    };
    refreshPinsLocale = function () { emitPins(true); };

    var syncServerPins = async function () {
      try {
        emitPins(false);
        await loadModules(['ReQL', 'LSDatabaseSingleton']);
        var ReQL = window.require('ReQL');
        var db = await window.require('LSDatabaseSingleton').LSDatabaseSingleton;
        if (!db || !db.tables || !db.tables.threads) return;
        var readNow = async function () {
          try {
            var q = (typeof db.tables.threads.index === 'function' && typeof ReQL.fromTableDescending === 'function')
              ? ReQL.fromTableDescending(db.tables.threads.index('lastActivityTimestampMs')).take(200)
              : ReQL.fromTableAscending(db.tables.threads).take(200);
            var rows = await ReQL.toArrayAsync(q);
            var found = [];
            for (var i = 0; i < rows.length; i++) {
              var th = rows[i];
              if (th.folderName !== 'inbox' || int64(th.parentThreadKey) !== 0n) continue;
              if ((int64(th.threadTags) & PIN_BIT) === 0n) continue;
              var id = String(int64(th.threadKey));
              if (TID_RE.test(id)) found.push({ id: id, act: Number(int64(th.lastActivityTimestampMs)) });
            }
            found.sort(function (a, b) { return b.act - a.act; });
            serverPins = found;
            serverPinSet = new Set(found.map(function (x) { return x.id; }));
            emitPins(false);
          } catch {}
        };
        await readNow();
        var tbl = ReQL.fromTableAscending(db.tables.threads);
        var srvDeb = 0;
        if (tbl && typeof tbl.subscribe === 'function') {
          tbl.subscribe(function () { clearTimeout(srvDeb); srvDeb = setTimeout(readNow, 1200); });
        }
      } catch {} finally {
        emitPins(false);
      }
    };
    document.addEventListener('DOMContentLoaded', function () { setTimeout(function () { emitPins(false); }, 400); });
    window.addEventListener('load', function () { emitPins(false); setTimeout(syncServerPins, 1500); });

    var isNonInbox = function () { return /^\/messages\/(archived|requests|filtered|marketplace|spam)(\/|$)/.test(location.pathname); };
    var isPinnedView = function (props, toStr) {
      if (!props || props.lsEntryPoint !== 'inboxThreadList' || props.customThreadFilter != null || isNonInbox()) return false;
      if (props.filter == null) return true;
      try { return String(toStr(props.filter)) === '0'; } catch { return false; }
    };
    var hasFns = function (o, fns) { return Boolean(o && fns.every(function (n) { return typeof o[n] === 'function'; })); };
    var sameArity = function (fn, orig) { try { Object.defineProperty(fn, 'length', { value: orig.length }); } catch {} return fn; };

    function createPinnedParts(load) {
      var react = load('react');
      var i64 = load('I64');
      var queries = load('ReQL');
      var suspense = load('ReQLSuspense');
      var useReStore = moduleFunction(load('useReStore'));
      var ThreadListItem = moduleFunction(load('MWThreadListItem.react'));
      var ThreadKeyMod = load('MWThreadKey.react');
      var ThreadKeyProvider = ThreadKeyMod && ThreadKeyMod.MWThreadKeyProvider;
      var DialogProvider = moduleFunction(load('CometTransientDialogProvider.react'));
      if (!hasFns(react, ['createElement', 'createContext', 'useContext', 'useSyncExternalStore', 'useMemo'])
          || !react.Suspense || typeof react.Component !== 'function'
          || !hasFns(i64, ['of_string', 'to_string', 'equal'])
          || !hasFns(queries, ['fromTableAscending']) || !hasFns(suspense, ['useFirst'])
          || typeof useReStore !== 'function' || !ThreadListItem || !ThreadKeyProvider || !DialogProvider) {
        return null;
      }
      var h = react.createElement;
      var ListView = react.createContext(false);
      var failed = false;
      var failL = new Set();
      var subscribeFail = function (l) { failL.add(l); return function () { failL.delete(l); }; };
      var getFailed = function () { return failed; };
      class PinBoundary extends react.Component {
        constructor(p) { super(p); this.state = { err: false }; }
        static getDerivedStateFromError() { return { err: true }; }
        componentDidCatch() { failed = true; failL.forEach(function (f) { f(); }); }
        render() { return this.state.err ? null : (this.props.children || null); }
      }
      function PinBadge(p) {
        var synced = p.source === 'synced';
        var tip = synced ? say('Pinned (synced)', 'Đã ghim (đồng bộ)') : say('Pinned on this device', 'Đã ghim trên máy này');
        return h('span', { className: 'rh-pin-badge', 'data-source': p.source, title: tip, 'aria-label': tip },
          h('svg', { viewBox: '0 0 24 24', width: 13, height: 13, 'aria-hidden': 'true' },
            h('path', { d: PIN_SVG, fill: synced ? 'currentColor' : 'none', stroke: synced ? 'none' : 'currentColor', strokeWidth: synced ? 0 : 1.75, strokeLinejoin: 'round' })
          )
        );
      }
      function PinnedRow(p) {
        var db = useReStore();
        var thread = suspense.useFirst(function () {
          return queries.fromTableAscending(db && db.tables && db.tables.threads).getKeyRange(i64.of_string(p.pin.id));
        }, [db, p.pin.id], 'RHPinned.row');
        if (!thread || (thread.folderName && thread.folderName !== 'inbox')) return null;
        if (p.list.parentThreadKey != null && !i64.equal(thread.parentThreadKey, p.list.parentThreadKey)) return null;
        var sel = p.list.selectedThreadKey != null && i64.equal(p.list.selectedThreadKey, thread.threadKey);
        return h('div', { className: 'rh-pinned-row', 'data-rh-thread-id': p.pin.id },
          h(ThreadKeyProvider, { id: thread.threadKey },
            h(DialogProvider, null,
              h(ThreadListItem, {
                lsEntryPoint: p.list.lsEntryPoint,
                lsSubEntryPoint: p.list.lsSubEntryPoint,
                messagingEntrypoint: p.list.messagingEntrypoint,
                onClose: p.list.onClose,
                selected: sel,
                showFollowUpReminder: false,
                size: 56,
                thread: thread,
              })
            )
          ),
          h(PinBadge, { source: p.pin.source })
        );
      }
      function PinnedSection(props) {
        var shown = react.useContext(ListView);
        var pins = react.useSyncExternalStore(pinnedStore.subscribe, pinnedStore.getSnapshot);
        var isBad = react.useSyncExternalStore(subscribeFail, getFailed);
        if (!shown || isBad || !pins.length) return null;
        return h(PinBoundary, null,
          h('div', { className: 'rh-pinned-chats', role: 'rowgroup' },
            pins.map(function (pin) { return h(react.Suspense, { key: pin.id, fallback: null }, h(PinnedRow, { pin: pin, list: props })); })
          )
        );
      }
      var utilsCache = new WeakMap();
      return {
        Section: PinnedSection,
        utils: function (orig) {
          if (!orig || typeof orig.useFilterPinnedThreads !== 'function') return orig;
          var p = utilsCache.get(orig);
          if (!p) {
            var baseHook = orig.useFilterPinnedThreads;
            p = Object.assign({}, orig, {
              useFilterPinnedThreads: function () {
                var baseFn = baseHook.apply(this, arguments);
                var shown = react.useContext(ListView);
                var ids = react.useSyncExternalStore(pinnedStore.subscribe, pinnedStore.getIds);
                var isBad = react.useSyncExternalStore(subscribeFail, getFailed);
                return react.useMemo(function () {
                  if (!shown || isBad || !ids.size || typeof baseFn !== 'function') return baseFn;
                  return function (th) {
                    if (!baseFn(th)) return false;
                    try { return th.threadKey == null || !ids.has(String(i64.to_string(th.threadKey))); } catch { return true; }
                  };
                }, [baseFn, shown, ids, isBad]);
              },
            });
            utilsCache.set(orig, p);
          }
          return p;
        },
        wrapList: function (List) {
          return function RHPinnedThreadList(props) {
            var shown = isPinnedView(props, function (v) { return i64.to_string(v); });
            return h(ListView.Provider, { value: shown }, h(List, props));
          };
        },
      };
    }

    wrapPinnedThreadListFactory = function (factory) {
      return sameArity(function () {
        var args = Array.prototype.slice.call(arguments);
        var req = args[1];
        var load = args[3];
        if (typeof req !== 'function' || typeof load !== 'function') return Reflect.apply(factory, this, args);
        var parts = null;
        try { parts = createPinnedParts(load); } catch {}
        args[1] = sameArity(function () {
          if (parts && arguments[0] === PIN_SLOT) return parts.Section;
          var v = Reflect.apply(req, this, arguments);
          return (parts && arguments[0] === PIN_UTILS) ? parts.utils(v) : v;
        }, req);
        args[3] = sameArity(function () {
          if (parts && arguments[0] === PIN_SLOT) return parts.Section;
          var v = Reflect.apply(load, this, arguments);
          return (parts && arguments[0] === PIN_UTILS) ? parts.utils(v) : v;
        }, load);
        var res = Reflect.apply(factory, this, args);
        try {
          var cands = [res].concat(args.slice(-2));
          for (var i = 0; i < cands.length; i++) {
            var ex = (cands[i] && typeof cands[i].default === 'function') ? cands[i] : (cands[i] && cands[i].exports && typeof cands[i].exports.default === 'function' ? cands[i].exports : null);
            if (parts && ex) { ex.default = parts.wrapList(ex.default); break; }
          }
        } catch {}
        return res;
      }, factory);
    };

    // Inject "Ghim đoạn chat" / "Bỏ ghim" into Messenger's native thread menu (⋯ & right-click)
    var PIN_ITEM = 'data-rh-pin-item';
    var pendingMenu = null;
    var menuObs = null;
    var menuInitTout = 0;
    var menuTout = 0;
    var stopMenuWatch = function () {
      clearTimeout(menuInitTout);
      menuInitTout = 0;
      clearTimeout(menuTout);
      menuTout = 0;
      if (menuObs) { menuObs.disconnect(); menuObs = null; }
      pendingMenu = null;
    };
    var clearPinItems = function () {
      var els = document.querySelectorAll('[' + PIN_ITEM + ']');
      for (var i = 0; i < els.length; i++) els[i].remove();
    };
    var threadIdOf = function (row) {
      var d = row && row.closest && row.closest('[data-rh-thread-id]');
      if (d) return d.getAttribute('data-rh-thread-id');
      var a = row && row.querySelector && row.querySelector('a[href*="/t/"]');
      var m = a && (a.getAttribute('href') || '').match(/\/t\/(\d+)/);
      return m ? m[1] : null;
    };
    var pinSpecs = function (tid) {
      if (!ensureLocalPinsLoaded() || !TID_RE.test(tid)) return [];
      emitPins(false);
      var entry = pinSnap.find(function (x) { return x.id === tid; });
      var out = [];
      if (entry) {
        out.push({ act: 'unpin', lbl: entry.source === 'synced' ? say('Hide pin (this PC)', 'Ẩn ghim (máy này)') : say('Unpin chat', 'Bỏ ghim đoạn chat'), run: function () { unpinThread(tid); } });
        var idx = pinSnap.findIndex(function (x) { return x.id === tid; });
        if (idx > 0) out.push({ act: 'up', lbl: say('Move pin up', 'Đưa ghim lên'), run: function () { movePin(tid, -1); } });
        if (idx >= 0 && idx < pinSnap.length - 1) out.push({ act: 'down', lbl: say('Move pin down', 'Đưa ghim xuống'), run: function () { movePin(tid, 1); } });
      } else if (localPins.hidden.indexOf(tid) !== -1 && serverPinSet.has(tid)) {
        out.push({ act: 'restore', lbl: say('Restore synced pin', 'Khôi phục ghim đồng bộ'), run: function () { pinThread(tid); } });
      } else if (localPins.pinned.length < MAX_PINS) {
        out.push({ act: 'pin', lbl: say('Pin chat', 'Ghim đoạn chat'), run: function () { pinThread(tid); } });
      }
      return out;
    };
    var visibleThreadMenu = function () {
      var menus = Array.prototype.slice.call(document.querySelectorAll('[role="menu"]:not([data-rh-ui="reactions"])')).filter(function (m) {
        if (m.closest('[role="main"]')) return false;
        var b = m.getBoundingClientRect();
        return b.width > 0 && b.height > 0 && m.querySelectorAll('[role="menuitem"]:not([' + PIN_ITEM + '])').length >= 2;
      });
      return menus.length ? menus[menus.length - 1] : null;
    };
    var injectPinMenu = function () {
      if (!pendingMenu || Date.now() > pendingMenu.exp) { stopMenuWatch(); return; }
      var menu = visibleThreadMenu();
      if (!menu) {
        // Old menu unmounted/hidden; if React recycles the portal element next tick, treat it as fresh.
        pendingMenu.prev = null;
        return;
      }
      // Never mutate the still-open previous menu (prevents synchronous MutationObserver microtask spin).
      if (menu === pendingMenu.prev) return;
      var tid = pendingMenu.tid;
      var specs = pinSpecs(tid);
      var old = menu.querySelectorAll('[' + PIN_ITEM + ']');
      for (var i = 0; i < old.length; i++) old[i].remove();
      if (specs.length) {
        var first = menu.querySelector('[role="menuitem"]:not([' + PIN_ITEM + '])');
        var parent = (first && first.parentElement) || menu;
        var frag = document.createDocumentFragment();
        specs.forEach(function (sp) {
          var item = document.createElement('div');
          item.className = 'rh-pin-menuitem';
          item.setAttribute('role', 'menuitem');
          item.setAttribute('tabindex', '0');
          item.setAttribute(PIN_ITEM, sp.act);
          item.textContent = (sp.act === 'up' ? '↑ ' : (sp.act === 'down' ? '↓ ' : '📌 ')) + sp.lbl;
          item.addEventListener('click', function (ev) {
            ev.preventDefault();
            ev.stopPropagation();
            sp.run();
            clearPinItems();
            dismissMenu();
          });
          frag.appendChild(item);
        });
        parent.insertBefore(frag, first || parent.firstChild);
      }
      if (menuObs) menuObs.takeRecords();
      stopMenuWatch();
    };
    var noteMenuTrigger = function (row) {
      if (!onChatsPage() || isNonInbox() || !acctId()) { stopMenuWatch(); clearPinItems(); return; }
      var tid = threadIdOf(row);
      if (!tid) { stopMenuWatch(); clearPinItems(); return; }
      var prev = visibleThreadMenu();
      stopMenuWatch();
      pendingMenu = { tid: tid, prev: prev, exp: Date.now() + 1800 };
      menuInitTout = setTimeout(injectPinMenu, 0);
      menuObs = new MutationObserver(injectPinMenu);
      if (document.body) menuObs.observe(document.body, { childList: true, subtree: true });
      menuTout = setTimeout(stopMenuWatch, 1800);
    };
    onThreadMenuOpening = noteMenuTrigger;
    document.addEventListener('mousedown', function (ev) {
      if (ev.button !== 0 || !(ev.target instanceof Element)) return;
      var btn = ev.target.closest('[role="button"][aria-haspopup="menu"]');
      if (!btn) return;
      var row = btn.closest(THREAD_ROW_SEL);
      if (row) noteMenuTrigger(row);
      else { stopMenuWatch(); clearPinItems(); }
    }, { capture: true, passive: true });
    document.addEventListener('keydown', function (ev) {
      if (ev.key === 'Escape') { stopMenuWatch(); clearPinItems(); }
    }, { capture: true, passive: true });
    window.addEventListener('blur', function () { stopMenuWatch(); clearPinItems(); }, { passive: true });

    var pinCss = document.createElement('style');
    pinCss.id = '__rh_msgr_pin_css';
    pinCss.textContent = [
      '.rh-pinned-chats{container-type:inline-size;}',
      '.rh-pinned-row{position:relative;}',
      '.rh-pin-badge{position:absolute;top:7px;inset-inline-end:14px;z-index:2;display:inline-flex;align-items:center;justify-content:center;width:18px;height:18px;border-radius:999px;opacity:.85;}',
      '.rh-pin-badge[data-source="synced"]{color:var(--accent,#0866ff);}',
      '.rh-pin-badge[data-source="local"]{color:var(--secondary-icon,#65676b);}',
      '.rh-pin-menuitem{display:flex;align-items:center;gap:10px;margin:0 8px;padding:8px 10px;border-radius:6px;cursor:pointer;color:var(--primary-text,#050505);font:500 14.5px/20px "Segoe UI",system-ui,sans-serif;user-select:none;}',
      '.rh-pin-menuitem:hover{background:var(--hover-overlay,rgba(0,0,0,0.06));}',
    ].join('\n');
    withRoot(function (root) { root.appendChild(pinCss); });
  }

  // --- 16. Lightweight Top-6 Chat Pre-Warming (Instant Chat Switching, Half of fMess's RAM footprint!) ---
  if (!isPopup) {
    var warmedOnce = false;
    var warmTopChats = async function () {
      if (warmedOnce || document.hidden || !onChatsPage() || navigator.onLine === false) return;
      warmedOnce = true;
      try {
        await loadModules(['ReQL', 'LSDatabaseSingleton', 'LSMessagingThreadTypeUtil', 'MAWPreloadSecureMessages']);
        var ReQL = window.require('ReQL');
        var util = window.require('LSMessagingThreadTypeUtil');
        var db = await window.require('LSDatabaseSingleton').LSDatabaseSingleton;
        var preload = window.require('MAWPreloadSecureMessages').preloadSecureMessages;
        if (typeof preload !== 'function') return;
        var rows = await ReQL.toArrayAsync(ReQL.fromTableDescending(db.tables.threads.index('lastActivityTimestampMs')).take(16));
        var count = 0;
        for (var i = 0; i < rows.length && count < 6; i++) {
          var ch = rows[i];
          if (!util.isMessengerOrE2EEInbox(ch.folderName) || !util.isOpenOrArmadilloFnFThread(ch) || ch.isDisappearingMode) continue;
          if (!util.isArmadilloSecure(ch.threadType)) continue;
          var mapped = await ReQL.firstAsync(ReQL.fromTableAscending(db.tables.mi_act_mapping_table).getKeyRange(ch.threadKey));
          if (!mapped) continue;
          count += 1;
          await Promise.race([preload(db, ch.threadKey, 28, ch.authorityLevel), new Promise(function (r) { setTimeout(r, 8000); })]);
          await new Promise(function (r) { setTimeout(r, 250); });
        }
      } catch {}
    };
    window.addEventListener('load', function () { setTimeout(warmTopChats, 9000); });
  }

  // --- 17. Lightweight Auto-Recovery (PC Sleep / Dead Gateway WS / "Couldn't load chats") ---
  if (!isPopup) {
    var RECOVER_KEY = 'rh.msgr.recoveredAt';
    var bootAt = Date.now();
    var lastTickAt = Date.now();
    var pendingRecoverTimer = 0;
    scheduleRecover = function (reason) {
      if (pendingRecoverTimer) return;
      if (Date.now() - bootAt < 25000) return;
      var cooldown = reason === 'chats error' ? 10 * 60 * 1000 : 2 * 60 * 1000;
      try {
        var prev = Number(sessionStorage.getItem(RECOVER_KEY) || '0');
        if (Date.now() - prev < cooldown) return;
      } catch {}
      var tryReload = function () {
        pendingRecoverTimer = 0;
        if (navigator.onLine === false) return;
        var box = composer();
        if (box && box.textContent && box.textContent.trim()) {
          pendingRecoverTimer = setTimeout(tryReload, 5000);
          return;
        }
        try { sessionStorage.setItem(RECOVER_KEY, String(Date.now())); } catch {}
        location.reload();
      };
      pendingRecoverTimer = setTimeout(tryReload, 4000);
    };
    setInterval(function () {
      var now = Date.now();
      var gap = now - lastTickAt;
      lastTickAt = now;
      if (document.hidden || !onChatsPage() || navigator.onLine === false) return;
      if (gap > 5 * 60 * 1000) {
        scheduleRecover('sleep wake');
        return;
      }
      trackedSockets.forEach(function (info) {
        if (info.everOpened && info.closedAt > 0 && now - info.closedAt > 35000) {
          scheduleRecover('ws down');
        }
      });
    }, 30000);
  }

  // --- 18. Live Option Re-Application API (Zero Reload!) ---
  window.__rhMessengerApply = function (next) {
    if (!next || typeof next !== 'object') return;
    if (typeof next.lang === 'string') {
      var nextLang = next.lang === 'en' ? 'en' : 'vi';
      if (nextLang !== opt.lang) {
        opt.lang = nextLang;
        refreshPinsLocale();
      }
    }
    if (typeof next.blockTyping === 'boolean') opt.blockTyping = next.blockTyping;
    if (typeof next.desktopLayout === 'boolean') {
      opt.desktopLayout = next.desktopLayout;
      withRoot(function (root) { root.toggleAttribute(DESKTOP, opt.desktopLayout && !isPopup); });
      syncPanes();
    }
    if (typeof next.hideAvatars === 'boolean') applyHideAvatars(next.hideAvatars);
    if (typeof next.redactMode === 'boolean') applyRedactMode(next.redactMode);
    if (typeof next.spellCheck === 'boolean') applySpellCheck(next.spellCheck);
  };

  // Apply initial privacy/spellcheck states on boot
  applyHideAvatars(opt.hideAvatars);
  applyRedactMode(opt.redactMode);
  applySpellCheck(opt.spellCheck);
"####;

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
        // RFC 3986 userinfo & query-string spoofs MUST NOT match Messenger!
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
    fn builds_messenger_script_and_live_update() {
        let opt = MessengerOptions {
            block_typing: true,
            redact_mode: true,
            ..Default::default()
        };
        let js = build_messenger_script(&opt);
        assert!(js.contains("useMWLSChatPopperUpper"));
        assert!(js.contains("SoundPlayer"));
        assert!(js.contains("MWThreadList.react"));
        assert!(js.contains("blockTyping:true"));
        assert!(js.contains("redactMode:true"));
        assert!(js.contains("spellCheck:false"));

        let live = build_live_update_js(&opt);
        assert!(live.contains("__rhMessengerApply"));
        assert!(live.contains("blockTyping:true"));
    }
}
