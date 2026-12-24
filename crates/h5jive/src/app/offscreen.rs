//! Shared headless WGPU device, target, and readback helpers for windowless plotting and scripted renders.
use dear_app::wgpu;
use image::RgbaImage;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::Duration;

const DEFAULT_READBACK_TIMEOUT: Duration = Duration::from_secs(30);

pub(super) struct OffscreenDevice {
    pub(super) device: wgpu::Device,
    pub(super) queue: wgpu::Queue,
    pub(super) adapter_info: wgpu::AdapterInfo,
}

pub(super) fn create_device(backends: wgpu::Backends) -> Result<OffscreenDevice, String> {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = backends;
    let instance = wgpu::Instance::new(descriptor);
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .map_err(|error| format!("No offscreen graphics adapter is available: {error}"))?;
    let adapter_info = adapter.get_info();
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
            .map_err(|error| format!("Could not create an offscreen graphics device: {error}"))?;
    Ok(OffscreenDevice {
        device,
        queue,
        adapter_info,
    })
}

pub(super) fn create_target(
    device: &wgpu::Device,
    width: u32,
    height: u32,
    label: &str,
) -> Result<wgpu::Texture, String> {
    if width == 0 || height == 0 {
        return Err("Offscreen target dimensions must be nonzero".into());
    }
    if width.max(height) > device.limits().max_texture_dimension_2d {
        return Err("Offscreen target exceeds this GPU's texture limit".into());
    }
    Ok(device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    }))
}

pub(super) fn readback_gui(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    target: &wgpu::Texture,
) -> Result<RgbaImage, String> {
    readback_gui_with_timeout(device, queue, target, DEFAULT_READBACK_TIMEOUT)
}

pub(super) fn readback_gui_with_timeout(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    target: &wgpu::Texture,
    timeout: Duration,
) -> Result<RgbaImage, String> {
    let width = target.width();
    let height = target.height();
    let stride = (width * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
        * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("H5Jive offscreen readback"),
        size: stride as u64 * height as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(stride),
                rows_per_image: Some(height),
            },
        },
        target.size(),
    );
    let submission = queue.submit([encoder.finish()]);
    // A single GPU fence completes this callback; there is no worker channel or
    // application polling loop. Row padding is removed after the fence.
    let mapped = Arc::new(AtomicBool::new(false));
    let callback_status = Arc::clone(&mapped);
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            callback_status.store(result.is_ok(), Ordering::Release);
        });
    device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(timeout),
        })
        .map_err(|error| match error {
            wgpu::PollError::Timeout => "GPU offscreen readback timed out".to_owned(),
            error => error.to_string(),
        })?;
    if !mapped.load(Ordering::Acquire) {
        return Err("GPU offscreen readback failed".into());
    }
    let bytes = buffer
        .slice(..)
        .get_mapped_range()
        .map_err(|error| error.to_string())?;
    let rgba = bytes
        .chunks_exact(stride as usize)
        .flat_map(|row| row[..width as usize * 4].iter().copied())
        .collect();
    drop(bytes);
    buffer.unmap();
    RgbaImage::from_raw(width, height, rgba)
        .ok_or_else(|| "GPU offscreen byte count is incorrect".into())
}
