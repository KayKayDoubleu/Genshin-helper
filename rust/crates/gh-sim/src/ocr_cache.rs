//! Content-keyed disk cache around [`gh_core::traits::OcrProvider`] (`gh-sim qa`).
//!
//! M-Map replays repeatedly invoke WinRT OCR on identical static bottom-right region crops and
//! color-masked crops whenever a registration fails and clears `LocatorRegistrar::region`.
//! Keying OCR output on `(schema, lang_tag, width, height, pixel_format, pixel_bytes)` produces
//! 100% deterministic, bit-exact results with zero WinRT calls on warm runs.

use gh_core::CoreResult;
use gh_core::atomic_io::write_json_atomic;
use gh_core::frame::{FrameView, PixelFormat};
use gh_core::sha256::Sha256;
use gh_core::traits::OcrProvider;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

pub const OCR_CACHE_DIR_NAME: &str = "gh_sim_qa_ocr_cache_v1";
pub const OCR_CACHE_FILENAME: &str = "ocr_cache.json";
const OCR_CACHE_SCHEMA_VERSION: &str = "v1";
const MAX_OCR_CACHE_ENTRIES: usize = 16_384;

pub fn default_ocr_cache_path() -> PathBuf {
    std::env::temp_dir()
        .join(OCR_CACHE_DIR_NAME)
        .join(OCR_CACHE_FILENAME)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedOcrCache {
    schema_version: String,
    entries: BTreeMap<String, String>,
}

/// Thread-safe in-memory + persistent OCR cache shared across workers in `gh-sim qa`.
pub struct OcrCacheStore {
    entries: RwLock<BTreeMap<String, String>>,
    dirty: AtomicBool,
    hits: AtomicU64,
    misses: AtomicU64,
}

impl Default for OcrCacheStore {
    fn default() -> Self {
        Self::empty()
    }
}

impl OcrCacheStore {
    pub fn empty() -> Self {
        Self {
            entries: RwLock::new(BTreeMap::new()),
            dirty: AtomicBool::new(false),
            hits: AtomicU64::new(0),
            misses: AtomicU64::new(0),
        }
    }

    pub fn load_or_empty(path: &Path) -> Arc<Self> {
        let Ok(raw) = std::fs::read_to_string(path) else {
            return Arc::new(Self::empty());
        };
        let Ok(parsed) = serde_json::from_str::<PersistedOcrCache>(&raw) else {
            return Arc::new(Self::empty());
        };
        if parsed.schema_version != OCR_CACHE_SCHEMA_VERSION {
            return Arc::new(Self::empty());
        }
        let mut entries = parsed.entries;
        if entries.len() > MAX_OCR_CACHE_ENTRIES {
            let mut trimmed = BTreeMap::new();
            for (k, v) in entries.into_iter().take(MAX_OCR_CACHE_ENTRIES) {
                trimmed.insert(k, v);
            }
            entries = trimmed;
        }
        Arc::new(Self {
            entries: RwLock::new(entries),
            dirty: AtomicBool::new(false),
            hits: AtomicU64::new(0),
            misses: AtomicU64::new(0),
        })
    }

    pub fn save_if_dirty(&self, path: &Path) {
        if !self.dirty.swap(false, Ordering::AcqRel) {
            return;
        }
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            let _ = std::fs::create_dir_all(parent);
        }
        let snapshot = {
            let guard = self.entries.read().unwrap_or_else(|e| e.into_inner());
            PersistedOcrCache {
                schema_version: OCR_CACHE_SCHEMA_VERSION.to_owned(),
                entries: guard.clone(),
            }
        };
        if let Ok(val) = serde_json::to_value(&snapshot)
            && write_json_atomic(path, &val).is_err()
        {
            self.dirty.store(true, Ordering::Release);
        }
    }

    pub fn stats(&self) -> (u64, u64) {
        (
            self.hits.load(Ordering::Relaxed),
            self.misses.load(Ordering::Relaxed),
        )
    }

    pub fn len(&self) -> usize {
        self.entries.read().unwrap_or_else(|e| e.into_inner()).len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

fn format_tag(fmt: PixelFormat) -> u8 {
    match fmt {
        PixelFormat::Bgr8 => 1,
        PixelFormat::Bgra8 => 2,
        PixelFormat::Gray8 => 3,
        PixelFormat::Rgba8 => 4,
    }
}

fn compute_ocr_frame_key(lang_tag: &str, frame: FrameView<'_>) -> Option<String> {
    let w = frame.width as usize;
    let h = frame.height as usize;
    if w == 0 || h == 0 {
        return None;
    }
    let ch = frame.format.channels();
    let row_bytes = w.checked_mul(ch)?;
    if frame.stride < row_bytes {
        return None;
    }
    let required = frame
        .stride
        .checked_mul(h - 1)?
        .checked_add(row_bytes)?;
    if frame.data.len() < required {
        return None;
    }

    let mut hasher = Sha256::new();
    hasher.update(b"gh_ocr_v1\0");
    hasher.update(lang_tag.as_bytes());
    hasher.update(b"\0");
    hasher.update(&frame.width.to_le_bytes());
    hasher.update(&frame.height.to_le_bytes());
    hasher.update(&[format_tag(frame.format)]);
    for y in 0..h {
        let start = y * frame.stride;
        hasher.update(&frame.data[start..start + row_bytes]);
    }
    Some(hasher.finalize_hex())
}

/// Content-keyed caching wrapper around any [`OcrProvider`].
pub struct CachingOcrProvider<P: OcrProvider> {
    inner: P,
    lang_tag: String,
    store: Arc<OcrCacheStore>,
}

impl<P: OcrProvider> CachingOcrProvider<P> {
    pub fn new(inner: P, lang_tag: impl Into<String>, store: Arc<OcrCacheStore>) -> Self {
        Self {
            inner,
            lang_tag: lang_tag.into(),
            store,
        }
    }
}

impl<P: OcrProvider> OcrProvider for CachingOcrProvider<P> {
    fn recognize_text(&self, frame: FrameView<'_>) -> CoreResult<String> {
        let Some(key) = compute_ocr_frame_key(&self.lang_tag, frame) else {
            return self.inner.recognize_text(frame);
        };
        if let Some(hit) = self
            .store
            .entries
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key)
            .cloned()
        {
            self.store.hits.fetch_add(1, Ordering::Relaxed);
            return Ok(hit);
        }
        self.store.misses.fetch_add(1, Ordering::Relaxed);
        let text = self.inner.recognize_text(frame)?;
        {
            let mut guard = self.store.entries.write().unwrap_or_else(|e| e.into_inner());
            if guard.len() < MAX_OCR_CACHE_ENTRIES || guard.contains_key(&key) {
                guard.insert(key, text.clone());
                self.store.dirty.store(true, Ordering::Release);
            }
        }
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gh_core::atomic_io::next_temp_nonce;
    use gh_core::frame::FrameBuf;

    struct CountingMockOcr {
        calls: Arc<AtomicU64>,
        prefix: String,
    }

    impl OcrProvider for CountingMockOcr {
        fn recognize_text(&self, frame: FrameView<'_>) -> CoreResult<String> {
            let n = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
            let first = frame.data.first().copied().unwrap_or(0);
            Ok(format!("{}:{first}:call{n}", self.prefix))
        }
    }

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(prefix: &str) -> Self {
            let p = std::env::temp_dir().join(format!(
                "{prefix}_{}_{}",
                std::process::id(),
                next_temp_nonce()
            ));
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn caching_ocr_dedups_pixels_ignores_stride_and_persists_to_disk() {
        let dir = TempDir::new("gh_sim_ocr_cache_test");
        let cache_path = dir.0.join("ocr_cache.json");
        let calls = Arc::new(AtomicU64::new(0));
        let store = OcrCacheStore::load_or_empty(&cache_path);
        let ocr = CachingOcrProvider::new(
            CountingMockOcr {
                calls: Arc::clone(&calls),
                prefix: "mock".to_owned(),
            },
            "en-US",
            Arc::clone(&store),
        );

        let mut f1 = FrameBuf::new_zeroed(4, 2, PixelFormat::Bgr8);
        for (i, b) in f1.data.iter_mut().enumerate() {
            *b = (i * 11 + 3) as u8;
        }
        let r1 = ocr.recognize_text(f1.as_view()).unwrap();
        assert_eq!(r1, "mock:3:call1");
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        // Repeat with padded stride -> still cache hit!
        let padded_stride = 16usize;
        let mut padded_data = vec![0xAAu8; padded_stride * 2];
        padded_data[0..12].copy_from_slice(&f1.data[0..12]);
        padded_data[padded_stride..padded_stride + 12].copy_from_slice(&f1.data[12..24]);
        let padded_view = FrameView {
            width: 4,
            height: 2,
            stride: padded_stride,
            format: PixelFormat::Bgr8,
            data: &padded_data,
        };
        assert_eq!(ocr.recognize_text(padded_view).unwrap(), "mock:3:call1");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(store.stats(), (1, 1));

        // Change 1 pixel -> cache miss
        let mut f2 = f1.clone();
        f2.data[0] = 77;
        assert_eq!(ocr.recognize_text(f2.as_view()).unwrap(), "mock:77:call2");
        assert_eq!(calls.load(Ordering::SeqCst), 2);

        // Different language tag -> separate cache entry even on same pixels
        let ocr_vi = CachingOcrProvider::new(
            CountingMockOcr {
                calls: Arc::clone(&calls),
                prefix: "vi".to_owned(),
            },
            "vi-VN",
            Arc::clone(&store),
        );
        assert_eq!(ocr_vi.recognize_text(f1.as_view()).unwrap(), "vi:3:call3");
        assert_eq!(calls.load(Ordering::SeqCst), 3);

        // Persist & reload into a fresh store
        store.save_if_dirty(&cache_path);
        assert!(cache_path.is_file());
        let store2 = OcrCacheStore::load_or_empty(&cache_path);
        let calls2 = Arc::new(AtomicU64::new(0));
        let ocr2 = CachingOcrProvider::new(
            CountingMockOcr {
                calls: Arc::clone(&calls2),
                prefix: "fresh".to_owned(),
            },
            "en-US",
            Arc::clone(&store2),
        );
        assert_eq!(ocr2.recognize_text(f1.as_view()).unwrap(), "mock:3:call1");
        assert_eq!(calls2.load(Ordering::SeqCst), 0);
    }
}
