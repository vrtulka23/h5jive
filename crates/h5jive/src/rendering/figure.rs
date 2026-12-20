//! Figure composition and image/PDF encoding for prepared window captures.

use ab_glyph::{point, Font, FontRef, PxScale, ScaleFont};
use flate2::{write::ZlibEncoder, Compression};
use image::{DynamicImage, GenericImage, ImageFormat, Rgba, RgbaImage};
use std::io::Write;

const EXPORT_FONT: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/fonts/Cantarell-Regular.ttf"
));
const TITLE_FONT_SIZE: f32 = 22.0;
const CAPTION_FONT_SIZE: f32 = 14.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExportFormat {
    Png,
    Jpeg,
    Pdf,
}

impl ExportFormat {
    pub(crate) const LABELS: [&'static str; 3] = ["PNG", "JPEG", "PDF"];

    pub(crate) fn from_key(key: &str) -> Option<Self> {
        match key {
            "png" => Some(Self::Png),
            "jpeg" | "jpg" => Some(Self::Jpeg),
            "pdf" => Some(Self::Pdf),
            _ => None,
        }
    }

    pub(crate) fn index(self) -> usize {
        match self {
            Self::Png => 0,
            Self::Jpeg => 1,
            Self::Pdf => 2,
        }
    }

    pub(crate) fn from_index(index: usize) -> Self {
        match index {
            1 => Self::Jpeg,
            2 => Self::Pdf,
            _ => Self::Png,
        }
    }

    pub(crate) fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Pdf => "pdf",
        }
    }

    pub(crate) fn accepts_extension(self, extension: &str) -> bool {
        match self {
            Self::Png => extension.eq_ignore_ascii_case("png"),
            Self::Jpeg => {
                extension.eq_ignore_ascii_case("jpg") || extension.eq_ignore_ascii_case("jpeg")
            }
            Self::Pdf => extension.eq_ignore_ascii_case("pdf"),
        }
    }

    pub(crate) fn label(self) -> &'static str {
        Self::LABELS[self.index()]
    }
}

pub(crate) struct FigureCompositionRequest<'a> {
    pub(crate) title: &'a str,
    pub(crate) description: &'a [String],
    pub(crate) white_background: bool,
    pub(crate) include_title: bool,
    pub(crate) figure_rect: [f32; 4],
    pub(crate) legend_rect: Option<[f32; 4]>,
    pub(crate) display_size: [f32; 2],
    pub(crate) panel_gap: f32,
}

pub(crate) fn compose_image(
    request: &FigureCompositionRequest<'_>,
    screenshot: &RgbaImage,
) -> Result<RgbaImage, String> {
    let logical_width = request.display_size[0].max(1.0);
    let logical_height = request.display_size[1].max(1.0);
    let scale = screenshot.width() as f32 / logical_width;
    let title_height = (screenshot.height() as f32 - logical_height * scale).max(0.0);
    let figure = crop_rect(screenshot, scale, title_height, request.figure_rect)?;
    let margin = (20.0 * scale).round().max(1.0) as u32;
    let gap = (request.panel_gap * scale).round().max(1.0) as u32;
    let title_size = TITLE_FONT_SIZE * scale;
    let caption_size = CAPTION_FONT_SIZE * scale;
    let title_line_height = (title_size * 1.3).ceil() as u32;
    let caption_line_height = (caption_size * 1.35).ceil() as u32;
    let background = if request.white_background {
        Rgba([255, 255, 255, 255])
    } else {
        export_background(&figure)
    };
    let (title_color, caption_color) = text_colors(background);
    let header_height = if request.include_title {
        title_line_height + gap
    } else {
        0
    };
    let (content_width, content_height, view, background) =
        if let Some(legend_rect) = request.legend_rect {
            let legend = crop_rect(screenshot, scale, title_height, legend_rect)?;
            let width = figure.width() + gap + legend.width();
            let height = figure.height().max(legend.height());
            let mut composite = RgbaImage::from_pixel(width, height, background);
            composite
                .copy_from(&figure, 0, 0)
                .map_err(|error| error.to_string())?;
            composite
                .copy_from(&legend, figure.width() + gap, 0)
                .map_err(|error| error.to_string())?;
            (width, height, composite, background)
        } else {
            (figure.width(), figure.height(), figure, background)
        };
    let font = FontRef::try_from_slice(EXPORT_FONT)
        .map_err(|_| "Could not load the embedded export font.".to_owned())?;
    let lines = request
        .description
        .iter()
        .flat_map(|line| wrap_text(line, content_width as f32, &font, caption_size))
        .collect::<Vec<_>>();
    let width = content_width + 2 * margin;
    let height = margin
        + header_height
        + content_height
        + gap
        + lines.len() as u32 * caption_line_height
        + margin;
    let mut output = RgbaImage::from_pixel(width, height, background);
    if request.include_title {
        draw_text(
            &mut output,
            &font,
            margin,
            margin,
            request.title,
            title_size,
            title_color,
        );
    }
    let content_top = margin + header_height;
    output
        .copy_from(&view, margin, content_top)
        .map_err(|error| error.to_string())?;
    for (line_number, line) in lines.iter().enumerate() {
        draw_text(
            &mut output,
            &font,
            margin,
            content_top + content_height + gap + line_number as u32 * caption_line_height,
            line,
            caption_size,
            caption_color,
        );
    }
    Ok(output)
}

pub(crate) fn encode_image(format: ExportFormat, image: RgbaImage) -> Result<Vec<u8>, String> {
    match format {
        ExportFormat::Png => {
            let mut bytes = std::io::Cursor::new(Vec::new());
            DynamicImage::ImageRgba8(image)
                .write_to(&mut bytes, ImageFormat::Png)
                .map_err(|error| error.to_string())?;
            Ok(bytes.into_inner())
        }
        ExportFormat::Jpeg => {
            let mut bytes = std::io::Cursor::new(Vec::new());
            DynamicImage::ImageRgb8(DynamicImage::ImageRgba8(image).to_rgb8())
                .write_to(&mut bytes, ImageFormat::Jpeg)
                .map_err(|error| error.to_string())?;
            Ok(bytes.into_inner())
        }
        ExportFormat::Pdf => pdf_document(&image),
    }
}

fn pdf_image_stream(image: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut rgb = Vec::with_capacity(image.width() as usize * image.height() as usize * 3);
    for pixel in image.pixels() {
        rgb.extend_from_slice(&pixel.0[..3]);
    }
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&rgb).map_err(|error| error.to_string())?;
    encoder.finish().map_err(|error| error.to_string())
}

fn pdf_document(image: &RgbaImage) -> Result<Vec<u8>, String> {
    let stream = pdf_image_stream(image)?;
    let width = image.width();
    let height = image.height();
    let content = format!("q\n{width} 0 0 {height} 0 0 cm\n/Im0 Do\nQ\n");
    let mut pdf = Vec::new();
    let mut offsets = Vec::new();
    pdf.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");

    offsets.push(pdf.len());
    pdf.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
    offsets.push(pdf.len());
    pdf.extend_from_slice(b"2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n");
    offsets.push(pdf.len());
    pdf.extend_from_slice(
        format!(
            "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} {height}] /Resources << /XObject << /Im0 4 0 R >> >> /Contents 5 0 R >>\nendobj\n"
        )
        .as_bytes(),
    );
    offsets.push(pdf.len());
    pdf.extend_from_slice(
        format!(
            "4 0 obj\n<< /Type /XObject /Subtype /Image /Width {width} /Height {height} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode /Length {} >>\nstream\n",
            stream.len()
        )
        .as_bytes(),
    );
    pdf.extend_from_slice(&stream);
    pdf.extend_from_slice(b"\nendstream\nendobj\n");
    offsets.push(pdf.len());
    pdf.extend_from_slice(format!("5 0 obj\n<< /Length {} >>\nstream\n", content.len()).as_bytes());
    pdf.extend_from_slice(content.as_bytes());
    pdf.extend_from_slice(b"endstream\nendobj\n");

    let xref_start = pdf.len();
    let size = offsets.len() + 1;
    pdf.extend_from_slice(format!("xref\n0 {size}\n0000000000 65535 f \n").as_bytes());
    for offset in &offsets {
        pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref_start}\n%%EOF\n")
            .as_bytes(),
    );
    Ok(pdf)
}

fn text_colors(background: Rgba<u8>) -> ([u8; 3], [u8; 3]) {
    let luminance = 0.2126 * f32::from(background[0])
        + 0.7152 * f32::from(background[1])
        + 0.0722 * f32::from(background[2]);
    if luminance > 140.0 {
        ([28, 31, 29], [65, 70, 67])
    } else {
        ([238, 242, 236], [190, 200, 193])
    }
}

fn export_background(image: &RgbaImage) -> Rgba<u8> {
    use std::collections::HashMap;

    let (width, height) = image.dimensions();
    if width == 0 || height == 0 {
        return Rgba([0, 0, 0, 255]);
    }
    let step = (width.max(height) / 256).max(1);
    let mut counts = HashMap::<[u8; 4], usize>::new();
    let mut record = |x: u32, y: u32| {
        let pixel = image.get_pixel(x, y);
        let key = [pixel[0], pixel[1], pixel[2], 255];
        *counts.entry(key).or_default() += 1;
    };
    let mut x = 0;
    while x < width {
        record(x, 0);
        if height > 1 {
            record(x, height - 1);
        }
        x += step;
    }
    let mut y = 0;
    while y < height {
        record(0, y);
        if width > 1 {
            record(width - 1, y);
        }
        y += step;
    }
    counts
        .into_iter()
        .max_by_key(|(_, count)| *count)
        .map_or(Rgba([0, 0, 0, 255]), |(pixel, _)| Rgba(pixel))
}

fn crop_rect(
    screenshot: &RgbaImage,
    scale: f32,
    title_height: f32,
    rect: [f32; 4],
) -> Result<RgbaImage, String> {
    let [x, y, width, height] = rect;
    let left = (x * scale).round().max(0.0) as u32;
    let top = (title_height + y * scale).round().max(0.0) as u32;
    let width = (width * scale).round().max(1.0) as u32;
    let height = (height * scale).round().max(1.0) as u32;
    if left >= screenshot.width() || top >= screenshot.height() {
        return Err("The current view is outside the captured window.".into());
    }
    let width = width.min(screenshot.width() - left);
    let height = height.min(screenshot.height() - top);
    Ok(image::imageops::crop_imm(screenshot, left, top, width, height).to_image())
}

fn wrap_text(text: &str, max_width: f32, font: &FontRef<'_>, size: f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let candidate = if current.is_empty() {
            word.to_owned()
        } else {
            format!("{current} {word}")
        };
        if text_width(font, size, &candidate) <= max_width {
            current = candidate;
            continue;
        }
        if !current.is_empty() {
            lines.push(std::mem::take(&mut current));
        }
        if text_width(font, size, word) <= max_width {
            current = word.to_owned();
            continue;
        }
        for ch in word.chars() {
            let candidate = format!("{current}{ch}");
            if !current.is_empty() && text_width(font, size, &candidate) > max_width {
                lines.push(std::mem::take(&mut current));
            }
            current.push(ch);
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

fn text_width(font: &FontRef<'_>, size: f32, text: &str) -> f32 {
    let scaled = font.as_scaled(PxScale::from(size));
    text.chars()
        .map(|ch| scaled.h_advance(font.glyph_id(ch)))
        .sum()
}

fn draw_text(
    image: &mut RgbaImage,
    font: &FontRef<'_>,
    x: u32,
    y: u32,
    text: &str,
    size: f32,
    color: [u8; 3],
) {
    let scale = PxScale::from(size);
    let scaled = font.as_scaled(scale);
    let baseline = y as f32 + scaled.ascent();
    let mut caret = x as f32;
    for ch in text.chars() {
        let glyph_id = font.glyph_id(ch);
        let glyph = glyph_id.with_scale_and_position(scale, point(caret, baseline));
        if let Some(outlined) = font.outline_glyph(glyph) {
            let bounds = outlined.px_bounds();
            outlined.draw(|glyph_x, glyph_y, coverage| {
                let px = bounds.min.x as i32 + glyph_x as i32;
                let py = bounds.min.y as i32 + glyph_y as i32;
                if px < 0 || py < 0 || px as u32 >= image.width() || py as u32 >= image.height() {
                    return;
                }
                let pixel = image.get_pixel_mut(px as u32, py as u32);
                let coverage = coverage.clamp(0.0, 1.0);
                for channel in 0..3 {
                    pixel[channel] = (f32::from(pixel[channel]) * (1.0 - coverage)
                        + f32::from(color[channel]) * coverage)
                        .round() as u8;
                }
            });
        }
        caret += scaled.h_advance(glyph_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PANEL_GAP: f32 = 8.0;

    fn request<'a>(title: &'a str, description: &'a [String]) -> FigureCompositionRequest<'a> {
        FigureCompositionRequest {
            title,
            description,
            white_background: false,
            include_title: true,
            figure_rect: [100.0, 20.0, 300.0, 280.0],
            legend_rect: None,
            display_size: [400.0, 300.0],
            panel_gap: PANEL_GAP,
        }
    }

    #[test]
    fn exported_view_crops_window_and_adds_source_caption() {
        let screenshot = RgbaImage::from_pixel(400, 300, Rgba([180, 20, 30, 255]));
        let description = vec!["File: sample.nc".into(), "Dataset: /data".into()];
        let request = request("2D slice | H5Jive", &description);
        let result = compose_image(&request, &screenshot).unwrap();
        assert_eq!(result.width(), 340);
        assert_eq!(result.height(), 403);
        assert_eq!(*result.get_pixel(0, 0), Rgba([180, 20, 30, 255]));
        assert_eq!(
            *result.get_pixel(0, result.height() - 1),
            Rgba([180, 20, 30, 255])
        );
        assert_eq!(*result.get_pixel(20, 57), Rgba([180, 20, 30, 255]));
        assert!(result
            .enumerate_pixels()
            .any(|(_, y, pixel)| y >= 345 && *pixel != Rgba([180, 20, 30, 255])));
    }

    #[test]
    fn white_background_and_title_toggle_change_the_composition() {
        let screenshot = RgbaImage::from_pixel(400, 300, Rgba([180, 20, 30, 255]));
        let description = vec!["Dataset: /data".into()];
        let mut request = request("2D slice | H5Jive", &description);
        request.white_background = true;
        request.include_title = false;
        let result = compose_image(&request, &screenshot).unwrap();
        assert_eq!(result.width(), 340);
        assert_eq!(result.height(), 347);
        assert_eq!(*result.get_pixel(0, 0), Rgba([255, 255, 255, 255]));
        assert_eq!(*result.get_pixel(20, 20), Rgba([180, 20, 30, 255]));
    }

    #[test]
    fn pdf_export_embeds_the_composed_image() {
        let image = RgbaImage::from_pixel(4, 3, Rgba([10, 20, 30, 255]));
        let pdf = encode_image(ExportFormat::Pdf, image).unwrap();
        assert!(pdf.starts_with(b"%PDF-1.4"));
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("/MediaBox [0 0 4 3]"));
        assert!(text.contains("/Width 4 /Height 3"));
        assert!(text.contains("/Filter /FlateDecode"));
        assert!(text.ends_with("%%EOF\n"));
        let xref = text.find("xref\n0 6\n").unwrap();
        for (object, entry) in text[xref..].lines().skip(3).take(5).enumerate() {
            let offset = entry[..10].parse::<usize>().unwrap();
            assert!(pdf[offset..].starts_with(format!("{} 0 obj", object + 1).as_bytes()));
        }
    }

    #[test]
    fn exported_legend_is_composited_beside_the_figure() {
        let mut screenshot = RgbaImage::from_pixel(400, 300, Rgba([180, 20, 30, 255]));
        for y in 0..100 {
            for x in 200..250 {
                screenshot.put_pixel(x, y, Rgba([30, 160, 60, 255]));
            }
        }
        let description = vec!["Dataset: /data".into()];
        let mut request = request("World map | H5Jive", &description);
        request.figure_rect = [0.0, 0.0, 100.0, 100.0];
        request.legend_rect = Some([200.0, 0.0, 50.0, 100.0]);
        let result = compose_image(&request, &screenshot).unwrap();
        assert_eq!(result.width(), 198);
        assert_eq!(*result.get_pixel(0, 0), Rgba([180, 20, 30, 255]));
        assert_eq!(*result.get_pixel(20, 57), Rgba([180, 20, 30, 255]));
        assert_eq!(*result.get_pixel(128, 57), Rgba([30, 160, 60, 255]));
    }
}
