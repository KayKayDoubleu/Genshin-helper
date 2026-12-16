//! Networking crate: 127.0.0.1 Sync HTTP Server with lossless `/poll?since=<seq>`,
//! opt-in LAN Companion HTTP/WebSocket + QR SVG, in-process HoYoLAB dataset sync,
//! non-blocking HD/underground tile providers, and bilingual Pin Guide fetcher.
//!
//! Acyclic dependency: depends ONLY on `gh-core`.

pub mod community_guide;
pub mod community_routes;
pub mod cross_map_service;
pub mod hd_assets;
pub mod hoyolab_sync;
pub mod lan_companion;
pub mod pin_guide;
pub mod sync_server;
pub mod update_check;
pub mod wish_validator;

pub use gh_core::traits::{
    ConflictAdvisor, DatasetSyncRunner, DiagnosticService, ServerCallbacks, TileProvider,
    UndergroundOverlaySource,
};

/// gh-net unit tests must listen on loopback and never on the app's real ports. A wildcard bind
/// makes Windows Firewall ask to allow every new test build, and taking over the real port shuts
/// down a GenshinHelper the developer has open. Checked before binding, so nothing listens.
#[cfg(test)]
pub(crate) fn assert_test_listener(host: &str, port: u16, real_port: u16) {
    let loopback = host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback());
    assert!(
        loopback,
        "test server would listen on {host}:{port}: bind 127.0.0.1 so Windows Firewall does not ask \
         to allow each new test build"
    );
    assert_ne!(
        port, real_port,
        "test server would take the app's real port {port} and shut down a running GenshinHelper: \
         use port 0"
    );
}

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

#[cfg(test)]
mod test_listener_guard_tests {
    use super::assert_test_listener;

    #[test]
    fn loopback_on_a_free_port_is_allowed() {
        assert_test_listener("127.0.0.1", 0, 8765);
        assert_test_listener("::1", 40_000, 8765);
        assert_test_listener("localhost", 0, 8766);
    }

    #[test]
    #[should_panic(expected = "Windows Firewall")]
    fn wildcard_bind_is_refused() {
        assert_test_listener("0.0.0.0", 0, 8766);
    }

    #[test]
    #[should_panic(expected = "real port")]
    fn real_app_port_is_refused() {
        assert_test_listener("127.0.0.1", 8765, 8765);
    }
}
