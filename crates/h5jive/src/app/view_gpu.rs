//! Texture handles shared by the desktop and offscreen GUI renderers.
use crate::rendering::textures::TextureGpu;
use dear_app::{wgpu, ExternalTextureHandle, GpuApi, GpuGeneration};
use dear_imgui_wgpu::{ExternalTextureId, WgpuRenderer};

#[derive(Clone, Copy)]
pub(crate) enum ViewTexture {
    Desktop(ExternalTextureHandle),
    Offscreen(ExternalTextureId),
}

pub(super) trait ViewGpu: TextureGpu<Handle = ViewTexture> {}

impl ViewGpu for GpuApi<'_> {}

impl TextureGpu for GpuApi<'_> {
    type Handle = ViewTexture;

    fn device(&self) -> &wgpu::Device {
        GpuApi::device(self)
    }

    fn queue(&self) -> &wgpu::Queue {
        GpuApi::queue(self)
    }

    fn generation(&self) -> GpuGeneration {
        GpuApi::generation(self)
    }

    fn register_external_texture(
        &mut self,
        view: &wgpu::TextureView,
    ) -> Result<ViewTexture, String> {
        GpuApi::register_external_texture(self, view)
            .map(ViewTexture::Desktop)
            .map_err(|error| error.to_string())
    }

    fn resolve_external_texture(
        &self,
        handle: ViewTexture,
    ) -> Result<dear_app::imgui::TextureId, String> {
        match handle {
            ViewTexture::Desktop(handle) => {
                GpuApi::resolve_external_texture(self, handle).map_err(|error| error.to_string())
            }
            ViewTexture::Offscreen(_) => Err("Offscreen texture used by desktop renderer".into()),
        }
    }
}

pub(super) struct OffscreenGpu<'a> {
    pub(super) device: &'a wgpu::Device,
    pub(super) queue: &'a wgpu::Queue,
    pub(super) renderer: &'a mut WgpuRenderer,
}

impl ViewGpu for OffscreenGpu<'_> {}

impl TextureGpu for OffscreenGpu<'_> {
    type Handle = ViewTexture;

    fn device(&self) -> &wgpu::Device {
        self.device
    }

    fn queue(&self) -> &wgpu::Queue {
        self.queue
    }

    fn generation(&self) -> GpuGeneration {
        GpuGeneration::INITIAL
    }

    fn register_external_texture(
        &mut self,
        view: &wgpu::TextureView,
    ) -> Result<ViewTexture, String> {
        self.renderer
            .register_external_texture(view)
            .map(ViewTexture::Offscreen)
            .map_err(|error| error.to_string())
    }

    fn resolve_external_texture(
        &self,
        handle: ViewTexture,
    ) -> Result<dear_app::imgui::TextureId, String> {
        match handle {
            ViewTexture::Offscreen(handle) => self
                .renderer
                .external_texture_binding(handle)
                .map(|_| handle.texture_id())
                .map_err(|error| error.to_string()),
            ViewTexture::Desktop(_) => Err("Desktop texture used by offscreen renderer".into()),
        }
    }
}
