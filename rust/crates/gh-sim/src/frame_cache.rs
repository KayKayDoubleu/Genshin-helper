//! Pure-Rust bit-exact binary video frame cache (`.ghfc`) for `gh-sim qa`.
//!
//! Caches decoded `ffmpeg` frames per `(video_fingerprint, ffmpeg_sha256, width, height)` in
//! `std::env::temp_dir().join("gh_sim_qa_frame_cache_v1")`:
//! - Minimap frames that only touch [`standard_minimap_rois`] store LZ4-compressed BGR24 crops
//!   (~855 KB raw → ~350–500 KB compressed instead of 11.06 MB at 1440p).
//! - Map-M / full-frame ticks store lossless full frames with scene-cut-aware XOR-delta + LZ4.
//! - Every payload is protected by IEEE CRC32 plus a 64-byte header and 16-byte EOF trailer so any
//!   truncated or corrupt cache entry is rejected before playback and transparently rebuilt.

use crate::qa_cache::fingerprint_video_file;
use gh_core::atomic_io::{create_dir_all_no_reparse, next_temp_nonce, replace_with_retry};
use gh_core::frame::{FrameBuf, PixelFormat, RectI32};
use gh_core::sha256::Sha256;
use gh_core::ui_layout::compute_tracker_hud_crop_union;
use gh_cv::map_state::MapScreenStateMachine;
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::thread::JoinHandle;
use std::time::Duration;

pub const FRAME_CACHE_DIR_NAME: &str = "gh_sim_qa_frame_cache_v1";
const GHFC_HEADER_MAGIC: &[u8; 8] = b"GHFCv001";
const GHFC_TRAILER_MAGIC: &[u8; 8] = b"GHFCEND1";
const GHFC_SCHEMA_VERSION: u32 = 3;
const GHFC_HEADER_LEN: u64 = 64;
const GHFC_TRAILER_LEN: i64 = 16;

const REC_KIND_FULL_FRAME: u8 = 0;
const REC_KIND_MULTI_ROI: u8 = 1;

const ENC_RAW: u8 = 0;
const ENC_LZ4: u8 = 1;
const ENC_XOR_PREV_RAW: u8 = 2;
const ENC_XOR_PREV_LZ4: u8 = 3;
const ENC_QOI_BGR: u8 = 4;

const KEYFRAME_INTERVAL: usize = 32;
const LZ4_HASH_BITS: usize = 14;
const LZ4_HASH_SIZE: usize = 1 << LZ4_HASH_BITS;
const LZ4_MIN_MATCH: usize = 4;
const LZ4_LAST_LITERALS: usize = 5;
const LZ4_MF_LIMIT: usize = 12;

/// One decoded frame yielded by [`FrameCacheReader`] — either a full client frame or the
/// standard minimap/probe crops.
pub enum CachedFrame {
    Full(FrameBuf),
    MultiRoi(Vec<(RectI32, FrameBuf)>),
}

pub fn default_frame_cache_dir() -> PathBuf {
    std::env::temp_dir().join(FRAME_CACHE_DIR_NAME)
}

pub fn frame_cache_file_path(cache_dir: &Path, key_hex: &str) -> PathBuf {
    cache_dir.join(format!("{key_hex}.ghfc"))
}

/// Computes `(key_sha256_bytes, key_hex)` keyed on sampled video metadata/bytes, ffmpeg digest,
/// and decoded frame dimensions.
pub fn frame_cache_key(
    video_path: &Path,
    ffmpeg_sha256: Option<&str>,
    width: u32,
    height: u32,
) -> Option<([u8; 32], String)> {
    let media = fingerprint_video_file(video_path)?;
    let media_json = serde_json::to_vec(&media).ok()?;
    let mut hasher = Sha256::new();
    hasher.update(b"ghfc_v1\0");
    hasher.update(&media_json);
    hasher.update(b"\0ff=");
    hasher.update(ffmpeg_sha256.unwrap_or("").as_bytes());
    hasher.update(b"\0w=");
    hasher.update(&width.to_le_bytes());
    hasher.update(b"\0h=");
    hasher.update(&height.to_le_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(hex, "{b:02x}");
    }
    Some((digest, hex))
}

#[inline]
fn rect_key(r: RectI32) -> [i32; 4] {
    [r.x, r.y, r.width, r.height]
}

fn clamp_rect(rx: i32, ry: i32, rw: i32, rh: i32, cw: i32, ch: i32) -> Option<RectI32> {
    if cw <= 0 || ch <= 0 {
        return None;
    }
    let x0 = rx.clamp(0, cw);
    let y0 = ry.clamp(0, ch);
    let x1 = rx.saturating_add(rw).clamp(x0, cw);
    let y1 = ry.saturating_add(rh).clamp(y0, ch);
    let w = x1 - x0;
    let h = y1 - y0;
    (w > 0 && h > 0).then_some(RectI32 {
        x: x0,
        y: y0,
        width: w,
        height: h,
    })
}

/// Returns the fixed non-M-Map regions accessed during closed/minimap ticks at `(cw, ch)`:
/// 1. Top-left HUD union (`compute_tracker_hud_crop_union`)
/// 2. Top-right Close-X probe (`MapScreenStateMachine::get_close_probe_rect`)
/// 3. Left zoom-slider probe + `ZoomSliderDetector::detect_slider` ROI bounding union
pub fn standard_minimap_rois(cw: i32, ch: i32) -> Vec<RectI32> {
    if cw <= 0 || ch <= 0 {
        return Vec::new();
    }
    let (uw, uh) = (cw as u32, ch as u32);
    let mut rois = Vec::with_capacity(3);

    if let Ok((hw, hh)) = compute_tracker_hud_crop_union(uw, uh)
        && let Some(r) = clamp_rect(0, 0, hw, hh, cw, ch)
    {
        rois.push(r);
    }

    let close_r = MapScreenStateMachine::get_close_probe_rect(0, 0, cw, ch);
    if let Some(r) = clamp_rect(close_r.x, close_r.y, close_r.width, close_r.height, cw, ch) {
        rois.push(r);
    }

    let slider_probe = MapScreenStateMachine::get_slider_probe_rect(0, 0, cw, ch);
    if slider_probe.width > 0
        && slider_probe.height > 0
        && let Some(r) = clamp_rect(
            slider_probe.x,
            slider_probe.y,
            slider_probe.width,
            slider_probe.height,
            cw,
            ch,
        )
    {
        rois.push(r);
    }
    rois
}

const CRC32_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut i = 0usize;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if (c & 1) != 0 {
                0xedb8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
            k += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
};

pub fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &b in data {
        crc = CRC32_TABLE[((crc ^ u32::from(b)) & 0xff) as usize] ^ (crc >> 8);
    }
    !crc
}

#[inline(always)]
fn lz4_hash4(src: &[u8], pos: usize) -> usize {
    let v = u32::from_le_bytes([src[pos], src[pos + 1], src[pos + 2], src[pos + 3]]);
    ((v.wrapping_mul(2_654_435_761u32)) >> (32 - LZ4_HASH_BITS)) as usize
}

#[inline]
fn emit_lz4_len(dst: &mut Vec<u8>, mut extra: usize) {
    while extra >= 255 {
        dst.push(255);
        extra -= 255;
    }
    dst.push(extra as u8);
}

fn lz4_compress_inner(
    src: &[u8],
    dst: &mut Vec<u8>,
    table: &mut [u32; LZ4_HASH_SIZE],
    max_len: Option<usize>,
) -> bool {
    dst.clear();
    if src.is_empty() {
        return true;
    }
    let exceeds = |len: usize| max_len.is_some_and(|cap| len >= cap);
    if src.len() <= LZ4_MF_LIMIT {
        let lit_len = src.len();
        let token = (lit_len.min(15) as u8) << 4;
        dst.push(token);
        if lit_len >= 15 {
            emit_lz4_len(dst, lit_len - 15);
        }
        dst.extend_from_slice(src);
        return !exceeds(dst.len());
    }

    table.fill(0);
    let mf_limit = src.len() - LZ4_MF_LIMIT;
    let match_limit = src.len() - LZ4_LAST_LITERALS;

    let mut anchor = 0usize;
    let mut ip = 1usize;
    table[lz4_hash4(src, 0)] = 1;

    while ip <= mf_limit {
        let mut step = 1usize;
        let mut search_miss = 64usize;
        let mut found_ref: Option<usize> = None;

        while ip <= mf_limit {
            let h = lz4_hash4(src, ip);
            let prev = table[h];
            table[h] = (ip + 1) as u32;
            if prev > 0 {
                let ref_idx = (prev - 1) as usize;
                let offset = ip - ref_idx;
                if offset > 0
                    && offset <= 65_535
                    && src[ref_idx..ref_idx + 4] == src[ip..ip + 4]
                {
                    found_ref = Some(ref_idx);
                    break;
                }
            }
            let next_ip = ip + step;
            search_miss += 1;
            step = (search_miss >> 6).clamp(1, 16);
            ip = next_ip;
        }

        let Some(ref_idx) = found_ref else {
            break;
        };

        let mut match_len = LZ4_MIN_MATCH;
        while ip + match_len < match_limit && src[ref_idx + match_len] == src[ip + match_len] {
            match_len += 1;
        }

        let lit_len = ip - anchor;
        let ml_base = match_len - LZ4_MIN_MATCH;
        let token = ((lit_len.min(15) as u8) << 4) | (ml_base.min(15) as u8);
        dst.push(token);
        if lit_len >= 15 {
            emit_lz4_len(dst, lit_len - 15);
        }
        dst.extend_from_slice(&src[anchor..ip]);
        let offset = (ip - ref_idx) as u16;
        dst.extend_from_slice(&offset.to_le_bytes());
        if ml_base >= 15 {
            emit_lz4_len(dst, ml_base - 15);
        }
        if exceeds(dst.len()) {
            return false;
        }

        ip += match_len;
        anchor = ip;
        if ip <= mf_limit && ip >= 2 {
            table[lz4_hash4(src, ip - 2)] = (ip - 1) as u32;
        }
    }

    let lit_len = src.len() - anchor;
    let token = (lit_len.min(15) as u8) << 4;
    dst.push(token);
    if lit_len >= 15 {
        emit_lz4_len(dst, lit_len - 15);
    }
    dst.extend_from_slice(&src[anchor..]);
    !exceeds(dst.len())
}

pub fn lz4_compress_block(src: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(src.len() / 2 + 32);
    let mut table = vec![0u32; LZ4_HASH_SIZE];
    let table_arr: &mut [u32; LZ4_HASH_SIZE] = (&mut table[..]).try_into().expect("hash len");
    let _ = lz4_compress_inner(src, &mut out, table_arr, None);
    out
}

pub fn lz4_decompress_block(src: &[u8], dst: &mut [u8]) -> Result<(), String> {
    let mut s_pos = 0usize;
    let mut d_pos = 0usize;

    while s_pos < src.len() {
        let token = src[s_pos];
        s_pos += 1;

        let mut lit_len = (token >> 4) as usize;
        if lit_len == 15 {
            loop {
                let b = *src
                    .get(s_pos)
                    .ok_or_else(|| "lz4 truncated literal length".to_owned())?;
                s_pos += 1;
                lit_len = lit_len
                    .checked_add(b as usize)
                    .ok_or_else(|| "lz4 literal length overflow".to_owned())?;
                if b != 255 {
                    break;
                }
            }
        }
        if s_pos.checked_add(lit_len).is_none_or(|e| e > src.len()) {
            return Err("lz4 literal extends past end of compressed input".to_owned());
        }
        if d_pos.checked_add(lit_len).is_none_or(|e| e > dst.len()) {
            return Err("lz4 literal exceeds destination buffer".to_owned());
        }
        dst[d_pos..d_pos + lit_len].copy_from_slice(&src[s_pos..s_pos + lit_len]);
        s_pos += lit_len;
        d_pos += lit_len;

        if s_pos >= src.len() {
            break;
        }
        if s_pos + 2 > src.len() {
            return Err("lz4 truncated match offset".to_owned());
        }
        let offset = u16::from_le_bytes([src[s_pos], src[s_pos + 1]]) as usize;
        s_pos += 2;
        if offset == 0 || offset > d_pos {
            return Err(format!("lz4 invalid match offset {offset} at d_pos={d_pos}"));
        }

        let mut match_len = ((token & 0x0F) as usize) + LZ4_MIN_MATCH;
        if (token & 0x0F) == 15 {
            loop {
                let b = *src
                    .get(s_pos)
                    .ok_or_else(|| "lz4 truncated match length".to_owned())?;
                s_pos += 1;
                match_len = match_len
                    .checked_add(b as usize)
                    .ok_or_else(|| "lz4 match length overflow".to_owned())?;
                if b != 255 {
                    break;
                }
            }
        }
        if d_pos.checked_add(match_len).is_none_or(|e| e > dst.len()) {
            return Err("lz4 match exceeds destination buffer".to_owned());
        }

        if offset == 1 {
            let fill_val = dst[d_pos - 1];
            dst[d_pos..d_pos + match_len].fill(fill_val);
            d_pos += match_len;
        } else if offset >= match_len {
            let msrc = d_pos - offset;
            dst.copy_within(msrc..msrc + match_len, d_pos);
            d_pos += match_len;
        } else {
            let msrc = d_pos - offset;
            let mut cur = offset;
            let mut rem = match_len;
            while rem > 0 {
                let take = rem.min(cur);
                dst.copy_within(msrc..msrc + take, d_pos);
                d_pos += take;
                rem -= take;
                cur += take;
            }
        }
    }

    if d_pos != dst.len() {
        return Err(format!(
            "lz4 decompressed length mismatch: got {d_pos}, expected {}",
            dst.len()
        ));
    }
    Ok(())
}

#[inline(always)]
fn qoi_hash_bgr(px: [u8; 3]) -> usize {
    (px[0] as usize * 7 + px[1] as usize * 5 + px[2] as usize * 3 + 255 * 11) & 63
}

/// Compresses tightly packed 3-byte BGR pixel buffers using a lossless QOI stream.
/// Returns `false` if `src.len() % 3 != 0` or `max_len` is reached.
pub fn qoi_encode_bgr(src: &[u8], dst: &mut Vec<u8>, max_len: Option<usize>) -> bool {
    dst.clear();
    if !src.len().is_multiple_of(3) {
        return false;
    }
    if src.is_empty() {
        return max_len.is_none_or(|cap| 0 < cap);
    }
    let exceeds = |len: usize| max_len.is_some_and(|cap| len >= cap);
    let mut index = [[0u8; 3]; 64];
    let mut prev = [0u8; 3];
    let mut run = 0u8;

    for &px in src.as_chunks::<3>().0 {
        if px == prev {
            run += 1;
            if run == 62 {
                dst.push(0xC0 | (run - 1));
                run = 0;
                if exceeds(dst.len()) {
                    return false;
                }
            }
            continue;
        }
        if run > 0 {
            dst.push(0xC0 | (run - 1));
            run = 0;
        }
        let idx = qoi_hash_bgr(px);
        if index[idx] == px {
            dst.push(idx as u8);
        } else {
            index[idx] = px;
            let db = (px[0].wrapping_sub(prev[0])) as i8;
            let dg = (px[1].wrapping_sub(prev[1])) as i8;
            let dr = (px[2].wrapping_sub(prev[2])) as i8;
            if (-2..=1).contains(&db) && (-2..=1).contains(&dg) && (-2..=1).contains(&dr) {
                dst.push(
                    0x40 | (((db + 2) as u8) << 4)
                        | (((dg + 2) as u8) << 2)
                        | ((dr + 2) as u8),
                );
            } else {
                let db_dg = db.wrapping_sub(dg);
                let dr_dg = dr.wrapping_sub(dg);
                if (-32..=31).contains(&dg)
                    && (-8..=7).contains(&db_dg)
                    && (-8..=7).contains(&dr_dg)
                {
                    dst.push(0x80 | ((dg + 32) as u8));
                    dst.push((((db_dg + 8) as u8) << 4) | ((dr_dg + 8) as u8));
                } else {
                    dst.push(0xFE);
                    dst.extend_from_slice(&px);
                }
            }
        }
        prev = px;
        if exceeds(dst.len()) {
            return false;
        }
    }
    if run > 0 {
        dst.push(0xC0 | (run - 1));
    }
    !exceeds(dst.len())
}

/// Decodes a [`qoi_encode_bgr`] stream into `dst` (tightly packed 3-byte BGR).
pub fn qoi_decode_bgr(src: &[u8], dst: &mut [u8]) -> Result<(), String> {
    if !dst.len().is_multiple_of(3) {
        return Err(format!("qoi_bgr dst len {} not divisible by 3", dst.len()));
    }
    let mut index = [[0u8; 3]; 64];
    let mut prev = [0u8; 3];
    let mut sp = 0usize;
    let mut dp = 0usize;

    while dp < dst.len() {
        let b1 = *src
            .get(sp)
            .ok_or_else(|| "qoi_bgr truncated input".to_owned())?;
        sp += 1;
        if (0xC0..=0xFD).contains(&b1) {
            let run = ((b1 & 0x3F) as usize) + 1;
            let bytes = run * 3;
            if dp + bytes > dst.len() {
                return Err("qoi_bgr run exceeds destination buffer".to_owned());
            }
            for chunk in dst[dp..dp + bytes].as_chunks_mut::<3>().0 {
                *chunk = prev;
            }
            dp += bytes;
            continue;
        }
        let px = if b1 == 0xFE {
            if sp + 3 > src.len() {
                return Err("qoi_bgr truncated RGB literal".to_owned());
            }
            let out = [src[sp], src[sp + 1], src[sp + 2]];
            sp += 3;
            out
        } else if b1 == 0xFF {
            return Err("qoi_bgr unexpected 0xFF tag".to_owned());
        } else {
            match b1 >> 6 {
                0 => index[(b1 & 0x3F) as usize],
                1 => {
                    let db = ((b1 >> 4) & 0x03) as i8 - 2;
                    let dg = ((b1 >> 2) & 0x03) as i8 - 2;
                    let dr = (b1 & 0x03) as i8 - 2;
                    [
                        prev[0].wrapping_add(db as u8),
                        prev[1].wrapping_add(dg as u8),
                        prev[2].wrapping_add(dr as u8),
                    ]
                }
                2 => {
                    let b2 = *src
                        .get(sp)
                        .ok_or_else(|| "qoi_bgr truncated LUMA byte".to_owned())?;
                    sp += 1;
                    let dg = (b1 & 0x3F) as i8 - 32;
                    let db_dg = ((b2 >> 4) & 0x0F) as i8 - 8;
                    let dr_dg = (b2 & 0x0F) as i8 - 8;
                    let db = dg.wrapping_add(db_dg);
                    let dr = dg.wrapping_add(dr_dg);
                    [
                        prev[0].wrapping_add(db as u8),
                        prev[1].wrapping_add(dg as u8),
                        prev[2].wrapping_add(dr as u8),
                    ]
                }
                _ => return Err(format!("qoi_bgr invalid tag {b1:#x}")),
            }
        };
        index[qoi_hash_bgr(px)] = px;
        prev = px;
        dst[dp..dp + 3].copy_from_slice(&px);
        dp += 3;
    }

    if sp != src.len() || dp != dst.len() {
        return Err(format!(
            "qoi_bgr stream length mismatch: sp={sp}/{}, dp={dp}/{}",
            src.len(),
            dst.len()
        ));
    }
    Ok(())
}

struct GhfcHeader {
    width: u32,
    height: u32,
    frame_count: u32,
    key_sha256: [u8; 32],
}

fn validate_ghfc_file(
    file: &mut File,
    expected_key: &[u8; 32],
    width: u32,
    height: u32,
    min_frames: usize,
) -> Option<GhfcHeader> {
    let len = file.metadata().ok()?.len();
    if len < GHFC_HEADER_LEN + GHFC_TRAILER_LEN as u64 {
        return None;
    }
    let mut hdr = [0u8; GHFC_HEADER_LEN as usize];
    file.seek(SeekFrom::Start(0)).ok()?;
    file.read_exact(&mut hdr).ok()?;
    if &hdr[0..8] != GHFC_HEADER_MAGIC {
        return None;
    }
    let schema = u32::from_le_bytes(hdr[8..12].try_into().ok()?);
    let f_w = u32::from_le_bytes(hdr[12..16].try_into().ok()?);
    let f_h = u32::from_le_bytes(hdr[16..20].try_into().ok()?);
    let frame_count = u32::from_le_bytes(hdr[20..24].try_into().ok()?);
    let mut key_sha256 = [0u8; 32];
    key_sha256.copy_from_slice(&hdr[32..64]);

    if schema != GHFC_SCHEMA_VERSION
        || f_w != width
        || f_h != height
        || &key_sha256 != expected_key
        || (frame_count as usize) < min_frames
    {
        return None;
    }

    let mut tr = [0u8; GHFC_TRAILER_LEN as usize];
    file.seek(SeekFrom::End(-GHFC_TRAILER_LEN)).ok()?;
    file.read_exact(&mut tr).ok()?;
    if &tr[0..8] != GHFC_TRAILER_MAGIC {
        return None;
    }
    let total_written = u32::from_le_bytes(tr[8..12].try_into().ok()?);
    if total_written != frame_count {
        return None;
    }

    file.seek(SeekFrom::Start(GHFC_HEADER_LEN)).ok()?;
    Some(GhfcHeader {
        width: f_w,
        height: f_h,
        frame_count,
        key_sha256,
    })
}

fn read_u8<R: Read>(r: &mut R) -> Result<u8, String> {
    let mut b = [0u8; 1];
    r.read_exact(&mut b).map_err(|e| format!("ghfc read u8: {e}"))?;
    Ok(b[0])
}

fn read_u32<R: Read>(r: &mut R) -> Result<u32, String> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)
        .map_err(|e| format!("ghfc read u32: {e}"))?;
    Ok(u32::from_le_bytes(b))
}

fn read_i32<R: Read>(r: &mut R) -> Result<i32, String> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)
        .map_err(|e| format!("ghfc read i32: {e}"))?;
    Ok(i32::from_le_bytes(b))
}

/// Asynchronous prefetching reader over a validated `.ghfc` cache file.
pub struct FrameCacheReader {
    frame_rx: Option<Receiver<Result<Option<CachedFrame>, String>>>,
    recycle_tx: Option<SyncSender<CachedFrame>>,
    reader_thread: Option<JoinHandle<()>>,
}

impl FrameCacheReader {
    pub fn has_valid_cache(
        cache_dir: &Path,
        key_sha256: &[u8; 32],
        key_hex: &str,
        width: u32,
        height: u32,
        min_frames: usize,
    ) -> bool {
        let path = frame_cache_file_path(cache_dir, key_hex);
        let Ok(mut file) = File::open(&path) else {
            return false;
        };
        validate_ghfc_file(&mut file, key_sha256, width, height, min_frames).is_some()
    }

    pub fn open(
        cache_dir: &Path,
        key_sha256: [u8; 32],
        key_hex: &str,
        width: u32,
        height: u32,
        min_frames: usize,
    ) -> Option<Self> {
        let path = frame_cache_file_path(cache_dir, key_hex);
        let mut file = File::open(&path).ok()?;
        let hdr = validate_ghfc_file(&mut file, &key_sha256, width, height, min_frames)?;
        let total_frames = hdr.frame_count;
        let full_w = hdr.width;
        let full_h = hdr.height;
        let _ = hdr.key_sha256;

        let (frame_tx, frame_rx) = sync_channel::<Result<Option<CachedFrame>, String>>(3);
        let (recycle_tx, recycle_rx) = sync_channel::<CachedFrame>(4);

        let reader_thread = std::thread::Builder::new()
            .name("gh-sim-ghfc-read".to_owned())
            .spawn(move || {
                let mut reader = BufReader::with_capacity(256 * 1024, file);
                let full_byte_len = (full_w as usize) * (full_h as usize) * 3;
                let mut prev_full: Vec<u8> = Vec::new();
                let mut payload_buf: Vec<u8> = Vec::new();
                let mut delta_buf: Vec<u8> = Vec::new();
                let mut full_pool: Vec<FrameBuf> = Vec::new();
                let mut roi_pool: Vec<Vec<(RectI32, FrameBuf)>> = Vec::new();
                let mut prev_rois: HashMap<[i32; 4], Vec<u8>> = HashMap::new();

                for frame_idx in 0..total_frames {
                    while let Ok(item) = recycle_rx.try_recv() {
                        match item {
                            CachedFrame::Full(fb) => {
                                if full_pool.len() < 4 {
                                    full_pool.push(fb);
                                }
                            }
                            CachedFrame::MultiRoi(v) => {
                                if roi_pool.len() < 4 {
                                    roi_pool.push(v);
                                }
                            }
                        }
                    }
                    let kind = match read_u8(&mut reader) {
                        Ok(k) => k,
                        Err(e) => {
                            let _ = frame_tx.send(Err(format!("frame {frame_idx}: {e}")));
                            return;
                        }
                    };
                    let decoded: Result<CachedFrame, String> = match kind {
                        REC_KIND_FULL_FRAME => (|| {
                            let enc = read_u8(&mut reader)?;
                            let plen = read_u32(&mut reader)? as usize;
                            let expected_crc = read_u32(&mut reader)?;
                            if plen > full_byte_len + 65_536 {
                                return Err(format!("ghfc payload too large: {plen}"));
                            }
                            payload_buf.resize(plen, 0);
                            reader
                                .read_exact(&mut payload_buf)
                                .map_err(|e| format!("ghfc read full payload: {e}"))?;
                            if crc32_ieee(&payload_buf) != expected_crc {
                                return Err(format!("ghfc full-frame CRC mismatch at {frame_idx}"));
                            }

                            let mut frame = full_pool.pop().unwrap_or_else(|| {
                                FrameBuf::new_zeroed(full_w, full_h, PixelFormat::Bgr8)
                            });
                            if frame.data.len() != full_byte_len {
                                frame = FrameBuf::new_zeroed(full_w, full_h, PixelFormat::Bgr8);
                            }

                            match enc {
                                ENC_RAW => {
                                    if plen != full_byte_len {
                                        return Err(format!("ghfc raw len mismatch: {plen}"));
                                    }
                                    frame.data.copy_from_slice(&payload_buf);
                                }
                                ENC_LZ4 => {
                                    lz4_decompress_block(&payload_buf, &mut frame.data)?;
                                }
                                ENC_QOI_BGR => {
                                    qoi_decode_bgr(&payload_buf, &mut frame.data)?;
                                }
                                ENC_XOR_PREV_RAW | ENC_XOR_PREV_LZ4 => {
                                    if prev_full.len() != full_byte_len {
                                        return Err(format!(
                                            "ghfc delta frame {frame_idx} without keyframe"
                                        ));
                                    }
                                    if enc == ENC_XOR_PREV_RAW {
                                        if plen != full_byte_len {
                                            return Err(format!("ghfc xor raw len mismatch: {plen}"));
                                        }
                                        for ((dst, &p), &d) in frame
                                            .data
                                            .iter_mut()
                                            .zip(prev_full.iter())
                                            .zip(payload_buf.iter())
                                        {
                                            *dst = p ^ d;
                                        }
                                    } else {
                                        delta_buf.resize(full_byte_len, 0);
                                        lz4_decompress_block(&payload_buf, &mut delta_buf)?;
                                        for ((dst, &p), &d) in frame
                                            .data
                                            .iter_mut()
                                            .zip(prev_full.iter())
                                            .zip(delta_buf.iter())
                                        {
                                            *dst = p ^ d;
                                        }
                                    }
                                }
                                other => {
                                    return Err(format!("ghfc unsupported full enc {other}"));
                                }
                            }
                            if prev_full.len() != full_byte_len {
                                prev_full.resize(full_byte_len, 0);
                            }
                            prev_full.copy_from_slice(&frame.data);
                            Ok(CachedFrame::Full(frame))
                        })(),
                        REC_KIND_MULTI_ROI => (|| {
                            let roi_count = read_u8(&mut reader)? as usize;
                            let mut recycled = roi_pool.pop().unwrap_or_default();
                            let mut out = Vec::with_capacity(roi_count);
                            for i in 0..roi_count {
                                let rx = read_i32(&mut reader)?;
                                let ry = read_i32(&mut reader)?;
                                let rw = read_u32(&mut reader)?;
                                let rh = read_u32(&mut reader)?;
                                let enc = read_u8(&mut reader)?;
                                let plen = read_u32(&mut reader)? as usize;
                                let expected_crc = read_u32(&mut reader)?;
                                let raw_len = (rw as usize)
                                    .checked_mul(rh as usize)
                                    .and_then(|v| v.checked_mul(3))
                                    .ok_or_else(|| "ghfc roi size overflow".to_owned())?;
                                if plen > raw_len + 4096 {
                                    return Err(format!("ghfc roi payload too large: {plen}"));
                                }
                                payload_buf.resize(plen, 0);
                                reader
                                    .read_exact(&mut payload_buf)
                                    .map_err(|e| format!("ghfc read roi payload: {e}"))?;
                                if crc32_ieee(&payload_buf) != expected_crc {
                                    return Err(format!(
                                        "ghfc roi CRC mismatch at frame {frame_idx} roi {i}"
                                    ));
                                }

                                let mut rbuf = if let Some(pos) = recycled.iter().position(|(_, cand)| {
                                    cand.width == rw
                                        && cand.height == rh
                                        && cand.format == PixelFormat::Bgr8
                                }) {
                                    recycled.swap_remove(pos).1
                                } else {
                                    FrameBuf::new_zeroed(rw, rh, PixelFormat::Bgr8)
                                };
                                let rect = RectI32 {
                                    x: rx,
                                    y: ry,
                                    width: rw as i32,
                                    height: rh as i32,
                                };
                                match enc {
                                    ENC_RAW => {
                                        if plen != raw_len {
                                            return Err(format!(
                                                "ghfc roi raw len mismatch: {plen}"
                                            ));
                                        }
                                        rbuf.data.copy_from_slice(&payload_buf);
                                    }
                                    ENC_LZ4 => {
                                        lz4_decompress_block(&payload_buf, &mut rbuf.data)?;
                                    }
                                    ENC_QOI_BGR => {
                                        qoi_decode_bgr(&payload_buf, &mut rbuf.data)?;
                                    }
                                    ENC_XOR_PREV_RAW | ENC_XOR_PREV_LZ4 => {
                                        let rkey = rect_key(rect);
                                        let Some(prev_bytes) = prev_rois.get(&rkey) else {
                                            return Err(format!(
                                                "ghfc roi delta frame {frame_idx} roi {i} without keyframe"
                                            ));
                                        };
                                        if prev_bytes.len() != raw_len {
                                            return Err(format!(
                                                "ghfc roi delta len mismatch at frame {frame_idx} roi {i}"
                                            ));
                                        }
                                        if enc == ENC_XOR_PREV_RAW {
                                            if plen != raw_len {
                                                return Err(format!(
                                                    "ghfc roi xor raw len mismatch: {plen}"
                                                ));
                                            }
                                            for ((dst, &p), &d) in rbuf
                                                .data
                                                .iter_mut()
                                                .zip(prev_bytes.iter())
                                                .zip(payload_buf.iter())
                                            {
                                                *dst = p ^ d;
                                            }
                                        } else {
                                            delta_buf.resize(raw_len, 0);
                                            lz4_decompress_block(&payload_buf, &mut delta_buf)?;
                                            for ((dst, &p), &d) in rbuf
                                                .data
                                                .iter_mut()
                                                .zip(prev_bytes.iter())
                                                .zip(delta_buf.iter())
                                            {
                                                *dst = p ^ d;
                                            }
                                        }
                                    }
                                    other => {
                                        return Err(format!("ghfc unsupported roi enc {other}"));
                                    }
                                }
                                let entry = prev_rois.entry(rect_key(rect)).or_default();
                                entry.resize(raw_len, 0);
                                entry.copy_from_slice(&rbuf.data);
                                out.push((rect, rbuf));
                            }
                            Ok(CachedFrame::MultiRoi(out))
                        })(),
                        other => Err(format!("ghfc unknown record kind {other} at {frame_idx}")),
                    };

                    let is_err = decoded.is_err();
                    if frame_tx.send(decoded.map(Some)).is_err() || is_err {
                        return;
                    }
                }
                let _ = frame_tx.send(Ok(None));
            })
            .ok()?;

        Some(Self {
            frame_rx: Some(frame_rx),
            recycle_tx: Some(recycle_tx),
            reader_thread: Some(reader_thread),
        })
    }

    pub fn read_next_frame(&mut self) -> Result<Option<CachedFrame>, String> {
        let Some(ref rx) = self.frame_rx else {
            return Ok(None);
        };
        match rx.recv() {
            Ok(res) => res,
            Err(_) => Ok(None),
        }
    }

    pub fn recycle_frame(&self, frame: CachedFrame) {
        if let Some(ref tx) = self.recycle_tx {
            let _ = tx.try_send(frame);
        }
    }
}

impl Drop for FrameCacheReader {
    fn drop(&mut self) {
        self.recycle_tx.take();
        self.frame_rx.take();
        if let Some(h) = self.reader_thread.take() {
            let _ = h.join();
        }
    }
}

/// Checks ~512 strided sample bytes to detect scene cuts before computing XOR-LZ4.
fn is_scene_cut_sample(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() || a.is_empty() {
        return true;
    }
    let step = (a.len() / 512).max(1);
    let mut similar = 0usize;
    let mut total = 0usize;
    let mut i = 0usize;
    while i < a.len() {
        if a[i].abs_diff(b[i]) <= 2 {
            similar += 1;
        }
        total += 1;
        i += step;
    }
    similar.saturating_mul(2) < total
}

fn slice_bgr_roi(src: &FrameBuf, r: RectI32, out: &mut Vec<u8>) -> Option<()> {
    if src.format != PixelFormat::Bgr8 || r.width <= 0 || r.height <= 0 {
        return None;
    }
    let rx = usize::try_from(r.x).ok()?;
    let ry = usize::try_from(r.y).ok()?;
    let rw = usize::try_from(r.width).ok()?;
    let rh = usize::try_from(r.height).ok()?;
    if rx + rw > src.width as usize || ry + rh > src.height as usize {
        return None;
    }
    let row_bytes = rw * 3;
    out.clear();
    out.reserve(rh * row_bytes);
    for y in 0..rh {
        let off = (ry + y) * src.stride + rx * 3;
        out.extend_from_slice(&src.data[off..off + row_bytes]);
    }
    Some(())
}

/// Asynchronous background writer building a `.ghfc` cache file and committing it atomically
/// only when [`FrameCacheWriter::finish`] completes with exact `expected_frames`.
pub struct FrameCacheWriter {
    frame_tx: Option<SyncSender<(FrameBuf, bool, u32)>>,
    worker: Option<JoinHandle<Result<(PathBuf, u32), String>>>,
    final_path: PathBuf,
    overwrite: bool,
    tmp_path: PathBuf,
    key_sha256: [u8; 32],
    width: u32,
    height: u32,
}

impl FrameCacheWriter {
    #[allow(clippy::too_many_arguments)]
    pub fn spawn(
        cache_dir: PathBuf,
        key_sha256: [u8; 32],
        key_hex: &str,
        width: u32,
        height: u32,
        rois: Vec<RectI32>,
        overwrite: bool,
        recycle_tx: Option<SyncSender<FrameBuf>>,
    ) -> Result<Self, String> {
        create_dir_all_no_reparse(&cache_dir)
            .map_err(|e| format!("failed to prepare frame cache dir {}: {e}", cache_dir.display()))?;
        let final_path = frame_cache_file_path(&cache_dir, key_hex);
        let tmp_name = format!(
            "{key_hex}.{}.{}.tmp",
            std::process::id(),
            next_temp_nonce()
        );
        let tmp_path = cache_dir.join(tmp_name);
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)
            .map_err(|e| format!("failed to create temp frame cache {}: {e}", tmp_path.display()))?;

        let (frame_tx, frame_rx) = sync_channel::<(FrameBuf, bool, u32)>(4);
        let worker_tmp = tmp_path.clone();

        let worker = std::thread::Builder::new()
            .name("gh-sim-ghfc-write".to_owned())
            .spawn(move || {
                let result = (|| -> Result<u32, String> {
                    let mut w = BufWriter::with_capacity(256 * 1024, file);
                    w.write_all(GHFC_HEADER_MAGIC).map_err(|e| e.to_string())?;
                    w.write_all(&GHFC_SCHEMA_VERSION.to_le_bytes())
                        .map_err(|e| e.to_string())?;
                    w.write_all(&width.to_le_bytes())
                        .map_err(|e| e.to_string())?;
                    w.write_all(&height.to_le_bytes())
                        .map_err(|e| e.to_string())?;
                    w.write_all(&0u32.to_le_bytes()).map_err(|e| e.to_string())?;
                    w.write_all(&0u32.to_le_bytes()).map_err(|e| e.to_string())?;
                    w.write_all(&0u32.to_le_bytes()).map_err(|e| e.to_string())?;
                    w.write_all(&key_sha256).map_err(|e| e.to_string())?;

                    let mut frames_written = 0u32;
                    let mut full_since_kf = 0usize;
                    let mut prev_full: Vec<u8> = Vec::new();
                    let mut xor_buf: Vec<u8> = Vec::new();
                    let mut lz4_buf: Vec<u8> = Vec::new();
                    let mut alt_lz4_buf: Vec<u8> = Vec::new();
                    let mut roi_raw: Vec<u8> = Vec::new();
                    let mut prev_rois: HashMap<[i32; 4], (Vec<u8>, usize)> = HashMap::new();
                    let mut lz4_table = vec![0u32; LZ4_HASH_SIZE];
                    let table_arr: &mut [u32; LZ4_HASH_SIZE] =
                        (&mut lz4_table[..]).try_into().expect("hash len");

                    while let Ok((frame, needed_full, used_roi_mask)) = frame_rx.recv() {
                        let write_as_full = needed_full || rois.is_empty() || rois.len() > 255;
                        if write_as_full {
                            w.write_all(&[REC_KIND_FULL_FRAME])
                                .map_err(|e| e.to_string())?;
                            let raw = &frame.data;
                            let is_kf = prev_full.len() != raw.len()
                                || full_since_kf >= KEYFRAME_INTERVAL
                                || is_scene_cut_sample(&prev_full, raw);

                            if is_kf {
                                let (enc, payload): (u8, &[u8]) = if qoi_encode_bgr(
                                    raw,
                                    &mut alt_lz4_buf,
                                    Some(raw.len()),
                                ) {
                                    (ENC_QOI_BGR, &alt_lz4_buf)
                                } else {
                                    (ENC_RAW, raw)
                                };
                                let crc = crc32_ieee(payload);
                                w.write_all(&[enc]).map_err(|e| e.to_string())?;
                                w.write_all(&(payload.len() as u32).to_le_bytes())
                                    .map_err(|e| e.to_string())?;
                                w.write_all(&crc.to_le_bytes())
                                    .map_err(|e| e.to_string())?;
                                w.write_all(payload).map_err(|e| e.to_string())?;
                                full_since_kf = 0;
                            } else {
                                xor_buf.resize(raw.len(), 0);
                                for ((x, &r), &p) in xor_buf
                                    .iter_mut()
                                    .zip(raw.iter())
                                    .zip(prev_full.iter())
                                {
                                    *x = r ^ p;
                                }
                                let xor_ok = lz4_compress_inner(
                                    &xor_buf,
                                    &mut lz4_buf,
                                    table_arr,
                                    Some(raw.len()),
                                );
                                let mut use_qoi = false;
                                if !xor_ok || lz4_buf.len().saturating_mul(2) > raw.len() {
                                    let qoi_ok = qoi_encode_bgr(
                                        raw,
                                        &mut alt_lz4_buf,
                                        Some(raw.len()),
                                    );
                                    if qoi_ok && (!xor_ok || alt_lz4_buf.len() < lz4_buf.len()) {
                                        use_qoi = true;
                                    }
                                }
                                let (enc, payload, reset_kf): (u8, &[u8], bool) = if use_qoi {
                                    (ENC_QOI_BGR, &alt_lz4_buf, true)
                                } else if xor_ok {
                                    (ENC_XOR_PREV_LZ4, &lz4_buf, false)
                                } else {
                                    (ENC_RAW, raw, true)
                                };
                                let crc = crc32_ieee(payload);
                                w.write_all(&[enc]).map_err(|e| e.to_string())?;
                                w.write_all(&(payload.len() as u32).to_le_bytes())
                                    .map_err(|e| e.to_string())?;
                                w.write_all(&crc.to_le_bytes())
                                    .map_err(|e| e.to_string())?;
                                w.write_all(payload).map_err(|e| e.to_string())?;
                                if reset_kf {
                                    full_since_kf = 0;
                                } else {
                                    full_since_kf += 1;
                                }
                            }
                            if prev_full.len() != raw.len() {
                                prev_full.resize(raw.len(), 0);
                            }
                            prev_full.copy_from_slice(raw);
                        } else {
                            let active_rois: Vec<RectI32> = rois
                                .iter()
                                .enumerate()
                                .filter(|(idx, r)| {
                                    *idx < 32
                                        && (used_roi_mask & (1u32 << *idx)) != 0
                                        && r.x >= 0
                                        && r.y >= 0
                                        && r.width > 0
                                        && r.height > 0
                                        && (r.x + r.width) as u32 <= frame.width
                                        && (r.y + r.height) as u32 <= frame.height
                                })
                                .map(|(_, &r)| r)
                                .collect();
                            w.write_all(&[REC_KIND_MULTI_ROI])
                                .map_err(|e| e.to_string())?;
                            w.write_all(&[active_rois.len() as u8])
                                .map_err(|e| e.to_string())?;
                            for r in active_rois {
                                slice_bgr_roi(&frame, r, &mut roi_raw)
                                    .ok_or_else(|| "failed to slice BGR ROI for ghfc".to_owned())?;
                                let rkey = rect_key(r);
                                let try_xor = prev_rois.get(&rkey).is_some_and(|(prev, since_kf)| {
                                    *since_kf < KEYFRAME_INTERVAL
                                        && prev.len() == roi_raw.len()
                                        && !is_scene_cut_sample(prev, &roi_raw)
                                });
                                let (enc, payload, next_since_kf): (u8, &[u8], usize) = if try_xor {
                                    let (prev, since_kf) = prev_rois.get(&rkey).expect("checked");
                                    xor_buf.resize(roi_raw.len(), 0);
                                    for ((x, &cur), &pr) in
                                        xor_buf.iter_mut().zip(roi_raw.iter()).zip(prev.iter())
                                    {
                                        *x = cur ^ pr;
                                    }
                                    let xor_ok = lz4_compress_inner(
                                        &xor_buf,
                                        &mut lz4_buf,
                                        table_arr,
                                        Some(roi_raw.len()),
                                    );
                                    let mut use_qoi = false;
                                    if !xor_ok || lz4_buf.len().saturating_mul(2) > roi_raw.len() {
                                        let qoi_ok = qoi_encode_bgr(
                                            &roi_raw,
                                            &mut alt_lz4_buf,
                                            Some(roi_raw.len()),
                                        );
                                        if qoi_ok
                                            && (!xor_ok || alt_lz4_buf.len() < lz4_buf.len())
                                        {
                                            use_qoi = true;
                                        }
                                    }
                                    if use_qoi {
                                        (ENC_QOI_BGR, &alt_lz4_buf, 0)
                                    } else if xor_ok {
                                        (ENC_XOR_PREV_LZ4, &lz4_buf, since_kf + 1)
                                    } else {
                                        (ENC_RAW, &roi_raw, 0)
                                    }
                                } else if qoi_encode_bgr(
                                    &roi_raw,
                                    &mut alt_lz4_buf,
                                    Some(roi_raw.len()),
                                ) {
                                    (ENC_QOI_BGR, &alt_lz4_buf, 0)
                                } else {
                                    (ENC_RAW, &roi_raw, 0)
                                };
                                let crc = crc32_ieee(payload);
                                w.write_all(&r.x.to_le_bytes()).map_err(|e| e.to_string())?;
                                w.write_all(&r.y.to_le_bytes()).map_err(|e| e.to_string())?;
                                w.write_all(&(r.width as u32).to_le_bytes())
                                    .map_err(|e| e.to_string())?;
                                w.write_all(&(r.height as u32).to_le_bytes())
                                    .map_err(|e| e.to_string())?;
                                w.write_all(&[enc]).map_err(|e| e.to_string())?;
                                w.write_all(&(payload.len() as u32).to_le_bytes())
                                    .map_err(|e| e.to_string())?;
                                w.write_all(&crc.to_le_bytes())
                                    .map_err(|e| e.to_string())?;
                                w.write_all(payload).map_err(|e| e.to_string())?;
                                let entry = prev_rois.entry(rkey).or_insert_with(|| (Vec::new(), 0));
                                entry.0.resize(roi_raw.len(), 0);
                                entry.0.copy_from_slice(&roi_raw);
                                entry.1 = next_since_kf;
                            }
                        }

                        if let Some(ref tx) = recycle_tx {
                            let _ = tx.try_send(frame);
                        }
                        frames_written = frames_written
                            .checked_add(1)
                            .ok_or_else(|| "ghfc frame count overflow".to_owned())?;
                    }

                    w.write_all(GHFC_TRAILER_MAGIC).map_err(|e| e.to_string())?;
                    w.write_all(&frames_written.to_le_bytes())
                        .map_err(|e| e.to_string())?;
                    w.write_all(&0u32.to_le_bytes()).map_err(|e| e.to_string())?;
                    w.flush().map_err(|e| e.to_string())?;
                    let mut raw_file = w.into_inner().map_err(|e| e.error().to_string())?;
                    raw_file
                        .seek(SeekFrom::Start(20))
                        .map_err(|e| e.to_string())?;
                    raw_file
                        .write_all(&frames_written.to_le_bytes())
                        .map_err(|e| e.to_string())?;
                    raw_file.flush().map_err(|e| e.to_string())?;
                    Ok(frames_written)
                })();
                match result {
                    Ok(n) => Ok((worker_tmp, n)),
                    Err(e) => {
                        let _ = std::fs::remove_file(&worker_tmp);
                        Err(e)
                    }
                }
            })
            .map_err(|e| format!("failed to spawn ghfc writer: {e}"))?;

        Ok(Self {
            frame_tx: Some(frame_tx),
            worker: Some(worker),
            final_path,
            overwrite,
            tmp_path,
            key_sha256,
            width,
            height,
        })
    }

    pub fn push(&self, frame: FrameBuf, needed_full: bool, used_roi_mask: u32) {
        if let Some(ref tx) = self.frame_tx {
            let _ = tx.send((frame, needed_full, used_roi_mask));
        }
    }

    pub fn finish(mut self, expected_frames: usize) -> Result<(), String> {
        self.frame_tx.take();
        let Some(handle) = self.worker.take() else {
            return Ok(());
        };
        let (tmp_path, written) = handle
            .join()
            .map_err(|_| "ghfc writer thread panicked".to_owned())??;
        if written as usize != expected_frames {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(format!(
                "ghfc frame count mismatch: wrote {written}, expected {expected_frames}"
            ));
        }
        if !self.overwrite
            && let Ok(mut existing) = File::open(&self.final_path)
            && validate_ghfc_file(
                &mut existing,
                &self.key_sha256,
                self.width,
                self.height,
                expected_frames,
            )
            .is_some()
        {
            let _ = std::fs::remove_file(&tmp_path);
            return Ok(());
        }
        replace_with_retry(&tmp_path, &self.final_path, 3, Duration::from_millis(25))
            .map_err(|e| {
                let _ = std::fs::remove_file(&tmp_path);
                format!(
                    "failed to commit frame cache {}: {e}",
                    self.final_path.display()
                )
            })?;
        Ok(())
    }
}

impl Drop for FrameCacheWriter {
    fn drop(&mut self) {
        self.frame_tx.take();
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
        let _ = std::fs::remove_file(&self.tmp_path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(prefix: &str) -> Self {
            let p = std::env::temp_dir().join(format!("{prefix}_{}_{}", std::process::id(), next_temp_nonce()));
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn test_bgr_frame(w: u32, h: u32, seed: u8) -> FrameBuf {
        let mut f = FrameBuf::new_zeroed(w, h, PixelFormat::Bgr8);
        for y in 0..h as usize {
            for x in 0..w as usize {
                let i = y * f.stride + x * 3;
                f.data[i] = ((x * 7 + y * 11) as u8).wrapping_add(seed);
                f.data[i + 1] = (((x * 13) ^ (y * 5)) as u8).wrapping_add(seed);
                f.data[i + 2] = if (x / 16 + y / 16) % 2 == 0 { 220 } else { 40 };
            }
        }
        f
    }

    #[test]
    fn qoi_bgr_roundtrip_handles_runs_index_diff_luma_and_literals() {
        let mut encoded = Vec::new();
        assert!(qoi_encode_bgr(&[], &mut encoded, None));
        assert!(encoded.is_empty());
        let mut decoded = Vec::new();
        qoi_decode_bgr(&encoded, &mut decoded).unwrap();
        assert!(!qoi_encode_bgr(&[1, 2, 3, 4], &mut encoded, None));

        // Build pattern exercising long solid runs (>62), index hits, diff (-2..=1), luma + wrap, and literal RGB.
        let mut pat = Vec::new();
        for _ in 0..200 {
            pat.extend_from_slice(&[0, 0, 0]);
        }
        for _ in 0..150 {
            pat.extend_from_slice(&[11, 22, 33]);
        }
        // Diff + Luma + wrap edge + literal + repeated index hits
        for px in [
            [10, 23, 32],
            [254, 0, 2],
            [200, 100, 50],
            [11, 22, 33],
            [200, 100, 50],
            [255, 255, 255],
            [0, 1, 254],
        ] {
            pat.extend_from_slice(&px);
        }
        let noise: Vec<u8> = (0u32..16_384 * 3)
            .map(|i| ((i.wrapping_mul(1_664_525).wrapping_add(1_013_904_223)) >> 16) as u8)
            .collect();
        let grid = test_bgr_frame(240, 120, 17).data;

        for raw in [pat, noise, grid] {
            let mut enc = Vec::new();
            assert!(qoi_encode_bgr(&raw, &mut enc, None));
            let mut dec = vec![0u8; raw.len()];
            qoi_decode_bgr(&enc, &mut dec).unwrap();
            assert_eq!(dec, raw, "qoi mismatch len={}", raw.len());
            if enc.len() > 4 {
                assert!(qoi_decode_bgr(&enc[..enc.len() - 2], &mut dec).is_err());
            }
        }
    }

    #[test]
    fn lz4_block_roundtrip_handles_all_patterns() {
        let empty: Vec<u8> = Vec::new();
        let c_empty = lz4_compress_block(&empty);
        let mut d_empty = Vec::new();
        lz4_decompress_block(&c_empty, &mut d_empty).unwrap();
        assert_eq!(d_empty, empty);

        for raw in [
            vec![0u8; 7],
            vec![0u8; 64 * 1024],
            (0..20_000).map(|i| ((i / 4) % 251) as u8).collect(),
            (0u32..16_384)
                .map(|i| ((i.wrapping_mul(1_664_525).wrapping_add(1_013_904_223)) >> 16) as u8)
                .collect(),
            test_bgr_frame(160, 120, 9).data,
        ] {
            let compressed = lz4_compress_block(&raw);
            let mut decoded = vec![0u8; raw.len()];
            lz4_decompress_block(&compressed, &mut decoded).unwrap();
            assert_eq!(decoded, raw, "mismatch on len={}", raw.len());
        }
    }

    #[test]
    fn frame_cache_full_xor_and_multi_roi_roundtrip_and_corruption_checks() {
        let dir = TempDir::new("gh_sim_fc_test");
        let (w, h) = (320u32, 240u32);
        let key = [0x42u8; 32];
        let key_hex = "42".repeat(32);
        let rois = vec![
            RectI32 {
                x: 0,
                y: 0,
                width: 64,
                height: 48,
            },
            RectI32 {
                x: 240,
                y: 0,
                width: 80,
                height: 36,
            },
        ];

        let mut f0 = test_bgr_frame(w, h, 1);
        let mut f1 = f0.clone();
        // Slight diff for XOR delta compression
        for x in 10..60 {
            let off = 20 * f1.stride + x * 3;
            f1.data[off] ^= 0x1F;
        }
        // Multi-ROI frame + slight XOR-delta Multi-ROI frame (sparse ROI[0] only)
        let f2 = test_bgr_frame(w, h, 50);
        let mut f2_delta = f2.clone();
        for x in 4..24 {
            let off = 8 * f2_delta.stride + x * 3;
            f2_delta.data[off] ^= 0x2A;
        }
        // Scene-cut full frame
        let mut f3 = test_bgr_frame(w, h, 120);
        for b in &mut f3.data {
            *b = !*b;
        }
        f0.data[0] = 99;

        // Pre-seed stale v1 file at target path to confirm finish() atomically replaces old schema.
        let cache_file = frame_cache_file_path(&dir.0, &key_hex);
        let mut fake_v1 = vec![0u8; 80];
        fake_v1[..8].copy_from_slice(GHFC_HEADER_MAGIC);
        fake_v1[8..12].copy_from_slice(&1u32.to_le_bytes());
        std::fs::write(&cache_file, &fake_v1).unwrap();

        let (rtx, rrx) = sync_channel(8);
        let writer = FrameCacheWriter::spawn(
            dir.0.clone(),
            key,
            &key_hex,
            w,
            h,
            rois.clone(),
            false,
            Some(rtx),
        )
        .unwrap();
        writer.push(f0.clone(), true, 0);
        writer.push(f1.clone(), true, 0);
        writer.push(f2.clone(), false, 0b11);
        writer.push(f2_delta.clone(), false, 0b01);
        writer.push(f3.clone(), true, 0);
        writer.finish(5).unwrap();

        let recycled_back: Vec<_> = rrx.try_iter().collect();
        assert_eq!(recycled_back.len(), 5);

        assert!(FrameCacheReader::has_valid_cache(&dir.0, &key, &key_hex, w, h, 5));
        assert!(!FrameCacheReader::has_valid_cache(&dir.0, &key, &key_hex, w, h, 6));
        let mut bad_key = key;
        bad_key[0] ^= 1;
        assert!(!FrameCacheReader::has_valid_cache(&dir.0, &bad_key, &key_hex, w, h, 5));

        let mut reader = FrameCacheReader::open(&dir.0, key, &key_hex, w, h, 5).unwrap();
        let mut got = Vec::new();
        while let Some(fr) = reader.read_next_frame().unwrap() {
            got.push(fr);
        }
        assert_eq!(got.len(), 5);

        match &got[0] {
            CachedFrame::Full(b) => assert_eq!(b.data, f0.data),
            _ => panic!("expected Full frame 0"),
        }
        match &got[1] {
            CachedFrame::Full(b) => assert_eq!(b.data, f1.data),
            _ => panic!("expected Full frame 1"),
        }
        match &got[2] {
            CachedFrame::MultiRoi(vec) => {
                assert_eq!(vec.len(), 2);
                let mut exp0 = Vec::new();
                slice_bgr_roi(&f2, rois[0], &mut exp0).unwrap();
                assert_eq!(vec[0].0, rois[0]);
                assert_eq!(vec[0].1.data, exp0);
                let mut exp1 = Vec::new();
                slice_bgr_roi(&f2, rois[1], &mut exp1).unwrap();
                assert_eq!(vec[1].0, rois[1]);
                assert_eq!(vec[1].1.data, exp1);
            }
            _ => panic!("expected MultiRoi frame 2"),
        }
        match &got[3] {
            CachedFrame::MultiRoi(vec) => {
                assert_eq!(vec.len(), 1);
                let mut exp0 = Vec::new();
                slice_bgr_roi(&f2_delta, rois[0], &mut exp0).unwrap();
                assert_eq!(vec[0].0, rois[0]);
                assert_eq!(vec[0].1.data, exp0);
            }
            _ => panic!("expected sparse MultiRoi frame 3"),
        }
        match &got[4] {
            CachedFrame::Full(b) => assert_eq!(b.data, f3.data),
            _ => panic!("expected Full frame 4"),
        }
        drop(reader);

        // Corrupt a payload byte -> must fail CRC during read
        let orig_bytes = std::fs::read(&cache_file).unwrap();
        let mut corrupt_payload = orig_bytes.clone();
        corrupt_payload[80] ^= 0x55;
        std::fs::write(&cache_file, &corrupt_payload).unwrap();
        let mut reader_corrupt = FrameCacheReader::open(&dir.0, key, &key_hex, w, h, 5).unwrap();
        let mut err_seen = false;
        loop {
            match reader_corrupt.read_next_frame() {
                Ok(Some(_)) => continue,
                Ok(None) => break,
                Err(_) => {
                    err_seen = true;
                    break;
                }
            }
        }
        assert!(err_seen, "expected CRC failure on corrupted payload");
        drop(reader_corrupt);

        // Truncate trailer -> open() must reject immediately
        std::fs::write(&cache_file, &orig_bytes[..orig_bytes.len() - 4]).unwrap();
        assert!(FrameCacheReader::open(&dir.0, key, &key_hex, w, h, 5).is_none());
    }
}
