//! Networking crate: 127.0.0.1 Sync HTTP Server with lossless `/poll?since=<seq>`,
//! opt-in LAN Companion HTTP/WebSocket + QR SVG, in-process HoYoLAB dataset sync,
//! non-blocking HD/underground tile providers, and bilingual Pin Guide fetcher.
//!
//! Acyclic dependency: depends ONLY on `gh-core`.

pub mod community_guide;
pub mod cross_map_service;
pub mod hd_assets;
pub mod hoyolab_sync;
pub mod lan_companion;
pub mod pin_guide;
pub mod sync_server;
pub mod update_check;

pub use gh_core::traits::{
    ConflictAdvisor, DatasetSyncRunner, DiagnosticService, ServerCallbacks, TileProvider,
    UndergroundOverlaySource,
};

/// Converts any decoded image to `GrayImage` using OpenCV's exact 15-bit BT.601 fixed-point
/// formula (`0.299R + 0.587G + 0.114B`), matching `gh_cv::image_io::ImageReadMode::Grayscale`.
///
/// NOTE: `image::DynamicImage::to_luma8()` uses BT.709, which diverges up to 23 gray levels on
/// colored map tiles and causes photometric/SIFT mismatches against live game captures.
pub(crate) fn dynamic_image_to_gray_bt601(img: image::DynamicImage) -> image::GrayImage {
    use gh_core::frame::rgb_px_to_gray;
    use image::{DynamicImage, GrayImage};

    match img {
        DynamicImage::ImageLuma8(g) => g,
        DynamicImage::ImageLumaA8(la) => {
            let (w, h) = la.dimensions();
            let gray: Vec<u8> = la.as_raw().as_chunks::<2>().0.iter().map(|px| px[0]).collect();
            GrayImage::from_raw(w, h, gray).expect("LumaA8 -> GrayImage dimensions")
        }
        DynamicImage::ImageRgb8(rgb) => {
            let (w, h) = rgb.dimensions();
            let gray: Vec<u8> = rgb
                .as_raw()
                .as_chunks::<3>()
                .0
                .iter()
                .map(|px| rgb_px_to_gray(px[0], px[1], px[2]))
                .collect();
            GrayImage::from_raw(w, h, gray).expect("Rgb8 -> GrayImage dimensions")
        }
        DynamicImage::ImageRgba8(rgba) => {
            let (w, h) = rgba.dimensions();
            let gray: Vec<u8> = rgba
                .as_raw()
                .as_chunks::<4>()
                .0
                .iter()
                .map(|px| rgb_px_to_gray(px[0], px[1], px[2]))
                .collect();
            GrayImage::from_raw(w, h, gray).expect("Rgba8 -> GrayImage dimensions")
        }
        other => {
            let rgb = other.to_rgb8();
            let (w, h) = rgb.dimensions();
            let gray: Vec<u8> = rgb
                .as_raw()
                .as_chunks::<3>()
                .0
                .iter()
                .map(|px| rgb_px_to_gray(px[0], px[1], px[2]))
                .collect();
            GrayImage::from_raw(w, h, gray).expect("converted Rgb8 -> GrayImage dimensions")
        }
    }
}
