//! Analytically known persisted cases for the independent ncdump adapter.
use h5jive_data::*;
use std::path::Path;

fn fixture(path: &Path, arithmetic: bool, right: bool) -> Result<(), String> {
    let mut file = netcdf::create(path).map_err(|e| e.to_string())?;
    for (name, values, units) in [
        ("latitude", [5_i16, 15], "degrees_north"),
        ("longitude", [10_i16, 20], "degrees_east"),
    ] {
        file.add_dimension(name, 2).map_err(|e| e.to_string())?;
        let mut v = file
            .add_variable::<i16>(name, &[name])
            .map_err(|e| e.to_string())?;
        v.put_attribute("units", units).map_err(|e| e.to_string())?;
        v.put_attribute("scale_factor", 0.1_f64)
            .map_err(|e| e.to_string())?;
        v.put_values(&values, ..).map_err(|e| e.to_string())?;
    }
    let mut v = file
        .add_variable::<i16>("values", &["latitude", "longitude"])
        .map_err(|e| e.to_string())?;
    v.put_attribute("units", "m").map_err(|e| e.to_string())?;
    v.put_attribute("standard_name", "height")
        .map_err(|e| e.to_string())?;
    v.set_fill_value(-9_i16).map_err(|e| e.to_string())?;
    let values = if !arithmetic {
        [10_i16, 20, 30, 40]
    } else if right {
        [2; 4]
    } else {
        [-9, 1, 2, 3]
    };
    if arithmetic && !right {
        v.put_attribute("add_offset", -10_f64)
            .map_err(|e| e.to_string())?;
    }
    v.put_values(&values, ..).map_err(|e| e.to_string())?;
    file.close().map_err(|e| e.to_string())
}

pub(super) fn generate(output: &Path) -> Result<(), String> {
    let source = output.join("packed_grid_source.nc");
    fixture(&source, false, false)?;
    let rule = GeolocationRule {
        file_glob: "*.nc".into(),
        latitude: "latitude".into(),
        longitude: "longitude".into(),
        deduce_bounds: true,
        ..Default::default()
    };
    let choice = inspect_subset_product_with_rules(&source, std::slice::from_ref(&rule))?
        .into_iter()
        .find(|c| c.path == "values")
        .ok_or("Synthetic grid missing")?;
    let request = SubsetRequest {
        products: vec![source],
        variables: vec![choice],
        bounds: SubsetBounds {
            west: 0.5,
            east: 2.5,
            south: 0.,
            north: 2.,
        },
        from_date: String::new(),
        through_date: String::new(),
        mode: SubsetMode::Mosaic,
        series_group: String::new(),
        series_dimension: "sample".into(),
        mosaic_method: MosaicMethod::Mean,
        mosaic_sampling: MosaicSampling::FootprintOverlap,
        scan_filter: ScanFilter::Both,
        resolution: 0.5,
        output: output.join("packed_grid_mosaic.nc"),
        geolocation_rules: vec![rule],
    };
    export_subset(&request)?;
    let a = output.join("packed_mask_left.nc");
    let b = output.join("packed_mask_right.nc");
    fixture(&a, true, false)?;
    fixture(&b, true, true)?;
    let request = DatasetOperationRequest {
        mode: ComparisonMode::Physical,
        encoding: ValueEncoding::Physical,
        left_file: a,
        left_path: "/values".into(),
        right: Some((b, "/values".into())),
        operation: DatasetOperation::Sum,
        ranges: vec![],
        destination: DatasetOutputTarget::NewFile(output.join("packed_mask_arithmetic.h5")),
        output_path: "/result".into(),
        chunk_elements: 2,
    };
    execute_dataset_operation(&request)?;
    Ok(())
}
