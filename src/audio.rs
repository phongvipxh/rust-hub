use std::collections::HashMap;
use windows::core::{Interface, GUID};
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, AudioSessionStateActive, IAudioSessionControl2, IAudioSessionManager2,
    IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};

#[derive(Debug, Clone, Copy, Default)]
pub struct AudioState {
    pub has_session: bool,
    pub is_active: bool,
    pub is_muted: bool,
    active_sessions: u32,
    active_unmuted: u32,
    total_sessions: u32,
    total_unmuted: u32,
}

impl AudioState {
    fn record(&mut self, active: bool, muted: bool) {
        self.total_sessions = self.total_sessions.saturating_add(1);
        if !muted {
            self.total_unmuted = self.total_unmuted.saturating_add(1);
        }
        if active {
            self.active_sessions = self.active_sessions.saturating_add(1);
            if !muted {
                self.active_unmuted = self.active_unmuted.saturating_add(1);
            }
        }
        self.recompute();
    }

    fn merge(&mut self, other: &AudioState) {
        self.total_sessions = self.total_sessions.saturating_add(other.total_sessions);
        self.total_unmuted = self.total_unmuted.saturating_add(other.total_unmuted);
        self.active_sessions = self.active_sessions.saturating_add(other.active_sessions);
        self.active_unmuted = self.active_unmuted.saturating_add(other.active_unmuted);
        self.recompute();
    }

    fn recompute(&mut self) {
        self.has_session = self.total_sessions > 0;
        self.is_active = self.active_sessions > 0;
        // A process tree is muted ONLY if every active session (or every session if none active) is muted.
        // Prevents a single stale muted WASAPI session from falsely marking live audio playback as muted!
        self.is_muted = if self.active_sessions > 0 {
            self.active_unmuted == 0
        } else if self.total_sessions > 0 {
            self.total_unmuted == 0
        } else {
            false
        };
    }
}

/// Single-pass WASAPI scan reusing an already-created `IMMDeviceEnumerator` (used by the persistent worker thread).
pub fn scan_sessions_with_enumerator(enumerator: &IMMDeviceEnumerator) -> HashMap<u32, AudioState> {
    let mut map: HashMap<u32, AudioState> = HashMap::new();
    unsafe {
        let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) else {
            return map;
        };
        let Ok(mgr): windows::core::Result<IAudioSessionManager2> =
            device.Activate(CLSCTX_ALL, None)
        else {
            return map;
        };
        let Ok(session_enum) = mgr.GetSessionEnumerator() else {
            return map;
        };
        let count = session_enum.GetCount().unwrap_or(0);
        for i in 0..count {
            let Ok(ctl) = session_enum.GetSession(i) else {
                continue;
            };
            let Ok(ctl2): windows::core::Result<IAudioSessionControl2> = ctl.cast() else {
                continue;
            };
            let pid = ctl2.GetProcessId().unwrap_or(0);
            if pid == 0 {
                continue;
            }
            let active = ctl2
                .GetState()
                .map(|s| s == AudioSessionStateActive)
                .unwrap_or(false);
            let muted = ctl2
                .cast::<ISimpleAudioVolume>()
                .and_then(|v| v.GetMute())
                .map(|b| b.as_bool())
                .unwrap_or(false);

            map.entry(pid).or_default().record(active, muted);
        }
    }
    map
}

/// Single-pass WASAPI scan of all audio sessions on the default playback device, mapped by PID.
#[allow(dead_code)]
pub fn scan_sessions_by_pid() -> HashMap<u32, AudioState> {
    unsafe {
        let Ok(enumerator): windows::core::Result<IMMDeviceEnumerator> =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
        else {
            return HashMap::new();
        };
        scan_sessions_with_enumerator(&enumerator)
    }
}

/// Creates a reusable `IMMDeviceEnumerator` on a COM-initialized thread.
pub fn create_device_enumerator() -> Option<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok() }
}

pub fn get_pids_audio_state(
    pids: &[u32],
    snapshot: &HashMap<u32, AudioState>,
) -> AudioState {
    let mut agg = AudioState::default();
    if pids.is_empty() || snapshot.is_empty() {
        return agg;
    }
    for &pid in pids {
        if let Some(st) = snapshot.get(&pid) {
            agg.merge(st);
        }
    }
    agg
}

pub fn get_tree_audio_state_with_map(
    root_pid: u32,
    snapshot: &HashMap<u32, AudioState>,
    proc_map: &crate::sys::ProcessTreeMap,
    exclude_webview2: bool,
    extra_pids: &[u32],
) -> AudioState {
    let mut agg = AudioState::default();
    if root_pid == 0 || snapshot.is_empty() {
        return agg;
    }
    let mut pids = proc_map.pids_under_filtered(root_pid, exclude_webview2);
    for &p in extra_pids {
        if !pids.contains(&p) {
            pids.push(p);
        }
    }
    for pid in pids {
        if let Some(st) = snapshot.get(&pid) {
            agg.merge(st);
        }
    }
    agg
}

pub fn set_process_tree_mute(
    root_pid: u32,
    mute: bool,
    exclude_webview2: bool,
    extra_pids: &[u32],
) -> bool {
    if root_pid == 0 {
        return false;
    }
    let mut pids = crate::sys::ProcessTreeMap::capture()
        .pids_under_filtered(root_pid, exclude_webview2);
    for &p in extra_pids {
        if !pids.contains(&p) {
            pids.push(p);
        }
    }
    if pids.is_empty() {
        return false;
    }
    let mut changed = false;
    unsafe {
        let Ok(enumerator): windows::core::Result<IMMDeviceEnumerator> =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
        else {
            return false;
        };
        let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) else {
            return false;
        };
        let Ok(mgr): windows::core::Result<IAudioSessionManager2> =
            device.Activate(CLSCTX_ALL, None)
        else {
            return false;
        };
        let Ok(session_enum) = mgr.GetSessionEnumerator() else {
            return false;
        };
        let count = session_enum.GetCount().unwrap_or(0);
        let ctx = GUID::zeroed();
        for i in 0..count {
            let Ok(ctl) = session_enum.GetSession(i) else {
                continue;
            };
            let Ok(ctl2): windows::core::Result<IAudioSessionControl2> = ctl.cast() else {
                continue;
            };
            let pid = ctl2.GetProcessId().unwrap_or(0);
            if !pids.contains(&pid) {
                continue;
            }
            if let Ok(vol) = ctl2.cast::<ISimpleAudioVolume>() {
                if vol.SetMute(mute, &ctx).is_ok() {
                    changed = true;
                }
            }
        }
    }
    changed
}
