//! Linux `wlr-layer-shell` + `wl_shm` backend for `layered.rs` (Hyprland / wlroots).

use std::collections::HashMap;
use std::fs::OpenOptions;
use std::marker::PhantomData;
use std::os::fd::AsFd;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use gh_core::frame::RectI32;
use memmap2::MmapMut;
use wayland_client::protocol::{
    wl_buffer, wl_compositor, wl_output, wl_region, wl_registry, wl_shm, wl_shm_pool, wl_surface,
};
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle, delegate_noop};
use wayland_protocols_wlr::layer_shell::v1::client::{zwlr_layer_shell_v1, zwlr_layer_surface_v1};

use crate::{HudError, HudResult};

pub const WDA_REFRESH_INTERVAL_MS: u64 = 2000;
pub const WDA_REFRESH_MS: u32 = 2000;
pub const CAPTURE_AFFINITY_MSG: u32 = gh_core::WM_APP_CAPTURE_AFFINITY;
pub const CAPTURE_ROP_GUARD: u32 = 0x00CC_0020;
pub const WM_APP_HOST_CLOSE: u32 = 0x8000 + 0x70;
pub const EX_STYLE_CLICK_THROUGH: u32 = 0;
pub const EX_STYLE_INTERACTIVE: u32 = 0;
pub const TIMER_ID_WDA_REFRESH: usize = 102;
pub const OFFSCREEN_TEST_OFFSET: (i32, i32) = (-20_000, -20_000);

static NEXT_HWND: AtomicIsize = AtomicIsize::new(1);
static NEXT_SHM_ID: AtomicUsize = AtomicUsize::new(1);

pub fn is_hud_offscreen_env() -> bool {
    std::env::var("GH_HUD_OFFSCREEN")
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false)
}

pub fn resolve_screen_offset(configured: (i32, i32), env_offscreen: bool) -> (i32, i32) {
    if env_offscreen {
        OFFSCREEN_TEST_OFFSET
    } else {
        configured
    }
}

pub fn rgba_to_premultiplied_bgra_into(rgba: &[u8], out_bgra: &mut [u8]) -> HudResult<()> {
    if rgba.len() % 4 != 0 || out_bgra.len() < rgba.len() {
        return Err(HudError::InvalidBuffer(
            "rgba/bgra buffer length mismatch".to_string(),
        ));
    }
    for (src, dst) in rgba.chunks_exact(4).zip(out_bgra.chunks_exact_mut(4)) {
        let a = src[3] as u16;
        dst[0] = ((src[2] as u16 * a + 127) / 255) as u8;
        dst[1] = ((src[1] as u16 * a + 127) / 255) as u8;
        dst[2] = ((src[0] as u16 * a + 127) / 255) as u8;
        dst[3] = src[3];
    }
    Ok(())
}

pub fn rgba_to_premultiplied_bgra(rgba: &[u8]) -> HudResult<Vec<u8>> {
    let mut out = vec![0u8; rgba.len()];
    rgba_to_premultiplied_bgra_into(rgba, &mut out)?;
    Ok(out)
}

pub fn premultiplied_rgba_to_bgra_into(pm_rgba: &[u8], out_bgra: &mut [u8]) -> HudResult<()> {
    if pm_rgba.len() % 4 != 0 || out_bgra.len() < pm_rgba.len() {
        return Err(HudError::InvalidBuffer(
            "pm_rgba/bgra buffer length mismatch".to_string(),
        ));
    }
    for (src, dst) in pm_rgba.chunks_exact(4).zip(out_bgra.chunks_exact_mut(4)) {
        dst[0] = src[2];
        dst[1] = src[1];
        dst[2] = src[0];
        dst[3] = src[3];
    }
    Ok(())
}

pub fn premultiplied_rgba_to_bgra(pm_rgba: &[u8]) -> HudResult<Vec<u8>> {
    let mut out = vec![0u8; pm_rgba.len()];
    premultiplied_rgba_to_bgra_into(pm_rgba, &mut out)?;
    Ok(out)
}

fn hypr_monitor_origin() -> (i32, i32) {
    let out = match std::process::Command::new("hyprctl").args(["monitors"]).output() {
        Ok(o) if o.status.success() => o.stdout,
        _ => return (0, 0),
    };
    let text = String::from_utf8_lossy(&out);
    for line in text.lines() {
        let l = line.trim();
        if l.contains('@') && l.contains(" at ") {
            if let Some(pos) = l.split(" at ").nth(1) {
                let mut it = pos.trim().split('x').map(|v| v.parse::<i32>().ok());
                if let (Some(Some(ox)), Some(Some(oy))) = (it.next(), it.next()) {
                    return (ox, oy);
                }
            }
        }
    }
    (0, 0)
}

pub fn query_monitor_work_area(_point_x: i32, _point_y: i32) -> (i32, i32, i32, i32) {
    query_monitor_bounds(_point_x, _point_y)
}

pub fn query_monitor_bounds(_point_x: i32, _point_y: i32) -> (i32, i32, i32, i32) {
    let (w, h) = gh_win32::capture::WindowFinder::get_screen_dimensions();
    (0, 0, w, h)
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
    let deadline = Instant::now() + timeout;
    while !handle.is_finished() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    if handle.is_finished() {
        let _ = handle.join();
    }
}

struct WaylandState {
    compositor: Option<wl_compositor::WlCompositor>,
    shm: Option<wl_shm::WlShm>,
    layer_shell: Option<zwlr_layer_shell_v1::ZwlrLayerShellV1>,
    outputs: Vec<wl_output::WlOutput>,
    surface: Option<wl_surface::WlSurface>,
    layer_surface: Option<zwlr_layer_surface_v1::ZwlrLayerSurfaceV1>,
    configured: bool,
    closed: bool,
    buffer: Option<wl_buffer::WlBuffer>,
    pool: Option<wl_shm_pool::WlShmPool>,
    mmap: Option<MmapMut>,
    buf_size: (i32, i32),
    last_pos: (i32, i32),
    last_alpha: u8,
    visible: bool,
    realloc_count: usize,
}

impl WaylandState {
    fn new() -> Self {
        Self {
            compositor: None,
            shm: None,
            layer_shell: None,
            outputs: Vec::new(),
            surface: None,
            layer_surface: None,
            configured: false,
            closed: false,
            buffer: None,
            pool: None,
            mmap: None,
            buf_size: (0, 0),
            last_pos: (0, 0),
            last_alpha: 255,
            visible: false,
            realloc_count: 0,
        }
    }

    fn ensure_layer_surface(
        &mut self,
        qh: &QueueHandle<Self>,
        eq: &mut EventQueue<Self>,
        namespace: &str,
        w: i32,
        h: i32,
        x: i32,
        y: i32,
    ) -> bool {
        if self.layer_surface.is_some() {
            return true;
        }
        let (Some(compositor), Some(layer_shell)) =
            (self.compositor.clone(), self.layer_shell.clone())
        else {
            return false;
        };

        let surface = compositor.create_surface(qh, ());
        // Click-through: empty input region
        let empty_region = compositor.create_region(qh, ());
        surface.set_input_region(Some(&empty_region));
        empty_region.destroy();

        let output = self.outputs.first();
        let layer_surface = layer_shell.get_layer_surface(
            &surface,
            output,
            zwlr_layer_shell_v1::Layer::Overlay,
            namespace.to_string(),
            qh,
            (),
        );
        layer_surface.set_anchor(
            zwlr_layer_surface_v1::Anchor::Top | zwlr_layer_surface_v1::Anchor::Left,
        );
        layer_surface.set_exclusive_zone(-1);
        layer_surface.set_keyboard_interactivity(
            zwlr_layer_surface_v1::KeyboardInteractivity::None,
        );
        layer_surface.set_size(w.max(1) as u32, h.max(1) as u32);
        let mx = if x < 0 { (x + 1920).max(0) } else { x };
        let my = y.max(0);
        layer_surface.set_margin(my, 0, 0, mx);
        surface.commit();

        self.surface = Some(surface);
        self.layer_surface = Some(layer_surface);
        self.configured = false;
        let _ = eq.roundtrip(self);
        self.configured || self.layer_surface.is_some()
    }

    fn ensure_buffer(
        &mut self,
        qh: &QueueHandle<Self>,
        w: i32,
        h: i32,
    ) -> HudResult<()> {
        if self.buf_size == (w, h) && self.buffer.is_some() && self.mmap.is_some() {
            return Ok(());
        }
        let shm = self
            .shm
            .clone()
            .ok_or_else(|| HudError::Render("wl_shm not available".to_string()))?;

        if let Some(old_buf) = self.buffer.take() {
            old_buf.destroy();
        }
        if let Some(old_pool) = self.pool.take() {
            old_pool.destroy();
        }
        self.mmap = None;

        let byte_len = (w as usize)
            .checked_mul(h as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| HudError::InvalidBuffer("surface size overflow".to_string()))?;
        let dir = std::env::var_os("XDG_RUNTIME_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("/tmp"));
        let id = NEXT_SHM_ID.fetch_add(1, Ordering::Relaxed);
        let path = dir.join(format!("gh-hud-shm-{}-{}.tmp", std::process::id(), id));

        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)?;
        let _ = std::fs::remove_file(&path);
        file.set_len(byte_len as u64)?;

        let mmap = unsafe { MmapMut::map_mut(&file)? };
        let pool = shm.create_pool(file.as_fd(), byte_len as i32, qh, ());
        let buffer = pool.create_buffer(0, w, h, w * 4, wl_shm::Format::Argb8888, qh, ());

        self.mmap = Some(mmap);
        self.pool = Some(pool);
        self.buffer = Some(buffer);
        self.buf_size = (w, h);
        self.realloc_count += 1;
        Ok(())
    }

    fn hide_surface(&mut self) {
        if let Some(surface) = self.surface.as_ref() {
            surface.attach(None, 0, 0);
            surface.commit();
        }
        self.visible = false;
    }

    fn destroy_surface(&mut self) {
        if let Some(buf) = self.buffer.take() {
            buf.destroy();
        }
        if let Some(pool) = self.pool.take() {
            pool.destroy();
        }
        self.mmap = None;
        if let Some(ls) = self.layer_surface.take() {
            ls.destroy();
        }
        if let Some(s) = self.surface.take() {
            s.destroy();
        }
        self.buf_size = (0, 0);
        self.configured = false;
        self.visible = false;
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for WaylandState {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            match interface.as_str() {
                "wl_compositor" => {
                    state.compositor =
                        Some(registry.bind::<wl_compositor::WlCompositor, _, _>(name, version.min(4), qh, ()));
                }
                "wl_shm" => {
                    state.shm =
                        Some(registry.bind::<wl_shm::WlShm, _, _>(name, version.min(1), qh, ()));
                }
                "zwlr_layer_shell_v1" => {
                    state.layer_shell = Some(
                        registry.bind::<zwlr_layer_shell_v1::ZwlrLayerShellV1, _, _>(
                            name,
                            version.min(4),
                            qh,
                            (),
                        ),
                    );
                }
                "wl_output" => {
                    let out = registry.bind::<wl_output::WlOutput, _, _>(name, version.min(3), qh, ());
                    state.outputs.push(out);
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<zwlr_layer_surface_v1::ZwlrLayerSurfaceV1, ()> for WaylandState {
    fn event(
        state: &mut Self,
        layer_surface: &zwlr_layer_surface_v1::ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_layer_surface_v1::Event::Configure { serial, .. } => {
                layer_surface.ack_configure(serial);
                state.configured = true;
            }
            zwlr_layer_surface_v1::Event::Closed => {
                state.closed = true;
            }
            _ => {}
        }
    }
}

delegate_noop!(WaylandState: ignore wl_compositor::WlCompositor);
delegate_noop!(WaylandState: ignore wl_surface::WlSurface);
delegate_noop!(WaylandState: ignore wl_region::WlRegion);
delegate_noop!(WaylandState: ignore wl_shm::WlShm);
delegate_noop!(WaylandState: ignore wl_shm_pool::WlShmPool);
delegate_noop!(WaylandState: ignore wl_buffer::WlBuffer);
delegate_noop!(WaylandState: ignore wl_output::WlOutput);
delegate_noop!(WaylandState: ignore zwlr_layer_shell_v1::ZwlrLayerShellV1);

enum HostMsg {
    App(u32, usize, isize),
    Close,
}

pub struct LayeredWindowCtx<'a> {
    hwnd: isize,
    shared: &'a Arc<HostShared>,
    wl: &'a mut WaylandState,
    qh: &'a QueueHandle<WaylandState>,
    eq: &'a mut EventQueue<WaylandState>,
    timers: &'a mut HashMap<usize, (Duration, Instant)>,
    edit_mode: &'a mut bool,
    namespace: &'a str,
    _marker: PhantomData<&'a ()>,
}

impl<'a> LayeredWindowCtx<'a> {
    pub fn raw_hwnd(&self) -> isize { self.hwnd }
    pub fn is_visible(&self) -> bool { self.wl.visible }
    pub fn is_dragging(&self) -> bool { false }
    pub fn is_edit_mode(&self) -> bool { *self.edit_mode }
    pub fn is_click_through(&self) -> bool { !*self.edit_mode }
    pub fn surface_size(&self) -> (i32, i32) { self.wl.buf_size }
    pub fn surface_realloc_count(&self) -> usize { self.wl.realloc_count }
    pub fn screen_offset(&self) -> (i32, i32) {
        self.shared.screen_offset.lock().map(|g| *g).unwrap_or((0, 0))
    }

    pub fn set_edit_mode(&mut self, enabled: bool) {
        *self.edit_mode = enabled;
        self.shared.edit_mode.store(enabled, Ordering::Relaxed);
    }

    pub fn set_capture_visible(&mut self, visible: bool) {
        self.shared.capture_visible.store(visible, Ordering::Relaxed);
    }

    fn sync_shared(&self) {
        self.shared.visible.store(self.wl.visible, Ordering::Relaxed);
        self.shared.realloc_count.store(self.wl.realloc_count, Ordering::Relaxed);
        if let Ok(mut sz) = self.shared.surface_size.lock() {
            *sz = self.wl.buf_size;
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn present_premultiplied_rgba(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        pm_rgba: &[u8],
        global_alpha: u8,
        keep_position: bool,
    ) -> HudResult<()> {
        if w <= 0 || h <= 0 {
            self.hide();
            return Ok(());
        }
        let expected = (w as usize) * (h as usize) * 4;
        if pm_rgba.len() < expected {
            return Err(HudError::InvalidBuffer(
                "pm_rgba buffer shorter than w*h*4".to_string(),
            ));
        }

        let (px, py) = if keep_position {
            self.wl.last_pos
        } else {
            let (ox, oy) = self.screen_offset();
            let (mx, my) = hypr_monitor_origin();
            (x - ox - mx, y - oy - my)
        };

        if !self.wl.ensure_layer_surface(self.qh, self.eq, self.namespace, w, h, px, py) {
            return Err(HudError::Render(
                "wlr-layer-shell surface creation failed".to_string(),
            ));
        }
        self.wl.ensure_buffer(self.qh, w, h)?;

        if let Some(mmap) = self.wl.mmap.as_mut() {
            let dst = &mut mmap[..expected];
            if global_alpha == 255 {
                premultiplied_rgba_to_bgra_into(&pm_rgba[..expected], dst)?;
            } else {
                let ga = global_alpha as u16;
                for (src, d) in pm_rgba[..expected].chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
                    d[0] = ((src[2] as u16 * ga + 127) / 255) as u8;
                    d[1] = ((src[1] as u16 * ga + 127) / 255) as u8;
                    d[2] = ((src[0] as u16 * ga + 127) / 255) as u8;
                    d[3] = ((src[3] as u16 * ga + 127) / 255) as u8;
                }
            }
        }

        if let Some(ls) = self.wl.layer_surface.as_ref() {
            ls.set_size(w as u32, h as u32);
            if !keep_position || self.wl.last_pos != (px, py) {
                ls.set_margin(py.max(0), 0, 0, if px < 0 { (px + 1920).max(0) } else { px });
                self.wl.last_pos = (px, py);
            }
        }
        if let (Some(surface), Some(buffer)) = (self.wl.surface.as_ref(), self.wl.buffer.as_ref()) {
            surface.attach(Some(buffer), 0, 0);
            surface.damage_buffer(0, 0, w, h);
            surface.commit();
        }
        self.wl.visible = true;
        self.wl.last_alpha = global_alpha;
        self.sync_shared();
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn present_straight_rgba(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        rgba: &[u8],
        global_alpha: u8,
        keep_position: bool,
    ) -> HudResult<()> {
        if w <= 0 || h <= 0 {
            self.hide();
            return Ok(());
        }
        let expected = (w as usize) * (h as usize) * 4;
        if rgba.len() < expected {
            return Err(HudError::InvalidBuffer(
                "rgba buffer shorter than w*h*4".to_string(),
            ));
        }
        let mut pm = vec![0u8; expected];
        for (src, dst) in rgba[..expected].chunks_exact(4).zip(pm.chunks_exact_mut(4)) {
            let a = src[3] as u16;
            dst[0] = ((src[0] as u16 * a + 127) / 255) as u8;
            dst[1] = ((src[1] as u16 * a + 127) / 255) as u8;
            dst[2] = ((src[2] as u16 * a + 127) / 255) as u8;
            dst[3] = src[3];
        }
        self.present_premultiplied_rgba(x, y, w, h, &pm, global_alpha, keep_position)
    }

    pub fn present_alpha(&mut self, global_alpha: u8) -> bool {
        self.wl.last_alpha = global_alpha;
        if let Some(s) = self.wl.surface.as_ref() {
            s.commit();
            return true;
        }
        false
    }

    pub fn present_position(&mut self, x: i32, y: i32, global_alpha: u8) -> bool {
        let (ox, oy) = self.screen_offset();
        let (mx, my) = hypr_monitor_origin();
        let (px, py) = (x - ox - mx, y - oy - my);
        self.wl.last_pos = (px, py);
        self.wl.last_alpha = global_alpha;
        if let (Some(ls), Some(s)) = (self.wl.layer_surface.as_ref(), self.wl.surface.as_ref()) {
            ls.set_margin(py.max(0), 0, 0, if px < 0 { (px + 1920).max(0) } else { px });
            s.commit();
            return true;
        }
        false
    }

    pub fn hide(&mut self) {
        self.wl.destroy_surface();
        self.sync_shared();
    }

    pub fn hide_and_release_surface(&mut self) {
        self.wl.destroy_surface();
        self.sync_shared();
    }

    pub fn set_timer(&self, _id: usize, _interval_ms: u32) {
        // Retained for trait parity; host handles timers via HashMap when needed.
    }

    pub fn kill_timer(&self, _id: usize) {}
}

struct HostShared {
    capture_visible: AtomicBool,
    wda_refresh_count: AtomicUsize,
    hwnd_atomic: AtomicIsize,
    visible: AtomicBool,
    edit_mode: AtomicBool,
    running: AtomicBool,
    realloc_count: AtomicUsize,
    surface_size: Mutex<(i32, i32)>,
    screen_offset: Mutex<(i32, i32)>,
}

pub struct LayeredWindowHost {
    config: LayeredWindowConfig,
    shared: Arc<HostShared>,
    tx: Mutex<Option<Sender<HostMsg>>>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl LayeredWindowHost {
    pub fn new(config: LayeredWindowConfig) -> Self {
        Self {
            shared: Arc::new(HostShared {
                capture_visible: AtomicBool::new(config.initial_capture_visible),
                wda_refresh_count: AtomicUsize::new(0),
                hwnd_atomic: AtomicIsize::new(0),
                visible: AtomicBool::new(false),
                edit_mode: AtomicBool::new(false),
                running: AtomicBool::new(false),
                realloc_count: AtomicUsize::new(0),
                surface_size: Mutex::new((0, 0)),
                screen_offset: Mutex::new(config.screen_offset),
            }),
            config,
            tx: Mutex::new(None),
            thread: Mutex::new(None),
        }
    }

    pub fn ensure_started<H, F>(&self, make_handler: F) -> Option<isize>
    where
        H: LayeredHandler,
        F: FnOnce() -> H + Send + 'static,
    {
        if self.shared.running.load(Ordering::Relaxed) {
            return self.raw_hwnd();
        }
        let conn = match Connection::connect_to_env() {
            Ok(c) => c,
            Err(_) => return None,
        };

        let hwnd = NEXT_HWND.fetch_add(1, Ordering::Relaxed);
        let (tx, rx): (Sender<HostMsg>, Receiver<HostMsg>) = mpsc::channel();
        self.shared.hwnd_atomic.store(hwnd, Ordering::Relaxed);
        self.shared.running.store(true, Ordering::Relaxed);
        if let Ok(mut g) = self.tx.lock() {
            *g = Some(tx);
        }

        let shared = Arc::clone(&self.shared);
        let namespace = self.config.window_title.to_string();
        let thread_name = self.config.thread_name.to_string();

        let handle = std::thread::Builder::new()
            .name(thread_name)
            .spawn(move || {
                let mut eq: EventQueue<WaylandState> = conn.new_event_queue();
                let qh = eq.handle();
                let mut wl = WaylandState::new();
                let _registry = conn.display().get_registry(&qh, ());
                let _ = eq.roundtrip(&mut wl);

                let mut handler = make_handler();
                let mut timers: HashMap<usize, (Duration, Instant)> = HashMap::new();
                let mut edit_mode = false;

                loop {
                    let mut should_close = false;
                    while let Ok(msg) = rx.try_recv() {
                        match msg {
                            HostMsg::App(m, wp, lp) => {
                                if m == WM_APP_HOST_CLOSE {
                                    should_close = true;
                                    break;
                                }
                                let mut ctx = LayeredWindowCtx {
                                    hwnd,
                                    shared: &shared,
                                    wl: &mut wl,
                                    qh: &qh,
                                    eq: &mut eq,
                                    timers: &mut timers,
                                    edit_mode: &mut edit_mode,
                                    namespace: &namespace,
                                    _marker: PhantomData,
                                };
                                let _ = handler.on_app_message(&mut ctx, m, wp, lp);
                            }
                            HostMsg::Close => {
                                should_close = true;
                                break;
                            }
                        }
                    }

                    if should_close || wl.closed {
                        break;
                    }

                    let _ = eq.dispatch_pending(&mut wl);
                    let _ = conn.flush();
                    std::thread::sleep(Duration::from_millis(8));
                }

                let mut ctx = LayeredWindowCtx {
                    hwnd,
                    shared: &shared,
                    wl: &mut wl,
                    qh: &qh,
                    eq: &mut eq,
                    timers: &mut timers,
                    edit_mode: &mut edit_mode,
                    namespace: &namespace,
                    _marker: PhantomData,
                };
                handler.on_destroy(&mut ctx);
                wl.destroy_surface();
                let _ = conn.flush();
                shared.running.store(false, Ordering::Relaxed);
                shared.visible.store(false, Ordering::Relaxed);
                shared.hwnd_atomic.store(0, Ordering::Relaxed);
            })
            .ok()?;

        if let Ok(mut g) = self.thread.lock() {
            *g = Some(handle);
        }
        Some(hwnd)
    }

    pub fn wait_until_state<F>(&self, timeout: Duration, pred: F) -> bool
    where
        F: Fn(bool, bool, (i32, i32)) -> bool,
    {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if pred(self.is_visible(), self.is_edit_mode(), self.surface_size()) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        pred(self.is_visible(), self.is_edit_mode(), self.surface_size())
    }

    pub fn post_message(&self, msg: u32, wparam: usize, lparam: isize) -> bool {
        if let Ok(g) = self.tx.lock() {
            if let Some(tx) = g.as_ref() {
                return tx.send(HostMsg::App(msg, wparam, lparam)).is_ok();
            }
        }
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

    pub fn is_visible(&self) -> bool {
        self.shared.visible.load(Ordering::Relaxed)
    }

    pub fn is_edit_mode(&self) -> bool {
        self.shared.edit_mode.load(Ordering::Relaxed)
    }

    pub fn is_thread_running(&self) -> bool {
        self.shared.running.load(Ordering::Relaxed)
    }

    pub fn set_screen_offset(&self, offset: (i32, i32)) {
        if let Ok(mut g) = self.shared.screen_offset.lock() {
            *g = offset;
        }
    }

    pub fn screen_offset(&self) -> (i32, i32) {
        self.shared.screen_offset.lock().map(|g| *g).unwrap_or((0, 0))
    }

    pub fn surface_size(&self) -> (i32, i32) {
        self.shared.surface_size.lock().map(|g| *g).unwrap_or((0, 0))
    }

    pub fn surface_realloc_count(&self) -> usize {
        self.shared.realloc_count.load(Ordering::Relaxed)
    }

    pub fn close(&self) {
        if let Ok(mut g) = self.tx.lock() {
            if let Some(tx) = g.take() {
                let _ = tx.send(HostMsg::Close);
            }
        }
        if let Ok(mut g) = self.thread.lock() {
            if let Some(h) = g.take() {
                join_with_timeout(h, Duration::from_secs(2));
            }
        }
    }
}
