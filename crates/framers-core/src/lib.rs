#![forbid(unsafe_code)]

pub mod buffer;
pub mod error;
pub mod format;
pub mod frame;
pub mod pool;
pub mod rational;
pub mod sidedata;

pub use buffer::{align_up, validate_alignment, BufferRef, DEFAULT_ALIGNMENT, MAX_ALIGNMENT};
pub use error::{Error, Result};
pub use format::{
    compute_audio_layout, compute_video_layout, ChannelLayout, FrameLayout, PixelFormat, PlaneSpec,
    SampleFormat, MAX_DIMENSION, MAX_FRAME_BYTES,
};
pub use frame::{AudioSpec, Frame, FrameKind, FramePlanes, VideoSpec};
pub use pool::{BufferPool, PoolHandle, PoolStats};
pub use rational::Rational;
pub use sidedata::{
    crc32_ieee, A53ClosedCaptions, ColorInfo, ColorPrimaries, ColorRange, ColorSpace,
    ColorTransfer, ContentLightLevel, DisplayMatrix, IccProfile, MasteringDisplayMetadata,
    SideData, SideDataKind, SideDataMap, SphericalMapping, SphericalProjection, Timecode, UserData,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_layout_all_formats() {
        for fmt in PixelFormat::ALL {
            let layout = compute_video_layout(1920, 1080, fmt, 64).unwrap();
            assert_eq!(layout.planes.len(), fmt.plane_count());
            for plane in &layout.planes {
                assert_eq!(plane.stride % 64, 0);
                assert_eq!(plane.offset % 64, 0);
                assert!(plane.stride >= plane.bytes_per_row);
            }
        }
    }

    #[test]
    fn reject_absurd_dimensions_and_bad_alignment() {
        assert!(compute_video_layout(0, 1080, PixelFormat::Yuv420p, 64).is_err());
        assert!(compute_video_layout(u32::MAX, u32::MAX, PixelFormat::Rgbaf32, 64).is_err());
        assert!(compute_video_layout(MAX_DIMENSION + 1, 64, PixelFormat::Yuv420p, 64).is_err());
        assert!(compute_video_layout(64, 64, PixelFormat::Yuv420p, 0).is_err());
        assert!(compute_video_layout(64, 64, PixelFormat::Yuv420p, 3).is_err());
        assert!(compute_video_layout(64, 64, PixelFormat::Yuv420p, 8192).is_err());
    }

    #[test]
    fn buffer_alignment_and_cow_isolation() {
        let mut a = BufferRef::allocate(4096, 64).unwrap();
        assert!(a.is_aligned());
        a.as_mut_slice().unwrap()[0] = 42;

        let b = a.clone_ref();
        assert_eq!(a.ref_count(), 2);
        assert_eq!(a.ptr_id(), b.ptr_id());

        let copied = a.make_writable().unwrap();
        assert!(copied);
        assert_ne!(a.ptr_id(), b.ptr_id());
        a.as_mut_slice().unwrap()[0] = 99;
        assert_eq!(b.as_slice()[0], 42);
        assert_eq!(a.as_slice()[0], 99);
    }

    #[test]
    fn frame_cow_isolation() {
        let mut f1 = Frame::new_video(64, 64, PixelFormat::Yuv420p).unwrap();
        f1.planes.row_mut(0, 0).unwrap()[0] = 77;
        let f2 = f1.clone_ref();
        assert_eq!(f1.ref_count(), 2);
        assert!(!f1.is_writable());

        f1.planes.row_mut(0, 0).unwrap()[0] = 123;
        assert_eq!(f1.planes.row(0, 0).unwrap()[0], 123);
        assert_eq!(f2.planes.row(0, 0).unwrap()[0], 77);
    }

    #[test]
    fn pool_generation_double_free_stale_oom() {
        let mut pool = BufferPool::new(1024, 64, 2).unwrap();
        let (h1, b1) = pool.acquire().unwrap();
        let (h2, b2) = pool.acquire().unwrap();
        assert!(matches!(pool.acquire(), Err(Error::PoolExhausted { .. })));

        pool.release(h1, b1.clone_ref()).unwrap();
        // Double free rejected
        assert!(matches!(
            pool.release(h1, b1.clone_ref()),
            Err(Error::DoubleFreePoolHandle { .. })
        ));
        // Re-acquire reuses slot 0 with bumped generation
        let (h3, b3) = pool.acquire().unwrap();
        assert_eq!(h3.index(), h1.index());
        assert_ne!(h3.generation(), h1.generation());
        // Stale handle rejected
        assert!(matches!(
            pool.release(h1, b3.clone_ref()),
            Err(Error::StalePoolHandle { .. })
        ));
        pool.release(h2, b2).unwrap();
        pool.release(h3, b3).unwrap();
        let stats = pool.stats();
        assert_eq!(stats.rejected_double_free, 1);
        assert_eq!(stats.rejected_stale, 1);
        assert_eq!(stats.oom_rejections, 1);
        assert_eq!(stats.in_use, 0);
        assert_eq!(stats.free, 2);
    }

    #[test]
    fn side_data_roundtrip_and_json() {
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
            hours: 1,
            minutes: 23,
            seconds: 45,
            frames: 12,
            drop_frame: false,
            frame_rate: Rational::new(24000, 1001).unwrap(),
        }));
        map.insert(SideData::A53ClosedCaptions(A53ClosedCaptions {
            data: vec![0xFC, 0x80, 0x80],
        }));
        map.insert(SideData::IccProfile(IccProfile {
            data: vec![1, 2, 3, 4, 5, 6, 7, 8],
        }));
        map.insert(SideData::ColorInfo(ColorInfo {
            primaries: ColorPrimaries::Bt2020,
            transfer: ColorTransfer::Smpte2084,
            matrix: ColorSpace::Bt2020Ncl,
            range: ColorRange::Limited,
        }));
        map.insert(SideData::SphericalMapping(SphericalMapping {
            projection: SphericalProjection::Equirectangular,
            yaw: 15.5,
            pitch: -3.25,
            roll: 0.0,
            bound_left: 0,
            bound_top: 0,
            bound_right: 0,
            bound_bottom: 0,
            padding: 0,
        }));
        map.insert(SideData::UserData(UserData {
            id: [0xAB; 16],
            payload: b"hello".to_vec(),
        }));

        let bytes = map.serialize();
        let decoded = SideDataMap::deserialize(&bytes).unwrap();
        assert_eq!(map, decoded);

        let json = decoded.to_json();
        assert!(json.contains("\"max_cll\":1000"));
        assert!(json.contains("\"transfer\":\"smpte2084\""));
        assert!(json.contains("\"formatted\":\"01:23:45:12\""));

        // Corrupt a byte -> CRC mismatch
        let mut bad = bytes.clone();
        bad[10] ^= 0xFF;
        assert!(matches!(
            SideDataMap::deserialize(&bad),
            Err(Error::ChecksumMismatch { .. })
        ));
    }

    #[test]
    fn display_matrix_rotation_extraction() {
        for deg in [0, 90, 180, -90] {
            let m = DisplayMatrix::from_rotation_degrees(deg);
            let extracted = m.rotation_degrees();
            assert!(
                (extracted - deg as f64).abs() < 0.05,
                "expected {deg}, got {extracted}"
            );
        }
    }

    #[test]
    fn audio_frame_layout() {
        let f =
            Frame::new_audio(48000, 1024, ChannelLayout::Stereo, SampleFormat::F32p, 64).unwrap();
        assert_eq!(f.planes.plane_count(), 2);
        assert_eq!(f.planes.stride(0), Some(4096));
    }

    #[test]
    fn layout_overflow_and_edge_dimensions() {
        // Absurd dimensions
        for (w, h) in [
            (0, 0),
            (0, 64),
            (64, 0),
            (u32::MAX, 1),
            (1, u32::MAX),
            (u32::MAX, u32::MAX),
            (i32::MAX as u32, 1),
            (1, i32::MAX as u32),
            (i32::MAX as u32, i32::MAX as u32),
            (MAX_DIMENSION + 1, 1),
            (1, MAX_DIMENSION + 1),
        ] {
            assert!(
                compute_video_layout(w, h, PixelFormat::Yuv420p, 64).is_err(),
                "expected error for {w}x{h}"
            );
            assert!(
                compute_video_layout(w, h, PixelFormat::Nv12, 64).is_err(),
                "expected error for {w}x{h} nv12"
            );
        }

        // Bad alignments: 0, non-power-of-two, > MAX_ALIGNMENT
        for bad_align in [0usize, 3, 5, 6, 7, 12, 48, 63, 65, 100, 8192, usize::MAX] {
            assert!(
                compute_video_layout(64, 64, PixelFormat::Yuv420p, bad_align).is_err(),
                "expected error for align={bad_align}"
            );
            assert!(
                compute_audio_layout(1024, ChannelLayout::Stereo, SampleFormat::F32p, bad_align)
                    .is_err(),
                "expected error for audio align={bad_align}"
            );
            assert!(align_up(128, bad_align).is_err());
        }

        // align_up overflow near usize::MAX
        assert!(matches!(
            align_up(usize::MAX, 64),
            Err(Error::Overflow("align_up"))
        ));
        assert!(matches!(
            align_up(usize::MAX - 62, 64),
            Err(Error::Overflow("align_up"))
        ));

        // Odd dimensions with YUV420P and NV12 round chroma planes up via div_ceil
        for (w, h) in [(1u32, 1u32), (3, 5), (127, 129), (1921, 1081)] {
            let yuv = compute_video_layout(w, h, PixelFormat::Yuv420p, 64).unwrap();
            assert_eq!(yuv.planes.len(), 3);
            assert_eq!(yuv.planes[0].width, w);
            assert_eq!(yuv.planes[0].height, h);
            assert_eq!(yuv.planes[1].width, w.div_ceil(2));
            assert_eq!(yuv.planes[1].height, h.div_ceil(2));
            assert_eq!(yuv.planes[2].width, w.div_ceil(2));
            assert_eq!(yuv.planes[2].height, h.div_ceil(2));
            for p in &yuv.planes {
                assert_eq!(p.stride % 64, 0);
                assert_eq!(p.offset % 64, 0);
                assert!(p.stride >= p.bytes_per_row);
            }

            let nv12 = compute_video_layout(w, h, PixelFormat::Nv12, 64).unwrap();
            assert_eq!(nv12.planes.len(), 2);
            assert_eq!(nv12.planes[1].width, w.div_ceil(2));
            assert_eq!(nv12.planes[1].height, h.div_ceil(2));
            assert_eq!(nv12.planes[1].bytes_per_row, (w.div_ceil(2) as usize) * 2);
            for p in &nv12.planes {
                assert_eq!(p.stride % 64, 0);
                assert_eq!(p.offset % 64, 0);
            }
        }

        // Audio edge cases
        assert!(compute_audio_layout(0, ChannelLayout::Stereo, SampleFormat::F32, 64).is_err());
        assert!(
            compute_audio_layout(1024, ChannelLayout::Custom(0), SampleFormat::F32, 64).is_err()
        );
        assert!(
            compute_audio_layout(1024, ChannelLayout::Custom(257), SampleFormat::F32, 64).is_err()
        );
        assert!(
            compute_audio_layout(u32::MAX, ChannelLayout::Surround71, SampleFormat::F64, 64)
                .is_err()
        );
        assert!(compute_audio_layout(
            i32::MAX as u32,
            ChannelLayout::Surround71,
            SampleFormat::F64,
            64
        )
        .is_err());
    }

    #[test]
    fn deep_cow_isolation_nested_and_pool_recycle() {
        // Unique buffer does not duplicate on make_writable
        let mut a = BufferRef::allocate(256, 64).unwrap();
        let orig_ptr = a.ptr_id();
        a.as_mut_slice().unwrap()[0] = 10;
        assert!(!a.make_writable().unwrap());
        assert_eq!(a.ptr_id(), orig_ptr);

        // Nested clones: a -> b -> c
        let mut b = a.clone_ref();
        let mut c = b.clone_ref();
        assert_eq!(a.ref_count(), 3);
        assert_eq!(a.ptr_id(), b.ptr_id());
        assert_eq!(b.ptr_id(), c.ptr_id());

        // Split b; a and c stay shared and unchanged
        assert!(b.make_writable().unwrap());
        assert_ne!(b.ptr_id(), a.ptr_id());
        assert_eq!(a.ref_count(), 2);
        assert_eq!(c.ref_count(), 2);
        assert_eq!(b.ref_count(), 1);
        b.as_mut_slice().unwrap()[0] = 20;
        assert_eq!(a.as_slice()[0], 10);
        assert_eq!(c.as_slice()[0], 10);
        assert_eq!(b.as_slice()[0], 20);

        // Split c; all three are now independent
        assert!(c.make_writable().unwrap());
        c.as_mut_slice().unwrap()[0] = 30;
        assert_eq!(a.as_slice()[0], 10);
        assert_eq!(b.as_slice()[0], 20);
        assert_eq!(c.as_slice()[0], 30);
        assert_eq!(a.ref_count(), 1);
        assert_eq!(b.ref_count(), 1);
        assert_eq!(c.ref_count(), 1);
        assert_ne!(a.ptr_id(), c.ptr_id());
        assert_ne!(b.ptr_id(), c.ptr_id());

        // Pool recycle after COW split
        let mut pool = BufferPool::new(512, 64, 1).unwrap();
        let (h1, mut buf1) = pool.acquire().unwrap();
        buf1.as_mut_slice().unwrap()[0] = 0xAA;
        let alias = buf1.clone_ref();
        assert_eq!(buf1.ref_count(), 2);

        // Mutate buf1 -> COW split makes buf1 unique again
        assert!(buf1.make_writable().unwrap());
        buf1.as_mut_slice().unwrap()[0] = 0xBB;
        assert_eq!(alias.as_slice()[0], 0xAA);
        assert_eq!(buf1.ref_count(), 1);

        // Returning the unique split buffer recycles it into the pool with zero cow_discards
        pool.release(h1, buf1).unwrap();
        assert_eq!(pool.stats().cow_discards, 0);

        let (h2, buf2) = pool.acquire().unwrap();
        assert_eq!(h2.index(), h1.index());
        assert_eq!(pool.stats().reuse_hits, 1);
        assert_eq!(buf2.as_slice()[0], 0xBB);
        assert_eq!(alias.as_slice()[0], 0xAA);

        // Returning an un-split aliased buffer discards it instead of recycling
        let alias2 = buf2.clone_ref();
        pool.release(h2, buf2).unwrap();
        assert_eq!(pool.stats().cow_discards, 1);
        let (h3, buf3) = pool.acquire().unwrap();
        assert_ne!(buf3.ptr_id(), alias2.ptr_id());
        pool.release(h3, buf3).unwrap();
        assert_eq!(pool.stats().in_use, 0);
    }

    #[test]
    fn frsd_v1_corruption_and_truncation_matrix() {
        let mut map = SideDataMap::new();
        map.insert(SideData::MasteringDisplayMetadata(
            MasteringDisplayMetadata::bt2020_1000nit(),
        ));
        map.insert(SideData::ContentLightLevel(ContentLightLevel {
            max_cll: 1200,
            max_fall: 500,
        }));
        map.insert(SideData::DisplayMatrix(
            DisplayMatrix::from_rotation_degrees(180),
        ));
        map.insert(SideData::ColorInfo(ColorInfo {
            primaries: ColorPrimaries::Bt2020,
            transfer: ColorTransfer::Smpte2084,
            matrix: ColorSpace::Bt2020Ncl,
            range: ColorRange::Limited,
        }));
        let valid = map.serialize();
        assert_eq!(SideDataMap::deserialize(&valid).unwrap(), map);

        // Truncated at every byte boundary from 0..len
        for cut in 0..valid.len() {
            assert!(
                SideDataMap::deserialize(&valid[..cut]).is_err(),
                "truncation at {cut}/{} unexpectedly succeeded",
                valid.len()
            );
        }

        // Helper to rewrite valid CRC32 trailer to test structural validators directly
        let resign = |mut pkt: Vec<u8>| -> Vec<u8> {
            let body_len = pkt.len() - 4;
            let crc = crc32_ieee(&pkt[..body_len]);
            pkt[body_len..].copy_from_slice(&crc.to_le_bytes());
            pkt
        };

        // Bit flips in magic (bytes 0..4)
        for i in 0..4 {
            let mut bad = valid.clone();
            bad[i] ^= 0x01;
            assert!(matches!(
                SideDataMap::deserialize(&bad),
                Err(Error::ChecksumMismatch { .. })
            ));
            let bad_resigned = resign(bad);
            assert!(matches!(
                SideDataMap::deserialize(&bad_resigned),
                Err(Error::BadMagic)
            ));
        }

        // Bit flip in version (byte 4)
        {
            let mut bad = valid.clone();
            bad[4] ^= 0x01;
            assert!(matches!(
                SideDataMap::deserialize(&bad),
                Err(Error::ChecksumMismatch { .. })
            ));
            let bad_resigned = resign(bad);
            assert!(matches!(
                SideDataMap::deserialize(&bad_resigned),
                Err(Error::UnsupportedVersion(_))
            ));
        }

        // Bit flips in entry count (bytes 5..7)
        for i in 5..7 {
            let mut bad = valid.clone();
            bad[i] ^= 0x01;
            assert!(matches!(
                SideDataMap::deserialize(&bad),
                Err(Error::ChecksumMismatch { .. })
            ));
            let bad_resigned = resign(bad);
            assert!(SideDataMap::deserialize(&bad_resigned).is_err());
        }

        // Bit flip in first entry payload length (bytes 8..12)
        for i in 8..12 {
            let mut bad = valid.clone();
            bad[i] ^= 0x01;
            assert!(matches!(
                SideDataMap::deserialize(&bad),
                Err(Error::ChecksumMismatch { .. })
            ));
            let bad_resigned = resign(bad);
            assert!(SideDataMap::deserialize(&bad_resigned).is_err());
        }

        // Bit flip in MasteringDisplayMetadata flags byte (byte 12)
        {
            let mut bad = valid.clone();
            bad[12] = 0x04; // invalid flags (> 0b11)
            assert!(matches!(
                SideDataMap::deserialize(&bad),
                Err(Error::ChecksumMismatch { .. })
            ));
            let bad_resigned = resign(bad);
            assert!(matches!(
                SideDataMap::deserialize(&bad_resigned),
                Err(Error::InvalidSideData(_))
            ));
        }

        // Bit flips in CRC32 trailer (last 4 bytes)
        for i in (valid.len() - 4)..valid.len() {
            let mut bad = valid.clone();
            bad[i] ^= 0x80;
            assert!(matches!(
                SideDataMap::deserialize(&bad),
                Err(Error::ChecksumMismatch { .. })
            ));
        }

        // Verify slice-by-4 CRC32 against known IEEE test vector "123456789"
        assert_eq!(crc32_ieee(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32_ieee(b""), 0x0000_0000);
        assert_eq!(crc32_ieee(b"a"), 0xE8B7_BE43);
        assert_eq!(crc32_ieee(b"ab"), 0x9E83_486D);
        assert_eq!(crc32_ieee(b"abc"), 0x3524_41C2);
    }

    #[test]
    fn display_matrix_edge_cases() {
        // 0, 90, 180, 270 (-90), -90
        let cases = [
            (0, 0.0),
            (90, 90.0),
            (180, 180.0),
            (270, -90.0),
            (-90, -90.0),
        ];
        for (input, expected) in cases {
            let m = DisplayMatrix::from_rotation_degrees(input);
            let got = m.rotation_degrees();
            assert!(
                (got - expected).abs() < 0.05,
                "input={input}: expected {expected}, got {got}"
            );
        }

        // Flips
        let h_flip = DisplayMatrix::identity().flip(true, false);
        assert!(h_flip.rotation_degrees().is_finite());
        assert!((h_flip.rotation_degrees() - 180.0).abs() < 0.05);

        let v_flip = DisplayMatrix::identity().flip(false, true);
        assert!(v_flip.rotation_degrees().is_finite());
        assert!(v_flip.rotation_degrees().abs() < 0.05);

        let hv_flip = DisplayMatrix::identity().flip(true, true);
        assert!(hv_flip.rotation_degrees().is_finite());
        assert!((hv_flip.rotation_degrees() - 180.0).abs() < 0.05);

        // Zero / singular matrices
        let zero = DisplayMatrix { entries: [0; 9] };
        assert_eq!(zero.rotation_degrees(), 0.0);

        let rank1_x = DisplayMatrix {
            entries: [1 << 16, 0, 0, 0, 0, 0, 0, 0, 1 << 30],
        };
        assert_eq!(rank1_x.rotation_degrees(), 0.0);

        let rank1_y = DisplayMatrix {
            entries: [0, 1 << 16, 0, 0, 1 << 16, 0, 0, 0, 1 << 30],
        };
        assert_eq!(rank1_y.rotation_degrees(), 0.0);

        // Collinear singular matrix (det == 0) must remain finite
        let collinear = DisplayMatrix {
            entries: [1 << 16, 1 << 16, 0, 1 << 16, 1 << 16, 0, 0, 0, 1 << 30],
        };
        assert!(collinear.rotation_degrees().is_finite());

        // Extreme i32::MIN values must not panic or produce NaN
        let extreme = DisplayMatrix {
            entries: [i32::MIN; 9],
        };
        assert!(extreme.rotation_degrees().is_finite());
        let flipped_extreme = extreme.flip(true, true);
        assert!(flipped_extreme.rotation_degrees().is_finite());
    }
}
