//! Linux stub for `layered.rs` (to be replaced with `wlr-layer-shell` + `wl_shm` backend).

use std::marker::PhantomData;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use gh_core::frame::RectI32;

use crate::HudResult;

pub const WDA_REFRESH_INTERVAL_MS: u64 = 2000;
pub const WDA_REFRESH_MS: u32 = 2000;
pub const CAPTURE_AFFINITY_MSG: u32 = gh_core::WM_APP_CAPTURE_AFFINITY;
pub const CAPTURE_ROP_GUARD: u32 = 0x00CC_0020;
pub const WM_APP_HOST_CLOSE: u32 = 0x8000 + 0x70;
pub const EX_STYLE_CLICK_THROUGH: u32 = 0;
pub const EX_STYLE_INTERACTIVE: u32 = 0;
pub const TIMER_ID_WDA_REFRESH: usize = 102;
pub const OFFSCREEN_TEST_OFFSET: (i32, i32) = (-20_000, -20_000);

pub fn is_hud_offscreen_env() -> bool {
    false
}

pub fn resolve_screen_offset(configured: (i32, i32), env_offscreen: bool) -> (i32, i32) {
    if env_offscreen {
        OFFSCREEN_TEST_OFFSET
    } else {
        configured
    }
}

pub fn rgba_to_premultiplied_bgra_into(_rgba: &[u8], _out_bgra: &mut [u8]) -> HudResult<()> {
    Ok(())
}

pub fn rgba_to_premultiplied_bgra(rgba: &[u8]) -> HudResult<Vec<u8>> {
    Ok(vec![0; rgba.len()])
}

pub fn premultiplied_rgba_to_bgra_into(_pm_rgba: &[u8], _out_bgra: &mut [u8]) -> HudResult<()> {
    Ok(())
}

pub fn premultiplied_rgba_to_bgra(pm_rgba: &[u8]) -> HudResult<Vec<u8>> {
    Ok(vec![0; pm_rgba.len()])
}

pub fn query_monitor_work_area(_point_x: i32, _point_y: i32) -> (i32, i32, i32, i32) {
    (0, 0, 1920, 1080)
}

pub fn query_monitor_bounds(_point_x: i32, _point_y: i32) -> (i32, i32, i32, i32) {
    (0, 0, 1920, 1080)
}

pub struct LayeredDibSurface;

#[derive(Debug, Clone)]
pub struct LayeredWindowConfig {
    pub class_prefix: &'static str,
    pub window_title: &'static str,
    pub thread_name: &'static str,
    pub screen_offset: (i32, i32),
    pub enable_wda: bool,
    pub initial_capture_visible: bool,
    pub wda_refresh_ms: u32,
    pub resizable: bool,
    pub clamp_to_monitor: bool,
    pub min_size: (i32, i32),
    pub max_size: (i32, i32),
    pub resize_border_px: i32,
}

impl Default for LayeredWindowConfig {
    fn default() -> Self {
        Self {
            class_prefix: "GenshinHelperLayered",
            window_title: "GenshinHelperHUD",
            thread_name: "GH_LayeredHud",
            screen_offset: (0, 0),
            enable_wda: true,
            initial_capture_visible: false,
            wda_refresh_ms: WDA_REFRESH_MS,
            resizable: false,
            clamp_to_monitor: false,
            min_size: (220, 200),
            max_size: (720, 560),
            resize_border_px: 10,
        }
    }
}

pub fn compute_resize_hit_test(
    _screen_x: i32,
    _screen_y: i32,
    _rect: RectI32,
    _border_px: i32,
) -> u32 {
    0
}

pub fn clamp_sizing_rect(
    rect: RectI32,
    _edge: usize,
    _min_size: (i32, i32),
    _max_size: (i32, i32),
    _bounds: (i32, i32, i32, i32),
) -> RectI32 {
    rect
}

pub fn apply_direct_drag_resize(
    rect: RectI32,
    _edge: usize,
    _dx: i32,
    _dy: i32,
    _min_size: (i32, i32),
    _max_size: (i32, i32),
    _bounds: (i32, i32, i32, i32),
) -> RectI32 {
    rect
}

pub trait LayeredHandler: Send + 'static {
    fn on_app_message(
        &mut self,
        _ctx: &mut LayeredWindowCtx<'_>,
        _msg: u32,
        _wparam: usize,
        _lparam: isize,
    ) -> Option<isize> {
        None
    }

    fn on_timer(&mut self, _ctx: &mut LayeredWindowCtx<'_>, _timer_id: usize) {}
    fn on_drag_start(&mut self, _ctx: &mut LayeredWindowCtx<'_>) {}
    fn on_moving(&mut self, _ctx: &mut LayeredWindowCtx<'_>, _window_rect: RectI32) {}
    fn on_sizing(&mut self, _ctx: &mut LayeredWindowCtx<'_>, _window_rect: RectI32) {}
    fn on_drag_end(&mut self, _ctx: &mut LayeredWindowCtx<'_>, _window_rect: RectI32) {}
    fn on_wheel(&mut self, _ctx: &mut LayeredWindowCtx<'_>, _delta: i16, _ctrl_held: bool) {}
    fn on_destroy(&mut self, _ctx: &mut LayeredWindowCtx<'_>) {}
}

pub(crate) fn join_with_timeout(handle: JoinHandle<()>, timeout: Duration) {
    if handle.thread().id() == std::thread::current().id() {
        return;
    }
    let deadline = std::time::Instant::now() + timeout;
    while !handle.is_finished() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    if handle.is_finished() {
        let _ = handle.join();
    }
}

pub struct LayeredWindowCtx<'a> {
    _marker: PhantomData<&'a ()>,
}

impl<'a> LayeredWindowCtx<'a> {
    pub fn raw_hwnd(&self) -> isize { 0 }
    pub fn is_visible(&self) -> bool { false }
    pub fn is_dragging(&self) -> bool { false }
    pub fn is_edit_mode(&self) -> bool { false }
    pub fn is_click_through(&self) -> bool { true }
    pub fn surface_size(&self) -> (i32, i32) { (0, 0) }
    pub fn surface_realloc_count(&self) -> usize { 0 }
    pub fn screen_offset(&self) -> (i32, i32) { (0, 0) }
    pub fn set_edit_mode(&mut self, _enabled: bool) {}
    pub fn set_capture_visible(&mut self, _visible: bool) {}

    #[allow(clippy::too_many_arguments)]
    pub fn present_premultiplied_rgba(
        &mut self,
        _x: i32,
        _y: i32,
        _w: i32,
        _h: i32,
        _pm_rgba: &[u8],
        _global_alpha: u8,
        _keep_position: bool,
    ) -> HudResult<()> {
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn present_straight_rgba(
        &mut self,
        _x: i32,
        _y: i32,
        _w: i32,
        _h: i32,
        _rgba: &[u8],
        _global_alpha: u8,
        _keep_position: bool,
    ) -> HudResult<()> {
        Ok(())
    }

    pub fn present_alpha(&mut self, _global_alpha: u8) -> bool { false }
    pub fn present_position(&mut self, _x: i32, _y: i32, _global_alpha: u8) -> bool { false }
    pub fn hide(&mut self) {}
    pub fn hide_and_release_surface(&mut self) {}
    pub fn set_timer(&self, _id: usize, _interval_ms: u32) {}
    pub fn kill_timer(&self, _id: usize) {}
}

struct HostShared {
    capture_visible: AtomicBool,
    wda_refresh_count: AtomicUsize,
    hwnd_atomic: AtomicIsize,
    screen_offset: Mutex<(i32, i32)>,
}

pub struct LayeredWindowHost {
    shared: Arc<HostShared>,
}

impl LayeredWindowHost {
    pub fn new(config: LayeredWindowConfig) -> Self {
        Self {
            shared: Arc::new(HostShared {
                capture_visible: AtomicBool::new(config.initial_capture_visible),
                wda_refresh_count: AtomicUsize::new(0),
                hwnd_atomic: AtomicIsize::new(0),
                screen_offset: Mutex::new(config.screen_offset),
            }),
        }
    }

    pub fn ensure_started<H, F>(&self, _make_handler: F) -> Option<isize>
    where
        H: LayeredHandler,
        F: FnOnce() -> H + Send + 'static,
    {
        None
    }

    pub fn wait_until_state<F>(&self, _timeout: Duration, _pred: F) -> bool
    where
        F: Fn(bool, bool, (i32, i32)) -> bool,
    {
        false
    }

    pub fn post_message(&self, _msg: u32, _wparam: usize, _lparam: isize) -> bool {
        false
    }

    pub fn set_capture_visible(&self, visible: bool) -> bool {
        self.shared.capture_visible.store(visible, Ordering::Relaxed);
        true
    }

    pub fn capture_visible(&self) -> bool {
        self.shared.capture_visible.load(Ordering::Relaxed)
    }

    pub fn wda_refresh_count(&self) -> usize {
        self.shared.wda_refresh_count.load(Ordering::Relaxed)
    }

    pub fn raw_hwnd(&self) -> Option<isize> {
        let h = self.shared.hwnd_atomic.load(Ordering::Relaxed);
        (h != 0).then_some(h)
    }

    pub fn is_visible(&self) -> bool { false }
    pub fn is_edit_mode(&self) -> bool { false }
    pub fn is_thread_running(&self) -> bool { false }

    pub fn set_screen_offset(&self, offset: (i32, i32)) {
        if let Ok(mut g) = self.shared.screen_offset.lock() {
            *g = offset;
        }
    }

    pub fn screen_offset(&self) -> (i32, i32) {
        self.shared.screen_offset.lock().map(|g| *g).unwrap_or((0, 0))
    }

    pub fn surface_size(&self) -> (i32, i32) { (0, 0) }
    pub fn surface_realloc_count(&self) -> usize { 0 }
    pub fn close(&self) {}
}
