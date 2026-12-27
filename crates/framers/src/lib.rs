#![forbid(unsafe_code)]

//! Safe Rust API facade for the `framers` AVFrame, Buffer Pool, and HDR Side Data engine.

pub use framers_core::*;

pub mod prelude {
    pub use framers_core::{
        compute_audio_layout, compute_video_layout, BufferPool, BufferRef, ChannelLayout,
        ColorInfo, ColorPrimaries, ColorRange, ColorSpace, ColorTransfer, ContentLightLevel,
        DisplayMatrix, Error, Frame, FrameKind, FrameLayout, FramePlanes, MasteringDisplayMetadata,
        PixelFormat, PoolHandle, PoolStats, Rational, Result, SampleFormat, SideData, SideDataKind,
        SideDataMap, SphericalMapping, SphericalProjection, Timecode, UserData, DEFAULT_ALIGNMENT,
    };
}
