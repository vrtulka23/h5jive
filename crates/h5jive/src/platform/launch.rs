//! Native launch, console attachment, and display-environment integration.

#[cfg(target_os = "linux")]
const DETACHED_ENV: &str = "H5JIVE_DETACHED";
#[cfg(target_os = "linux")]
const XDG_TOPLEVEL_SET_APP_ID: u32 = 3;

#[cfg(any(target_os = "linux", test))]
pub(crate) fn should_detach_from_terminal(
    already_detached: bool,
    attached_to_terminal: bool,
) -> bool {
    attached_to_terminal && !already_detached
}

#[cfg(target_os = "linux")]
pub(crate) fn detach_from_terminal() -> bool {
    use std::io::IsTerminal;
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};

    let attached = std::io::stdin().is_terminal()
        || std::io::stdout().is_terminal()
        || std::io::stderr().is_terminal();
    if !should_detach_from_terminal(std::env::var_os(DETACHED_ENV).is_some(), attached) {
        return false;
    }

    let program = detach_program();
    let mut command = Command::new(&program);
    command
        .args(std::env::args_os().skip(1))
        .env(DETACHED_ENV, "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    match command.spawn() {
        Ok(_) => true,
        Err(error) => {
            eprintln!("Could not detach H5Jive from the terminal: {error}");
            false
        }
    }
}

#[cfg(target_os = "linux")]
fn detach_program() -> std::path::PathBuf {
    let Some(appimage) = std::env::var_os("APPIMAGE") else {
        return std::env::current_exe().unwrap_or_else(|_| "h5jive".into());
    };
    let Some(appdir) = std::env::var_os("APPDIR") else {
        return std::env::current_exe().unwrap_or_else(|_| "h5jive".into());
    };
    let inside_appimage = std::env::current_exe()
        .ok()
        .is_some_and(|executable| executable.starts_with(std::path::Path::new(&appdir)));
    let appimage = std::path::PathBuf::from(appimage);
    if inside_appimage && appimage.is_absolute() && appimage.is_file() {
        appimage
    } else {
        std::env::current_exe().unwrap_or_else(|_| "h5jive".into())
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn set_wayland_app_id(window: &winit::window::Window, app_id: &str) {
    use std::ffi::{CStr, CString};
    use winit::platform::wayland::WindowExtWayland;

    let Some(proxy) = window.xdg_toplevel() else {
        return;
    };
    let Ok(app_id) = CString::new(app_id) else {
        return;
    };
    let proxy = proxy.as_ptr().cast::<wayland_sys::client::wl_proxy>();
    unsafe {
        use wayland_sys::client::*;

        let handle = wayland_client_handle();
        let class = wayland_sys::ffi_dispatch!(handle, wl_proxy_get_class, proxy);
        if class.is_null() || CStr::from_ptr(class).to_bytes() != b"xdg_toplevel" {
            return;
        }
        let mut argument = wayland_sys::common::wl_argument { s: app_id.as_ptr() };
        let arguments = std::slice::from_mut(&mut argument).as_mut_ptr();
        wayland_sys::ffi_dispatch!(
            handle,
            wl_proxy_marshal_array,
            proxy,
            XDG_TOPLEVEL_SET_APP_ID,
            arguments
        );
    }
}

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

#[cfg(test)]
mod tests {
    use super::should_detach_from_terminal;

    #[test]
    fn terminal_detachment_is_skipped_when_already_detached() {
        assert!(should_detach_from_terminal(false, true));
        assert!(!should_detach_from_terminal(true, true));
        assert!(!should_detach_from_terminal(false, false));
    }
}
