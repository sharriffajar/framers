use std::sync::atomic::{AtomicU64, Ordering};

use crate::buffer::{validate_alignment, BufferRef};
use crate::error::{Error, Result};

static NEXT_POOL_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PoolHandle {
    pool_id: u64,
    index: u32,
    generation: u64,
}

impl PoolHandle {
    pub const fn pool_id(self) -> u64 {
        self.pool_id
    }

    pub const fn index(self) -> u32 {
        self.index
    }

    pub const fn generation(self) -> u64 {
        self.generation
    }

    /// Constructs a synthetic handle (useful for negative/fuzz tests).
    pub const fn raw(pool_id: u64, index: u32, generation: u64) -> Self {
        Self {
            pool_id,
            index,
            generation,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PoolStats {
    pub pool_id: u64,
    pub buffer_size: usize,
    pub alignment: usize,
    pub capacity: usize,
    pub max_capacity: usize,
    pub in_use: usize,
    pub free: usize,
    pub total_acquires: u64,
    pub total_releases: u64,
    pub fresh_allocs: u64,
    pub reuse_hits: u64,
    pub cow_discards: u64,
    pub rejected_double_free: u64,
    pub rejected_stale: u64,
    pub rejected_invalid: u64,
    pub oom_rejections: u64,
}

impl PoolStats {
    pub fn reuse_ratio(&self) -> f64 {
        if self.total_acquires == 0 {
            0.0
        } else {
            self.reuse_hits as f64 / self.total_acquires as f64
        }
    }

    pub fn reuse_percent(&self) -> f64 {
        self.reuse_ratio() * 100.0
    }
}

#[derive(Debug)]
struct Slot {
    generation: u64,
    in_use: bool,
    buffer: Option<BufferRef>,
}

/// O(1) free-list buffer pool with generation-checked slot handles
/// and bounded max-capacity OOM backpressure.
#[derive(Debug)]
pub struct BufferPool {
    pool_id: u64,
    buffer_size: usize,
    alignment: usize,
    max_capacity: usize,
    slots: Vec<Slot>,
    free_list: Vec<u32>,
    in_use: usize,
    total_acquires: u64,
    total_releases: u64,
    fresh_allocs: u64,
    reuse_hits: u64,
    cow_discards: u64,
    rejected_double_free: u64,
    rejected_stale: u64,
    rejected_invalid: u64,
    oom_rejections: u64,
}

impl BufferPool {
    pub fn new(buffer_size: usize, alignment: usize, max_capacity: usize) -> Result<Self> {
        let alignment = validate_alignment(alignment)?;
        if max_capacity == 0 || max_capacity > u32::MAX as usize {
            return Err(Error::InvalidPoolCapacity(max_capacity));
        }
        Ok(Self {
            pool_id: NEXT_POOL_ID.fetch_add(1, Ordering::Relaxed),
            buffer_size,
            alignment,
            max_capacity,
            slots: Vec::new(),
            free_list: Vec::new(),
            in_use: 0,
            total_acquires: 0,
            total_releases: 0,
            fresh_allocs: 0,
            reuse_hits: 0,
            cow_discards: 0,
            rejected_double_free: 0,
            rejected_stale: 0,
            rejected_invalid: 0,
            oom_rejections: 0,
        })
    }

    pub fn pool_id(&self) -> u64 {
        self.pool_id
    }

    pub fn buffer_size(&self) -> usize {
        self.buffer_size
    }

    pub fn alignment(&self) -> usize {
        self.alignment
    }

    pub fn max_capacity(&self) -> usize {
        self.max_capacity
    }

    #[inline]
    pub fn acquire(&mut self) -> Result<(PoolHandle, BufferRef)> {
        if let Some(index) = self.free_list.pop() {
            let Some(slot) = self.slots.get_mut(index as usize) else {
                self.rejected_invalid += 1;
                return Err(Error::InvalidPoolHandle {
                    index,
                    generation: 0,
                });
            };
            debug_assert!(!slot.in_use);
            let generation = slot.generation.wrapping_add(1).max(1);
            slot.generation = generation;
            slot.in_use = true;

            let buf = if let Some(b) = slot.buffer.take() {
                debug_assert!(b.is_unique());
                debug_assert_eq!(b.len(), self.buffer_size);
                debug_assert_eq!(b.alignment(), self.alignment);
                self.reuse_hits += 1;
                b
            } else {
                self.fresh_allocs += 1;
                BufferRef::allocate(self.buffer_size, self.alignment)?
            };

            self.in_use += 1;
            self.total_acquires += 1;
            return Ok((
                PoolHandle {
                    pool_id: self.pool_id,
                    index,
                    generation,
                },
                buf,
            ));
        }

        self.acquire_new_slot()
    }

    #[cold]
    fn acquire_new_slot(&mut self) -> Result<(PoolHandle, BufferRef)> {
        if self.slots.len() >= self.max_capacity {
            self.oom_rejections += 1;
            return Err(Error::PoolExhausted {
                max_capacity: self.max_capacity,
            });
        }

        let buf = BufferRef::allocate(self.buffer_size, self.alignment)?;
        let index = self.slots.len() as u32;
        let generation = 1;
        self.slots.push(Slot {
            generation,
            in_use: true,
            buffer: None,
        });
        self.in_use += 1;
        self.total_acquires += 1;
        self.fresh_allocs += 1;

        Ok((
            PoolHandle {
                pool_id: self.pool_id,
                index,
                generation,
            },
            buf,
        ))
    }

    #[inline]
    pub fn release(&mut self, handle: PoolHandle, buffer: BufferRef) -> Result<()> {
        if handle.pool_id != self.pool_id {
            self.rejected_invalid += 1;
            return Err(Error::PoolMismatch {
                expected: self.pool_id,
                got: handle.pool_id,
            });
        }
        let Some(slot) = self.slots.get_mut(handle.index as usize) else {
            self.rejected_invalid += 1;
            return Err(Error::InvalidPoolHandle {
                index: handle.index,
                generation: handle.generation,
            });
        };
        if buffer.len() != self.buffer_size {
            self.rejected_invalid += 1;
            return Err(Error::InvalidBufferSize {
                expected: self.buffer_size,
                got: buffer.len(),
            });
        }
        if !slot.in_use {
            self.rejected_double_free += 1;
            return Err(Error::DoubleFreePoolHandle {
                index: handle.index,
                generation: handle.generation,
            });
        }
        if slot.generation != handle.generation {
            self.rejected_stale += 1;
            return Err(Error::StalePoolHandle {
                index: handle.index,
                expected: slot.generation,
                got: handle.generation,
            });
        }

        slot.in_use = false;
        if buffer.is_unique() && buffer.alignment() == self.alignment {
            slot.buffer = Some(buffer);
        } else {
            // Buffer is still aliased via COW clone_ref(); do not recycle shared backing.
            slot.buffer = None;
            self.cow_discards += 1;
        }
        self.free_list.push(handle.index);
        self.in_use -= 1;
        self.total_releases += 1;
        Ok(())
    }

    /// Release a slot handle without returning a buffer (e.g., if caller dropped it).
    pub fn release_handle_only(&mut self, handle: PoolHandle) -> Result<()> {
        if handle.pool_id != self.pool_id {
            self.rejected_invalid += 1;
            return Err(Error::PoolMismatch {
                expected: self.pool_id,
                got: handle.pool_id,
            });
        }
        let idx = handle.index as usize;
        if idx >= self.slots.len() {
            self.rejected_invalid += 1;
            return Err(Error::InvalidPoolHandle {
                index: handle.index,
                generation: handle.generation,
            });
        }
        let slot = &mut self.slots[idx];
        if !slot.in_use {
            self.rejected_double_free += 1;
            return Err(Error::DoubleFreePoolHandle {
                index: handle.index,
                generation: handle.generation,
            });
        }
        if slot.generation != handle.generation {
            self.rejected_stale += 1;
            return Err(Error::StalePoolHandle {
                index: handle.index,
                expected: slot.generation,
                got: handle.generation,
            });
        }
        slot.in_use = false;
        slot.buffer = None;
        self.free_list.push(handle.index);
        self.in_use -= 1;
        self.total_releases += 1;
        Ok(())
    }

    pub fn stats(&self) -> PoolStats {
        PoolStats {
            pool_id: self.pool_id,
            buffer_size: self.buffer_size,
            alignment: self.alignment,
            capacity: self.slots.len(),
            max_capacity: self.max_capacity,
            in_use: self.in_use,
            free: self.free_list.len(),
            total_acquires: self.total_acquires,
            total_releases: self.total_releases,
            fresh_allocs: self.fresh_allocs,
            reuse_hits: self.reuse_hits,
            cow_discards: self.cow_discards,
            rejected_double_free: self.rejected_double_free,
            rejected_stale: self.rejected_stale,
            rejected_invalid: self.rejected_invalid,
            oom_rejections: self.oom_rejections,
        }
    }
}
