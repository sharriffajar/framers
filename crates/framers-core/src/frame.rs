use crate::buffer::{BufferRef, DEFAULT_ALIGNMENT};
use crate::error::{Error, Result};
use crate::format::{
    compute_audio_layout, compute_video_layout, ChannelLayout, FrameLayout, PixelFormat,
    SampleFormat,
};
use crate::pool::{BufferPool, PoolHandle};
use crate::rational::Rational;
use crate::sidedata::SideDataMap;

#[derive(Debug, Clone)]
pub struct FramePlanes {
    buffer: BufferRef,
    layout: FrameLayout,
}

impl FramePlanes {
    pub fn from_buffer(buffer: BufferRef, layout: FrameLayout) -> Result<Self> {
        if buffer.len() < layout.total_bytes {
            return Err(Error::InvalidBufferSize {
                expected: layout.total_bytes,
                got: buffer.len(),
            });
        }
        Ok(Self { buffer, layout })
    }

    pub fn clone_ref(&self) -> Self {
        Self {
            buffer: self.buffer.clone_ref(),
            layout: self.layout.clone(),
        }
    }

    pub fn buffer(&self) -> &BufferRef {
        &self.buffer
    }

    pub fn into_buffer(self) -> BufferRef {
        self.buffer
    }

    pub fn layout(&self) -> &FrameLayout {
        &self.layout
    }

    pub fn plane_count(&self) -> usize {
        self.layout.planes.len()
    }

    pub fn stride(&self, index: usize) -> Option<usize> {
        self.layout.planes.get(index).map(|p| p.stride)
    }

    pub fn plane(&self, index: usize) -> Option<&[u8]> {
        let spec = self.layout.planes.get(index)?;
        Some(&self.buffer.as_slice()[spec.offset..spec.offset + spec.byte_len])
    }

    pub fn plane_mut(&mut self, index: usize) -> Result<&mut [u8]> {
        let count = self.layout.planes.len();
        let spec = self
            .layout
            .planes
            .get(index)
            .ok_or(Error::InvalidPlaneIndex { index, count })?;
        let (offset, len) = (spec.offset, spec.byte_len);
        let data = self.buffer.as_mut_slice()?;
        Ok(&mut data[offset..offset + len])
    }

    pub fn row(&self, plane_idx: usize, row: u32) -> Result<&[u8]> {
        let count = self.layout.planes.len();
        let spec = self
            .layout
            .planes
            .get(plane_idx)
            .ok_or(Error::InvalidPlaneIndex {
                index: plane_idx,
                count,
            })?;
        if row >= spec.height {
            return Err(Error::InvalidRowIndex {
                plane: plane_idx,
                row,
                height: spec.height,
            });
        }
        let start = spec.offset + (row as usize) * spec.stride;
        Ok(&self.buffer.as_slice()[start..start + spec.bytes_per_row])
    }

    pub fn row_mut(&mut self, plane_idx: usize, row: u32) -> Result<&mut [u8]> {
        let count = self.layout.planes.len();
        let spec = self
            .layout
            .planes
            .get(plane_idx)
            .ok_or(Error::InvalidPlaneIndex {
                index: plane_idx,
                count,
            })?;
        if row >= spec.height {
            return Err(Error::InvalidRowIndex {
                plane: plane_idx,
                row,
                height: spec.height,
            });
        }
        let start = spec.offset + (row as usize) * spec.stride;
        let end = start + spec.bytes_per_row;
        let data = self.buffer.as_mut_slice()?;
        Ok(&mut data[start..end])
    }

    pub fn make_writable(&mut self) -> Result<bool> {
        self.buffer.make_writable()
    }

    pub fn is_writable(&self) -> bool {
        self.buffer.is_unique()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoSpec {
    pub width: u32,
    pub height: u32,
    pub format: PixelFormat,
    pub alignment: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioSpec {
    pub sample_rate: u32,
    pub nb_samples: u32,
    pub channel_layout: ChannelLayout,
    pub format: SampleFormat,
    pub alignment: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameKind {
    Video(VideoSpec),
    Audio(AudioSpec),
}

#[derive(Debug, Clone)]
pub struct Frame {
    pub kind: FrameKind,
    pub pts: i64,
    pub dts: i64,
    pub duration: i64,
    pub time_base: Rational,
    pub key_frame: bool,
    pub planes: FramePlanes,
    pub side_data: SideDataMap,
    pool_handle: Option<PoolHandle>,
}

impl Frame {
    pub fn new_video(width: u32, height: u32, format: PixelFormat) -> Result<Self> {
        Self::new_video_aligned(width, height, format, DEFAULT_ALIGNMENT)
    }

    pub fn new_video_aligned(
        width: u32,
        height: u32,
        format: PixelFormat,
        alignment: usize,
    ) -> Result<Self> {
        let layout = compute_video_layout(width, height, format, alignment)?;
        let buffer = BufferRef::allocate(layout.total_bytes, alignment)?;
        let planes = FramePlanes::from_buffer(buffer, layout)?;
        Ok(Self {
            kind: FrameKind::Video(VideoSpec {
                width,
                height,
                format,
                alignment,
            }),
            pts: 0,
            dts: 0,
            duration: 0,
            time_base: Rational::new_unchecked(1, 90_000),
            key_frame: false,
            planes,
            side_data: SideDataMap::new(),
            pool_handle: None,
        })
    }

    pub fn new_video_from_pool(
        width: u32,
        height: u32,
        format: PixelFormat,
        alignment: usize,
        pool: &mut BufferPool,
    ) -> Result<Self> {
        let layout = compute_video_layout(width, height, format, alignment)?;
        if pool.buffer_size() < layout.total_bytes {
            return Err(Error::InvalidBufferSize {
                expected: layout.total_bytes,
                got: pool.buffer_size(),
            });
        }
        let (handle, buffer) = pool.acquire()?;
        let planes = FramePlanes::from_buffer(buffer, layout)?;
        Ok(Self {
            kind: FrameKind::Video(VideoSpec {
                width,
                height,
                format,
                alignment,
            }),
            pts: 0,
            dts: 0,
            duration: 0,
            time_base: Rational::new_unchecked(1, 90_000),
            key_frame: false,
            planes,
            side_data: SideDataMap::new(),
            pool_handle: Some(handle),
        })
    }

    pub fn new_audio(
        sample_rate: u32,
        nb_samples: u32,
        channel_layout: ChannelLayout,
        format: SampleFormat,
        alignment: usize,
    ) -> Result<Self> {
        if sample_rate == 0 {
            return Err(Error::InvalidAudioSpec {
                nb_samples,
                channels: channel_layout.channels(),
            });
        }
        let layout = compute_audio_layout(nb_samples, channel_layout, format, alignment)?;
        let buffer = BufferRef::allocate(layout.total_bytes, alignment)?;
        let planes = FramePlanes::from_buffer(buffer, layout)?;
        Ok(Self {
            kind: FrameKind::Audio(AudioSpec {
                sample_rate,
                nb_samples,
                channel_layout,
                format,
                alignment,
            }),
            pts: 0,
            dts: 0,
            duration: 0,
            time_base: Rational::new_unchecked(1, sample_rate as i64),
            key_frame: true,
            planes,
            side_data: SideDataMap::new(),
            pool_handle: None,
        })
    }

    /// Zero-copy reference-counted clone. Shares the underlying `BufferRef`.
    /// Note: the clone does NOT take ownership of the pool handle.
    pub fn clone_ref(&self) -> Self {
        Self {
            kind: self.kind,
            pts: self.pts,
            dts: self.dts,
            duration: self.duration,
            time_base: self.time_base,
            key_frame: self.key_frame,
            planes: self.planes.clone_ref(),
            side_data: self.side_data.clone(),
            pool_handle: None,
        }
    }

    pub fn is_writable(&self) -> bool {
        self.planes.is_writable()
    }

    pub fn make_writable(&mut self) -> Result<bool> {
        self.planes.make_writable()
    }

    pub fn ref_count(&self) -> usize {
        self.planes.buffer().ref_count()
    }

    pub fn pool_handle(&self) -> Option<PoolHandle> {
        self.pool_handle
    }

    pub fn return_to_pool(self, pool: &mut BufferPool) -> Result<()> {
        match self.pool_handle {
            Some(handle) => pool.release(handle, self.planes.into_buffer()),
            None => Err(Error::InvalidPoolHandle {
                index: u32::MAX,
                generation: 0,
            }),
        }
    }
}
