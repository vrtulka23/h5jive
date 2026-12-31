//! DIPL parsing and schema reading for figure recipes.
use super::*;

pub(super) fn register_recipe_schemas(project: &mut Project) -> Result<(), String> {
    project
        .add_source("$unit px = 1\n")
        .map_err(|error| format!("Could not register the recipe px unit: {error}"))?;
    for (name, body) in RECIPE_SCHEMAS {
        project
            .add_schema(name, body)
            .map_err(|error| format!("Could not register recipe schema {name}: {error}"))?;
    }
    Ok(())
}

pub(super) fn node_string(project: &Project, path: &str) -> Result<String, String> {
    project
        .node(path)
        .and_then(|node| node.as_string())
        .map_err(|error| format!("{path}: {error}"))
}

pub(super) fn node_bool(project: &Project, path: &str) -> Result<bool, String> {
    project
        .node(path)
        .and_then(|node| node.as_bool())
        .map_err(|error| format!("{path}: {error}"))
}

pub(super) fn node_i64(project: &Project, path: &str) -> Result<i64, String> {
    project
        .node(path)
        .and_then(|node| node.as_i64())
        .map_err(|error| format!("{path}: {error}"))
}

pub(super) fn node_f64(project: &Project, path: &str) -> Result<f64, String> {
    project
        .node(path)
        .and_then(|node| node.as_f64())
        .map_err(|error| format!("{path}: {error}"))
}

pub(super) fn node_usize(project: &Project, path: &str) -> Result<usize, String> {
    node_i64(project, path)?
        .try_into()
        .map_err(|_| format!("{path} must be a nonnegative integer"))
}

pub(super) fn node_usize_array(project: &Project, path: &str) -> Result<Vec<usize>, String> {
    let values = project
        .node(path)
        .and_then(|node| node.as_i64_array())
        .map_err(|error| format!("{path}: {error}"))?;
    values
        .into_iter()
        .map(|value| {
            value
                .try_into()
                .map_err(|_| format!("{path} must contain nonnegative integers"))
        })
        .collect()
}

pub(super) fn node_f64_array(project: &Project, path: &str) -> Result<Vec<f64>, String> {
    project
        .node(path)
        .and_then(|node| node.as_f64_array())
        .map_err(|error| format!("{path}: {error}"))
}

pub(super) fn node_string_array(project: &Project, path: &str) -> Result<Vec<String>, String> {
    project
        .node(path)
        .and_then(|node| node.as_string_array())
        .map_err(|error| format!("{path}: {error}"))
}

pub(super) fn parse_enum<T>(
    value: &str,
    path: &str,
    parse: impl FnOnce(&str) -> Option<T>,
) -> Result<T, String> {
    parse(value).ok_or_else(|| format!("{path} has unsupported value {value:?}"))
}

pub(super) fn read_viewport(project: &Project, prefix: &str) -> Result<FigureViewportSpec, String> {
    Ok(FigureViewportSpec {
        limits: node_f64_array(project, &format!("{prefix}.limits"))?,
        x_inverted: node_bool(project, &format!("{prefix}.x_inverted"))?,
        y_inverted: node_bool(project, &format!("{prefix}.y_inverted"))?,
    })
}

pub(super) fn read_visibility(
    project: &Project,
    prefix: &str,
) -> Result<FigureVisibilitySpec, String> {
    Ok(FigureVisibilitySpec {
        positive: node_bool(project, &format!("{prefix}.positive"))?,
        zero: node_bool(project, &format!("{prefix}.zero"))?,
        negative: node_bool(project, &format!("{prefix}.negative"))?,
        nan: node_bool(project, &format!("{prefix}.nan"))?,
        positive_inf: node_bool(project, &format!("{prefix}.positive_inf"))?,
        negative_inf: node_bool(project, &format!("{prefix}.negative_inf"))?,
        fill: node_bool(project, &format!("{prefix}.fill"))?,
    })
}

pub(super) fn read_range(project: &Project, prefix: &str) -> Result<FigureRangeSpec, String> {
    let range_mode = node_string(project, &format!("{prefix}.range_mode"))?;
    let range_source = node_string(project, &format!("{prefix}.range_source"))?;
    let quartile_range = node_string(project, &format!("{prefix}.quartile_range"))?;
    Ok(FigureRangeSpec {
        range_mode: parse_enum(
            &range_mode,
            &format!("{prefix}.range_mode"),
            |value| match value {
                "auto" => Some(FigureRangeMode::Auto),
                "quartile" => Some(FigureRangeMode::Quartile),
                "custom" => Some(FigureRangeMode::Custom),
                _ => None,
            },
        )?,
        range_source: parse_enum(&range_source, &format!("{prefix}.range_source"), |value| {
            match value {
                "recomputed" => Some(FigureRangeSource::Recomputed),
                "frozen" => Some(FigureRangeSource::Frozen),
                _ => None,
            }
        })?,
        range_min: node_f64(project, &format!("{prefix}.range_min"))?,
        range_max: node_f64(project, &format!("{prefix}.range_max"))?,
        quartile_range: parse_enum(
            &quartile_range,
            &format!("{prefix}.quartile_range"),
            |value| match value {
                "q1_q3" => Some(FigureQuartileRange::Q1Q3),
                "p2_p98" => Some(FigureQuartileRange::P2P98),
                _ => None,
            },
        )?,
        logarithmic: node_bool(project, &format!("{prefix}.logarithmic"))?,
    })
}

pub(super) fn read_encoding(project: &Project, path: &str) -> Result<FigureEncoding, String> {
    let value = node_string(project, path)?;
    parse_enum(&value, path, |value| match value {
        "stored" => Some(FigureEncoding::Stored),
        "physical" => Some(FigureEncoding::Physical),
        _ => None,
    })
}

pub(super) fn read_heatmap_spec(
    project: &Project,
    prefix: &str,
) -> Result<HeatmapRecipeSpec, String> {
    Ok(HeatmapRecipeSpec {
        row_axis: node_usize(project, &format!("{prefix}.row_axis"))?,
        column_axis: node_usize(project, &format!("{prefix}.column_axis"))?,
        pinned: node_usize_array(project, &format!("{prefix}.pinned"))?,
        encoding: read_encoding(project, &format!("{prefix}.encoding"))?,
        grid: node_usize_array(project, &format!("{prefix}.grid"))?,
        viewport: read_viewport(project, &format!("{prefix}.viewport"))?,
        range: read_range(project, &format!("{prefix}.range"))?,
        visibility: read_visibility(project, &format!("{prefix}.visibility"))?,
    })
}

pub(super) fn read_geo_spec(project: &Project, prefix: &str) -> Result<GeoRecipeSpec, String> {
    let resolution = node_string(project, &format!("{prefix}.resolution_mode"))?;
    let pixel_style = node_string(project, &format!("{prefix}.pixel_style"))?;
    let scan_filter = node_string(project, &format!("{prefix}.scan_filter"))?;
    Ok(GeoRecipeSpec {
        time: node_i64(project, &format!("{prefix}.time"))?,
        pinned: node_i64(project, &format!("{prefix}.pinned"))?,
        encoding: read_encoding(project, &format!("{prefix}.encoding"))?,
        resolution_mode: parse_enum(
            &resolution,
            &format!("{prefix}.resolution_mode"),
            ResolutionMode::from_key,
        )?,
        fixed_resolution: node_usize(project, &format!("{prefix}.fixed_resolution"))?,
        pixel_style: parse_enum(
            &pixel_style,
            &format!("{prefix}.pixel_style"),
            FigurePixelStyle::from_key,
        )?,
        scan_filter: parse_enum(
            &scan_filter,
            &format!("{prefix}.scan_filter"),
            parse_scan_filter,
        )?,
        opacity: node_f64(project, &format!("{prefix}.opacity"))?,
        show_pics: node_bool(project, &format!("{prefix}.show_pics"))?,
        grid_labels: node_bool(project, &format!("{prefix}.grid_labels"))?,
        auto_fit: node_bool(project, &format!("{prefix}.auto_fit"))?,
        zoom: node_f64(project, &format!("{prefix}.zoom"))?,
        range: read_range(project, &format!("{prefix}.range"))?,
        visibility: read_visibility(project, &format!("{prefix}.visibility"))?,
    })
}

impl FigureRecipe {
    pub(crate) fn parse_file(path: &Path) -> Result<Self, String> {
        let path = canonical_path(path);
        let source = std::fs::read_to_string(&path)
            .map_err(|error| format!("Could not read recipe {}: {error}", display_path(&path)))?;
        Self::parse_str(&source)
            .map_err(|error| format!("Invalid figure recipe {}: {error}", display_path(&path)))
    }

    pub(crate) fn parse_str(source: &str) -> Result<Self, String> {
        let mut wrapped = String::from("figure : figure_recipe\n");
        for line in source.lines() {
            if line.trim().is_empty() {
                wrapped.push('\n');
            } else {
                wrapped.push_str("  ");
                wrapped.push_str(line);
                wrapped.push('\n');
            }
        }
        let mut project = Project::new().map_err(|error| format!("DIPL init failed: {error}"))?;
        register_recipe_schemas(&mut project)?;
        project
            .add_source(&wrapped)
            .map_err(|error| format!("DIPL parse failed: {error}"))?;
        project
            .parse()
            .map_err(|error| format!("DIPL validation failed: {error}"))?;
        Self::from_project(&project)
    }

    fn from_project(project: &Project) -> Result<Self, String> {
        let prefix = "figure";
        let format = node_string(project, &format!("{prefix}.format"))?;
        let version = node_i64(project, &format!("{prefix}.version"))?;
        let kind = FigureRecipeKind::from_key(&node_string(project, &format!("{prefix}.kind"))?)?;
        let application_version = node_string(project, &format!("{prefix}.application_version"))?;
        let output = node_string(project, &format!("{prefix}.output"))?;

        let mut inputs = BTreeMap::new();
        let inputs_node = project
            .node(&format!("{prefix}.inputs"))
            .map_err(|error| format!("figure.inputs: {error}"))?;
        for (name, _) in inputs_node
            .entries()
            .map_err(|error| format!("figure.inputs: {error}"))?
        {
            let item = format!("{prefix}.inputs[{name}]");
            inputs.insert(
                name,
                FigureInput {
                    path: node_string(project, &format!("{item}.path"))?,
                    dataset: node_string(project, &format!("{item}.dataset"))?,
                },
            );
        }

        let canvas = FigureCanvasSpec {
            width: node_i64(project, &format!("{prefix}.canvas.width"))?
                .try_into()
                .map_err(|_| "figure.canvas.width must be a positive integer".to_owned())?,
            height: node_i64(project, &format!("{prefix}.canvas.height"))?
                .try_into()
                .map_err(|_| "figure.canvas.height must be a positive integer".to_owned())?,
            pixel_ratio: node_i64(project, &format!("{prefix}.canvas.pixel_ratio"))?
                .try_into()
                .map_err(|_| "figure.canvas.pixel_ratio must be a positive integer".to_owned())?,
        };

        let gui_prefix = format!("{prefix}.appearance.gui");
        let gui = FigureGuiColorsSpec {
            base: node_string(project, &format!("{gui_prefix}.base"))?,
            rounding: node_f64(project, &format!("{gui_prefix}.rounding"))? as f32,
            background: node_string(project, &format!("{gui_prefix}.background"))?,
            panel: node_string(project, &format!("{gui_prefix}.panel"))?,
            border: node_string(project, &format!("{gui_prefix}.border"))?,
            table_row_alt: node_string(project, &format!("{gui_prefix}.table_row_alt"))?,
            muted: node_string(project, &format!("{gui_prefix}.muted"))?,
            text: node_string(project, &format!("{gui_prefix}.text"))?,
            accent: node_string(project, &format!("{gui_prefix}.accent"))?,
            view_hover: node_string(project, &format!("{gui_prefix}.view_hover"))?,
            view_selected: node_string(project, &format!("{gui_prefix}.view_selected"))?,
        };
        let data_prefix = format!("{prefix}.appearance.data");
        let data = FigureDataColorsSpec {
            colormap: node_string(project, &format!("{data_prefix}.colormap"))?,
            min_special_chroma: node_f64(project, &format!("{data_prefix}.min_special_chroma"))?
                as f32,
            nan: node_string(project, &format!("{data_prefix}.nan"))?,
            positive_inf: node_string(project, &format!("{data_prefix}.positive_inf"))?,
            negative_inf: node_string(project, &format!("{data_prefix}.negative_inf"))?,
            fill: node_string(project, &format!("{data_prefix}.fill"))?,
            series: [
                node_string(project, &format!("{data_prefix}.series_1"))?,
                node_string(project, &format!("{data_prefix}.series_2"))?,
                node_string(project, &format!("{data_prefix}.series_3"))?,
                node_string(project, &format!("{data_prefix}.series_4"))?,
                node_string(project, &format!("{data_prefix}.series_5"))?,
                node_string(project, &format!("{data_prefix}.series_6"))?,
            ],
        };
        let labels_prefix = format!("{prefix}.appearance.labels");
        let labels = FigureLabelsSpec {
            show_value_units: node_bool(project, &format!("{labels_prefix}.show_value_units"))?,
            show_axis_units: node_bool(project, &format!("{labels_prefix}.show_axis_units"))?,
            show_long_name: node_bool(project, &format!("{labels_prefix}.show_long_name"))?,
            display_decimals: node_usize(project, &format!("{labels_prefix}.display_decimals"))?,
        };
        let appearance = FigureAppearanceSpec { gui, data, labels };

        let composition_prefix = format!("{prefix}.composition");
        let composition = FigureCompositionSpec {
            title: node_string(project, &format!("{composition_prefix}.title"))?,
            caption: node_string_array(project, &format!("{composition_prefix}.caption"))?,
            include_title: node_bool(project, &format!("{composition_prefix}.include_title"))?,
            white_background: node_bool(
                project,
                &format!("{composition_prefix}.white_background"),
            )?,
        };

        let scalar_prefix = format!("{prefix}.scalar_2d");
        let range_scan = node_string(project, &format!("{scalar_prefix}.range_scan"))?;
        let scalar_2d = Scalar2dRecipeSpec {
            heatmap: read_heatmap_spec(project, &scalar_prefix)?,
            range_scan: parse_enum(
                &range_scan,
                &format!("{scalar_prefix}.range_scan"),
                |value| match value {
                    "auto" => Some(FigureRangeScan::Auto),
                    "full_plane" => Some(FigureRangeScan::FullPlane),
                    "overview" => Some(FigureRangeScan::Overview),
                    _ => None,
                },
            )?,
        };

        let rgb_prefix = format!("{prefix}.rgb");
        let stretch = node_string(project, &format!("{rgb_prefix}.stretch"))?;
        let transfer = node_string(project, &format!("{rgb_prefix}.transfer"))?;
        let rgb = RgbRecipeSpec {
            bounds: node_usize_array(project, &format!("{rgb_prefix}.bounds"))?,
            grid: node_usize_array(project, &format!("{rgb_prefix}.grid"))?,
            display: RgbDisplayPreference {
                stretch: parse_enum(
                    &stretch,
                    &format!("{rgb_prefix}.stretch"),
                    RgbStretchPreference::from_key,
                )?,
                lower_percentile: node_f64(project, &format!("{rgb_prefix}.lower_percentile"))?,
                upper_percentile: node_f64(project, &format!("{rgb_prefix}.upper_percentile"))?,
                fixed_lower: node_f64(project, &format!("{rgb_prefix}.fixed_lower"))?,
                fixed_upper: node_f64(project, &format!("{rgb_prefix}.fixed_upper"))?,
                transfer: parse_enum(
                    &transfer,
                    &format!("{rgb_prefix}.transfer"),
                    RgbTransfer::from_key,
                )?,
                gamma: node_f64(project, &format!("{rgb_prefix}.gamma"))?,
            },
            stretch_sample_budget: node_usize(
                project,
                &format!("{rgb_prefix}.stretch_sample_budget"),
            )?,
            show_missing: node_bool(project, &format!("{rgb_prefix}.show_missing"))?,
            viewport: read_viewport(project, &format!("{rgb_prefix}.viewport"))?,
        };

        let comparison_prefix = format!("{prefix}.value_comparison");
        let operation = node_string(project, &format!("{comparison_prefix}.operation"))?;
        let value_comparison = ValueComparisonRecipeSpec {
            mode: h5jive_data::ComparisonMode::from_key(&node_string(
                project,
                &format!("{comparison_prefix}.mode"),
            )?)
            .ok_or("Invalid comparison mode")?,
            heatmap: read_heatmap_spec(project, &comparison_prefix)?,
            operation: parse_enum(
                &operation,
                &format!("{comparison_prefix}.operation"),
                |value| match value {
                    "difference" => Some(ValueComparisonOperation::Difference),
                    "ratio" => Some(ValueComparisonOperation::Ratio),
                    _ => None,
                },
            )?,
        };

        let profile_prefix = format!("{prefix}.profile_1d");
        let profile_y_axis = node_i64(project, &format!("{profile_prefix}.y_axis"))?;
        let profile_y_axis = match profile_y_axis {
            -1 => None,
            value if value >= 0 => Some(value as usize),
            _ => return Err(format!("{profile_prefix}.y_axis must be -1 or nonnegative")),
        };
        let profile_resolution =
            node_string(project, &format!("{profile_prefix}.resolution_mode"))?;
        let profile_viewport_prefix = format!("{profile_prefix}.viewport");
        let profile_1d = Profile1dRecipeSpec {
            x_axis: node_usize(project, &format!("{profile_prefix}.x_axis"))?,
            y_axis: profile_y_axis,
            pinned: node_usize_array(project, &format!("{profile_prefix}.pinned"))?,
            y_indexes: node_string(project, &format!("{profile_prefix}.y_indexes"))?,
            encoding: read_encoding(project, &format!("{profile_prefix}.encoding"))?,
            resolution_mode: parse_enum(
                &profile_resolution,
                &format!("{profile_prefix}.resolution_mode"),
                ResolutionMode::from_key,
            )?,
            fixed_resolution: node_usize(project, &format!("{profile_prefix}.fixed_resolution"))?,
            logarithmic: node_bool(project, &format!("{profile_prefix}.logarithmic"))?,
            viewport: ProfileViewportSpec {
                x: [
                    node_f64(project, &format!("{profile_viewport_prefix}.x_min"))?,
                    node_f64(project, &format!("{profile_viewport_prefix}.x_max"))?,
                ],
                y: [
                    node_f64(project, &format!("{profile_viewport_prefix}.y_min"))?,
                    node_f64(project, &format!("{profile_viewport_prefix}.y_max"))?,
                ],
                x_inverted: node_bool(project, &format!("{profile_viewport_prefix}.x_inverted"))?,
                invert_value_axis: node_bool(
                    project,
                    &format!("{profile_viewport_prefix}.invert_value_axis"),
                )?,
            },
        };

        let spatial_prefix = format!("{prefix}.spatial_3d");
        let optional_axis = |name: &str| -> Result<Option<usize>, String> {
            let value = node_i64(project, &format!("{spatial_prefix}.{name}"))?;
            match value {
                -1 => Ok(None),
                value if value >= 0 => Ok(Some(value as usize)),
                _ => Err(format!("{spatial_prefix}.{name} must be -1 or nonnegative")),
            }
        };
        let spatial_resolution =
            node_string(project, &format!("{spatial_prefix}.resolution_mode"))?;
        let spatial_projection = node_string(project, &format!("{spatial_prefix}.projection"))?;
        let spatial_3d = Spatial3dRecipeSpec {
            x_axis: node_usize(project, &format!("{spatial_prefix}.x_axis"))?,
            y_axis: optional_axis("y_axis")?,
            z_axis: optional_axis("z_axis")?,
            hidden_axis: optional_axis("hidden_axis")?,
            pinned: node_i64(project, &format!("{spatial_prefix}.pinned"))?,
            crop_start: node_usize_array(project, &format!("{spatial_prefix}.crop_start"))?,
            crop_end: node_usize_array(project, &format!("{spatial_prefix}.crop_end"))?,
            encoding: read_encoding(project, &format!("{spatial_prefix}.encoding"))?,
            resolution_mode: parse_enum(
                &spatial_resolution,
                &format!("{spatial_prefix}.resolution_mode"),
                ResolutionMode::from_key,
            )?,
            fixed_resolution: node_usize(project, &format!("{spatial_prefix}.fixed_resolution"))?,
            opacity: node_f64(project, &format!("{spatial_prefix}.opacity"))?,
            projection: parse_enum(
                &spatial_projection,
                &format!("{spatial_prefix}.projection"),
                parse_projection,
            )?,
            yaw: node_f64(project, &format!("{spatial_prefix}.yaw"))?,
            pitch: node_f64(project, &format!("{spatial_prefix}.pitch"))?,
            roll: node_f64(project, &format!("{spatial_prefix}.roll"))?,
            zoom: node_f64(project, &format!("{spatial_prefix}.zoom"))?,
            pan: [
                node_f64(project, &format!("{spatial_prefix}.pan_x"))?,
                node_f64(project, &format!("{spatial_prefix}.pan_y"))?,
            ],
            range: read_range(project, &format!("{spatial_prefix}.range"))?,
            visibility: read_visibility(project, &format!("{spatial_prefix}.visibility"))?,
        };

        let map_prefix = format!("{prefix}.world_map");
        let world_map = WorldMapRecipeSpec {
            geo: read_geo_spec(project, &map_prefix)?,
            center_longitude: node_f64(project, &format!("{map_prefix}.center_longitude"))?,
            center_latitude: node_f64(project, &format!("{map_prefix}.center_latitude"))?,
        };

        let globe_prefix = format!("{prefix}.globe");
        let globe = GlobeRecipeSpec {
            geo: read_geo_spec(project, &globe_prefix)?,
            yaw: node_f64(project, &format!("{globe_prefix}.yaw"))?,
            pitch: node_f64(project, &format!("{globe_prefix}.pitch"))?,
        };

        let plot_1d = read_plot_spec(project, &format!("{prefix}.plot_1d"))?;

        let recipe = Self {
            format,
            version,
            kind,
            application_version,
            output,
            inputs,
            canvas,
            appearance,
            composition,
            scalar_2d,
            rgb,
            value_comparison,
            profile_1d,
            plot_1d,
            spatial_3d,
            world_map,
            globe,
        };
        recipe.validate()?;
        Ok(recipe)
    }
}

pub(super) fn read_plot_spec(project: &Project, prefix: &str) -> Result<PlotSpec, String> {
    let field = |name: &str| format!("{prefix}.{name}");
    let range = node_f64_array(project, &field("histogram_range"))?;
    let limits = node_f64_array(project, &field("limits"))?;
    let spec = PlotSpec {
        mapping: PlotMapping::from_key(&node_string(project, &field("mapping"))?)
            .ok_or("Invalid plot mapping")?,
        x_mode: PlotXMode::from_key(&node_string(project, &field("x_mode"))?)
            .ok_or("Invalid X mode")?,
        whole_dataset: node_bool(project, &field("whole_dataset"))?,
        axis: node_usize(project, &field("axis"))?,
        pinned: node_usize_array(project, &field("pinned"))?,
        coordinate_pairing: node_bool(project, &field("coordinate_pairing"))?,
        encoding: read_encoding(project, &field("encoding"))?.value_encoding(),
        point_budget: node_usize(project, &field("point_budget"))?,
        bins: node_usize(project, &field("bins"))?,
        histogram_range: if range.is_empty() {
            None
        } else {
            Some(
                range
                    .try_into()
                    .map_err(|_| "plot_1d.histogram_range needs two bounds")?,
            )
        },
        normalization: PlotNormalization::from_key(&node_string(project, &field("normalization"))?)
            .ok_or("Invalid normalization")?,
        logarithmic_x: node_bool(project, &field("logarithmic_x"))?,
        logarithmic_y: node_bool(project, &field("logarithmic_y"))?,
        horizontal: node_bool(project, &field("horizontal"))?,
        bar_width: node_f64(project, &field("bar_width"))?,
        marker_radius: node_f64(project, &field("marker_radius"))? as f32,
        line_width: node_f64(project, &field("line_width"))? as f32,
        limits: if limits.is_empty() {
            None
        } else {
            Some(
                limits
                    .try_into()
                    .map_err(|_| "plot_1d.limits needs four bounds")?,
            )
        },
    };
    spec.validate()?;
    Ok(spec)
}
