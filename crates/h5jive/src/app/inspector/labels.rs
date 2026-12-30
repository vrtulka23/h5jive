use super::*;

/// Compact control identity and source metadata, independent of figure labels.
#[derive(Clone, Debug, Default)]
pub(in crate::app) struct CoordinateControlLabel {
    name: String,
    tooltip: String,
}

pub(in crate::app) fn control_axis_name(labels: &[CoordinateControlLabel], axis: usize) -> String {
    labels
        .get(axis)
        .map_or_else(|| format!("Dimension {axis}"), |label| label.name.clone())
}

pub(in crate::app) fn control_axis_options(
    labels: &[CoordinateControlLabel],
    shape: &[usize],
) -> Vec<String> {
    shape
        .iter()
        .enumerate()
        .map(|(axis, length)| format!("{} ({length})", control_axis_name(labels, axis)))
        .collect()
}

pub(in crate::app) fn control_axis_tip(labels: &[CoordinateControlLabel], axis: usize) -> &str {
    labels.get(axis).map_or("", |label| label.tooltip.as_str())
}

pub(in crate::app) fn volume_axis_label(
    labels: &[CoordinateControlLabel],
    slot: usize,
    axis: usize,
) -> String {
    format!(
        "{}: {}",
        ["X", "Y", "Z"][slot],
        control_axis_name(labels, axis)
    )
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::app) struct DatasetLabelMetadata {
    pub(in crate::app) long_name: Option<String>,
    pub(in crate::app) units: Option<String>,
}

impl DatasetLabelMetadata {
    pub(in crate::app) fn read(file: &File, path: &str) -> Result<Self, String> {
        let attributes = file.attributes(path).map_err(|error| error.to_string())?;
        let text = |name| {
            attributes
                .iter()
                .find(|attribute| attribute.name == name)
                .map(|attribute| {
                    attribute
                        .value
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .filter(|value| !value.is_empty())
        };
        Ok(Self {
            long_name: text("long_name"),
            units: text("units"),
        })
    }

    pub(in crate::app) fn value_name(&self, settings: &Settings) -> &str {
        self.long_name
            .as_deref()
            .filter(|_| settings.show_long_name)
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or("Data values")
    }

    pub(in crate::app) fn display_units(&self, settings: &Settings) -> Option<&str> {
        physical_units(self.units.as_deref()).filter(|_| settings.show_value_units)
    }

    pub(in crate::app) fn value_label(&self, settings: &Settings) -> String {
        label_with_units(self.value_name(settings), self.display_units(settings))
    }

    pub(in crate::app) fn tooltip(&self) -> String {
        let mut lines = Vec::new();
        if let Some(name) = &self.long_name {
            lines.push(format!("Long name: {name}"));
        }
        if let Some(units) = physical_units(self.units.as_deref()) {
            lines.push(format!("Units: {units}"));
        }
        lines.join("\n")
    }

    pub(in crate::app) fn hover_value(
        &self,
        heading: &str,
        value: &str,
        special: Option<SpecialValue>,
        settings: &Settings,
    ) -> HoverValueTooltip {
        HoverValueTooltip::new(heading, value, special, self.display_units(settings))
    }
}

/// Canonical layout for values shown in hover tooltips across views and plugins.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::app) struct HoverValueTooltip {
    heading: Option<String>,
    value: String,
    unit: Option<String>,
    coordinates: Vec<String>,
    details: Vec<String>,
}

impl HoverValueTooltip {
    pub(in crate::app) fn new(
        heading: &str,
        value: &str,
        special: Option<SpecialValue>,
        units: Option<&str>,
    ) -> Self {
        let heading = heading.trim();
        let unit = if special.is_none() {
            physical_units(units).map(str::to_owned)
        } else {
            None
        };
        Self {
            heading: (!heading.is_empty()).then(|| heading.to_owned()),
            value: special.map_or_else(
                || value.trim().to_owned(),
                |special| special.label().to_owned(),
            ),
            unit,
            coordinates: Vec::new(),
            details: Vec::new(),
        }
    }

    pub(in crate::app) fn without_heading(
        value: &str,
        special: Option<SpecialValue>,
        units: Option<&str>,
    ) -> Self {
        Self::new("", value, special, units)
    }

    pub(in crate::app) fn coordinate(
        mut self,
        position: &str,
        axis: &str,
        index: usize,
        value: Option<&str>,
        unit: Option<&str>,
    ) -> Self {
        let axis = axis.trim();
        let value = value.map(str::trim).filter(|value| !value.is_empty());
        let unit = physical_units(unit);
        self.coordinates
            .push(format_coordinate_line(position, axis, index, value, unit));
        self
    }

    pub(in crate::app) fn position(mut self, label: &str, value: &str) -> Self {
        self.coordinates.push(format!("{label}: {}", value.trim()));
        self
    }

    pub(in crate::app) fn detail(mut self, label: &str, value: &str) -> Self {
        self.details.push(format!("{label}: {}", value.trim()));
        self
    }

    pub(in crate::app) fn render(self) -> String {
        let mut lines = Vec::with_capacity(3 + self.coordinates.len() + self.details.len());
        if let Some(heading) = self.heading {
            lines.push(heading);
        }
        lines.push(format!("Value: {}", self.value));
        if let Some(unit) = self.unit {
            lines.push(format!("Unit: {unit}"));
        }
        lines.extend(self.coordinates);
        lines.extend(self.details);
        lines.join("\n")
    }
}

fn format_coordinate_line(
    position: &str,
    axis: &str,
    index: usize,
    value: Option<&str>,
    unit: Option<&str>,
) -> String {
    let base = if axis.is_empty() {
        format!("{position}: {index}")
    } else {
        format!("{position}: {axis} {index}")
    };
    let Some(value) = value else {
        return base;
    };
    let unit = unit.filter(|_| !matches!(value, "Fill" | "NaN" | "+Inf" | "-Inf"));
    if unit.is_none() && coordinate_matches_index(index, value) {
        return base;
    }
    match unit {
        Some(unit) => format!("{base} ({value} {unit})"),
        None => format!("{base} ({value})"),
    }
}

pub(in crate::app) fn index_with_coordinate(index: usize, value: Option<&str>) -> String {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return index.to_string();
    };
    if coordinate_matches_index(index, value) {
        index.to_string()
    } else {
        format!("{index} ({value})")
    }
}

fn coordinate_matches_index(index: usize, value: &str) -> bool {
    let value = value.trim();
    if value.is_empty() {
        return false;
    }
    if value == index.to_string() {
        return true;
    }
    index <= (1_usize << 53)
        && value
            .parse::<f64>()
            .is_ok_and(|number| number.is_finite() && number == index as f64)
}

pub(in crate::app) fn value_with_units(value: &str, units: Option<&str>) -> String {
    match physical_units(units) {
        Some(units) => format!("{value} {units}"),
        None => value.to_owned(),
    }
}

pub(in crate::app) fn label_with_units(name: &str, units: Option<&str>) -> String {
    match physical_units(units) {
        Some(units) => format!("{name} ({units})"),
        None => name.to_owned(),
    }
}

/// Treat an empty unit or the CF unity unit `"1"` as having no physical unit.
pub(in crate::app) fn physical_units(units: Option<&str>) -> Option<&str> {
    units
        .map(str::trim)
        .filter(|units| !units.is_empty() && *units != "1")
}

/// Wrap every character, including long unbroken unit expressions, without ellipses.
pub(in crate::app) fn wrap_plot_label(
    text: &str,
    width: f32,
    measure: impl Fn(&str) -> f32,
) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let candidate = if line.is_empty() {
            word.to_owned()
        } else {
            format!("{line} {word}")
        };
        if measure(&candidate) <= width {
            line = candidate;
            continue;
        }
        if !line.is_empty() {
            lines.push(std::mem::take(&mut line));
        }
        for character in word.chars() {
            let mut candidate = line.clone();
            candidate.push(character);
            if !line.is_empty() && measure(&candidate) > width {
                lines.push(std::mem::take(&mut line));
            }
            line.push(character);
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

impl App {
    pub(in crate::app) fn value_name(&self) -> String {
        self.pane
            .label_metadata
            .value_name(&self.settings)
            .to_owned()
    }

    pub(in crate::app) fn value_units(&self) -> Option<String> {
        self.pane
            .label_metadata
            .display_units(&self.settings)
            .map(str::to_owned)
    }

    pub(in crate::app) fn value_label(&self) -> String {
        self.pane.label_metadata.value_label(&self.settings)
    }

    pub(in crate::app) fn hover_value_tooltip(
        &self,
        heading: &str,
        value: f64,
        special: Option<SpecialValue>,
    ) -> HoverValueTooltip {
        self.pane.label_metadata.hover_value(
            heading,
            &format_value(value, self.settings.display_decimals),
            special,
            &self.settings,
        )
    }

    pub(in crate::app) fn refresh_dataset_labels(&mut self, selection: Option<Selection>) {
        self.pane.axis_names.clear();
        self.pane.coordinate_controls.clear();
        self.pane.label_metadata = DatasetLabelMetadata::default();
        self.pane.numeric_packing = None;
        let Some(selection) = selection else {
            return;
        };
        let file = &self.session.files[selection.file];
        self.pane.numeric_packing = file.numeric_packing(&selection.path).ok().flatten();
        match file.axis_names(&selection.path) {
            Ok(names) => self.pane.axis_names = names,
            Err(error) => self
                .session
                .notices
                .error(format!("Could not read dataset axis metadata: {error}")),
        }
        self.pane.coordinate_controls = self
            .pane
            .axis_names
            .iter()
            .map(|name| CoordinateControlLabel {
                name: name.clone(),
                tooltip: format!("Coordinate: {name}"),
            })
            .collect();
        {
            match file.coordinate_axes(&selection.path) {
                Ok(axes) => {
                    for ((name, control), axis) in self
                        .pane
                        .axis_names
                        .iter_mut()
                        .zip(&mut self.pane.coordinate_controls)
                        .zip(&axes)
                    {
                        if self.settings.show_axis_units {
                            *name = label_with_units(name, axis.units.as_deref());
                        }
                        let metadata = match axis.variable.as_deref() {
                            Some(path) => match DatasetLabelMetadata::read(file, path) {
                                Ok(metadata) => metadata,
                                Err(error) => {
                                    self.session.notices.error(format!(
                                        "Could not read coordinate labels: {error}"
                                    ));
                                    DatasetLabelMetadata {
                                        long_name: None,
                                        units: axis.units.clone(),
                                    }
                                }
                            },
                            None => DatasetLabelMetadata {
                                long_name: None,
                                units: axis.units.clone(),
                            },
                        };
                        let tooltip = metadata.tooltip();
                        if !tooltip.is_empty() {
                            control.tooltip.push('\n');
                            control.tooltip.push_str(&tooltip);
                        }
                    }
                    self.pane.coordinates_cache = Some(Ok(axes));
                }
                Err(error) => self
                    .session
                    .notices
                    .error(format!("Could not read coordinate labels: {error}")),
            }
        }
        let key = (selection.file, selection.path.clone());
        if !self.dataset.tree_label_cache.contains_key(&key) {
            let result = DatasetLabelMetadata::read(file, &selection.path);
            if let Err(error) = &result {
                self.session
                    .notices
                    .error(format!("Could not read dataset labels: {error}"));
            }
            self.dataset.tree_label_cache.insert(key.clone(), result);
        }
        if let Some(Ok(metadata)) = self.dataset.tree_label_cache.get(&key) {
            self.pane.label_metadata = metadata.clone();
        }
    }

    pub(in crate::app) fn cached_dataset_metadata(
        &mut self,
        file_index: usize,
        path: &str,
    ) -> Option<DatasetLabelMetadata> {
        let key = (file_index, path.to_owned());
        if let Some(result) = self.dataset.tree_label_cache.get(&key) {
            return result.as_ref().ok().cloned();
        }
        let result = DatasetLabelMetadata::read(&self.session.files[file_index], path);
        let metadata = result.as_ref().ok().cloned();
        self.dataset.tree_label_cache.insert(key, result);
        metadata
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rendering::volume::VolumeVoxelHit;
    use std::{path::Path, str::FromStr};

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "h5jive-labels-{}-{}.h5",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            {
                let file = hdf5_metno::File::create(&path).unwrap();
                let dataset = file
                    .new_dataset::<f64>()
                    .shape([3])
                    .create("signal")
                    .unwrap();
                dataset.write_raw(&[1.234567890123, 2.0, 3.0]).unwrap();
                for (key, text) in [
                    ("long_name", "Calibrated spectral radiance"),
                    ("units", "W m-2 sr-1 nm-1"),
                    ("dimensions", "distance"),
                ] {
                    dataset
                        .new_attr::<hdf5_metno::types::VarLenUnicode>()
                        .create(key)
                        .unwrap()
                        .write_scalar(&hdf5_metno::types::VarLenUnicode::from_str(text).unwrap())
                        .unwrap();
                }
                let coordinates = file.create_group("coordinates").unwrap();
                let distance = coordinates
                    .new_dataset::<f64>()
                    .shape([3])
                    .create("distance")
                    .unwrap();
                distance.write_raw(&[0.0, 10.0, 20.0]).unwrap();
                distance
                    .new_attr::<hdf5_metno::types::VarLenUnicode>()
                    .create("units")
                    .unwrap()
                    .write_scalar(&hdf5_metno::types::VarLenUnicode::from_str("km").unwrap())
                    .unwrap();
                distance.new_attr::<hdf5_metno::types::VarLenUnicode>()
                    .create("long_name").unwrap()
                    .write_scalar(&hdf5_metno::types::VarLenUnicode::from_str("Distance measured along the complete instrument observation trajectory").unwrap()).unwrap();
                file.new_dataset::<f64>()
                    .shape([3])
                    .create("plain")
                    .unwrap();
            }
            Self(path)
        }
        fn app(&self) -> App {
            let settings = Settings::load().unwrap();
            App {
                session: SessionState::new(
                    vec![File::open(&self.0).unwrap()],
                    &[(self.0.clone(), None)],
                    Some(Selection {
                        file: 0,
                        path: "/signal".into(),
                    }),
                ),
                workspace: WorkspaceState::new(&settings),
                dataset: DatasetState::new(),
                metadata: MetadataState::default(),
                pane: PaneState::new(&settings, settings.default_view),
                resource_monitor: ResourceMonitor::new(),
                gpu_initialized: Arc::new(AtomicBool::new(false)),
                wayland_session: false,
                forwarded_x11: false,
                display_backend: None,
                settings,
            }
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    #[test]
    fn dataset_labels_show_long_name_units_and_axis_units_without_changing_values() {
        let fixture = Fixture::new();
        let mut app = fixture.app();
        app.refresh_selected_view();
        assert_eq!(
            app.value_label(),
            "Calibrated spectral radiance (W m-2 sr-1 nm-1)"
        );
        assert_eq!(app.value_name(), "Calibrated spectral radiance");
        assert_eq!(app.value_units().as_deref(), Some("W m-2 sr-1 nm-1"));
        assert_eq!(app.pane.axis_names, ["distance (km)"]);
        assert_eq!(
            app.pane
                .label_metadata
                .hover_value("Pixel", "1.25", None, &app.settings)
                .render(),
            "Pixel\nValue: 1.25\nUnit: W m-2 sr-1 nm-1"
        );
        assert_eq!(
            app.pane
                .label_metadata
                .hover_value("Pixel", "9007199254740993", None, &app.settings)
                .render(),
            "Pixel\nValue: 9007199254740993\nUnit: W m-2 sr-1 nm-1"
        );
        for special in [
            SpecialValue::Nan,
            SpecialValue::Fill,
            SpecialValue::PositiveInf,
            SpecialValue::NegativeInf,
        ] {
            assert_eq!(
                app.pane
                    .label_metadata
                    .hover_value("Pixel", "1.25", Some(special), &app.settings)
                    .render(),
                format!("Pixel\nValue: {}", special.label())
            );
        }
        assert_eq!(
            DatasetLabelMetadata::default()
                .hover_value("Pixel", "1.25", None, &app.settings)
                .render(),
            "Pixel\nValue: 1.25"
        );
        assert_eq!(value_with_units("1.25", Some("  K  ")), "1.25 K");
        assert_eq!(value_with_units("1.25", Some("  ")), "1.25");

        assert_eq!(
            app.pane.label_metadata.tooltip(),
            "Long name: Calibrated spectral radiance\nUnits: W m-2 sr-1 nm-1"
        );
        assert_eq!(
            app.session.files[0]
                .region("/signal", &[0], &[3])
                .unwrap()
                .data,
            [1.234567890123, 2.0, 3.0]
        );
        app.settings.display_decimals = 10;
        let region_key = RegionKey {
            version: app.dataset_version(0),
            file: 0,
            path: "/signal".into(),
            start: vec![0],
            count: vec![1],
        };
        assert!(app.cached_region(&region_key).is_none());
        let deadline = Instant::now() + Duration::from_secs(5);
        while app.pane.table_reads.is_busy() {
            assert!(Instant::now() < deadline, "voxel read did not finish");
            app.poll_table_reads();
            std::thread::sleep(Duration::from_millis(1));
        }
        let voxel_text = app
            .volume_voxel_tooltip_text(
                &Selection {
                    file: 0,
                    path: "/signal".into(),
                },
                &VolumeVoxelHit {
                    coordinates: vec![0],
                    sampled: false,
                    rgb: None,
                },
            )
            .unwrap();
        assert!(voxel_text.starts_with("Outer voxel\n"));
        assert!(voxel_text.contains("\nValue: 1.2345678901\n"));
        assert!(voxel_text.contains("\nUnit: W m-2 sr-1 nm-1\n"));
        app.settings.show_value_units = false;
        assert_eq!(app.value_name(), "Calibrated spectral radiance");
        assert_eq!(app.value_units(), None);
        assert_eq!(
            app.pane
                .label_metadata
                .hover_value("Pixel", "1.25", None, &app.settings)
                .render(),
            "Pixel\nValue: 1.25"
        );

        app.settings.show_axis_units = false;
        app.settings.show_long_name = false;
        app.refresh_dataset_labels(app.session.selection.clone());
        assert_eq!(app.value_label(), "Data values");
        assert_eq!(app.value_name(), "Data values");
        assert_eq!(app.value_units(), None);
        assert_eq!(app.pane.axis_names, ["distance"]);
        // Metadata tooltips retain the source information independently of plot preferences.
        assert!(app
            .pane
            .label_metadata
            .tooltip()
            .contains("Units: W m-2 sr-1 nm-1"));
    }

    #[test]
    fn label_metadata_stays_with_each_pane_and_refreshes_on_reload() {
        let fixture = Fixture::new();
        let mut app = fixture.app();
        app.refresh_selected_view();
        let expected = app.value_label();
        let mut pane = PaneViewState::new(&app.settings, ViewMode::Slice2d);
        pane.swap_with_app(&mut app);
        app.session.selection = Some(Selection {
            file: 0,
            path: "/plain".into(),
        });
        app.refresh_selected_view();
        assert_eq!(app.value_label(), "Data values");
        assert!(app
            .pane
            .coordinate_controls
            .iter()
            .all(|label| !label.tooltip.contains("km")));
        assert!(app.pane.axis_names.iter().all(|name| !name.contains("km")));
        pane.swap_with_app(&mut app);
        app.session.selection = Some(Selection {
            file: 0,
            path: "/signal".into(),
        });
        assert_eq!(app.value_label(), expected);
        assert_eq!(app.pane.axis_names, ["distance (km)"]);
        assert_eq!(
            control_axis_name(&app.pane.coordinate_controls, 0),
            "distance"
        );
        assert!(control_axis_tip(&app.pane.coordinate_controls, 0).contains("Units: km"));
        let key = (0, "/signal".to_owned());
        app.dataset.tree_label_cache.insert(
            key.clone(),
            Ok(DatasetLabelMetadata {
                long_name: Some("Stale metadata".into()),
                units: None,
            }),
        );
        app.pane.coordinate_controls[0].name = "stale control".into();
        app.reload_selected_dataset();
        assert_eq!(
            control_axis_name(&app.pane.coordinate_controls, 0),
            "distance"
        );
        assert_eq!(app.value_label(), expected);
        assert_eq!(
            app.dataset.tree_label_cache[&key]
                .as_ref()
                .unwrap()
                .long_name
                .as_deref(),
            Some("Calibrated spectral radiance")
        );
    }

    #[test]
    fn real_netcdf_labels_preserve_declared_units_and_missing_metadata_has_a_fallback() {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/climate/tmmn_2025.nc");
        let file = File::open(&path).unwrap();
        let settings = Settings::load().unwrap();
        let labels = DatasetLabelMetadata::read(&file, "/air_temperature").unwrap();
        assert_eq!(labels.value_label(&settings), "tmmn (K)");
        let axes = file.coordinate_axes("/air_temperature").unwrap();
        assert_eq!(
            label_with_units(&axes[1].name, axes[1].units.as_deref()),
            "lat (degrees_north)"
        );
        let empty = DatasetLabelMetadata::default();
        assert_eq!(empty.value_label(&settings), "Data values");
        assert!(empty.tooltip().is_empty());
        assert_eq!(label_with_units("x", Some("  ")), "x");
        assert_eq!(label_with_units("x", Some("1")), "x");
    }

    #[test]
    fn gridmet_controls_use_coordinate_names_and_keep_full_metadata_on_hover() {
        let fixture = Fixture::new();
        let mut app = fixture.app();
        app.refresh_selected_view();
        assert_eq!(
            control_axis_name(&app.pane.coordinate_controls, 0),
            "distance"
        );
        let tip = control_axis_tip(&app.pane.coordinate_controls, 0);
        assert!(tip.contains(
            "Long name: Distance measured along the complete instrument observation trajectory"
        ));
        assert!(tip.contains("Units: km"));
        app.settings.show_axis_units = false;
        app.settings.show_long_name = false;
        app.settings.tutorial_tips = false;
        app.refresh_dataset_labels(app.session.selection.clone());
        assert_eq!(
            control_axis_name(&app.pane.coordinate_controls, 0),
            "distance"
        );
        assert!(control_axis_tip(&app.pane.coordinate_controls, 0).contains("Units: km"));

        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/climate/tmmn_2025.nc");
        app.session.files[0] = File::open(&path).unwrap();
        app.session.file_paths[0] = canonical_path(&path);
        app.session.selection = Some(Selection {
            file: 0,
            path: "/air_temperature".into(),
        });
        app.settings.show_axis_units = true;
        app.settings.show_long_name = true;
        app.refresh_selected_view();
        let shape = app.session.files[0]
            .dataset_info("/air_temperature")
            .unwrap()
            .shape;
        let names = (0..3)
            .map(|axis| control_axis_name(&app.pane.coordinate_controls, axis))
            .collect::<Vec<_>>();
        assert_eq!(names, ["day", "lat", "lon"]);
        assert_eq!(
            (0..3)
                .map(|slot| volume_axis_label(&app.pane.coordinate_controls, slot, slot))
                .collect::<Vec<_>>(),
            ["X: day", "Y: lat", "Z: lon"]
        );
        let options = control_axis_options(&app.pane.coordinate_controls, &shape);
        assert_eq!(options[1], format!("lat ({})", shape[1]));
        assert!(options
            .iter()
            .all(|option| !option.contains("degrees_") && !option.contains("since")));
        assert!(control_axis_tip(&app.pane.coordinate_controls, 0).contains("days since"));
        assert!(control_axis_tip(&app.pane.coordinate_controls, 1).contains("Units: degrees_north"));
        assert_eq!(app.pane.axis_names[1], "lat (degrees_north)");
        assert_eq!(app.value_label(), "tmmn (K)");
    }

    #[test]
    fn wrapped_figure_labels_keep_all_long_name_and_unit_characters() {
        let text = "Spectral radiance measured at the top of the atmosphere (W·m⁻²·sr⁻¹·nm⁻¹)";
        let lines = wrap_plot_label(text, 18.0, |text| text.chars().count() as f32);
        assert!(lines.len() > 1);
        assert!(lines.iter().all(|line| line.chars().count() <= 18));
        let compact = |text: &str| {
            text.chars()
                .filter(|ch| !ch.is_whitespace())
                .collect::<String>()
        };
        assert_eq!(compact(&lines.concat()), compact(text));
    }

    #[test]
    fn hover_value_tooltip_renders_a_consistent_structured_layout() {
        let tooltip = HoverValueTooltip::new("Sampled voxel", "12.5", None, Some("K"))
            .coordinate("X", "scanline", 42, Some("17.5"), Some("km"))
            .coordinate("Y", "latitude", 7, None, Some("degrees_north"))
            .position("Longitude", "13.200°")
            .detail("Source", "outer preview")
            .render();
        assert_eq!(
            tooltip,
            "Sampled voxel\nValue: 12.5\nUnit: K\nX: scanline 42 (17.5 km)\nY: latitude 7\nLongitude: 13.200°\nSource: outer preview"
        );

        let special =
            HoverValueTooltip::new("Pixel", "1.25", Some(SpecialValue::Fill), Some("K")).render();
        assert_eq!(special, "Pixel\nValue: Fill");

        let cell = HoverValueTooltip::without_heading("3.5", None, Some("m")).render();
        assert_eq!(cell, "Value: 3.5\nUnit: m");
    }

    #[test]
    fn coordinate_labels_omit_values_equal_to_the_index() {
        assert_eq!(index_with_coordinate(0, Some("0")), "0");
        assert_eq!(index_with_coordinate(42, Some("42.0")), "42");
        assert_eq!(index_with_coordinate(42, Some("17.5")), "42 (17.5)");
        assert_eq!(index_with_coordinate(42, None), "42");

        let tooltip = HoverValueTooltip::without_heading("12.5", None, None)
            .coordinate("X", "scanline", 42, Some("42"), None)
            .coordinate("Y", "latitude", 7, Some("7.0"), Some("1"))
            .coordinate("Z", "depth", 3, Some("3"), Some("m"))
            .coordinate("Pinned", "time", 4, Some("12"), None)
            .render();
        assert_eq!(
            tooltip,
            "Value: 12.5\nX: scanline 42\nY: latitude 7\nZ: depth 3 (3 m)\nPinned: time 4 (12)"
        );
    }

    #[test]
    fn unity_units_are_treated_as_no_unit_everywhere() {
        let settings = Settings::load().unwrap();
        let metadata = DatasetLabelMetadata {
            long_name: Some("Count".into()),
            units: Some("1".into()),
        };

        assert_eq!(physical_units(Some("1")), None);
        assert_eq!(physical_units(Some("  1  ")), None);
        assert_eq!(physical_units(Some("K")), Some("K"));
        assert_eq!(metadata.display_units(&settings), None);
        assert_eq!(metadata.value_label(&settings), "Count");
        assert_eq!(metadata.tooltip(), "Long name: Count");
        assert_eq!(
            metadata
                .hover_value("Pixel", "1.25", None, &settings)
                .render(),
            "Pixel\nValue: 1.25"
        );
        assert_eq!(
            HoverValueTooltip::new("Pixel", "1.25", None, Some("1"))
                .coordinate("X", "index", 4, Some("7"), Some("1"))
                .render(),
            "Pixel\nValue: 1.25\nX: index 4 (7)"
        );
        assert_eq!(value_with_units("1.25", Some("1")), "1.25");
        assert_eq!(value_with_units("1.25", Some("K")), "1.25 K");
        assert_eq!(label_with_units("count", Some("1")), "count");
        assert_eq!(
            label_with_units("temperature", Some("K")),
            "temperature (K)"
        );
    }

    #[test]
    fn dataset_tree_hover_shows_metadata_without_tutorial_tips() {
        use dear_app::imgui::{Condition, Context};
        let fixture = Fixture::new();
        let source = File::open(&fixture.0).unwrap();
        let entry = find_entry(&source.tree, "/signal").unwrap();
        let settings = Settings::load().unwrap();
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([500.0, 300.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let mut selection = None;
        let mut geolocation = HashMap::new();
        let mut labels = HashMap::new();
        let mut notices = NoticeCenter::default();
        let mut draw = |context: &mut Context, show_metadata: bool| {
            let ui = context.frame();
            ui.window("Dataset tree labels")
                .position([0.0, 0.0], Condition::Always)
                .size([450.0, 200.0], Condition::Always)
                .build(|| {
                    ui.set_cursor_screen_pos([20.0, 40.0]);
                    draw_entry(
                        ui,
                        entry,
                        &source,
                        0,
                        false,
                        &mut selection,
                        &mut geolocation,
                        &mut labels,
                        &mut notices,
                        show_metadata,
                        settings.show_long_name,
                        &settings.dataset_rules,
                        true,
                        settings.rgb.show_derived_entries,
                        false,
                        &settings.palette,
                    );
                });
            context.end_frame();
        };
        draw(&mut context, true);
        context.io_mut().add_mouse_pos_event([80.0, 46.0]);
        draw(&mut context, false);
        draw(&mut context, true);
        drop(draw);
        let metadata = labels[&(0, "/signal".to_owned())].as_ref().unwrap();
        assert_eq!(
            metadata.tooltip(),
            "Long name: Calibrated spectral radiance\nUnits: W m-2 sr-1 nm-1"
        );
        assert!(selection.is_none(), "hovering does not select a dataset");
    }
}
