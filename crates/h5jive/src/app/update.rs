use super::{App, NoticeKind, UpdateStatus};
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

pub(super) const DEFAULT_REPOSITORY: &str = "vrtulka23/h5jive";

enum UpdateCommand {
    Help,
    Run(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ReleaseInfo {
    pub(super) tag: String,
    pub(super) version: String,
    pub(super) is_newer: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct UpdateCheckRequest {
    pub(super) repository: String,
    pub(super) manual: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct UpdateInstallRequest {
    pub(super) repository: String,
    pub(super) version: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum InstallOutcome {
    Completed,
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    DeferredUntilExit,
}

pub(super) fn run(args: &[String]) -> Result<(), String> {
    let command = parse_update_args(args)?;
    let version = match command {
        UpdateCommand::Help => {
            print_update_help();
            return Ok(());
        }
        UpdateCommand::Run(version) => version,
    };
    run_release(&version, None).map(|_| ())
}

pub(super) fn install_release(repository: &str, version: &str) -> Result<InstallOutcome, String> {
    if !valid_release_tag(version) {
        return Err(format!("Invalid release tag: {version}"));
    }
    let repository = normalize_repository(repository)?;
    run_release(version, Some(&repository))
}

fn run_release(version: &str, repository_override: Option<&str>) -> Result<InstallOutcome, String> {
    if let Some(appimage) = env::var_os("APPIMAGE") {
        return Err(format!(
            "AppImage self-update is not supported yet. Replace {} with the latest AppImage from https://github.com/{DEFAULT_REPOSITORY}/releases/latest.",
            display_path(Path::new(&appimage))
        ));
    }
    let configured_repository = repository_override
        .map(str::to_owned)
        .or_else(|| env::var("H5JIVE_REPOSITORY").ok())
        .unwrap_or_else(|| DEFAULT_REPOSITORY.to_owned());
    let repository = normalize_repository(&configured_repository)?;

    let executable = env::current_exe()
        .map_err(|error| format!("Could not locate the running H5Jive executable: {error}"))?;
    let executable = canonical_path(&executable);
    let install_root = installation_root(&executable).ok_or_else(|| {
        format!(
            "{} is not a native H5Jive installation managed by the release installers. Update a source checkout with git and cargo, or reinstall from https://github.com/{repository}/releases/latest.",
            display_path(&executable)
        )
    })?;
    #[cfg(not(target_os = "windows"))]
    let bin_dir = update_bin_dir(&install_root)?;
    let target = if version == "latest" {
        "the latest release".to_owned()
    } else {
        version.to_owned()
    };
    println!(
        "Updating H5Jive at {} to {target}.",
        display_path(&install_root)
    );

    #[cfg(target_os = "windows")]
    {
        launch_windows_update(&install_root, version, &repository)?;
        println!("The updater will replace H5Jive after this process exits.");
        return Ok(InstallOutcome::DeferredUntilExit);
    }

    #[cfg(not(target_os = "windows"))]
    {
        run_unix_update(&install_root, bin_dir.as_deref(), version, &repository)?;
        println!("H5Jive update complete. Start h5jive again to use the new version.");
        Ok(InstallOutcome::Completed)
    }
}

pub(super) fn latest_release(repository: &str) -> Result<ReleaseInfo, String> {
    let repository = normalize_repository(repository)?;
    let url = format!("https://github.com/{repository}/releases/latest");
    let mut command = curl_command();
    command.args([
        "--connect-timeout",
        "5",
        "--max-time",
        "15",
        "-fsSL",
        "-o",
        null_device(),
        "-w",
        "%{url_effective}",
        &url,
    ]);
    let output = command
        .output()
        .map_err(|error| format!("curl is required to check for H5Jive updates: {error}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr.trim();
        return Err(if detail.is_empty() {
            format!(
                "Could not check {repository} for updates: {}",
                output.status
            )
        } else {
            format!("Could not check {repository} for updates: {detail}")
        });
    }
    let effective_url = String::from_utf8_lossy(&output.stdout);
    let tag = release_tag_from_url(effective_url.trim())?;
    let latest = parse_release_version(&tag)?;
    let current = parse_release_version(env!("CARGO_PKG_VERSION"))?;
    Ok(ReleaseInfo {
        version: tag.trim_start_matches('v').to_owned(),
        tag,
        is_newer: latest > current,
    })
}

pub(super) fn normalize_repository(value: &str) -> Result<String, String> {
    let value = value.trim().trim_end_matches('/');
    let mut path = value;
    for prefix in [
        "https://github.com/",
        "http://github.com/",
        "github.com/",
        "git@github.com:",
    ] {
        if let Some(rest) = path.strip_prefix(prefix) {
            path = rest;
            break;
        }
    }
    let path = path.strip_suffix(".git").unwrap_or(path);
    let mut parts = path.split('/');
    let owner = parts.next().unwrap_or_default();
    let repository = parts.next().unwrap_or_default();
    if owner.is_empty()
        || repository.is_empty()
        || parts.next().is_some()
        || !repository_component_is_valid(owner)
        || !repository_component_is_valid(repository)
    {
        return Err(format!(
            "Expected a GitHub owner/repository or URL, got {value:?}"
        ));
    }
    Ok(format!("{owner}/{repository}"))
}

fn repository_component_is_valid(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

fn release_tag_from_url(url: &str) -> Result<String, String> {
    let tag = url
        .rsplit_once("/tag/")
        .map(|(_, tag)| tag.trim_end_matches('/'))
        .filter(|tag| valid_release_tag(tag) && *tag != "latest")
        .ok_or_else(|| format!("Could not identify the latest release from {url}"))?;
    Ok(tag.to_owned())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct ReleaseVersion {
    major: u64,
    minor: u64,
    patch: u64,
}

fn parse_release_version(value: &str) -> Result<ReleaseVersion, String> {
    let value = value.trim().strip_prefix('v').unwrap_or(value.trim());
    let core = value.split(['-', '+']).next().unwrap_or(value);
    let mut parts = core.split('.');
    let major = parse_version_component(parts.next(), value)?;
    let minor = parse_version_component(parts.next(), value)?;
    let patch = parse_version_component(parts.next(), value)?;
    if parts.next().is_some() {
        return Err(format!("Invalid release version: {value}"));
    }
    Ok(ReleaseVersion {
        major,
        minor,
        patch,
    })
}

fn parse_version_component(component: Option<&str>, value: &str) -> Result<u64, String> {
    component
        .filter(|component| !component.is_empty())
        .and_then(|component| component.parse().ok())
        .ok_or_else(|| format!("Invalid release version: {value}"))
}

pub(super) fn curl_command() -> Command {
    #[cfg(target_os = "windows")]
    let program = "curl.exe";
    #[cfg(not(target_os = "windows"))]
    let program = "curl";
    let command = Command::new(program);
    #[cfg(target_os = "windows")]
    let mut command = command;
    #[cfg(target_os = "windows")]
    {
        configure_hidden(&mut command);
    }
    command
}

#[cfg(target_os = "windows")]
fn configure_hidden(command: &mut Command) {
    use std::os::windows::process::CommandExt;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

fn null_device() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "NUL"
    }
    #[cfg(not(target_os = "windows"))]
    {
        "/dev/null"
    }
}

impl App {
    pub(super) fn start_automatic_update_check(&mut self) {
        if !self.settings.update_check_on_startup || self.workspace.updater.startup_check_started {
            return;
        }
        self.workspace.updater.startup_check_started = true;
        self.start_update_check(false);
    }

    pub(super) fn start_manual_update_check(&mut self) {
        if self.workspace.updater.install_job.is_busy() {
            self.show_notice(
                NoticeKind::Warning,
                "Wait for the current H5Jive update to finish before checking again.",
            );
            return;
        }
        self.start_update_check(true);
    }

    fn start_update_check(&mut self, manual: bool) {
        let repository = self.settings.update_repository.clone();
        let check_repository = repository.clone();
        self.workspace.updater.status = UpdateStatus::Checking;
        self.workspace.updater.check_job.start(
            UpdateCheckRequest {
                repository: repository.clone(),
                manual,
            },
            move |_| latest_release(&check_repository),
        );
        if manual {
            self.show_notice(
                NoticeKind::Info,
                format!("Checking {repository} for updates..."),
            );
        }
    }

    pub(super) fn start_update_install(&mut self, tag: String, version: String) {
        if self.workspace.updater.install_job.is_busy() {
            return;
        }
        let repository = self.settings.update_repository.clone();
        self.workspace.updater.status = UpdateStatus::Installing {
            version: version.clone(),
        };
        self.workspace.updater.install_job.start(
            UpdateInstallRequest {
                repository: repository.clone(),
                version: tag.clone(),
            },
            move |_| install_release(&repository, &tag),
        );
        self.show_notice(NoticeKind::Info, format!("Installing H5Jive v{version}..."));
    }

    pub(super) fn poll_update_jobs(&mut self) {
        if let Some((request, result)) = self
            .workspace
            .updater
            .check_job
            .poll("Update checker stopped unexpectedly.")
        {
            match result {
                Ok(release) => {
                    if release.is_newer {
                        self.workspace.updater.status = UpdateStatus::Available {
                            tag: release.tag.clone(),
                            version: release.version.clone(),
                        };
                        self.show_notice(
                            NoticeKind::Info,
                            format!(
                                "H5Jive v{} is available. Open H5Jive > Update to install it.",
                                release.version
                            ),
                        );
                    } else {
                        self.workspace.updater.status = UpdateStatus::UpToDate {
                            version: release.version.clone(),
                        };
                        if request.manual {
                            self.show_notice(
                                NoticeKind::Success,
                                format!("H5Jive v{} is up to date.", release.version),
                            );
                        }
                    }
                }
                Err(error) => {
                    self.workspace.updater.status = UpdateStatus::Failed;
                    if request.manual {
                        self.show_notice(NoticeKind::Error, error);
                    }
                }
            }
        }

        if let Some((request, result)) = self
            .workspace
            .updater
            .install_job
            .poll("H5Jive updater stopped unexpectedly.")
        {
            let version = request.version.trim_start_matches('v').to_owned();
            match result {
                Ok(InstallOutcome::Completed) => {
                    self.workspace.updater.status = UpdateStatus::Installed {
                        version: version.clone(),
                    };
                    self.show_notice(
                        NoticeKind::Success,
                        format!("H5Jive v{version} installed. Restart H5Jive to use it."),
                    );
                }
                Ok(InstallOutcome::DeferredUntilExit) => {
                    self.workspace.updater.status = UpdateStatus::Deferred { version };
                    self.show_notice(
                        NoticeKind::Info,
                        "The updater is ready. Close H5Jive to finish installing the update.",
                    );
                }
                Err(error) => {
                    self.workspace.updater.status = UpdateStatus::Failed;
                    self.show_notice(NoticeKind::Error, error);
                }
            }
        }
    }
}

fn parse_update_args(args: &[String]) -> Result<UpdateCommand, String> {
    let mut version = "latest".to_owned();
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "-h" | "--help" => return Ok(UpdateCommand::Help),
            "--version" => {
                let Some(value) = args.get(index + 1) else {
                    return Err("h5jive update --version requires a release tag".into());
                };
                if !valid_release_tag(value) {
                    return Err(format!("Invalid release tag: {value}"));
                }
                version = value.clone();
                index += 2;
            }
            argument => return Err(format!("unknown update option: {argument}")),
        }
    }
    Ok(UpdateCommand::Run(version))
}

fn valid_release_tag(value: &str) -> bool {
    value == "latest"
        || (!value.is_empty()
            && value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-')))
}

fn print_update_help() {
    println!(
        "H5Jive update [--version TAG]\n\
         Updates a native H5Jive installation from the official release assets.\n\
         --version TAG  Install a specific release tag instead of the latest release."
    );
}

fn installation_root(executable: &Path) -> Option<PathBuf> {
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

    #[test]
    fn update_args_accept_latest_and_explicit_tags() {
        assert!(matches!(
            parse_update_args(&[]).unwrap(),
            UpdateCommand::Run(version) if version == "latest"
        ));
        assert!(matches!(
            parse_update_args(&["--version".into(), "v0.3.0".into()]).unwrap(),
            UpdateCommand::Run(version) if version == "v0.3.0"
        ));
        assert!(matches!(
            parse_update_args(&["--help".into()]).unwrap(),
            UpdateCommand::Help
        ));
        assert!(parse_update_args(&["--version".into()]).is_err());
        assert!(parse_update_args(&["--version".into(), "bad tag".into()]).is_err());
        assert!(parse_update_args(&["--unknown".into()]).is_err());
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
    fn repository_settings_accept_owner_names_and_github_urls() {
        for value in [
            "vrtulka23/h5jive",
            "https://github.com/vrtulka23/h5jive",
            "http://github.com/vrtulka23/h5jive/",
            "github.com/vrtulka23/h5jive.git",
            "git@github.com:vrtulka23/h5jive",
        ] {
            assert_eq!(normalize_repository(value).unwrap(), "vrtulka23/h5jive");
        }
        assert!(normalize_repository("vrtulka23").is_err());
        assert!(normalize_repository("a/b/c").is_err());
        assert!(normalize_repository("bad owner/repo").is_err());
    }

    #[test]
    fn release_versions_compare_numerically() {
        assert_eq!(
            parse_release_version("v0.2.7").unwrap(),
            ReleaseVersion {
                major: 0,
                minor: 2,
                patch: 7,
            }
        );
        assert!(
            parse_release_version("v0.10.0").unwrap() > parse_release_version("0.9.9").unwrap()
        );
        assert!(parse_release_version("v1.0.0-rc.1").is_ok());
        assert!(parse_release_version("v1.0").is_err());
        assert!(parse_release_version("latest").is_err());
    }

    #[test]
    fn latest_release_is_read_from_the_redirect_target() {
        assert_eq!(
            release_tag_from_url("https://github.com/vrtulka23/h5jive/releases/tag/v0.2.8")
                .unwrap(),
            "v0.2.8"
        );
        assert!(release_tag_from_url("https://github.com/vrtulka23/h5jive").is_err());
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
