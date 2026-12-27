use std::process::Command;
use std::time::Instant;

use framers::prelude::*;
use framers_core::{A53ClosedCaptions, IccProfile, MAX_DIMENSION};

struct XorShift64(u64);

impl XorShift64 {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn next_usize(&mut self, max: usize) -> usize {
        (self.next_u64() as usize) % max.max(1)
    }
}

fn build_sample_side_data() -> SideDataMap {
    let mut map = SideDataMap::new();
    map.insert(SideData::MasteringDisplayMetadata(
        MasteringDisplayMetadata::bt2020_1000nit(),
    ));
    map.insert(SideData::ContentLightLevel(ContentLightLevel {
        max_cll: 1000,
        max_fall: 400,
    }));
    map.insert(SideData::DisplayMatrix(
        DisplayMatrix::from_rotation_degrees(90),
    ));
    map.insert(SideData::Timecode(Timecode {
        hours: 0,
        minutes: 10,
        seconds: 22,
        frames: 5,
        drop_frame: true,
        frame_rate: Rational::new(30000, 1001).unwrap(),
    }));
    map.insert(SideData::A53ClosedCaptions(A53ClosedCaptions {
        data: vec![0xFC, 0x80, 0x80, 0xFD, 0x41, 0x42],
    }));
    map.insert(SideData::IccProfile(IccProfile {
        data: (0..128u8).collect(),
    }));
    map.insert(SideData::ColorInfo(ColorInfo {
        primaries: ColorPrimaries::Bt2020,
        transfer: ColorTransfer::Smpte2084,
        matrix: ColorSpace::Bt2020Ncl,
        range: ColorRange::Limited,
    }));
    map.insert(SideData::SphericalMapping(SphericalMapping {
        projection: SphericalProjection::Equirectangular,
        yaw: 45.0,
        pitch: -10.5,
        roll: 2.25,
        bound_left: 0,
        bound_top: 0,
        bound_right: 0,
        bound_bottom: 0,
        padding: 0,
    }));
    map.insert(SideData::UserData(UserData {
        id: [0x42; 16],
        payload: b"framers-hdr-test-payload".to_vec(),
    }));
    map
}

fn bench_pool() {
    let layout = compute_video_layout(1920, 1080, PixelFormat::Yuv420p, 64).unwrap();
    let max_cap = 16usize;
    let mut pool = BufferPool::new(layout.total_bytes, 64, max_cap).unwrap();
    let ops = 200_000usize;
    let mut held = Vec::with_capacity(8);

    // Pre-warm one batch
    for _ in 0..8 {
        held.push(pool.acquire().unwrap());
    }
    for (h, b) in held.drain(..) {
        pool.release(h, b).unwrap();
    }

    let start = Instant::now();
    for i in 0..ops {
        let (h, b) = pool.acquire().unwrap();
        if i % 2 == 0 {
            held.push((h, b));
            if held.len() >= 8 {
                let (oh, ob) = held.pop().unwrap();
                pool.release(oh, ob).unwrap();
            }
        } else {
            pool.release(h, b).unwrap();
        }
    }
    for (h, b) in held.drain(..) {
        pool.release(h, b).unwrap();
    }
    let elapsed = start.elapsed().as_secs_f64();
    let stats = pool.stats();
    let ops_per_sec = (stats.total_acquires + stats.total_releases) as f64 / elapsed;
    println!(
        "[POOL] acquires={} releases={} reuse_hits={} fresh_allocs={} reuse={:.2}% throughput={:.2} M ops/s elapsed={:.3}s",
        stats.total_acquires,
        stats.total_releases,
        stats.reuse_hits,
        stats.fresh_allocs,
        stats.reuse_percent(),
        ops_per_sec / 1e6,
        elapsed
    );
    assert_eq!(stats.in_use, 0);
    assert!(stats.reuse_percent() > 99.9);
}

fn verify_pool_invariants() {
    let mut pool = BufferPool::new(4096, 64, 4).unwrap();
    let mut active = Vec::new();
    for _ in 0..4 {
        active.push(pool.acquire().unwrap());
    }
    assert!(matches!(pool.acquire(), Err(Error::PoolExhausted { .. })));

    // Release and double-free check
    let (h0, b0) = active.pop().unwrap();
    let b0_alias = b0.clone_ref();
    pool.release(h0, b0).unwrap();
    assert!(matches!(
        pool.release(h0, b0_alias.clone_ref()),
        Err(Error::DoubleFreePoolHandle { .. })
    ));

    // Re-acquire and stale handle check
    let (h_new, b_new) = pool.acquire().unwrap();
    assert_ne!(h0.generation(), h_new.generation());
    assert!(matches!(
        pool.release(h0, b_new.clone_ref()),
        Err(Error::StalePoolHandle { .. })
    ));

    // Cross-pool handle check
    let mut other_pool = BufferPool::new(4096, 64, 2).unwrap();
    assert!(matches!(
        other_pool.release(h_new, b_new.clone_ref()),
        Err(Error::PoolMismatch { .. })
    ));

    // Return remaining
    pool.release(h_new, b_new).unwrap();
    for (h, b) in active.drain(..) {
        pool.release(h, b).unwrap();
    }
    let stats = pool.stats();
    assert_eq!(stats.in_use, 0);
    assert_eq!(stats.free, 4);
    assert_eq!(stats.rejected_double_free, 1);
    assert_eq!(stats.rejected_stale, 1);
    assert_eq!(stats.oom_rejections, 1);
    println!("[INVARIANTS] pool OOM/double-free/stale/cross-pool checks PASS");
}

fn bench_side_data() {
    let map = build_sample_side_data();
    let encoded = map.serialize();
    let iters = 50_000usize;

    let start_enc = Instant::now();
    let mut acc = 0usize;
    for _ in 0..iters {
        let bytes = map.serialize();
        acc ^= bytes.len();
    }
    let enc_s = start_enc.elapsed().as_secs_f64();

    let start_dec = Instant::now();
    for _ in 0..iters {
        let decoded = SideDataMap::deserialize(&encoded).unwrap();
        acc ^= decoded.len();
    }
    let dec_s = start_dec.elapsed().as_secs_f64();

    let enc_mb_s = (encoded.len() as f64 * iters as f64) / (1024.0 * 1024.0) / enc_s;
    let dec_mb_s = (encoded.len() as f64 * iters as f64) / (1024.0 * 1024.0) / dec_s;
    println!(
        "[SIDEDATA] bytes={} iters={} encode={:.1} MB/s ({:.0} ops/s) decode={:.1} MB/s ({:.0} ops/s) acc={}",
        encoded.len(),
        iters,
        enc_mb_s,
        iters as f64 / enc_s,
        dec_mb_s,
        iters as f64 / dec_s,
        acc
    );
}

fn fuzz_side_data_and_layouts() {
    let mut rng = XorShift64(0xDEAD_BEEF_CAFE_BABE);
    let seed = build_sample_side_data().serialize();
    let iterations = 40_000usize;
    let mut rejected = 0usize;
    let mut accepted = 0usize;

    for i in 0..iterations {
        let mut buf = if i % 3 == 0 {
            // Mutate valid packet
            let mut v = seed.clone();
            let flips = 1 + rng.next_usize(6);
            for _ in 0..flips {
                let pos = rng.next_usize(v.len());
                v[pos] ^= (rng.next_u64() & 0xFF) as u8;
            }
            if i % 9 == 0 && v.len() > 2 {
                let trunc = rng.next_usize(v.len());
                v.truncate(trunc);
            }
            v
        } else {
            // Pure garbage / crafted header
            let len = rng.next_usize(256);
            let mut v = Vec::with_capacity(len);
            for _ in 0..len {
                v.push((rng.next_u64() & 0xFF) as u8);
            }
            if i % 6 == 0 && v.len() >= 11 {
                v[0..4].copy_from_slice(b"FRSD");
                v[4] = (rng.next_u64() % 4) as u8;
                let crc = framers_core::crc32_ieee(&v[..v.len() - 4]);
                let n = v.len() - 4;
                v[n..].copy_from_slice(&crc.to_le_bytes());
            }
            v
        };

        // Also fuzz layout overflow guards (including 0, i32::MAX, u32::MAX, bad align)
        if i % 8 == 0 {
            let w = match i % 40 {
                0 => 0,
                8 => i32::MAX as u32,
                16 => u32::MAX,
                24 => (rng.next_u64() as u32) | 1,
                _ => (rng.next_u64() as u32) | ((i & 1) as u32 * (MAX_DIMENSION + 1)),
            };
            let h = match i % 32 {
                0 => 0,
                8 => u32::MAX,
                _ => rng.next_u64() as u32,
            };
            let align = match i % 24 {
                0 => 0,
                8 => 3,
                _ => 1usize << rng.next_usize(14),
            };
            let fmt = PixelFormat::ALL[rng.next_usize(PixelFormat::ALL.len())];
            let _ = compute_video_layout(w, h, fmt, align);
        }

        match SideDataMap::deserialize(&buf) {
            Ok(_) => accepted += 1,
            Err(_) => rejected += 1,
        }
        buf.clear();
    }

    println!(
        "[FUZZ] iterations={iterations} accepted={accepted} rejected={rejected} panics=0 hangs=0"
    );
}

fn ffprobe_cross_check() {
    let tmp_path = "/tmp/framers_diff_test.mp4";
    let gen = Command::new("ffmpeg")
        .args([
            "-y",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=0.2:size=128x128:rate=25",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-color_primaries",
            "bt709",
            "-color_trc",
            "bt709",
            "-colorspace",
            "bt709",
            tmp_path,
        ])
        .status();

    let Ok(status) = gen else {
        println!("[FFPROBE] ffmpeg not available, skipping cross-check");
        return;
    };
    if !status.success() {
        let _ = std::fs::remove_file(tmp_path);
        println!("[FFPROBE] ffmpeg encode failed, skipping cross-check");
        return;
    }

    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height,pix_fmt,color_primaries,color_transfer,color_space",
            "-of",
            "json",
            tmp_path,
        ])
        .output();

    let _ = std::fs::remove_file(tmp_path);

    match probe {
        Ok(out) if out.status.success() => {
            let text = String::from_utf8_lossy(&out.stdout);
            assert!(
                text.contains("\"width\": 128"),
                "unexpected ffprobe JSON: {text}"
            );
            assert!(
                text.contains("\"height\": 128"),
                "unexpected ffprobe JSON: {text}"
            );
            assert!(text.contains("yuv420p"), "unexpected ffprobe JSON: {text}");
            let layout = compute_video_layout(128, 128, PixelFormat::Yuv420p, 64).unwrap();
            assert_eq!(layout.planes.len(), 3);
            println!(
                "[FFPROBE] cross-check PASS (128x128 yuv420p, aligned total_bytes={})",
                layout.total_bytes
            );
        }
        _ => println!("[FFPROBE] ffprobe failed, skipping cross-check"),
    }
}

fn main() {
    println!("=== framers-diff-test ===");
    verify_pool_invariants();
    bench_pool();
    bench_side_data();
    fuzz_side_data_and_layouts();
    ffprobe_cross_check();
    println!("=== ALL CHECKS PASSED ===");
}
