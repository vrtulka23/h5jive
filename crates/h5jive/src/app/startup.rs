//! Session-only GUI launch choices, applied after runtime defaults and source discovery.
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum StartupMapping {
    Plot(PlotMapping),
    Profiles,
    Scalar,
    Rgb,
    Preset(String),
}

impl StartupMapping {
    fn parse(value: &str) -> Result<Self, String> {
        if let Some(mapping) = PlotMapping::from_key(value) {
            return Ok(Self::Plot(mapping));
        }
        match value {
            "profiles" => Ok(Self::Profiles),
            "scalar" => Ok(Self::Scalar),
            "rgb" => Ok(Self::Rgb),
            _ => value.strip_prefix("preset:").filter(|name| !name.trim().is_empty())
                .map(|name| Self::Preset(name.to_owned()))
                .ok_or_else(|| format!("unknown mapping {value:?}; use line, histogram, scatter, profiles, scalar, rgb, or preset:KEY")),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct StartupView {
    pub view: ViewMode,
    pub mapping: Option<StartupMapping>,
}

impl StartupView {
    pub fn new(view: ViewMode) -> Self {
        Self {
            view,
            mapping: None,
        }
    }

    fn from_flag(flag: &str) -> Option<Self> {
        let view = match flag {
            "--view-table" => ViewMode::Data,
            "--view-metadata" => ViewMode::Metadata,
            "--view-plot" => ViewMode::Profiles1d,
            "--view-plane" => ViewMode::Slice2d,
            "--view-space" => ViewMode::Spatial3d,
            "--view-map" => ViewMode::WorldMap,
            "--view-globe" => ViewMode::Globe,
            "--view-profiles" => {
                return Some(Self {
                    view: ViewMode::Profiles1d,
                    mapping: Some(StartupMapping::Profiles),
                })
            }
            _ => {
                let key = flag.strip_prefix("--view-")?;
                return Some(Self {
                    view: ViewMode::Profiles1d,
                    mapping: Some(StartupMapping::Plot(PlotMapping::from_key(key)?)),
                });
            }
        };
        Some(Self::new(view))
    }

    fn validate(&self) -> Result<(), String> {
        let compatible = match &self.mapping {
            None => true,
            Some(StartupMapping::Plot(_) | StartupMapping::Profiles) => {
                self.view == ViewMode::Profiles1d
            }
            Some(StartupMapping::Scalar) => matches!(
                self.view,
                ViewMode::Slice2d | ViewMode::Spatial3d | ViewMode::WorldMap | ViewMode::Globe
            ),
            Some(StartupMapping::Rgb | StartupMapping::Preset(_)) => matches!(
                self.view,
                ViewMode::Slice2d | ViewMode::WorldMap | ViewMode::Globe
            ),
        };
        if compatible {
            Ok(())
        } else {
            Err(format!(
                "the requested mapping is incompatible with {}",
                self.view.title()
            ))
        }
    }
}

pub(super) fn parse_startup_args(
    args: &[String],
) -> Result<(bool, Option<StartupView>, Vec<(PathBuf, Option<String>)>), String> {
    let mut inspect = false;
    let mut view = None;
    let mut mapping = None;
    let mut inputs = Vec::new();
    let mut literal_paths = false;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if !literal_paths && arg == "--" {
            literal_paths = true;
            continue;
        }
        if !literal_paths && arg == "--inspect" {
            inspect = true;
            continue;
        }
        if !literal_paths && (arg == "--mapping" || arg.starts_with("--mapping=")) {
            let value = arg
                .strip_prefix("--mapping=")
                .or_else(|| args.next().map(String::as_str))
                .ok_or("--mapping requires a mapping name")?;
            if mapping.replace(StartupMapping::parse(value)?).is_some() {
                return Err("specify only one --mapping option".into());
            }
            continue;
        }
        if !literal_paths && arg.starts_with("--view-") {
            let requested =
                StartupView::from_flag(arg).ok_or_else(|| format!("unknown view option: {arg}"))?;
            if view.replace(requested).is_some() {
                return Err("specify only one --view-* option".into());
            }
            continue;
        }
        if !literal_paths && arg.starts_with('-') {
            return Err(format!("unknown option: {arg}"));
        }
        inputs.push(parse_input_spec(arg)?);
    }
    if let Some(mapping) = mapping {
        if view.is_none() {
            if matches!(mapping, StartupMapping::Plot(_) | StartupMapping::Profiles) {
                view = Some(StartupView::new(ViewMode::Profiles1d));
            } else {
                return Err("an image --mapping requires --view-plane, --view-space, --view-map, or --view-globe".into());
            }
        }
        // An explicit mapping takes precedence over a view shortcut, regardless of order.
        view.as_mut().unwrap().mapping = Some(mapping);
    }
    if inputs.len() > 2 {
        return Err("expected at most two file paths".into());
    }
    if view.is_some() && !inputs.iter().any(|(_, dataset)| dataset.is_some()) {
        return Err("a --view-* or --mapping option requires FILE:/DATASET".into());
    }
    if inspect && view.is_some() {
        return Err("--inspect cannot be combined with --view-* or --mapping".into());
    }
    if let Some(view) = &view {
        view.validate()?;
    }
    Ok((inspect, view, inputs))
}

impl App {
    pub(super) fn apply_startup_view(&mut self, requested: &StartupView) -> Result<(), String> {
        self.pane.view = requested.view;
        if requested.mapping.is_none() {
            return Ok(());
        }
        self.refresh_selected_view();
        let array = self.session.selection.as_ref().and_then(|selection| {
            find_entry(&self.session.files[selection.file].tree, &selection.path)
        }).is_some_and(|entry| matches!(&entry.kind, Kind::Dataset { numeric: true, shape } if (1..=4).contains(&shape.len()) && !shape.contains(&0)));
        if self.pane.view != requested.view || !array {
            return Err("the requested mapping is unavailable for the selected dataset".into());
        }
        match requested.mapping.as_ref().unwrap() {
            StartupMapping::Plot(mapping) => {
                if self.source_is_rgb_only() {
                    return Err("plot mappings require a scalar numeric dataset".into());
                }
                self.pane.plot.select_mapping(*mapping);
                self.pane.plot.xy_lines = *mapping == PlotMapping::Line;
            }
            StartupMapping::Profiles => {
                self.pane.plot.select_mapping(PlotMapping::Line);
                self.pane.plot.xy_lines = false;
            }
            mapping => {
                if matches!(requested.view, ViewMode::WorldMap | ViewMode::Globe)
                    && self.selected_geo_source().is_none()
                {
                    return Err(
                        "the selected dataset has no supported map/globe coordinates".into(),
                    );
                }
                self.apply_startup_color(mapping)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLAGS: &[&str] = &[
        "--view-table",
        "--view-metadata",
        "--view-plot",
        "--view-profiles",
        "--view-line",
        "--view-histogram",
        "--view-scatter",
        "--view-plane",
        "--view-space",
        "--view-map",
        "--view-globe",
    ];

    fn parse(
        args: &[&str],
    ) -> Result<(bool, Option<StartupView>, Vec<(PathBuf, Option<String>)>), String> {
        parse_startup_args(&args.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>())
    }

    #[test]
    fn startup_mapping_flags_use_current_names_and_explicit_precedence() {
        for flag in FLAGS {
            let (_, view, _) = parse(&[flag, "data.h5:/values"]).unwrap();
            assert!(view.is_some());
            assert!(parse(&[flag, "data.h5"]).is_err());
            assert!(!uses_parent_console(&[
                flag.to_string(),
                "data.h5:/values".into()
            ]));
        }
        for flag in [
            "--view-data",
            "--view-1d-profiles",
            "--view-2d-slice",
            "--view-3d",
            "--view-world-map",
            "--view-plot-histogram",
        ] {
            assert!(parse(&[flag, "data.h5:/values"]).is_err());
        }
        for args in [
            vec![
                "--mapping",
                "scatter",
                "--view-histogram",
                "data.h5:/values",
            ],
            vec!["--view-histogram", "--mapping=scatter", "data.h5:/values"],
        ] {
            let (_, view, _) = parse(&args).unwrap();
            assert_eq!(
                view.unwrap().mapping,
                Some(StartupMapping::Plot(PlotMapping::Scatter))
            );
        }
        assert_eq!(
            parse(&["--mapping", "scatter", "data.h5:/values"])
                .unwrap()
                .1
                .unwrap()
                .view,
            ViewMode::Profiles1d
        );
        for args in [
            vec!["--mapping"],
            vec!["--mapping="],
            vec!["--mapping", "unknown", "data.h5:/values"],
            vec!["--view-map", "--mapping", "histogram", "data.h5:/values"],
            vec!["--view-space", "--mapping", "rgb", "data.h5:/values"],
            vec!["--mapping", "rgb", "data.h5:/values"],
            vec!["--view-plane", "--mapping", "preset:", "data.h5:/values"],
            vec![
                "--mapping",
                "line",
                "--mapping",
                "scatter",
                "data.h5:/values",
            ],
            vec!["--inspect", "--mapping", "line", "data.h5:/values"],
        ] {
            assert!(parse(&args).is_err(), "{args:?}");
        }
        let (_, view, inputs) = parse(&["--", "--view-scatter"]).unwrap();
        assert!(view.is_none());
        assert_eq!(inputs[0].0, PathBuf::from("--view-scatter"));
    }

    #[cfg(unix)]
    #[test]
    fn startup_shell_forwards_every_view_and_mapping_with_spaced_paths() {
        use std::os::unix::fs::PermissionsExt;
        let workspace = h5jive_data::TempWorkspace::new("startup-launcher-test").unwrap();
        let root = workspace.path();
        std::fs::write(
            root.join("h5jive.sh"),
            include_str!("../../../../h5jive.sh"),
        )
        .unwrap();
        std::fs::create_dir_all(root.join("target/release")).unwrap();
        let binary = root.join("target/release/h5jive");
        std::fs::write(&binary, "#!/bin/sh\nprintf '%s\\0' \"$@\"\n").unwrap();
        std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755)).unwrap();
        let path = root.join("input data.h5");
        std::fs::write(&path, "").unwrap();
        for flag in FLAGS {
            let output = std::process::Command::new("bash")
                .arg(root.join("h5jive.sh"))
                .args(["-r", flag, "input data.h5:/values"])
                .env("H5JIVE_LAUNCH_DIRECT", "1")
                .current_dir(root)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{flag}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            let expected = format!("{flag}\0{}:/values\0", display_path(&path));
            assert_eq!(output.stdout, expected.as_bytes());
        }
        for mapping in [
            "line",
            "histogram",
            "scatter",
            "profiles",
            "scalar",
            "rgb",
            "preset:True Color",
        ] {
            let output = std::process::Command::new("bash")
                .arg(root.join("h5jive.sh"))
                .args([
                    "-r",
                    "--view-plane",
                    "--mapping",
                    mapping,
                    "input data.h5:/values",
                ])
                .env("H5JIVE_LAUNCH_DIRECT", "1")
                .current_dir(root)
                .output()
                .unwrap();
            assert!(output.status.success());
            assert_eq!(
                output.stdout,
                format!(
                    "--view-plane\0--mapping\0{mapping}\0{}:/values\0",
                    display_path(&path)
                )
                .as_bytes()
            );
        }
        for args in [
            vec!["--mapping"],
            vec!["--mapping="],
            vec!["--mapping", "scatter"],
            vec!["--plot", "--mapping", "scatter"],
            vec!["--view-plane", "--view-map", "input data.h5:/values"],
        ] {
            let output = std::process::Command::new("bash")
                .arg(root.join("h5jive.sh"))
                .args(args)
                .env("H5JIVE_LAUNCH_DIRECT", "1")
                .current_dir(root)
                .output()
                .unwrap();
            assert_eq!(output.status.code(), Some(2));
        }
    }
}
