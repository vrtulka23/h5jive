//! App-owned Earth background download, cache, job, and texture lifecycle.
use super::view_gpu::{ViewGpu, ViewTexture};
use super::*;
use crate::rendering::{
    earth::{
        detail_request_covers_visible, embedded_earth_rgba, expanded_detail_bounds,
        inspect_earth_background, load_earth_detail, EarthBounds, EarthDetailRequest,
        EarthRenderTextures, BASE_EARTH_TEXTURE_WIDTH, EARTH_DETAIL_CANCELLED,
        MAX_EARTH_NATIVE_PIXELS_PER_DEGREE,
    },
    textures::{upload_earth_rgba as upload_earth_texture, RegisteredTexture, TextureUploadError},
};
use dear_app::GpuGeneration;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    process::Stdio,
};

const MAX_EARTH_BACKGROUND_DOWNLOAD_BYTES: u64 = 1024 * 1024 * 1024;
const MAX_EARTH_BACKGROUND_EXTRACTED_BYTES: u64 = 1024 * 1024 * 1024;
const EARTH_BACKGROUND_DOWNLOAD_CANCELLED: &str =
    "High-resolution Earth background download cancelled.";

struct EarthDetailTexture {
    texture: RegisteredTexture<ViewTexture>,
    bounds: EarthBounds,
    pixels_per_degree: f64,
    requested_pixels_per_degree: f64,
}

pub(super) struct EarthTexture {
    base: Option<RegisteredTexture<ViewTexture>>,
    detail: Option<EarthDetailTexture>,
    generation: GpuGeneration,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct EarthBackgroundDownloadRequest {
    url: String,
    cache_dir: PathBuf,
}

pub(super) struct EarthBackgroundDownload {
    path: PathBuf,
    from_cache: bool,
}

impl App {
    pub(super) fn ensure_earth_texture<G: ViewGpu>(&mut self, gpu: &mut G) {
        self.pane.geo.earth_texture_limit = gpu.device().limits().max_texture_dimension_2d.max(1);
        self.poll_earth_background_download();
        let generation = gpu.generation();
        let needs_base = self
            .pane
            .geo
            .earth_texture
            .as_ref()
            .is_none_or(|texture| texture.generation != generation);
        if needs_base {
            self.pane.geo.earth_texture = None;
            self.pane.geo.earth_detail_failed_path = None;
            self.pane.geo.earth_detail_loaded_request = None;
            self.pane.geo.earth_source_size = None;
            let base = upload_embedded_earth_texture(gpu);
            if let Err(error) = &base {
                self.session
                    .notices
                    .error(format!("Could not prepare the Earth texture: {error}"));
            }
            self.pane.geo.earth_texture = Some(EarthTexture {
                base: base.ok(),
                detail: None,
                generation,
            });
        }
        self.poll_earth_background(gpu);
    }

    pub(super) fn ensure_earth_detail(
        &mut self,
        visible: EarthBounds,
        pixels_per_degree: f64,
        buffer: f32,
    ) {
        if !self.settings.earth_background_enabled {
            return;
        }
        let Some(path) = self.settings.earth_background_path.clone() else {
            self.offer_high_resolution_earth();
            return;
        };
        if self.pane.geo.earth_detail_failed_path.as_deref() == Some(path.as_path()) {
            return;
        }
        let source_native = self
            .pane
            .geo
            .earth_source_size
            .as_ref()
            .filter(|(cached, _, _)| *cached == path)
            .map_or(MAX_EARTH_NATIVE_PIXELS_PER_DEGREE, |(_, width, _)| {
                f64::from(*width) / 360.0
            });
        let desired = pixels_per_degree.clamp(1.0, source_native.max(1.0));
        if desired <= BASE_EARTH_TEXTURE_WIDTH / 360.0 * 1.05 {
            return;
        }
        if let Some(detail) = self
            .pane
            .geo
            .earth_texture
            .as_ref()
            .and_then(|earth| earth.detail.as_ref())
        {
            if detail.bounds.contains(visible)
                && (detail.pixels_per_degree >= desired * 0.9
                    || detail.requested_pixels_per_degree >= desired * 0.9)
            {
                return;
            }
        }
        let max_width = self
            .settings
            .earth_background_max_width
            .max(1)
            .min(self.pane.geo.earth_texture_limit.max(1));
        let request = EarthDetailRequest {
            path,
            bounds: expanded_detail_bounds(visible, f64::from(buffer), desired),
            pixels_per_degree: desired,
            max_width,
        };
        if self
            .pane
            .geo
            .earth_background_job
            .key()
            .is_some_and(|active| {
                active.path == request.path
                    && detail_request_covers_visible(active, visible, desired)
            })
        {
            return;
        }
        if self.pane.geo.earth_detail_loaded_request.as_ref() == Some(&request)
            || self.pane.geo.earth_background_job.key() == Some(&request)
            || self
                .pane
                .geo
                .earth_background_job
                .is_cancelled_for(&request)
        {
            return;
        }
        let worker_request = request.clone();
        self.pane
            .geo
            .earth_background_job
            .start(request, move |cancelled| {
                load_earth_detail(&worker_request, cancelled)
            });
    }

    pub(super) fn earth_render_textures(&self, show_detail: bool) -> Option<EarthRenderTextures> {
        let earth = self.pane.geo.earth_texture.as_ref()?;
        let base = earth.base.as_ref()?;
        let detail = if show_detail && self.settings.earth_background_enabled {
            earth
                .detail
                .as_ref()
                .map(|detail| (detail.texture.id(), detail.bounds))
        } else {
            None
        };
        Some(EarthRenderTextures {
            base: base.id(),
            detail,
        })
    }

    fn offer_high_resolution_earth(&mut self) {
        if self.pane.geo.earth_background_warned {
            return;
        }
        self.pane.geo.earth_background_warned = true;
        self.workspace.show_earth_background_download = true;
    }

    fn poll_earth_background<G: ViewGpu>(&mut self, gpu: &mut G) {
        let Some((request, result)) = self
            .pane
            .geo
            .earth_background_job
            .poll("High-resolution Earth background worker stopped unexpectedly")
        else {
            return;
        };
        match result {
            Ok(image) => {
                match upload_earth_rgba(
                    gpu,
                    image.width,
                    image.height,
                    &image.pixels,
                    "High-resolution Earth background detail",
                ) {
                    Ok(texture) => {
                        let pixels_per_degree =
                            f64::from(image.width) / image.bounds.width().max(1e-9);
                        if let Some(earth) = self
                            .pane
                            .geo
                            .earth_texture
                            .as_mut()
                            .filter(|earth| earth.generation == gpu.generation())
                        {
                            earth.detail = Some(EarthDetailTexture {
                                texture,
                                bounds: image.bounds,
                                pixels_per_degree,
                                requested_pixels_per_degree: request.pixels_per_degree,
                            });
                        }
                        self.pane.geo.earth_source_size = Some((
                            request.path.clone(),
                            image.source_width,
                            image.source_height,
                        ));
                        self.pane.geo.earth_detail_loaded_request = Some(request);
                    }
                    Err(error) => {
                        self.pane.geo.earth_detail_failed_path = Some(request.path);
                        self.session.notices.error(format!(
                            "Could not upload the high-resolution Earth background detail: {error}"
                        ));
                    }
                }
            }
            Err(error) => {
                if error != EARTH_DETAIL_CANCELLED {
                    self.pane.geo.earth_detail_failed_path = Some(request.path);
                }
                self.session.notices.error(format!(
                    "Could not load the high-resolution Earth background detail: {error}"
                ));
            }
        }
    }

    pub(super) fn set_earth_background_enabled(&mut self, enabled: bool) {
        if let Err(error) = self.settings.set_earth_background_enabled(enabled) {
            self.session.notices.error(format!(
                "Could not save the high-resolution Earth background setting: {error}"
            ));
            return;
        }
        self.reset_earth_texture_cache();
        let _ = self.with_inactive_view_state(App::reset_earth_texture_cache);
    }

    pub(super) fn start_earth_background_download(&mut self) {
        let url = self
            .settings
            .earth_background_download_url
            .trim()
            .to_owned();
        if let Err(error) = validate_earth_background_download_url(&url) {
            self.session.notices.error(error);
            return;
        }
        if self.workspace.earth_background_download_job.is_busy() {
            return;
        }
        let request = EarthBackgroundDownloadRequest {
            url,
            cache_dir: earth_background_cache_directory(&self.settings),
        };
        let worker_request = request.clone();
        self.workspace
            .earth_background_download_job
            .start(request, move |cancelled| {
                download_earth_background(&worker_request, cancelled)
            });
    }

    pub(super) fn draw_earth_background_download_dialog(&mut self, ui: &Ui) {
        const POPUP: &str = "High-resolution Earth background###earth_background_download";
        let show = std::mem::take(&mut self.workspace.show_earth_background_download);
        if show {
            ui.open_popup(POPUP);
        }
        let url = self
            .settings
            .earth_background_download_url
            .trim()
            .to_owned();
        let cache_path =
            earth_background_cache_path(&earth_background_cache_directory(&self.settings), &url);
        let cache_exists = !url.is_empty() && cache_path.is_file();
        let current_path = self.settings.earth_background_path.clone();
        let busy = self.workspace.earth_background_download_job.is_busy();
        let palette = self.settings.palette.clone();
        let mut start = false;
        if let Some(_popup) = ui
            .begin_modal_popup_config(POPUP)
            .flags(WindowFlags::ALWAYS_AUTO_RESIZE)
            .begin()
        {
            section_title(ui, &palette, "High-resolution Earth background");
            ui.separator();
            muted_paragraph(
                ui,
                &palette,
                "The bundled Earth texture is 4096 × 2048. H5Jive can download the public-domain Natural Earth II 1:10m raster (21600 × 10800 TIFF, about 326 MB compressed) only after you confirm. High-magnification views sample only the visible region of the downloaded image.",
            );
            ui.spacing();
            ui.text("Source");
            ui.text_wrapped(if url.is_empty() {
                "Not configured"
            } else {
                &url
            });
            ui.text("Downloaded image");
            ui.text_wrapped(display_path(&cache_path));
            if let Some(path) = current_path.as_ref() {
                ui.text("Active background");
                ui.text_wrapped(display_path(path));
            }
            if cache_exists {
                ui.text_wrapped(
                    "A cached copy already exists and will be reused unless it is invalid.",
                );
            }
            ui.spacing();
            if busy {
                muted_paragraph(
                    ui,
                    &palette,
                    "Download in progress. Use the loading bubble above to cancel it.",
                );
            } else if url.is_empty() {
                inline_error(
                    ui,
                    &palette,
                    "Set viewer.views.earth_background.download_url in settings/user/overrides.dip.",
                );
            } else {
                let label = if cache_exists {
                    "Use cached background##earth_background_download"
                } else {
                    "Download and use##earth_background_download"
                };
                if draw_dialog_button(ui, label, [0.0, 0.0]) {
                    ui.close_current_popup();
                    start = true;
                }
                ui.same_line_with_spacing(0.0, PANEL_GAP);
            }
            if draw_dialog_button(
                ui,
                if busy {
                    "Close##earth_background_download_close"
                } else {
                    "Not now##earth_background_download_close"
                },
                [0.0, 0.0],
            ) {
                ui.close_current_popup();
            }
        }
        if start {
            self.start_earth_background_download();
        }
    }

    fn poll_earth_background_download(&mut self) {
        let Some((_request, result)) = self
            .workspace
            .earth_background_download_job
            .poll("High-resolution Earth background download worker stopped unexpectedly")
        else {
            return;
        };
        match result {
            Ok(download) => {
                let path = canonical_path(&download.path);
                self.reset_earth_texture_cache();
                let _ = self.with_inactive_view_state(App::reset_earth_texture_cache);
                let saved = self.settings.set_earth_background_path(path.clone());
                let path_text = display_path(&path);
                if let Err(error) = saved {
                    self.session.notices.error(format!(
                        "Downloaded the high-resolution Earth background to {path_text}, but could not save the selection in settings/user/overrides.dip: {error}"
                    ));
                } else if download.from_cache {
                    self.session.notices.info(format!(
                        "Using cached high-resolution Earth background at {path_text}."
                    ));
                } else {
                    self.session.notices.success(format!(
                        "Downloaded high-resolution Earth background to {path_text}."
                    ));
                }
            }
            Err(error) => {
                self.session.notices.error(format!(
                    "Could not download the high-resolution Earth background: {error}"
                ));
            }
        }
    }

    fn reset_earth_texture_cache(&mut self) {
        self.pane.geo.earth_background_job.reset();
        self.pane.geo.earth_detail_failed_path = None;
        self.pane.geo.earth_detail_loaded_request = None;
        self.pane.geo.earth_source_size = None;
        if let Some(texture) = self.pane.geo.earth_texture.as_mut() {
            texture.detail = None;
        }
    }
}

fn earth_background_cache_directory(settings: &Settings) -> PathBuf {
    settings
        .user_settings_directory()
        .join(".cache/earth_background")
}

fn earth_background_cache_path(cache_dir: &Path, url: &str) -> PathBuf {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let name = path.rsplit('/').next().unwrap_or("earth_background");
    let stem = name
        .strip_suffix(".zip")
        .or_else(|| name.strip_suffix(".ZIP"))
        .unwrap_or(name);
    let sanitized = stem
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
                ch
            } else {
                '_'
            }
        })
        .collect::<String>();
    let sanitized = sanitized.trim_matches('.');
    let stem = if sanitized.is_empty() {
        "earth_background"
    } else {
        sanitized
    };
    // The basename is only a readable label. Hosts, directories and query
    // parameters can identify different scientific/cartographic resources.
    let identity = Sha256::digest(url.as_bytes());
    cache_dir.join(format!("{stem}-{identity:x}.tif"))
}

fn validate_earth_background_download_url(url: &str) -> Result<(), String> {
    if url.is_empty() {
        return Err(
            "No high-resolution Earth background download URL is configured. Set viewer.views.earth_background.download_url in settings/user/overrides.dip."
                .to_owned(),
        );
    }
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err(
            "The high-resolution Earth background download URL must start with http:// or https://."
                .to_owned(),
        );
    }
    if url.chars().any(char::is_control) {
        return Err(
            "The high-resolution Earth background download URL contains control characters."
                .to_owned(),
        );
    }
    Ok(())
}

fn download_earth_background(
    request: &EarthBackgroundDownloadRequest,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<EarthBackgroundDownload, String> {
    validate_earth_background_download_url(&request.url)?;
    if cancelled() {
        return Err(EARTH_BACKGROUND_DOWNLOAD_CANCELLED.to_owned());
    }
    let cache_path = earth_background_cache_path(&request.cache_dir, &request.url);
    if cache_path.is_file() {
        match inspect_earth_background(&cache_path, &display_path(&cache_path)) {
            Ok(_) => {
                return Ok(EarthBackgroundDownload {
                    path: cache_path,
                    from_cache: true,
                });
            }
            Err(_) => {
                let _ = fs::remove_file(&cache_path);
            }
        }
    }
    fs::create_dir_all(&request.cache_dir).map_err(|error| {
        format!(
            "Could not create the Earth background cache directory {}: {error}",
            display_path(&request.cache_dir)
        )
    })?;
    if cancelled() {
        return Err(EARTH_BACKGROUND_DOWNLOAD_CANCELLED.to_owned());
    }
    let archive_path = unique_temp_path(&request.cache_dir, "earth-background", "zip");
    let result = (|| {
        download_earth_background_archive(&request.url, &archive_path, cancelled)?;
        extract_earth_background_tiff(&archive_path, &cache_path, cancelled)?;
        Ok(EarthBackgroundDownload {
            path: cache_path.clone(),
            from_cache: false,
        })
    })();
    let _ = fs::remove_file(&archive_path);
    result
}

fn download_earth_background_archive(
    url: &str,
    output: &Path,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<(), String> {
    let mut command = crate::platform::process::curl_command();
    command.args([
        "--fail",
        "--location",
        "--silent",
        "--show-error",
        "--retry",
        "2",
        "--connect-timeout",
        "15",
    ]);
    command
        .arg("--max-filesize")
        .arg(MAX_EARTH_BACKGROUND_DOWNLOAD_BYTES.to_string());
    command.arg("--output").arg(output).arg("--url").arg(url);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|error| {
        format!("curl is required to download the high-resolution Earth background: {error}")
    })?;
    let status = loop {
        if cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            let _ = fs::remove_file(output);
            return Err(EARTH_BACKGROUND_DOWNLOAD_CANCELLED.to_owned());
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => thread::sleep(Duration::from_millis(50)),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = fs::remove_file(output);
                return Err(format!(
                    "Could not wait for curl while downloading the Earth background: {error}"
                ));
            }
        }
    };
    let mut stderr = String::new();
    if let Some(mut pipe) = child.stderr.take() {
        let _ = pipe.read_to_string(&mut stderr);
    }
    if !status.success() {
        let _ = fs::remove_file(output);
        let detail = stderr.trim();
        return Err(if detail.is_empty() {
            format!("Could not download {url}: {status}")
        } else {
            format!("Could not download {url}: {detail}")
        });
    }
    let size = fs::metadata(output)
        .map(|metadata| metadata.len())
        .unwrap_or(0);
    if size == 0 {
        let _ = fs::remove_file(output);
        return Err(format!("The downloaded archive from {url} is empty."));
    }
    if size > MAX_EARTH_BACKGROUND_DOWNLOAD_BYTES {
        let _ = fs::remove_file(output);
        return Err(format!(
            "The archive from {url} is {size} bytes; the maximum supported download size is {MAX_EARTH_BACKGROUND_DOWNLOAD_BYTES} bytes."
        ));
    }
    if cancelled() {
        let _ = fs::remove_file(output);
        return Err(EARTH_BACKGROUND_DOWNLOAD_CANCELLED.to_owned());
    }
    Ok(())
}

fn extract_earth_background_tiff(
    archive_path: &Path,
    destination: &Path,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<(), String> {
    let archive_text = display_path(archive_path);
    let file = fs::File::open(archive_path).map_err(|error| {
        format!("Could not open the downloaded archive {archive_text}: {error}")
    })?;
    let mut archive = zip::ZipArchive::new(file).map_err(|error| {
        format!("Could not read the downloaded archive {archive_text}: {error}")
    })?;
    let mut selected: Option<(usize, u64)> = None;
    for index in 0..archive.len() {
        let entry = archive
            .by_index_raw(index)
            .map_err(|error| format!("Could not inspect {archive_text}: {error}"))?;
        if entry.is_dir() || !is_tiff_name(entry.name()) {
            continue;
        }
        let size = entry.size();
        if selected.is_none_or(|(_, best)| size > best) {
            selected = Some((index, size));
        }
    }
    let (index, size) = selected.ok_or_else(|| {
        format!("The downloaded archive {archive_text} does not contain a TIFF image.")
    })?;
    if size > MAX_EARTH_BACKGROUND_EXTRACTED_BYTES {
        return Err(format!(
            "The TIFF in {archive_text} is {size} bytes; the maximum supported size is {MAX_EARTH_BACKGROUND_EXTRACTED_BYTES} bytes."
        ));
    }
    if cancelled() {
        return Err(EARTH_BACKGROUND_DOWNLOAD_CANCELLED.to_owned());
    }
    let mut entry = archive
        .by_index(index)
        .map_err(|error| format!("Could not read the TIFF from {archive_text}: {error}"))?;
    let temporary = unique_temp_path(
        destination.parent().unwrap_or_else(|| Path::new(".")),
        "earth-background-extract",
        "tmp",
    );
    let result = (|| {
        let mut output = fs::File::create(&temporary).map_err(|error| {
            format!(
                "Could not create the extracted Earth background {}: {error}",
                display_path(&temporary)
            )
        })?;
        let mut buffer = [0u8; 64 * 1024];
        let mut written = 0u64;
        loop {
            if cancelled() {
                return Err(EARTH_BACKGROUND_DOWNLOAD_CANCELLED.to_owned());
            }
            let read = entry
                .read(&mut buffer)
                .map_err(|error| format!("Could not extract {archive_text}: {error}"))?;
            if read == 0 {
                break;
            }
            written = written.saturating_add(read as u64);
            if written > MAX_EARTH_BACKGROUND_EXTRACTED_BYTES {
                return Err(format!(
                    "The TIFF in {archive_text} exceeds the maximum supported size of {MAX_EARTH_BACKGROUND_EXTRACTED_BYTES} bytes."
                ));
            }
            output.write_all(&buffer[..read]).map_err(|error| {
                format!("Could not write the extracted Earth background: {error}")
            })?;
        }
        output
            .sync_all()
            .map_err(|error| format!("Could not flush the extracted Earth background: {error}"))?;
        drop(output);
        if cancelled() {
            return Err(EARTH_BACKGROUND_DOWNLOAD_CANCELLED.to_owned());
        }
        inspect_earth_background(&temporary, &display_path(destination))?;
        if destination.exists() {
            fs::remove_file(destination).map_err(|error| {
                format!(
                    "Could not replace the cached Earth background {}: {error}",
                    display_path(destination)
                )
            })?;
        }
        fs::rename(&temporary, destination).map_err(|error| {
            format!(
                "Could not store the downloaded Earth background at {}: {error}",
                display_path(destination)
            )
        })
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

fn is_tiff_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.ends_with(".tif") || name.ends_with(".tiff")
}

fn unique_temp_path(directory: &Path, stem: &str, extension: &str) -> PathBuf {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    directory.join(format!(
        ".{stem}-{}-{nonce}.{extension}",
        std::process::id()
    ))
}

fn upload_embedded_earth_texture<G: ViewGpu>(
    gpu: &mut G,
) -> Result<RegisteredTexture<ViewTexture>, String> {
    let (width, height, rgba) = embedded_earth_rgba()?;
    upload_earth_rgba(
        gpu,
        width,
        height,
        &rgba,
        "Natural Earth II shaded relief and water",
    )
}

fn upload_earth_rgba<G: ViewGpu>(
    gpu: &mut G,
    width: u32,
    height: u32,
    rgba: &[u8],
    label: &'static str,
) -> Result<RegisteredTexture<ViewTexture>, String> {
    upload_earth_texture(gpu, width, height, rgba, label).map_err(|error| match error {
        TextureUploadError::InvalidSize => {
            "the Earth texture pixel buffer has an invalid size".to_owned()
        }
        TextureUploadError::Register => "the GPU could not register the Earth texture".to_owned(),
        TextureUploadError::Resolve => "the GPU could not resolve the Earth texture".to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn test_path(label: &str, extension: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "h5jive-earth-background-{label}-{}-{}.{extension}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    fn write_image(path: &Path, width: u32, height: u32, format: image::ImageFormat) {
        image::RgbaImage::from_pixel(width, height, image::Rgba([10, 20, 30, 255]))
            .save_with_format(path, format)
            .unwrap();
    }

    fn image_bytes(width: u32, height: u32, format: image::ImageFormat) -> Vec<u8> {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            width,
            height,
            image::Rgba([10, 20, 30, 255]),
        ))
        .write_to(&mut bytes, format)
        .unwrap();
        bytes.into_inner()
    }

    fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let file = std::fs::File::create(path).unwrap();
        let mut archive = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for (name, bytes) in entries {
            archive.start_file(*name, options).unwrap();
            archive.write_all(bytes).unwrap();
        }
        archive.finish().unwrap();
    }

    #[test]
    fn earth_background_archive_extracts_the_largest_tiff() {
        let archive_path = test_path("archive", "zip");
        let destination = test_path("extracted", "tif");
        let small = image_bytes(8, 4, image::ImageFormat::Tiff);
        let large = image_bytes(16, 8, image::ImageFormat::Tiff);
        write_zip(
            &archive_path,
            &[
                ("README.txt", b"not an image"),
                ("preview/small.tif", &small),
                ("full/large.TIFF", &large),
            ],
        );
        extract_earth_background_tiff(&archive_path, &destination, &|| false).unwrap();
        let (format, width, height) =
            inspect_earth_background(&destination, &display_path(&destination)).unwrap();
        assert_eq!(format, image::ImageFormat::Tiff);
        assert_eq!((width, height), (16, 8));
        std::fs::remove_file(archive_path).unwrap();
        std::fs::remove_file(destination).unwrap();
    }

    #[test]
    fn earth_background_cache_identity_includes_host_directory_and_query() {
        let directory = Path::new("/cache");
        let urls = [
            "https://a.example/maps/earth.zip?version=1",
            "https://b.example/maps/earth.zip?version=1",
            "https://a.example/other/earth.zip?version=1",
            "https://a.example/maps/earth.zip?version=2",
        ];
        let paths = urls.map(|url| earth_background_cache_path(directory, url));
        for (index, path) in paths.iter().enumerate() {
            assert_eq!(path, &earth_background_cache_path(directory, urls[index]));
            for other in &paths[index + 1..] {
                assert_ne!(path, other);
            }
        }
    }

    #[test]
    fn earth_background_download_reuses_a_valid_cache() {
        let cache_dir = test_path("cache", "dir");
        std::fs::create_dir_all(&cache_dir).unwrap();
        let request = EarthBackgroundDownloadRequest {
            url: "https://example.invalid/NE2_HR_LC_SR_W_DR.zip".to_owned(),
            cache_dir: cache_dir.clone(),
        };
        let cache_path = earth_background_cache_path(&cache_dir, &request.url);
        write_image(&cache_path, 16, 8, image::ImageFormat::Tiff);
        let download = download_earth_background(&request, &|| false).unwrap();
        assert!(download.from_cache);
        assert_eq!(download.path, cache_path);
        std::fs::remove_dir_all(cache_dir).unwrap();
    }

    #[test]
    fn earth_background_download_honors_cancellation_before_network() {
        let cache_dir = test_path("cancelled-download", "dir");
        let request = EarthBackgroundDownloadRequest {
            url: "https://example.invalid/earth.zip".to_owned(),
            cache_dir,
        };
        let error = match download_earth_background(&request, &|| true) {
            Err(error) => error,
            Ok(_) => panic!("cancelled download completed"),
        };
        assert!(error.contains("cancelled"));
    }

    #[test]
    fn earth_background_download_url_validation_rejects_unsupported_locations() {
        assert!(validate_earth_background_download_url("https://example.com/earth.zip").is_ok());
        assert!(validate_earth_background_download_url("http://example.com/earth.zip").is_ok());
        assert!(validate_earth_background_download_url("").is_err());
        assert!(validate_earth_background_download_url("ftp://example.com/earth.zip").is_err());
        assert!(validate_earth_background_download_url("https://example.com/\nearth.zip").is_err());
    }
}
