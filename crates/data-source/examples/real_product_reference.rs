//! Produce deterministic H5Jive statistics and exports for committed real products.
#[path = "real_product_reference/scientific.rs"]
mod scientific;
use h5jive_data::{
    export_subset, inspect_subset_product, File, MosaicMethod, MosaicSampling, ScanFilter,
    SubsetBounds, SubsetMode, SubsetRequest, ValueEncoding,
};
use std::{
    fmt::Write as _,
    path::{Path, PathBuf},
};

fn main() -> Result<(), String> {
    let output_dir = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .ok_or("Usage: real_product_reference <output-directory>")?;
    std::fs::create_dir_all(&output_dir).map_err(|error| error.to_string())?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let era5 = root.join("examples/plugins/spatiotemporal_subset/era5/ERA5_2026_04.nc");
    let gridmet = root.join("examples/climate/tmmn_2025.nc");
    let gome2 = root.join("examples/satellite/gome2_band3_20130106_gome.nc");

    let era5_variables = inspect_subset_product(&era5)?;
    let era5_selected = era5_variables
        .iter()
        .filter(|variable| variable.path == "u10" || variable.path == "v10")
        .cloned()
        .collect::<Vec<_>>();
    if era5_selected.len() != 2 {
        return Err("ERA5 example did not expose u10 and v10".into());
    }
    let gridmet_variables = inspect_subset_product(&gridmet)?;
    let gridmet_selected = gridmet_variables
        .iter()
        .find(|variable| variable.path == "air_temperature")
        .cloned()
        .ok_or("GridMET example did not expose air_temperature")?;
    let gome2_paths = inspect_subset_product(&gome2)?
        .into_iter()
        .map(|variable| variable.path)
        .collect::<Vec<_>>();

    let bounds = SubsetBounds {
        west: 114.0,
        east: 116.0,
        south: 21.0,
        north: 24.0,
    };
    for (name, mode, from_date, through_date, resolution) in [
        (
            "era5_native.nc",
            SubsetMode::Native,
            "2026-04-02",
            "2026-04-02",
            0.5,
        ),
        (
            "era5_series.nc",
            SubsetMode::TimeSeries,
            "2026-04-02",
            "2026-04-02",
            0.5,
        ),
        (
            "era5_mosaic.nc",
            SubsetMode::Mosaic,
            "2026-04-02",
            "2026-04-03",
            0.5,
        ),
    ] {
        export_subset(&SubsetRequest {
            products: vec![era5.clone()],
            variables: era5_selected.clone(),
            bounds,
            from_date: from_date.into(),
            through_date: through_date.into(),
            mode,
            series_group: "combined".into(),
            series_dimension: "product".into(),
            mosaic_method: MosaicMethod::Mean,
            mosaic_sampling: MosaicSampling::Center,
            scan_filter: ScanFilter::Both,
            resolution,
            output: output_dir.join(name),
            geolocation_rules: Vec::new(),
        })?;
    }
    export_subset(&SubsetRequest {
        products: vec![gridmet.clone()],
        variables: vec![gridmet_selected],
        bounds: SubsetBounds {
            west: -105.0,
            east: -104.0,
            south: 40.0,
            north: 41.0,
        },
        from_date: "2025-01-01".into(),
        through_date: "2025-01-02".into(),
        mode: SubsetMode::Native,
        series_group: String::new(),
        series_dimension: "product".into(),
        mosaic_method: MosaicMethod::Mean,
        mosaic_sampling: MosaicSampling::Center,
        scan_filter: ScanFilter::Both,
        resolution: 1.0,
        output: output_dir.join("gridmet_native.nc"),
        geolocation_rules: Vec::new(),
    })?;

    scientific::generate(&output_dir)?;
    let era5_reader = File::open(&era5).map_err(|error| error.to_string())?;
    let gridmet_reader = File::open(&gridmet).map_err(|error| error.to_string())?;
    let mut json = String::from("{\n  \"outputs\": {");
    for (index, name) in [
        "era5_native.nc",
        "era5_series.nc",
        "era5_mosaic.nc",
        "gridmet_native.nc",
    ]
    .iter()
    .enumerate()
    {
        if index > 0 {
            json.push(',');
        }
        let key = name.trim_end_matches(".nc");
        write!(&mut json, "\n    \"{key}\": \"{name}\"").unwrap();
    }
    json.push_str("\n  },\n  \"statistics\": {");
    let mut first_statistic = true;
    for (name, reader, path) in [
        ("era5/u10", &era5_reader, "/u10"),
        ("era5/v10", &era5_reader, "/v10"),
        (
            "gridmet/air_temperature",
            &gridmet_reader,
            "/air_temperature",
        ),
    ] {
        let statistics = reader
            .statistics_with_encoding(path, usize::MAX, ValueEncoding::Physical)
            .map_err(|error| error.to_string())?;
        if !first_statistic {
            json.push(',');
        }
        first_statistic = false;
        write!(&mut json, "\n    \"{name}\": {{").unwrap();
        write!(
            &mut json,
            "\"valid\":{},\"positive\":{},\"zero\":{},\"negative\":{},\"nan\":{},\"positive_infinity\":{},\"negative_infinity\":{},\"fill\":{}",
            statistics.valid,
            statistics.positive,
            statistics.zero,
            statistics.negative,
            statistics.nan,
            statistics.positive_infinity,
            statistics.negative_infinity,
            statistics.fill
        )
        .unwrap();
        for (key, value) in [
            ("min", statistics.min),
            ("max", statistics.max),
            ("mean", statistics.mean),
            ("variance", statistics.variance),
            ("standard_deviation", statistics.standard_deviation),
            ("median", statistics.median),
            ("first_quartile", statistics.first_quartile),
            ("third_quartile", statistics.third_quartile),
        ] {
            write!(&mut json, ",\"{key}\":{}", json_number(value)).unwrap();
        }
        write!(
            &mut json,
            ",\"outliers\":{},\"approximate_quartiles\":{},\"approximate_outliers\":{}}}",
            statistics.outliers, statistics.approximate_quartiles, statistics.approximate_outliers
        )
        .unwrap();
    }
    json.push_str("\n  },\n  \"gome2_variables\": [");
    for (index, path) in gome2_paths.iter().enumerate() {
        if index > 0 {
            json.push(',');
        }
        write!(&mut json, "\"{}\"", path).unwrap();
    }
    json.push_str("]\n}\n");
    std::fs::write(output_dir.join("h5jive_results.json"), json)
        .map_err(|error| error.to_string())?;
    Ok(())
}

fn json_number(value: Option<f64>) -> String {
    match value {
        Some(value) if value.is_finite() => format!("{value:?}"),
        _ => "null".into(),
    }
}
