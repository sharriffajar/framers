use std::ffi::c_char;
use std::panic::{catch_unwind, AssertUnwindSafe};

use framers_core::{
    compute_video_layout, BufferPool, ContentLightLevel, DisplayMatrix, Error, Frame, PixelFormat,
    SideData, SideDataKind,
};

pub const FRAMERS_OK: i32 = 0;
pub const FRAMERS_ERR_NULL: i32 = -1;
pub const FRAMERS_ERR_INVALID: i32 = -2;
pub const FRAMERS_ERR_OOM: i32 = -3;
pub const FRAMERS_ERR_STALE: i32 = -4;
pub const FRAMERS_ERR_DOUBLE_FREE: i32 = -5;
pub const FRAMERS_ERR_PANIC: i32 = -99;

static VERSION_CSTR: &[u8] = b"0.1.0\0";

#[repr(C)]
pub struct FramersPoolStats {
    pub capacity: u64,
    pub max_capacity: u64,
    pub in_use: u64,
    pub free: u64,
    pub total_acquires: u64,
    pub total_releases: u64,
    pub fresh_allocs: u64,
    pub reuse_hits: u64,
    pub rejected_double_free: u64,
    pub rejected_stale: u64,
    pub oom_rejections: u64,
}

fn map_err(err: Error) -> i32 {
    match err {
        Error::PoolExhausted { .. } => FRAMERS_ERR_OOM,
        Error::StalePoolHandle { .. } => FRAMERS_ERR_STALE,
        Error::DoubleFreePoolHandle { .. } => FRAMERS_ERR_DOUBLE_FREE,
        _ => FRAMERS_ERR_INVALID,
    }
}

#[no_mangle]
pub extern "C" fn framers_version() -> *const c_char {
    VERSION_CSTR.as_ptr().cast()
}

/// # Safety
/// `out_bytes` must be a valid writable pointer or null.
#[no_mangle]
pub unsafe extern "C" fn framers_layout_total_bytes(
    width: u32,
    height: u32,
    format: u32,
    alignment: usize,
    out_bytes: *mut usize,
) -> i32 {
    if out_bytes.is_null() {
        return FRAMERS_ERR_NULL;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let Some(fmt) = PixelFormat::from_u32(format) else {
            return FRAMERS_ERR_INVALID;
        };
        match compute_video_layout(width, height, fmt, alignment) {
            Ok(layout) => {
                unsafe { *out_bytes = layout.total_bytes };
                FRAMERS_OK
            }
            Err(e) => map_err(e),
        }
    }))
    .unwrap_or(FRAMERS_ERR_PANIC)
}

#[no_mangle]
pub extern "C" fn framers_pool_new(
    buffer_size: usize,
    alignment: usize,
    max_capacity: usize,
) -> *mut BufferPool {
    catch_unwind(
        || match BufferPool::new(buffer_size, alignment, max_capacity) {
            Ok(pool) => Box::into_raw(Box::new(pool)),
            Err(_) => std::ptr::null_mut(),
        },
    )
    .unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// `pool` must be null or a pointer returned by `framers_pool_new`.
#[no_mangle]
pub unsafe extern "C" fn framers_pool_free(pool: *mut BufferPool) {
    if pool.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        drop(unsafe { Box::from_raw(pool) });
    }));
}

/// # Safety
/// `pool` and `out_stats` must be valid pointers or null.
#[no_mangle]
pub unsafe extern "C" fn framers_pool_stats(
    pool: *const BufferPool,
    out_stats: *mut FramersPoolStats,
) -> i32 {
    if pool.is_null() || out_stats.is_null() {
        return FRAMERS_ERR_NULL;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let s = unsafe { &*pool }.stats();
        unsafe {
            *out_stats = FramersPoolStats {
                capacity: s.capacity as u64,
                max_capacity: s.max_capacity as u64,
                in_use: s.in_use as u64,
                free: s.free as u64,
                total_acquires: s.total_acquires,
                total_releases: s.total_releases,
                fresh_allocs: s.fresh_allocs,
                reuse_hits: s.reuse_hits,
                rejected_double_free: s.rejected_double_free,
                rejected_stale: s.rejected_stale,
                oom_rejections: s.oom_rejections,
            };
        }
        FRAMERS_OK
    }))
    .unwrap_or(FRAMERS_ERR_PANIC)
}

#[no_mangle]
pub extern "C" fn framers_frame_new_video(
    width: u32,
    height: u32,
    format: u32,
    alignment: usize,
) -> *mut Frame {
    catch_unwind(|| {
        let fmt = PixelFormat::from_u32(format)?;
        Frame::new_video_aligned(width, height, fmt, alignment)
            .ok()
            .map(|f| Box::into_raw(Box::new(f)))
    })
    .ok()
    .flatten()
    .unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// `pool` must be a valid pointer returned by `framers_pool_new` or null.
#[no_mangle]
pub unsafe extern "C" fn framers_frame_new_video_pooled(
    width: u32,
    height: u32,
    format: u32,
    alignment: usize,
    pool: *mut BufferPool,
) -> *mut Frame {
    if pool.is_null() {
        return std::ptr::null_mut();
    }
    catch_unwind(AssertUnwindSafe(|| {
        let fmt = PixelFormat::from_u32(format)?;
        let pool_ref = unsafe { &mut *pool };
        Frame::new_video_from_pool(width, height, fmt, alignment, pool_ref)
            .ok()
            .map(|f| Box::into_raw(Box::new(f)))
    }))
    .ok()
    .flatten()
    .unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// `frame` must be null or a valid pointer to a `Frame`.
#[no_mangle]
pub unsafe extern "C" fn framers_frame_clone_ref(frame: *const Frame) -> *mut Frame {
    if frame.is_null() {
        return std::ptr::null_mut();
    }
    catch_unwind(AssertUnwindSafe(|| {
        Box::into_raw(Box::new(unsafe { &*frame }.clone_ref()))
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// `frame` must be null or a pointer returned by a `framers_frame_*` constructor.
#[no_mangle]
pub unsafe extern "C" fn framers_frame_free(frame: *mut Frame) {
    if frame.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        drop(unsafe { Box::from_raw(frame) });
    }));
}

/// # Safety
/// `frame` and `pool` must be valid pointers or null. Consumes `frame` if non-null.
#[no_mangle]
pub unsafe extern "C" fn framers_frame_return_to_pool(
    frame: *mut Frame,
    pool: *mut BufferPool,
) -> i32 {
    if frame.is_null() || pool.is_null() {
        return FRAMERS_ERR_NULL;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let f = unsafe { *Box::from_raw(frame) };
        let p = unsafe { &mut *pool };
        match f.return_to_pool(p) {
            Ok(()) => FRAMERS_OK,
            Err(e) => map_err(e),
        }
    }))
    .unwrap_or(FRAMERS_ERR_PANIC)
}

/// # Safety
/// `frame` must be null or a valid mutable pointer to a `Frame`.
#[no_mangle]
pub unsafe extern "C" fn framers_frame_make_writable(frame: *mut Frame) -> i32 {
    if frame.is_null() {
        return FRAMERS_ERR_NULL;
    }
    catch_unwind(AssertUnwindSafe(|| {
        match unsafe { &mut *frame }.make_writable() {
            Ok(true) => 1,
            Ok(false) => 0,
            Err(e) => map_err(e),
        }
    }))
    .unwrap_or(FRAMERS_ERR_PANIC)
}

/// # Safety
/// `frame` must be null or a valid pointer to a `Frame`.
#[no_mangle]
pub unsafe extern "C" fn framers_frame_is_writable(frame: *const Frame) -> i32 {
    if frame.is_null() {
        return FRAMERS_ERR_NULL;
    }
    catch_unwind(AssertUnwindSafe(|| {
        i32::from(unsafe { &*frame }.is_writable())
    }))
    .unwrap_or(FRAMERS_ERR_PANIC)
}

/// # Safety
/// `frame` must be null or a valid pointer to a `Frame`.
#[no_mangle]
pub unsafe extern "C" fn framers_frame_ref_count(frame: *const Frame) -> usize {
    if frame.is_null() {
        return 0;
    }
    catch_unwind(AssertUnwindSafe(|| unsafe { &*frame }.ref_count())).unwrap_or(0)
}

/// # Safety
/// `frame` must be null or a valid pointer to a `Frame`.
#[no_mangle]
pub unsafe extern "C" fn framers_frame_plane_count(frame: *const Frame) -> usize {
    if frame.is_null() {
        return 0;
    }
    catch_unwind(AssertUnwindSafe(|| unsafe { &*frame }.planes.plane_count())).unwrap_or(0)
}

/// # Safety
/// `frame` must be null or a valid pointer to a `Frame`.
#[no_mangle]
pub unsafe extern "C" fn framers_frame_plane_stride(
    frame: *const Frame,
    plane_index: usize,
) -> usize {
    if frame.is_null() {
        return 0;
    }
    catch_unwind(AssertUnwindSafe(|| {
        unsafe { &*frame }.planes.stride(plane_index).unwrap_or(0)
    }))
    .unwrap_or(0)
}

/// # Safety
/// `frame` must be null or a valid mutable pointer to a `Frame`.
#[no_mangle]
pub unsafe extern "C" fn framers_frame_set_cll(
    frame: *mut Frame,
    max_cll: u32,
    max_fall: u32,
) -> i32 {
    if frame.is_null() {
        return FRAMERS_ERR_NULL;
    }
    catch_unwind(AssertUnwindSafe(|| {
        unsafe { &mut *frame }
            .side_data
            .insert(SideData::ContentLightLevel(ContentLightLevel {
                max_cll,
                max_fall,
            }));
        FRAMERS_OK
    }))
    .unwrap_or(FRAMERS_ERR_PANIC)
}

/// # Safety
/// All pointers must be valid or null.
#[no_mangle]
pub unsafe extern "C" fn framers_frame_get_cll(
    frame: *const Frame,
    out_max_cll: *mut u32,
    out_max_fall: *mut u32,
) -> i32 {
    if frame.is_null() || out_max_cll.is_null() || out_max_fall.is_null() {
        return FRAMERS_ERR_NULL;
    }
    catch_unwind(AssertUnwindSafe(|| {
        match unsafe { &*frame }
            .side_data
            .get(SideDataKind::ContentLightLevel)
        {
            Some(SideData::ContentLightLevel(cll)) => {
                unsafe {
                    *out_max_cll = cll.max_cll;
                    *out_max_fall = cll.max_fall;
                }
                FRAMERS_OK
            }
            _ => FRAMERS_ERR_INVALID,
        }
    }))
    .unwrap_or(FRAMERS_ERR_PANIC)
}

/// # Safety
/// `frame` must be null or a valid mutable pointer to a `Frame`.
#[no_mangle]
pub unsafe extern "C" fn framers_frame_set_display_matrix_rotation(
    frame: *mut Frame,
    degrees: i32,
) -> i32 {
    if frame.is_null() {
        return FRAMERS_ERR_NULL;
    }
    catch_unwind(AssertUnwindSafe(|| {
        unsafe { &mut *frame }
            .side_data
            .insert(SideData::DisplayMatrix(
                DisplayMatrix::from_rotation_degrees(degrees),
            ));
        FRAMERS_OK
    }))
    .unwrap_or(FRAMERS_ERR_PANIC)
}

/// Writes the JSON representation of the frame's side data into `buf` (NUL-terminated).
/// Returns the required byte length (excluding NUL), or 0 on null frame/panic.
/// # Safety
/// If `buf` is non-null, it must be writable for `cap` bytes.
#[no_mangle]
pub unsafe extern "C" fn framers_frame_side_data_json(
    frame: *const Frame,
    buf: *mut c_char,
    cap: usize,
) -> usize {
    if frame.is_null() {
        return 0;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let json = unsafe { &*frame }.side_data.to_json();
        let bytes = json.as_bytes();
        if !buf.is_null() && cap > 0 {
            let copy_len = bytes.len().min(cap - 1);
            unsafe {
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), buf.cast::<u8>(), copy_len);
                *buf.add(copy_len) = 0;
            }
        }
        bytes.len()
    }))
    .unwrap_or(0)
}
