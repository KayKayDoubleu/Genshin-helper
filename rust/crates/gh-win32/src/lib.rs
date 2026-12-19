//! Windows platform integration crate: flicker-free GDI capture (`SRCCOPY` only),
//! read-only low-level keyboard/mouse hooks (strictly zero `SendInput`), hotkey conflict
//! analysis, UIPI/borderless settings, in-process WinRT OCR, tray, PCM audio, and switcher.
//!
//! Acyclic dependency: depends ONLY on `gh-core`.

#[cfg(windows)]
pub mod audio;
#[cfg(windows)]
pub mod authenticode;
#[cfg(windows)]
pub mod capture;
#[cfg(windows)]
pub mod game_settings;
#[cfg(windows)]
pub mod gamepad;
#[cfg(windows)]
pub mod gamepad_db;
#[cfg(windows)]
pub mod gamepad_hid;
#[cfg(windows)]
pub mod hdr_tonemap;
#[cfg(windows)]
pub mod hotkey;
#[cfg(windows)]
pub mod hotkey_conflicts;
#[cfg(windows)]
pub mod locale;
#[cfg(windows)]
pub mod peer_auth;
#[cfg(windows)]
pub mod runtime;
#[cfg(windows)]
pub mod switcher;
#[cfg(windows)]
pub mod sys_info;
#[cfg(windows)]
pub mod tray;
#[cfg(windows)]
pub mod wgc_hdr;
#[cfg(windows)]
pub mod win_ocr;
#[cfg(windows)]
pub mod wish_cache;

#[cfg(not(windows))]
pub mod audio {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum AudioCue {
        Success,
        Info,
        Warning,
        Error,
        ToggleOn,
        ToggleOff,
    }

    pub struct AudioFeedback;

    impl AudioFeedback {
        pub fn new(_enabled: bool, _volume: i32) -> Self { Self }
        pub fn enabled(&self) -> bool { false }
        pub fn volume(&self) -> i32 { 0 }
        pub fn set_enabled(&self, enabled: bool) -> bool { enabled }
        pub fn set_volume(&self, volume: i32) -> i32 { volume }
        pub fn set_volume_f64(&self, volume: f64) -> i32 { volume as i32 }
        pub fn set_cues<T>(&self, cues: T) -> T { cues }
        pub fn has_worker(&self) -> bool { false }
        pub fn play(&self, _kind: &str, _force: bool) -> bool { false }
        pub fn play_cue<C>(&self, _cue: C, _kind: &str, _force: bool) -> bool { false }
        pub fn play_success(&self) -> bool { false }
        pub fn play_info(&self) -> bool { false }
        pub fn play_warning(&self) -> bool { false }
        pub fn play_error(&self) -> bool { false }
        pub fn close(&self) {}
    }
}

#[cfg(not(windows))]
pub mod authenticode {
    pub fn verify_installer_handle_against_current_exe(
        _path: &std::path::Path,
        _file: &std::fs::File,
    ) -> Result<(), String> {
        Err("Authenticode verification is not supported on Linux".to_string())
    }
}

#[cfg(not(windows))]
pub mod capture {
    use crate::wgc_hdr::{MonitorHdrInfo, WgcWindowCaptureOutcome};
    use gh_core::frame::FrameBuf;

    pub const BITBLT_ROP_SRCCOPY: u32 = 0x00CC_0020;
    pub const DIB_POOL_SLOTS: usize = 3;

    pub fn ensure_dpi_awareness() {}
    pub fn ensure_default_desktop() {}

    pub struct ScreenCapturer;

    impl ScreenCapturer {
        pub fn new(_pool_slots: usize) -> Self { Self }

        fn parse_ppm_p6(bytes: &[u8]) -> Option<(u32, u32, &[u8])> {
            let mut idx = 0usize;
            let mut tokens: Vec<&[u8]> = Vec::with_capacity(4);
            while tokens.len() < 4 && idx < bytes.len() {
                while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
                    idx += 1;
                }
                if idx < bytes.len() && bytes[idx] == b'#' {
                    while idx < bytes.len() && bytes[idx] != b'\n' {
                        idx += 1;
                    }
                    continue;
                }
                let start = idx;
                while idx < bytes.len() && !bytes[idx].is_ascii_whitespace() {
                    idx += 1;
                }
                if idx > start {
                    tokens.push(&bytes[start..idx]);
                }
            }
            if tokens.len() != 4 || tokens[0] != b"P6" {
                return None;
            }
            let w: u32 = std::str::from_utf8(tokens[1]).ok()?.parse().ok()?;
            let h: u32 = std::str::from_utf8(tokens[2]).ok()?.parse().ok()?;
            let maxval: u32 = std::str::from_utf8(tokens[3]).ok()?.parse().ok()?;
            if w == 0 || h == 0 || maxval != 255 {
                return None;
            }
            if idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
                idx += 1;
            }
            let expected = (w as usize).checked_mul(h as usize)?.checked_mul(3)?;
            if bytes.len() < idx + expected {
                return None;
            }
            Some((w, h, &bytes[idx..idx + expected]))
        }

        fn capture_grim_bgra(left: i32, top: i32, width: i32, height: i32) -> Option<FrameBuf> {
            if width <= 0 || height <= 0 {
                return None;
            }
            let geom = format!("{left},{top} {width}x{height}");
            let out = std::process::Command::new("grim")
                .args(["-g", &geom, "-t", "ppm", "-"])
                .output()
                .ok()?;
            if !out.status.success() {
                return None;
            }
            let (w, h, rgb) = Self::parse_ppm_p6(&out.stdout)?;
            let mut bgra = Vec::with_capacity((w as usize) * (h as usize) * 4);
            for px in rgb.chunks_exact(3) {
                bgra.push(px[2]);
                bgra.push(px[1]);
                bgra.push(px[0]);
                bgra.push(255);
            }
            Some(FrameBuf {
                width: w,
                height: h,
                stride: (w as usize) * 4,
                format: gh_core::frame::PixelFormat::Bgra8,
                data: bgra,
            })
        }

        pub fn capture_region(&self, left: i32, top: i32, width: i32, height: i32) -> Option<FrameBuf> {
            Self::capture_grim_bgra(left, top, width, height)
        }

        pub fn capture_region_bgra(&self, left: i32, top: i32, width: i32, height: i32) -> Option<FrameBuf> {
            Self::capture_grim_bgra(left, top, width, height)
        }

        pub fn capture_window_client_outcome(
            &self,
            _hwnd: isize,
            left: i32,
            top: i32,
            width: i32,
            height: i32,
        ) -> WgcWindowCaptureOutcome {
            match Self::capture_grim_bgra(left, top, width, height) {
                Some(f) => WgcWindowCaptureOutcome::Frame(f),
                None => WgcWindowCaptureOutcome::Failed,
            }
        }

        pub fn capture_window_client(
            &self,
            _hwnd: isize,
            left: i32,
            top: i32,
            width: i32,
            height: i32,
        ) -> Option<FrameBuf> {
            Self::capture_grim_bgra(left, top, width, height)
        }
        pub fn window_capture_status(&self) -> String { "unsupported".to_string() }
        pub fn release_window_capture(&self) {}
        pub fn close(&self) {}
        pub fn active_hdr_monitor_info(
            &self,
            _left: i32,
            _top: i32,
            _width: i32,
            _height: i32,
        ) -> Option<MonitorHdrInfo> {
            None
        }
        pub fn is_region_hdr(&self, _left: i32, _top: i32, _width: i32, _height: i32) -> bool { false }
    }

    pub struct WindowFinder;

    impl WindowFinder {
        fn hyprctl(args: &[&str]) -> Option<String> {
            let out = std::process::Command::new("hyprctl").args(args).output().ok()?;
            if !out.status.success() {
                return None;
            }
            String::from_utf8(out.stdout).ok()
        }

        fn parse_pair(val: &str) -> Option<(i32, i32)> {
            let mut it = val.trim().split(',').map(|p| p.trim().parse::<i32>().ok());
            Some((it.next()??, it.next()??))
        }

        fn matches_game(title: &str, class: &str, titles: &[&str]) -> bool {
            let tl = title.trim().to_lowercase();
            let cl = class.trim().to_lowercase();
            if cl == "steam_app_3862720043" {
                return true;
            }
            titles.iter().any(|t| !t.is_empty() && tl == t.trim().to_lowercase())
        }

        fn parse_window_block(block: &str) -> Option<(isize, String, String, i32, i32, i32, i32)> {
            let mut hwnd: isize = 0;
            let mut title = String::new();
            let mut class = String::new();
            let mut at = (0, 0);
            let mut size = (0, 0);

            for line in block.lines() {
                let l = line.trim();
                if let Some(rest) = l.strip_prefix("Window ") {
                    if let Some(hex) = rest.split_whitespace().next() {
                        hwnd = isize::from_str_radix(hex.trim_start_matches("0x"), 16).unwrap_or(0);
                    }
                } else if let Some(v) = l.strip_prefix("title:") {
                    title = v.trim().to_string();
                } else if let Some(v) = l.strip_prefix("class:") {
                    class = v.trim().to_string();
                } else if let Some(v) = l.strip_prefix("at:") {
                    if let Some(p) = Self::parse_pair(v) { at = p; }
                } else if let Some(v) = l.strip_prefix("size:") {
                    if let Some(p) = Self::parse_pair(v) { size = p; }
                }
            }
            if hwnd == 0 || size.0 <= 0 || size.1 <= 0 {
                return None;
            }
            Some((hwnd, title, class, at.0, at.1, size.0, size.1))
        }

        pub fn get_game_window(
            titles: &[&str],
            allow_screen_fallback: bool,
        ) -> Option<(isize, i32, i32, i32, i32)> {
            if let Some(text) = Self::hyprctl(&["clients"]) {
                for block in text.split("\n\n") {
                    if let Some((hwnd, title, class, l, t, r, b)) = Self::parse_window_block(block) {
                        if Self::matches_game(&title, &class, titles) {
                            return Some((hwnd, l, t, r, b));
                        }
                    }
                }
            }
            if allow_screen_fallback {
                let (w, h) = Self::get_screen_dimensions();
                return Some((0, 0, 0, w, h));
            }
            None
        }

        pub fn get_screen_dimensions() -> (i32, i32) {
            if let Some(text) = Self::hyprctl(&["monitors"]) {
                for line in text.lines() {
                    let l = line.trim();
                    if l.contains('x') && l.contains('@') {
                        if let Some(res) = l.split('@').next() {
                            let mut it = res.trim().split('x').map(|p| p.parse::<i32>().ok());
                            if let (Some(Some(w)), Some(Some(h))) = (it.next(), it.next()) {
                                return (w, h);
                            }
                        }
                    }
                }
            }
            (1920, 1080)
        }

        pub fn get_monitor_count() -> usize {
            Self::hyprctl(&["monitors"])
                .map(|t| t.lines().filter(|l| l.starts_with("Monitor ")).count().max(1))
                .unwrap_or(1)
        }

        pub fn is_window_foreground(hwnd: isize) -> bool {
            if hwnd == 0 {
                return false;
            }
            Self::hyprctl(&["activewindow"])
                .and_then(|t| Self::parse_window_block(&t))
                .map(|(active_hwnd, ..)| active_hwnd == hwnd)
                .unwrap_or(false)
        }

        pub fn is_game_visible_unfocused(
            _hwnd: isize,
            _game_rect: (i32, i32, i32, i32),
            _own_hwnds: &[isize],
            keep_when_unfocused: bool,
        ) -> bool {
            keep_when_unfocused
        }

        pub fn is_foreground_game_or_own(titles: &[&str], own_hwnds: &[isize]) -> bool {
            Self::hyprctl(&["activewindow"])
                .and_then(|t| Self::parse_window_block(&t))
                .map(|(hwnd, title, class, ..)| {
                    own_hwnds.contains(&hwnd) || Self::matches_game(&title, &class, titles)
                })
                .unwrap_or(false)
        }

        pub fn is_foreground_map_browser(_provider: Option<&str>) -> bool { false }

        pub fn cursor_screen_pos() -> Option<(i32, i32)> {
            let text = Self::hyprctl(&["cursorpos"])?;
            Self::parse_pair(&text)
        }
    }
}

#[cfg(not(windows))]
pub mod game_settings {
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    pub struct UipiStatus {
        pub self_elevated: bool,
        pub game_elevated: Option<bool>,
        pub uipi_blocked: bool,
        pub needs_elevation: bool,
        pub mismatch: bool,
        pub reason: String,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    pub struct BorderlessLaunchResult {
        pub ok: bool,
        pub dry_run: bool,
        pub exe_path: Option<String>,
        pub cmd: Vec<String>,
        pub pid: Option<u32>,
        pub error: Option<String>,
    }

    pub fn refresh_exclude_from_capture(_hwnd: isize, _exclude: bool) -> bool { false }
    pub fn is_process_elevated() -> bool { false }
    pub fn relaunch_current_exe_elevated(_extra_args: &[&str]) -> bool { false }
    pub fn enable_redirection_trust_policy() -> bool { false }

    pub fn check_uipi_status(_game_hwnd: Option<isize>) -> UipiStatus {
        UipiStatus {
            self_elevated: false,
            game_elevated: None,
            uipi_blocked: false,
            needs_elevation: false,
            mismatch: false,
            reason: "UIPI not applicable on Linux".to_string(),
        }
    }

    pub fn launch_genshin_borderless(
        _width: Option<u32>,
        _height: Option<u32>,
        _exe_path: Option<&str>,
        dry_run: bool,
    ) -> BorderlessLaunchResult {
        BorderlessLaunchResult {
            ok: false,
            dry_run,
            exe_path: None,
            cmd: Vec::new(),
            pid: None,
            error: Some("borderless launch is not implemented on Linux".to_string()),
        }
    }
}

#[cfg(not(windows))]
pub mod gamepad {
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Clone, Default, Serialize, Deserialize)]
    pub struct GamepadTelemetrySnapshot {
        pub detected_glyph_style: String,
        pub connected_controllers: Vec<serde_json::Value>,
        pub poll_hz: u32,
        pub foreground_active: bool,
    }

    #[derive(Debug, Clone, Default, Serialize, Deserialize)]
    pub struct GamepadRecordStatus;

    pub struct GamepadManager;

    impl GamepadManager {
        pub fn new<C, F>(_config: C, _on_action: std::sync::Arc<F>) -> Self
        where
            F: Fn(&str) + Send + Sync + 'static,
        {
            Self
        }
        pub fn set_foreground_check(&self, _cb: std::sync::Arc<dyn Fn() -> bool + Send + Sync>) {}
        pub fn set_on_controller_connected(&self, _cb: std::sync::Arc<dyn Fn() + Send + Sync>) {}
        pub fn register(
            &self,
            _name: &str,
            _hotkey_str: &str,
            _callback: std::sync::Arc<dyn Fn() + Send + Sync>,
            _enabled: bool,
            _suppress: Option<bool>,
        ) -> bool {
            false
        }
        pub fn start(&self) -> bool { false }
        pub fn stop(&self) {}
        pub fn update_config<C>(&self, _config: C) {}
        pub fn connected_count(&self) -> usize { 0 }
        pub fn start_recording(&self, _action: &str) -> Result<(), String> {
            Err("gamepad not implemented on Linux".to_string())
        }
        pub fn cancel_recording(&self) {}
        pub fn poll_record_status(&self) -> GamepadRecordStatus {
            GamepadRecordStatus
        }
        pub fn telemetry_snapshot(&self) -> GamepadTelemetrySnapshot {
            GamepadTelemetrySnapshot::default()
        }
    }
}
#[cfg(not(windows))]
pub mod gamepad_db {}
#[cfg(not(windows))]
pub mod gamepad_hid {}
#[cfg(not(windows))]
pub mod hdr_tonemap {}

#[cfg(not(windows))]
pub mod hotkey {
    use serde::{Deserialize, Serialize};
    use std::time::Duration;

    #[derive(Debug, Clone, Default, Serialize, Deserialize)]
    pub struct HookHealthSnapshot {
        pub kb_hook_active: bool,
        pub mouse_hook_active: bool,
    }

    pub struct UnifiedHotkeyManager {
        bindings: std::sync::Arc<std::sync::Mutex<Vec<(String, String, std::sync::Arc<dyn Fn() + Send + Sync>, bool)>>>,
        running: std::sync::Arc<std::sync::atomic::AtomicBool>,
    }

    impl UnifiedHotkeyManager {
        pub fn new<F>(
            _suppress_triggers: bool,
            _should_suppress: Option<std::sync::Arc<F>>,
        ) -> Self
        where
            F: Fn(&str) -> bool + Send + Sync + 'static,
        {
            Self {
                bindings: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
                running: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            }
        }
        pub fn start(&self) -> bool {
            use std::sync::atomic::Ordering;
            if self.running.swap(true, Ordering::Relaxed) {
                return true;
            }
            let fifo = "/tmp/gh-hotkeys.fifo";
            let _ = std::process::Command::new("mkfifo").arg(fifo).status();
            let bindings = std::sync::Arc::clone(&self.bindings);
            let running = std::sync::Arc::clone(&self.running);
            std::thread::Builder::new()
                .name("GH_LinuxHotkeys".to_string())
                .spawn(move || {
                    use std::io::{BufRead, BufReader};
                    while running.load(Ordering::Relaxed) {
                        if let Ok(file) = std::fs::File::open(fifo) {
                            let reader = BufReader::new(file);
                            for line in reader.lines().map_while(Result::ok) {
                                let cmd = line.trim().to_lowercase();
                                if cmd.is_empty() {
                                    continue;
                                }
                                let list = bindings.lock().map(|g| g.clone()).unwrap_or_default();
                                for (name, key, cb, enabled) in list {
                                    if enabled && (name.to_lowercase() == cmd || key.to_lowercase() == cmd) {
                                        cb();
                                    }
                                }
                            }
                        }
                        std::thread::sleep(Duration::from_millis(50));
                    }
                })
                .is_ok()
        }
        pub fn stop(&self) {
            self.running.store(false, std::sync::atomic::Ordering::Relaxed);
        }
        pub fn register(
            &self,
            name: &str,
            hotkey_str: &str,
            callback: std::sync::Arc<dyn Fn() + Send + Sync>,
            enabled: bool,
            _suppress: Option<bool>,
        ) -> bool {
            if let Ok(mut g) = self.bindings.lock() {
                g.retain(|(n, ..)| n != name);
                g.push((name.to_string(), hotkey_str.to_string(), callback, enabled));
                return true;
            }
            false
        }
        pub fn rearm_kb_hook_if_stale(&self, _max_idle: Duration) -> bool { false }
        pub fn health_snapshot(&self) -> HookHealthSnapshot { HookHealthSnapshot::default() }
        pub fn set_enabled(&self, _name: &str, _enabled: bool) -> bool { false }
        pub fn set_suppress_triggers(&self, _enabled: bool) {}
        pub fn update_binding(&self, _name: &str, _new_hotkey_str: &str) -> bool { false }
        pub fn update_hotkey(&self, _new_hotkey_str: &str) -> bool { false }
        pub fn get_display_name(&self, name: &str) -> String { name.to_string() }
        pub fn get_hotkey_str(&self, _name: &str) -> String { String::new() }
        pub fn is_kb_hook_active(&self) -> bool { false }
        pub fn is_mouse_hook_active(&self) -> bool { false }
    }
}

#[cfg(not(windows))]
pub mod hotkey_conflicts {
    use gh_core::CoreError;
    use serde_json::{Value, json};

    pub struct HotkeyConflictAdvisor;

    impl HotkeyConflictAdvisor {
        pub fn new() -> Self { Self }
        pub fn check_conflicts(&self, _req: &Value) -> Result<Value, CoreError> {
            Ok(json!({}))
        }
        pub fn remap_external(&self, _req: &Value) -> Result<Value, CoreError> {
            Ok(json!({ "ok": false }))
        }
        pub fn restore_external(&self, _req: &Value) -> Result<Value, CoreError> {
            Ok(json!({ "ok": false }))
        }
        pub fn analyze_gamepad_bindings<B, S>(_bindings: &B, _lang: &str, _style: S) -> Value {
            json!({})
        }
    }

    impl Default for HotkeyConflictAdvisor {
        fn default() -> Self { Self::new() }
    }
}

#[cfg(not(windows))]
pub mod locale {
    use gh_core::traits::LocaleProvider;

    pub struct Win32LocaleProvider;

    impl Win32LocaleProvider {
        pub fn new() -> Self { Self }
    }

    impl Default for Win32LocaleProvider {
        fn default() -> Self { Self::new() }
    }

    impl LocaleProvider for Win32LocaleProvider {
        fn system_language_tag(&self) -> String {
            detect_windows_locale_name().unwrap_or_else(|| "en-US".to_string())
        }
    }

    pub fn detect_windows_locale_name() -> Option<String> {
        let raw = std::env::var("LC_ALL")
            .or_else(|_| std::env::var("LC_MESSAGES"))
            .or_else(|_| std::env::var("LANG"))
            .ok()?;
        let code = raw.split('.').next()?.split('@').next()?.replace('_', "-");
        if code.is_empty() || code == "C" || code == "POSIX" {
            None
        } else {
            Some(code)
        }
    }
}

#[cfg(not(windows))]
pub mod peer_auth {
    use std::path::PathBuf;

    #[derive(Debug, Clone, Default)]
    pub struct PeerProcessIdentity {
        pub exe_path: Option<PathBuf>,
        pub same_user_sid: bool,
        pub is_app_container: bool,
        pub is_low_integrity: bool,
        pub is_elevated: bool,
    }

    pub fn inspect_process_identity(_pid: u32) -> Option<PeerProcessIdentity> {
        None
    }
}

#[cfg(not(windows))]
pub mod runtime {
    pub struct HighResTimer;
    impl HighResTimer {
        pub fn new() -> Self { Self }
        pub fn set(&self, _enabled: bool) {}
    }
    impl Default for HighResTimer {
        fn default() -> Self { Self::new() }
    }

    pub fn is_desktop_sandbox_env() -> bool { false }

    pub struct SingleInstanceMutex;

    impl SingleInstanceMutex {
        pub fn acquire_for_port(_port: u16) -> Result<Option<Self>, String> {
            Ok(Some(Self))
        }
    }
}

#[cfg(not(windows))]
pub mod switcher {
    use serde_json::Value;
    use std::process::Command;

    pub struct WindowSwitcher;

    impl WindowSwitcher {
        pub fn toggle_game_and_browser_for_provider(
            titles: &[&str],
            _provider: Option<&str>,
            on_focus: Option<&dyn Fn()>,
        ) -> &'static str {
            let Ok(clients_out) = Command::new("hyprctl").args(["clients", "-j"]).output() else {
                return "unavailable";
            };
            if !clients_out.status.success() {
                return "unavailable";
            }
            let Ok(clients) = serde_json::from_slice::<Vec<Value>>(&clients_out.stdout) else {
                return "unavailable";
            };

            let game_addr = clients.iter().find_map(|c| {
                let title = c.get("title").and_then(Value::as_str).unwrap_or("");
                let class = c.get("class").and_then(Value::as_str).unwrap_or("");
                let matches = titles.iter().any(|t| {
                    title.eq_ignore_ascii_case(t)
                        || title.to_ascii_lowercase().contains(&t.to_ascii_lowercase())
                }) || class.to_ascii_lowercase().contains("genshinimpact");
                if matches {
                    c.get("address").and_then(Value::as_str).map(str::to_owned)
                } else {
                    None
                }
            });

            let Some(game_addr) = game_addr else {
                return "unavailable";
            };

            let active_addr = Command::new("hyprctl")
                .args(["activewindow", "-j"])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok())
                .and_then(|v| v.get("address").and_then(Value::as_str).map(str::to_owned));

            if active_addr.as_deref() == Some(game_addr.as_str()) {
                if let Some(cb) = on_focus {
                    cb();
                }
                let browser_addr = clients.iter().find_map(|c| {
                    let class = c.get("class").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
                    if class.contains("brave") || class.contains("chromium") || class.contains("chrome") || class.contains("firefox") {
                        c.get("address").and_then(Value::as_str).map(str::to_owned)
                    } else {
                        None
                    }
                });
                if let Some(addr) = browser_addr {
                    let lua = format!("hl.dispatch(hl.dsp.focus({{ window = 'address:{addr}' }}))");
                    let _ = Command::new("hyprctl")
                        .args(["eval", &lua])
                        .status();
                }
                return "browser";
            }

            let lua = format!("hl.dispatch(hl.dsp.focus({{ window = 'address:{game_addr}' }}))");
            let ok = Command::new("hyprctl")
                .args(["eval", &lua])
                .status()
                .map(|s| s.success())
                .unwrap_or(false);

            if ok { "game" } else { "unavailable" }
        }
    }
}

#[cfg(not(windows))]
pub mod sys_info {
    use serde::{Deserialize, Serialize};
    use std::path::Path;

    #[derive(Debug, Clone, Default, Serialize, Deserialize)]
    pub struct OsEnvInfo {
        pub os_name: String,
        pub build_number: u32,
        pub ubr: u32,
        pub display_version: String,
        pub arch: String,
        pub logical_cores: usize,
        pub total_ram_gb: f64,
        pub gpu_adapters: Vec<String>,
    }

    #[derive(Debug, Clone, Default, Serialize, Deserialize)]
    pub struct MonitorInfo {
        pub scale_pct: u32,
    }

    #[derive(Debug, Clone, Default, Serialize, Deserialize)]
    pub struct DisplayTopology {
        pub primary_screen: [i32; 2],
        pub monitors: Vec<MonitorInfo>,
    }

    #[derive(Debug, Clone, Default, Serialize, Deserialize)]
    pub struct ProcessResourceDiag;

    #[derive(Debug, Clone, Default, Serialize, Deserialize)]
    pub struct GameWindowDiag {
        pub is_minimized: bool,
    }

    pub fn collect_process_resources() -> ProcessResourceDiag { ProcessResourceDiag }
    pub fn collect_os_env_info() -> OsEnvInfo {
        OsEnvInfo {
            os_name: "Linux".to_string(),
            arch: std::env::consts::ARCH.to_string(),
            logical_cores: std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(1),
            ..Default::default()
        }
    }
    pub fn collect_display_topology() -> DisplayTopology {
        DisplayTopology {
            primary_screen: [1920, 1080],
            monitors: Vec::new(),
        }
    }
    pub fn probe_game_window_diag(
        _game_hwnd: Option<isize>,
        _client_rect: Option<[i32; 4]>,
        _topo: &DisplayTopology,
    ) -> GameWindowDiag {
        GameWindowDiag::default()
    }
    pub fn reveal_path_in_explorer(path: &Path) -> bool {
        std::process::Command::new("xdg-open").arg(path).spawn().is_ok()
    }
}

#[cfg(not(windows))]
pub mod tray {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum TrayState {
        Idle,
        Connected,
        Paused,
    }

    #[derive(Default)]
    pub struct TrayCallbacks {
        pub on_toggle_engine: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
        pub on_open_map: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
        pub on_open_diagnostics: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
        pub on_open_config_dir: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
        pub on_launch_borderless: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
        pub on_check_update: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
        pub on_open_support: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
        pub on_stop_session_rec: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
        pub on_quit: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
    }

    pub struct SystemTrayApp;

    impl SystemTrayApp {
        pub fn new(
            _callbacks: TrayCallbacks,
            _initial_active: bool,
            _lang: Option<String>,
        ) -> Self {
            Self
        }
        pub fn start(&self) -> bool { false }
        pub fn set_state(&self, _state: TrayState, _tooltip: &str, _engine_active: Option<bool>) {}
        pub fn set_uipi_warning(&self, _mismatch: bool) {}
        pub fn set_available_update(&self, _version: Option<&str>) {}
        pub fn set_update_status(&self, _version: Option<&str>, _ready_to_restart: bool) {}
        pub fn set_session_recording(&self, _active: bool) {}
        pub fn set_language(&self, _lang: Option<&str>) {}
        pub fn close(&self) {}
    }
}

#[cfg(not(windows))]
pub mod wgc_hdr {
    use gh_core::frame::FrameBuf;

    pub enum WgcWindowCaptureOutcome {
        Frame(FrameBuf),
        WarmingUp,
        Failed,
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct MonitorHdrInfo {
        pub hmonitor: isize,
        pub rect: (i32, i32, i32, i32),
        pub is_hdr: bool,
        pub sdr_white_nits: f32,
    }

    impl MonitorHdrInfo {
        #[inline]
        pub fn contains_region(&self, left: i32, top: i32, width: i32, height: i32) -> bool {
            if width <= 0 || height <= 0 {
                return false;
            }
            let (ml, mt, mw, mh) = self.rect;
            left >= ml && top >= mt && left + width <= ml + mw && top + height <= mt + mh
        }
    }
}

#[cfg(not(windows))]
pub mod win_ocr {
    pub struct WindowsOcrService;

    impl WindowsOcrService {
        pub fn try_new() -> Result<Self, String> {
            Err("Windows OCR is not supported on Linux".to_string())
        }
    }

    impl gh_core::traits::OcrProvider for WindowsOcrService {
        fn recognize_text(&self, _frame: gh_core::frame::FrameView<'_>) -> gh_core::CoreResult<String> {
            Ok(String::new())
        }
    }
}

#[cfg(not(windows))]
pub mod wish_cache {
    use serde::{Deserialize, Serialize};
    use std::path::{Path, PathBuf};

    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
    pub enum GameEdition {
        #[default]
        Global,
        China,
    }

    impl GameEdition {
        pub fn as_str(self) -> &'static str {
            match self {
                Self::Global => "global",
                Self::China => "cn",
            }
        }
    }

    #[derive(Debug, Clone, Serialize, Deserialize)]
    pub struct WishCacheFileInfo {
        pub path: PathBuf,
        pub edition: GameEdition,
    }

    #[derive(Debug, Clone, Default, Serialize, Deserialize)]
    pub struct WishCacheProbe {
        pub game_found: bool,
        pub cache_found: bool,
        pub cache_age_secs: Option<u64>,
        pub edition: Option<GameEdition>,
        pub cache_files: Vec<WishCacheFileInfo>,
    }

    #[derive(Debug, Clone, Default, Serialize, Deserialize)]
    pub struct ExtractedWishCandidate {
        pub authkey_fingerprint: String,
        pub api_host: &'static str,
        pub raw_query_pairs: Vec<(String, String)>,
        pub region_param: Option<String>,
        pub edition: GameEdition,
    }

    pub fn parse_server_hint_edition(_hint: Option<&str>) -> Option<GameEdition> { None }
    pub fn region_to_paimon_server(_region: &str) -> Option<&'static str> { None }
    pub fn normalize_paimon_server_choice(_raw: Option<&str>) -> Option<&'static str> { None }
    pub fn read_cache_data2_bounded(_path: &Path) -> std::io::Result<Vec<u8>> {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "wish cache reading not supported on Linux",
        ))
    }
    pub fn probe_wish_cache(_preferred: Option<GameEdition>) -> WishCacheProbe {
        WishCacheProbe::default()
    }
    pub fn extract_wish_candidates_from_bytes(
        _bytes: &[u8],
        _edition: GameEdition,
    ) -> Vec<ExtractedWishCandidate> {
        Vec::new()
    }
}

pub use gh_core::traits::{ConflictAdvisor, LocaleProvider, OcrProvider};
