fn file_browser_program() -> Option<&'static str> {
    #[cfg(target_os = "macos")]
    {
        Some("open")
    }
    #[cfg(target_os = "windows")]
    {
        Some("explorer")
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Some("xdg-open")
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", unix)))]
    {
        None
    }
}

pub(crate) fn file_browser_command(
    directory: &std::path::Path,
) -> std::io::Result<std::process::Command> {
    let program = file_browser_program().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "no system file browser is available for this platform",
        )
    })?;
    let mut command = std::process::Command::new(program);
    command.arg(directory);
    Ok(command)
}

pub(crate) fn open_directory_in_file_browser(directory: &std::path::Path) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    {
        file_browser_command(directory)?.spawn()?;
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let status = file_browser_command(directory)?.status()?;
        if status.success() {
            Ok(())
        } else {
            Err(std::io::Error::other(format!(
                "{} exited with {status}",
                file_browser_program().unwrap_or("file browser")
            )))
        }
    }
}
