//! Burns the app's Mini-HUD into a replayed session and writes the result as a video (ffmpeg) or
//! as one PNG per frame, so a clean recording can become a demo clip for guides and release posts.
//!
//! The HUD is the replay's own production `NavMiniHud`, drawn off-screen on the session clock: the
//! clip shows what the app showed during the recorded play, flashes included, in the language the
//! replay runs in. The web map's Radar filter pins are not recorded, so no Radar is drawn.

use crate::compositor::{blend_premul_rgba_onto_bgra, save_bgra_png};
use gh_core::frame::{FrameBuf, PixelFormat, RectI32};
use gh_hud::nav_hud::{HudOffscreenFrame, NavHudOffscreen, NavMiniHud};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};

/// Pixelation block size, in source pixels: coarse enough to make overlay text unreadable.
pub const PIXELATE_BLOCK_PX: u32 = 16;

const VIDEO_EXTENSIONS: &[&str] = &["mp4", "mkv", "mov"];

#[derive(Debug, Clone)]
pub struct VideoRenderOptions {
    /// A `.mp4`, `.mkv` or `.mov` file (encoded with ffmpeg), or a directory that receives one PNG
    /// per frame.
    pub out: PathBuf,
    /// HUD language (`vi` or `en`); `None` keeps the replay's language.
    pub lang: Option<String>,
    /// Output height in pixels, width following the aspect ratio; `None` keeps the source size.
    /// Video files only.
    pub height: Option<u32>,
    /// x264 quality factor, lower is better. Video files only.
    pub crf: u8,
    /// Regions to pixelate in every frame before the HUD is drawn (for example an overlay that
    /// shows a name), in source pixels.
    pub pixelate: Vec<RectI32>,
}

impl VideoRenderOptions {
    /// Whether `out` names a video file rather than a PNG directory.
    pub fn writes_video_file(&self) -> bool {
        self.out
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| VIDEO_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct VideoRenderReport {
    pub out: String,
    pub fps: f64,
    pub frames_written: usize,
    pub frames_with_hud: usize,
    pub frames_with_flash: usize,
    /// Each flash line as it appeared, in order (the same line twice when it was shown twice).
    pub flashes: Vec<String>,
}

/// Parses `x,y,w,h` (source pixels) for `--video-pixelate`.
pub fn parse_rect(s: &str) -> Result<RectI32, String> {
    let parts: Vec<i32> = s
        .split(',')
        .map(|p| p.trim().parse::<i32>())
        .collect::<Result<_, _>>()
        .map_err(|_| format!("expected x,y,w,h in pixels, got {s:?}"))?;
    match parts.as_slice() {
        [x, y, w, h] if *w > 0 && *h > 0 => Ok(RectI32 {
            x: *x,
            y: *y,
            width: *w,
            height: *h,
        }),
        _ => Err(format!("expected x,y,w,h with w and h above 0, got {s:?}")),
    }
}

/// Replaces `rect` (clipped to the frame) with flat blocks of `block` pixels, each the average
/// of the pixels it covers.
pub fn pixelate_rect(frame: &mut FrameBuf, rect: RectI32, block: u32) {
    let bpp = match frame.format {
        PixelFormat::Bgra8 => 4usize,
        PixelFormat::Bgr8 => 3usize,
        _ => return,
    };
    let x0 = rect.x.max(0) as usize;
    let y0 = rect.y.max(0) as usize;
    let x1 = (rect.x.saturating_add(rect.width)).clamp(0, frame.width as i32) as usize;
    let y1 = (rect.y.saturating_add(rect.height)).clamp(0, frame.height as i32) as usize;
    let block = block.max(1) as usize;
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    for by in (y0..y1).step_by(block) {
        let bye = (by + block).min(y1);
        for bx in (x0..x1).step_by(block) {
            let bxe = (bx + block).min(x1);
            let mut sum = [0u64; 4];
            for y in by..bye {
                let row = y * frame.stride;
                for x in bx..bxe {
                    let o = row + x * bpp;
                    for (c, s) in sum.iter_mut().enumerate().take(bpp) {
                        *s += u64::from(frame.data[o + c]);
                    }
                }
            }
            let n = ((bye - by) * (bxe - bx)) as u64;
            let avg = sum.map(|s| (s / n) as u8);
            for y in by..bye {
                let row = y * frame.stride;
                for x in bx..bxe {
                    let o = row + x * bpp;
                    frame.data[o..o + bpp].copy_from_slice(&avg[..bpp]);
                }
            }
        }
    }
}

/// Draws one off-screen HUD frame onto `frame` at its own position and opacity.
pub fn burn_hud(frame: &mut FrameBuf, hud: &HudOffscreenFrame) {
    blend_premul_rgba_onto_bgra(
        frame,
        hud.width,
        hud.height,
        &hud.rgba,
        hud.x,
        hud.y,
        f32::from(hud.alpha) / 255.0,
    );
}

/// The ffmpeg arguments that encode raw frames from stdin into `opts.out`.
pub fn ffmpeg_args(
    opts: &VideoRenderOptions,
    width: u32,
    height: u32,
    format: PixelFormat,
    fps: f64,
) -> Result<Vec<String>, String> {
    let pix_fmt = match format {
        PixelFormat::Bgra8 => "bgra",
        PixelFormat::Bgr8 => "bgr24",
        other => return Err(format!("cannot encode {other:?} frames")),
    };
    let mut args: Vec<String> = [
        "-hide_banner",
        "-loglevel",
        "error",
        "-y",
        "-f",
        "rawvideo",
        "-pix_fmt",
        pix_fmt,
        "-s",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();
    args.push(format!("{width}x{height}"));
    args.extend([
        "-r".to_owned(),
        format!("{fps}"),
        "-i".to_owned(),
        "pipe:0".to_owned(),
    ]);
    if let Some(h) = opts.height.filter(|h| *h != height) {
        args.extend(["-vf".to_owned(), format!("scale=-2:{h}:flags=lanczos")]);
    }
    args.extend(
        [
            "-c:v",
            "libx264",
            "-preset",
            "slow",
            "-crf",
            &opts.crf.to_string(),
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
        ]
        .iter()
        .map(|s| (*s).to_owned()),
    );
    args.push(opts.out.to_string_lossy().into_owned());
    Ok(args)
}

enum Sink {
    Png {
        dir: PathBuf,
    },
    Ffmpeg {
        child: Child,
        stdin: Option<ChildStdin>,
        size: (u32, u32),
    },
}

/// Burns the HUD into each replayed frame and writes the frames out.
pub struct VideoBurner {
    opts: VideoRenderOptions,
    ffmpeg: Option<PathBuf>,
    fps: f64,
    hud: NavHudOffscreen,
    sink: Option<Sink>,
    last_flash_id: Option<u64>,
    report: VideoRenderReport,
}

impl VideoBurner {
    /// `fps` is the session's frame rate, which a video file keeps.
    pub fn new(
        opts: &VideoRenderOptions,
        hud: &NavMiniHud,
        ffmpeg: Option<&Path>,
        fps: f64,
    ) -> Result<Self, String> {
        if opts.writes_video_file() {
            if ffmpeg.is_none() {
                return Err("writing a video file requires --ffmpeg <PATH>".to_owned());
            }
            if let Some(parent) = opts.out.parent().filter(|p| !p.as_os_str().is_empty()) {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
            }
        } else {
            std::fs::create_dir_all(&opts.out)
                .map_err(|e| format!("cannot create {}: {e}", opts.out.display()))?;
        }
        Ok(Self {
            opts: opts.clone(),
            ffmpeg: ffmpeg.map(Path::to_path_buf),
            fps: if fps.is_finite() && fps > 0.0 {
                fps
            } else {
                20.0
            },
            hud: hud.offscreen(),
            sink: None,
            last_flash_id: None,
            report: VideoRenderReport {
                out: opts.out.display().to_string(),
                ..Default::default()
            },
        })
    }

    /// Pixelates the configured regions, draws the HUD as it is at `now_s` (session seconds), and
    /// writes the frame. `screen` is the recorded game window size.
    pub fn push(
        &mut self,
        hud: &NavMiniHud,
        frame: &mut FrameBuf,
        now_s: f64,
        screen: (i32, i32),
    ) -> Result<(), String> {
        for rect in &self.opts.pixelate {
            pixelate_rect(frame, *rect, PIXELATE_BLOCK_PX);
        }
        let drawn = hud.render_offscreen(&mut self.hud, now_s, screen);
        if let Some(h) = &drawn {
            burn_hud(frame, h);
            self.report.frames_with_hud += 1;
        }
        let (flash, flash_id) = drawn.map_or((None, None), |h| (h.flash, h.flash_id));
        if let Some(text) = flash {
            self.report.frames_with_flash += 1;
            if flash_id != self.last_flash_id {
                self.report.flashes.push(text);
            }
        }
        self.last_flash_id = flash_id;
        self.write(frame)?;
        self.report.frames_written += 1;
        Ok(())
    }

    fn write(&mut self, frame: &FrameBuf) -> Result<(), String> {
        if self.sink.is_none() {
            self.sink = Some(self.open_sink(frame)?);
        }
        match self.sink.as_mut().expect("sink opened above") {
            Sink::Png { dir } => save_bgra_png(
                frame,
                &dir.join(format!("frame_{:06}.png", self.report.frames_written + 1)),
            ),
            Sink::Ffmpeg { stdin, size, .. } => {
                if *size != (frame.width, frame.height) {
                    return Err(format!(
                        "frame size changed from {}x{} to {}x{}",
                        size.0, size.1, frame.width, frame.height
                    ));
                }
                let pipe = stdin.as_mut().ok_or("ffmpeg stdin already closed")?;
                let row_bytes = frame.width as usize
                    * match frame.format {
                        PixelFormat::Bgra8 => 4,
                        _ => 3,
                    };
                for y in 0..frame.height as usize {
                    let start = y * frame.stride;
                    pipe.write_all(&frame.data[start..start + row_bytes])
                        .map_err(|e| format!("ffmpeg stopped taking frames: {e}"))?;
                }
                Ok(())
            }
        }
    }

    fn open_sink(&self, first: &FrameBuf) -> Result<Sink, String> {
        if !self.opts.writes_video_file() {
            return Ok(Sink::Png {
                dir: self.opts.out.clone(),
            });
        }
        let ffmpeg = self.ffmpeg.as_ref().ok_or("ffmpeg path missing")?;
        let args = ffmpeg_args(
            &self.opts,
            first.width,
            first.height,
            first.format,
            self.fps,
        )?;
        let mut child = Command::new(ffmpeg)
            .args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("cannot start ffmpeg {}: {e}", ffmpeg.display()))?;
        let stdin = child.stdin.take();
        Ok(Sink::Ffmpeg {
            child,
            stdin,
            size: (first.width, first.height),
        })
    }

    /// What has been written so far.
    pub fn report(&self) -> &VideoRenderReport {
        &self.report
    }

    /// Closes the output and returns what was written.
    pub fn finish(mut self) -> Result<VideoRenderReport, String> {
        self.report.fps = self.fps;
        if let Some(Sink::Ffmpeg { child, stdin, .. }) = self.sink.take() {
            drop(stdin);
            let out = child
                .wait_with_output()
                .map_err(|e| format!("ffmpeg did not finish: {e}"))?;
            if !out.status.success() {
                return Err(format!(
                    "ffmpeg failed ({}): {}",
                    out.status,
                    String::from_utf8_lossy(&out.stderr).trim()
                ));
            }
        }
        Ok(self.report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame_with(w: u32, h: u32, format: PixelFormat, f: impl Fn(u32, u32) -> u8) -> FrameBuf {
        let mut frame = FrameBuf::new_zeroed(w, h, format);
        let bpp = if format == PixelFormat::Bgra8 { 4 } else { 3 };
        for y in 0..h {
            for x in 0..w {
                let o = y as usize * frame.stride + x as usize * bpp;
                for c in 0..bpp {
                    frame.data[o + c] = f(x, y).wrapping_add(c as u8);
                }
            }
        }
        frame
    }

    #[test]
    fn pixelate_flattens_each_block_inside_the_rect_and_leaves_the_rest() {
        let src = frame_with(40, 30, PixelFormat::Bgr8, |x, y| (x * 5 + y * 3) as u8);
        let mut frame = src.clone();
        let rect = RectI32 {
            x: 4,
            y: 2,
            width: 20,
            height: 18,
        };
        pixelate_rect(&mut frame, rect, 8);
        let px = |f: &FrameBuf, x: usize, y: usize| {
            let o = y * f.stride + x * 3;
            [f.data[o], f.data[o + 1], f.data[o + 2]]
        };
        for y in 0..30usize {
            for x in 0..40usize {
                let inside = (4..24).contains(&x) && (2..20).contains(&y);
                if !inside {
                    assert_eq!(
                        px(&frame, x, y),
                        px(&src, x, y),
                        "outside ({x},{y}) changed"
                    );
                }
            }
        }
        // Each block is one flat color equal to the average of its source pixels.
        for (bx, by, bw, bh) in [(4, 2, 8, 8), (20, 18, 4, 2)] {
            let mut sum = [0u64; 3];
            for y in by..by + bh {
                for x in bx..bx + bw {
                    for (c, s) in sum.iter_mut().enumerate() {
                        *s += u64::from(px(&src, x, y)[c]);
                    }
                }
            }
            let avg = sum.map(|s| (s / (bw * bh) as u64) as u8);
            for y in by..by + bh {
                for x in bx..bx + bw {
                    assert_eq!(
                        px(&frame, x, y),
                        avg,
                        "block at ({bx},{by}) not flat at ({x},{y})"
                    );
                }
            }
        }
        // A rect partly outside the frame is clipped, not a panic.
        pixelate_rect(
            &mut frame,
            RectI32 {
                x: -10,
                y: 25,
                width: 100,
                height: 100,
            },
            8,
        );
    }

    #[test]
    fn ffmpeg_args_keep_the_session_rate_and_scale_only_when_asked() {
        let mut opts = VideoRenderOptions {
            out: PathBuf::from("demo.mp4"),
            lang: None,
            height: None,
            crf: 18,
            pixelate: Vec::new(),
        };
        assert!(opts.writes_video_file());
        let args = ffmpeg_args(&opts, 2560, 1440, PixelFormat::Bgr8, 20.0).unwrap();
        let joined = args.join(" ");
        assert!(joined.contains("-pix_fmt bgr24 -s 2560x1440 -r 20 -i pipe:0"));
        assert!(joined.contains("-crf 18"));
        assert!(!joined.contains("scale="));
        assert!(joined.ends_with("demo.mp4"));

        opts.height = Some(1080);
        let joined = ffmpeg_args(&opts, 2560, 1440, PixelFormat::Bgra8, 20.0)
            .unwrap()
            .join(" ");
        assert!(joined.contains("-pix_fmt bgra"));
        assert!(joined.contains("-vf scale=-2:1080:flags=lanczos"));

        opts.out = PathBuf::from("frames_out");
        assert!(!opts.writes_video_file());
    }

    #[test]
    fn parse_rect_accepts_x_y_w_h_only() {
        assert_eq!(
            parse_rect("30, 500,220,80").unwrap(),
            RectI32 {
                x: 30,
                y: 500,
                width: 220,
                height: 80
            }
        );
        assert!(parse_rect("30,500,220").is_err());
        assert!(parse_rect("30,500,0,80").is_err());
        assert!(parse_rect("a,b,c,d").is_err());
    }
}
