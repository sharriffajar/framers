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
}
