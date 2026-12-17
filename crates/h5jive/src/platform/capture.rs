//! Native application-window capture.

use image::RgbaImage;

pub(crate) fn capture_current_window() -> Result<RgbaImage, String> {
    let window = xcap::Window::all()
        .map_err(|error| error.to_string())?
        .into_iter()
        .find(|window| window.pid().ok() == Some(std::process::id()))
        .ok_or("Application window was not available for capture.")?;
    window.capture_image().map_err(|error| error.to_string())
}
