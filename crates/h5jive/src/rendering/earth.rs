//! Presentation Earth background decoding, detail planning, and bounds.
use crate::core::MapViewport;
use h5jive_data::display_path;
use std::{
    fs,
    io::BufReader,
    path::{Path, PathBuf},
};
use tiff::{
    decoder::{ChunkType, Decoder, DecodingResult},
    tags::Tag,
};

const NATURAL_EARTH_TEXTURE_BMP: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/earth_natural_earth_2_relief_water_4096.bmp"
));
const MAX_EARTH_BACKGROUND_SOURCE_WIDTH: u32 = 21600;
const MAX_EARTH_BACKGROUND_SOURCE_HEIGHT: u32 = 10800;
// The image crate budgets the final output separately from the TIFF decoder's
// full-size buffer. A 21600 x 10800 8-bit RGB source needs roughly 1.4 GB for
// those two buffers together. This budget applies to the whole-image fallback
// used for non-TIFF images and unsupported TIFF layouts; striped TIFFs are read
// by visible region instead.
const MAX_EARTH_BACKGROUND_DECODE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
pub(crate) const EARTH_DETAIL_CANCELLED: &str = "High-resolution Earth background load cancelled.";
const EARTH_BACKGROUND_ASPECT_TOLERANCE: f64 = 0.02;
pub(crate) const BASE_EARTH_TEXTURE_WIDTH: f64 = 4096.0;
pub(crate) const MAX_EARTH_NATIVE_PIXELS_PER_DEGREE: f64 =
    MAX_EARTH_BACKGROUND_SOURCE_WIDTH as f64 / 360.0;
const MIN_EARTH_DETAIL_TEXTURE_EDGE: f64 = 256.0;
const EARTH_DETAIL_SUPERSAMPLE: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct EarthBounds {
    pub(crate) west: f64,
    pub(crate) south: f64,
    pub(crate) east: f64,
    pub(crate) north: f64,
}

impl EarthBounds {
    pub(crate) fn width(self) -> f64 {
        self.east - self.west
    }

    pub(crate) fn height(self) -> f64 {
        self.north - self.south
    }

    pub(crate) fn contains(self, other: Self) -> bool {
        const EPSILON: f64 = 1e-6;
        other.west >= self.west - EPSILON
            && other.east <= self.east + EPSILON
            && other.south >= self.south - EPSILON
            && other.north <= self.north + EPSILON
    }

    pub(crate) fn contains_span(self, west: f64, south: f64, east: f64, north: f64) -> bool {
        const EPSILON: f64 = 1e-4;
        west >= self.west - EPSILON
            && east <= self.east + EPSILON
            && south >= self.south - EPSILON
            && north <= self.north + EPSILON
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct EarthDetailRequest {
    pub(crate) path: PathBuf,
    pub(crate) bounds: EarthBounds,
    pub(crate) pixels_per_degree: f64,
    pub(crate) max_width: u32,
}

pub(crate) struct EarthBackgroundImage {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) pixels: Vec<u8>,
    pub(crate) bounds: EarthBounds,
    pub(crate) source_width: u32,
    pub(crate) source_height: u32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct EarthRenderTextures {
    pub(crate) base: dear_app::imgui::TextureId,
    pub(crate) detail: Option<(dear_app::imgui::TextureId, EarthBounds)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SourceRect {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct DetailPlan {
    rect: SourceRect,
    target_width: u32,
    target_height: u32,
    bounds: EarthBounds,
}

pub(crate) fn embedded_earth_rgba() -> Result<(u32, u32, Vec<u8>), String> {
    decode_bmp24(NATURAL_EARTH_TEXTURE_BMP)
        .map_err(|_| "the embedded Earth bitmap could not be decoded".to_owned())
}

pub(crate) fn map_earth_detail_bounds(
    view: MapViewport,
    origin: [f32; 2],
    size: [f32; 2],
    frame_min: [f32; 2],
    frame_max: [f32; 2],
) -> EarthBounds {
    let top_left = view.unproject(origin, size, frame_min);
    let bottom_right = view.unproject(origin, size, frame_max);
    normalize_bounds(
        f64::from(top_left[0]),
        f64::from(bottom_right[1]),
        f64::from(bottom_right[0]),
        f64::from(top_left[1]),
    )
}

pub(crate) fn map_detail_pixels_per_degree(
    size: [f32; 2],
    zoom: f32,
    framebuffer_scale: [f32; 2],
) -> f64 {
    f64::from(size[0] * zoom / 360.0 * framebuffer_scale[0].max(0.5))
}

pub(crate) fn globe_visible_bounds(
    radius: f32,
    area: [f32; 2],
    yaw: f32,
    pitch: f32,
) -> EarthBounds {
    let center_lon = (-f64::from(yaw).to_degrees() + 180.0).rem_euclid(360.0) - 180.0;
    let center_lat = f64::from(pitch).to_degrees().clamp(-90.0, 90.0);
    let half_diagonal = 0.5 * f64::from(area[0]).hypot(f64::from(area[1]));
    let ratio = (half_diagonal / f64::from(radius.max(1.0))).clamp(0.0, 1.0);
    let angular_radius = ratio.asin().to_degrees();
    let reaches_pole = center_lat.abs() + angular_radius >= 90.0;
    let longitude_radius = if reaches_pole {
        180.0
    } else {
        (angular_radius.to_radians().sin() / center_lat.to_radians().cos())
            .clamp(-1.0, 1.0)
            .asin()
            .to_degrees()
    };
    let mut west = center_lon - longitude_radius;
    let mut east = center_lon + longitude_radius;
    if west < -180.0 || east > 180.0 {
        west = -180.0;
        east = 180.0;
    }
    normalize_bounds(
        west,
        (center_lat - angular_radius).max(-90.0),
        east,
        (center_lat + angular_radius).min(90.0),
    )
}

pub(crate) fn globe_detail_pixels_per_degree(radius: f32, framebuffer_scale: [f32; 2]) -> f64 {
    f64::from(radius) * std::f64::consts::PI / 180.0 * f64::from(framebuffer_scale[0].max(0.5))
}

fn normalize_bounds(west: f64, south: f64, east: f64, north: f64) -> EarthBounds {
    const MIN_SPAN: f64 = 1e-5;
    let mut west = west.clamp(-180.0, 180.0);
    let mut east = east.clamp(-180.0, 180.0);
    let mut south = south.clamp(-90.0, 90.0);
    let mut north = north.clamp(-90.0, 90.0);
    if east < west {
        std::mem::swap(&mut west, &mut east);
    }
    if north < south {
        std::mem::swap(&mut south, &mut north);
    }
    if east - west < MIN_SPAN {
        let center = 0.5 * (west + east);
        west = (center - MIN_SPAN * 0.5).clamp(-180.0, 180.0 - MIN_SPAN);
        east = west + MIN_SPAN;
    }
    if north - south < MIN_SPAN {
        let center = 0.5 * (south + north);
        south = (center - MIN_SPAN * 0.5).clamp(-90.0, 90.0 - MIN_SPAN);
        north = south + MIN_SPAN;
    }
    EarthBounds {
        west,
        south,
        east,
        north,
    }
}

fn span_bounds(center: f64, span: f64, low: f64, high: f64) -> (f64, f64) {
    let span = span.clamp(0.0, high - low);
    let start = (center - span * 0.5).clamp(low, high - span);
    (start, start + span)
}

pub(crate) fn expanded_detail_bounds(
    visible: EarthBounds,
    buffer: f64,
    pixels_per_degree: f64,
) -> EarthBounds {
    let buffer = buffer.clamp(0.0, 2.0);
    let minimum_span = MIN_EARTH_DETAIL_TEXTURE_EDGE / pixels_per_degree.max(1e-6);
    let longitude_span = (visible.width() * (1.0 + 2.0 * buffer))
        .max(minimum_span)
        .min(360.0);
    let latitude_span = (visible.height() * (1.0 + 2.0 * buffer))
        .max(minimum_span)
        .min(180.0);
    let (west, east) = span_bounds(
        0.5 * (visible.west + visible.east),
        longitude_span,
        -180.0,
        180.0,
    );
    let (south, north) = span_bounds(
        0.5 * (visible.south + visible.north),
        latitude_span,
        -90.0,
        90.0,
    );
    normalize_bounds(west, south, east, north)
}

pub(crate) fn detail_request_covers_visible(
    request: &EarthDetailRequest,
    visible: EarthBounds,
    desired_pixels_per_degree: f64,
) -> bool {
    request.bounds.contains(visible) && request.pixels_per_degree >= desired_pixels_per_degree * 0.9
}

fn plan_earth_detail(
    source_width: u32,
    source_height: u32,
    request: &EarthDetailRequest,
) -> Result<DetailPlan, String> {
    fn floor_pixel(value: f64) -> f64 {
        let rounded = value.round();
        if (value - rounded).abs() < 1e-6 {
            rounded
        } else {
            value.floor()
        }
    }

    fn ceil_pixel(value: f64) -> f64 {
        let rounded = value.round();
        if (value - rounded).abs() < 1e-6 {
            rounded
        } else {
            value.ceil()
        }
    }

    let bounds = request.bounds;
    if source_width == 0
        || source_height == 0
        || !bounds.west.is_finite()
        || !bounds.south.is_finite()
        || !bounds.east.is_finite()
        || !bounds.north.is_finite()
        || bounds.west < -180.0
        || bounds.east > 180.0
        || bounds.south < -90.0
        || bounds.north > 90.0
        || bounds.east <= bounds.west
        || bounds.north <= bounds.south
    {
        return Err("The Earth background detail bounds are invalid.".to_owned());
    }
    let source_width_f = f64::from(source_width);
    let source_height_f = f64::from(source_height);
    let x0 = floor_pixel(((bounds.west + 180.0) / 360.0) * source_width_f)
        .clamp(0.0, source_width_f - 1.0) as u32;
    let x1 = ceil_pixel(((bounds.east + 180.0) / 360.0) * source_width_f)
        .clamp(f64::from(x0 + 1), source_width_f) as u32;
    let y0 = floor_pixel(((90.0 - bounds.north) / 180.0) * source_height_f)
        .clamp(0.0, source_height_f - 1.0) as u32;
    let y1 = ceil_pixel(((90.0 - bounds.south) / 180.0) * source_height_f)
        .clamp(f64::from(y0 + 1), source_height_f) as u32;
    let rect = SourceRect {
        x: x0,
        y: y0,
        width: x1 - x0,
        height: y1 - y0,
    };
    let actual_bounds = EarthBounds {
        west: f64::from(x0) / source_width_f * 360.0 - 180.0,
        east: f64::from(x1) / source_width_f * 360.0 - 180.0,
        north: 90.0 - f64::from(y0) / source_height_f * 180.0,
        south: 90.0 - f64::from(y1) / source_height_f * 180.0,
    };
    let native_pixels_per_degree = source_width_f / 360.0;
    let max_edge = f64::from(request.max_width.max(1));
    let mut scale = (request.pixels_per_degree / native_pixels_per_degree).clamp(1e-9, 1.0);
    scale = scale
        .min(max_edge / f64::from(rect.width))
        .min(max_edge / f64::from(rect.height));
    let target_width = (f64::from(rect.width) * scale).round().max(1.0) as u32;
    let target_height = (f64::from(rect.height) * scale).round().max(1.0) as u32;
    Ok(DetailPlan {
        rect,
        target_width,
        target_height,
        bounds: actual_bounds,
    })
}

pub(crate) fn load_earth_detail(
    request: &EarthDetailRequest,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<EarthBackgroundImage, String> {
    let path_text = display_path(&request.path);
    if cancelled() {
        return Err(EARTH_DETAIL_CANCELLED.to_owned());
    }
    let (format, source_width, source_height) =
        inspect_earth_background(&request.path, &path_text)?;
    let plan = plan_earth_detail(source_width, source_height, request)?;
    if cancelled() {
        return Err(EARTH_DETAIL_CANCELLED.to_owned());
    }
    let pixels = if format == image::ImageFormat::Tiff {
        tiff_detail_rgba(&request.path, source_width, source_height, plan, cancelled)?
            .map(|image| image.into_raw())
    } else {
        None
    };
    let pixels = match pixels {
        Some(pixels) => pixels,
        None => fallback_detail_rgba(&request.path, format, &path_text, plan, cancelled)?,
    };
    Ok(EarthBackgroundImage {
        width: plan.target_width,
        height: plan.target_height,
        pixels,
        bounds: plan.bounds,
        source_width,
        source_height,
    })
}

fn sample_positions(start: u32, length: u32, sample_len: u32, limit: u32) -> Vec<u32> {
    let sample_len = sample_len.max(1);
    (0..sample_len)
        .map(|index| {
            let offset = if sample_len == length {
                index
            } else {
                ((u64::from(index) * u64::from(length) + u64::from(sample_len) / 2)
                    / u64::from(sample_len)) as u32
            };
            (start + offset).min(limit.saturating_sub(1))
        })
        .collect()
}

fn tiff_detail_rgba(
    path: &Path,
    source_width: u32,
    source_height: u32,
    plan: DetailPlan,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Option<image::RgbaImage>, String> {
    let Ok(file) = fs::File::open(path) else {
        return Ok(None);
    };
    let Ok(mut decoder) = Decoder::new(BufReader::new(file)) else {
        return Ok(None);
    };
    if decoder.get_chunk_type() != ChunkType::Strip {
        return Ok(None);
    }
    let Ok(dimensions) = decoder.dimensions() else {
        return Ok(None);
    };
    if dimensions != (source_width, source_height) {
        return Ok(None);
    }
    let Ok(color_type) = decoder.colortype() else {
        return Ok(None);
    };
    let bytes_per_pixel = match color_type {
        tiff::ColorType::RGB(8) => 3usize,
        tiff::ColorType::RGBA(8) => 4usize,
        _ => return Ok(None),
    };
    let orientation = decoder
        .find_tag_unsigned::<u32>(Tag::Orientation)
        .ok()
        .flatten()
        .unwrap_or(1);
    if orientation != 1 {
        return Ok(None);
    }
    let planar = decoder
        .find_tag_unsigned::<u16>(Tag::PlanarConfiguration)
        .ok()
        .flatten()
        .unwrap_or(1);
    if planar != 1 {
        return Ok(None);
    }
    let rows_per_strip = decoder
        .find_tag_unsigned::<u32>(Tag::RowsPerStrip)
        .ok()
        .flatten()
        .unwrap_or(source_height)
        .max(1);
    let Ok(strips) = decoder.strip_count() else {
        return Ok(None);
    };
    if strips != source_height.div_ceil(rows_per_strip) {
        return Ok(None);
    }

    let sample_width = plan
        .target_width
        .saturating_mul(EARTH_DETAIL_SUPERSAMPLE)
        .min(plan.rect.width);
    let sample_height = plan
        .target_height
        .saturating_mul(EARTH_DETAIL_SUPERSAMPLE)
        .min(plan.rect.height);
    let sample_columns = sample_positions(plan.rect.x, plan.rect.width, sample_width, source_width);
    let sample_rows = sample_positions(plan.rect.y, plan.rect.height, sample_height, source_height);
    let mut sample = image::RgbaImage::new(sample_width, sample_height);
    let row_bytes = source_width as usize * bytes_per_pixel;
    let mut index = 0usize;
    while index < sample_rows.len() {
        let strip_index = sample_rows[index] / rows_per_strip;
        let first = index;
        while index < sample_rows.len() && sample_rows[index] / rows_per_strip == strip_index {
            index += 1;
        }
        if cancelled() {
            return Err(EARTH_DETAIL_CANCELLED.to_owned());
        }
        let Ok(chunk) = decoder.read_chunk(strip_index) else {
            return Ok(None);
        };
        let DecodingResult::U8(data) = chunk else {
            return Ok(None);
        };
        let strip_first_row = strip_index.saturating_mul(rows_per_strip);
        let strip_rows = rows_per_strip.min(source_height - strip_first_row) as usize;
        if data.len() < strip_rows * row_bytes {
            return Ok(None);
        }
        for sample_row in first..index {
            let source_row = sample_rows[sample_row];
            let row_offset = (source_row - strip_first_row) as usize * row_bytes;
            for (sample_column, &source_column) in sample_columns.iter().enumerate() {
                let offset = row_offset + source_column as usize * bytes_per_pixel;
                let pixel = if bytes_per_pixel == 3 {
                    image::Rgba([data[offset], data[offset + 1], data[offset + 2], 255])
                } else {
                    image::Rgba([
                        data[offset],
                        data[offset + 1],
                        data[offset + 2],
                        data[offset + 3],
                    ])
                };
                sample.put_pixel(sample_column as u32, sample_row as u32, pixel);
            }
        }
    }
    let resized = if (sample_width, sample_height) == (plan.target_width, plan.target_height) {
        sample
    } else {
        image::imageops::resize(
            &sample,
            plan.target_width,
            plan.target_height,
            image::imageops::FilterType::Triangle,
        )
    };
    Ok(Some(resized))
}

fn fallback_detail_rgba(
    path: &Path,
    format: image::ImageFormat,
    path_text: &str,
    plan: DetailPlan,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Vec<u8>, String> {
    let mut reader = image::ImageReader::open(path)
        .map_err(|error| format!("Could not open {path_text}: {error}"))?;
    reader.set_format(format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_EARTH_BACKGROUND_SOURCE_WIDTH);
    limits.max_image_height = Some(MAX_EARTH_BACKGROUND_SOURCE_HEIGHT);
    limits.max_alloc = Some(MAX_EARTH_BACKGROUND_DECODE_BYTES);
    reader.limits(limits);
    let image = reader
        .decode()
        .map_err(|error| format!("Could not decode {path_text}: {error}"))?;
    if cancelled() {
        return Err(EARTH_DETAIL_CANCELLED.to_owned());
    }
    let cropped = image.crop_imm(plan.rect.x, plan.rect.y, plan.rect.width, plan.rect.height);
    let rgba = cropped.into_rgba8();
    let resized = if (plan.target_width, plan.target_height) == rgba.dimensions() {
        rgba
    } else {
        image::imageops::resize(
            &rgba,
            plan.target_width,
            plan.target_height,
            image::imageops::FilterType::Triangle,
        )
    };
    Ok(resized.into_raw())
}

pub(crate) fn inspect_earth_background(
    path: &Path,
    path_text: &str,
) -> Result<(image::ImageFormat, u32, u32), String> {
    let reader = image::ImageReader::open(path)
        .map_err(|error| format!("Could not open {path_text}: {error}"))?
        .with_guessed_format()
        .map_err(|error| format!("Could not identify the image format of {path_text}: {error}"))?;
    let format = reader
        .format()
        .ok_or_else(|| format!("Could not identify the image format of {path_text}"))?;
    let (width, height) = reader
        .into_dimensions()
        .map_err(|error| format!("Could not read the dimensions of {path_text}: {error}"))?;
    validate_earth_background_dimensions(path_text, width, height)?;
    Ok((format, width, height))
}

fn validate_earth_background_dimensions(
    path_text: &str,
    width: u32,
    height: u32,
) -> Result<(), String> {
    if width == 0 || height == 0 {
        return Err(format!(
            "{path_text} has invalid dimensions {width}×{height}."
        ));
    }
    if width > MAX_EARTH_BACKGROUND_SOURCE_WIDTH || height > MAX_EARTH_BACKGROUND_SOURCE_HEIGHT {
        return Err(format!(
            "{path_text} is {width}×{height}; the maximum supported source size is {MAX_EARTH_BACKGROUND_SOURCE_WIDTH}×{MAX_EARTH_BACKGROUND_SOURCE_HEIGHT}."
        ));
    }
    let ratio = width as f64 / height as f64;
    if (ratio - 2.0).abs() > EARTH_BACKGROUND_ASPECT_TOLERANCE {
        return Err(format!(
            "{path_text} is {width}×{height}; the Earth background must be equirectangular 2:1."
        ));
    }
    Ok(())
}

fn decode_bmp24(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), ()> {
    if bytes.get(0..2) != Some(b"BM") || bytes.len() < 54 {
        return Err(());
    }
    let read_u32 = |offset: usize| -> Result<u32, ()> {
        Ok(u32::from_le_bytes(
            bytes
                .get(offset..offset + 4)
                .ok_or(())?
                .try_into()
                .map_err(|_| ())?,
        ))
    };
    let data_offset = read_u32(10)? as usize;
    let dib_size = read_u32(14)?;
    let width = i32::from_le_bytes(bytes.get(18..22).ok_or(())?.try_into().map_err(|_| ())?);
    let signed_height =
        i32::from_le_bytes(bytes.get(22..26).ok_or(())?.try_into().map_err(|_| ())?);
    let bit_depth = u16::from_le_bytes(bytes.get(28..30).ok_or(())?.try_into().map_err(|_| ())?);
    let compression = read_u32(30)?;
    if dib_size < 40 || width <= 0 || signed_height == 0 || bit_depth != 24 || compression != 0 {
        return Err(());
    }
    let (width, height) = (width as u32, signed_height.unsigned_abs());
    let row_bytes = width.checked_mul(3).ok_or(())?;
    let row_stride = (row_bytes + 3) & !3;
    let total = (row_stride as usize)
        .checked_mul(height as usize)
        .ok_or(())?;
    if data_offset
        .checked_add(total)
        .is_none_or(|end| end > bytes.len())
    {
        return Err(());
    }
    let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        let source_y = if signed_height < 0 { y } else { height - 1 - y };
        let row = data_offset + source_y as usize * row_stride as usize;
        for x in 0..width as usize {
            let i = row + x * 3;
            rgba.extend_from_slice(&[bytes[i + 2], bytes[i + 1], bytes[i], 255]);
        }
    }
    Ok((width, height, rgba))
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

    fn detail_request(
        path: PathBuf,
        bounds: EarthBounds,
        pixels_per_degree: f64,
        max_width: u32,
    ) -> EarthDetailRequest {
        EarthDetailRequest {
            path,
            bounds,
            pixels_per_degree,
            max_width,
        }
    }

    fn write_image(path: &Path, width: u32, height: u32, format: image::ImageFormat) {
        image::RgbaImage::from_pixel(width, height, image::Rgba([10, 20, 30, 255]))
            .save_with_format(path, format)
            .unwrap();
    }

    fn write_rgb_tiff(path: &Path, width: u32, height: u32, rows_per_strip: u32) {
        let mut file = std::fs::File::create(path).unwrap();
        let mut encoder = tiff::encoder::TiffEncoder::new(&mut file).unwrap();
        let mut image = encoder
            .new_image::<tiff::encoder::colortype::RGB8>(width, height)
            .unwrap();
        image.rows_per_strip(rows_per_strip).unwrap();
        let strip_target = width as usize * 3 * rows_per_strip as usize;
        let mut strip = Vec::with_capacity(strip_target);
        for y in 0..height {
            for x in 0..width {
                strip.extend_from_slice(&[x as u8, y as u8, 7]);
            }
            if strip.len() == strip_target {
                image.write_strip(&strip).unwrap();
                strip.clear();
            }
        }
        if !strip.is_empty() {
            image.write_strip(&strip).unwrap();
        }
        image.finish().unwrap();
    }

    fn detail_bounds() -> EarthBounds {
        EarthBounds {
            west: 10.0,
            south: 20.0,
            east: 30.0,
            north: 40.0,
        }
    }

    #[test]
    fn earth_detail_plans_source_rect_and_bounds() {
        let path = PathBuf::from("unused.tif");
        let plan = plan_earth_detail(
            360,
            180,
            &detail_request(path.clone(), detail_bounds(), 0.5, 100),
        )
        .unwrap();
        assert_eq!(
            plan.rect,
            SourceRect {
                x: 190,
                y: 50,
                width: 20,
                height: 20
            }
        );
        assert_eq!((plan.target_width, plan.target_height), (10, 10));
        assert_eq!(plan.bounds, detail_bounds());

        let native = plan_earth_detail(
            360,
            180,
            &detail_request(path.clone(), detail_bounds(), 5.0, 100),
        )
        .unwrap();
        assert_eq!((native.target_width, native.target_height), (20, 20));

        let capped =
            plan_earth_detail(360, 180, &detail_request(path, detail_bounds(), 1.0, 5)).unwrap();
        assert_eq!((capped.target_width, capped.target_height), (5, 5));

        let natural_earth = plan_earth_detail(
            21600,
            10800,
            &detail_request(
                PathBuf::from("natural_earth.tif"),
                EarthBounds {
                    west: 10.0,
                    south: -30.0,
                    east: 20.0,
                    north: -25.0,
                },
                60.0,
                8192,
            ),
        )
        .unwrap();
        assert_eq!(
            natural_earth.rect,
            SourceRect {
                x: 11400,
                y: 6900,
                width: 600,
                height: 300
            }
        );
        assert_eq!(
            (natural_earth.target_width, natural_earth.target_height),
            (600, 300)
        );
    }

    #[test]
    fn earth_detail_reads_only_the_requested_tiff_strips() {
        let path = test_path("detail-rgb", "tif");
        write_rgb_tiff(&path, 360, 180, 2);
        let request = detail_request(path.clone(), detail_bounds(), 1.0, 100);
        let image = load_earth_detail(&request, &|| false).unwrap();
        assert_eq!((image.width, image.height), (20, 20));
        assert_eq!(image.bounds, detail_bounds());
        assert_eq!((image.source_width, image.source_height), (360, 180));
        let pixel = |x: usize, y: usize| -> [u8; 4] {
            let offset = (y * image.width as usize + x) * 4;
            image.pixels[offset..offset + 4].try_into().unwrap()
        };
        assert_eq!(pixel(0, 0), [190, 50, 7, 255]);
        assert_eq!(pixel(19, 0), [209, 50, 7, 255]);
        assert_eq!(pixel(0, 19), [190, 69, 7, 255]);
        assert_eq!(pixel(19, 19), [209, 69, 7, 255]);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn earth_detail_crops_non_tiff_images() {
        let path = test_path("detail-png", "png");
        write_image(&path, 32, 16, image::ImageFormat::Png);
        let bounds = EarthBounds {
            west: -90.0,
            south: -45.0,
            east: 90.0,
            north: 45.0,
        };
        let request = detail_request(path.clone(), bounds, 32.0 / 360.0, 100);
        let image = load_earth_detail(&request, &|| false).unwrap();
        assert_eq!((image.width, image.height), (16, 8));
        assert_eq!(image.bounds, bounds);
        assert_eq!(&image.pixels[0..4], &[10, 20, 30, 255]);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn earth_background_rejects_non_equirectangular_and_oversized_images() {
        let path = test_path("wrong-ratio", "png");
        write_image(&path, 8, 8, image::ImageFormat::Png);
        let request = detail_request(path.clone(), detail_bounds(), 1.0, 8192);
        let error = match load_earth_detail(&request, &|| false) {
            Err(error) => error,
            Ok(_) => panic!("non-equirectangular image was accepted"),
        };
        assert!(error.contains("equirectangular 2:1"));
        std::fs::remove_file(path).unwrap();

        let error = validate_earth_background_dimensions(
            "large.tif",
            MAX_EARTH_BACKGROUND_SOURCE_WIDTH + 1,
            MAX_EARTH_BACKGROUND_SOURCE_HEIGHT,
        )
        .unwrap_err();
        assert!(error.contains("maximum supported source size"));
    }

    #[test]
    fn earth_background_honors_cancellation() {
        let path = test_path("cancelled", "png");
        write_image(&path, 16, 8, image::ImageFormat::Png);
        let request = detail_request(path.clone(), detail_bounds(), 1.0, 8192);
        let error = match load_earth_detail(&request, &|| true) {
            Err(error) => error,
            Ok(_) => panic!("cancelled load completed"),
        };
        assert!(error.contains("cancelled"));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn earth_detail_bounds_buffer_and_clamp_the_visible_view() {
        let visible = EarthBounds {
            west: -10.0,
            south: -10.0,
            east: 10.0,
            north: 10.0,
        };
        assert_eq!(
            expanded_detail_bounds(visible, 0.25, 10.0),
            EarthBounds {
                west: -15.0,
                south: -15.0,
                east: 15.0,
                north: 15.0
            }
        );
        let near_edge = EarthBounds {
            west: 170.0,
            south: 80.0,
            east: 180.0,
            north: 90.0,
        };
        let clamped = expanded_detail_bounds(near_edge, 0.5, 10.0);
        assert_eq!(clamped.east, 180.0);
        assert_eq!(clamped.north, 90.0);

        let tiny = EarthBounds {
            west: 0.0,
            south: 0.0,
            east: 0.001,
            north: 0.001,
        };
        let expanded = expanded_detail_bounds(tiny, 0.25, 60.0);
        assert!((expanded.width() - 256.0 / 60.0).abs() < 1e-3);
        assert!((expanded.height() - 256.0 / 60.0).abs() < 1e-3);
    }

    #[test]
    fn active_detail_request_is_reused_only_while_it_covers_the_view() {
        let visible = EarthBounds {
            west: 10.0,
            south: 20.0,
            east: 20.0,
            north: 30.0,
        };
        let request = detail_request(
            PathBuf::from("earth.tif"),
            EarthBounds {
                west: 5.0,
                south: 15.0,
                east: 25.0,
                north: 35.0,
            },
            20.0,
            8192,
        );
        assert!(detail_request_covers_visible(&request, visible, 18.0));
        assert!(!detail_request_covers_visible(&request, visible, 30.0));
        let panned = EarthBounds {
            west: 20.0,
            south: 20.0,
            east: 30.0,
            north: 30.0,
        };
        assert!(!detail_request_covers_visible(&request, panned, 18.0));
    }

    #[test]
    fn map_and_globe_detail_views_follow_the_camera() {
        let bounds = map_earth_detail_bounds(
            MapViewport::default(),
            [0.0, 0.0],
            [360.0, 180.0],
            [0.0, 0.0],
            [360.0, 180.0],
        );
        assert!((bounds.west + 180.0).abs() < 1e-3);
        assert!((bounds.east - 180.0).abs() < 1e-3);
        assert!((bounds.south + 90.0).abs() < 1e-3);
        assert!((bounds.north - 90.0).abs() < 1e-3);
        assert_eq!(
            map_detail_pixels_per_degree([360.0, 180.0], 1.0, [1.0, 1.0]),
            1.0
        );

        let globe = globe_visible_bounds(1000.0, [400.0, 400.0], 0.0, 0.0);
        assert!((globe.west + globe.east).abs() < 0.01);
        assert!((globe.north + globe.south).abs() < 0.01);
        assert!((globe_detail_pixels_per_degree(1000.0, [1.0, 1.0]) - 17.453_293).abs() < 0.01);

        let rotated =
            globe_visible_bounds(1000.0, [400.0, 400.0], std::f32::consts::FRAC_PI_2, 0.0);
        assert!((0.5 * (rotated.west + rotated.east) + 90.0).abs() < 0.01);

        let dateline = globe_visible_bounds(100_000.0, [100.0, 100.0], -std::f32::consts::PI, 0.0);
        assert_eq!((dateline.west, dateline.east), (-180.0, 180.0));
    }

    #[test]
    fn globe_visible_bounds_include_caps_reaching_a_pole() {
        let bounds = globe_visible_bounds(1000.0, [1000.0, 800.0], 0.0, 80_f32.to_radians());
        assert_eq!((bounds.west, bounds.east), (-180.0, 180.0));
        assert_eq!(bounds.north, 90.0);
    }

    #[test]
    fn earth_background_whole_image_fallback_budget_covers_natural_earth_tiff_buffers() {
        let row_bytes = u64::from(MAX_EARTH_BACKGROUND_SOURCE_WIDTH) * 3;
        let full_image_bytes = row_bytes * u64::from(MAX_EARTH_BACKGROUND_SOURCE_HEIGHT);
        assert!(
            MAX_EARTH_BACKGROUND_DECODE_BYTES >= full_image_bytes * 2 + row_bytes,
            "whole-image fallback decoding needs a full-size decoder buffer plus the output buffer"
        );
    }
}
