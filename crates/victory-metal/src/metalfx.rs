//! System MetalFX temporal upscaler (`MTLFXTemporalScaler`). No vendored headers;
//! links `MetalFX.framework` through `objc2-metal-fx`.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_metal::{MTLCommandBuffer, MTLDevice, MTLPixelFormat, MTLTexture};
use objc2_metal_fx::{
    MTLFXTemporalScaler, MTLFXTemporalScalerBase, MTLFXTemporalScalerDescriptor,
};

/// Per-frame inputs for one temporal upscale.
#[derive(Clone, Copy, Debug)]
pub struct UpscaleParams {
    pub jitter: [f32; 2],
    pub motion_scale: [f32; 2],
    pub render: [u32; 2],
    pub reset: bool,
    pub pre_exposure: f32,
    pub depth_reversed: bool,
    pub auto_exposure: bool,
}

struct Scaler {
    scaler: Retained<ProtocolObject<dyn MTLFXTemporalScaler>>,
    color_fmt: MTLPixelFormat,
    depth_fmt: MTLPixelFormat,
    motion_fmt: MTLPixelFormat,
    output_fmt: MTLPixelFormat,
    input: [u32; 2],
    output: [u32; 2],
    auto_exposure: bool,
    reactive: bool,
}

// SAFETY: scalers are only touched under `SCALERS`'s mutex (one encode at a time).
unsafe impl Send for Scaler {}
unsafe impl Sync for Scaler {}

static SCALERS: OnceLock<Mutex<HashMap<usize, Scaler>>> = OnceLock::new();

fn table() -> &'static Mutex<HashMap<usize, Scaler>> {
    SCALERS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Whether this device can run MetalFX temporal scaling.
pub fn supported(device: &ProtocolObject<dyn MTLDevice>) -> bool {
    // SAFETY: class method on the system framework.
    unsafe { MTLFXTemporalScalerDescriptor::supportsDevice(device) }
}

/// Builds (or rebuilds) a temporal scaler for `id` from the formats and sizes of the first
/// dispatch. `reactive` enables the optional reactive-mask path (macOS 14.4+).
pub fn ensure(
    id: usize,
    device: &ProtocolObject<dyn MTLDevice>,
    color: MTLPixelFormat,
    depth: MTLPixelFormat,
    motion: MTLPixelFormat,
    output: MTLPixelFormat,
    input: [u32; 2],
    output_size: [u32; 2],
    auto_exposure: bool,
    reactive: bool,
) -> Result<(), String> {
    let mut map = table().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(s) = map.get(&id)
        && s.color_fmt == color
        && s.depth_fmt == depth
        && s.motion_fmt == motion
        && s.output_fmt == output
        && s.input == input
        && s.output == output_size
        && s.auto_exposure == auto_exposure
        && s.reactive == reactive
    {
        return Ok(());
    }
    // SAFETY: class constructors and property setters on a fresh descriptor.
    let desc = unsafe { MTLFXTemporalScalerDescriptor::new() };
    unsafe {
        desc.setColorTextureFormat(color);
        desc.setDepthTextureFormat(depth);
        desc.setMotionTextureFormat(motion);
        desc.setOutputTextureFormat(output);
        desc.setInputWidth(input[0] as usize);
        desc.setInputHeight(input[1] as usize);
        desc.setOutputWidth(output_size[0] as usize);
        desc.setOutputHeight(output_size[1] as usize);
        desc.setAutoExposureEnabled(auto_exposure);
        desc.setRequiresSynchronousInitialization(true);
        desc.setInputContentPropertiesEnabled(true);
        let min = MTLFXTemporalScalerDescriptor::supportedInputContentMinScaleForDevice(device);
        let max = MTLFXTemporalScalerDescriptor::supportedInputContentMaxScaleForDevice(device);
        desc.setInputContentMinScale(min);
        desc.setInputContentMaxScale(max);
        if reactive {
            desc.setReactiveMaskTextureEnabled(true);
            // Reactive masks are typically R8; the title's format is applied if present.
            desc.setReactiveMaskTextureFormat(MTLPixelFormat::R8Unorm);
        }
    }
    // SAFETY: creates the effect for this device.
    let scaler = unsafe { desc.newTemporalScalerWithDevice(device) }
        .ok_or_else(|| "MetalFX: newTemporalScalerWithDevice returned nil".to_string())?;
    map.insert(
        id,
        Scaler {
            scaler,
            color_fmt: color,
            depth_fmt: depth,
            motion_fmt: motion,
            output_fmt: output,
            input,
            output: output_size,
            auto_exposure,
            reactive,
        },
    );
    Ok(())
}

pub fn destroy(id: usize) {
    table().lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
}

/// Encodes one temporal upscale into `cb`. Textures must match the scaler formats/sizes.
#[allow(clippy::too_many_arguments)]
pub fn encode(
    id: usize,
    cb: &ProtocolObject<dyn MTLCommandBuffer>,
    color: &ProtocolObject<dyn MTLTexture>,
    depth: &ProtocolObject<dyn MTLTexture>,
    motion: &ProtocolObject<dyn MTLTexture>,
    output: &ProtocolObject<dyn MTLTexture>,
    exposure: Option<&ProtocolObject<dyn MTLTexture>>,
    reactive: Option<&ProtocolObject<dyn MTLTexture>>,
    params: UpscaleParams,
) -> Result<(), String> {
    let map = table().lock().unwrap_or_else(|e| e.into_inner());
    let s = map
        .get(&id)
        .ok_or_else(|| format!("MetalFX: no scaler for context {id:#x}"))?;
    // SAFETY: frame properties and encode on the live scaler; textures outlive the encode.
    unsafe {
        s.scaler.setColorTexture(Some(color));
        s.scaler.setDepthTexture(Some(depth));
        s.scaler.setMotionTexture(Some(motion));
        s.scaler.setOutputTexture(Some(output));
        if !params.auto_exposure {
            s.scaler.setExposureTexture(exposure);
        } else {
            s.scaler.setExposureTexture(None);
        }
        if s.reactive {
            s.scaler.setReactiveMaskTexture(reactive);
        }
        s.scaler.setInputContentWidth(params.render[0] as usize);
        s.scaler.setInputContentHeight(params.render[1] as usize);
        s.scaler.setJitterOffsetX(params.jitter[0]);
        s.scaler.setJitterOffsetY(params.jitter[1]);
        s.scaler.setMotionVectorScaleX(params.motion_scale[0]);
        s.scaler.setMotionVectorScaleY(params.motion_scale[1]);
        s.scaler.setReset(params.reset);
        s.scaler.setPreExposure(params.pre_exposure);
        s.scaler.setDepthReversed(params.depth_reversed);
        s.scaler.encodeToCommandBuffer(cb);
        // Drop retains so the next frame can bind different textures.
        s.scaler.setColorTexture(None);
        s.scaler.setDepthTexture(None);
        s.scaler.setMotionTexture(None);
        s.scaler.setOutputTexture(None);
        s.scaler.setExposureTexture(None);
        if s.reactive {
            s.scaler.setReactiveMaskTexture(None);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_metal::MTLCreateSystemDefaultDevice;

    #[test]
    fn device_reports_metalfx_support() {
        let Some(dev) = MTLCreateSystemDefaultDevice() else {
            return;
        };
        assert!(supported(ProtocolObject::from_ref(&*dev)));
    }

    #[test]
    fn scaler_creates_for_typical_fsr_formats() {
        let Some(dev) = MTLCreateSystemDefaultDevice() else {
            return;
        };
        let device = ProtocolObject::from_ref(&*dev);
        if !supported(device) {
            return;
        }
        ensure(
            1,
            device,
            MTLPixelFormat::RGBA16Float,
            MTLPixelFormat::Depth32Float,
            MTLPixelFormat::RG16Float,
            MTLPixelFormat::RGBA16Float,
            [1280, 720],
            [1920, 1080],
            true,
            false,
        )
        .unwrap();
        destroy(1);
    }
}
