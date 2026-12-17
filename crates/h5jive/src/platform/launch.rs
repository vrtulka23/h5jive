//! Native console attachment and display-environment integration.

#[cfg(target_os = "windows")]
pub(crate) fn attach_to_parent_console() {
    use std::ptr;
    use windows_sys::Win32::{
        Foundation::{GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE},
        Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING},
        System::Console::{
            AttachConsole, GetStdHandle, SetStdHandle, ATTACH_PARENT_PROCESS, STD_ERROR_HANDLE,
            STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
        },
    };

    unsafe {
        if AttachConsole(ATTACH_PARENT_PROCESS) == 0 {
            return;
        }
        for (std_handle, device) in [
            (STD_INPUT_HANDLE, "CONIN$"),
            (STD_OUTPUT_HANDLE, "CONOUT$"),
            (STD_ERROR_HANDLE, "CONOUT$"),
        ] {
            let existing = GetStdHandle(std_handle);
            if !existing.is_null() && existing != INVALID_HANDLE_VALUE {
                continue;
            }
            let device: Vec<u16> = device.encode_utf16().chain(std::iter::once(0)).collect();
            let handle = CreateFileW(
                device.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                ptr::null(),
                OPEN_EXISTING,
                0,
                ptr::null_mut(),
            );
            if !handle.is_null() && handle != INVALID_HANDLE_VALUE {
                SetStdHandle(std_handle, handle);
            }
        }
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn prefer_xwayland_for_file_drops() {
    // dear-app constructs winit's event loop internally. Winit 0.30 chooses
    // Wayland before X11 when both displays are advertised, but its Wayland
    // backend does not deliver file-drop events.
    if std::env::var("DISPLAY").is_ok_and(|display| !display.is_empty())
        && std::env::var("H5JIVE_WINDOW_BACKEND").as_deref() != Ok("wayland")
    {
        std::env::remove_var("WAYLAND_DISPLAY");
        std::env::remove_var("WAYLAND_SOCKET");
    }
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn prefer_xwayland_for_file_drops() {}

#[cfg(target_os = "linux")]
pub(crate) fn was_wayland_session() -> bool {
    ["WAYLAND_DISPLAY", "WAYLAND_SOCKET"]
        .iter()
        .any(|name| std::env::var(name).is_ok_and(|value| !value.is_empty()))
        || std::env::var("XDG_SESSION_TYPE").as_deref() == Ok("wayland")
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn was_wayland_session() -> bool {
    false
}

pub(crate) fn display_backend_name(
    window: &winit::window::Window,
    wayland_session: bool,
) -> Option<&'static str> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::AppKit(_) => Some("WindowServer"),
        RawWindowHandle::Win32(_) => Some("Windows"),
        RawWindowHandle::Wayland(_) => Some("Wayland"),
        RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_) if wayland_session => Some("XWayland"),
        RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_) => Some("X11"),
        _ => None,
    }
}
