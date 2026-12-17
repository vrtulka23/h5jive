//! Native update installation and installation-layout mechanics.

use h5jive_data::{canonical_path, display_path};
#[cfg(any(target_os = "windows", test))]
use std::fs;
#[cfg(any(target_os = "windows", test))]
use std::time::{SystemTime, UNIX_EPOCH};
use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InstallOutcome {
    Completed,
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    DeferredUntilExit,
}

pub(crate) struct InstallPlan {
    install_root: PathBuf,
    #[cfg(not(target_os = "windows"))]
    bin_dir: Option<PathBuf>,
}

impl InstallPlan {
    pub(crate) fn prepare(install_root: &Path) -> Result<Self, String> {
        #[cfg(not(target_os = "windows"))]
        let bin_dir = update_bin_dir(install_root)?;
        Ok(Self {
            install_root: install_root.to_path_buf(),
            #[cfg(not(target_os = "windows"))]
            bin_dir,
        })
    }

    pub(crate) fn run(&self, version: &str, repository: &str) -> Result<InstallOutcome, String> {
        #[cfg(target_os = "windows")]
        {
            launch_windows_update(&self.install_root, version, repository)?;
            Ok(InstallOutcome::DeferredUntilExit)
        }
        #[cfg(not(target_os = "windows"))]
        {
            run_unix_update(
                &self.install_root,
                self.bin_dir.as_deref(),
                version,
                repository,
            )?;
            Ok(InstallOutcome::Completed)
        }
    }
}

pub(crate) fn installation_root(executable: &Path) -> Option<PathBuf> {
    let root = executable.parent()?;
    if is_install_root(root) && executable_name_is_h5jive(executable) {
        return Some(canonical_path(root));
    }

    #[cfg(target_os = "macos")]
    {
        let contents = root.parent()?;
        let app = contents.parent()?;
        if root
            .file_name()
            .is_some_and(|name| name == std::ffi::OsStr::new("MacOS"))
            && contents
                .file_name()
                .is_some_and(|name| name == std::ffi::OsStr::new("Contents"))
            && app
                .file_name()
                .is_some_and(|name| name == std::ffi::OsStr::new("H5Jive.app"))
        {
            let install_root = app.parent()?;
            if is_install_root(install_root) {
                return Some(canonical_path(install_root));
            }
        }
    }
    None
}

fn executable_name_is_h5jive(executable: &Path) -> bool {
    executable
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            name.eq_ignore_ascii_case("h5jive") || name.eq_ignore_ascii_case("h5jive.exe")
        })
}

fn is_install_root(path: &Path) -> bool {
    path.join("settings/runtime/DIPfile").is_file() || path.join("settings/DIPfile").is_file()
}

#[cfg(not(target_os = "windows"))]
fn invoked_bin_dir(install_root: &Path) -> Option<PathBuf> {
    let invoked = env::args_os().next()?;
    invoked_bin_dir_for(Path::new(&invoked), install_root)
}

#[cfg(not(target_os = "windows"))]
fn update_bin_dir(install_root: &Path) -> Result<Option<PathBuf>, String> {
    if let Some(configured) = env::var_os("H5JIVE_BIN_DIR") {
        return configured_bin_dir(Some(&configured), install_root);
    }
    Ok(invoked_bin_dir(install_root))
}

#[cfg(any(not(target_os = "windows"), test))]
fn configured_bin_dir(
    configured: Option<&std::ffi::OsStr>,
    install_root: &Path,
) -> Result<Option<PathBuf>, String> {
    let Some(configured) = configured else {
        return Ok(None);
    };
    let path = PathBuf::from(configured);
    if !path.is_absolute() {
        return Err(format!(
            "H5JIVE_BIN_DIR must be an absolute path: {}",
            display_path(&path)
        ));
    }
    let path = canonical_path(&path);
    if path.starts_with(canonical_path(install_root)) {
        return Ok(None);
    }
    Ok(Some(path))
}

#[cfg(any(not(target_os = "windows"), test))]
fn invoked_bin_dir_for(invoked: &Path, install_root: &Path) -> Option<PathBuf> {
    let path = invoked;
    let parent = path.parent()?;
    if parent.as_os_str().is_empty() {
        return None;
    }
    let parent = canonical_path(parent);
    if parent.starts_with(canonical_path(install_root)) {
        return None;
    }
    Some(parent)
}

fn installer_url(repository: &str, name: &str) -> String {
    let base = env::var("H5JIVE_INSTALLER_BASE")
        .unwrap_or_else(|_| format!("https://raw.githubusercontent.com/{repository}/main"));
    format!("{}/{name}", base.trim_end_matches('/'))
}

#[cfg(target_os = "windows")]
fn create_update_dir() -> Result<PathBuf, String> {
    let mut path = env::temp_dir();
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    path.push(format!("h5jive-update-{}-{nonce}", std::process::id()));
    fs::create_dir(&path)
        .map_err(|error| format!("Could not create {}: {error}", display_path(&path)))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o700));
    }
    Ok(path)
}

#[cfg(not(target_os = "windows"))]
fn run_unix_update(
    install_root: &Path,
    bin_dir: Option<&Path>,
    version: &str,
    repository: &str,
) -> Result<(), String> {
    run_unix_update_from_url(
        install_root,
        bin_dir,
        version,
        repository,
        &installer_url(repository, "install.sh"),
    )
}

#[cfg(not(target_os = "windows"))]
fn run_unix_update_from_url(
    install_root: &Path,
    bin_dir: Option<&Path>,
    version: &str,
    repository: &str,
    installer_url: &str,
) -> Result<(), String> {
    use std::process::Stdio;

    let mut curl = Command::new("curl")
        .args(["-fsSL", installer_url])
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|error| format!("curl is required to update H5Jive: {error}"))?;
    let Some(script) = curl.stdout.take() else {
        let _ = curl.kill();
        let _ = curl.wait();
        return Err("Could not stream the H5Jive installer from curl".into());
    };

    let mut command = Command::new("sh");
    command
        .arg("-s")
        .arg("--")
        .stdin(Stdio::from(script))
        .env("H5JIVE_INSTALL_DIR", install_root)
        .env("H5JIVE_REPOSITORY", repository);
    if let Some(bin_dir) = bin_dir {
        command.env("H5JIVE_BIN_DIR", bin_dir);
    }
    if version != "latest" {
        command.arg("--version").arg(version);
    }
    let mut installer = match command.spawn() {
        Ok(installer) => installer,
        Err(error) => {
            let _ = curl.kill();
            let _ = curl.wait();
            return Err(format!("Could not start the H5Jive installer: {error}"));
        }
    };
    let installer_status = installer
        .wait()
        .map_err(|error| format!("Could not wait for the H5Jive installer: {error}"))?;
    let curl_status = curl
        .wait()
        .map_err(|error| format!("Could not wait for curl: {error}"))?;
    if !curl_status.success() {
        return Err(format!(
            "Could not download the H5Jive installer: {curl_status}"
        ));
    }
    if !installer_status.success() {
        return Err(format!("H5Jive installer exited with {installer_status}"));
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn launch_windows_update(
    install_root: &Path,
    version: &str,
    repository: &str,
) -> Result<(), String> {
    use super::process::configure_hidden;

    let work = create_update_dir()?;
    let wrapper = work.join("update.ps1");
    let version_argument = if version == "latest" {
        String::new()
    } else {
        format!("-Version {} ", powershell_literal(version))
    };
    let script = format!(
        "$ErrorActionPreference = 'Stop'\n\
         $env:H5JIVE_REPOSITORY = {repository}\n\
         $work = Split-Path -Parent $PSCommandPath\n\
         $installer = Join-Path $work 'install.ps1'\n\
         try {{\n\
           $deadline = (Get-Date).AddMinutes(10)\n\
           while ($true) {{\n\
             $running = @(Get-Process -Name h5jive -ErrorAction SilentlyContinue)\n\
             if ($running.Count -eq 0) {{ break }}\n\
             if ((Get-Date) -ge $deadline) {{ throw 'H5Jive is still running. Close all H5Jive windows and run h5jive update again.' }}\n\
             Start-Sleep -Milliseconds 250\n\
           }}\n\
           & curl.exe -fsSL {url} -o $installer\n\
           if ($LASTEXITCODE -ne 0) {{ exit $LASTEXITCODE }}\n\
           & powershell.exe -NoProfile -ExecutionPolicy Bypass -File $installer {version_argument}-InstallDir {install}\n\
           exit $LASTEXITCODE\n\
         }} finally {{\n\
           Remove-Item -LiteralPath $installer -Force -ErrorAction SilentlyContinue\n\
           Remove-Item -LiteralPath $PSCommandPath -Force -ErrorAction SilentlyContinue\n\
         }}\n",
        repository = powershell_literal(repository),
        url = powershell_literal(&installer_url(repository, "install.ps1")),
        version_argument = version_argument,
        install = powershell_literal(&install_root.to_string_lossy()),
    );
    fs::write(&wrapper, script)
        .map_err(|error| format!("Could not create {}: {error}", display_path(&wrapper)))?;
    let mut powershell = Command::new("powershell.exe");
    powershell
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(&wrapper);
    configure_hidden(&mut powershell);
    let child = powershell.spawn().or_else(|_| {
        let mut pwsh = Command::new("pwsh.exe");
        pwsh.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(&wrapper);
        configure_hidden(&mut pwsh);
        pwsh.spawn()
    });
    if child.is_err() {
        let _ = fs::remove_dir_all(&work);
    }
    child
        .map(|_| ())
        .map_err(|error| format!("Could not start the Windows updater: {error}"))
}

#[cfg(target_os = "windows")]
fn powershell_literal(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    fn temp_root(name: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        env::temp_dir().join(format!(
            "h5jive_update_{name}_{}_{unique}",
            std::process::id()
        ))
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn unix_update_streams_the_installer_without_staging_a_script() {
        let root = temp_root("pipe");
        fs::create_dir_all(&root).unwrap();
        let script = root.join("install.sh");
        fs::write(
            &script,
            "#!/bin/sh\n\
             set -eu\n\
             {\n\
               printf '%s\\n' \"$#\"\n\
               printf '%s\\n' \"${1:-}\"\n\
               printf '%s\\n' \"${2:-}\"\n\
               printf '%s\\n' \"$H5JIVE_INSTALL_DIR\"\n\
               printf '%s\\n' \"${H5JIVE_BIN_DIR:-}\"\n\
               printf '%s\\n' \"$H5JIVE_REPOSITORY\"\n\
             } > \"$H5JIVE_INSTALL_DIR/pipe-result.txt\"\n",
        )
        .unwrap();
        let install_root = root.join("install");
        let bin_dir = root.join("bin");
        fs::create_dir_all(&install_root).unwrap();
        let url = format!("file://{}", script.display());
        run_unix_update_from_url(
            &install_root,
            Some(&bin_dir),
            "v9.9.9",
            "vrtulka23/h5jive",
            &url,
        )
        .unwrap();

        let result = fs::read_to_string(install_root.join("pipe-result.txt")).unwrap();
        let lines = result.lines().collect::<Vec<_>>();
        assert_eq!(
            lines,
            [
                "2",
                "--version",
                "v9.9.9",
                install_root.to_str().unwrap(),
                bin_dir.to_str().unwrap(),
                "vrtulka23/h5jive"
            ]
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn installation_root_requires_a_native_install_layout() {
        let root = temp_root("root");
        let runtime = root.join("settings/runtime");
        fs::create_dir_all(&runtime).unwrap();
        fs::write(runtime.join("DIPfile"), "").unwrap();
        let executable = root.join(if cfg!(windows) {
            "h5jive.exe"
        } else {
            "h5jive"
        });
        assert_eq!(installation_root(&executable), Some(canonical_path(&root)));

        let source_executable = root.join("target/debug/h5jive");
        assert_eq!(installation_root(&source_executable), None);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn installer_bin_dir_is_not_taken_from_inside_the_installation() {
        let root = temp_root("bin-root");
        assert_eq!(invoked_bin_dir_for(&root.join("h5jive"), &root), None);
        assert_eq!(
            invoked_bin_dir_for(&root.join("H5Jive.app/Contents/MacOS/h5jive"), &root),
            None
        );
        assert_eq!(
            invoked_bin_dir_for(&root.join("../bin/h5jive"), &root),
            Some(canonical_path(&root.join("../bin")))
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn configured_bin_dir_requires_an_absolute_path() {
        let root = temp_root("configured-relative");
        let error = configured_bin_dir(Some(OsStr::new("relative/bin")), &root).unwrap_err();
        assert!(error.contains("must be an absolute path"));
    }

    #[test]
    fn configured_bin_dir_ignores_paths_inside_the_installation() {
        let root = temp_root("configured-inside");
        let inside = root.join("bin");
        assert_eq!(
            configured_bin_dir(Some(inside.as_os_str()), &root).unwrap(),
            None
        );
    }

    #[test]
    fn configured_bin_dir_accepts_absolute_paths_outside_the_installation() {
        let root = temp_root("configured-outside");
        let outside = root.parent().unwrap().join("h5jive-bin");
        assert_eq!(
            configured_bin_dir(Some(outside.as_os_str()), &root).unwrap(),
            Some(canonical_path(&outside))
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn installation_root_detects_the_macos_installer_bundle() {
        let root = temp_root("macos");
        let runtime = root.join("settings/runtime");
        fs::create_dir_all(&runtime).unwrap();
        fs::write(runtime.join("DIPfile"), "").unwrap();
        let executable = root.join("H5Jive.app/Contents/MacOS/h5jive");
        assert_eq!(installation_root(&executable), Some(canonical_path(&root)));
        let _ = fs::remove_dir_all(root);
    }
}
