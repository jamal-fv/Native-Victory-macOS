//! FidelityFX loader exports served by system MetalFX on macOS.
#![allow(non_snake_case)]
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use crate::{HleModule, hle_export};

const OK: u32 = 0;
const UNKNOWN_TYPE: u32 = 2;
const NO_PROVIDER: u32 = 4;
const PARAMETER: u32 = 6;

const CREATE_UPSCALE: u64 = 0x1_0000;
const DISPATCH_UPSCALE: u64 = 0x1_0001;
const GET_PROVIDER_VERSION: u64 = 6;
const PHASE_COUNT: u64 = 0x1_0004;
const JITTER_OFFSET: u64 = 0x1_0005;
const MEMORY_USAGE: u64 = 0x1_0008;
const CREATE_VERSION: u64 = 0x1_000b;

const FLAG_DEPTH_INVERTED: u32 = 1 << 3;
const FLAG_AUTO_EXPOSURE: u32 = 1 << 5;

static ENABLED: AtomicBool = AtomicBool::new(false);
static NEXT_ID: AtomicUsize = AtomicUsize::new(1);

#[repr(C)]
#[derive(Clone, Copy)]
struct Header {
    kind: u64,
    next: *mut Header,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CreateUpscale {
    header: Header,
    flags: u32,
    max_render: [u32; 2],
    max_output: [u32; 2],
    message: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Resource {
    resource: *mut c_void,
    description: [u32; 8],
    state: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct DispatchUpscale {
    header: Header,
    list: *mut c_void,
    resources: [Resource; 7],
    rest: [u32; 18],
}

const _: () = assert!(size_of::<CreateUpscale>() == 0x30);
const _: () = assert!(size_of::<Resource>() == 0x30);
const _: () = assert!(size_of::<DispatchUpscale>() == 0x1b0);

#[repr(C)]
struct ProviderVersion {
    header: Header,
    id: u64,
    name: *const i8,
}

#[repr(C)]
struct PhaseCount {
    header: Header,
    render_width: u32,
    output_width: u32,
    count: *mut i32,
}

#[repr(C)]
struct JitterOffset {
    header: Header,
    index: i32,
    phases: i32,
    x: *mut f32,
    y: *mut f32,
}

#[repr(C)]
struct MemoryUsage {
    header: Header,
    usage: *mut [u64; 2],
}

struct Context {
    flags: u32,
    max_render: [u32; 2],
    max_output: [u32; 2],
}

static CONTEXTS: OnceLock<Mutex<HashMap<usize, Context>>> = OnceLock::new();

fn contexts() -> &'static Mutex<HashMap<usize, Context>> {
    CONTEXTS.get_or_init(|| Mutex::new(HashMap::new()))
}

macro_rules! once {
    ($level:ident, $($arg:tt)*) => {{
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| tracing::$level!($($arg)*));
    }};
}

/// Enable MetalFX HLE for the FidelityFX loader (call before the import registry is used).
pub fn enable() {
    if std::env::var_os("VICTORY_NO_METALFX").is_some_and(|v| v == "1") {
        tracing::info!("VICTORY_NO_METALFX=1: lifted FidelityFX DLLs run");
        return;
    }
    ENABLED.store(true, Ordering::SeqCst);
    tracing::info!("FidelityFX: MetalFX temporal scaler serves the title's upscaler");
}

pub fn serving() -> bool {
    ENABLED.load(Ordering::SeqCst)
}

fn f32s(rest: &[u32; 18], i: usize) -> f32 {
    f32::from_bits(rest[i])
}

fn halton(index: u32, base: u32) -> f32 {
    let mut f = 1.0;
    let mut r = 0.0;
    let mut i = index;
    while i > 0 {
        f /= base as f32;
        r += f * (i % base) as f32;
        i /= base;
    }
    r
}

fn phase_count(render_w: u32, output_w: u32) -> i32 {
    let scale = (output_w as f32 / render_w.max(1) as f32).max(1.0);
    (8.0 * scale * scale).ceil() as i32
}

fn jitter(index: i32, phases: i32) -> (f32, f32) {
    let i = (index.rem_euclid(phases.max(1)) + 1) as u32;
    (halton(i, 2) - 0.5, halton(i, 3) - 0.5)
}

extern "C" fn ffxCreateContext(
    context: *mut *mut c_void,
    desc: *mut Header,
    _memory: *const c_void,
) -> u32 {
    if !serving() {
        return NO_PROVIDER;
    }
    if context.is_null() || desc.is_null() {
        return PARAMETER;
    }
    let kind = unsafe { (*desc).kind };
    if kind != CREATE_UPSCALE {
        once!(
            warn,
            kind = format_args!("{kind:#x}"),
            "FidelityFX/MetalFX: only the upscaler is served; another effect was refused"
        );
        return NO_PROVIDER;
    }
    let upscale = unsafe { desc.cast::<CreateUpscale>().read() };
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    contexts().lock().unwrap_or_else(|e| e.into_inner()).insert(
        id,
        Context {
            flags: upscale.flags,
            max_render: upscale.max_render,
            max_output: upscale.max_output,
        },
    );
    unsafe { *context = id as *mut c_void };
    tracing::info!(
        id,
        render = ?upscale.max_render,
        output = ?upscale.max_output,
        flags = format_args!("{:#x}", upscale.flags),
        "FidelityFX: MetalFX upscaler context"
    );
    OK
}

extern "C" fn ffxDestroyContext(context: *mut *mut c_void, _memory: *const c_void) -> u32 {
    if context.is_null() {
        return PARAMETER;
    }
    let id = unsafe { *context as usize };
    contexts().lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
    victory_gpu::native::metalfx_destroy(id);
    unsafe { *context = null_mut() };
    OK
}

extern "C" fn ffxConfigure(_context: *mut *mut c_void, _desc: *mut Header) -> u32 {
    if !serving() {
        return NO_PROVIDER;
    }
    OK
}

extern "C" fn ffxQuery(context: *mut *mut c_void, desc: *mut Header) -> u32 {
    if !serving() {
        return NO_PROVIDER;
    }
    if desc.is_null() {
        return PARAMETER;
    }
    let kind = unsafe { (*desc).kind };
    match kind {
        GET_PROVIDER_VERSION => {
            let q = unsafe { &mut *desc.cast::<ProviderVersion>() };
            q.id = 1;
            q.name = c"MetalFX".as_ptr().cast();
            OK
        }
        PHASE_COUNT => {
            let q = unsafe { &mut *desc.cast::<PhaseCount>() };
            if q.count.is_null() {
                return PARAMETER;
            }
            unsafe { *q.count = phase_count(q.render_width, q.output_width) };
            OK
        }
        JITTER_OFFSET => {
            let q = unsafe { &*desc.cast::<JitterOffset>() };
            if q.x.is_null() || q.y.is_null() {
                return PARAMETER;
            }
            let (x, y) = jitter(q.index, q.phases);
            unsafe {
                *q.x = x;
                *q.y = y;
            }
            OK
        }
        MEMORY_USAGE => {
            let q = unsafe { &*desc.cast::<MemoryUsage>() };
            if q.usage.is_null() {
                return PARAMETER;
            }
            let size = if context.is_null() {
                [1920u32, 1080]
            } else {
                let id = unsafe { *context as usize };
                contexts()
                    .lock()
                    .ok()
                    .and_then(|m| m.get(&id).map(|x| x.max_output))
                    .unwrap_or([1920, 1080])
            };
            unsafe {
                (*q.usage)[0] = u64::from(size[0]) * u64::from(size[1]) * 16;
                (*q.usage)[1] = 0;
            }
            OK
        }
        CREATE_VERSION => OK,
        _ => {
            once!(
                warn,
                kind = format_args!("{kind:#x}"),
                "FidelityFX/MetalFX: query kind ignored"
            );
            OK
        }
    }
}

extern "C" fn ffxDispatch(context: *mut *mut c_void, desc: *mut Header) -> u32 {
    if !serving() {
        return NO_PROVIDER;
    }
    if context.is_null() || desc.is_null() {
        return PARAMETER;
    }
    let kind = unsafe { (*desc).kind };
    if kind != DISPATCH_UPSCALE {
        once!(
            warn,
            kind = format_args!("{kind:#x}"),
            "FidelityFX/MetalFX: only upscaling dispatch is served"
        );
        return UNKNOWN_TYPE;
    }
    let id = unsafe { *context as usize };
    let ctx = {
        let map = contexts().lock().unwrap_or_else(|e| e.into_inner());
        let Some(c) = map.get(&id) else {
            return PARAMETER;
        };
        Context {
            flags: c.flags,
            max_render: c.max_render,
            max_output: c.max_output,
        }
    };
    let dispatch = unsafe { desc.cast::<DispatchUpscale>().read() };
    let list = dispatch.list as *const victory_gpu::object::Object;
    // resources: colour, depth, motion, exposure, reactive, transparency, output
    let color = dispatch.resources[0].resource as *const victory_gpu::object::Object;
    let depth = dispatch.resources[1].resource as *const victory_gpu::object::Object;
    let motion = dispatch.resources[2].resource as *const victory_gpu::object::Object;
    let exposure = dispatch.resources[3].resource as *const victory_gpu::object::Object;
    let reactive = dispatch.resources[4].resource as *const victory_gpu::object::Object;
    let output = dispatch.resources[6].resource as *const victory_gpu::object::Object;
    if color.is_null() || depth.is_null() || motion.is_null() || output.is_null() {
        once!(
            warn,
            "FidelityFX/MetalFX: colour/depth/motion/output required; dispatch refused"
        );
        return PARAMETER;
    }
    let jitter = [f32s(&dispatch.rest, 0), f32s(&dispatch.rest, 1)];
    let motion_scale = [f32s(&dispatch.rest, 2), f32s(&dispatch.rest, 3)];
    let render = [dispatch.rest[4], dispatch.rest[5]];
    let out_size = [dispatch.rest[6], dispatch.rest[7]];
    let pre_exposure = f32s(&dispatch.rest, 11);
    let reset = dispatch.rest[12] != 0;
    let depth_reversed = ctx.flags & FLAG_DEPTH_INVERTED != 0;
    let auto_exposure = ctx.flags & FLAG_AUTO_EXPOSURE != 0;
    let render = if render[0] == 0 {
        ctx.max_render
    } else {
        render
    };
    let out_size = if out_size[0] == 0 {
        ctx.max_output
    } else {
        out_size
    };
    once!(
        info,
        render = ?render,
        output = ?out_size,
        jitter = ?jitter,
        mv_scale = ?motion_scale,
        reset,
        has_exposure = !exposure.is_null(),
        has_reactive = !reactive.is_null(),
        "FidelityFX/MetalFX: first upscaling dispatch"
    );
    // Transparency / composition mask (resources[5]) has no MetalFX input — omitted.
    match victory_gpu::native::metalfx_dispatch(
        list,
        id,
        color,
        depth,
        motion,
        output,
        (!exposure.is_null()).then_some(exposure),
        (!reactive.is_null()).then_some(reactive),
        jitter,
        motion_scale,
        render,
        out_size,
        reset,
        pre_exposure,
        depth_reversed,
        auto_exposure,
    ) {
        Ok(()) => OK,
        Err(why) => {
            once!(warn, error = %why, "FidelityFX/MetalFX: dispatch failed");
            PARAMETER
        }
    }
}

pub fn module() -> HleModule {
    HleModule {
        name: "fidelityfx",
        dlls: &["amd_fidelityfx_loader_xbox.dll"],
        exports: vec![
            hle_export!(ffxConfigure),
            hle_export!(ffxCreateContext),
            hle_export!(ffxDestroyContext),
            hle_export!(ffxDispatch),
            hle_export!(ffxQuery),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phase_count_grows_with_scale() {
        assert_eq!(phase_count(1280, 1280), 8);
        assert!(phase_count(1280, 1920) > 8);
    }

    #[test]
    fn jitter_is_in_half_pixel_range() {
        let phases = 16;
        for i in 0..phases {
            let (x, y) = jitter(i, phases);
            assert!(x.abs() <= 0.5 && y.abs() <= 0.5, "{x} {y}");
        }
    }

    #[test]
    fn rest_layout_matches_windows_dispatch() {
        // jitter[2], mv[2], render[2], output[2], sharpen, sharpness, frame_ms,
        // pre_exposure, reset, near, far, fov, meters, flags = 18 u32s.
        assert_eq!(size_of::<DispatchUpscale>(), 0x1b0);
    }

    #[test]
    fn enable_marks_serving() {
        enable();
        assert!(serving());
    }
}
