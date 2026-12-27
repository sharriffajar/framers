use crate::buffer::{align_up, validate_alignment};
use crate::error::{Error, Result};

/// Maximum allowed width or height before layout calculation rejects the frame.
pub const MAX_DIMENSION: u32 = 1 << 18;
/// Maximum allowed total frame buffer size (1 GiB).
pub const MAX_FRAME_BYTES: usize = 1 << 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum PixelFormat {
    Yuv420p = 0,
    Yuv422p = 1,
    Yuv444p = 2,
    Nv12 = 3,
    P010le = 4,
    Rgb24 = 5,
    Rgba8 = 6,
    Rgbaf32 = 7,
}

impl PixelFormat {
    pub const ALL: [Self; 8] = [
        Self::Yuv420p,
        Self::Yuv422p,
        Self::Yuv444p,
        Self::Nv12,
        Self::P010le,
        Self::Rgb24,
        Self::Rgba8,
        Self::Rgbaf32,
    ];

    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Yuv420p),
            1 => Some(Self::Yuv422p),
            2 => Some(Self::Yuv444p),
            3 => Some(Self::Nv12),
            4 => Some(Self::P010le),
            5 => Some(Self::Rgb24),
            6 => Some(Self::Rgba8),
            7 => Some(Self::Rgbaf32),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Yuv420p => "yuv420p",
            Self::Yuv422p => "yuv422p",
            Self::Yuv444p => "yuv444p",
            Self::Nv12 => "nv12",
            Self::P010le => "p010le",
            Self::Rgb24 => "rgb24",
            Self::Rgba8 => "rgba8",
            Self::Rgbaf32 => "rgbaf32",
        }
    }

    pub const fn plane_count(self) -> usize {
        match self {
            Self::Yuv420p | Self::Yuv422p | Self::Yuv444p => 3,
            Self::Nv12 | Self::P010le => 2,
            Self::Rgb24 | Self::Rgba8 | Self::Rgbaf32 => 1,
        }
    }

    pub const fn bit_depth(self) -> u8 {
        match self {
            Self::P010le => 10,
            Self::Rgbaf32 => 32,
            _ => 8,
        }
    }

    pub const fn is_planar(self) -> bool {
        self.plane_count() > 1
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum SampleFormat {
    U8 = 0,
    S16 = 1,
    S32 = 2,
    F32 = 3,
    F64 = 4,
    S16p = 5,
    S32p = 6,
    F32p = 7,
    F64p = 8,
}

impl SampleFormat {
    pub const fn bytes_per_sample(self) -> usize {
        match self {
            Self::U8 => 1,
            Self::S16 | Self::S16p => 2,
            Self::S32 | Self::F32 | Self::S32p | Self::F32p => 4,
            Self::F64 | Self::F64p => 8,
        }
    }

    pub const fn is_planar(self) -> bool {
        matches!(self, Self::S16p | Self::S32p | Self::F32p | Self::F64p)
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::U8 => "u8",
            Self::S16 => "s16",
            Self::S32 => "s32",
            Self::F32 => "f32",
            Self::F64 => "f64",
            Self::S16p => "s16p",
            Self::S32p => "s32p",
            Self::F32p => "f32p",
            Self::F64p => "f64p",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChannelLayout {
    Mono,
    Stereo,
    Surround51,
    Surround71,
    Custom(u16),
}

impl ChannelLayout {
    pub const fn channels(self) -> u16 {
        match self {
            Self::Mono => 1,
            Self::Stereo => 2,
            Self::Surround51 => 6,
            Self::Surround71 => 8,
            Self::Custom(c) => c,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaneSpec {
    pub width: u32,
    pub height: u32,
    pub bytes_per_row: usize,
    pub stride: usize,
    pub offset: usize,
    pub byte_len: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameLayout {
    pub alignment: usize,
    pub planes: Vec<PlaneSpec>,
    pub total_bytes: usize,
}

fn div_ceil_u32(a: u32, b: u32) -> u32 {
    a.div_ceil(b)
}

pub fn compute_video_layout(
    width: u32,
    height: u32,
    format: PixelFormat,
    alignment: usize,
) -> Result<FrameLayout> {
    if width == 0 || height == 0 || width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(Error::InvalidDimension { width, height });
    }
    let alignment = validate_alignment(alignment)?;

    let w_half = div_ceil_u32(width, 2);
    let h_half = div_ceil_u32(height, 2);

    // (plane_width, plane_height, bytes_per_sample_or_pixel_unit)
    let raw_planes: Vec<(u32, u32, usize)> = match format {
        PixelFormat::Yuv420p => vec![(width, height, 1), (w_half, h_half, 1), (w_half, h_half, 1)],
        PixelFormat::Yuv422p => vec![(width, height, 1), (w_half, height, 1), (w_half, height, 1)],
        PixelFormat::Yuv444p => vec![(width, height, 1), (width, height, 1), (width, height, 1)],
        PixelFormat::Nv12 => vec![(width, height, 1), (w_half, h_half, 2)],
        PixelFormat::P010le => vec![(width, height, 2), (w_half, h_half, 4)],
        PixelFormat::Rgb24 => vec![(width, height, 3)],
        PixelFormat::Rgba8 => vec![(width, height, 4)],
        PixelFormat::Rgbaf32 => vec![(width, height, 16)],
    };

    let mut planes = Vec::with_capacity(raw_planes.len());
    let mut total_bytes: usize = 0;

    for (pw, ph, bpp) in raw_planes {
        let bytes_per_row = (pw as usize)
            .checked_mul(bpp)
            .ok_or(Error::Overflow("plane row size"))?;
        let stride = align_up(bytes_per_row, alignment)?;
        let byte_len = stride
            .checked_mul(ph as usize)
            .ok_or(Error::Overflow("plane byte length"))?;
        let offset = align_up(total_bytes, alignment)?;
        total_bytes = offset
            .checked_add(byte_len)
            .ok_or(Error::Overflow("total frame size"))?;
        if total_bytes > MAX_FRAME_BYTES {
            return Err(Error::FrameTooLarge {
                requested: total_bytes,
                max: MAX_FRAME_BYTES,
            });
        }
        planes.push(PlaneSpec {
            width: pw,
            height: ph,
            bytes_per_row,
            stride,
            offset,
            byte_len,
        });
    }

    Ok(FrameLayout {
        alignment,
        planes,
        total_bytes,
    })
}

pub fn compute_audio_layout(
    nb_samples: u32,
    layout: ChannelLayout,
    format: SampleFormat,
    alignment: usize,
) -> Result<FrameLayout> {
    let channels = layout.channels();
    if nb_samples == 0 || channels == 0 || channels > 256 {
        return Err(Error::InvalidAudioSpec {
            nb_samples,
            channels,
        });
    }
    let alignment = validate_alignment(alignment)?;
    let bps = format.bytes_per_sample();

    let (plane_count, row_bytes) = if format.is_planar() {
        let rb = (nb_samples as usize)
            .checked_mul(bps)
            .ok_or(Error::Overflow("audio plane row size"))?;
        (channels as usize, rb)
    } else {
        let rb = (nb_samples as usize)
            .checked_mul(channels as usize)
            .and_then(|v| v.checked_mul(bps))
            .ok_or(Error::Overflow("audio interleaved buffer size"))?;
        (1usize, rb)
    };

    let stride = align_up(row_bytes, alignment)?;
    let mut planes = Vec::with_capacity(plane_count);
    let mut total_bytes: usize = 0;

    for _ in 0..plane_count {
        let offset = align_up(total_bytes, alignment)?;
        total_bytes = offset
            .checked_add(stride)
            .ok_or(Error::Overflow("total audio frame size"))?;
        if total_bytes > MAX_FRAME_BYTES {
            return Err(Error::FrameTooLarge {
                requested: total_bytes,
                max: MAX_FRAME_BYTES,
            });
        }
        planes.push(PlaneSpec {
            width: nb_samples,
            height: 1,
            bytes_per_row: row_bytes,
            stride,
            offset,
            byte_len: stride,
        });
    }

    Ok(FrameLayout {
        alignment,
        planes,
        total_bytes,
    })
}
