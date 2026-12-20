use super::{App, NoticeKind, UpdateStatus};
use crate::platform::process::{curl_command, null_device};
use crate::platform::update::{installation_root, InstallOutcome, InstallPlan};
use h5jive_data::{canonical_path, display_path};
use std::{env, path::Path};

pub(super) const DEFAULT_REPOSITORY: &str = "vrtulka23/h5jive";

enum UpdateCommand {
    Help,
    Run(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ReleaseInfo {
    pub(super) tag: String,
    pub(super) version: String,
    pub(super) release_url: String,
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
    let plan = InstallPlan::prepare(&install_root)?;
    let target = if version == "latest" {
        "the latest release".to_owned()
    } else {
        version.to_owned()
    };
    println!(
        "Updating H5Jive at {} to {target}.",
        display_path(&install_root)
    );
    let outcome = plan.run(version, &repository)?;
    match outcome {
        InstallOutcome::Completed => {
            println!("H5Jive update complete. Start h5jive again to use the new version.");
        }
        InstallOutcome::DeferredUntilExit => {
            println!("The updater will replace H5Jive after this process exits.");
        }
    }
    Ok(outcome)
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
    let release_url = release_page_url(&repository, &tag);
    let latest = parse_release_version(&tag)?;
    let current = parse_release_version(env!("CARGO_PKG_VERSION"))?;
    Ok(ReleaseInfo {
        version: tag.trim_start_matches('v').to_owned(),
        tag,
        release_url,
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

fn release_page_url(repository: &str, tag: &str) -> String {
    format!("https://github.com/{repository}/releases/tag/{tag}")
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
        self.workspace.updater.release_url = None;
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
                        self.workspace.updater.release_url = Some(release.release_url.clone());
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
                        self.workspace.updater.release_url = None;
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
                    self.workspace.updater.release_url = None;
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
                    self.workspace.updater.release_url = None;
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

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(
            release_page_url("vrtulka23/h5jive", "v0.2.8"),
            "https://github.com/vrtulka23/h5jive/releases/tag/v0.2.8"
        );
        assert!(release_tag_from_url("https://github.com/vrtulka23/h5jive").is_err());
    }
}
