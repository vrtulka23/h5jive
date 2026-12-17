//! GPU texture registration and resource lifetime shared by renderers.

use dear_app::{wgpu, ExternalTextureHandle, GpuApi, GpuGeneration};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TextureUploadError {
    InvalidSize,
    Register,
    Resolve,
}

pub(crate) struct RegisteredTexture {
    _texture: wgpu::Texture,
    _view: wgpu::TextureView,
    _handle: ExternalTextureHandle,
    id: dear_app::imgui::TextureId,
    generation: GpuGeneration,
}

impl RegisteredTexture {
    pub(crate) fn id(&self) -> dear_app::imgui::TextureId {
        self.id
    }

    pub(crate) fn generation(&self) -> GpuGeneration {
        self.generation
    }
}

pub(crate) struct RgbaTextureUpload<'a> {
    pub(crate) label: &'static str,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) rgba: &'a [u8],
    pub(crate) format: wgpu::TextureFormat,
}

pub(crate) fn upload_rgba_texture(
    gpu: &mut GpuApi<'_>,
    upload: RgbaTextureUpload<'_>,
) -> Result<RegisteredTexture, TextureUploadError> {
    let RgbaTextureUpload {
        label,
        width,
        height,
        rgba,
        format,
    } = upload;
    if width == 0 || height == 0 || rgba.len() != width as usize * height as usize * 4 {
        return Err(TextureUploadError::InvalidSize);
    }
    let texture = gpu.device().create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    gpu.queue().write_texture(
        texture.as_image_copy(),
        rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: Some(height),
        },
        texture.size(),
    );
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let handle = gpu
        .register_external_texture(&view)
        .map_err(|_| TextureUploadError::Register)?;
    let id = gpu
        .resolve_external_texture(handle)
        .map_err(|_| TextureUploadError::Resolve)?;
    Ok(RegisteredTexture {
        _texture: texture,
        _view: view,
        _handle: handle,
        id,
        generation: gpu.generation(),
    })
}

pub(crate) fn upload_volume_raster(
    gpu: &mut GpuApi<'_>,
    size: [u32; 2],
    rgba: &[u8],
) -> Result<RegisteredTexture, TextureUploadError> {
    let [width, height] = size;
    upload_rgba_texture(
        gpu,
        RgbaTextureUpload {
            label: "Exact 3D projection ray cast",
            width,
            height,
            rgba,
            // ImGui's legend sends its colors as vertex values. Keep the raster
            // texture in the same color space so both take the same output path.
            format: wgpu::TextureFormat::Rgba8Unorm,
        },
    )
}

pub(crate) fn upload_earth_rgba(
    gpu: &mut GpuApi<'_>,
    width: u32,
    height: u32,
    rgba: &[u8],
    label: &'static str,
) -> Result<RegisteredTexture, TextureUploadError> {
    upload_rgba_texture(
        gpu,
        RgbaTextureUpload {
            label,
            width,
            height,
            rgba,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
        },
    )
}
