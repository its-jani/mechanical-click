//! Global low-level keyboard hook (`WH_KEYBOARD_LL`).
//!
//! The hook lives on its own OS thread with a bare `GetMessageW` pump. Nothing
//! per keystroke allocates or locks: repeats are tracked with an atomic bit
//! set, settings and app-mute rules are atomics and events go through bounded
//! channels. The foreground-app probe only runs while app rules are armed and
//! at most once every 150 ms.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Instant;

use crossbeam_channel::{Receiver, Sender, bounded};
use windows::Win32::Foundation::{CloseHandle, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::{
    GetCurrentThreadId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, HC_ACTION,
    KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, PostThreadMessageW, SetWindowsHookExW,
    UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP,
};
use windows::core::PWSTR;

use crate::audio::AudioCmd;
use crate::config::Hotkey;

#[derive(Clone, Copy, Debug)]
pub struct KeyEvent {
    pub vk: u32,
    pub down: bool,
}

static AUDIO_TX: OnceLock<Sender<AudioCmd>> = OnceLock::new();
static UI_TX: OnceLock<Sender<KeyEvent>> = OnceLock::new();
static ENABLED: AtomicBool = AtomicBool::new(true);
static ALLOW_REPEAT: AtomicBool = AtomicBool::new(false);
static RELEASE_SOUND: AtomicBool = AtomicBool::new(true);
static CAPTURE_INJECTED: AtomicBool = AtomicBool::new(false);

/// Quick-add presets offered in Settings; stored normalized when added.
pub const MUTE_PRESETS: [&str; 3] = ["Zoom.exe", "Teams.exe", "Discord.exe"];

/// Upper bound on armed rules; keeps the hook's lock-free rule table fixed.
/// shortcut: rules past this cap are ignored, raise the cap if users need more.
pub const MAX_MUTE_RULES: usize = 32;

/// How long a foreground-process probe stays valid before the next keystroke
/// re-checks it. One probe per 150 ms while typing is invisible in CPU time.
const FOREGROUND_RECHECK_MS: u64 = 150;

static RULE_HASHES: [AtomicU64; MAX_MUTE_RULES] = [const { AtomicU64::new(0) }; MAX_MUTE_RULES];
static RULE_COUNT: AtomicUsize = AtomicUsize::new(0);
static FOREGROUND_MUTED: AtomicBool = AtomicBool::new(false);
static FOREGROUND_CHECKED_MS: AtomicU64 = AtomicU64::new(0);
static CLOCK_EPOCH: OnceLock<Instant> = OnceLock::new();

/// Canonical executable name: basename only, lower-case, `.exe` implied.
pub fn normalize_app_name(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches('"').trim();
    let base = trimmed.rsplit(['\\', '/']).next().unwrap_or("").trim();
    if base.is_empty()
        || base
            .chars()
            .any(|c| c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*'))
    {
        return None;
    }
    let mut name = base.to_lowercase();
    if !name.contains('.') {
        name.push_str(".exe");
    }
    if name == ".exe" || name.ends_with('.') {
        return None;
    }
    Some(name)
}

/// Whether a configured rule and an executable name/path refer to the same app.
pub fn app_matches(rule: &str, exe: &str) -> bool {
    match (normalize_app_name(rule), normalize_app_name(exe)) {
        (Some(rule), Some(exe)) => rule == exe,
        _ => false,
    }
}

/// FNV-1a over normalized UTF-8; keeps the hook's rule table a flat array.
fn name_hash(name: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in name.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn rule_hashes(apps: &[String]) -> Vec<u64> {
    let mut names: Vec<String> = Vec::new();
    for raw in apps {
        let Some(name) = normalize_app_name(raw) else {
            continue;
        };
        if !names.contains(&name) {
            names.push(name);
            if names.len() == MAX_MUTE_RULES {
                break;
            }
        }
    }
    names.iter().map(|name| name_hash(name)).collect()
}

/// Full image path of the process owning the foreground window, if readable.
fn foreground_process_path() -> Option<String> {
    // SAFETY: every out-pointer is valid for the duration of the call and the
    // process handle is closed before returning.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if !ok || len == 0 {
            return None;
        }
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

/// True when the foreground process matches an armed app rule. The probe is
/// skipped while no rules are set and cached between rechecks.
fn foreground_muted() -> bool {
    let count = RULE_COUNT.load(Ordering::Acquire);
    if count == 0 {
        return false;
    }
    let now = CLOCK_EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1;
    let last = FOREGROUND_CHECKED_MS.load(Ordering::Relaxed);
    if last != 0 && now.saturating_sub(last) < FOREGROUND_RECHECK_MS {
        return FOREGROUND_MUTED.load(Ordering::Relaxed);
    }
    let muted = foreground_process_path()
        .and_then(|path| normalize_app_name(&path))
        .is_some_and(|exe| {
            let hash = name_hash(&exe);
            (0..count).any(|i| RULE_HASHES[i].load(Ordering::Relaxed) == hash)
        });
    FOREGROUND_MUTED.store(muted, Ordering::Relaxed);
    FOREGROUND_CHECKED_MS.store(now, Ordering::Relaxed);
    muted
}

/// Global mute shortcut. Disabled by default until the UI pushes its config.
static HOTKEY_ENABLED: AtomicBool = AtomicBool::new(false);
/// Required modifier bits: 1 ctrl, 2 alt, 4 shift, 8 win.
static HOTKEY_MODS: AtomicU32 = AtomicU32::new(0b0011);
static HOTKEY_VK: AtomicU32 = AtomicU32::new(0x4D);
/// Incremented on every hotkey toggle so the UI can adopt the hook's state.
static HOTKEY_TOGGLES: AtomicU32 = AtomicU32::new(0);
static CTRL_DOWN: AtomicBool = AtomicBool::new(false);
static ALT_DOWN: AtomicBool = AtomicBool::new(false);
static SHIFT_DOWN: AtomicBool = AtomicBool::new(false);
static WIN_DOWN: AtomicBool = AtomicBool::new(false);

/// Mirrors the UI's focused state so the hook only wakes a window somebody can
/// actually see. Set from the UI thread every pass.
static UI_FOCUSED: AtomicBool = AtomicBool::new(false);
/// Wakes the UI thread for the keycap animation. Installed once at start-up.
static UI_WAKE: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

fn wake_ui() {
    if UI_FOCUSED.load(Ordering::Relaxed)
        && let Some(wake) = UI_WAKE.get()
    {
        wake();
    }
}

/// Sends a visual-only event to the UI. Nothing is queued while the window is
/// unfocused: the sound already left from this thread, and a hidden window
/// must not accumulate stale key events.
fn notify_ui(event: KeyEvent) {
    if !UI_FOCUSED.load(Ordering::Relaxed) {
        return;
    }
    if let Some(tx) = UI_TX.get() {
        let _ = tx.try_send(event);
    }
    wake_ui();
}

/// One bit per virtual-key code, indexed by `vk / 32`.
static DOWN: [AtomicU32; 8] = [const { AtomicU32::new(0) }; 8];

fn remember_down(vk: u32) -> bool {
    if vk >= 256 {
        return true;
    }
    let mask = 1u32 << (vk % 32);
    let prev = DOWN[(vk / 32) as usize].fetch_or(mask, Ordering::Relaxed);
    prev & mask == 0
}

fn remember_up(vk: u32) {
    if vk < 256 {
        let mask = 1u32 << (vk % 32);
        DOWN[(vk / 32) as usize].fetch_and(!mask, Ordering::Relaxed);
    }
}

/// Keeps the modifier state current for every event, injected or not, so a
/// missed synthetic key-up can never leave Ctrl stuck down.
fn track_modifier(vk: u32, down: bool) {
    let slot = match vk {
        0x11 | 0xA2 | 0xA3 => &CTRL_DOWN,
        0x12 | 0xA4 | 0xA5 => &ALT_DOWN,
        0x10 | 0xA0 | 0xA1 => &SHIFT_DOWN,
        0x5B | 0x5C => &WIN_DOWN,
        _ => return,
    };
    slot.store(down, Ordering::Relaxed);
}

fn active_mods() -> u32 {
    u32::from(CTRL_DOWN.load(Ordering::Relaxed))
        | u32::from(ALT_DOWN.load(Ordering::Relaxed)) << 1
        | u32::from(SHIFT_DOWN.load(Ordering::Relaxed)) << 2
        | u32::from(WIN_DOWN.load(Ordering::Relaxed)) << 3
}

/// Toggles sound on/off when the configured shortcut is pressed. The key is
/// never swallowed: the hook still forwards it to every other application.
fn try_hotkey(vk: u32) -> bool {
    if !HOTKEY_ENABLED.load(Ordering::Relaxed)
        || vk != HOTKEY_VK.load(Ordering::Relaxed)
        || active_mods() != HOTKEY_MODS.load(Ordering::Relaxed)
    {
        return false;
    }
    let next = !ENABLED.load(Ordering::Relaxed);
    ENABLED.store(next, Ordering::Relaxed);
    HOTKEY_TOGGLES.fetch_add(1, Ordering::Relaxed);
    // A shortcut is an explicit user action, so wake the UI even when the
    // window is hidden and unfocused: the tray tooltip has to catch up.
    if let Some(wake) = UI_WAKE.get() {
        wake();
    }
    true
}

unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: Windows guarantees a KBDLLHOOKSTRUCT for WH_KEYBOARD_LL.
        let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let vk = info.vkCode;
        let injected = info.flags.contains(LLKHF_INJECTED);
        let msg = wparam.0 as u32;
        let down = matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN);
        track_modifier(vk, down);
        if !injected || CAPTURE_INJECTED.load(Ordering::Relaxed) {
            match msg {
                WM_KEYDOWN | WM_SYSKEYDOWN => {
                    let fresh = remember_down(vk);
                    let repeat = !fresh;
                    let triggered = fresh && !injected && try_hotkey(vk);
                    if !repeat || ALLOW_REPEAT.load(Ordering::Relaxed) {
                        notify_ui(KeyEvent { vk, down: true });
                        if !triggered
                            && ENABLED.load(Ordering::Relaxed)
                            && !foreground_muted()
                            && let Some(tx) = AUDIO_TX.get()
                        {
                            // Space / Enter / Backspace get the heavier voice.
                            let heavy = matches!(vk, 0x20 | 0x0D | 0x08);
                            let _ = tx.try_send(AudioCmd::Play { heavy });
                        }
                    }
                }
                WM_KEYUP | WM_SYSKEYUP => {
                    remember_up(vk);
                    notify_ui(KeyEvent { vk, down: false });
                    if ENABLED.load(Ordering::Relaxed)
                        && RELEASE_SOUND.load(Ordering::Relaxed)
                        && !foreground_muted()
                        && let Some(tx) = AUDIO_TX.get()
                    {
                        let _ = tx.try_send(AudioCmd::Release);
                    }
                }
                _ => {}
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

pub struct HookHandle {
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
    pub events: Receiver<KeyEvent>,
}

impl HookHandle {
    /// Turns sound generation on/off without tearing the hook down.
    pub fn set_enabled(&self, enabled: bool) {
        ENABLED.store(enabled, Ordering::Relaxed);
    }

    /// Current sound state, which the global hotkey can flip from the hook thread.
    pub fn enabled(&self) -> bool {
        ENABLED.load(Ordering::Relaxed)
    }

    /// Installs the global mute shortcut. `None` disables interception.
    pub fn set_hotkey(&self, enabled: bool, hotkey: Option<Hotkey>) {
        if let Some(hotkey) = hotkey {
            HOTKEY_VK.store(hotkey.vk, Ordering::Relaxed);
            HOTKEY_MODS.store(hotkey.mods(), Ordering::Relaxed);
        }
        HOTKEY_ENABLED.store(enabled && hotkey.is_some(), Ordering::Relaxed);
    }

    /// Number of times the global shortcut has toggled the sound state.
    pub fn hotkey_toggles(&self) -> u32 {
        HOTKEY_TOGGLES.load(Ordering::Relaxed)
    }

    pub fn set_allow_repeat(&self, allow: bool) {
        ALLOW_REPEAT.store(allow, Ordering::Relaxed);
    }

    pub fn set_release_sound(&self, allow: bool) {
        RELEASE_SOUND.store(allow, Ordering::Relaxed);
    }

    pub fn set_capture_injected(&self, allow: bool) {
        CAPTURE_INJECTED.store(allow, Ordering::Relaxed);
    }

    /// Whether the app window currently has keyboard focus.
    pub fn set_focused(&self, focused: bool) {
        UI_FOCUSED.store(focused, Ordering::Relaxed);
    }

    /// Replaces the app rules that silence clicks while in the foreground.
    pub fn set_muted_apps(&self, apps: &[String]) {
        let hashes = rule_hashes(apps);
        let count = hashes.len();
        RULE_COUNT.store(0, Ordering::Release);
        for (slot, hash) in RULE_HASHES.iter().zip(hashes) {
            slot.store(hash, Ordering::Relaxed);
        }
        RULE_COUNT.store(count, Ordering::Release);
        // Drop the cache so the next key press re-checks the foreground app.
        FOREGROUND_CHECKED_MS.store(0, Ordering::Relaxed);
    }

    /// Installs the "a key was pressed, repaint the keycap" callback.
    pub fn set_wake(&self, wake: impl Fn() + Send + Sync + 'static) {
        let _ = UI_WAKE.set(Box::new(wake));
    }
}

impl Drop for HookHandle {
    fn drop(&mut self) {
        if self.thread_id != 0 {
            unsafe {
                let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

/// Installs the hook. Fails only if Windows refuses the hook itself.
pub fn spawn(audio: Sender<AudioCmd>) -> Result<HookHandle, String> {
    let _ = AUDIO_TX.set(audio);
    let (ui_tx, ui_rx) = bounded(512);
    let _ = UI_TX.set(ui_tx);
    let (ready_tx, ready_rx) = bounded::<(u32, Option<String>)>(1);

    let thread = thread::Builder::new()
        .name("mc-key-hook".into())
        .spawn(move || {
            let thread_id = unsafe { GetCurrentThreadId() };
            let hook = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), None, 0) };
            match hook {
                Ok(hook) => {
                    let _ = ready_tx.send((thread_id, None));
                    let mut msg = MSG::default();
                    loop {
                        // Returns 0 on WM_QUIT and -1 on error.
                        let ret = unsafe { GetMessageW(&mut msg, None, 0, 0) };
                        if ret.0 <= 0 {
                            break;
                        }
                    }
                    unsafe {
                        let _ = UnhookWindowsHookEx(hook);
                    }
                }
                Err(err) => {
                    let _ = ready_tx.send((0, Some(err.to_string())));
                }
            }
        })
        .map_err(|e| format!("cannot start hook thread: {e}"))?;

    match ready_rx.recv() {
        Ok((0, Some(err))) => {
            let _ = thread.join();
            Err(format!("cannot install keyboard hook: {err}"))
        }
        Ok((thread_id, _)) => Ok(HookHandle {
            thread_id,
            thread: Some(thread),
            events: ui_rx,
        }),
        Err(_) => Err("hook thread stopped during start-up".into()),
    }
}

/// Human label for the visualiser keycap.
pub fn key_label(vk: u32) -> String {
    match vk {
        0x08 => "BKSP".into(),
        0x09 => "TAB".into(),
        0x0D => "ENTER".into(),
        0x10 | 0xA0 | 0xA1 => "SHIFT".into(),
        0x11 | 0xA2 | 0xA3 => "CTRL".into(),
        0x12 | 0xA4 | 0xA5 => "ALT".into(),
        0x14 => "CAPS".into(),
        0x1B => "ESC".into(),
        0x20 => "SPACE".into(),
        0x21 => "PGUP".into(),
        0x22 => "PGDN".into(),
        0x23 => "END".into(),
        0x24 => "HOME".into(),
        0x25 => "LEFT".into(),
        0x26 => "UP".into(),
        0x27 => "RIGHT".into(),
        0x28 => "DOWN".into(),
        0x2D => "INS".into(),
        0x2E => "DEL".into(),
        0x5B | 0x5C => "WIN".into(),
        0x5D => "MENU".into(),
        0x90 => "NUM".into(),
        0x91 => "SCRL".into(),
        0xBA => ";".into(),
        0xBB => "=".into(),
        0xBC => ",".into(),
        0xBD => "-".into(),
        0xBE => ".".into(),
        0xBF => "/".into(),
        0xC0 => "`".into(),
        0xDB => "[".into(),
        0xDC => "\\".into(),
        0xDD => "]".into(),
        0xDE => "'".into(),
        vk @ 0x70..=0x87 => format!("F{}", vk - 0x6F),
        vk @ 0x60..=0x69 => format!("NUM{}", vk - 0x60),
        vk @ 0x41..=0x5A => char::from_u32(vk).unwrap_or('?').to_string(),
        vk @ 0x30..=0x39 => char::from_u32(vk).unwrap_or('?').to_string(),
        _ => "KEY".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_names_normalize_paths_case_and_extension() {
        assert_eq!(normalize_app_name("Zoom.exe").as_deref(), Some("zoom.exe"));
        assert_eq!(
            normalize_app_name("  \"C:\\Program Files\\Zoom\\bin\\ZOOM.EXE\"  ").as_deref(),
            Some("zoom.exe")
        );
        assert_eq!(
            normalize_app_name("discord").as_deref(),
            Some("discord.exe")
        );
        assert_eq!(
            normalize_app_name("C:/Tools/OBS/obs64.exe").as_deref(),
            Some("obs64.exe")
        );
        assert_eq!(normalize_app_name("   "), None);
        assert_eq!(normalize_app_name("\"\""), None);
        assert_eq!(normalize_app_name(".exe"), None);
        assert_eq!(normalize_app_name("bad:name.exe"), None);
        for preset in MUTE_PRESETS {
            assert!(normalize_app_name(preset).is_some(), "preset {preset}");
        }
    }

    #[test]
    fn rules_match_only_the_same_executable() {
        assert!(app_matches(
            "Zoom.exe",
            r"C:\Users\me\AppData\Local\Zoom\bin\zoom.exe"
        ));
        assert!(app_matches("discord", "Discord.exe"));
        assert!(app_matches("Teams.EXE", r"D:\Apps\Teams.exe"));
        assert!(!app_matches("Teams.exe", "ms-teams.exe"));
        assert!(!app_matches("zoom.exe", "zoomexe"));
        assert!(!app_matches("", "zoom.exe"));
    }

    #[test]
    fn rule_table_normalizes_dedupes_and_caps() {
        let hashes = rule_hashes(&[
            "Zoom.exe".into(),
            r"C:\Program Files\Zoom\bin\zoom.exe".into(),
            "discord".into(),
        ]);
        assert_eq!(hashes.len(), 2);
        assert_eq!(hashes[0], name_hash("zoom.exe"));
        assert_eq!(hashes[1], name_hash("discord.exe"));

        let many: Vec<String> = (0..MAX_MUTE_RULES + 5)
            .map(|i| format!("app{i}.exe"))
            .collect();
        assert_eq!(rule_hashes(&many).len(), MAX_MUTE_RULES);
    }
}
