use super::*;
use h5jive_data::TempWorkspace;
use hdf5_metno::types::VarLenUnicode;
use hdf5_metno::File as H5File;
use std::str::FromStr;
use std::sync::{atomic::AtomicBool, Arc};

const EXTREME_MIN: f64 = 1e-20;
const EXTREME_MAX: f64 = 1e300;

fn base_recipe(kind: FigureRecipeKind) -> FigureRecipe {
    let settings = Settings::for_recipe().unwrap();
    let mut inputs = BTreeMap::new();
    match kind {
        FigureRecipeKind::ValueComparison => {
            inputs.insert(
                "left".to_owned(),
                FigureInput {
                    path: "a.nc".to_owned(),
                    dataset: "/field/plane".to_owned(),
                },
            );
            inputs.insert(
                "right".to_owned(),
                FigureInput {
                    path: "b.nc".to_owned(),
                    dataset: "/field/plane".to_owned(),
                },
            );
        }
        FigureRecipeKind::Scalar2d
        | FigureRecipeKind::Rgb
        | FigureRecipeKind::Profile1d
        | FigureRecipeKind::Plot1d
        | FigureRecipeKind::Spatial3d
        | FigureRecipeKind::WorldMap
        | FigureRecipeKind::Globe => {
            inputs.insert(
                "main".to_owned(),
                FigureInput {
                    path: "data.nc".to_owned(),
                    dataset: "/data".to_owned(),
                },
            );
        }
    }
    FigureRecipe {
        format: RECIPE_FORMAT.to_owned(),
        version: RECIPE_VERSION,
        kind,
        application_version: "test".to_owned(),
        output: "figure.png".to_owned(),
        inputs,
        canvas: FigureCanvasSpec {
            width: 1200,
            height: 800,
            pixel_ratio: 1,
        },
        appearance: figure_appearance_from_settings(&settings).unwrap(),
        composition: FigureCompositionSpec {
            title: "Test".to_owned(),
            caption: vec!["Caption line".to_owned()],
            include_title: true,
            white_background: false,
        },
        scalar_2d: default_scalar_2d_spec(),
        rgb: default_rgb_spec(),
        value_comparison: default_value_comparison_spec(),
        profile_1d: default_profile_1d_spec(),
        plot_1d: PlotSpec::default(),
        spatial_3d: default_spatial_3d_spec(),
        world_map: default_world_map_spec(),
        globe: default_globe_spec(),
    }
}

fn write_hdf5(path: &Path, name: &str, shape: &[usize], values: &[f64]) {
    let file = H5File::create(path).unwrap();
    file.new_dataset::<f64>()
        .shape(shape.to_vec())
        .create(name)
        .unwrap()
        .write_raw(values)
        .unwrap();
}

#[test]
fn rgb_recipe_and_runtime_schemas_share_defaults_and_constraints() {
    let runtime = include_str!("../../../../../settings/runtime/schemas/rgb.dip")
        .lines()
        .map(str::trim)
        .collect::<Vec<_>>();
    let recipe = include_str!("../../../../../settings/recipes/schemas/rgb_recipe.dip")
        .lines()
        .map(str::trim)
        .collect::<Vec<_>>();
    for expected in [
        "stretch str = \"auto\"",
        "!options [\"auto\", \"shared_percentile\", \"per_channel_percentile\", \"fixed\"]",
        "lower_percentile float = 2 %",
        "!condition (all_finite({.}) && {.} >= 0 % && {.} < {.upper_percentile})",
        "upper_percentile float = 98 %",
        "!condition (all_finite({.}) && {.} > {.lower_percentile} && {.} <= 100 %)",
        "fixed_lower float = 0.0",
        "!condition (all_finite({.}) && {.} < {.fixed_upper})",
        "fixed_upper float = 1.0",
        "!condition (all_finite({.}) && {.} > {.fixed_lower})",
        "transfer str = \"srgb\"",
        "!options [\"srgb\", \"linear\", \"gamma\"]",
        "gamma float = 2.2",
        "!condition (all_finite({.}) && {.} >= 0.1 && {.} <= 5.0)",
        "show_missing bool = false",
    ] {
        assert!(
            runtime.contains(&expected),
            "runtime RGB schema drifted: {expected}"
        );
        assert!(
            recipe.contains(&expected),
            "recipe RGB schema drifted: {expected}"
        );
    }
    assert!(runtime.contains(&"stretch_sample_values int = 65536"));
    assert!(recipe.contains(&"stretch_sample_budget int = 65536"));

    let settings = Settings::for_recipe().unwrap();
    assert_eq!(settings.rgb.display, RgbDisplayPreference::default());
    assert_eq!(default_rgb_spec().display, RgbDisplayPreference::default());
}

fn write_georeferenced_hdf5(path: &Path, name: &str, shape: &[usize], values: &[f64]) {
    let (rows, columns) = match shape {
        [rows, columns] => (*rows, *columns),
        [_, rows, columns] | [_, rows, columns, _] => (*rows, *columns),
        _ => panic!("unsupported georeferenced fixture shape {shape:?}"),
    };
    let file = H5File::create(path).unwrap();
    for (coordinate, values, units) in [
        (
            "lat",
            (0..rows)
                .map(|index| 40.0 + index as f64)
                .collect::<Vec<_>>(),
            "degrees_north",
        ),
        (
            "lon",
            (0..columns)
                .map(|index| 10.0 + index as f64)
                .collect::<Vec<_>>(),
            "degrees_east",
        ),
    ] {
        let dataset = file
            .new_dataset::<f64>()
            .shape([values.len()])
            .create(coordinate)
            .unwrap();
        dataset.write_raw(&values).unwrap();
        dataset
            .new_attr::<VarLenUnicode>()
            .create("units")
            .unwrap()
            .write_scalar(&VarLenUnicode::from_str(units).unwrap())
            .unwrap();
    }
    let dataset = file
        .new_dataset::<f64>()
        .shape(shape.to_vec())
        .create(name)
        .unwrap();
    dataset.write_raw(values).unwrap();
    for (attribute, text) in [
        ("coordinates", "lat lon"),
        ("long_name", "Temperature"),
        ("units", "K"),
    ] {
        dataset
            .new_attr::<VarLenUnicode>()
            .create(attribute)
            .unwrap()
            .write_scalar(&VarLenUnicode::from_str(text).unwrap())
            .unwrap();
    }
}

fn test_app(
    files: Vec<File>,
    paths: &[PathBuf],
    selection: Option<Selection>,
    settings: Settings,
    view: ViewMode,
) -> App {
    let inputs = paths
        .iter()
        .map(|path| (path.clone(), None))
        .collect::<Vec<_>>();
    App {
        session: SessionState::new(files, &inputs, selection),
        workspace: WorkspaceState::new(&settings),
        dataset: DatasetState::new(),
        metadata: MetadataState::default(),
        pane: PaneState::new(&settings, view),
        resource_monitor: ResourceMonitor::new(),
        gpu_initialized: Arc::new(AtomicBool::new(false)),
        wayland_session: false,
        forwarded_x11: false,
        display_backend: None,
        settings,
    }
}

fn assert_plan_roundtrip(recipe: &FigureRecipe, recipe_dir: &Path) {
    let dipl = recipe.to_dipl().unwrap();
    let parsed = FigureRecipe::parse_str(&dipl).unwrap();
    assert_eq!(&parsed, recipe);
    let original = recipe.build_plan(recipe_dir, &|| false).unwrap();
    let roundtrip = parsed.build_plan(recipe_dir, &|| false).unwrap();
    assert_eq!(roundtrip.request, original.request);
    assert_eq!(roundtrip.canvas, original.canvas);
    assert_eq!(roundtrip.composition, original.composition);
}

#[test]
fn figure_recipe_dipl_roundtrip_preserves_precision() {
    for kind in [
        FigureRecipeKind::Scalar2d,
        FigureRecipeKind::Rgb,
        FigureRecipeKind::ValueComparison,
        FigureRecipeKind::Profile1d,
        FigureRecipeKind::Spatial3d,
        FigureRecipeKind::WorldMap,
        FigureRecipeKind::Globe,
    ] {
        let recipe = base_recipe(kind);
        let dipl = recipe.to_dipl().unwrap();
        assert_eq!(FigureRecipe::parse_str(&dipl).unwrap(), recipe);
    }

    let mut scalar = base_recipe(FigureRecipeKind::Scalar2d);
    scalar.scalar_2d.range = FigureRangeSpec {
        range_mode: FigureRangeMode::Custom,
        range_source: FigureRangeSource::Frozen,
        range_min: EXTREME_MIN,
        range_max: EXTREME_MAX,
        quartile_range: FigureQuartileRange::P2P98,
        logarithmic: false,
    };
    let parsed = FigureRecipe::parse_str(&scalar.to_dipl().unwrap()).unwrap();
    assert_eq!(parsed, scalar);
    assert_eq!(
        parsed.scalar_2d.range.range_min.to_bits(),
        EXTREME_MIN.to_bits()
    );
    assert_eq!(
        parsed.scalar_2d.range.range_max.to_bits(),
        EXTREME_MAX.to_bits()
    );

    let mut rgb = base_recipe(FigureRecipeKind::Rgb);
    rgb.rgb.display.fixed_lower = EXTREME_MIN;
    rgb.rgb.display.fixed_upper = EXTREME_MAX;
    let parsed = FigureRecipe::parse_str(&rgb.to_dipl().unwrap()).unwrap();
    assert_eq!(parsed, rgb);
    assert_eq!(
        parsed.rgb.display.fixed_lower.to_bits(),
        EXTREME_MIN.to_bits()
    );
    assert_eq!(
        parsed.rgb.display.fixed_upper.to_bits(),
        EXTREME_MAX.to_bits()
    );
}

#[test]
fn figure_recipe_validation_rejects_invalid_contracts() {
    for kind in [
        FigureRecipeKind::Scalar2d,
        FigureRecipeKind::Rgb,
        FigureRecipeKind::ValueComparison,
        FigureRecipeKind::Profile1d,
        FigureRecipeKind::Spatial3d,
        FigureRecipeKind::WorldMap,
        FigureRecipeKind::Globe,
    ] {
        assert!(base_recipe(kind).validate().is_ok(), "{kind:?}");
    }

    let mut recipe = base_recipe(FigureRecipeKind::Scalar2d);
    recipe.output = String::new();
    assert!(recipe.validate().is_ok());
    recipe.output = "figure.pdf".to_owned();
    assert!(recipe.validate().is_ok());
    for output in ["figure.bmp", "figure", "figure.png.bak"] {
        recipe.output = output.to_owned();
        let error = recipe.validate().unwrap_err();
        assert!(error.contains("figure.output"), "{output}: {error}");
    }

    let mut recipe = base_recipe(FigureRecipeKind::Scalar2d);
    recipe.appearance.gui.base = "neon".to_owned();
    assert!(recipe
        .validate()
        .unwrap_err()
        .contains("appearance.gui.base"));

    let mut recipe = base_recipe(FigureRecipeKind::Scalar2d);
    recipe.appearance.gui.rounding = 17.0;
    assert!(recipe.validate().is_err());

    let mut recipe = base_recipe(FigureRecipeKind::Scalar2d);
    recipe.appearance.gui.background = "not-a-color".to_owned();
    assert!(recipe
        .validate()
        .unwrap_err()
        .contains("appearance.gui.background"));

    for colormap in ["theme", "grayscale"] {
        let mut recipe = base_recipe(FigureRecipeKind::Scalar2d);
        recipe.appearance.data.colormap = colormap.to_owned();
        assert!(recipe.validate().unwrap_err().contains("colormap"));
    }

    let mut recipe = base_recipe(FigureRecipeKind::Scalar2d);
    recipe.appearance.data.min_special_chroma = 10.0;
    assert!(recipe.validate().is_err());

    let mut recipe = base_recipe(FigureRecipeKind::Scalar2d);
    recipe.appearance.data.nan = "#FFFFFF".to_owned();
    let error = recipe.validate().unwrap_err();
    assert!(error.contains("CIELAB"), "{error}");

    let mut recipe = base_recipe(FigureRecipeKind::Scalar2d);
    recipe.appearance.labels.display_decimals = 11;
    assert!(recipe.validate().is_err());

    let mut recipe = base_recipe(FigureRecipeKind::Scalar2d);
    recipe.appearance.gui.base = "dark".to_owned();
    let dipl = recipe.to_dipl().unwrap();
    let invalid = dipl.replace("base = \"dark\"", "base = \"neon\"");
    assert_ne!(invalid, dipl);
    assert!(FigureRecipe::parse_str(&invalid).is_err());
    let invalid = dipl.replace("colormap = \"viridis\"", "colormap = \"grayscale\"");
    assert_ne!(invalid, dipl);
    assert!(FigureRecipe::parse_str(&invalid).is_err());

    let mut profile = base_recipe(FigureRecipeKind::Profile1d);
    profile.profile_1d.y_axis = Some(0);
    profile.profile_1d.x_axis = 0;
    assert!(profile.validate().is_err());

    let mut profile = base_recipe(FigureRecipeKind::Profile1d);
    profile.profile_1d.y_axis = Some(1);
    profile.profile_1d.y_indexes = String::new();
    assert!(profile.validate().unwrap_err().contains("y_indexes"));

    let mut profile = base_recipe(FigureRecipeKind::Profile1d);
    profile.profile_1d.y_axis = Some(1);
    profile.profile_1d.y_indexes = "0, nope".to_owned();
    assert!(profile.validate().unwrap_err().contains("y_indexes"));

    for (viewport, expected) in [
        (
            ProfileViewportSpec {
                x: [0.5, 0.5],
                y: [0.0, 1.0],
                x_inverted: false,
                invert_value_axis: false,
            },
            "viewport",
        ),
        (
            ProfileViewportSpec {
                x: [0.0, 1.0],
                y: [-0.1, 1.0],
                x_inverted: false,
                invert_value_axis: false,
            },
            "viewport",
        ),
    ] {
        let mut profile = base_recipe(FigureRecipeKind::Profile1d);
        profile.profile_1d.viewport = viewport;
        assert!(profile.validate().unwrap_err().contains(expected));
    }

    let mut profile = base_recipe(FigureRecipeKind::Profile1d);
    profile.profile_1d.fixed_resolution = 0;
    assert!(profile.validate().unwrap_err().contains("fixed_resolution"));

    let mut spatial = base_recipe(FigureRecipeKind::Spatial3d);
    spatial.spatial_3d.hidden_axis = Some(spatial.spatial_3d.x_axis);
    assert!(spatial
        .validate()
        .unwrap_err()
        .contains("spatial_3d axes must be distinct"));

    let mut spatial = base_recipe(FigureRecipeKind::Spatial3d);
    spatial.spatial_3d.crop_start = vec![0, 0];
    spatial.spatial_3d.crop_end = vec![1];
    assert!(spatial.validate().unwrap_err().contains("crop_start"));

    let mut spatial = base_recipe(FigureRecipeKind::Spatial3d);
    spatial.spatial_3d.fixed_resolution = 0;
    assert!(spatial.validate().unwrap_err().contains("fixed_resolution"));

    let mut spatial = base_recipe(FigureRecipeKind::Spatial3d);
    spatial.spatial_3d.opacity = 1.5;
    assert!(spatial.validate().unwrap_err().contains("opacity"));

    let mut spatial = base_recipe(FigureRecipeKind::Spatial3d);
    spatial.spatial_3d.zoom = 0.1;
    assert!(spatial.validate().unwrap_err().contains("zoom"));

    let mut spatial = base_recipe(FigureRecipeKind::Spatial3d);
    spatial.spatial_3d.pinned = -2;
    assert!(spatial.validate().unwrap_err().contains("pinned"));

    for (time, pinned, fixed_resolution, opacity) in [
        (-2, -1, 100, 0.8),
        (-1, -2, 100, 0.8),
        (-1, -1, 0, 0.8),
        (-1, -1, 101, 0.8),
        (-1, -1, 100, -0.1),
        (-1, -1, 100, 1.1),
    ] {
        let mut map = base_recipe(FigureRecipeKind::WorldMap);
        map.world_map.time = time;
        map.world_map.pinned = pinned;
        map.world_map.fixed_resolution = fixed_resolution;
        map.world_map.opacity = opacity;
        let error = map.validate().unwrap_err();
        assert!(
            error.contains("time")
                || error.contains("pinned")
                || error.contains("fixed_resolution")
                || error.contains("opacity"),
            "{error}"
        );

        let mut globe = base_recipe(FigureRecipeKind::Globe);
        globe.globe.time = time;
        globe.globe.pinned = pinned;
        globe.globe.fixed_resolution = fixed_resolution;
        globe.globe.opacity = opacity;
        let error = globe.validate().unwrap_err();
        assert!(
            error.contains("time")
                || error.contains("pinned")
                || error.contains("fixed_resolution")
                || error.contains("opacity"),
            "{error}"
        );
    }

    let mut map = base_recipe(FigureRecipeKind::WorldMap);
    map.world_map.center_longitude = 181.0;
    assert!(map.validate().unwrap_err().contains("center_longitude"));
    let mut map = base_recipe(FigureRecipeKind::WorldMap);
    map.world_map.center_latitude = -91.0;
    assert!(map.validate().unwrap_err().contains("center_latitude"));
    let mut map = base_recipe(FigureRecipeKind::WorldMap);
    map.world_map.zoom = 0.5;
    assert!(map.validate().unwrap_err().contains("zoom"));
    let mut map = base_recipe(FigureRecipeKind::WorldMap);
    map.world_map.zoom = f64::INFINITY;
    assert!(map.validate().unwrap_err().contains("finite"));

    let mut globe = base_recipe(FigureRecipeKind::Globe);
    globe.globe.yaw = f64::NAN;
    assert!(globe.validate().unwrap_err().contains("finite"));
    let mut globe = base_recipe(FigureRecipeKind::Globe);
    globe.globe.zoom = 0.0;
    assert!(globe.validate().unwrap_err().contains("zoom"));
    let mut globe = base_recipe(FigureRecipeKind::Globe);
    globe.globe.zoom = -1.0;
    assert!(globe.validate().unwrap_err().contains("zoom"));
}

#[test]
fn figure_recipe_range_source_semantics() {
    for (mode, source, valid) in [
        (FigureRangeMode::Auto, FigureRangeSource::Recomputed, true),
        (
            FigureRangeMode::Quartile,
            FigureRangeSource::Recomputed,
            true,
        ),
        (FigureRangeMode::Custom, FigureRangeSource::Frozen, true),
        (
            FigureRangeMode::Custom,
            FigureRangeSource::Recomputed,
            false,
        ),
        (FigureRangeMode::Auto, FigureRangeSource::Frozen, false),
        (FigureRangeMode::Quartile, FigureRangeSource::Frozen, false),
    ] {
        let mut recipe = base_recipe(FigureRecipeKind::Scalar2d);
        recipe.scalar_2d.range.range_mode = mode;
        recipe.scalar_2d.range.range_source = source;
        assert_eq!(recipe.validate().is_ok(), valid, "{mode:?}/{source:?}");
    }

    let mut custom = base_recipe(FigureRecipeKind::Scalar2d);
    custom.scalar_2d.range.range_mode = FigureRangeMode::Custom;
    custom.scalar_2d.range.range_source = FigureRangeSource::Frozen;
    custom.scalar_2d.range.range_min = 2.5;
    custom.scalar_2d.range.range_max = 7.5;
    let dipl = custom.to_dipl().unwrap();
    assert!(FigureRecipe::parse_str(&dipl).unwrap().validate().is_ok());
    let invalid = dipl.replace("range_source = \"frozen\"", "range_source = \"recomputed\"");
    assert_ne!(invalid, dipl);
    assert!(FigureRecipe::parse_str(&invalid).is_err());

    let workspace = TempWorkspace::new("recipe-range-semantics").unwrap();
    let data = workspace.path().join("data.h5");
    write_hdf5(
        &data,
        "temperature",
        &[6, 8],
        &(0..48).map(|index| index as f64 * 0.5).collect::<Vec<_>>(),
    );
    let mut frozen = base_recipe(FigureRecipeKind::Scalar2d);
    frozen.inputs.get_mut("main").unwrap().path = "data.h5".to_owned();
    frozen.inputs.get_mut("main").unwrap().dataset = "/temperature".to_owned();
    frozen.scalar_2d.pinned = vec![0, 0];
    frozen.scalar_2d.range.range_mode = FigureRangeMode::Custom;
    frozen.scalar_2d.range.range_source = FigureRangeSource::Frozen;
    frozen.scalar_2d.range.range_min = 2.5;
    frozen.scalar_2d.range.range_max = 17.5;
    let plan = frozen.build_plan(workspace.path(), &|| false).unwrap();
    let FigureConsumerRequest::Scalar2d(request) = plan.request else {
        panic!("expected a scalar 2D request");
    };
    assert_eq!(
        request.presentation.color_mode,
        ColorRangeMode::Custom {
            min: 2.5,
            max: 17.5,
        }
    );

    let mut automatic = frozen.clone();
    automatic.scalar_2d.range.range_mode = FigureRangeMode::Auto;
    automatic.scalar_2d.range.range_source = FigureRangeSource::Recomputed;
    let plan = automatic.build_plan(workspace.path(), &|| false).unwrap();
    let FigureConsumerRequest::Scalar2d(request) = plan.request else {
        panic!("expected a scalar 2D request");
    };
    assert_eq!(request.presentation.color_mode, ColorRangeMode::Auto);
}

#[test]
fn figure_recipe_checked_in_examples_parse_and_plan() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for (name, kind, files) in [
        ("scalar_2d_tmmn.dip", FigureRecipeKind::Scalar2d, 1),
        ("rgb_value_demo.dip", FigureRecipeKind::Rgb, 1),
        (
            "value_comparison_demo.dip",
            FigureRecipeKind::ValueComparison,
            2,
        ),
        ("profile_1d_tmmn.dip", FigureRecipeKind::Profile1d, 1),
        ("spatial_3d_tmmn.dip", FigureRecipeKind::Spatial3d, 1),
        ("world_map_tmmn.dip", FigureRecipeKind::WorldMap, 1),
        ("globe_tmmn.dip", FigureRecipeKind::Globe, 1),
    ] {
        let path = root.join("examples/recipes").join(name);
        let recipe = FigureRecipe::parse_file(&path).unwrap();
        assert_eq!(recipe.kind, kind, "{name}");
        let plan = recipe
            .build_plan(path.parent().unwrap(), &|| false)
            .unwrap();
        assert_eq!(plan.files.len(), files, "{name}");
        assert_eq!(plan.canvas.width, 1200, "{name}");
        assert_eq!(plan.canvas.height, 800, "{name}");
    }
}

#[test]
fn figure_recipe_relocated_relative_inputs_resolve() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let workspace = TempWorkspace::new("recipe-relocated").unwrap();
    for relative in [
        "examples/recipes/scalar_2d_tmmn.dip",
        "examples/recipes/rgb_value_demo.dip",
        "examples/recipes/value_comparison_demo.dip",
        "examples/recipes/profile_1d_tmmn.dip",
        "examples/recipes/spatial_3d_tmmn.dip",
        "examples/recipes/world_map_tmmn.dip",
        "examples/recipes/globe_tmmn.dip",
        "examples/climate/tmmn_2025.nc",
        "examples/plugins/value_comparison/value_demo_a.hdf5",
        "examples/plugins/value_comparison/value_demo_b.hdf5",
    ] {
        let destination = workspace.path().join(relative);
        std::fs::create_dir_all(destination.parent().unwrap()).unwrap();
        std::fs::copy(root.join(relative), &destination).unwrap();
    }
    let recipe_dir = workspace.path().join("examples/recipes");
    for name in [
        "scalar_2d_tmmn.dip",
        "rgb_value_demo.dip",
        "value_comparison_demo.dip",
        "profile_1d_tmmn.dip",
        "spatial_3d_tmmn.dip",
        "world_map_tmmn.dip",
        "globe_tmmn.dip",
    ] {
        let recipe = FigureRecipe::parse_file(&recipe_dir.join(name)).unwrap();
        for input in recipe.inputs.values() {
            assert!(!Path::new(&input.path).is_absolute(), "{name}");
        }
        let plan = recipe.build_plan(&recipe_dir, &|| false).unwrap();
        assert!(!plan.files.is_empty(), "{name}");
    }
}

#[test]
fn figure_recipe_scalar_gui_snapshot_roundtrips_to_equivalent_plan() {
    let workspace = TempWorkspace::new("recipe-scalar-snapshot").unwrap();
    let data = workspace.path().join("data.h5");
    write_hdf5(
        &data,
        "temperature",
        &[6, 8],
        &(0..48)
            .map(|index| 250.0 + index as f64 * 0.5)
            .collect::<Vec<_>>(),
    );
    let recipe_dir = workspace.path().join("recipes");
    std::fs::create_dir_all(&recipe_dir).unwrap();
    let selection = Selection {
        file: 0,
        path: "/temperature".to_owned(),
    };
    let mut app = test_app(
        vec![File::open(&data).unwrap()],
        std::slice::from_ref(&data),
        Some(selection.clone()),
        Settings::for_screenshot("").unwrap(),
        ViewMode::Slice2d,
    );
    app.refresh_selected_view();
    assert_eq!(app.pane.selection_key.as_ref(), Some(&selection));

    let recipe = FigureRecipe::from_app(&app, &recipe_dir, "scalar").unwrap();
    assert_eq!(recipe.kind, FigureRecipeKind::Scalar2d);
    assert_eq!(recipe.inputs["main"].path, "../data.h5");
    assert_eq!(recipe.inputs["main"].dataset, "/temperature");
    assert_plan_roundtrip(&recipe, &recipe_dir);
}

#[test]
fn figure_recipe_rgb_gui_snapshot_roundtrips_to_equivalent_plan() {
    let workspace = TempWorkspace::new("recipe-rgb-snapshot").unwrap();
    let data = workspace.path().join("rgb.h5");
    write_hdf5(&data, "cube", &[3, 6, 8], &vec![0.5; 3 * 6 * 8]);
    let recipe_dir = workspace.path().join("recipes");
    std::fs::create_dir_all(&recipe_dir).unwrap();
    let settings = Settings::for_screenshot("").unwrap();
    let mut file = File::open(&data).unwrap();
    let derived = file
        .add_derived_view(h5jive_data::DerivedRecipe::rgb("/cube", [0, 1, 2]))
        .unwrap();
    let selection = Selection {
        file: 0,
        path: derived.clone(),
    };
    let mut app = test_app(
        vec![file],
        std::slice::from_ref(&data),
        Some(selection.clone()),
        settings,
        ViewMode::Slice2d,
    );
    app.refresh_selected_view();
    assert_eq!(app.pane.selection_key.as_ref(), Some(&selection));
    assert!(app.selected_rgb_composite());

    let display = app.settings.rgb.rgb_display();
    let request = RgbRequest {
        selection: selection.clone(),
        version: app.dataset_version(0),
        bounds: [0, 6, 0, 8],
        grid: [3, 4],
        max_cells: 12,
        display,
        stretch_sample_budget: app.settings.rgb.stretch_sample_values,
    };
    let samples = RgbSamples {
        bounds: [0, 6, 0, 8],
        grid: [3, 4],
        values: vec![[0.5; 3]; 12],
        missing: vec![false; 12],
    };
    app.pane
        .rgb
        .set_prepared_figure_for_test(&request, samples, vec![128; 12 * 4], [0.0; 4]);
    assert!(app.figure_recipe_export_available());

    let recipe = FigureRecipe::from_app(&app, &recipe_dir, "rgb").unwrap();
    assert_eq!(recipe.kind, FigureRecipeKind::Rgb);
    assert_eq!(recipe.inputs["main"].dataset, derived);
    assert_eq!(recipe.rgb.grid, vec![3, 4]);
    assert_plan_roundtrip(&recipe, &recipe_dir);
    let plan = recipe.build_plan(&recipe_dir, &|| false).unwrap();
    assert_eq!(plan.files.len(), 1);
    assert!(plan.files[0].derived_recipe(&derived).is_some());
}

#[test]
fn figure_recipe_value_comparison_snapshot_roundtrips_to_equivalent_plan() {
    let workspace = TempWorkspace::new("recipe-comparison-snapshot").unwrap();
    let left_path = workspace.path().join("left.h5");
    let right_path = workspace.path().join("right.h5");
    write_hdf5(
        &left_path,
        "plane",
        &[6, 8],
        &(0..48).map(|index| index as f64).collect::<Vec<_>>(),
    );
    write_hdf5(
        &right_path,
        "plane",
        &[6, 8],
        &(0..48).map(|index| index as f64 * 0.5).collect::<Vec<_>>(),
    );
    let recipe_dir = workspace.path().join("recipes");
    std::fs::create_dir_all(&recipe_dir).unwrap();
    let settings = Settings::for_screenshot("").unwrap();
    let paths = vec![left_path.clone(), right_path.clone()];
    let mut app = test_app(
        vec![
            File::open(&left_path).unwrap(),
            File::open(&right_path).unwrap(),
        ],
        &paths,
        None,
        settings,
        ViewMode::Slice2d,
    );
    app.workspace.workspace_mode = WorkspaceMode::PluginLab;
    let left = DatasetChoice {
        file: 0,
        path: "/plane".to_owned(),
        shape: vec![6, 8],
    };
    let right = DatasetChoice {
        file: 1,
        path: "/plane".to_owned(),
        shape: vec![6, 8],
    };
    app.workspace
        .plugins
        .set_value_comparison_preview_for_test(&paths, &app.settings, left, right, [6, 8])
        .unwrap();
    assert!(app.figure_recipe_export_available());

    let recipe = FigureRecipe::from_app(&app, &recipe_dir, "comparison").unwrap();
    assert_eq!(recipe.kind, FigureRecipeKind::ValueComparison);
    assert_eq!(recipe.inputs["left"].path, "../left.h5");
    assert_eq!(recipe.inputs["right"].path, "../right.h5");
    assert_eq!(recipe.value_comparison.grid, vec![6, 8]);
    assert_plan_roundtrip(&recipe, &recipe_dir);
    let plan = recipe.build_plan(&recipe_dir, &|| false).unwrap();
    assert_eq!(plan.files.len(), 2);
}

#[test]
fn figure_recipe_profile_gui_snapshot_roundtrips_to_equivalent_plan() {
    let workspace = TempWorkspace::new("recipe-profile-snapshot").unwrap();
    let data = workspace.path().join("data.h5");
    write_hdf5(
        &data,
        "temperature",
        &[4, 8],
        &(0..32)
            .map(|index| 250.0 + index as f64 * 0.25)
            .collect::<Vec<_>>(),
    );
    let recipe_dir = workspace.path().join("recipes");
    std::fs::create_dir_all(&recipe_dir).unwrap();
    let selection = Selection {
        file: 0,
        path: "/temperature".to_owned(),
    };
    let settings = Settings::for_screenshot("").unwrap();
    let mut app = test_app(
        vec![File::open(&data).unwrap()],
        std::slice::from_ref(&data),
        Some(selection.clone()),
        settings,
        ViewMode::Profiles1d,
    );
    app.refresh_selected_view();
    assert_eq!(app.pane.selection_key.as_ref(), Some(&selection));

    let shape = vec![4, 8];
    let slice = ProfileSlice {
        x_axis: 1,
        y_axis: Some(0),
        pinned: vec![0, 0],
        y_indexes: "0, 2".to_owned(),
    };
    app.pane.profile.draft_slice = Some(slice.clone());
    app.pane.profile.applied_slice = Some(slice.clone());
    app.pane.profile.log_scale = true;
    app.pane.profile.resolution = ResolutionState::new(ResolutionMode::Fixed, 75);
    app.pane.profile.navigation.viewport = ProfileViewport {
        x: [0.0, 1.0],
        y: [0.2, 0.8],
    };
    app.pane.value_visibility.encoding = ValueEncoding::Stored;

    let resolution = ProfileResolution::for_view(
        ResolutionMode::Fixed,
        shape[slice.x_axis],
        75,
        app.settings.profile_max_bins,
        PROFILE_MAX_BINS_LIMIT,
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.pane.profile.full_cache.is_none() || app.pane.profile.job.is_busy() {
        app.poll_profile(&selection, &shape, &slice, resolution);
        assert!(Instant::now() < deadline, "profile worker timed out");
        std::thread::sleep(Duration::from_millis(1));
    }
    app.poll_profile(&selection, &shape, &slice, resolution);
    assert!(app.figure_recipe_export_available());

    let recipe = FigureRecipe::from_app(&app, &recipe_dir, "profile").unwrap();
    assert_eq!(recipe.kind, FigureRecipeKind::Profile1d);
    assert_eq!(recipe.inputs["main"].path, "../data.h5");
    assert_eq!(recipe.profile_1d.x_axis, 1);
    assert_eq!(recipe.profile_1d.y_axis, Some(0));
    assert_eq!(recipe.profile_1d.y_indexes, "0, 2");
    assert_eq!(recipe.profile_1d.encoding, FigureEncoding::Stored);
    assert_eq!(recipe.profile_1d.resolution_mode, ResolutionMode::Fixed);
    assert_eq!(recipe.profile_1d.fixed_resolution, 75);
    assert!(recipe.profile_1d.logarithmic);
    assert_eq!(recipe.profile_1d.viewport.y, [0.2, 0.8]);
    assert_eq!(recipe.composition.title, "Plot | H5Jive");
    assert_plan_roundtrip(&recipe, &recipe_dir);
}

#[test]
fn figure_recipe_profile_plan_validates_projected_axes_and_viewport() {
    let workspace = TempWorkspace::new("recipe-profile-plan").unwrap();
    let data = workspace.path().join("data.h5");
    write_hdf5(&data, "temperature", &[4, 8], &vec![280.0; 32]);
    let mut recipe = base_recipe(FigureRecipeKind::Profile1d);
    recipe.inputs.get_mut("main").unwrap().path = "data.h5".to_owned();
    recipe.inputs.get_mut("main").unwrap().dataset = "/temperature".to_owned();
    recipe.profile_1d.x_axis = 1;
    recipe.profile_1d.y_axis = Some(0);
    recipe.profile_1d.pinned = vec![0, 0];
    recipe.profile_1d.y_indexes = "0, 3".to_owned();
    recipe.profile_1d.viewport = ProfileViewportSpec {
        x: [0.25, 0.75],
        y: [0.2, 0.8],
        x_inverted: true,
        invert_value_axis: true,
    };
    let plan = recipe.build_plan(workspace.path(), &|| false).unwrap();
    let FigureConsumerRequest::Profile1d(request) = plan.request else {
        panic!("expected a profile 1D request");
    };
    assert_eq!(request.slice.x_axis, 1);
    assert_eq!(request.slice.y_axis, Some(0));
    assert_eq!(request.slice.y_indexes, "0, 3");
    assert_eq!(request.slice.pinned, vec![0, 0]);
    assert_eq!(
        request.viewport,
        ProfileViewport {
            x: [0.25, 0.75],
            y: [0.2, 0.8]
        }
    );
    assert!(request.x_inverted);
    assert!(request.invert_value_axis);

    let mut invalid = recipe.clone();
    invalid.profile_1d.y_indexes = "4".to_owned();
    assert!(invalid
        .build_plan(workspace.path(), &|| false)
        .err()
        .unwrap()
        .contains("y_indexes"));

    let mut invalid = recipe;
    invalid.profile_1d.pinned = vec![0];
    assert!(invalid
        .build_plan(workspace.path(), &|| false)
        .err()
        .unwrap()
        .contains("pinned"));
}

#[test]
fn figure_recipe_spatial_plan_builds_crop_pin_and_camera() {
    let workspace = TempWorkspace::new("recipe-spatial-plan").unwrap();
    let data = workspace.path().join("data.h5");
    write_hdf5(
        &data,
        "temperature",
        &[2, 3, 4, 5],
        &(0..120)
            .map(|index| 250.0 + index as f64 * 0.25)
            .collect::<Vec<_>>(),
    );
    let mut recipe = base_recipe(FigureRecipeKind::Spatial3d);
    recipe.inputs.get_mut("main").unwrap().path = "data.h5".to_owned();
    recipe.inputs.get_mut("main").unwrap().dataset = "/temperature".to_owned();
    recipe.spatial_3d = Spatial3dRecipeSpec {
        x_axis: 2,
        y_axis: None,
        z_axis: None,
        hidden_axis: Some(0),
        pinned: 1,
        crop_start: vec![0, 0, 1, 1],
        crop_end: vec![1, 2, 3, 4],
        encoding: FigureEncoding::Stored,
        resolution_mode: ResolutionMode::Fixed,
        fixed_resolution: 50,
        opacity: 0.35,
        projection: Some(VolumeProjection::Yz),
        yaw: 12.0,
        pitch: -15.0,
        roll: 30.0,
        zoom: 1.5,
        pan: [0.1, -0.2],
        range: FigureRangeSpec {
            range_mode: FigureRangeMode::Custom,
            range_source: FigureRangeSource::Frozen,
            range_min: 250.0,
            range_max: 280.0,
            quartile_range: FigureQuartileRange::P2P98,
            logarithmic: true,
        },
        visibility: FigureVisibilitySpec {
            zero: false,
            fill: false,
            ..FigureVisibilitySpec::default()
        },
    };
    let plan = recipe.build_plan(workspace.path(), &|| false).unwrap();
    let settings = &plan.settings;
    let FigureConsumerRequest::Spatial3d(request) = plan.request else {
        panic!("expected a 3D request");
    };
    assert_eq!(request.slice.axes, [Some(2), Some(1), Some(3)]);
    assert_eq!(request.slice.hidden, Some(0));
    assert_eq!(request.slice.pinned, 1);
    assert_eq!(request.slice.ranges, vec![[0, 1], [0, 2], [1, 3], [1, 4]]);
    assert_eq!(request.encoding, ValueEncoding::Stored);
    let native_total = 3 * 3 * 4;
    assert_eq!(
        request.resolution,
        volume_view_resolution(
            ResolutionMode::Fixed,
            native_total,
            50,
            settings.volume_preview_max_voxels,
            settings.volume_preview_max_voxels_limit,
        )
    );
    assert!((request.opacity - 0.35).abs() < 1e-6);
    assert_eq!(
        request.rotation,
        VolumeRotation::from_euler(
            12.0_f32.to_radians(),
            (-15.0_f32).to_radians(),
            30.0_f32.to_radians(),
        )
    );
    assert_eq!(request.axis_corner, VolumeProjection::Yz.axis_corner());
    assert_eq!(request.zoom, 1.5);
    assert_eq!(request.pan, [0.1, -0.2]);
    assert_eq!(
        request.color_mode,
        ColorRangeMode::Custom {
            min: 250.0,
            max: 280.0,
        }
    );
    assert!(request.logarithmic);
    assert!(!request.visibility.zero);
    assert!(!request.visibility.fill);
    assert_eq!(request.visibility.encoding, ValueEncoding::Stored);
    assert_plan_roundtrip(&recipe, workspace.path());

    let mut automatic = recipe.clone();
    automatic.spatial_3d.pinned = -1;
    let plan = automatic.build_plan(workspace.path(), &|| false).unwrap();
    let FigureConsumerRequest::Spatial3d(request) = plan.request else {
        panic!("expected a 3D request");
    };
    assert_eq!(request.slice.pinned, plan.settings.pinned_default.index(2));

    let mut invalid = recipe.clone();
    invalid.spatial_3d.hidden_axis = None;
    assert!(invalid
        .build_plan(workspace.path(), &|| false)
        .err()
        .unwrap()
        .contains("hidden_axis"));

    let mut invalid = recipe.clone();
    invalid.spatial_3d.crop_end = vec![1, 2, 3, 5];
    assert!(invalid
        .build_plan(workspace.path(), &|| false)
        .err()
        .unwrap()
        .contains("crop"));

    let mut invalid = recipe.clone();
    invalid.spatial_3d.pinned = 2;
    assert!(invalid
        .build_plan(workspace.path(), &|| false)
        .err()
        .unwrap()
        .contains("pinned"));

    let mut invalid = recipe.clone();
    invalid.spatial_3d.zoom = f64::from(Settings::for_recipe().unwrap().volume_max_zoom) + 1.0;
    assert!(invalid
        .build_plan(workspace.path(), &|| false)
        .err()
        .unwrap()
        .contains("max_zoom"));

    let rgb_data = workspace.path().join("rgb.h5");
    write_hdf5(&rgb_data, "cube", &[3, 2, 2], &vec![0.5; 12]);
    let mut rgb_file = File::open(&rgb_data).unwrap();
    let derived = rgb_file
        .add_derived_view(h5jive_data::DerivedRecipe::rgb("/cube", [0, 1, 2]))
        .unwrap();
    let mut rgb_recipe = base_recipe(FigureRecipeKind::Spatial3d);
    rgb_recipe.inputs.get_mut("main").unwrap().path = "rgb.h5".to_owned();
    rgb_recipe.inputs.get_mut("main").unwrap().dataset = derived;
    rgb_recipe.spatial_3d.x_axis = 1;
    rgb_recipe.spatial_3d.hidden_axis = Some(0);
    assert!(rgb_recipe
        .build_plan(workspace.path(), &|| false)
        .err()
        .unwrap()
        .contains("RGB composites"));
}

#[test]
fn figure_recipe_spatial_gui_snapshot_roundtrips_to_equivalent_plan() {
    let workspace = TempWorkspace::new("recipe-spatial-snapshot").unwrap();
    let data = workspace.path().join("data.h5");
    write_hdf5(
        &data,
        "temperature",
        &[2, 3, 4, 5],
        &(0..120)
            .map(|index| 250.0 + index as f64 * 0.25)
            .collect::<Vec<_>>(),
    );
    let recipe_dir = workspace.path().join("recipes");
    std::fs::create_dir_all(&recipe_dir).unwrap();
    let selection = Selection {
        file: 0,
        path: "/temperature".to_owned(),
    };
    let settings = Settings::for_screenshot("").unwrap();
    let mut app = test_app(
        vec![File::open(&data).unwrap()],
        std::slice::from_ref(&data),
        Some(selection.clone()),
        settings,
        ViewMode::Spatial3d,
    );
    app.refresh_selected_view();
    assert_eq!(app.pane.selection_key.as_ref(), Some(&selection));

    let shape = [2, 3, 4, 5];
    let slice = VolumeSlice {
        axes: [Some(2), Some(1), Some(3)],
        hidden: Some(0),
        pinned: 1,
        ranges: vec![[1, 1], [0, 2], [1, 3], [0, 4]],
    };
    app.pane.volume.draft_slice = Some(slice.clone());
    app.pane.volume.applied_slice = Some(slice.clone());
    app.pane.volume.resolution = ResolutionState::new(ResolutionMode::Fixed, 75);
    app.pane.volume.opacity = 0.35;
    app.pane.volume.log_scale = true;
    app.pane.volume.projection = Some(VolumeProjection::Yz);
    app.pane.volume.rotation = VolumeRotation::from_euler(0.7, 0.4, 0.2);
    app.pane.volume.zoom = 1.5;
    app.pane.volume.pan = [30.0, -15.0];
    app.pane.figure_rect = [10.0, 20.0, 400.0, 300.0];
    app.pane.value_visibility.encoding = ValueEncoding::Stored;
    app.pane.volume.visibility = ValueVisibility {
        encoding: ValueEncoding::Stored,
        zero: false,
        ..ValueVisibility::default()
    };
    let data_view =
        crate::core::load_volume_data(&app.session.files[0], "/temperature", &shape, &slice, 64)
            .unwrap();
    app.pane.volume.cache = Some((
        VolumeKey {
            version: app.dataset_version(0),
            file: 0,
            path: "/temperature".to_owned(),
            slice: slice.clone(),
            resolution: VolumeResolution::adaptive(64),
            rgb: None,
        },
        Ok(Arc::new(data_view)),
    ));
    assert!(app.figure_recipe_export_available());

    let recipe = FigureRecipe::from_app(&app, &recipe_dir, "spatial").unwrap();
    assert_eq!(recipe.kind, FigureRecipeKind::Spatial3d);
    assert_eq!(recipe.inputs["main"].path, "../data.h5");
    assert_eq!(recipe.spatial_3d.x_axis, 2);
    assert_eq!(recipe.spatial_3d.y_axis, Some(1));
    assert_eq!(recipe.spatial_3d.z_axis, Some(3));
    assert_eq!(recipe.spatial_3d.hidden_axis, Some(0));
    assert_eq!(recipe.spatial_3d.pinned, 1);
    assert_eq!(recipe.spatial_3d.crop_start, [1, 0, 1, 0]);
    assert_eq!(recipe.spatial_3d.crop_end, [1, 2, 3, 4]);
    assert_eq!(recipe.spatial_3d.encoding, FigureEncoding::Stored);
    assert_eq!(recipe.spatial_3d.resolution_mode, ResolutionMode::Fixed);
    assert_eq!(recipe.spatial_3d.fixed_resolution, 75);
    assert!((recipe.spatial_3d.opacity - 0.35).abs() < 1e-6);
    assert_eq!(recipe.spatial_3d.projection, Some(VolumeProjection::Yz));
    assert!((recipe.spatial_3d.yaw - f64::from(0.7_f32.to_degrees())).abs() < 1e-4);
    assert!((recipe.spatial_3d.pitch - f64::from(0.4_f32.to_degrees())).abs() < 1e-4);
    assert!((recipe.spatial_3d.roll - f64::from(0.2_f32.to_degrees())).abs() < 1e-4);
    assert!((recipe.spatial_3d.zoom - 1.5).abs() < 1e-6);
    assert!((recipe.spatial_3d.pan[0] - 0.1).abs() < 1e-6);
    assert!((recipe.spatial_3d.pan[1] + 0.05).abs() < 1e-6);
    assert!(recipe.spatial_3d.range.logarithmic);
    assert!(!recipe.spatial_3d.visibility.zero);
    assert_eq!(recipe.composition.title, "3D projection | H5Jive");
    assert_plan_roundtrip(&recipe, &recipe_dir);
}

#[test]
fn figure_recipe_world_map_plan_builds_view_and_options() {
    let workspace = TempWorkspace::new("recipe-world-map-plan").unwrap();
    let data = workspace.path().join("data.h5");
    write_georeferenced_hdf5(
        &data,
        "temperature",
        &[2, 3, 4],
        &(0..24)
            .map(|index| 250.0 + index as f64)
            .collect::<Vec<_>>(),
    );
    let mut recipe = base_recipe(FigureRecipeKind::WorldMap);
    recipe.inputs.get_mut("main").unwrap().path = "data.h5".to_owned();
    recipe.inputs.get_mut("main").unwrap().dataset = "/temperature".to_owned();
    recipe.world_map = WorldMapRecipeSpec {
        geo: GeoRecipeSpec {
            time: 1,
            pinned: -1,
            encoding: FigureEncoding::Stored,
            resolution_mode: ResolutionMode::Fixed,
            fixed_resolution: 60,
            pixel_style: FigurePixelStyle::Outline,
            scan_filter: ScanFilter::Forward,
            opacity: 0.45,
            show_pics: false,
            grid_labels: false,
            auto_fit: false,
            zoom: 2.5,
            range: FigureRangeSpec {
                range_mode: FigureRangeMode::Custom,
                range_source: FigureRangeSource::Frozen,
                range_min: 250.0,
                range_max: 270.0,
                quartile_range: FigureQuartileRange::Q1Q3,
                logarithmic: true,
            },
            visibility: FigureVisibilitySpec {
                zero: false,
                fill: false,
                ..FigureVisibilitySpec::default()
            },
        },
        center_longitude: 12.5,
        center_latitude: 45.0,
    };
    let plan = recipe.build_plan(workspace.path(), &|| false).unwrap();
    let map_max_zoom = plan.settings.map_max_zoom;
    let FigureConsumerRequest::WorldMap(request) = plan.request else {
        panic!("expected a world map request");
    };
    assert_eq!(request.shape, vec![2, 3, 4]);
    assert_eq!(request.time, Some(1));
    assert_eq!(request.pinned, 0);
    assert_eq!(request.pixel_style, FigurePixelStyle::Outline.live_index());
    assert_eq!(request.scan_filter, ScanFilter::Forward);
    assert!((request.opacity - 0.45).abs() < 1e-6);
    assert!(!request.show_pics);
    assert!(!request.grid_labels);
    assert_eq!(request.encoding, ValueEncoding::Stored);
    assert_eq!(
        request.color_mode,
        ColorRangeMode::Custom {
            min: 250.0,
            max: 270.0,
        }
    );
    assert!(request.logarithmic);
    assert!(!request.visibility.zero);
    assert!(!request.visibility.fill);
    assert_eq!(
        request.view,
        GeoFigureView::Map {
            auto_fit: false,
            center: [12.5, 45.0],
            zoom: 2.5,
            max_zoom: map_max_zoom,
        }
    );
    assert!(request.max_points > 0 && request.max_points <= 12);
    assert_plan_roundtrip(&recipe, workspace.path());

    let mut automatic = recipe.clone();
    automatic.world_map.auto_fit = true;
    automatic.world_map.time = -1;
    automatic.world_map.pinned = -1;
    let plan = automatic.build_plan(workspace.path(), &|| false).unwrap();
    let FigureConsumerRequest::WorldMap(request) = plan.request else {
        panic!("expected a world map request");
    };
    assert_eq!(request.time, None);
    assert!(request.max_points > 12);
    assert!(matches!(
        request.view,
        GeoFigureView::Map { auto_fit: true, .. }
    ));

    let mut invalid = recipe.clone();
    invalid.world_map.zoom = f64::from(map_max_zoom) + 1.0;
    assert!(invalid
        .build_plan(workspace.path(), &|| false)
        .err()
        .unwrap()
        .contains("max_zoom"));

    let mut invalid = recipe.clone();
    invalid.world_map.time = 2;
    assert!(invalid
        .build_plan(workspace.path(), &|| false)
        .err()
        .unwrap()
        .contains("leading dimension"));

    let mut invalid = recipe.clone();
    invalid.world_map.pinned = 0;
    assert!(invalid
        .build_plan(workspace.path(), &|| false)
        .err()
        .unwrap()
        .contains("trailing spectral dimension"));

    let plain = workspace.path().join("plain.h5");
    write_hdf5(&plain, "temperature", &[2, 3], &vec![1.0; 6]);
    let mut invalid = base_recipe(FigureRecipeKind::WorldMap);
    invalid.inputs.get_mut("main").unwrap().path = "plain.h5".to_owned();
    invalid.inputs.get_mut("main").unwrap().dataset = "/temperature".to_owned();
    assert!(invalid
        .build_plan(workspace.path(), &|| false)
        .err()
        .unwrap()
        .contains("geographic latitude and longitude"));

    let flat = workspace.path().join("flat.h5");
    write_hdf5(&flat, "temperature", &[4], &[1.0, 2.0, 3.0, 4.0]);
    invalid.inputs.get_mut("main").unwrap().path = "flat.h5".to_owned();
    assert!(invalid
        .build_plan(workspace.path(), &|| false)
        .err()
        .unwrap()
        .contains("two to four dimensions"));

    let rgb_data = workspace.path().join("rgb.h5");
    write_georeferenced_hdf5(&rgb_data, "cube", &[3, 3, 4], &vec![0.5; 36]);
    let mut rgb_file = File::open(&rgb_data).unwrap();
    let derived = rgb_file
        .add_derived_view(h5jive_data::DerivedRecipe::rgb("/cube", [0, 1, 2]))
        .unwrap();
    let mut rgb_recipe = base_recipe(FigureRecipeKind::WorldMap);
    rgb_recipe.inputs.get_mut("main").unwrap().path = "rgb.h5".to_owned();
    rgb_recipe.inputs.get_mut("main").unwrap().dataset = derived;
    rgb_recipe.world_map.time = 0;
    assert!(rgb_recipe
        .build_plan(workspace.path(), &|| false)
        .err()
        .unwrap()
        .contains("RGB composites"));
    rgb_recipe.world_map.time = -1;
    rgb_recipe.world_map.pinned = 0;
    assert!(rgb_recipe
        .build_plan(workspace.path(), &|| false)
        .err()
        .unwrap()
        .contains("RGB composites"));
    rgb_recipe.world_map.pinned = -1;
    let plan = rgb_recipe.build_plan(workspace.path(), &|| false).unwrap();
    let FigureConsumerRequest::WorldMap(request) = plan.request else {
        panic!("expected an RGB world map request");
    };
    assert!(request.rgb);
    assert_eq!(request.shape, vec![3, 4]);
    assert_eq!(request.time, None);
    assert_eq!(request.pinned, 0);
    assert_eq!(request.encoding, ValueEncoding::Physical);
}

#[test]
fn figure_recipe_globe_plan_builds_camera_and_options() {
    let workspace = TempWorkspace::new("recipe-globe-plan").unwrap();
    let data = workspace.path().join("data.h5");
    write_georeferenced_hdf5(
        &data,
        "temperature",
        &[2, 3, 4, 2],
        &(0..48)
            .map(|index| 250.0 + index as f64)
            .collect::<Vec<_>>(),
    );
    let mut recipe = base_recipe(FigureRecipeKind::Globe);
    recipe.inputs.get_mut("main").unwrap().path = "data.h5".to_owned();
    recipe.inputs.get_mut("main").unwrap().dataset = "/temperature".to_owned();
    recipe.globe = GlobeRecipeSpec {
        geo: GeoRecipeSpec {
            time: 1,
            pinned: 1,
            encoding: FigureEncoding::Stored,
            resolution_mode: ResolutionMode::Fixed,
            fixed_resolution: 50,
            pixel_style: FigurePixelStyle::Points,
            scan_filter: ScanFilter::Backward,
            opacity: 0.6,
            show_pics: false,
            grid_labels: false,
            auto_fit: false,
            zoom: 1.8,
            range: FigureRangeSpec {
                range_mode: FigureRangeMode::Custom,
                range_source: FigureRangeSource::Frozen,
                range_min: 250.0,
                range_max: 270.0,
                quartile_range: FigureQuartileRange::P2P98,
                logarithmic: true,
            },
            visibility: FigureVisibilitySpec {
                zero: false,
                fill: false,
                ..FigureVisibilitySpec::default()
            },
        },
        yaw: 30.0,
        pitch: 20.0,
    };
    let plan = recipe.build_plan(workspace.path(), &|| false).unwrap();
    let globe_zoom_min = plan.settings.globe_zoom_min;
    let globe_zoom_max = plan.settings.globe_zoom_max;
    let FigureConsumerRequest::Globe(request) = plan.request else {
        panic!("expected a globe request");
    };
    assert_eq!(request.shape, vec![2, 3, 4, 2]);
    assert_eq!(request.time, Some(1));
    assert_eq!(request.pinned, 1);
    assert_eq!(request.pixel_style, FigurePixelStyle::Points.live_index());
    assert_eq!(request.scan_filter, ScanFilter::Backward);
    assert!((request.opacity - 0.6).abs() < 1e-6);
    assert!(!request.show_pics);
    assert!(!request.grid_labels);
    assert_eq!(request.encoding, ValueEncoding::Stored);
    assert_eq!(
        request.color_mode,
        ColorRangeMode::Custom {
            min: 250.0,
            max: 270.0,
        }
    );
    assert!(request.logarithmic);
    assert!(!request.visibility.zero);
    assert!(!request.visibility.fill);
    assert_eq!(
        request.view,
        GeoFigureView::Globe {
            auto_fit: false,
            yaw: 30.0_f64.to_radians() as f32,
            pitch: 20.0_f64.to_radians() as f32,
            zoom: 1.8,
            zoom_min: globe_zoom_min,
            zoom_max: globe_zoom_max,
        }
    );
    assert!(request.max_points > 0 && request.max_points <= 12);
    assert_plan_roundtrip(&recipe, workspace.path());

    let mut automatic = recipe.clone();
    automatic.globe.auto_fit = true;
    automatic.globe.pinned = -1;
    let plan = automatic.build_plan(workspace.path(), &|| false).unwrap();
    let pinned_default = plan.settings.globe_pinned_default.index(2);
    let FigureConsumerRequest::Globe(request) = plan.request else {
        panic!("expected a globe request");
    };
    assert_eq!(request.pinned, pinned_default);
    assert!(matches!(
        request.view,
        GeoFigureView::Globe { auto_fit: true, .. }
    ));

    let mut invalid = recipe.clone();
    invalid.globe.zoom = f64::from(globe_zoom_max) + 1.0;
    assert!(invalid
        .build_plan(workspace.path(), &|| false)
        .err()
        .unwrap()
        .contains("runtime viewer.views.globe range"));
    let mut invalid = recipe.clone();
    invalid.globe.zoom = f64::from(globe_zoom_min) * 0.5;
    assert!(invalid
        .build_plan(workspace.path(), &|| false)
        .err()
        .unwrap()
        .contains("runtime viewer.views.globe range"));

    let mut invalid = recipe.clone();
    invalid.globe.pinned = 2;
    assert!(invalid
        .build_plan(workspace.path(), &|| false)
        .err()
        .unwrap()
        .contains("trailing dimension"));

    let mut invalid = recipe.clone();
    invalid.globe.time = 2;
    assert!(invalid
        .build_plan(workspace.path(), &|| false)
        .err()
        .unwrap()
        .contains("leading dimension"));
}

#[test]
fn figure_recipe_world_map_gui_snapshot_roundtrips_to_equivalent_plan() {
    let workspace = TempWorkspace::new("recipe-world-map-snapshot").unwrap();
    let data = workspace.path().join("data.h5");
    write_georeferenced_hdf5(
        &data,
        "temperature",
        &[2, 3, 4],
        &(0..24)
            .map(|index| 250.0 + index as f64)
            .collect::<Vec<_>>(),
    );
    let recipe_dir = workspace.path().join("recipes");
    std::fs::create_dir_all(&recipe_dir).unwrap();
    let selection = Selection {
        file: 0,
        path: "/temperature".to_owned(),
    };
    let mut app = test_app(
        vec![File::open(&data).unwrap()],
        std::slice::from_ref(&data),
        Some(selection.clone()),
        Settings::for_screenshot("").unwrap(),
        ViewMode::WorldMap,
    );
    app.refresh_selected_view();
    assert_eq!(app.pane.selection_key.as_ref(), Some(&selection));
    app.pane.geo.map_auto_fit_pending = true;
    assert!(!app.figure_recipe_export_available());
    let error = FigureRecipe::from_app(&app, &recipe_dir, "map").unwrap_err();
    assert!(error.contains("map is still loading or fitting"), "{error}");
    app.pane.geo.map_auto_fit_pending = false;
    app.pane.geo.map_controls.applied = GeoViewOptions {
        time: Some(1),
        pinned: 0,
        pixel_style: 1,
        scan_filter: ScanFilter::Forward,
        opacity: 0.55,
        show_pics: false,
    };
    app.pane.geo.map_viewport = MapViewport {
        center: [12.5, 45.0],
        zoom: 2.5,
    };
    app.pane.geo.resolution = ResolutionState::new(ResolutionMode::Fixed, 65);
    app.pane.geo.map_colorbar = ColorbarState::from_mode(ColorRangeMode::Custom {
        min: 250.0,
        max: 270.0,
    });
    app.pane.geo.map_log_scale = true;
    app.settings.map_grid_labels = false;
    app.pane.geo.visibility.zero = false;
    app.pane.value_visibility.encoding = ValueEncoding::Stored;
    assert!(app.figure_recipe_export_available());

    let recipe = FigureRecipe::from_app(&app, &recipe_dir, "map").unwrap();
    assert_eq!(recipe.kind, FigureRecipeKind::WorldMap);
    assert_eq!(recipe.inputs["main"].path, "../data.h5");
    assert_eq!(recipe.inputs["main"].dataset, "/temperature");
    assert_eq!(recipe.world_map.time, 1);
    assert_eq!(recipe.world_map.pinned, -1);
    assert_eq!(recipe.world_map.encoding, FigureEncoding::Stored);
    assert_eq!(recipe.world_map.resolution_mode, ResolutionMode::Fixed);
    assert_eq!(recipe.world_map.fixed_resolution, 65);
    assert_eq!(recipe.world_map.pixel_style, FigurePixelStyle::Outline);
    assert_eq!(recipe.world_map.scan_filter, ScanFilter::Forward);
    assert!((recipe.world_map.opacity - 0.55).abs() < 1e-6);
    assert!(!recipe.world_map.show_pics);
    assert!(!recipe.world_map.grid_labels);
    assert!(!recipe.world_map.auto_fit);
    assert!((recipe.world_map.center_longitude - 12.5).abs() < 1e-6);
    assert!((recipe.world_map.center_latitude - 45.0).abs() < 1e-6);
    assert!((recipe.world_map.zoom - 2.5).abs() < 1e-6);
    assert_eq!(recipe.world_map.range.range_mode, FigureRangeMode::Custom);
    assert_eq!(
        recipe.world_map.range.range_source,
        FigureRangeSource::Frozen
    );
    assert_eq!(recipe.world_map.range.range_min, 250.0);
    assert_eq!(recipe.world_map.range.range_max, 270.0);
    assert!(recipe.world_map.range.logarithmic);
    assert!(!recipe.world_map.visibility.zero);
    assert_eq!(recipe.composition.title, "World map | H5Jive");
    assert_plan_roundtrip(&recipe, &recipe_dir);
}

#[test]
fn figure_recipe_globe_gui_snapshot_roundtrips_to_equivalent_plan() {
    let workspace = TempWorkspace::new("recipe-globe-snapshot").unwrap();
    let data = workspace.path().join("data.h5");
    write_georeferenced_hdf5(
        &data,
        "temperature",
        &[2, 3, 4, 2],
        &(0..48)
            .map(|index| 250.0 + index as f64)
            .collect::<Vec<_>>(),
    );
    let recipe_dir = workspace.path().join("recipes");
    std::fs::create_dir_all(&recipe_dir).unwrap();
    let selection = Selection {
        file: 0,
        path: "/temperature".to_owned(),
    };
    let mut app = test_app(
        vec![File::open(&data).unwrap()],
        std::slice::from_ref(&data),
        Some(selection.clone()),
        Settings::for_screenshot("").unwrap(),
        ViewMode::Globe,
    );
    app.refresh_selected_view();
    assert_eq!(app.pane.selection_key.as_ref(), Some(&selection));
    app.pane.geo.globe_auto_center_pending = true;
    assert!(!app.figure_recipe_export_available());
    let error = FigureRecipe::from_app(&app, &recipe_dir, "globe").unwrap_err();
    assert!(
        error.contains("globe is still loading or centering"),
        "{error}"
    );
    app.pane.geo.globe_auto_center_pending = false;
    app.pane.geo.globe_controls.applied = GeoViewOptions {
        time: Some(1),
        pinned: 1,
        pixel_style: 0,
        scan_filter: ScanFilter::Backward,
        opacity: 0.7,
        show_pics: false,
    };
    app.pane.geo.globe_yaw = 0.5;
    app.pane.geo.globe_pitch = 0.25;
    app.pane.geo.globe_zoom = 1.75;
    app.pane.geo.globe_rotation = None;
    app.pane.geo.resolution = ResolutionState::new(ResolutionMode::Fixed, 55);
    app.pane.geo.globe_colorbar = ColorbarState::from_mode(ColorRangeMode::Custom {
        min: 260.0,
        max: 280.0,
    });
    app.pane.geo.globe_log_scale = true;
    app.settings.map_grid_labels = false;
    app.pane.geo.visibility.zero = false;
    app.pane.value_visibility.encoding = ValueEncoding::Stored;
    assert!(app.figure_recipe_export_available());

    let recipe = FigureRecipe::from_app(&app, &recipe_dir, "globe").unwrap();
    assert_eq!(recipe.kind, FigureRecipeKind::Globe);
    assert_eq!(recipe.inputs["main"].path, "../data.h5");
    assert_eq!(recipe.inputs["main"].dataset, "/temperature");
    assert_eq!(recipe.globe.time, 1);
    assert_eq!(recipe.globe.pinned, 1);
    assert_eq!(recipe.globe.encoding, FigureEncoding::Stored);
    assert_eq!(recipe.globe.resolution_mode, ResolutionMode::Fixed);
    assert_eq!(recipe.globe.fixed_resolution, 55);
    assert_eq!(recipe.globe.pixel_style, FigurePixelStyle::Points);
    assert_eq!(recipe.globe.scan_filter, ScanFilter::Backward);
    assert!((recipe.globe.opacity - 0.7).abs() < 1e-6);
    assert!(!recipe.globe.show_pics);
    assert!(!recipe.globe.grid_labels);
    assert!(!recipe.globe.auto_fit);
    assert!((recipe.globe.yaw - f64::from(0.5_f32.to_degrees())).abs() < 1e-4);
    assert!((recipe.globe.pitch - f64::from(0.25_f32.to_degrees())).abs() < 1e-4);
    assert!((recipe.globe.zoom - 1.75).abs() < 1e-6);
    assert_eq!(recipe.globe.range.range_mode, FigureRangeMode::Custom);
    assert_eq!(recipe.globe.range.range_source, FigureRangeSource::Frozen);
    assert_eq!(recipe.globe.range.range_min, 260.0);
    assert_eq!(recipe.globe.range.range_max, 280.0);
    assert!(recipe.globe.range.logarithmic);
    assert!(!recipe.globe.visibility.zero);
    assert_eq!(recipe.composition.title, "Globe | H5Jive");
    assert_plan_roundtrip(&recipe, &recipe_dir);
}

#[test]
fn figure_recipe_pending_states_explain_before_writing() {
    let workspace = TempWorkspace::new("recipe-pending").unwrap();
    let data = workspace.path().join("data.h5");
    write_hdf5(&data, "temperature", &[6, 8], &vec![0.0; 48]);
    let recipe_dir = workspace.path();
    let selection = Selection {
        file: 0,
        path: "/temperature".to_owned(),
    };

    let mut app = test_app(
        vec![File::open(&data).unwrap()],
        std::slice::from_ref(&data),
        Some(selection.clone()),
        Settings::for_screenshot("").unwrap(),
        ViewMode::Slice2d,
    );
    assert!(app.figure_recipe_export_supported());
    assert!(!app.figure_recipe_export_available());
    let error = FigureRecipe::from_app(&app, recipe_dir, "scalar").unwrap_err();
    assert!(error.contains("not ready"), "{error}");

    app.pane.view = ViewMode::Data;
    assert!(!app.figure_recipe_export_supported());
    app.pane.view = ViewMode::Slice2d;
    app.workspace.dual_view = Some(DualViewState {
        active: 0,
        inactive: None,
        selections: [None, None],
        mode: DualViewMode::Split,
        mirror_file: 0,
    });
    assert!(!app.figure_recipe_export_supported());
    let error = FigureRecipe::from_app(&app, recipe_dir, "scalar").unwrap_err();
    assert!(error.contains("dual view"), "{error}");
    app.workspace.dual_view = None;
    app.session.selection = None;
    assert!(!app.figure_recipe_export_supported());

    let mut app = test_app(
        vec![File::open(&data).unwrap()],
        std::slice::from_ref(&data),
        Some(selection),
        Settings::for_screenshot("").unwrap(),
        ViewMode::Slice2d,
    );
    app.refresh_selected_view();
    app.session.pending_export = Some(PendingExport::for_figure_test(
        workspace.path().join("unused.png"),
    ));
    let error = FigureRecipe::from_app(&app, recipe_dir, "scalar").unwrap_err();
    assert!(error.contains("current export to finish"), "{error}");

    let rgb_data = workspace.path().join("rgb.h5");
    write_hdf5(&rgb_data, "cube", &[3, 6, 8], &vec![0.5; 3 * 6 * 8]);
    let mut rgb_file = File::open(&rgb_data).unwrap();
    let derived = rgb_file
        .add_derived_view(h5jive_data::DerivedRecipe::rgb("/cube", [0, 1, 2]))
        .unwrap();
    let rgb_selection = Selection {
        file: 0,
        path: derived,
    };
    let mut app = test_app(
        vec![rgb_file],
        std::slice::from_ref(&rgb_data),
        Some(rgb_selection),
        Settings::for_screenshot("").unwrap(),
        ViewMode::Slice2d,
    );
    app.refresh_selected_view();
    assert!(!app.figure_recipe_export_available());
    let error = FigureRecipe::from_app(&app, recipe_dir, "rgb").unwrap_err();
    assert!(error.contains("RGB composite"), "{error}");

    let left_path = workspace.path().join("left.h5");
    let right_path = workspace.path().join("right.h5");
    write_hdf5(&left_path, "plane", &[6, 8], &vec![1.0; 48]);
    write_hdf5(&right_path, "plane", &[6, 8], &vec![2.0; 48]);
    let mut app = test_app(
        vec![
            File::open(&left_path).unwrap(),
            File::open(&right_path).unwrap(),
        ],
        &[left_path, right_path],
        None,
        Settings::for_screenshot("").unwrap(),
        ViewMode::Slice2d,
    );
    app.workspace.workspace_mode = WorkspaceMode::PluginLab;
    app.workspace
        .plugins
        .select_plugin_for_test("value_comparison");
    assert!(app.figure_recipe_export_supported());
    assert!(!app.figure_recipe_export_available());
    let error = FigureRecipe::from_app(&app, recipe_dir, "comparison").unwrap_err();
    assert!(error.contains("value comparison preview"), "{error}");
}

#[test]
fn figure_recipe_staged_publication_refuses_overwrite() {
    let workspace = TempWorkspace::new("recipe-publish").unwrap();
    let path = workspace.path().join("figure.dip");
    publish_recipe_file(&path, "format = \"h5jive.figure\"\n").unwrap();
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "format = \"h5jive.figure\"\n"
    );
    let error = publish_recipe_file(&path, "format = \"replacement\"\n").unwrap_err();
    assert!(error.contains("Could not publish recipe"), "{error}");
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "format = \"h5jive.figure\"\n"
    );
    let leftovers = std::fs::read_dir(workspace.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    assert_eq!(leftovers, vec![path.file_name().unwrap().to_string_lossy()]);
}

#[test]
fn figure_recipe_export_names_keep_only_the_dip_extension() {
    assert_eq!(
        exported_recipe_filename("temperature", "3d-projection"),
        "h5jive-temperature-3d-projection-recipe.dip"
    );
    assert_eq!(
        recipe_output_name(Path::new("h5jive-temperature-recipe.dip"), "png"),
        "h5jive-temperature-recipe.png"
    );
    assert_eq!(
        recipe_output_name(Path::new("h5jive-temperature-recipe.png.dip"), "png"),
        "h5jive-temperature-recipe.png"
    );
    assert_eq!(
        recipe_output_name(Path::new("h5jive-temperature-recipe.pdf.dip"), "png"),
        "h5jive-temperature-recipe.pdf"
    );
    assert_eq!(
        recipe_output_name(Path::new("temperature.v1.dip"), "pdf"),
        "temperature.v1.pdf"
    );
}

#[test]
fn figure_recipe_comparison_mode_roundtrips_and_legacy_defaults_to_index() {
    for mode in [
        h5jive_data::ComparisonMode::Physical,
        h5jive_data::ComparisonMode::Index,
    ] {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/recipes/value_comparison_demo.dip");
        let mut recipe = FigureRecipe::parse_file(&root).unwrap();
        assert_eq!(
            recipe.value_comparison.mode,
            h5jive_data::ComparisonMode::Index
        );
        recipe.value_comparison.mode = mode;
        let text = recipe.to_dipl().unwrap();
        assert!(text.contains(&format!("mode = {:?}", mode.key())));
        let parsed = FigureRecipe::parse_str(&text).unwrap();
        assert_eq!(parsed.value_comparison.mode, mode);
    }
}

fn plot_recipe_fixture() -> (TempWorkspace, PathBuf) {
    let workspace = TempWorkspace::new("plot-recipe-regression").unwrap();
    let path = workspace.path().join("observations.h5");
    write_hdf5(&path, "y", &[4], &[0.0, 1.0, 1.0, 2.0]);
    {
        let file = H5File::open_rw(&path).unwrap();
        file.new_dataset::<f64>()
            .shape(4)
            .create("x")
            .unwrap()
            .write_raw(&[1.0, 10.0, 100.0, 1000.0])
            .unwrap();
    }
    (workspace, path)
}

#[test]
fn plot_1d_recipes_roundtrip_and_prepare_all_mappings() {
    let (workspace, _path) = plot_recipe_fixture();
    for mapping in [
        PlotMapping::Line,
        PlotMapping::Histogram,
        PlotMapping::Scatter,
    ] {
        let mut recipe = base_recipe(FigureRecipeKind::Plot1d);
        recipe.inputs.get_mut("main").unwrap().path = "observations.h5".into();
        recipe.inputs.get_mut("main").unwrap().dataset = "/y".into();
        recipe.plot_1d = PlotSpec {
            mapping,
            bins: 2,
            bar_width: 0.73,
            marker_radius: 4.25,
            line_width: 2.25,
            ..PlotSpec::default()
        };
        if mapping != PlotMapping::Histogram {
            recipe.plot_1d.x_mode = PlotXMode::Dataset;
            recipe.inputs.insert(
                "x".into(),
                FigureInput {
                    path: "observations.h5".into(),
                    dataset: "/x".into(),
                },
            );
        }
        assert_plan_roundtrip(&recipe, workspace.path());
        let parsed = FigureRecipe::parse_str(&recipe.to_dipl().unwrap()).unwrap();
        let plan = parsed.build_plan(workspace.path(), &|| false).unwrap();
        let prepared =
            crate::app::figure_consumer::prepare_figure(&plan.request, &plan.files, &|| false)
                .unwrap();
        let crate::app::figure_consumer::PreparedFigure::Plot1d(request, data) = prepared else {
            panic!("wrong figure consumer")
        };
        assert_eq!(request.spec.mapping, mapping);
        if mapping == PlotMapping::Histogram {
            assert_eq!(data.counts, [1, 3]);
        } else {
            assert_eq!(data.x, [1.0, 10.0, 100.0, 1000.0]);
            assert_eq!(data.source_indices, [0, 1, 2, 3]);
        }
    }
}

#[test]
fn plot_1d_gui_snapshot_preserves_applied_sources_and_rejects_pending_controls() {
    let (workspace, path) = plot_recipe_fixture();
    let settings = Settings::for_screenshot("").unwrap();
    let mut app = test_app(
        vec![File::open(&path).unwrap()],
        &[path],
        Some(Selection {
            file: 0,
            path: "/y".into(),
        }),
        settings,
        ViewMode::Profiles1d,
    );
    app.refresh_selected_view();
    app.pane.plot.xy_lines = true;
    app.pane.plot.spec.mapping = PlotMapping::Scatter;
    app.pane.plot.spec.x_mode = PlotXMode::Dataset;
    app.pane.plot.x = Some(DatasetChoice {
        file: 0,
        path: "/x".into(),
        shape: vec![4],
    });
    let request = app.plot_request().unwrap();
    let data = prepare_plot(&app.session.files, &request, &|| false, &mut |_, _| {}).unwrap();
    app.pane.plot.applied = Some(request.clone());
    app.pane.plot.cache = Some(((request, vec![app.dataset_version(0)]), Ok(Arc::new(data))));
    app.pane.plot.limits = Some([0.0, 1100.0, -0.5, 2.5]);
    let recipe = FigureRecipe::from_app(&app, workspace.path(), "scatter").unwrap();
    assert_eq!(recipe.kind, FigureRecipeKind::Plot1d);
    assert_eq!(recipe.inputs["main"].dataset, "/y");
    assert_eq!(recipe.inputs["x"].dataset, "/x");
    assert_eq!(recipe.plot_1d.limits, app.pane.plot.limits);
    assert_plan_roundtrip(&recipe, workspace.path());
    app.pane.plot.spec.marker_radius += 1.0;
    assert!(FigureRecipe::export_readiness(&app).is_err());
}

#[test]
fn plot_1d_mapping_controls_and_pane_state_are_independent() {
    let (_workspace, path) = plot_recipe_fixture();
    let settings = Settings::for_screenshot("").unwrap();
    let mut app = test_app(
        vec![File::open(&path).unwrap()],
        &[path],
        Some(Selection {
            file: 0,
            path: "/y".into(),
        }),
        settings,
        ViewMode::Profiles1d,
    );
    app.refresh_selected_view();
    let mut context = dear_app::imgui::Context::create();
    context.set_ini_filename(None::<String>).unwrap();
    context.io_mut().set_display_size([1200.0, 900.0]);
    context.io_mut().set_delta_time(1.0 / 60.0);
    context
        .font_atlas()
        .try_claim_legacy_renderer()
        .unwrap()
        .build();
    let draw = |context: &mut dear_app::imgui::Context, app: &mut App| {
        let ui = context.frame();
        ui.window("Plot mappings")
            .position([0.0, 0.0], dear_app::imgui::Condition::Always)
            .size([550.0, 300.0], dear_app::imgui::Condition::Always)
            .build(|| app.draw_view_selector(ui));
        context.end_frame();
    };
    draw(&mut context, &mut app);
    draw(&mut context, &mut app);
    for mapping in [
        PlotMapping::Histogram,
        PlotMapping::Scatter,
        PlotMapping::Line,
    ] {
        let r = screenshots::region_for_test(&format!("plot_mapping_{}", mapping.key())).unwrap();
        context
            .io_mut()
            .add_mouse_pos_event([(r[0] + r[2]) * 0.5, (r[1] + r[3]) * 0.5]);
        draw(&mut context, &mut app);
        for down in [true, false] {
            context
                .io_mut()
                .add_mouse_button_event(dear_app::imgui::MouseButton::Left, down);
            draw(&mut context, &mut app);
        }
        assert_eq!(app.pane.plot.spec.mapping, mapping);
    }
    let mut other = PaneState::new(&app.settings, ViewMode::Profiles1d);
    std::mem::swap(&mut other, &mut app.pane);
    app.pane.plot.spec.mapping = PlotMapping::Histogram;
    app.pane.plot.spec.bins = 17;
    std::mem::swap(&mut other, &mut app.pane);
    assert_eq!(app.pane.plot.spec.mapping, PlotMapping::Line);
    assert_eq!(other.plot.spec.bins, 17);
}

#[test]
fn plot_1d_shared_canvas_renders_each_mapping_with_physical_axes() {
    let (_workspace, path) = plot_recipe_fixture();
    let files = [File::open(&path).unwrap()];
    let settings = Settings::for_screenshot("").unwrap();
    let mut context = dear_app::imgui::Context::create();
    context.set_ini_filename(None::<String>).unwrap();
    context.io_mut().set_display_size([1000.0, 800.0]);
    context.io_mut().set_delta_time(1.0 / 60.0);
    context
        .font_atlas()
        .try_claim_legacy_renderer()
        .unwrap()
        .build();
    let plots = PlotContext::create(&context);
    for mapping in [
        PlotMapping::Line,
        PlotMapping::Histogram,
        PlotMapping::Scatter,
    ] {
        let request = PlotRequest {
            y: PlotSource {
                file: 0,
                path: "/y".into(),
            },
            x: Some(PlotSource {
                file: 0,
                path: "/x".into(),
            }),
            spec: PlotSpec {
                mapping,
                x_mode: PlotXMode::Dataset,
                bins: 2,
                ..PlotSpec::default()
            },
        };
        let data = prepare_plot(&files, &request, &|| false, &mut |_, _| {}).unwrap();
        for _ in 0..2 {
            let ui = context.frame();
            let plot_ui = plots.get_plot_ui(ui);
            let mut geometry = None;
            let mut limits = None;
            let mut expected = [0.0; 4];
            ui.window("Shared plot canvas")
                .position([0.0, 0.0], dear_app::imgui::Condition::Always)
                .size([800.0, 600.0], dear_app::imgui::Condition::Always)
                .build(|| {
                    let origin = ui.cursor_screen_pos();
                    let size = ui.content_region_avail();
                    expected = [
                        origin[0],
                        origin[1],
                        origin[0] + size[0],
                        origin[1] + size[1],
                    ];
                    (geometry, limits, _) = draw_xy_plot_canvas(
                        ui,
                        &plot_ui,
                        &plots,
                        &settings,
                        &data,
                        &request.spec,
                        None,
                        true,
                    );
                });
            context.end_frame();
            let r = geometry.unwrap();
            assert!(r[2] > r[0] && r[3] > r[1]);
            assert_eq!(
                r, expected,
                "export must retain axes and labels outside the inner data rectangle"
            );
            let bounds = limits.unwrap();
            assert!(bounds.iter().all(|v| v.is_finite()));
            if mapping != PlotMapping::Histogram {
                assert!(bounds[0] <= 1.0 && bounds[1] >= 1000.0);
            }
        }
    }
}

#[test]
fn plot_1d_invalid_inputs_and_axis_limits_are_rejected() {
    let mut recipe = base_recipe(FigureRecipeKind::Plot1d);
    recipe.plot_1d.x_mode = PlotXMode::Dataset;
    assert!(recipe.validate().is_err());
    recipe
        .inputs
        .insert("x".into(), recipe.inputs["main"].clone());
    assert!(recipe.validate().is_ok());
    recipe.plot_1d.histogram_range = Some([1.0, 0.0]);
    assert!(recipe.validate().is_err());
    recipe.plot_1d.histogram_range = None;
    recipe.plot_1d.logarithmic_x = true;
    recipe.plot_1d.limits = Some([0.0, 1.0, 0.0, 1.0]);
    assert!(recipe.validate().is_err());
}

#[test]
fn plot_1d_checked_in_examples_parse_and_prepare() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/recipes");
    for (name, mapping) in [
        ("line_xy_demo.dip", PlotMapping::Line),
        ("histogram_demo.dip", PlotMapping::Histogram),
        ("scatter_demo.dip", PlotMapping::Scatter),
    ] {
        let path = root.join(name);
        let recipe = FigureRecipe::parse_file(&path).unwrap();
        assert_eq!(recipe.kind, FigureRecipeKind::Plot1d);
        assert_eq!(recipe.plot_1d.mapping, mapping);
        let plan = recipe.build_plan(&root, &|| false).unwrap();
        let prepared =
            crate::app::figure_consumer::prepare_figure(&plan.request, &plan.files, &|| false)
                .unwrap();
        let crate::app::figure_consumer::PreparedFigure::Plot1d(_, data) = prepared else {
            panic!("expected a shared plot");
        };
        assert!(data.valid > 0);
        assert_eq!(data.excluded, 0);
        if mapping == PlotMapping::Histogram {
            assert_eq!(data.counts.iter().sum::<u64>(), data.total as u64);
        }
    }
}

#[test]
fn plot_1d_startup_flags_override_defaults_and_reach_each_mapping() {
    let (_workspace, path) = plot_recipe_fixture();
    for (flag, mapping) in [
        ("--view-line", PlotMapping::Line),
        ("--view-histogram", PlotMapping::Histogram),
        ("--view-scatter", PlotMapping::Scatter),
    ] {
        let mut settings = Settings::for_screenshot("").unwrap();
        settings.default_view = ViewMode::Globe;
        settings.plot_defaults.mapping = PlotMapping::Histogram;
        let defaults = settings.plot_defaults.clone();
        let mut app = test_app(
            vec![File::open(&path).unwrap()],
            &[path.clone()],
            Some(Selection {
                file: 0,
                path: "/y".into(),
            }),
            settings,
            ViewMode::Globe,
        );
        let (_, requested, _) =
            parse_startup_args(&[flag.into(), "observations.h5:/y".into()]).unwrap();
        app.apply_startup_view(&requested.unwrap()).unwrap();
        app.refresh_selected_view();
        assert_eq!(app.pane.view, ViewMode::Profiles1d);
        assert_eq!(app.pane.plot.spec.mapping, mapping);
        assert_eq!(
            app.pane.plot.spec.whole_dataset,
            mapping == PlotMapping::Histogram
        );
        assert!(app.pane.plot.active());
        assert_eq!(app.settings.default_view, ViewMode::Globe);
        assert_eq!(app.settings.plot_defaults, defaults);
        let mut context = dear_app::imgui::Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([1200., 900.]);
        context.io_mut().set_delta_time(1. / 60.);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let plots = PlotContext::create(&context);
        for _ in 0..200 {
            let ui = context.frame();
            let plot_ui = plots.get_plot_ui(ui);
            ui.window("Startup plot mapping")
                .size([1000., 800.], dear_app::imgui::Condition::Always)
                .build(|| app.draw_xy_plot_view(ui, &plot_ui, &plots));
            context.end_frame();
            if app.pane.plot.cache.is_some() && app.pane.plot.limits.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let (_, data) = app
            .pane
            .plot
            .cache
            .as_ref()
            .expect("startup plot must settle");
        assert_eq!(data.as_ref().unwrap().valid, 4);
        assert_eq!(
            app.pane.plot.applied.as_ref().unwrap().spec.mapping,
            mapping
        );
    }
    for (flag, expected, explicit) in [
        ("--view-profiles", PlotMapping::Line, false),
        ("--view-plot", PlotMapping::Histogram, true),
    ] {
        let mut settings = Settings::for_screenshot("").unwrap();
        settings.plot_defaults.mapping = PlotMapping::Histogram;
        let mut app = test_app(
            vec![File::open(&path).unwrap()],
            &[path.clone()],
            Some(Selection {
                file: 0,
                path: "/y".into(),
            }),
            settings,
            ViewMode::Globe,
        );
        let (_, requested, _) =
            parse_startup_args(&[flag.into(), "observations.h5:/y".into()]).unwrap();
        app.apply_startup_view(&requested.unwrap()).unwrap();
        assert_eq!(app.pane.plot.spec.mapping, expected);
        assert_eq!(app.pane.plot.active(), explicit);
    }
}

#[test]
fn plot_1d_axis_controls_follow_y_source_metadata() {
    let (workspace, path) = plot_recipe_fixture();
    let climate = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/climate/tmmn_2025.nc");
    let files = vec![File::open(&path).unwrap(), File::open(&climate).unwrap()];
    let shape = files[1].dataset_info("/air_temperature").unwrap().shape;
    let mut app = test_app(
        files,
        &[path, climate],
        Some(Selection {
            file: 0,
            path: "/y".into(),
        }),
        Settings::for_screenshot("").unwrap(),
        ViewMode::Profiles1d,
    );
    app.refresh_selected_view();
    app.settings.show_axis_units = false;
    app.settings.show_long_name = false;
    app.settings.tutorial_tips = false;
    for mapping in [
        PlotMapping::Line,
        PlotMapping::Histogram,
        PlotMapping::Scatter,
    ] {
        app.pane.plot.spec.mapping = mapping;
        app.pane.plot.y = None;
        let labels = app.xy_plot_axis_controls();
        assert_eq!(control_axis_options(&labels, &[4]), ["Dimension 0 (4)"]);
        app.pane.plot.y = Some(DatasetChoice {
            file: 1,
            path: "/air_temperature".into(),
            shape: shape.clone(),
        });
        let labels = app.xy_plot_axis_controls();
        assert_eq!(
            (0..3)
                .map(|axis| control_axis_name(&labels, axis))
                .collect::<Vec<_>>(),
            ["day", "lat", "lon"]
        );
        assert_eq!(
            control_axis_options(&labels, &shape)[1],
            format!("lat ({})", shape[1])
        );
        assert!(control_axis_tip(&labels, 0).contains("days since"));
        assert!(control_axis_tip(&labels, 1).contains("Units: degrees_north"));
        assert!(control_axis_tip(&labels, 1).contains("Long name:"));
    }
    // Replacing a file in the same slot must invalidate cached axis metadata.
    let replacement = workspace.path().join("replacement.h5");
    write_hdf5(&replacement, "air_temperature", &[2, 3, 4], &[0.; 24]);
    app.session.files[1] = File::open(&replacement).unwrap();
    app.session.file_paths[1] = canonical_path(&replacement);
    app.session.file_revisions[1] += 1;
    let labels = app.xy_plot_axis_controls();
    assert_eq!(control_axis_name(&labels, 1), "Dimension 1");
    app.pane.plot.y = None;
    let labels = app.xy_plot_axis_controls();
    assert_eq!(control_axis_options(&labels, &[4]), ["Dimension 0 (4)"]);
}

#[test]
fn plot_1d_interactive_controls_load_each_mapping_through_shared_jobs() {
    let (_workspace, path) = plot_recipe_fixture();
    let settings = Settings::for_screenshot("").unwrap();
    let mut app = test_app(
        vec![File::open(&path).unwrap()],
        &[path],
        Some(Selection {
            file: 0,
            path: "/y".into(),
        }),
        settings,
        ViewMode::Profiles1d,
    );
    let mut context = dear_app::imgui::Context::create();
    context.set_ini_filename(None::<String>).unwrap();
    context.io_mut().set_display_size([1200., 900.]);
    context.io_mut().set_delta_time(1.0 / 60.0);
    context
        .font_atlas()
        .try_claim_legacy_renderer()
        .unwrap()
        .build();
    let plots = PlotContext::create(&context);
    for mapping in [
        PlotMapping::Line,
        PlotMapping::Histogram,
        PlotMapping::Scatter,
    ] {
        app.pane.plot.invalidate();
        app.pane.plot.applied = None;
        app.pane.plot.xy_lines = true;
        app.pane.plot.spec.mapping = mapping;
        app.pane.plot.spec.x_mode = PlotXMode::Dataset;
        for _ in 0..200 {
            let ui = context.frame();
            let plot_ui = plots.get_plot_ui(ui);
            ui.window("Interactive plots")
                .size([1000., 800.], dear_app::imgui::Condition::Always)
                .build(|| app.draw_xy_plot_view(ui, &plot_ui, &plots));
            context.end_frame();
            if app.pane.plot.cache.is_some() && app.pane.plot.limits.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let (_, data) = app.pane.plot.cache.as_ref().expect("plot job must settle");
        let data = data.as_ref().map_err(|e| e.as_str()).unwrap();
        assert_eq!(data.valid, 4);
        assert_eq!(
            app.pane.plot.applied.as_ref().unwrap().spec.mapping,
            mapping
        );
        assert!(app.pane.plot.limits.unwrap().iter().all(|v| v.is_finite()));
    }
}

#[test]
fn plot_1d_standard_layout_passive_axes_and_bounded_navigation() {
    let (_workspace, path) = plot_recipe_fixture();
    let settings = Settings::for_screenshot("").unwrap();
    let mut app = test_app(
        vec![File::open(&path).unwrap()],
        &[path],
        Some(Selection {
            file: 0,
            path: "/y".into(),
        }),
        settings,
        ViewMode::Profiles1d,
    );
    app.pane.plot.xy_lines = true;
    app.pane.plot.spec.mapping = PlotMapping::Scatter;
    app.pane.plot.spec.x_mode = PlotXMode::Dataset;
    app.pane.plot.x = Some(DatasetChoice {
        file: 0,
        path: "/x".into(),
        shape: vec![4],
    });
    let mut context = dear_app::imgui::Context::create();
    context.set_ini_filename(None::<String>).unwrap();
    context.io_mut().set_display_size([1200., 900.]);
    context.io_mut().set_delta_time(1.0 / 60.0);
    context
        .font_atlas()
        .try_claim_legacy_renderer()
        .unwrap()
        .build();
    let plots = PlotContext::create(&context);
    let draw = |context: &mut dear_app::imgui::Context, app: &mut App| {
        let ui = context.frame();
        let plot_ui = plots.get_plot_ui(ui);
        ui.window("Standard plot layout")
            .position([0., 0.], dear_app::imgui::Condition::Always)
            .size([1100., 850.], dear_app::imgui::Condition::Always)
            .build(|| {
                app.draw_xy_plot_view(ui, &plot_ui, &plots);
                unsafe {
                    assert_eq!(
                        (*dear_app::imgui::sys::igGetCurrentContext())
                            .OpenPopupStack
                            .Size,
                        0
                    );
                }
            });
        context.end_frame();
    };
    for _ in 0..200 {
        draw(&mut context, &mut app);
        if app.pane.plot.cache.is_some() && app.pane.plot.limits.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let canvas = screenshots::region_for_test("xy_plot_canvas").unwrap();
    let panel = screenshots::region_for_test("xy_plot_value_panel").unwrap();
    let controls = screenshots::region_for_test("xy_plot_controls").unwrap();
    assert!(canvas[2] <= panel[0] && canvas[3] < controls[1] && panel[3] <= controls[1]);
    let full = app.pane.plot.limits.unwrap();
    let center = [(canvas[0] + canvas[2]) * 0.5, (canvas[1] + canvas[3]) * 0.5];
    context.io_mut().add_mouse_pos_event(center);
    draw(&mut context, &mut app);
    draw(&mut context, &mut app);
    context.io_mut().add_mouse_wheel_event([0., 10.]);
    draw(&mut context, &mut app);
    assert!(app.pane.plot.navigation.viewport.magnification() > 1.0);
    context.io_mut().add_mouse_wheel_event([0., -100.]);
    draw(&mut context, &mut app);
    assert_eq!(
        app.pane.plot.navigation.viewport,
        ProfileViewport::default()
    );
    assert_eq!(app.pane.plot.limits.unwrap(), full);
    // Axis hover, wheel, and right-click must neither navigate nor open menus.
    context
        .io_mut()
        .add_mouse_pos_event([canvas[0] - 12., center[1]]);
    draw(&mut context, &mut app);
    context.io_mut().add_mouse_wheel_event([0., 5.]);
    draw(&mut context, &mut app);
    for down in [true, false] {
        context
            .io_mut()
            .add_mouse_button_event(dear_app::imgui::MouseButton::Right, down);
        draw(&mut context, &mut app);
    }
    assert_eq!(
        app.pane.plot.navigation.viewport,
        ProfileViewport::default()
    );
    assert_eq!(app.pane.plot.limits.unwrap(), full);
    // Shared reset restores the exact initial domain after an inward zoom.
    context.io_mut().add_mouse_pos_event(center);
    draw(&mut context, &mut app);
    draw(&mut context, &mut app);
    context.io_mut().add_mouse_wheel_event([0., 4.]);
    draw(&mut context, &mut app);
    assert!(app.pane.plot.navigation.viewport.magnification() > 1.0);
    let reset = screenshots::region_for_test("xy_plot_zoom_reset").unwrap();
    context
        .io_mut()
        .add_mouse_pos_event([(reset[0] + reset[2]) * 0.5, (reset[1] + reset[3]) * 0.5]);
    draw(&mut context, &mut app);
    for down in [true, false] {
        context
            .io_mut()
            .add_mouse_button_event(dear_app::imgui::MouseButton::Left, down);
        draw(&mut context, &mut app);
    }
    assert_eq!(
        app.pane.plot.navigation.viewport,
        ProfileViewport::default()
    );
    assert_eq!(app.pane.plot.limits.unwrap(), full);
    // A side-panel encoding switch applies immediately and keeps draft styles pending.
    let applied_radius = app.pane.plot.applied.as_ref().unwrap().spec.marker_radius;
    app.pane.plot.spec.marker_radius += 1.0;
    let stored = screenshots::region_for_test("xy_plot_encoding_stored").unwrap();
    context
        .io_mut()
        .add_mouse_pos_event([(stored[0] + stored[2]) * 0.5, (stored[1] + stored[3]) * 0.5]);
    draw(&mut context, &mut app);
    for down in [true, false] {
        context
            .io_mut()
            .add_mouse_button_event(dear_app::imgui::MouseButton::Left, down);
        draw(&mut context, &mut app);
    }
    assert_eq!(
        app.pane.plot.applied.as_ref().unwrap().spec.encoding,
        h5jive_data::ValueEncoding::Stored
    );
    assert_eq!(
        app.pane.plot.applied.as_ref().unwrap().spec.marker_radius,
        applied_radius
    );
    assert_ne!(app.pane.plot.spec.marker_radius, applied_radius);
}

#[test]
fn plot_1d_grouped_footer_fits_two_and_three_columns() {
    let (_workspace, path) = plot_recipe_fixture();
    for mapping in [PlotMapping::Histogram, PlotMapping::Scatter] {
        for (width, three_columns) in [(1200., true), (820., false)] {
            let settings = Settings::for_screenshot("").unwrap();
            let mut app = test_app(
                vec![File::open(&path).unwrap()],
                &[path.clone()],
                Some(Selection {
                    file: 0,
                    path: "/y".into(),
                }),
                settings,
                ViewMode::Profiles1d,
            );
            app.pane.plot.xy_lines = true;
            app.pane.plot.spec.mapping = mapping;
            app.pane.plot.spec.whole_dataset = mapping == PlotMapping::Histogram;
            app.pane.plot.spec.x_mode = PlotXMode::Dataset;
            app.pane.plot.x = Some(DatasetChoice {
                file: 0,
                path: "/x".into(),
                shape: vec![4],
            });
            let mut context = dear_app::imgui::Context::create();
            context.set_ini_filename(None::<String>).unwrap();
            context.io_mut().set_display_size([1400., 1000.]);
            context.io_mut().set_delta_time(1.0 / 60.0);
            context
                .font_atlas()
                .try_claim_legacy_renderer()
                .unwrap()
                .build();
            let plots = PlotContext::create(&context);
            let mut settled = 0;
            let mut scroll = None;
            let draw = |context: &mut dear_app::imgui::Context,
                        app: &mut App,
                        scroll: &mut Option<(bool, f32)>| {
                let ui = context.frame();
                let plot_ui = plots.get_plot_ui(ui);
                ui.window("Grouped plot controls")
                    .position([0., 0.], dear_app::imgui::Condition::Always)
                    .size([width, 850.], dear_app::imgui::Condition::Always)
                    .build(|| {
                        app.draw_xy_plot_view(ui, &plot_ui, &plots);
                        unsafe {
                            let ctx = dear_app::imgui::sys::igGetCurrentContext();
                            let windows = &(*ctx).Windows;
                            for &ptr in
                                std::slice::from_raw_parts(windows.Data, windows.Size as usize)
                            {
                                let window = &*ptr;
                                let name = std::ffi::CStr::from_ptr(window.Name).to_string_lossy();
                                if name.contains("/plot_data_controls_") {
                                    *scroll = Some((window.ScrollbarY, window.ScrollMax.y));
                                }
                            }
                        }
                    });
                context.end_frame();
            };
            for _ in 0..200 {
                draw(&mut context, &mut app, &mut scroll);
                if app.pane.plot.cache.is_some() && app.pane.plot.limits.is_some() {
                    settled += 1;
                }
                if settled >= 5 {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            assert!(settled >= 5, "{mapping:?} must settle at width {width}");
            let data = screenshots::region_for_test("xy_plot_group_data").unwrap();
            let mapping_rect = screenshots::region_for_test("xy_plot_group_mapping").unwrap();
            let appearance = screenshots::region_for_test("xy_plot_group_appearance").unwrap();
            assert!(mapping_rect[0] > data[0]);
            if three_columns {
                assert!(appearance[0] > mapping_rect[0]);
            } else {
                assert_eq!(appearance[0], mapping_rect[0]);
            }
            let (scrollbar, max_scroll) = scroll.expect("controls child");
            assert!(!scrollbar && max_scroll <= 1.0,"{mapping:?} at width {width} needs no scrolling: scrollbar={scrollbar}, max={max_scroll}");
            let footer = screenshots::region_for_test("xy_plot_controls").unwrap();
            assert!(
                footer[3] - footer[1] < app.settings.plot_controls_height,
                "footer should shrink to its compact content"
            );
            // Exercise the real icon hit targets in both responsive layouts.
            let click = |id: &str, context: &mut dear_app::imgui::Context, app: &mut App| {
                let rect = screenshots::region_for_test(id).expect("icon button region");
                context
                    .io_mut()
                    .add_mouse_pos_event([(rect[0] + rect[2]) * 0.5, (rect[1] + rect[3]) * 0.5]);
                draw(context, app, &mut None);
                for down in [true, false] {
                    context
                        .io_mut()
                        .add_mouse_button_event(dear_app::imgui::MouseButton::Left, down);
                    draw(context, app, &mut None);
                }
            };
            if mapping == PlotMapping::Histogram {
                for (index, normalization) in [
                    (1, PlotNormalization::Probability),
                    (2, PlotNormalization::Density),
                    (0, PlotNormalization::Count),
                ] {
                    click(
                        &format!("xy_plot_normalization_{index}"),
                        &mut context,
                        &mut app,
                    );
                    assert_eq!(app.pane.plot.spec.normalization, normalization);
                }
            }
            if mapping == PlotMapping::Histogram {
                for (index, horizontal) in [(1, true), (0, false)] {
                    click(
                        &format!("xy_plot_orientation_{index}"),
                        &mut context,
                        &mut app,
                    );
                    assert_eq!(app.pane.plot.spec.horizontal, horizontal);
                }
            }
        }
    }
}
