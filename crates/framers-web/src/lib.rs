use std::sync::Mutex;

use framers_core::{
    compute_video_layout, BufferPool, ColorInfo, ColorPrimaries, ColorRange, ColorSpace,
    ColorTransfer, ContentLightLevel, DisplayMatrix, MasteringDisplayMetadata, PixelFormat,
    SideData, SideDataMap,
};

struct WebState {
    pool: Option<BufferPool>,
    active_handles: Vec<(framers_core::PoolHandle, framers_core::BufferRef)>,
    last_json: Vec<u8>,
}

static STATE: Mutex<WebState> = Mutex::new(WebState {
    pool: None,
    active_handles: Vec::new(),
    last_json: Vec::new(),
});

#[no_mangle]
pub extern "C" fn web_pool_init(max_capacity: u32, width: u32, height: u32, format: u32) -> i32 {
    let Some(fmt) = PixelFormat::from_u32(format) else {
        return -1;
    };
    let Ok(layout) = compute_video_layout(width, height, fmt, 64) else {
        return -2;
    };
    let Ok(pool) = BufferPool::new(layout.total_bytes, 64, max_capacity as usize) else {
        return -3;
    };
    let mut s = STATE.lock().unwrap();
    s.active_handles.clear();
    s.pool = Some(pool);
    layout.total_bytes as i32
}

#[no_mangle]
pub extern "C" fn web_pool_acquire() -> i32 {
    let mut s = STATE.lock().unwrap();
    let Some(pool) = s.pool.as_mut() else {
        return -1;
    };
    match pool.acquire() {
        Ok(item) => {
            let gen = item.0.generation() as i32;
            s.active_handles.push(item);
            gen
        }
        Err(_) => -2,
    }
}

#[no_mangle]
pub extern "C" fn web_pool_release() -> i32 {
    let mut s = STATE.lock().unwrap();
    let Some(item) = s.active_handles.pop() else {
        return -1;
    };
    let Some(pool) = s.pool.as_mut() else {
        return -2;
    };
    match pool.release(item.0, item.1) {
        Ok(()) => 0,
        Err(_) => -3,
    }
}

#[no_mangle]
pub extern "C" fn web_pool_stat(kind: u32) -> u32 {
    let s = STATE.lock().unwrap();
    let Some(pool) = s.pool.as_ref() else {
        return 0;
    };
    let st = pool.stats();
    match kind {
        0 => st.capacity as u32,
        1 => st.max_capacity as u32,
        2 => st.in_use as u32,
        3 => st.free as u32,
        4 => st.total_acquires as u32,
        5 => st.reuse_hits as u32,
        6 => st.fresh_allocs as u32,
        7 => st.oom_rejections as u32,
        _ => 0,
    }
}

#[no_mangle]
pub extern "C" fn web_build_hdr_json(max_cll: u32, max_fall: u32, rotation_deg: i32) -> u32 {
    let mut map = SideDataMap::new();
    map.insert(SideData::MasteringDisplayMetadata(
        MasteringDisplayMetadata::bt2020_1000nit(),
    ));
    map.insert(SideData::ContentLightLevel(ContentLightLevel {
        max_cll,
        max_fall,
    }));
    map.insert(SideData::DisplayMatrix(
        DisplayMatrix::from_rotation_degrees(rotation_deg),
    ));
    map.insert(SideData::ColorInfo(ColorInfo {
        primaries: ColorPrimaries::Bt2020,
        transfer: ColorTransfer::Smpte2084,
        matrix: ColorSpace::Bt2020Ncl,
        range: ColorRange::Limited,
    }));
    let json = map.to_json();
    let mut s = STATE.lock().unwrap();
    s.last_json = json.into_bytes();
    s.last_json.len() as u32
}

#[no_mangle]
pub extern "C" fn web_json_ptr() -> *const u8 {
    let s = STATE.lock().unwrap();
    s.last_json.as_ptr()
}

#[no_mangle]
pub extern "C" fn web_json_len() -> u32 {
    let s = STATE.lock().unwrap();
    s.last_json.len() as u32
}
