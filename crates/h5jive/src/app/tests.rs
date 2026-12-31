use super::{
    axis_ticks, canonical_path, draw_profile_plot, draw_workspace_mode_icon, extend_finite_range,
    format_attribute_value, format_value, heatmap_axis_ticks, heatmap_tile_bounds,
    heatmap_visible_bounds, heatmap_zoom_limits, human_bytes, load_heatmap_overview,
    load_heatmap_overview_with_cancel, load_heatmap_tile, load_map_data, load_profile,
    load_profile_preview_with_cancel, load_volume_data, overview_sample_index, parse_input_spec,
    parse_profile_indexes, parse_startup_args, present_mode_for_display, profile_needs_preview,
    redraw_interval_for_display, redraw_mode_for_display, resolve_startup_selection,
    scan_heatmap_range, scan_heatmap_ranges, settings_help, uses_parent_console,
    validate_data_color_profile, App, AppNotice, AttributeValue, ColormapPreset, DatasetState,
    File, GeoViewControls, MapLoadRequest, MapViewport, MetadataState, NoticeCenter, NoticeKind,
    PaneState, PinnedDefault, ProfileBin, ProfileData, ProfileLine, ProfileSlice, ResourceMonitor,
    ScanFilter, Selection, SessionState, Settings, SpecialValue, TableSlice, ThemeColors,
    ValueVisibility, ViewMode, VolumeSlice, WorkspaceMode, WorkspaceState, NOTICE_DISPLAY,
};
use dear_app::{wgpu, RedrawMode};
use h5jive_data::{ScanDirectionClass, TempWorkspace};
use scinumtools3::Project;
use std::{
    path::Path,
    sync::{atomic::AtomicBool, Arc, OnceLock},
    time::{Duration, Instant},
};

fn copy_settings_for_schema_test(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        if entry.file_name() == ".cache" {
            continue;
        }
        let source = entry.path();
        let destination = to.join(entry.file_name());
        if source.is_dir() {
            copy_settings_for_schema_test(&source, &destination);
        } else {
            std::fs::copy(source, destination).unwrap();
        }
    }
}

fn test_settings() -> &'static Settings {
    static SETTINGS: OnceLock<Settings> = OnceLock::new();
    SETTINGS.get_or_init(|| Settings::load().unwrap())
}

#[test]
fn satellite_animation_settings_load_with_presentable_defaults() {
    // Test release defaults independently of persisted local preferences.
    let settings = Settings::for_screenshot("").unwrap();
    assert!(settings.globe_satellite_radius_factor > 1.0);
    assert!(settings.globe_satellite_radius_factor <= 2.0);
    assert_eq!(settings.globe_satellite_playback_duration.as_secs(), 20);
    assert_eq!(settings.globe_satellite_playback_speed, 1.0);
    assert!(!settings.globe_satellite_loop);
    assert_eq!(settings.globe_satellite_max_samples, 20_000);
    assert_eq!(settings.globe_satellite_marker_radius, 5.0);
    assert_eq!(
        settings.globe_satellite_sampling,
        h5jive_data::SatelliteSampling::ScanSweep {
            steps: 32,
            scanlines: 32
        }
    );
    assert!(settings.globe_satellite_sun_enabled);
    assert_eq!(settings.globe_satellite_sun_vector_length, 70.0);
    assert_eq!(settings.globe_satellite_sun_symbol_radius, 7.0);
    assert_eq!(settings.globe_satellite_diagram_height, 150.0);
    assert_eq!(
        settings.globe_satellite_diagram_plane,
        crate::core::SatelliteDiagramPlane::CrossTrack
    );
    assert_eq!(
        settings.globe_satellite_diagram_azimuth,
        std::f64::consts::FRAC_PI_2
    );
}

fn lin_log_example_path() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/scaling/lin_log_scaling.nc")
}

fn assert_decade_range(range: Option<(f64, f64)>, label: &str) {
    let (min, max) = range.unwrap_or_else(|| panic!("{label} has no range"));
    assert!(min.is_finite() && max.is_finite(), "{label}: {min}..{max}");
    assert!(min > 0.0, "{label}: {min}..{max}");
    assert!(min <= 1.01e-3, "{label}: {min}..{max}");
    assert!(max >= 9.9e5, "{label}: {min}..{max}");
}

#[test]
fn forwarded_x11_uses_event_driven_paced_redraws_without_vsync() {
    assert!(matches!(redraw_mode_for_display(true), RedrawMode::Wait));
    assert!(matches!(redraw_mode_for_display(false), RedrawMode::Poll));
    let forwarded_interval = Duration::from_millis(100);
    for interval in [16, 33, 80] {
        let interval = Duration::from_millis(interval);
        assert_eq!(
            redraw_interval_for_display(true, interval, forwarded_interval),
            Duration::from_millis(100)
        );
        assert_eq!(
            redraw_interval_for_display(false, interval, forwarded_interval),
            interval
        );
    }
    assert_eq!(
        present_mode_for_display(true),
        wgpu::PresentMode::AutoNoVsync
    );
    assert_eq!(present_mode_for_display(false), wgpu::PresentMode::Fifo);
}

#[test]
fn non_array_datasets_enable_only_data_and_metadata_views() {
    for mode in ViewMode::ALL {
        assert_eq!(
            mode.available_for(true, true, false, false, false),
            matches!(mode, ViewMode::Data | ViewMode::Metadata),
            "{mode:?}"
        );
    }
}

#[test]
fn rgb_composites_disable_profiles_and_3d_projection() {
    for mode in ViewMode::ALL {
        assert_eq!(
            mode.available_for(true, true, true, true, true),
            !matches!(mode, ViewMode::Spatial3d | ViewMode::Profiles1d),
            "{mode:?}"
        );
    }
}

#[cfg(test)]
#[test]
fn numeric_views_classify_all_missing_markers_like_statistics() {
    let workspace = TempWorkspace::new("view-missing-test").unwrap();
    let path = workspace.path().join("missing.h5");
    {
        let file = hdf5_metno::File::create(&path).unwrap();
        let dataset = file
            .new_dataset::<f64>()
            .shape([2, 2])
            .create("values")
            .unwrap();
        dataset.write_raw(&[1.0, -9999.0, -8888.0, 3.0]).unwrap();
        dataset
            .new_attr::<f64>()
            .create("_FillValue")
            .unwrap()
            .write_scalar(&-9999.0)
            .unwrap();
        dataset
            .new_attr::<f64>()
            .create("missing_value")
            .unwrap()
            .write_scalar(&-8888.0)
            .unwrap();
    }
    let file = File::open(&path).unwrap();
    let slice = TableSlice::new(&[2, 2], PinnedDefault::Start);
    let image = load_heatmap_tile(&file, "/values", &[2, 2], &slice, [0, 2, 0, 2], 0.0).unwrap();
    assert_eq!(image.ranges.linear, Some((1.0, 3.0)));
    assert_eq!(
        image
            .values
            .iter()
            .filter(|&&v| SpecialValue::from_value(v, image.fill_value) == Some(SpecialValue::Fill))
            .count(),
        2
    );
    let profile = load_profile(
        &file,
        "/values",
        &[2, 2],
        &ProfileSlice {
            x_axis: 0,
            y_axis: None,
            pinned: vec![0, 0],
            y_indexes: String::new(),
        },
        &ValueVisibility::default(),
    )
    .unwrap();
    assert_eq!((profile.min, profile.max), (1.0, 1.0));
    assert_eq!(profile.lines[0].bins[1].count, 0);
    let volume = super::load_exact_volume(
        &file,
        "/values",
        &[2, 2],
        &super::VolumeSlice::new(&[2, 2], false, PinnedDefault::Start),
    )
    .unwrap();
    assert_eq!(volume.specials, [0, 1, 1, 0]);
    let statistics = file.statistics("/values", 10).unwrap();
    assert_eq!((statistics.fill, statistics.valid), (2, 2));
    drop(file);
}

#[test]
fn canonical_path_removes_parent_segments() {
    let workspace = TempWorkspace::new("canonical-path-test").unwrap();
    let root = workspace.path();
    let nested = root.join("nested");
    std::fs::create_dir_all(&nested).unwrap();
    let file = root.join("sample.nc");
    std::fs::write(&file, b"test").unwrap();
    let unresolved = nested.join("..").join("sample.nc");

    let resolved = canonical_path(&unresolved);
    assert_eq!(resolved, dunce::canonicalize(&file).unwrap());
    assert!(!resolved
        .components()
        .any(|part| part == std::path::Component::ParentDir));
}

#[test]
fn dual_layout_geometry_is_loaded_from_dipl() {
    let settings = test_settings();
    assert!((settings.dual_split_fraction - 0.5).abs() < f32::EPSILON);
    assert!((settings.dual_min_pane_fraction - 0.12).abs() < f32::EPSILON);
}

#[test]
fn notice_display_is_loaded_from_build_dipl() {
    assert_eq!(NOTICE_DISPLAY.info_timeout, 5);
    assert_eq!(NOTICE_DISPLAY.success_timeout, 4);
    assert_eq!(NOTICE_DISPLAY.warning_timeout, 10);
    assert!((NOTICE_DISPLAY.padding_x - 12.0).abs() < f32::EPSILON);
    assert!((NOTICE_DISPLAY.padding_y - 7.0).abs() < f32::EPSILON);
    assert!((NOTICE_DISPLAY.icon_width - 18.0).abs() < f32::EPSILON);
    assert!((NOTICE_DISPLAY.line_gap - 2.0).abs() < f32::EPSILON);
    assert!((NOTICE_DISPLAY.close_size - 18.0).abs() < f32::EPSILON);
    assert!((NOTICE_DISPLAY.close_gap - 4.0).abs() < f32::EPSILON);
    assert!((NOTICE_DISPLAY.rounding - 10.0).abs() < f32::EPSILON);
    assert!((NOTICE_DISPLAY.min_width - 90.0).abs() < f32::EPSILON);
}

#[test]
fn notices_auto_dismiss_info_and_warnings_while_errors_persist() {
    let started_at = Instant::now();
    let info = AppNotice::started_at(0, NoticeKind::Info, "Saved".into(), started_at);
    let success = AppNotice::started_at(1, NoticeKind::Success, "Saved".into(), started_at);
    let warning = AppNotice::started_at(2, NoticeKind::Warning, "Careful".into(), started_at);
    let error = AppNotice::started_at(3, NoticeKind::Error, "Failed".into(), started_at);
    let info_deadline = info.expires_at().unwrap();
    let success_deadline = success.expires_at().unwrap();
    let warning_deadline = warning.expires_at().unwrap();

    assert!(!info.is_expired(started_at));
    assert!(!info.is_expired(info_deadline - Duration::from_millis(1)));
    assert!(info.is_expired(info_deadline));
    assert!(info_deadline > success_deadline);
    assert!(warning_deadline > info_deadline);
    assert_eq!(success_deadline - started_at, Duration::from_secs(4));
    assert_eq!(info_deadline - started_at, Duration::from_secs(5));
    assert_eq!(warning_deadline - started_at, Duration::from_secs(10));
    assert!(error.expires_at().is_none());
    assert!(!error.is_expired(started_at + Duration::from_secs(86_400)));
}

#[test]
fn notices_append_new_messages_and_keep_existing_positions() {
    let mut notices = NoticeCenter::default();
    notices.error("first");
    notices.warning("second");
    notices.error("first");
    notices.info("third");

    let messages = notices
        .iter()
        .map(|notice| notice.message.as_str())
        .collect::<Vec<_>>();
    assert_eq!(messages, ["first", "second", "third"]);
}

#[test]
fn startup_dataset_suffix_selects_a_real_dataset() {
    let demo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/arrays/space_demo.hdf5");
    let (file_path, dataset) =
        parse_input_spec(&format!("{}:/observations/swath_2d", demo.display())).unwrap();
    let file = File::open(&file_path).unwrap();
    let selected = resolve_startup_selection(&[file], &[(file_path, dataset)])
        .unwrap()
        .unwrap();
    assert_eq!(selected.file, 0);
    assert_eq!(selected.path, "/observations/swath_2d");
}

#[test]
fn startup_view_requires_and_uses_an_explicit_dataset() {
    let input = "data.nc:/group/values".to_owned();
    for (flag, expected) in [
        ("--view-table", ViewMode::Data),
        ("--view-profiles", ViewMode::Profiles1d),
        ("--view-plane", ViewMode::Slice2d),
        ("--view-space", ViewMode::Spatial3d),
        ("--view-map", ViewMode::WorldMap),
        ("--view-globe", ViewMode::Globe),
        ("--view-metadata", ViewMode::Metadata),
    ] {
        let (_, view, inputs) = parse_startup_args(&[flag.to_owned(), input.clone()]).unwrap();
        assert_eq!(view.map(|requested| requested.view), Some(expected));
        assert_eq!(inputs[0].1.as_deref(), Some("/group/values"));
    }
    assert!(parse_startup_args(&["--view-globe".into(), "data.nc".into()]).is_err());
    assert!(parse_startup_args(&["--view-globe".into(), "--view-table".into(), input]).is_err());
}

#[test]
fn startup_dataset_suffix_rejects_missing_and_group_paths() {
    let file_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/arrays/space_demo.hdf5");
    let file = File::open(&file_path).unwrap();
    let inputs = [(file_path.clone(), Some("/missing".to_owned()))];
    assert!(resolve_startup_selection(&[file], &inputs)
        .unwrap_err()
        .contains("not found"));
    let file = File::open(&file_path).unwrap();
    let inputs = [(file_path, Some("/observations".to_owned()))];
    assert!(resolve_startup_selection(&[file], &inputs)
        .unwrap_err()
        .contains("not a dataset"));
}

#[test]
fn startup_dataset_suffix_keeps_windows_drive_and_plain_paths() {
    let (file, dataset) = parse_input_spec("C:\\data\\orbit.nc:/group/radiance").unwrap();
    assert_eq!(file.to_string_lossy(), "C:\\data\\orbit.nc");
    assert_eq!(dataset.as_deref(), Some("/group/radiance"));
    assert_eq!(parse_input_spec("C:/data/orbit.nc").unwrap().1, None);
    assert_eq!(
        parse_input_spec("C:/data/orbit.nc:/group/radiance")
            .unwrap()
            .1
            .as_deref(),
        Some("/group/radiance")
    );
    assert_eq!(parse_input_spec("/tmp/orbit.nc").unwrap().1, None);
    assert!(parse_input_spec("orbit.nc:/").is_err());
}

#[test]
fn parent_console_is_used_only_for_cli_invocations() {
    let console = |args: &[&str]| {
        let args = args.iter().map(|arg| arg.to_string()).collect::<Vec<_>>();
        uses_parent_console(&args)
    };
    assert!(console(&["update"]));
    assert!(console(&["update", "--version", "v0.3.0"]));
    assert!(console(&["--version"]));
    assert!(console(&["-v"]));
    assert!(console(&["--help"]));
    assert!(console(&["--settings-help", "DIPfile"]));
    assert!(console(&["--inspect", "file.h5"]));
    assert!(console(&["--screenshots", "scenes.dip"]));
    assert!(console(&["plot", "figure.dip"]));
    assert!(console(&["plot", "--help"]));
    assert!(!console(&[]));
    assert!(!console(&["file.h5"]));
    assert!(!console(&["--", "--inspect"]));
    assert!(!console(&["--view-table", "file.h5:/data"]));
}

#[test]
fn dataset_formats_load_from_dipl() {
    let rules = &test_settings().dataset_rules;
    assert_eq!(rules.len(), 12);
    assert!(rules.iter().any(|rule| rule.file_glob == "ERA5_*.nc"));
    assert!(rules.iter().any(|rule| {
        rule.file_glob == "lin_log_scaling.nc"
            && rule.latitude == "lat"
            && rule.longitude == "lon"
            && rule.deduce_bounds
    }));
    assert!(rules.iter().any(|rule| {
        rule.file_glob == "ER2_RPRO_GOM_L1B*.nc"
            && rule.platform == "ERS-2"
            && rule.observation_group == "OBSERVATIONS"
            && rule.coordinate_group == "GEODATA"
    }));
    assert!(rules
        .iter()
        .any(|rule| rule.platform == "MetOp M0?" && rule.product_type == "GO2_L1B___"));
    let gome2 = rules.iter().find(|rule| rule.sensor == "GOME-2").unwrap();
    assert!(gome2.time_coordinate.is_empty());
    assert_eq!(
        rules
            .iter()
            .find(|rule| rule.file_glob == "ERA5_*.nc")
            .unwrap()
            .time_coordinate,
        "valid_time"
    );
    let s5p_l1b = rules
        .iter()
        .find(|rule| rule.file_glob == "S5P_*_L1B_RA_BD?_*.nc")
        .unwrap();
    assert_eq!(s5p_l1b.time_coordinate, "time");
    let s5p_satellite = s5p_l1b.satellite.as_ref().unwrap();
    assert!(s5p_satellite.is_configured());
    assert_eq!(s5p_satellite.delta_time, "delta_time");
    assert_eq!(s5p_satellite.subsatellite_latitude, "satellite_latitude");
    assert_eq!(s5p_satellite.subsatellite_longitude, "satellite_longitude");
    assert_eq!(s5p_satellite.altitude, "satellite_altitude");
    assert_eq!(s5p_satellite.satellite_zenith_angle, "viewing_zenith_angle");
    assert_eq!(
        s5p_satellite.satellite_azimuth_angle,
        "viewing_azimuth_angle"
    );
    let scan = gome2.scan_direction.as_ref().unwrap();
    assert_eq!(scan.variable, "scan_direction");
    assert_eq!(scan.forward_values, [1]);
    assert_eq!(scan.backward_values, [2]);
    assert_eq!(scan.default_filter, ScanFilter::Forward);
    let gome = rules.iter().find(|rule| rule.sensor == "GOME").unwrap();
    let group_scan = gome.scan_direction.as_ref().unwrap();
    assert!(group_scan.forward_groups.contains(&"MODE_NADIR".to_owned()));
    assert!(group_scan
        .backward_groups
        .contains(&"MODE_NARROW_SWATH_BACKSCAN".to_owned()));
    assert!(rules.iter().any(|rule| {
        rule.file_glob == "*_????.nc"
            && rule.time_coordinate == "day"
            && rule.deduce_bounds
            && rule.default_time == 1
    }));
    assert!(rules
        .iter()
        .any(|rule| rule.file_glob == "*.L3m.*.nc" && rule.latitude == "lat"));
    assert!(rules.iter().any(|rule| {
        rule.file_glob == "S5P_*_L1B_RA_BD?_*.nc"
            && rule.observation_group == "OBSERVATIONS"
            && rule.coordinate_group == "GEODATA"
    }));
    let scia = rules
        .iter()
        .find(|rule| rule.sensor == "SCIAMACHY")
        .unwrap();
    let scan = scia.scan_direction.as_ref().unwrap();
    assert_eq!(scan.group, "observation");
    assert_eq!(scan.variable, "backscan_flag");
    assert_eq!(scan.forward_values, [0]);
    assert_eq!(scan.backward_values, [1]);
    assert_eq!(scan.default_filter, ScanFilter::Forward);
    for (glob, observation, coordinates) in [
        ("*.L2*.nc", "geophysical_data", "navigation_data"),
        (
            "AERDT_L2_VIIRS_*.nc",
            "geophysical_data",
            "geolocation_data",
        ),
        ("S5P_*_L2__*.nc", "PRODUCT", "PRODUCT"),
    ] {
        assert!(rules.iter().any(|rule| {
            rule.file_glob == glob
                && rule.observation_group == observation
                && rule.coordinate_group == coordinates
                && rule.latitude == "latitude"
                && rule.longitude == "longitude"
        }));
    }
    let sources = &test_settings().dataset_sources;
    for (id, filename) in [
        ("obpg_ocean_l2", "A2025001000000.L2_OC.nc"),
        ("pace_oci_l2", "PACE_OCI.20240426T074015.L2.OC_AOP.V3_0.nc"),
        (
            "viirs_dark_target_l2",
            "AERDT_L2_VIIRS_SNPP.A2025181.1812.021.2025191191124.nc",
        ),
        (
            "s5p_tropomi_l2",
            "S5P_OFFL_L2__NO2____20201007T202447_20201007T220617_15471_01_020200_20210515T213556.nc",
        ),
        (
            "s5p_tropomi_l2",
            "S5P_OFFL_L2__O3_____20201007T202447_20201007T220617_15471_01_020200_20210515T213556.nc",
        ),
        ("gridmet", "tmmx_2024.nc"),
        ("obpg_ocean_l3_smi", "AQUA_MODIS.20240905_20240912.L3m.8D.CHL.chlor_a.9km.nc"),
    ] {
        let source = sources.iter().find(|source| source.id == id).unwrap();
        assert!(regex::Regex::new(&source.product_regex)
            .unwrap()
            .is_match(filename));
    }
    let project =
        Project::load(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../settings/runtime/DIPfile"))
            .unwrap();
    assert_eq!(
        project
            .node("dataset_formats[gome2_l1b]")
            .unwrap()
            .metadata("descr")
            .unwrap()
            .as_deref(),
        Some("MetOp-A/B/C GOME-2 Level 1B share the same geolocation layout.")
    );
}

#[test]
fn gridmet_sample_defaults_to_physical_values_when_available() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../mock_datasets/issue6_scale_offset/tmmn_2025.nc");
    if !path.is_file() {
        return;
    }
    assert_eq!(
        test_settings().value_encoding,
        h5jive_data::ValueEncoding::Physical
    );
    let file = File::open(&path).unwrap();
    let packing = file.numeric_packing("/air_temperature").unwrap().unwrap();
    assert!((packing.scale_factor - 0.1).abs() < 1e-6);
    assert!((packing.add_offset - 210.0).abs() < 1e-6);
    let start = [0, 0, 0];
    let count = [1, 585, 1386];
    let stored = file
        .masked_region("/air_temperature", &start, &count)
        .unwrap();
    assert_eq!(stored.fill_value, Some(32767.0));
    let physical = file
        .masked_region_with_encoding(
            "/air_temperature",
            &start,
            &count,
            h5jive_data::ValueEncoding::Physical,
        )
        .unwrap();
    let index = stored
        .data
        .iter()
        .position(|&value| value.is_finite() && value != 32767.0)
        .expect("GridMET example has a valid sample");
    let expected = packing.decode(stored.data[index]);
    assert!(
        (physical.data[index] - expected).abs() < 1e-5,
        "{} != {expected}",
        physical.data[index]
    );
}

#[test]
fn bundled_gridmet_example_deduces_grid_bounds() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/climate/tmmn_2025.nc");
    let file = File::open(&path).unwrap();
    let geolocation = file
        .geolocation_with_rules("/air_temperature", &test_settings().dataset_rules)
        .unwrap()
        .expect("GridMET example should provide geolocation");
    assert!(geolocation.deduce_bounds);
    assert_eq!(geolocation.default_time, 1);
}

#[test]
fn settings_help_shows_dipl_descriptions_and_source_urls() {
    let source = settings_help("dataset_sources[gome].product_regex").unwrap();
    assert!(source.contains("Description: Regex matched against the relative path"));
    let site = settings_help("pics[algeria_3]").unwrap();
    assert!(site.contains("Source: https://calval.cr.usgs.gov/apps/algeria-3"));
}

#[test]
fn s5p_example_source_indexes_local_band_products_when_available() {
    let source = test_settings()
        .dataset_sources
        .iter()
        .find(|source| source.id == "s5p")
        .unwrap();
    if !source.root.is_dir() {
        return;
    }
    let products = super::scan_source(source, &|| false, &|_| {}).unwrap();
    if products.is_empty() {
        return;
    }
    for band in [3, 4, 5] {
        let prefix = format!("S5P_OFFL_L1B_RA_BD{band}_20260130");
        let product = products
            .iter()
            .find(|product| product.filename.starts_with(&prefix))
            .unwrap();
        assert_eq!(product.year, "2026");
        assert_eq!(product.month, "01");
        assert_eq!(product.day, "30");
        assert_eq!(product.orbit, "43003");
    }
}

#[test]
fn s5p_radiance_reads_a_zoomed_2d_tile_when_available() {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../mock_datasets/S5P");
    let Some(path) = std::fs::read_dir(directory).ok().and_then(|entries| {
        entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .find(|path| {
                path.file_name()
                    .is_some_and(|name| name.to_string_lossy().starts_with("S5P_OFFL_L1B_RA_BD3_"))
            })
    }) else {
        return;
    };
    let file = File::open(&path).unwrap();
    let dataset = "/BAND3_RADIANCE/STANDARD_MODE/OBSERVATIONS/radiance";
    let shape = file.dataset_info(dataset).unwrap().shape;
    let slice = TableSlice::with_leading_time(&shape, true, PinnedDefault::Middle);
    let image =
        load_heatmap_tile(&file, dataset, &shape, &slice, [1800, 1832, 200, 264], 0.0).unwrap();
    assert_eq!(image.grid, [32, 64]);
    assert_eq!(image.values.len(), 2048);
    assert!(image.values.iter().any(|value| value.is_finite()));
}

#[test]
fn dataset_format_schema_rejects_invalid_scan_values_and_depth() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../settings/runtime");
    let workspace = TempWorkspace::new("dataset-format-schema-test").unwrap();
    let temporary = workspace.path();
    copy_settings_for_schema_test(&source, temporary);
    assert!(Project::load(temporary.join("DIPfile")).is_ok());
    let format_file = temporary.join("dataset/formats/gome2_l1b.dip");
    let original = std::fs::read_to_string(&format_file).unwrap();
    for (valid, invalid) in [
        (
            "default_filter = \"forward\"",
            "default_filter = \"sideways\"",
        ),
        (
            "forward_values = [1]",
            "forward_values = [\"not-a-number\"]",
        ),
        ("forward_values = [1]", "forward_values = []"),
        ("forward_values = [1]", "forward_values = none"),
    ] {
        assert!(original.contains(valid));
        std::fs::write(&format_file, original.replacen(valid, invalid, 1)).unwrap();
        assert!(
            Project::load(temporary.join("DIPfile")).is_err(),
            "DIPL accepted {invalid}"
        );
    }
    let schema_file = temporary.join("dataset/formats/fdr_atmos_uvn.dip");
    let original_format = std::fs::read_to_string(&schema_file).unwrap();
    assert!(original_format.contains("overpass_group_depth = 1"));
    std::fs::write(&format_file, original).unwrap();
    std::fs::write(
        &schema_file,
        original_format.replacen("overpass_group_depth = 1", "overpass_group_depth = 9", 1),
    )
    .unwrap();
    assert!(
        Project::load(temporary.join("DIPfile")).is_err(),
        "DIPL accepted overpass_group_depth = 9"
    );
}

#[test]
fn viewer_schema_bounds_hover_tooltip_delay() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../settings/runtime");
    let workspace = TempWorkspace::new("viewer-schema-test").unwrap();
    let temporary = workspace.path();
    copy_settings_for_schema_test(&source, temporary);
    let viewer = temporary.join("viewer.dip");
    let original = std::fs::read_to_string(&viewer).unwrap();
    assert!(Project::load(temporary.join("DIPfile")).is_ok());

    let with_delay = original.replacen(
        "viewer : h5jive_settings\n",
        "viewer : h5jive_settings\n  labels\n    hover_tooltip_delay int = 0\n",
        1,
    );
    assert_ne!(with_delay, original);
    for (value, valid) in [(0, true), (2000, true), (2001, false)] {
        let edited = with_delay.replacen(
            "hover_tooltip_delay int = 0",
            &format!("hover_tooltip_delay int = {value}"),
            1,
        );
        std::fs::write(&viewer, edited).unwrap();
        assert_eq!(
            Project::load(temporary.join("DIPfile")).is_ok(),
            valid,
            "viewer.labels.hover_tooltip_delay = {value}"
        );
    }
}

#[test]
fn dimensional_settings_declare_dipl_units() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let runtime = Project::load(root.join("settings/runtime/DIPfile")).unwrap();
    for (path, unit) in [
        ("viewer.graphics.forwarded_x11_redraw_rate", "Hz"),
        ("viewer.export.plot_timeout", "s"),
        ("viewer.export.recipe_width", "px"),
        ("viewer.export.recipe_height", "px"),
        ("viewer.layout.sidebar_width", "px"),
        ("viewer.labels.hover_tooltip_delay", "ms"),
        ("viewer.views.data.table.row_header_width", "px"),
        ("viewer.views.earth_background.max_width", "px"),
        ("viewer.views.globe.satellite_marker_radius", "px"),
        ("viewer.views.globe.satellite_sun_vector_length", "px"),
        ("viewer.views.globe.satellite_sun_symbol_radius", "px"),
        ("viewer.views.globe.satellite_diagram_height", "px"),
        ("viewer.views.globe.satellite_diagram_azimuth", "deg"),
        ("viewer.views.globe.satellite_playback_duration", "s"),
        ("viewer.views.globe.texture_error", "px"),
        ("viewer.views.profiles_1d.min_width", "px"),
        ("viewer.views.profiles_1d.refinement_delay", "ms"),
        ("viewer.views.profiles_1d.fixed_resolution", "%"),
        ("viewer.views.slice_2d.cell_size", "px"),
        ("viewer.views.spatial_3d.axis_tick_length", "px"),
        ("viewer.views.world_map.point_radius", "px"),
        ("themes[h5jive].rounding", "px"),
        ("pics[algeria_3].center_latitude", "deg"),
        ("pics[algeria_3].usable_width", "km"),
        ("pics[algeria_3].usable_height", "km"),
        ("pics[algeria_3].altitude", "m"),
    ] {
        assert_eq!(
            runtime.node(path).unwrap().units().unwrap().as_deref(),
            Some(unit),
            "{path}"
        );
    }
    for path in [
        "data_color_profiles[viridis_high_contrast].min_special_chroma",
        "dataset_formats[gridmet].default_time",
        "viewer.layout.details_fraction",
        "viewer.export.recipe_pixel_ratio",
        "viewer.views.slice_2d.value_min",
        "viewer.views.globe.satellite_max_samples",
        "viewer.views.globe.satellite_playback_speed",
        "viewer.views.globe.satellite_radius_factor",
        "viewer.views.world_map.max_points",
    ] {
        assert_eq!(runtime.node(path).unwrap().units().unwrap(), None, "{path}");
    }

    let build = Project::load(root.join("settings/build/DIPfile")).unwrap();
    for (path, unit) in [
        ("gui_spacing.table_cell_padding_x", "px"),
        ("notice_display.info_timeout", "s"),
        ("notice_display.padding_x", "px"),
        ("plugin_layout.rail_width", "px"),
    ] {
        assert_eq!(
            build.node(path).unwrap().units().unwrap().as_deref(),
            Some(unit),
            "{path}"
        );
    }
    assert_eq!(
        build
            .node("resource_limits.tree_max_depth")
            .unwrap()
            .units()
            .unwrap(),
        None
    );

    let scenes = Project::load(root.join("settings/scenes/DIPfile")).unwrap();
    for (path, unit) in [
        ("scenes[view-data].width", "px"),
        ("scenes[feature-distribution].sidebar_width", "px"),
        ("scenes[plugin-spatiotemporal-subset].west", "deg"),
        ("scenes[view-3d-volume].pane_a.volume_yaw", "rad"),
        ("scenes[view-data].settle", "ms"),
        ("scenes[view-data].timeout", "s"),
    ] {
        assert_eq!(
            scenes.node(path).unwrap().units().unwrap().as_deref(),
            Some(unit),
            "{path}"
        );
    }
}

#[test]
fn mock_product_formats_discover_geolocation_when_available() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../mock_datasets");
    if !root.exists() {
        return;
    }
    let mut pending = vec![root.clone()];
    let mut checked = 0;
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(directory).unwrap() {
            let file_path = entry.unwrap().path();
            if file_path.is_dir() {
                pending.push(file_path);
                continue;
            }
            if file_path
                .extension()
                .is_none_or(|extension| extension != "nc")
            {
                continue;
            }
            let relative = file_path.strip_prefix(&root).unwrap();
            let family = relative
                .components()
                .next()
                .unwrap()
                .as_os_str()
                .to_str()
                .unwrap();
            let path = match family {
                "GOME" => "/MODE_NADIR/BAND_3/OBSERVATIONS/radiance",
                "SCIAMACHY" => "/MODE_NADIR/BAND_09/OBSERVATIONS/radiance",
                "GOME2" => "/MODE_NADIR/BAND_1A/OBSERVATIONS/radiance",
                "FDR" => "/GOME/NIR/OBSERVATIONS/radiance_fdr",
                "S5P" => match file_path
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .split("_L1B_RA_BD")
                    .nth(1)
                    .and_then(|suffix| suffix.chars().next())
                {
                    Some('3') => "/BAND3_RADIANCE/STANDARD_MODE/OBSERVATIONS/radiance",
                    Some('4') => "/BAND4_RADIANCE/STANDARD_MODE/OBSERVATIONS/radiance",
                    Some('5') => "/BAND5_RADIANCE/STANDARD_MODE/OBSERVATIONS/radiance",
                    _ => continue,
                },
                _ => continue,
            };
            let file = File::open(&file_path).unwrap();
            let geolocation = file
                .geolocation_with_rules(path, &test_settings().dataset_rules)
                .unwrap()
                .unwrap_or_else(|| panic!("no geolocation for {}: {path}", file_path.display()));
            assert!(geolocation.latitude.ends_with("/GEODATA/latitude"));
            assert!(geolocation.longitude.ends_with("/GEODATA/longitude"));
            assert!(geolocation.latitude_bounds.is_some());
            assert!(geolocation.longitude_bounds.is_some());
            if matches!(family, "GOME2" | "SCIAMACHY") {
                let scan = geolocation.scan_direction.as_ref().unwrap();
                let expected_group = if family == "GOME2" {
                    "/GEODATA/"
                } else {
                    "/OBSERVATIONS/"
                };
                assert!(scan.path.contains(expected_group));
                assert_eq!(scan.forward_values.len(), 1);
                assert_eq!(scan.backward_values.len(), 1);
            }
            checked += 1;
        }
    }
    assert!(checked > 0);
}

#[test]
fn mock_scan_flags_reach_map_pixels_when_available() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../mock_datasets");
    let products = [
        (
            root.join("GOME2/01/12/20130112080756Z_32344_gome.nc"),
            "/MODE_NADIR/BAND_1A/OBSERVATIONS/radiance",
        ),
        (
            root.join("SCIAMACHY/EN1_RPRO_SCI_____1C_20090606T064119_20090606T081734_037993_01_041000_20230808T124622.nc"),
            "/MODE_NADIR/BAND_09/OBSERVATIONS/radiance",
        ),
    ];
    for (product, path) in products {
        if !product.exists() {
            continue;
        }
        let file = File::open(&product).unwrap();
        let geo = file
            .geolocation_with_rules(path, &test_settings().dataset_rules)
            .unwrap()
            .unwrap();
        let shape = file.dataset_info(path).unwrap().shape;
        let request = MapLoadRequest::new(path, &shape, &geo, 30_000).time(Some(0));
        let map = load_map_data(&file, &request).unwrap();
        let forward = map
            .points
            .iter()
            .filter(|point| point.scan_direction == Some(ScanDirectionClass::Forward))
            .count();
        let backward = map
            .points
            .iter()
            .filter(|point| point.scan_direction == Some(ScanDirectionClass::Backward))
            .count();
        assert!(
            forward > 0,
            "{} has no forward map pixels",
            product.display()
        );
        assert!(
            backward > 0,
            "{} has no backward map pixels",
            product.display()
        );
    }
}

#[test]
fn geospatial_views_start_at_the_middle_of_the_fourth_axis() {
    let selection = Selection {
        file: 0,
        path: "/radiance".into(),
    };
    let shape = [1, 219, 3, 1024];
    let mut map = GeoViewControls::new(true, test_settings().view_defaults.map_opacity);
    let mut globe = GeoViewControls::new(true, test_settings().view_defaults.globe_opacity);
    for controls in [&map, &globe] {
        assert_eq!(controls.applied.opacity, 0.8);
        assert_eq!(controls.applied.pixel_style, 2);
    }
    assert_eq!(test_settings().map_pinned_default, PinnedDefault::Middle);
    assert_eq!(test_settings().globe_pinned_default, PinnedDefault::Middle);
    map.sync_source(
        Some((&selection, &shape)),
        test_settings().map_pinned_default,
        ScanFilter::Forward,
        1,
    );
    globe.sync_source(
        Some((&selection, &shape)),
        test_settings().globe_pinned_default,
        ScanFilter::Forward,
        1,
    );
    assert_eq!(map.applied.pinned, 512);
    assert_eq!(globe.applied.pinned, 512);
    assert_eq!(map.applied.time, Some(0));
    assert_eq!(globe.applied.time, Some(0));
    assert_eq!(map.applied.scan_filter, ScanFilter::Forward);
    assert_eq!(globe.applied.scan_filter, ScanFilter::Forward);
    map.draft.pinned = 300;
    assert_eq!(map.applied.pinned, 512);
}

#[test]
fn geospatial_views_default_to_one_leading_slice() {
    let selection = Selection {
        file: 0,
        path: "/reflectance".into(),
    };
    let shape = [284, 1563, 1743];
    let mut map = GeoViewControls::new(true, 0.8);
    let mut globe = GeoViewControls::new(true, 0.8);
    map.sync_source(
        Some((&selection, &shape)),
        PinnedDefault::Middle,
        ScanFilter::Both,
        0,
    );
    globe.sync_source(
        Some((&selection, &shape)),
        PinnedDefault::Middle,
        ScanFilter::Both,
        0,
    );
    assert_eq!(map.applied.time, Some(142));
    assert_eq!(globe.applied.time, Some(142));

    let mut start = GeoViewControls::new(true, 0.8);
    start.sync_source(
        Some((&selection, [284, 1563, 1743].as_slice())),
        PinnedDefault::Start,
        ScanFilter::Both,
        0,
    );
    assert_eq!(start.applied.time, Some(0));

    let mut explicit = GeoViewControls::new(true, 0.8);
    explicit.sync_source(
        Some((&selection, [284, 1563, 1743].as_slice())),
        PinnedDefault::Middle,
        ScanFilter::Both,
        7,
    );
    assert_eq!(explicit.applied.time, Some(6));

    let mut two_dimensional = GeoViewControls::new(true, 0.8);
    two_dimensional.sync_source(
        Some((&selection, [1563, 1743].as_slice())),
        PinnedDefault::Middle,
        ScanFilter::Both,
        0,
    );
    assert_eq!(two_dimensional.applied.time, None);
}

#[test]
fn map_viewport_fit_frames_a_small_swath_and_keeps_the_world_at_zoom_one() {
    let swath = MapViewport::fit([-83.55, 9.0], 0.06, 0.05, 4096.0);
    assert!((swath.zoom - 2880.0).abs() < 1.0);
    let origin = [0.0, 0.0];
    let size = [720.0, 360.0];
    for (longitude, latitude) in [(-83.58, 8.975), (-83.52, 9.025)] {
        let projected = swath.project(origin, size, longitude, latitude);
        assert!((0.0..=size[0]).contains(&projected[0]));
        assert!((0.0..=size[1]).contains(&projected[1]));
    }
    let world = MapViewport::fit([0.0, 0.0], 360.0, 180.0, 4096.0);
    assert_eq!(world.zoom, 1.0);
    assert_eq!(world.center, [0.0, 0.0]);
}

#[test]
fn geospatial_auto_fit_settings_load_from_dipl() {
    let settings = test_settings();
    assert!(settings.map_auto_fit);
    assert!(settings.globe_auto_fit);
    assert_eq!(settings.map_max_zoom, 4096.0);
    assert_eq!(settings.globe_zoom_max, 1024.0);
}

#[test]
fn regular_grid_format_options_apply_to_root_level_datasets() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/plugins/spatiotemporal_subset/era5/ERA5_2026_04.nc");
    let file = File::open(&path).unwrap();
    let rule = h5jive_data::GeolocationRule {
        file_glob: "ERA5_*.nc".into(),
        latitude: "latitude".into(),
        longitude: "longitude".into(),
        deduce_bounds: true,
        default_time: 7,
        ..Default::default()
    };
    let geolocation = file
        .geolocation_with_rules("u10", &[rule])
        .unwrap()
        .unwrap();
    assert!(geolocation.deduce_bounds);
    assert_eq!(geolocation.default_time, 7);
}

#[test]
fn pics_catalog_loads_reference_and_additional_regions() {
    let sites = &test_settings().pics_sites;
    assert_eq!(sites.len(), 22);
    assert_eq!(sites.iter().filter(|site| site.reference).count(), 6);
    assert!(sites
        .iter()
        .any(|site| site.name == "Libya 4" && site.center == [23.39, 28.55]));
    for site in sites {
        assert!((1..=2).contains(&site.regions.len()));
        for region in &site.regions {
            assert!(region.bounds[0] < region.bounds[2]);
            assert!(region.bounds[1] < region.bounds[3]);
        }
        if site.reference {
            let ceos = site.regions[0].bounds;
            let cnes = site.regions[1].bounds;
            assert!(ceos[0] < site.center[0] && site.center[0] < ceos[2]);
            assert!(ceos[1] < site.center[1] && site.center[1] < ceos[3]);
            assert!(cnes[0] >= ceos[0] && cnes[2] <= ceos[2]);
            assert!(cnes[1] >= ceos[1] && cnes[3] <= ceos[3]);
        }
        assert!(site.source_url.starts_with("https://"));
    }
    let project =
        Project::load(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../settings/runtime/DIPfile"))
            .unwrap();
    let site = project.node("pics[algeria_3]").unwrap();
    assert_eq!(
        site.metadata("url").unwrap().as_deref(),
        Some("https://calval.cr.usgs.gov/apps/algeria-3")
    );
    assert!(project.node("pics[algeria_3].source_url").is_err());
}

#[test]
fn pics_schema_rejects_cnes_region_outside_ceos_region() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../settings/runtime");
    let workspace = TempWorkspace::new("pics-schema-test").unwrap();
    let temporary = workspace.path();
    copy_settings_for_schema_test(&source, temporary);
    let catalog = temporary.join("pics/ceos_reference.dip");
    let original = std::fs::read_to_string(&catalog).unwrap();
    assert!(Project::load(temporary.join("DIPfile")).is_ok());
    for (valid, invalid) in [
        ("cnes_south = 30.22", "cnes_south = 29.70"),
        ("cnes_north = 30.42", "cnes_north = 30.80"),
        ("cnes_west = 7.56", "cnes_west = 7.10"),
        ("cnes_east = 7.76", "cnes_east = 8.20"),
    ] {
        assert!(original.contains(valid));
        std::fs::write(&catalog, original.replacen(valid, invalid, 1)).unwrap();
        assert!(
            Project::load(temporary.join("DIPfile")).is_err(),
            "DIPL accepted {invalid}"
        );
    }
}

#[test]
fn map_zoom_preserves_pointer_location_and_pan_moves_view() {
    let origin = [10.0, 20.0];
    let size = [720.0, 360.0];
    let pointer = [400.0, 150.0];
    let mut view = MapViewport::default();
    let geo = view.unproject(origin, size, pointer);
    view.zoom_at(origin, size, pointer, 4.0, test_settings().map_max_zoom);
    let projected = view.project(origin, size, geo[0], geo[1]);
    assert!((projected[0] - pointer[0]).abs() < 0.001);
    assert!((projected[1] - pointer[1]).abs() < 0.001);
    view.pan(size, [40.0, -20.0]);
    let moved = view.project(origin, size, geo[0], geo[1]);
    assert!((moved[0] - pointer[0] - 40.0).abs() < 0.001);
    assert!((moved[1] - pointer[1] + 20.0).abs() < 0.001);
    let anchor = view.unproject(origin, size, pointer);
    view.zoom_at(
        origin,
        size,
        pointer,
        10_000.0,
        test_settings().map_max_zoom,
    );
    assert_eq!(view.zoom, test_settings().map_max_zoom);
    assert!(view.zoom > 128.0);
    let projected = view.project(origin, size, anchor[0], anchor[1]);
    assert!((projected[0] - pointer[0]).abs() < 0.01);
    assert!((projected[1] - pointer[1]).abs() < 0.01);
}

#[test]
fn theme_colors_pop_in_reverse_scope_order() {
    use dear_app::imgui::{Context, StyleColor};
    let mut context = Context::create();
    context.set_ini_filename(None::<String>).unwrap();
    context.io_mut().set_display_size([640.0, 480.0]);
    context.io_mut().set_delta_time(1.0 / 60.0);
    context
        .font_atlas()
        .try_claim_legacy_renderer()
        .unwrap()
        .build();
    let ui = context.frame();
    let colors = ThemeColors(vec![
        ui.push_style_color(StyleColor::Text, [1.0, 1.0, 1.0, 1.0]),
        ui.push_style_color(StyleColor::WindowBg, [0.0, 0.0, 0.0, 1.0]),
    ]);
    drop(colors);
    let data = ProfileData {
        source_range: [0, 2],
        x_len: 2,
        sample_positions: None,
        min: -1.0,
        max: 1.0,
        log_range: Some((1.0, 1.0)),
        lines: vec![ProfileLine {
            index: 0,
            bins: vec![
                ProfileBin {
                    first: -1.0,
                    last: -1.0,
                    min: -1.0,
                    max: -1.0,
                    count: 1,
                },
                ProfileBin {
                    first: 1.0,
                    last: 1.0,
                    min: 1.0,
                    max: 1.0,
                    count: 1,
                },
            ],
        }],
    };
    let slice = ProfileSlice::new(&[2], false, PinnedDefault::Start);
    let mut visibility = ValueVisibility::default();
    let mut log_scale = false;
    let mut figure_rect = [0.0; 4];
    let mut figure_legend_rect = None;
    ui.window("Profile smoke")
        .size([500.0, 350.0], dear_app::imgui::Condition::Always)
        .build(|| {
            draw_profile_plot(
                &ui,
                &data,
                &data,
                &slice,
                &["Index".into()],
                "Temperature (K)",
                &test_settings().palette,
                &std::collections::HashMap::from([(0, "0 (12.5)".into()), (1, "1 (13.5)".into())]),
                &["Value".into()],
                test_settings().display_decimals,
                &mut super::ProfileNavigation::default(),
                false,
                true,
                &mut visibility,
                &mut log_scale,
                test_settings(),
                false,
                &mut super::ResolutionState::default(),
                true,
                &mut figure_rect,
                &mut figure_legend_rect,
            )
        });
}

#[test]
fn profile_plot_without_finite_values_closes_its_legend_child() {
    use dear_app::imgui::{Condition, Context};
    let mut context = Context::create();
    context.set_ini_filename(None::<String>).unwrap();
    context.io_mut().set_display_size([640.0, 480.0]);
    context.io_mut().set_delta_time(1.0 / 60.0);
    context
        .font_atlas()
        .try_claim_legacy_renderer()
        .unwrap()
        .build();
    let ui = context.frame();
    let data = ProfileData {
        source_range: [0, 2],
        x_len: 2,
        sample_positions: None,
        min: f64::INFINITY,
        max: f64::NEG_INFINITY,
        log_range: None,
        lines: vec![ProfileLine {
            index: 0,
            bins: vec![ProfileBin::default(), ProfileBin::default()],
        }],
    };
    let slice = ProfileSlice::new(&[2], false, PinnedDefault::Start);
    let settings = test_settings();
    let mut visibility = ValueVisibility::default();
    let mut log_scale = false;
    let mut figure_rect = [0.0; 4];
    let mut figure_legend_rect = None;
    ui.window("Empty profile smoke")
        .size([500.0, 350.0], Condition::Always)
        .build(|| {
            draw_profile_plot(
                &ui,
                &data,
                &data,
                &slice,
                &["Index".into()],
                "Temperature (K)",
                &settings.palette,
                &std::collections::HashMap::from([(0, "0 (12.5)".into()), (1, "1 (13.5)".into())]),
                &["Value".into()],
                settings.display_decimals,
                &mut super::ProfileNavigation::default(),
                false,
                true,
                &mut visibility,
                &mut log_scale,
                settings,
                false,
                &mut super::ResolutionState::default(),
                true,
                &mut figure_rect,
                &mut figure_legend_rect,
            );
        });
    assert!(figure_legend_rect.is_none());
}

#[test]
fn profile_mouse_navigation_zooms_pans_selects_and_bounds_the_domain() {
    use dear_app::imgui::{Condition, Context, MouseButton};
    let mut context = Context::create();
    context.set_ini_filename(None::<String>).unwrap();
    context.io_mut().set_display_size([900., 650.]);
    context.io_mut().set_delta_time(1. / 60.);
    context
        .font_atlas()
        .try_claim_legacy_renderer()
        .unwrap()
        .build();
    let data = ProfileData {
        source_range: [0, 100],
        x_len: 100,
        sample_positions: None,
        min: -50.,
        max: 49.,
        log_range: Some((1., 49.)),
        lines: vec![ProfileLine {
            index: 0,
            bins: (0..100)
                .map(|i| {
                    let v = i as f64 - 50.;
                    ProfileBin {
                        first: v,
                        last: v,
                        min: v,
                        max: v,
                        count: 1,
                    }
                })
                .collect(),
        }],
    };
    let slice = ProfileSlice::new(&[100], false, PinnedDefault::Start);
    let mut navigation = super::ProfileNavigation::default();
    let render = |context: &mut Context, navigation: &mut super::ProfileNavigation| {
        let ui = context.frame();
        let mut visibility = ValueVisibility {
            positive: false,
            negative: false,
            zero: false,
            ..Default::default()
        };
        ui.window("Profile interaction")
            .position([0., 0.], Condition::Always)
            .size([850., 600.], Condition::Always)
            .build(|| {
                draw_profile_plot(
                    &ui,
                    &data,
                    &data,
                    &slice,
                    &["Index".into()],
                    "Value",
                    &test_settings().palette,
                    &Default::default(),
                    &["Value".into()],
                    3,
                    navigation,
                    false,
                    false,
                    &mut visibility,
                    &mut false,
                    test_settings(),
                    false,
                    &mut super::ResolutionState::default(),
                    false,
                    &mut [0.; 4],
                    &mut None,
                );
            });
        context.end_frame();
    };
    render(&mut context, &mut navigation);
    context.io_mut().add_mouse_pos_event([300., 200.]);
    render(&mut context, &mut navigation);
    context.io_mut().add_mouse_wheel_event([0., 2.]);
    render(&mut context, &mut navigation);
    let zoomed = navigation.viewport;
    assert!(zoomed.x[1] - zoomed.x[0] < 1.);
    assert!(zoomed.y[1] - zoomed.y[0] < 1.);
    context
        .io_mut()
        .add_mouse_button_event(MouseButton::Left, true);
    render(&mut context, &mut navigation);
    context.io_mut().add_mouse_pos_event([340., 225.]);
    render(&mut context, &mut navigation);
    assert_ne!(navigation.viewport.x[0], zoomed.x[0]);
    assert!(
        ((navigation.viewport.x[1] - navigation.viewport.x[0]) - (zoomed.x[1] - zoomed.x[0])).abs()
            < 1e-12
    );
    context
        .io_mut()
        .add_mouse_button_event(MouseButton::Left, false);
    render(&mut context, &mut navigation);
    let before_box = navigation.viewport;
    context
        .io_mut()
        .add_mouse_button_event(MouseButton::Right, true);
    render(&mut context, &mut navigation);
    context.io_mut().add_mouse_pos_event([440., 325.]);
    render(&mut context, &mut navigation);
    context
        .io_mut()
        .add_mouse_button_event(MouseButton::Right, false);
    render(&mut context, &mut navigation);
    assert!(
        navigation.viewport.x[1] - navigation.viewport.x[0] < before_box.x[1] - before_box.x[0]
    );
    context.io_mut().add_mouse_wheel_event([0., -100.]);
    render(&mut context, &mut navigation);
    assert_eq!(navigation.viewport, super::ProfileViewport::default());
}

#[test]
fn workspace_icon_reuses_the_active_draw_list() {
    use dear_app::imgui::{Condition, Context};
    let mut context = Context::create();
    context.set_ini_filename(None::<String>).unwrap();
    context.io_mut().set_display_size([640.0, 480.0]);
    context.io_mut().set_delta_time(1.0 / 60.0);
    context
        .font_atlas()
        .try_claim_legacy_renderer()
        .unwrap()
        .build();
    let ui = context.frame();
    ui.window("Workspace icon smoke")
        .size([300.0, 80.0], Condition::Always)
        .build(|| {
            let draw = ui.get_window_draw_list();
            draw.add_rect([10.0, 10.0], [40.0, 40.0], [1.0; 4])
                .filled(true)
                .build();
            draw_workspace_mode_icon(&draw, WorkspaceMode::DatasetBrowser, [15.0, 15.0], [1.0; 4]);
        });
}

#[test]
fn heatmap_navigation_zooms_around_the_center_and_stays_in_bounds() {
    let full = [0.0, 100.0, 0.0, 50.0];
    let zoomed = heatmap_zoom_limits(full, full, 2.0);
    assert_eq!(zoomed, [25.0, 75.0, 12.5, 37.5]);
    assert_eq!(heatmap_zoom_limits(zoomed, full, 0.5), full);
    let edge = heatmap_zoom_limits([90.0, 100.0, 40.0, 50.0], full, 2.0);
    assert_eq!(edge, [92.5, 97.5, 42.5, 47.5]);
}

#[test]
fn table_region_tracks_axis_order_and_pins() {
    let shape = [8, 32, 48, 16];
    let slice = TableSlice {
        row_axis: Some(2),
        column_axis: 0,
        pinned: vec![0, 7, 0, 3],
    };
    let (start, count) = slice.region(&shape, 5, 8, 2, 4);
    assert_eq!(start, [2, 7, 5, 3]);
    assert_eq!(count, [2, 1, 3, 1]);
    assert_eq!(slice.region_offset(&count, 5, 2, &start), 0);
    assert_eq!(slice.region_offset(&count, 7, 3, &start), 5);
    assert_eq!(slice.cell_coordinates(5, 2), [2, 7, 5, 3]);
    let mut next_slice = slice.clone();
    next_slice.pinned[3] = 4;
    assert_eq!(next_slice.cell_coordinates(5, 2), [2, 7, 5, 4]);
    let one_dimensional = TableSlice::new(&[8], PinnedDefault::Start);
    assert_eq!(one_dimensional.rows(&[8]), 8);
    assert_eq!(one_dimensional.columns(&[8]), 1);
    assert_eq!(one_dimensional.region(&[8], 2, 5, 0, 1), (vec![2], vec![3]));
    assert_eq!(one_dimensional.cell_coordinates(3, 0), [3]);
}

#[test]
fn table_and_heatmap_default_to_axes_after_leading_time() {
    let shape = [8, 32, 48];
    let table = TableSlice::with_leading_time(&shape, true, PinnedDefault::Start);
    assert_eq!((table.row_axis, table.column_axis), (Some(1), 2));
    assert_eq!(table.pinned[0], 0);
    assert_eq!(
        table.region(&shape, 4, 6, 7, 10),
        (vec![0, 4, 7], vec![1, 2, 3])
    );
    let later_time = TableSlice::with_leading_time(&shape, true, PinnedDefault::Middle);
    assert_eq!(later_time.pinned[0], 4);
    assert_eq!(later_time.region(&shape, 4, 6, 7, 10).0, [4, 4, 7]);
    let ordinary = TableSlice::with_leading_time(&shape, false, PinnedDefault::Start);
    assert_eq!((ordinary.row_axis, ordinary.column_axis), (Some(0), 1));
    let two_dimensional = TableSlice::with_leading_time(&[8, 32], true, PinnedDefault::Start);
    assert_eq!(
        (two_dimensional.row_axis, two_dimensional.column_axis),
        (None, 1)
    );
    assert_eq!(
        two_dimensional.region(&[8, 32], 4, 6, 0, 1),
        ([0, 4].to_vec(), [1, 2].to_vec())
    );
    let heatmap = TableSlice::for_heatmap(&[8, 32], true, PinnedDefault::Start);
    assert_eq!((heatmap.row_axis, heatmap.column_axis), (Some(0), 1));
    assert_eq!(
        heatmap.region(&[8, 32], 4, 6, 7, 10),
        ([4, 7].to_vec(), [2, 3].to_vec())
    );
    let cube_heatmap = TableSlice::for_heatmap(&shape, true, PinnedDefault::Start);
    assert_eq!(
        (cube_heatmap.row_axis, cube_heatmap.column_axis),
        (Some(1), 2)
    );
}

#[test]
fn table_and_heatmap_prefer_discovered_spatial_axes() {
    let shape = [8, 32, 48];
    let spatial = Some(h5jive_data::SpatialAxes {
        row_axis: 1,
        column_axis: 2,
    });
    let table = TableSlice::with_default_axes(&shape, true, spatial, PinnedDefault::Middle);
    assert_eq!((table.row_axis, table.column_axis), (Some(1), 2));
    assert_eq!(table.pinned, [4, 16, 24]);
    let swapped = Some(h5jive_data::SpatialAxes {
        row_axis: 2,
        column_axis: 1,
    });
    let table = TableSlice::with_default_axes(&shape, false, swapped, PinnedDefault::Start);
    assert_eq!((table.row_axis, table.column_axis), (Some(2), 1));
    let heatmap = TableSlice::for_heatmap_with_axes(&shape, true, spatial, PinnedDefault::Start);
    assert_eq!((heatmap.row_axis, heatmap.column_axis), (Some(1), 2));

    for invalid in [
        h5jive_data::SpatialAxes {
            row_axis: 0,
            column_axis: 0,
        },
        h5jive_data::SpatialAxes {
            row_axis: 1,
            column_axis: 3,
        },
    ] {
        let fallback =
            TableSlice::with_default_axes(&shape, true, Some(invalid), PinnedDefault::Start);
        assert_eq!((fallback.row_axis, fallback.column_axis), (Some(1), 2));
    }
    let time_only = [8, 32];
    let fallback = TableSlice::with_default_axes(&time_only, true, spatial, PinnedDefault::Start);
    assert_eq!((fallback.row_axis, fallback.column_axis), (None, 1));
    let fallback_heatmap =
        TableSlice::for_heatmap_with_axes(&time_only, true, spatial, PinnedDefault::Start);
    assert_eq!(
        (fallback_heatmap.row_axis, fallback_heatmap.column_axis),
        (Some(0), 1)
    );
}

#[test]
fn table_and_2d_slice_open_on_discovered_spatial_axes() {
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/rasters/envi_geographic.bsq");
    let selection = Selection {
        file: 0,
        path: "/envi_geographic/data".into(),
    };
    let file = File::open(&source).unwrap();
    assert_eq!(
        file.spatial_axes(&selection.path).unwrap(),
        Some(h5jive_data::SpatialAxes {
            row_axis: 1,
            column_axis: 2,
        })
    );
    let settings = Settings::for_screenshot("").unwrap();
    let mut app = App {
        session: SessionState::new(vec![file], &[(source, None)], Some(selection)),
        workspace: WorkspaceState::new(&settings),
        dataset: DatasetState::new(),
        metadata: MetadataState::default(),
        pane: PaneState::new(&settings, ViewMode::Data),
        resource_monitor: ResourceMonitor::new(),
        gpu_initialized: Arc::new(AtomicBool::new(false)),
        wayland_session: false,
        forwarded_x11: false,
        display_backend: None,
        settings,
    };
    app.refresh_selected_view();
    let table = app.pane.draft_table.as_ref().expect("table defaults");
    assert_eq!((table.row_axis, table.column_axis), (Some(1), 2));
    assert_eq!(app.pane.applied_table.as_ref(), Some(table));
    let slice = app.pane.heatmap.draft_slice.as_ref().expect("2D defaults");
    assert_eq!((slice.row_axis, slice.column_axis), (Some(1), 2));
    assert_eq!(app.pane.heatmap.applied_slice.as_ref(), Some(slice));
}

#[test]
fn display_precision_uses_fixed_notation_only_in_the_middle_range() {
    assert_eq!(test_settings().display_decimals, 4);
    assert_eq!(format_value(0.0, 4), "0");
    assert_eq!(format_value(-0.0, 4), "0");
    assert_eq!(format_value(0.001, 4), "0.001");
    assert_eq!(format_value(1000.0, 4), "1000");
    assert_eq!(format_value(12.34567, 4), "12.3457");
    assert_eq!(format_value(1.23004, 4), "1.23");
    assert_eq!(format_value(0.000123456, 4), "1.2346e-4");
    assert_eq!(format_value(1000.1, 4), "1.0001e3");
    assert_eq!(format_value(-0.000001, 4), "-1e-6");
    assert_eq!(format_value(f64::INFINITY, 4), "+Inf");
    assert_eq!(format_value(12.34567, 2), "12.35");
    let attribute = AttributeValue {
        name: "_FillValue".into(),
        value: "9969209968386869000000000000000000000".into(),
        float_values: Some(vec![9.969209968386869e36]),
    };
    assert_eq!(format_attribute_value(&attribute, 4), "9.9692e36");
    let vector = AttributeValue {
        name: "scale".into(),
        value: "raw".into(),
        float_values: Some(vec![0.001, 1000.1]),
    };
    assert_eq!(format_attribute_value(&vector, 4), "[0.001, 1.0001e3]");
    assert_eq!(human_bytes(1536, 4), "1.5 KiB");
}

#[test]
fn pinned_defaults_choose_start_middle_or_end() {
    let shape = [8, 5, 1, 0];
    assert_eq!(
        TableSlice::new(&shape, PinnedDefault::Start).pinned,
        [0, 0, 0, 0]
    );
    assert_eq!(
        TableSlice::new(&shape, PinnedDefault::Middle).pinned,
        [4, 2, 0, 0]
    );
    assert_eq!(
        TableSlice::new(&shape, PinnedDefault::End).pinned,
        [7, 4, 0, 0]
    );
}

#[test]
fn profile_indexes_and_pinned_dimensions_select_distinct_lines() {
    let default_slice = ProfileSlice::new(&[8, 32, 48, 16], false, PinnedDefault::Start);
    assert_eq!(default_slice.x_axis, 0);
    assert_eq!(default_slice.y_axis, None);
    let time_slice = ProfileSlice::new(&[8, 32, 48, 16], true, PinnedDefault::Middle);
    assert_eq!(time_slice.x_axis, 1);
    assert_eq!(time_slice.pinned[0], 4);
    assert_eq!(time_slice.y_axis, None);
    assert_eq!(
        ProfileSlice::new(&[8], true, PinnedDefault::Start).x_axis,
        0
    );

    assert_eq!(parse_profile_indexes("7, 2, 7", 8).unwrap(), [2, 7]);
    assert!(parse_profile_indexes("8", 8).is_err());
    assert!(parse_profile_indexes("2,", 8).is_err());

    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/arrays/space_demo.hdf5");
    let file = File::open(&path).unwrap();
    let shape = [8, 32, 48, 16];
    let slice = ProfileSlice {
        x_axis: 2,
        y_axis: Some(3),
        pinned: vec![2, 7, 0, 0],
        y_indexes: "1, 4".into(),
    };
    let data = load_profile(
        &file,
        "/observations/time_spectral_cube_4d",
        &shape,
        &slice,
        &ValueVisibility::default(),
    )
    .unwrap();
    assert_eq!(data.x_len, 48);
    assert_eq!(
        data.lines.iter().map(|line| line.index).collect::<Vec<_>>(),
        [1, 4]
    );
    for line in &data.lines {
        let expected = file
            .region(
                "/observations/time_spectral_cube_4d",
                &[2, 7, 0, line.index],
                &[1, 1, 48, 1],
            )
            .unwrap();
        let valid = expected
            .data
            .iter()
            .filter(|&&value| value.is_finite() && expected.fill_value != Some(value))
            .count();
        assert_eq!(line.bins.iter().map(|bin| bin.count).sum::<usize>(), valid);
    }

    let single = ProfileSlice {
        x_axis: 2,
        y_axis: None,
        pinned: vec![2, 7, 0, 4],
        y_indexes: String::new(),
    };
    let single_data = load_profile(
        &file,
        "/observations/time_spectral_cube_4d",
        &shape,
        &single,
        &ValueVisibility::default(),
    )
    .unwrap();
    let expected = file
        .region(
            "/observations/time_spectral_cube_4d",
            &[2, 7, 0, 4],
            &[1, 1, 48, 1],
        )
        .unwrap();
    assert_eq!(single_data.lines.len(), 1);
    for (bin, &value) in single_data.lines[0].bins.iter().zip(&expected.data) {
        if value.is_finite() && expected.fill_value != Some(value) {
            assert_eq!(bin.count, 1);
            assert_eq!(bin.first, value);
        } else {
            assert_eq!(bin.count, 0);
        }
    }
}

#[test]
fn one_dimensional_profile_plots_source_values_at_indexes() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/arrays/space_demo.hdf5");
    let file = File::open(&path).unwrap();
    let dataset = "/observations/time_curve_1d";
    let slice = ProfileSlice::new(&[8], true, PinnedDefault::Start);
    let profile = load_profile(&file, dataset, &[8], &slice, &ValueVisibility::default()).unwrap();
    let source = file.region(dataset, &[0], &[8]).unwrap();

    assert_eq!(profile.x_len, 8);
    assert_eq!(profile.lines.len(), 1);
    for (index, &value) in source.data.iter().enumerate() {
        let bin = &profile.lines[0].bins[index];
        assert_eq!(bin.count, 1);
        assert_eq!(bin.first, value);
    }
    assert_ne!(profile.lines[0].bins[0].first, 0.0);
}

#[test]
fn lin_log_example_preserves_ranges_in_profiles_and_slices() {
    let file = File::open(&lin_log_example_path()).unwrap();

    let shape = [256];
    let profile = load_profile(
        &file,
        "/lin_log_1d",
        &shape,
        &ProfileSlice::new(&shape, false, PinnedDefault::Start),
        &ValueVisibility::default(),
    )
    .unwrap();
    assert_eq!(profile.x_len, 256);
    assert_eq!(profile.lines.len(), 1);
    assert!(profile.min.is_finite() && profile.max.is_finite());
    assert!(profile.min <= 1.01e-3, "{}", profile.min);
    assert!(profile.max >= 9.9e5, "{}", profile.max);
    assert_decade_range(profile.log_range, "1D log range");

    let shape = [73, 145];
    let slice = TableSlice::new(&shape, PinnedDefault::Start);
    let ranges = scan_heatmap_ranges(&file, "/lin_log_2d", &shape, &slice).unwrap();
    assert_decade_range(ranges.linear, "2D linear range");
    assert_decade_range(ranges.logarithmic, "2D log range");

    let mixed = scan_heatmap_ranges(&file, "/mixed_specials_2d", &shape, &slice).unwrap();
    let (linear_min, linear_max) = mixed.linear.unwrap();
    assert!(linear_min.is_finite() && linear_max.is_finite());
    assert!((linear_min + 1.0).abs() < 1.0e-12, "{linear_min}");
    assert!(linear_max >= 9.9e5, "{linear_max}");
    assert_decade_range(mixed.logarithmic, "specials log range");
}

#[test]
fn lin_log_example_preserves_ranges_in_volumes_and_maps() {
    let file = File::open(&lin_log_example_path()).unwrap();
    let shape = [24, 73, 145];
    let volume = load_volume_data(
        &file,
        "/lin_log_3d",
        &shape,
        &VolumeSlice::new(&shape, false, PinnedDefault::Start),
        1_000_000,
    )
    .unwrap();
    assert!(!volume.sampled);
    assert_decade_range(volume.log_color_range, "3D log range");
    let (linear_min, linear_max) = volume.color_range.unwrap();
    assert!(linear_min.is_finite() && linear_max.is_finite());
    assert!(linear_min > 0.0 && linear_max > linear_min);

    for path in ["/lin_log_2d", "/lin_log_3d"] {
        let shape = file.dataset_info(path).unwrap().shape;
        let geolocation = file
            .geolocation_with_rules(path, &test_settings().dataset_rules)
            .unwrap()
            .unwrap();
        assert!(geolocation.deduce_bounds, "{path}");
        assert_eq!(geolocation.latitude, "/lat");
        assert_eq!(geolocation.longitude, "/lon");
        let request = MapLoadRequest::new(path, &shape, &geolocation, 30_000);
        let map = load_map_data(&file, &request).unwrap();
        assert!(!map.points.is_empty(), "{path}");
        assert!(
            map.points.iter().all(|point| point.special.is_none()),
            "{path}"
        );
        assert!(
            map.points.iter().any(|point| point.footprint.is_some()),
            "{path} has no deduced cell bounds"
        );
        assert_decade_range(map.ranges.linear, &format!("{path} linear map range"));
        assert_decade_range(map.ranges.logarithmic, &format!("{path} log map range"));
    }
}

#[test]
fn profile_overview_samples_real_positions_for_each_line() {
    let s5p_shape = [1, 3736, 450, 497];
    let mut s5p_slice = ProfileSlice::new(&s5p_shape, true, PinnedDefault::Middle);
    assert!(profile_needs_preview(&s5p_shape, &s5p_slice));
    s5p_slice.x_axis = 3;
    assert!(!profile_needs_preview(&s5p_shape, &s5p_slice));
    assert!(profile_needs_preview(
        &[3000],
        &ProfileSlice::new(&[3000], false, PinnedDefault::Start)
    ));
    let mut trailing = ProfileSlice::new(&[4, 3000], false, PinnedDefault::Start);
    trailing.x_axis = 1;
    assert!(profile_needs_preview(&[4, 3000], &trailing));

    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/arrays/space_demo.hdf5");
    let file = File::open(&path).unwrap();
    let shape = [8, 32, 48, 16];
    let slice = ProfileSlice {
        x_axis: 2,
        y_axis: Some(3),
        pinned: vec![2, 7, 0, 0],
        y_indexes: "1, 4".into(),
    };
    let preview = load_profile_preview_with_cancel(
        &file,
        "/observations/time_spectral_cube_4d",
        &shape,
        &slice,
        &ValueVisibility::default(),
        16,
        &|| false,
    )
    .unwrap();
    let positions = preview.sample_positions.as_ref().unwrap();
    assert_eq!(positions.len(), 8);
    assert_eq!(positions.first(), Some(&0));
    assert_eq!(positions.last(), Some(&47));
    for line in &preview.lines {
        for (bin, &x) in line.bins.iter().zip(positions) {
            let region = file
                .region(
                    "/observations/time_spectral_cube_4d",
                    &[2, 7, x, line.index],
                    &[1, 1, 1, 1],
                )
                .unwrap();
            let value = region.data[0];
            if SpecialValue::from_value(value, region.fill_value).is_some() {
                assert_eq!(bin.count, 0);
            } else {
                assert_eq!(bin.count, 1);
                assert_eq!(bin.first, value);
            }
        }
    }
}

#[test]
fn dipl_theme_collection_provides_distinct_profiles() {
    let settings = test_settings();
    assert_eq!(settings.view_defaults.volume_opacity, 1.0);
    assert_eq!(settings.volume_max_zoom, 32.0);
    assert_eq!(settings.volume_back_brightness, 0.45);
    assert_eq!(
        settings.value_encoding,
        h5jive_data::ValueEncoding::Physical
    );
    assert_eq!(settings.data_colormap(), settings.data_colors().colormap);
    assert_eq!(settings.graphics_backend, None);
    assert_eq!(
        settings.forwarded_x11_backend,
        dear_app::wgpu::Backends::VULKAN | dear_app::wgpu::Backends::GL
    );
    assert_eq!(
        settings.forwarded_x11_redraw_interval,
        Duration::from_millis(100)
    );
    let profile = |name| {
        settings
            .profiles
            .iter()
            .find(|profile| profile.name == name)
            .unwrap()
    };
    for name in ["dark", "light", "high_contrast", "soft_slate", "h5jive"] {
        profile(name);
    }
    let dark = &profile("dark").palette;
    let light = &profile("light").palette;
    assert!(dark.background[0] < light.background[0]);
    assert!(dark.text[0] > dark.background[0]);
    assert!(light.text[0] < light.background[0]);
    let h5jive = &profile("h5jive").palette;
    assert!(h5jive.heatmap_low[2] > h5jive.heatmap_low[0]);
    assert!(h5jive.heatmap_high[0] > h5jive.heatmap_high[2]);
    assert!(profile("soft_slate").rounding > profile("dark").rounding);
    let data_profile = |name: &str| {
        settings
            .data_color_profiles
            .iter()
            .find(|profile| profile.name == name)
            .unwrap()
    };
    for name in [
        "viridis_high_contrast",
        "plasma_high_contrast",
        "cividis_accessible",
        "rdbu_high_contrast",
        "spectral_high_contrast",
        "greys_high_contrast",
    ] {
        data_profile(name);
    }
    assert_eq!(
        data_profile("cividis_accessible").colormap,
        ColormapPreset::Cividis
    );
    assert_eq!(
        data_profile("viridis_high_contrast").colormap,
        ColormapPreset::Viridis
    );
    assert_eq!(settings.palette.nan, settings.data_colors().nan);
    assert_eq!(
        settings.palette.positive_inf,
        settings.data_colors().positive_inf
    );
    assert_eq!(
        settings.palette.negative_inf,
        settings.data_colors().negative_inf
    );
    assert_eq!(settings.palette.fill, settings.data_colors().fill);
}

#[test]
fn heatmap_ticks_follow_the_visible_cells() {
    let visible = heatmap_visible_bounds(100, 200, [40.0, 45.0, 30.0, 34.0]);
    assert_eq!(
        heatmap_axis_ticks(visible[2], visible[3], 6),
        [40, 41, 42, 43, 44]
    );
    assert_eq!(
        heatmap_axis_ticks(visible[0], visible[1], 6),
        [30, 31, 32, 33]
    );
    assert!(heatmap_axis_ticks(0, 0, 6).is_empty());
}

#[test]
fn heatmap_preserves_native_cells_and_special_values() {
    let palette = &test_settings().palette;
    for (value, fill, special) in [
        (-9999.0, Some(-9999.0), SpecialValue::Fill),
        (f64::NAN, None, SpecialValue::Nan),
        (f64::INFINITY, None, SpecialValue::PositiveInf),
        (f64::NEG_INFINITY, None, SpecialValue::NegativeInf),
    ] {
        assert_eq!(SpecialValue::from_value(value, fill), Some(special));
        assert_ne!(special.color(palette), palette.heatmap_mid);
    }
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/arrays/space_demo.hdf5");
    let file = File::open(&path).unwrap();
    let shape = [32, 48];
    let slice = TableSlice::new(&shape, PinnedDefault::Start);
    let image = load_heatmap_tile(
        &file,
        "/observations/swath_2d",
        &shape,
        &slice,
        [4, 8, 7, 12],
        -1.0,
    )
    .unwrap();
    let region = file
        .region("/observations/swath_2d", &[4, 7], &[4, 5])
        .unwrap();
    assert_eq!(image.values.len(), 20);
    for (got, expected) in image.values.iter().zip(region.data.iter()) {
        assert!(got == expected || got.is_nan() && expected.is_nan());
    }
    for row in 0..4 {
        for column in 0..5 {
            let value = image.values[row * 5 + column];
            let plotted = image.plotted[(3 - row) * 5 + column];
            let expected = if SpecialValue::from_value(value, image.fill_value).is_some() {
                -1.0
            } else {
                value
            };
            assert_eq!(plotted, expected);
        }
    }
    assert!(image
        .values
        .iter()
        .any(|&value| { SpecialValue::from_value(value, image.fill_value).is_some() }));
    let mut four_dimensional = TableSlice::new(&[8, 32, 48, 16], PinnedDefault::Start);
    four_dimensional.row_axis = Some(1);
    four_dimensional.column_axis = 2;
    four_dimensional.pinned = vec![2, 0, 0, 3];
    let cube = load_heatmap_tile(
        &file,
        "/observations/time_spectral_cube_4d",
        &[8, 32, 48, 16],
        &four_dimensional,
        [0, 2, 0, 3],
        -1.0,
    )
    .unwrap();
    let expected = file
        .region(
            "/observations/time_spectral_cube_4d",
            &[2, 0, 0, 3],
            &[1, 1, 1, 1],
        )
        .unwrap();
    assert_eq!(cube.values[0], expected.data[0]);
    assert_eq!(cube.values.len(), 6);
    assert_eq!(
        heatmap_visible_bounds(32, 48, [7.0, 12.0, 4.0, 8.0]),
        [4, 8, 7, 12]
    );
    let tile = heatmap_tile_bounds(32, 48, [4, 8, 7, 12], 65536);
    assert!(tile[0] <= 4 && tile[1] >= 8 && tile[2] <= 7 && tile[3] >= 12);
    assert_eq!(axis_ticks(32, 5), [0, 7, 15, 23, 31]);
}

#[test]
fn bundled_data_colors_contrast_with_their_colormaps() {
    for profile in &test_settings().data_color_profiles {
        validate_data_color_profile(profile)
            .unwrap_or_else(|error| panic!("{}: {error}", profile.name));
    }
}

#[test]
fn full_heatmap_overview_samples_source_cells_without_averaging() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/arrays/space_demo.hdf5");
    let file = File::open(&path).unwrap();
    let shape = [32, 48];
    let slice = TableSlice::new(&shape, PinnedDefault::Start);
    let image =
        load_heatmap_overview(&file, "/observations/swath_2d", &shape, &slice, [8, 12]).unwrap();
    assert_eq!(image.bounds, [0, 32, 0, 48]);
    assert_eq!(image.grid, [8, 12]);
    let source = file
        .region("/observations/swath_2d", &[0, 0], &shape)
        .unwrap();
    for row_bin in 0..8 {
        for column_bin in 0..12 {
            let row = overview_sample_index(row_bin, 32, 8);
            let column = overview_sample_index(column_bin, 48, 12);
            let actual = image.values[row_bin * 12 + column_bin];
            let expected = source.data[row * 48 + column];
            assert!(actual == expected || actual.is_nan() && expected.is_nan());
            let plotted = image.plotted[(7 - row_bin) * 12 + column_bin];
            assert_eq!(
                plotted,
                if SpecialValue::from_value(expected, image.fill_value).is_none() {
                    expected
                } else {
                    0.0
                }
            );
        }
    }
    let dense =
        load_heatmap_overview(&file, "/observations/swath_2d", &shape, &slice, shape).unwrap();
    for (actual, expected) in dense.values.iter().zip(&source.data) {
        assert!(actual == expected || actual.is_nan() && expected.is_nan());
    }
    let bounds = [5, 27, 7, 39];
    let cropped = load_heatmap_overview_with_cancel(
        &file,
        "/observations/swath_2d",
        &shape,
        &slice,
        bounds,
        [8, 12],
        h5jive_data::ValueEncoding::Stored,
        &|| false,
    )
    .unwrap();
    assert_eq!(cropped.bounds, bounds);
    for row_bin in 0..8 {
        for column_bin in 0..12 {
            let row = bounds[0] + overview_sample_index(row_bin, bounds[1] - bounds[0], 8);
            let column = bounds[2] + overview_sample_index(column_bin, bounds[3] - bounds[2], 12);
            let actual = cropped.values[row_bin * 12 + column_bin];
            let expected = source.data[row * 48 + column];
            assert!(actual == expected || actual.is_nan() && expected.is_nan());
        }
    }
}

#[test]
fn heatmap_range_scans_selected_plane_and_ignores_special_values() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/arrays/space_demo.hdf5");
    let file = File::open(&path).unwrap();
    let shape = [32, 48];
    let slice = TableSlice::new(&shape, PinnedDefault::Start);
    let region = file
        .region("/observations/swath_2d", &[0, 0], &shape)
        .unwrap();
    let mut expected = None;
    extend_finite_range(&mut expected, &region.data, region.fill_value);
    let actual = scan_heatmap_range(&file, "/observations/swath_2d", &shape, &slice).unwrap();
    assert_eq!(actual, expected);
    assert!(actual.is_some_and(|(min, max)| min < max));

    let shape = [8, 32, 48, 16];
    let mut slice = TableSlice::new(&shape, PinnedDefault::Start);
    slice.row_axis = Some(1);
    slice.column_axis = 2;
    slice.pinned = vec![2, 0, 0, 3];
    let region = file
        .region(
            "/observations/time_spectral_cube_4d",
            &[2, 0, 0, 3],
            &[1, 32, 48, 1],
        )
        .unwrap();
    let mut expected = None;
    extend_finite_range(&mut expected, &region.data, region.fill_value);
    assert_eq!(
        scan_heatmap_range(&file, "/observations/time_spectral_cube_4d", &shape, &slice,).unwrap(),
        expected
    );
}
