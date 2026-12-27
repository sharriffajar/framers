use std::sync::Arc;

use crate::error::{Error, Result};

pub const MAX_ALIGNMENT: usize = 4096;
pub const DEFAULT_ALIGNMENT: usize = 64;

pub fn validate_alignment(alignment: usize) -> Result<usize> {
    if alignment == 0 || !alignment.is_power_of_two() || alignment > MAX_ALIGNMENT {
        return Err(Error::InvalidAlignment(alignment));
    }
    Ok(alignment)
}

pub fn align_up(value: usize, alignment: usize) -> Result<usize> {
    let align = validate_alignment(alignment)?;
    let mask = align - 1;
    value
        .checked_add(mask)
        .map(|v| v & !mask)
        .ok_or(Error::Overflow("align_up"))
}

#[derive(Debug)]
struct AlignedBuffer {
    storage: Vec<u8>,
    start: usize,
    len: usize,
    alignment: usize,
}

impl AlignedBuffer {
    fn allocate(len: usize, alignment: usize) -> Result<Self> {
        let alignment = validate_alignment(alignment)?;
        let alloc_len = len
            .checked_add(alignment - 1)
            .ok_or(Error::Overflow("aligned buffer allocation"))?;
        let storage = vec![0u8; alloc_len];
        let base_addr = storage.as_ptr() as usize;
        let rem = base_addr % alignment;
        let start = if rem == 0 { 0 } else { alignment - rem };
        debug_assert!(start + len <= storage.len());
        Ok(Self {
            storage,
            start,
            len,
            alignment,
        })
    }

    fn duplicate(&self) -> Result<Self> {
        let mut copy = Self::allocate(self.len, self.alignment)?;
        copy.as_mut_slice().copy_from_slice(self.as_slice());
        Ok(copy)
    }

    fn as_slice(&self) -> &[u8] {
        &self.storage[self.start..self.start + self.len]
    }

    fn as_mut_slice(&mut self) -> &mut [u8] {
        &mut self.storage[self.start..self.start + self.len]
    }
}

#[derive(Debug, Clone)]
pub struct BufferRef {
    inner: Arc<AlignedBuffer>,
}

impl BufferRef {
    pub fn allocate(len: usize, alignment: usize) -> Result<Self> {
        Ok(Self {
            inner: Arc::new(AlignedBuffer::allocate(len, alignment)?),
        })
    }

    pub fn from_slice(data: &[u8], alignment: usize) -> Result<Self> {
        let mut buf = AlignedBuffer::allocate(data.len(), alignment)?;
        buf.as_mut_slice().copy_from_slice(data);
        Ok(Self {
            inner: Arc::new(buf),
        })
    }

    pub fn clone_ref(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }

    pub fn ref_count(&self) -> usize {
        Arc::strong_count(&self.inner)
    }

    pub fn is_unique(&self) -> bool {
        Arc::strong_count(&self.inner) == 1
    }

    pub fn len(&self) -> usize {
        self.inner.len
    }

    pub fn is_empty(&self) -> bool {
        self.inner.len == 0
    }

    pub fn alignment(&self) -> usize {
        self.inner.alignment
    }

    pub fn is_aligned(&self) -> bool {
        (self.as_slice().as_ptr() as usize) % self.inner.alignment == 0
    }

    pub fn ptr_id(&self) -> usize {
        self.as_slice().as_ptr() as usize
    }

    pub fn as_slice(&self) -> &[u8] {
        self.inner.as_slice()
    }

    /// Ensures this `BufferRef` has unique ownership.
    /// Returns `Ok(true)` if a copy-on-write duplication occurred, `Ok(false)` if already unique.
    pub fn make_writable(&mut self) -> Result<bool> {
        if Arc::strong_count(&self.inner) == 1 {
            return Ok(false);
        }
        let cloned = self.inner.duplicate()?;
        self.inner = Arc::new(cloned);
        Ok(true)
    }

    pub fn as_mut_slice(&mut self) -> Result<&mut [u8]> {
        self.make_writable()?;
        Ok(Arc::get_mut(&mut self.inner)
            .expect("buffer must be unique after make_writable")
            .as_mut_slice())
    }

    pub fn try_as_mut_slice(&mut self) -> Option<&mut [u8]> {
        Arc::get_mut(&mut self.inner).map(AlignedBuffer::as_mut_slice)
    }

    pub fn clear(&mut self) -> Result<()> {
        self.as_mut_slice()?.fill(0);
        Ok(())
    }
}
