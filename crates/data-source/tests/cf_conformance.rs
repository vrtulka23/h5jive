//! Named evidence for conformance/standards/cf-1.13 and scientific/numeric.
//! Every fixture is generated locally: tests need no downloaded datasets.
use h5jive_data::{
    cf::{self, time::CfTimeAxis},
    File, ValueEncoding,
};
use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self(std::env::temp_dir().join(format!(
            "h5jive-cf-{}-{}.nc",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )))
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn write_placeholder_standard_name_fixture(
    path: &Path,
    temperature_standard_name: Option<&str>,
    time_start: f64,
) {
    let mut file = netcdf::create(path).unwrap();
    for (name, count) in [("time", 2), ("latitude", 2), ("longitude", 2)] {
        file.add_dimension(name, count).unwrap();
    }
    for (name, units, values) in [
        ("latitude", "degrees_north", vec![10.0, 11.0]),
        ("longitude", "degrees_east", vec![20.0, 21.0]),
    ] {
        let mut coordinate = file.add_variable::<f64>(name, &[name]).unwrap();
        coordinate.put_attribute("units", units).unwrap();
        coordinate
            .put_attribute("standard_name", "unknown")
            .unwrap();
        coordinate.put_values(&values, ..).unwrap();
    }
    let mut time = file.add_variable::<f64>("time", &["time"]).unwrap();
    time.put_attribute("standard_name", "time").unwrap();
    time.put_attribute("units", "days since 2024-01-01 00:00:00")
        .unwrap();
    time.put_values(&[time_start, time_start + 1.0], ..)
        .unwrap();
    for (name, standard_name, values) in [
        (
            "temperature",
            temperature_standard_name,
            vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0],
        ),
        (
            "pressure",
            Some("air_pressure"),
            vec![
                1000.0, 1001.0, 1002.0, 1003.0, 1004.0, 1005.0, 1006.0, 1007.0,
            ],
        ),
    ] {
        let mut variable = file
            .add_variable::<f64>(name, &["time", "latitude", "longitude"])
            .unwrap();
        variable.put_attribute("units", "1").unwrap();
        variable
            .put_attribute("long_name", format!("{name} long name"))
            .unwrap();
        if let Some(standard_name) = standard_name {
            variable
                .put_attribute("standard_name", standard_name)
                .unwrap();
        }
        variable.put_values(&values, ..).unwrap();
    }
}

#[test]
fn cf_exports_drop_placeholder_standard_names() {
    use h5jive_data::*;
    let source = Fixture::new();
    write_placeholder_standard_name_fixture(&source.0, Some(" unknown "), 0.0);
    let discovered = inspect_subset_product(&source.0).unwrap();
    let temperature = discovered
        .iter()
        .find(|variable| variable.path == "temperature")
        .cloned()
        .unwrap();
    let pressure = discovered
        .iter()
        .find(|variable| variable.path == "pressure")
        .cloned()
        .unwrap();
    let requested = vec![temperature.clone(), pressure];
    for mode in [
        SubsetMode::Native,
        SubsetMode::TimeSeries,
        SubsetMode::Mosaic,
    ] {
        let output = Fixture::new();
        export_subset(&SubsetRequest {
            products: vec![source.0.clone()],
            variables: requested.clone(),
            bounds: SubsetBounds {
                west: 19.5,
                east: 21.5,
                south: 9.5,
                north: 11.5,
            },
            from_date: String::new(),
            through_date: String::new(),
            mode,
            series_group: "combined".into(),
            series_dimension: "product".into(),
            mosaic_method: MosaicMethod::Mean,
            mosaic_sampling: MosaicSampling::Center,
            scan_filter: ScanFilter::Both,
            resolution: 1.0,
            output: output.0.clone(),
            geolocation_rules: Vec::new(),
        })
        .unwrap();
        let file = netcdf::open(&output.0).unwrap();
        let prefix = match mode {
            SubsetMode::Native => "product_0000/",
            SubsetMode::TimeSeries => "combined/",
            SubsetMode::Mosaic => "",
        };
        let temperature = file.variable(&format!("{prefix}temperature")).unwrap();
        assert!(temperature.attribute("standard_name").is_none());
        assert_eq!(
            variable_attribute_text(&temperature, "long_name"),
            "temperature long name"
        );
        assert_eq!(variable_attribute_text(&temperature, "units"), "1");
        let pressure = file.variable(&format!("{prefix}pressure")).unwrap();
        assert_eq!(
            variable_attribute_text(&pressure, "standard_name"),
            "air_pressure"
        );
        let latitude = file.variable(&format!("{prefix}latitude")).unwrap();
        assert_eq!(
            variable_attribute_text(&latitude, "standard_name"),
            "latitude"
        );
        let longitude = file.variable(&format!("{prefix}longitude")).unwrap();
        assert_eq!(
            variable_attribute_text(&longitude, "standard_name"),
            "longitude"
        );
    }

    let second = Fixture::new();
    write_placeholder_standard_name_fixture(&second.0, None, 2.0);
    let output = Fixture::new();
    export_subset(&SubsetRequest {
        products: vec![source.0.clone(), second.0.clone()],
        variables: requested,
        bounds: SubsetBounds {
            west: 19.5,
            east: 21.5,
            south: 9.5,
            north: 11.5,
        },
        from_date: String::new(),
        through_date: String::new(),
        mode: SubsetMode::TimeSeries,
        series_group: "combined".into(),
        series_dimension: "product".into(),
        mosaic_method: MosaicMethod::Mean,
        mosaic_sampling: MosaicSampling::Center,
        scan_filter: ScanFilter::Both,
        resolution: 1.0,
        output: output.0.clone(),
        geolocation_rules: Vec::new(),
    })
    .unwrap();
    let file = netcdf::open(&output.0).unwrap();
    assert!(file
        .variable("combined/temperature")
        .unwrap()
        .attribute("standard_name")
        .is_none());
}

#[test]
fn cf_exports_reconcile_crs_ancillary_and_cell_measure_dependencies() {
    use h5jive_data::*;
    let source = Fixture::new();
    {
        let mut file = netcdf::create(&source.0).unwrap();
        for (name, count) in [("record", 1), ("row", 2), ("column", 2)] {
            file.add_dimension(name, count).unwrap();
        }
        file.add_group("nav").unwrap();
        file.add_group("obs").unwrap();
        for (name, dim, units) in [
            ("nav/y", "row", "degrees_north"),
            ("nav/x", "column", "degrees_east"),
        ] {
            let mut v = file.add_variable::<f64>(name, &[dim]).unwrap();
            v.put_attribute("units", units).unwrap();
            v.put_values(&[0.0, 1.0], ..).unwrap();
        }
        let mut time = file.add_variable::<f64>("obs_time", &["record"]).unwrap();
        time.put_attribute("standard_name", "time").unwrap();
        time.put_attribute("units", "days since 2000-01-01")
            .unwrap();
        time.put_values(&[0.0], ..).unwrap();
        let mut crs = file.add_variable::<i32>("crs", &[]).unwrap();
        crs.put_attribute("grid_mapping_name", "latitude_longitude")
            .unwrap();
        crs.put_attribute("earth_radius", 6371000.0).unwrap();
        for name in ["v", "qa", "cell_area"] {
            let mut v = file
                .add_variable::<f64>(&format!("obs/{name}"), &["record", "row", "column"])
                .unwrap();
            v.put_attribute("coordinates", "/nav/y /nav/x /obs_time")
                .unwrap();
            v.put_values(&[1.0, 2.0, 3.0, 4.0], ..).unwrap();
            if name == "v" {
                v.put_attribute("grid_mapping", "/crs").unwrap();
                v.put_attribute("ancillary_variables", "qa").unwrap();
                v.put_attribute("cell_measures", "area: cell_area").unwrap();
            }
        }
    }
    let variable = inspect_subset_product(&source.0)
        .unwrap()
        .into_iter()
        .find(|v| v.path == "obs/v")
        .unwrap();
    assert_eq!(variable.time.as_deref(), Some("obs_time"));
    for mode in [
        SubsetMode::Native,
        SubsetMode::TimeSeries,
        SubsetMode::Mosaic,
    ] {
        let output = Fixture::new();
        export_subset(&SubsetRequest {
            products: vec![source.0.clone()],
            variables: vec![variable.clone()],
            bounds: SubsetBounds {
                west: -0.5,
                east: 1.5,
                south: -0.5,
                north: 1.5,
            },
            from_date: String::new(),
            through_date: String::new(),
            mode,
            series_group: "combined".into(),
            series_dimension: "product".into(),
            mosaic_method: MosaicMethod::Mean,
            mosaic_sampling: MosaicSampling::Center,
            scan_filter: ScanFilter::Both,
            resolution: 1.0,
            output: output.0.clone(),
            geolocation_rules: Vec::new(),
        })
        .unwrap();
        let file = netcdf::open(&output.0).unwrap();
        let prefix = match mode {
            SubsetMode::Native => "product_0000/",
            SubsetMode::TimeSeries => "combined/",
            SubsetMode::Mosaic => "",
        };
        let field = file.variable(&format!("{prefix}v")).unwrap();
        if mode == SubsetMode::Mosaic {
            assert!(field.attribute("grid_mapping").is_none());
            assert!(field.attribute("cell_measures").is_none());
            assert_eq!(
                field
                    .attribute_value("ancillary_variables")
                    .unwrap()
                    .unwrap(),
                netcdf::AttributeValue::Str("v_count".into())
            );
        } else {
            for name in ["qa", "cell_area", "crs"] {
                assert!(file.variable(&format!("{prefix}{name}")).is_some());
            }
            assert_eq!(
                field.attribute_value("grid_mapping").unwrap().unwrap(),
                netcdf::AttributeValue::Str("crs".into())
            );
            assert_eq!(
                field.attribute_value("cell_measures").unwrap().unwrap(),
                netcdf::AttributeValue::Str("area: cell_area".into())
            );
            assert_eq!(
                file.variable(&format!("{prefix}crs"))
                    .unwrap()
                    .attribute_value("earth_radius")
                    .unwrap()
                    .unwrap(),
                netcdf::AttributeValue::Double(6371000.0)
            );
        }
    }
    // A reference to an absent object is rejected before publication.
    {
        let mut file = netcdf::append(&source.0).unwrap();
        file.variable_mut("obs/v")
            .unwrap()
            .put_attribute("ancillary_variables", "missing_quality")
            .unwrap();
    }
    let output = Fixture::new();
    let error = export_subset(&SubsetRequest {
        products: vec![source.0.clone()],
        variables: vec![variable],
        bounds: SubsetBounds {
            west: -0.5,
            east: 1.5,
            south: -0.5,
            north: 1.5,
        },
        from_date: String::new(),
        through_date: String::new(),
        mode: SubsetMode::Native,
        series_group: String::new(),
        series_dimension: "product".into(),
        mosaic_method: MosaicMethod::Mean,
        mosaic_sampling: MosaicSampling::Center,
        scan_filter: ScanFilter::Both,
        resolution: 1.0,
        output: output.0.clone(),
        geolocation_rules: Vec::new(),
    })
    .unwrap_err();
    assert!(error.contains("missing_quality"));
    assert!(!output.0.exists());
}

#[test]
fn cf_exports_preserve_unit_length_grid_mapping_containers() {
    use h5jive_data::*;
    let source = Fixture::new();
    {
        let mut file = netcdf::create(&source.0).unwrap();
        for (name, length) in [("row", 2), ("column", 2), ("crs", 1)] {
            file.add_dimension(name, length).unwrap();
        }
        for (name, dim, units) in [
            ("latitude", "row", "degrees_north"),
            ("longitude", "column", "degrees_east"),
        ] {
            let mut coordinate = file.add_variable::<f64>(name, &[dim]).unwrap();
            coordinate.put_attribute("units", units).unwrap();
            coordinate.put_values(&[0.0, 1.0], ..).unwrap();
        }
        let mut crs = file.add_variable::<u16>("crs", &["crs"]).unwrap();
        crs.put_attribute("grid_mapping_name", "latitude_longitude")
            .unwrap();
        crs.put_attribute("earth_radius", 6371000.0).unwrap();
        crs.put_values(&[0], ..).unwrap();
        let mut field = file
            .add_variable::<f64>("temperature", &["row", "column"])
            .unwrap();
        field.put_attribute("units", "K").unwrap();
        field.put_attribute("grid_mapping", "crs").unwrap();
        field.put_values(&[1.0, 2.0, 3.0, 4.0], ..).unwrap();
    }
    let variable = inspect_subset_product(&source.0)
        .unwrap()
        .into_iter()
        .find(|variable| variable.path == "temperature")
        .unwrap();
    for mode in [SubsetMode::Native, SubsetMode::TimeSeries] {
        let output = Fixture::new();
        export_subset(&SubsetRequest {
            products: vec![source.0.clone()],
            variables: vec![variable.clone()],
            bounds: SubsetBounds {
                west: -0.5,
                east: 1.5,
                south: -0.5,
                north: 1.5,
            },
            from_date: String::new(),
            through_date: String::new(),
            mode,
            series_group: "combined".into(),
            series_dimension: "product".into(),
            mosaic_method: MosaicMethod::Mean,
            mosaic_sampling: MosaicSampling::Center,
            scan_filter: ScanFilter::Both,
            resolution: 1.0,
            output: output.0.clone(),
            geolocation_rules: Vec::new(),
        })
        .unwrap();
        let file = netcdf::open(&output.0).unwrap();
        let prefix = match mode {
            SubsetMode::Native => "product_0000/",
            SubsetMode::TimeSeries => "combined/",
            SubsetMode::Mosaic => "",
        };
        let crs = file.variable(&format!("{prefix}crs")).unwrap();
        assert!(crs.dimensions().is_empty());
        assert_eq!(
            crs.attribute_value("earth_radius").unwrap().unwrap(),
            netcdf::AttributeValue::Double(6371000.0)
        );
        let field = file.variable(&format!("{prefix}temperature")).unwrap();
        assert_eq!(
            field.attribute_value("grid_mapping").unwrap().unwrap(),
            netcdf::AttributeValue::Str("crs".into())
        );
    }
}

#[test]
fn cf_generic_dimension_coordinates_take_precedence_over_dipl_fallback() {
    use h5jive_data::*;
    let source = Fixture::new();
    {
        let mut file = netcdf::create(&source.0).unwrap();
        file.add_dimension("north", 2).unwrap();
        file.add_dimension("east", 2).unwrap();
        for (name, units) in [("north", "degrees_north"), ("east", "degrees_east")] {
            let mut v = file.add_variable::<f64>(name, &[name]).unwrap();
            v.put_attribute("units", units).unwrap();
            v.put_values(&[0.0, 1.0], ..).unwrap();
        }
        file.add_variable::<f64>("v", &["north", "east"])
            .unwrap()
            .put_values(&[1.0; 4], ..)
            .unwrap();
    }
    let rule = GeolocationRule {
        file_glob: "*".into(),
        latitude: "wrong_latitude".into(),
        longitude: "wrong_longitude".into(),
        ..GeolocationRule::default()
    };
    let reader = File::open(&source.0).unwrap();
    let geo = reader
        .geolocation_with_rules("/v", &[rule.clone()])
        .unwrap()
        .unwrap();
    assert_eq!(
        (geo.latitude.as_str(), geo.longitude.as_str()),
        ("/north", "/east")
    );
    let variables = inspect_subset_product_with_rules(&source.0, &[rule]).unwrap();
    assert!(variables
        .iter()
        .any(|v| v.path == "v" && v.latitude == "north" && v.longitude == "east"));
}

fn numeric_file(path: &Path, attributes: impl FnOnce(&mut netcdf::VariableMut<'_>)) {
    let mut file = netcdf::create(path).unwrap();
    file.add_dimension("x", 5).unwrap();
    let mut variable = file.add_variable::<i16>("v", &["x"]).unwrap();
    attributes(&mut variable);
    variable.put_values(&[-9_i16, -8, 1, 2, 51], ..).unwrap();
    drop(variable);
    file.close().unwrap();
}

#[test]
fn cf_numeric_masks_before_unpacking_and_excludes_all_markers() {
    let fixture = Fixture::new();
    numeric_file(&fixture.0, |v| {
        v.put_attribute("missing_value", vec![-9_i16, -8]).unwrap();
        v.put_attribute("valid_range", vec![0_i16, 50]).unwrap();
        v.put_attribute("scale_factor", -2.0_f64).unwrap();
        v.put_attribute("add_offset", 20.0_f64).unwrap();
    });
    let file = File::open(&fixture.0).unwrap();
    let region = file
        .cf_region_with_encoding("/v", &[0], &[5], ValueEncoding::Physical)
        .unwrap();
    assert_eq!(region.missing, [true, true, false, false, true]);
    assert_eq!(region.values, [-9.0, -8.0, 18.0, 16.0, 51.0]);
    let statistics = file
        .statistics_with_encoding("/v", 100, ValueEncoding::Physical)
        .unwrap();
    assert_eq!((statistics.valid, statistics.fill), (2, 3));
    assert_eq!(statistics.mean, Some(17.0));
}

#[test]
fn cf_numeric_rejects_conflicting_or_malformed_validity_attributes() {
    for variant in 0..4 {
        let fixture = Fixture::new();
        numeric_file(&fixture.0, |v| match variant {
            0 => {
                v.put_attribute("valid_range", vec![0_i16, 50]).unwrap();
                v.put_attribute("valid_min", 0_i16).unwrap();
            }
            1 => {
                v.put_attribute("valid_range", vec![50_i16, 0]).unwrap();
            }
            2 => {
                v.put_attribute("valid_range", vec![0_i16, 10, 50]).unwrap();
            }
            _ => {
                v.put_attribute("scale_factor", vec![1.0_f64, 2.0]).unwrap();
            }
        });
        let file = File::open(&fixture.0).unwrap();
        assert!(file
            .cf_region_with_encoding("/v", &[0], &[5], ValueEncoding::Physical)
            .is_err());
    }
}

#[test]
fn scientific_validity_mask_survives_decoded_fill_collision() {
    let fixture = Fixture::new();
    {
        let mut file = netcdf::create(&fixture.0).unwrap();
        file.add_dimension("x", 3).unwrap();
        let mut v = file.add_variable::<i16>("v", &["x"]).unwrap();
        v.put_attribute("_FillValue", -9_i16).unwrap();
        v.put_attribute("add_offset", -10.0_f64).unwrap();
        v.put_values(&[-9_i16, 1, 2], ..).unwrap();
    }
    let file = File::open(&fixture.0).unwrap();
    let region = file
        .cf_region_with_encoding("/v", &[0], &[3], ValueEncoding::Physical)
        .unwrap();
    assert_eq!(region.values, [-9.0, -9.0, -8.0]);
    assert_eq!(region.missing, [true, false, false]);
    let statistics = file
        .statistics_with_encoding("/v", 100, ValueEncoding::Physical)
        .unwrap();
    assert_eq!((statistics.valid, statistics.fill), (2, 1));
    assert_eq!(statistics.mean, Some(-8.5));
}

#[test]
fn cf_calendar_dates_keep_their_calendar_and_reform_rules() {
    let cases = [
        ("standard", "days since 1582-10-04", 1.0, (1582, 10, 15)),
        (
            "proleptic_gregorian",
            "days since 1582-10-04",
            1.0,
            (1582, 10, 5),
        ),
        ("julian", "days since 1900-02-28", 1.0, (1900, 2, 29)),
        ("standard", "days since 1900-02-28", 1.0, (1900, 3, 1)),
        ("365_day", "days since 2000-02-28", 1.0, (2000, 3, 1)),
        ("366_day", "days since 2001-02-28", 1.0, (2001, 2, 29)),
        ("360_day", "days since 2001-02-28", 2.0, (2001, 2, 30)),
    ];
    for (calendar, units, value, expected) in cases {
        let axis = CfTimeAxis::parse(units, calendar).unwrap();
        let date = axis.decode(value).unwrap();
        assert_eq!((date.year, date.month, date.day), expected);
        assert_eq!(
            axis.epoch_seconds(value).unwrap() - axis.epoch_seconds(0.0).unwrap(),
            value * 86400.0
        );
    }
    assert!(CfTimeAxis::parse("days since 1582-10-10", "standard").is_err());
}

#[test]
fn cf_calendar_date_filters_support_model_dates_and_reject_unknown_calendars() {
    let axis = CfTimeAxis::parse("days since 2001-02-28", "360_day").unwrap();
    assert_eq!(
        axis.date_limit("2001-02-30").unwrap(),
        axis.epoch_seconds(2.0).unwrap()
    );
    assert!(CfTimeAxis::parse("days since 2001-01-01", "noleap")
        .unwrap()
        .date_limit("2001-02-29")
        .is_err());
    assert!(CfTimeAxis::parse("days since 2001-01-01", "custom_unknown").is_err());
    assert_eq!(
        h5jive_data::cf::time::calendar_name("gregorian").unwrap(),
        "standard"
    );
    assert_eq!(
        h5jive_data::cf::time::calendar_name("noleap").unwrap(),
        "365_day"
    );
}

#[test]
fn cf_time_reference_offsets_preserve_named_calendar_boundaries() {
    for (calendar, units, expected) in [
        (
            "standard",
            "seconds since 2000-01-01 00:00:00 +02:30",
            (1999, 12, 31, 21, 30),
        ),
        (
            "standard",
            "seconds since 2000-01-01T23:00:00-3:30",
            (2000, 1, 2, 2, 30),
        ),
        (
            "standard",
            "hours since 2000-01-01 00:00:00 -6",
            (2000, 1, 1, 6, 0),
        ),
        (
            "standard",
            "days since 1582-10-15 00:00:00 +1",
            (1582, 10, 4, 23, 0),
        ),
        (
            "360_day",
            "seconds since 2001-03-01 00:00:00 +1",
            (2001, 2, 30, 23, 0),
        ),
        (
            "365_day",
            "seconds since 2000-03-01 00:00:00 +1",
            (2000, 2, 28, 23, 0),
        ),
        (
            "366_day",
            "seconds since 2001-03-01 00:00:00 +1",
            (2001, 2, 29, 23, 0),
        ),
        (
            "julian",
            "seconds since 1900-03-01 00:00:00 +1",
            (1900, 2, 29, 23, 0),
        ),
    ] {
        let axis = CfTimeAxis::parse(units, calendar).unwrap();
        let date = axis.decode(0.0).unwrap();
        assert_eq!(
            (date.year, date.month, date.day, date.hour, date.minute),
            expected
        );
        assert_eq!(axis.calendar(), calendar);
    }
    for zone in ["Z", " Z", "+0", " +00:00"] {
        let axis = CfTimeAxis::parse(
            &format!("seconds since 2000-01-01 00:00:00{zone}"),
            "standard",
        )
        .unwrap();
        assert_eq!(axis.decode(0.25).unwrap().nanosecond, 250_000_000);
    }
    let axis = CfTimeAxis::parse("months since 2001-03-01 00:00:00 +1", "360_day").unwrap();
    let date = axis.decode(1.0).unwrap();
    assert_eq!((date.month, date.day, date.hour), (3, 30, 23));
}

#[test]
fn cf_time_milliseconds_preserve_fractional_offsets_and_units() {
    for unit in ["ms", "millisecond", "milliseconds"] {
        let axis =
            CfTimeAxis::parse(&format!("{unit} since 2001-02-28 23:59:59Z"), "standard").unwrap();
        let date = axis.decode(1001.0).unwrap();
        assert_eq!(
            (
                date.month,
                date.day,
                date.hour,
                date.second,
                date.nanosecond
            ),
            (3, 1, 0, 0, 1_000_000)
        );
        let before = axis.decode(-0.125).unwrap();
        assert_eq!((before.second, before.nanosecond), (58, 999_875_000));
        assert!(
            (axis.epoch_seconds(1000.0).unwrap() - axis.epoch_seconds(0.0).unwrap() - 1.0).abs()
                < 1e-9
        );
        assert!(axis.decode(f64::NAN).is_err());
        assert!(axis.decode(f64::INFINITY).is_err());
        assert!(axis.decode(f64::NEG_INFINITY).is_err());
    }
}

#[test]
fn cf_time_reference_normalization_rejects_malformed_offsets() {
    for unit in ["Ms", "MS"] {
        assert!(CfTimeAxis::parse(&format!("{unit} since 2000-01-01"), "standard").is_err());
    }
    for suffix in [
        "+24", "-24:00", "+2:60", "+2:3", "+2:", "+2:00:00", "+0230", "-0", "+x", "+2 :30",
    ] {
        assert!(
            CfTimeAxis::parse(
                &format!("seconds since 2000-01-01 00:00:00 {suffix}"),
                "standard"
            )
            .is_err(),
            "accepted {suffix}"
        );
    }
    for epoch in ["2000-01-01Z", "2000-01-01 +2", "1582-10-10 00:00:00Z"] {
        assert!(CfTimeAxis::parse(&format!("seconds since {epoch}"), "standard").is_err());
    }
}

#[test]
fn cf_references_obey_group_scope_and_explicit_paths() {
    let variables = ["/lat", "/g/lat", "/g/nested/v", "/other/lon"];
    let resolve = |source, name| cf::resolve_reference(source, name, |p| variables.contains(&p));
    assert_eq!(resolve("/g/nested/v", "lat").unwrap(), "/g/lat");
    assert_eq!(
        resolve("/g/nested/v", "../../../lat").unwrap_err(),
        "CF reference escapes the root group"
    );
    assert_eq!(
        resolve("/g/nested/v", "../../other/lon").unwrap(),
        "/other/lon"
    );
    assert_eq!(resolve("/g/nested/v", "/lat").unwrap(), "/lat");
    assert!(resolve("/g/nested/v", "lat lon").is_err());
    assert!(resolve("/g/nested/v", "missing").is_err());
}

#[test]
fn cf_geographic_unit_aliases_do_not_turn_rotated_axes_into_geographic_axes() {
    use h5jive_data::{geographic_coordinate_role, CoordinateRole};
    for units in [
        "degrees_north",
        "degree_north",
        "degree_N",
        "degrees_N",
        "degreeN",
        "degreesN",
    ] {
        assert_eq!(
            geographic_coordinate_role("unusual", "", units),
            Some(CoordinateRole::Latitude)
        );
    }
    for units in [
        "degrees_east",
        "degree_east",
        "degree_E",
        "degrees_E",
        "degreeE",
        "degreesE",
    ] {
        assert_eq!(
            geographic_coordinate_role("unusual", "", units),
            Some(CoordinateRole::Longitude)
        );
    }
    assert_eq!(
        geographic_coordinate_role("grid_latitude", "grid_latitude", "degrees"),
        None
    );
    assert_eq!(
        geographic_coordinate_role("grid_longitude", "grid_longitude", "degrees"),
        None
    );
}

#[test]
fn cf_projected_grid_mapping_geolocates_transverse_mercator_axes() {
    let source = Fixture::new();
    let wkt = "PROJCS[\"WGS 84 / UTM zone 16N\",GEOGCS[\"WGS 84\",DATUM[\"WGS_1984\",SPHEROID[\"WGS 84\",6378137,298.257223563,AUTHORITY[\"EPSG\",\"7030\"]],AUTHORITY[\"EPSG\",\"6326\"]],PRIMEM[\"Greenwich\",0,AUTHORITY[\"EPSG\",\"8901\"]],UNIT[\"degree\",0.0174532925199433,AUTHORITY[\"EPSG\",\"9122\"]],AUTHORITY[\"EPSG\",\"4326\"]],PROJECTION[\"Transverse_Mercator\"],PARAMETER[\"latitude_of_origin\",0],PARAMETER[\"central_meridian\",-87],PARAMETER[\"scale_factor\",0.9996],PARAMETER[\"false_easting\",500000],PARAMETER[\"false_northing\",0],UNIT[\"metre\",1,AUTHORITY[\"EPSG\",\"9001\"]],AXIS[\"Easting\",EAST],AXIS[\"Northing\",NORTH],AUTHORITY[\"EPSG\",\"32616\"]]";
    assert!(wkt.len() > 256);
    {
        let mut file = netcdf::create(&source.0).unwrap();
        file.add_dimension("northing", 3).unwrap();
        file.add_dimension("easting", 4).unwrap();
        let mut easting = file.add_variable::<f64>("easting", &["easting"]).unwrap();
        easting
            .put_attribute("standard_name", "projection_x_coordinate")
            .unwrap();
        easting.put_attribute("units", "m").unwrap();
        easting
            .put_values(&[876_664.71, 876_668.21, 876_671.71, 876_675.21], ..)
            .unwrap();
        let mut northing = file.add_variable::<f64>("northing", &["northing"]).unwrap();
        northing
            .put_attribute("standard_name", "projection_y_coordinate")
            .unwrap();
        northing.put_attribute("units", "m").unwrap();
        northing
            .put_values(&[997_312.60, 997_309.10, 997_305.60], ..)
            .unwrap();
        let mut crs = file.add_variable::<u8>("crs", &[]).unwrap();
        crs.put_attribute("grid_mapping_name", "transverse_mercator")
            .unwrap();
        crs.put_attribute("crs_wkt", wkt).unwrap();
        let mut reflectance = file
            .add_variable::<f32>("reflectance", &["northing", "easting"])
            .unwrap();
        reflectance.put_attribute("grid_mapping", "crs").unwrap();
        reflectance.put_values(&[1.0_f32; 12], ..).unwrap();
    }
    let file = File::open(&source.0).unwrap();
    let attributes = file.attributes("/crs").unwrap();
    let crs_wkt = attributes
        .iter()
        .find(|attribute| attribute.name == "crs_wkt")
        .unwrap();
    assert_eq!(crs_wkt.value, wkt);
    let geolocation = file.geolocation("/reflectance").unwrap().unwrap();
    assert!(geolocation.is_projected());
    assert!(geolocation.latitude.is_empty());
    assert!(geolocation.longitude.is_empty());
    let projected = geolocation.projected.unwrap();
    assert_eq!(projected.x, "/easting");
    assert_eq!(projected.y, "/northing");
    assert_eq!(projected.crs.epsg, Some(32_616));
    let (longitude, latitude) = projected
        .crs
        .inverse(876_664.710_270_299, 997_312.603_863_199)
        .unwrap();
    assert!((longitude - -83.574_990_953_408_39).abs() < 1e-8);
    assert!((latitude - 9.006_299_716_519_583).abs() < 1e-8);

    let parameter_source = Fixture::new();
    {
        let mut file = netcdf::create(&parameter_source.0).unwrap();
        file.add_dimension("northing", 3).unwrap();
        file.add_dimension("easting", 4).unwrap();
        let mut easting = file.add_variable::<f64>("easting", &["easting"]).unwrap();
        easting
            .put_attribute("standard_name", "projection_x_coordinate")
            .unwrap();
        easting.put_attribute("units", "m").unwrap();
        easting
            .put_values(&[876_664.71, 876_668.21, 876_671.71, 876_675.21], ..)
            .unwrap();
        let mut northing = file.add_variable::<f64>("northing", &["northing"]).unwrap();
        northing
            .put_attribute("standard_name", "projection_y_coordinate")
            .unwrap();
        northing.put_attribute("units", "m").unwrap();
        northing
            .put_values(&[997_312.60, 997_309.10, 997_305.60], ..)
            .unwrap();
        let mut crs = file.add_variable::<u8>("crs", &[]).unwrap();
        crs.put_attribute("grid_mapping_name", "transverse_mercator")
            .unwrap();
        crs.put_attribute("latitude_of_projection_origin", 0.0)
            .unwrap();
        crs.put_attribute("longitude_of_central_meridian", -87.0)
            .unwrap();
        crs.put_attribute("scale_factor_at_central_meridian", 0.9996)
            .unwrap();
        crs.put_attribute("false_easting", 500_000.0).unwrap();
        crs.put_attribute("false_northing", 0.0).unwrap();
        let mut reflectance = file
            .add_variable::<f32>("reflectance", &["northing", "easting"])
            .unwrap();
        reflectance.put_attribute("grid_mapping", "crs").unwrap();
        reflectance.put_values(&[1.0_f32; 12], ..).unwrap();
    }
    let file = File::open(&parameter_source.0).unwrap();
    let projected = file
        .geolocation("/reflectance")
        .unwrap()
        .unwrap()
        .projected
        .unwrap();
    assert_eq!(projected.crs.name, "Transverse Mercator");
    assert_eq!(projected.crs.epsg, None);
    let (longitude, latitude) = projected
        .crs
        .inverse(876_664.710_270_299, 997_312.603_863_199)
        .unwrap();
    assert!((longitude - -83.574_990_953_408_39).abs() < 1e-8);
    assert!((latitude - 9.006_299_716_519_583).abs() < 1e-8);
}

#[test]
fn cf_projected_geolocation_normalizes_units_and_rejects_unsupported_crs() {
    for (x_units, y_units, scale, accepted) in [
        ("m", "m", 1.0, true),
        ("km", "m", 1000.0, true),
        ("feet", "m", 1.0, false),
        ("m", "degrees_north", 1.0, false),
        ("", "m", 1.0, false),
    ] {
        let source = Fixture::new();
        {
            let mut file = netcdf::create(&source.0).unwrap();
            for (name, standard_name, units, values) in [
                (
                    "x",
                    "projection_x_coordinate",
                    x_units,
                    [876_664.71 / scale, 876_668.21 / scale],
                ),
                (
                    "y",
                    "projection_y_coordinate",
                    y_units,
                    [997_312.60, 997_309.10],
                ),
            ] {
                file.add_dimension(name, 2).unwrap();
                let mut axis = file.add_variable::<f64>(name, &[name]).unwrap();
                axis.put_attribute("standard_name", standard_name).unwrap();
                if !units.is_empty() {
                    axis.put_attribute("units", units).unwrap();
                }
                axis.put_values(&values, ..).unwrap();
            }
            let mut crs = file.add_variable::<u8>("crs", &[]).unwrap();
            crs.put_attribute("grid_mapping_name", "transverse_mercator")
                .unwrap();
            crs.put_attribute("longitude_of_central_meridian", -87.0)
                .unwrap();
            crs.put_attribute("scale_factor_at_central_meridian", 0.9996)
                .unwrap();
            // CF offsets have the units of the corresponding coordinate axis.
            crs.put_attribute("false_easting", 500_000.0 / scale)
                .unwrap();
            let mut data = file.add_variable::<f32>("values", &["y", "x"]).unwrap();
            data.put_attribute("grid_mapping", "crs").unwrap();
            data.put_values(&[1.0; 4], ..).unwrap();
        }
        {
            let file = File::open(&source.0).unwrap();
            let geo = file.geolocation("/values").unwrap();
            assert_eq!(geo.is_some(), accepted, "x={x_units:?}, y={y_units:?}");
            if let Some(geo) = geo {
                let projected = geo.projected.unwrap();
                let (longitude, latitude) =
                    projected.inverse(876_664.71 / scale, 997_312.60).unwrap();
                assert!((longitude + 83.574_990_956_191_93).abs() < 1e-8);
                assert!((latitude - 9.006_299_681_662_291).abs() < 1e-8);
            }
        }
        if accepted {
            let mut file = netcdf::append(&source.0).unwrap();
            file.variable_mut("crs")
                .unwrap()
                .put_attribute("horizontal_datum_name", "North American Datum 1927")
                .unwrap();
            drop(file);
            assert!(File::open(&source.0)
                .unwrap()
                .geolocation("/values")
                .unwrap()
                .is_none());
            let mut file = netcdf::append(&source.0).unwrap();
            let mut crs = file.variable_mut("crs").unwrap();
            crs.put_attribute("horizontal_datum_name", "WGS 84")
                .unwrap();
            crs.put_attribute("crs_wkt", "PROJCS[\"NAD27 / UTM zone 16N\",GEOGCS[\"NAD27\",DATUM[\"North_American_Datum_1927\",SPHEROID[\"Clarke 1866\",6378206.4,294.9786982138982]],UNIT[\"degree\",0.0174532925199433]],PROJECTION[\"Transverse_Mercator\"],PARAMETER[\"central_meridian\",-87],UNIT[\"metre\",1]]").unwrap();
            drop(file);
            // Valid CF numeric parameters alongside the WKT must not bypass
            // rejection of the declared unsupported datum.
            assert!(File::open(&source.0)
                .unwrap()
                .geolocation("/values")
                .unwrap()
                .is_none());
        }
    }
}

#[test]
fn cf_native_and_series_exports_exclude_vector_missing_values_and_keep_model_calendar() {
    use h5jive_data::*;
    let source = Fixture::new();
    {
        let mut file = netcdf::create(&source.0).unwrap();
        for (name, count) in [("time", 3), ("latitude", 1), ("longitude", 5)] {
            file.add_dimension(name, count).unwrap();
        }
        let mut time = file.add_variable::<f64>("time", &["time"]).unwrap();
        time.put_attribute("units", "days since 2001-02-28")
            .unwrap();
        time.put_attribute("calendar", "360_day").unwrap();
        time.put_values(&[0.0, 1.0, 2.0], ..).unwrap();
        for (name, units, values) in [
            ("latitude", "degree_N", vec![0.0]),
            ("longitude", "degree_E", vec![-0.8, -0.4, 0.0, 0.4, 0.8]),
        ] {
            let mut v = file.add_variable::<f64>(name, &[name]).unwrap();
            v.put_attribute("units", units).unwrap();
            v.put_values(&values, ..).unwrap();
        }
        let mut v = file
            .add_variable::<i16>("v", &["time", "latitude", "longitude"])
            .unwrap();
        v.put_attribute("coordinates", "latitude longitude")
            .unwrap();
        v.put_attribute("missing_value", vec![-9_i16, -8]).unwrap();
        v.put_attribute("valid_range", vec![0_i16, 50]).unwrap();
        v.put_values(&[-9_i16, -8, 1, 2, 51].repeat(3), ..).unwrap();
    }
    let variable = inspect_subset_product(&source.0)
        .unwrap()
        .into_iter()
        .find(|v| v.path == "v")
        .unwrap();
    for mode in [SubsetMode::Native, SubsetMode::TimeSeries] {
        let output = Fixture::new();
        export_subset(&SubsetRequest {
            products: vec![source.0.clone()],
            variables: vec![variable.clone()],
            bounds: SubsetBounds {
                west: -1.0,
                east: 1.0,
                south: -1.0,
                north: 1.0,
            },
            from_date: "2001-02-30".into(),
            through_date: "2001-02-30".into(),
            mode,
            series_group: String::new(),
            series_dimension: "product".into(),
            mosaic_method: MosaicMethod::Mean,
            mosaic_sampling: MosaicSampling::Center,
            scan_filter: ScanFilter::Both,
            resolution: 1.0,
            output: output.0.clone(),
            geolocation_rules: Vec::new(),
        })
        .unwrap();
        let file = netcdf::open(&output.0).unwrap();
        let prefix = if mode == SubsetMode::Native {
            "product_0000/"
        } else {
            ""
        };
        let values = file
            .variable(&format!("{prefix}v"))
            .unwrap()
            .get_values::<f64, _>(..)
            .unwrap();
        assert_eq!(values.len(), 5);
        assert!(values[0].is_nan() && values[1].is_nan() && values[4].is_nan());
        assert_eq!(&values[2..4], &[1.0, 2.0]);
        let time = file.variable(&format!("{prefix}time")).unwrap();
        let calendar = time.attribute_value("calendar").unwrap().unwrap();
        assert_eq!(calendar, netcdf::AttributeValue::Str("360_day".into()));
    }
}

#[test]
fn cf_netcdf_default_fill_and_implicit_limits_respect_storage_precision() {
    for options in [netcdf::Options::empty(), netcdf::Options::NETCDF4] {
        let fixture = Fixture::new();
        let fill = netcdf_sys::NC_FILL_FLOAT;
        {
            let mut file = netcdf::create_with(&fixture.0, options).unwrap();
            file.add_dimension("x", 4).unwrap();
            file.add_variable::<f32>("v", &["x"]).unwrap();
            file.add_variable::<i8>("bytes", &["x"]).unwrap();
            file.enddef().unwrap();
            file.variable_mut("v")
                .unwrap()
                .put_values(
                    &[1.0, fill.next_down().next_down(), fill.next_down(), fill],
                    ..,
                )
                .unwrap();
            file.variable_mut("bytes")
                .unwrap()
                .put_values(&[-128_i8, -127, 0, 127], ..)
                .unwrap();
        }
        let file = File::open(&fixture.0).unwrap();
        assert_eq!(
            file.cf_region_with_encoding("/v", &[0], &[4], ValueEncoding::Stored)
                .unwrap()
                .missing,
            [false, false, true, true]
        );
        assert_eq!(
            file.cf_region_with_encoding("/bytes", &[0], &[4], ValueEncoding::Stored)
                .unwrap()
                .missing,
            [false; 4]
        );
    }
    // A plain HDF5 float with the same numbers has no implicit NetCDF rules.
    let fixture = Fixture::new();
    {
        let file = hdf5_metno::File::create(&fixture.0).unwrap();
        file.new_dataset_builder()
            .with_data(&[netcdf_sys::NC_FILL_FLOAT])
            .create("v")
            .unwrap();
    }
    let file = File::open(&fixture.0).unwrap();
    assert_eq!(
        file.cf_region_with_encoding("/v", &[0], &[1], ValueEncoding::Stored)
            .unwrap()
            .missing,
        [false]
    );
}

#[test]
fn cf_explicit_integer_fill_defines_implicit_range_unless_limits_are_declared() {
    for (fill, samples, expected) in [
        (99_i16, [97, 98, 99, 100], [false, false, true, true]),
        (-99, [-100, -99, -98, -97], [true, true, false, false]),
    ] {
        for explicit_range in [false, true] {
            let fixture = Fixture::new();
            {
                let mut file = netcdf::create(&fixture.0).unwrap();
                file.add_dimension("x", 4).unwrap();
                let mut v = file.add_variable::<i16>("v", &["x"]).unwrap();
                v.set_fill_value(fill).unwrap();
                if explicit_range {
                    v.put_attribute("valid_range", vec![-100_i16, 100]).unwrap();
                }
                v.put_values(&samples, ..).unwrap();
            }
            let file = File::open(&fixture.0).unwrap();
            let mask = file
                .cf_region_with_encoding("/v", &[0], &[4], ValueEncoding::Stored)
                .unwrap()
                .missing;
            assert_eq!(
                mask,
                if explicit_range {
                    samples.map(|v| v == fill)
                } else {
                    expected
                }
            );
        }
    }
}

#[test]
fn scientific_integer_masks_keep_adjacent_64_bit_values_distinct() {
    for options in [netcdf::Options::_64BIT_DATA, netcdf::Options::NETCDF4] {
        let fixture = Fixture::new();
        let signed = 9007199254740992_i64;
        let unsigned = 18446744073709551500_u64;
        {
            let mut file = netcdf::create_with(&fixture.0, options).unwrap();
            file.add_dimension("x", 3).unwrap();
            let mut v = file.add_variable::<i64>("signed", &["x"]).unwrap();
            v.put_attribute("missing_value", signed).unwrap();
            v.put_attribute("valid_range", vec![signed, signed + 2])
                .unwrap();
            let mut v = file.add_variable::<u64>("unsigned", &["x"]).unwrap();
            v.put_attribute("missing_value", unsigned).unwrap();
            v.put_attribute("valid_range", vec![unsigned, unsigned + 1])
                .unwrap();
            let mut scalar = file.add_variable::<u64>("scalar", &[]).unwrap();
            scalar.put_attribute("missing_value", unsigned).unwrap();
            file.enddef().unwrap();
            file.variable_mut("signed")
                .unwrap()
                .put_values(&[signed, signed + 1, signed + 2], ..)
                .unwrap();
            file.variable_mut("unsigned")
                .unwrap()
                .put_values(&[unsigned, unsigned + 1, unsigned + 2], ..)
                .unwrap();
            file.variable_mut("scalar")
                .unwrap()
                .put_value(unsigned + 1, ())
                .unwrap();
        }
        let file = File::open(&fixture.0).unwrap();
        assert_eq!(
            file.cf_region_with_encoding("/signed", &[0], &[3], ValueEncoding::Stored)
                .unwrap()
                .missing,
            [true, false, false]
        );
        assert_eq!(
            file.cf_region_with_encoding("/unsigned", &[0], &[3], ValueEncoding::Stored)
                .unwrap()
                .missing,
            [true, false, true]
        );
        let stats = file.statistics("/signed", 10).unwrap();
        assert_eq!((stats.valid, stats.fill), (2, 1));
        let stats = file.statistics("/scalar", 10).unwrap();
        assert_eq!((stats.valid, stats.fill), (1, 0));
    }
}

#[test]
fn cf_all_subset_exports_write_physical_values_and_compatible_metadata() {
    use h5jive_data::*;
    let source = Fixture::new();
    {
        let mut file = netcdf::create(&source.0).unwrap();
        file.add_dimension("row", 1).unwrap();
        file.add_dimension("column", 5).unwrap();
        let mut lat = file.add_variable::<i16>("latitude", &["row"]).unwrap();
        lat.put_attribute("units", "degrees_north").unwrap();
        lat.put_values(&[0_i16], ..).unwrap();
        let mut lon = file.add_variable::<i16>("longitude", &["column"]).unwrap();
        lon.put_attribute("units", "degrees_east").unwrap();
        lon.put_attribute("scale_factor", 0.1_f64).unwrap();
        lon.put_attribute("valid_range", vec![0_i16, 40]).unwrap();
        lon.put_values(&[0_i16, 10, 20, 30, 40], ..).unwrap();
        let mut v = file.add_variable::<i16>("v", &["row", "column"]).unwrap();
        v.put_attribute("coordinates", "latitude longitude")
            .unwrap();
        v.put_attribute("units", "K").unwrap();
        v.put_attribute("scale_factor", -2.0_f64).unwrap();
        v.put_attribute("add_offset", 20.0_f64).unwrap();
        v.put_attribute("missing_value", vec![-9_i16, -8]).unwrap();
        v.put_attribute("valid_range", vec![0_i16, 50]).unwrap();
        v.put_attribute("actual_range", vec![16.0_f64, 18.0])
            .unwrap();
        v.put_values(&[-9_i16, -8, 1, 2, 51], ..).unwrap();
    }
    let variable = inspect_subset_product(&source.0)
        .unwrap()
        .into_iter()
        .find(|v| v.path == "v")
        .unwrap();
    for mode in [
        SubsetMode::Native,
        SubsetMode::TimeSeries,
        SubsetMode::Mosaic,
    ] {
        let output = Fixture::new();
        export_subset(&SubsetRequest {
            products: vec![source.0.clone()],
            variables: vec![variable.clone()],
            bounds: SubsetBounds {
                west: -0.5,
                east: 4.5,
                south: -0.5,
                north: 0.5,
            },
            from_date: String::new(),
            through_date: String::new(),
            mode,
            series_group: String::new(),
            series_dimension: "product".into(),
            mosaic_method: MosaicMethod::Mean,
            mosaic_sampling: MosaicSampling::Center,
            scan_filter: ScanFilter::Both,
            resolution: 1.0,
            output: output.0.clone(),
            geolocation_rules: Vec::new(),
        })
        .unwrap();
        let nc = netcdf::open(&output.0).unwrap();
        let prefix = if mode == SubsetMode::Native {
            "product_0000/"
        } else {
            ""
        };
        let v = nc.variable(&format!("{prefix}v")).unwrap();
        for attribute in [
            "scale_factor",
            "add_offset",
            "missing_value",
            "actual_range",
        ] {
            assert!(
                v.attribute(attribute).is_none(),
                "stale {attribute} in {mode:?}"
            );
        }
        assert_eq!(
            v.attribute_value("valid_range").unwrap().unwrap(),
            netcdf::AttributeValue::Doubles(vec![-80.0, 20.0])
        );
        let values = v.get_values::<f64, _>(..).unwrap();
        assert_eq!(values.len(), 5);
        assert!(values[0].is_nan() && values[1].is_nan() && values[4].is_nan());
        assert_eq!(&values[2..4], &[18.0, 16.0]);
        if mode != SubsetMode::Mosaic {
            let lon = nc.variable(&format!("{prefix}longitude")).unwrap();
            assert!(lon.attribute("scale_factor").is_none());
            let values = lon.get_values::<f64, _>(..).unwrap();
            for (index, value) in values.iter().enumerate() {
                assert!((*value - index as f64).abs() < 1e-12);
            }
        }
        drop(nc);
        let file = File::open(&output.0).unwrap();
        let stats = file
            .statistics_with_encoding(&format!("/{prefix}v"), 100, ValueEncoding::Physical)
            .unwrap();
        assert_eq!(stats.valid, 2);
        assert_eq!(stats.mean, Some(17.0));
    }
}

#[test]
fn cf_bounds_editor_validates_vertices_and_dimension_identity() {
    use h5jive_data::{validate_metadata_edit, MetadataEdit, MetadataKind};
    let fixture = Fixture::new();
    {
        let mut file = netcdf::create(&fixture.0).unwrap();
        for (name, count) in [
            ("row", 2),
            ("other_row", 2),
            ("column", 3),
            ("triangle", 3),
            ("pair", 2),
        ] {
            file.add_dimension(name, count).unwrap();
        }
        file.add_variable::<f64>("surface", &["row", "column"])
            .unwrap();
        file.add_variable::<f64>("triangle_bounds", &["row", "column", "triangle"])
            .unwrap();
        file.add_variable::<f64>("wrong_dimension", &["other_row", "column", "triangle"])
            .unwrap();
        file.add_variable::<f64>("wrong_vertices", &["row", "column", "pair"])
            .unwrap();
    }
    for (name, valid) in [
        ("triangle_bounds", true),
        ("wrong_dimension", false),
        ("wrong_vertices", false),
    ] {
        let edit = MetadataEdit {
            name: "bounds".into(),
            value: name.into(),
            kind: MetadataKind::Text,
            array: false,
            expected: None,
        };
        assert_eq!(
            validate_metadata_edit(&fixture.0, "/surface", &edit).is_ok(),
            valid,
            "{name}"
        );
    }
}

#[test]
fn cf_subset_exports_reject_lossy_wide_integers_before_publication() {
    use h5jive_data::*;
    for (unsigned, value) in [
        (false, 9007199254740992_u64),
        (false, i64::MAX as u64),
        (true, u64::MAX),
    ] {
        let source = Fixture::new();
        {
            let mut file = netcdf::create(&source.0).unwrap();
            file.add_dimension("row", 1).unwrap();
            file.add_dimension("column", 1).unwrap();
            for (name, dimension, units) in [
                ("latitude", "row", "degrees_north"),
                ("longitude", "column", "degrees_east"),
            ] {
                let mut v = file.add_variable::<f64>(name, &[dimension]).unwrap();
                v.put_attribute("units", units).unwrap();
                v.put_values(&[0.0], ..).unwrap();
            }
            if unsigned {
                let mut v = file.add_variable::<u64>("v", &["row", "column"]).unwrap();
                v.put_attribute("coordinates", "latitude longitude")
                    .unwrap();
                v.put_attribute("valid_range", vec![0_u64, u64::MAX])
                    .unwrap();
                v.put_values(&[value], ..).unwrap();
            } else {
                let mut v = file.add_variable::<i64>("v", &["row", "column"]).unwrap();
                v.put_attribute("coordinates", "latitude longitude")
                    .unwrap();
                v.put_values(&[value as i64], ..).unwrap();
            }
        }
        let variable = inspect_subset_product(&source.0)
            .unwrap()
            .into_iter()
            .find(|v| v.path == "v")
            .unwrap();
        for mode in [
            SubsetMode::Native,
            SubsetMode::TimeSeries,
            SubsetMode::Mosaic,
        ] {
            let output = Fixture::new();
            let request = SubsetRequest {
                products: vec![source.0.clone()],
                variables: vec![variable.clone()],
                bounds: SubsetBounds {
                    west: -0.5,
                    east: 0.5,
                    south: -0.5,
                    north: 0.5,
                },
                from_date: String::new(),
                through_date: String::new(),
                mode,
                series_group: String::new(),
                series_dimension: "product".into(),
                mosaic_method: MosaicMethod::Mean,
                mosaic_sampling: MosaicSampling::Center,
                scan_filter: ScanFilter::Both,
                resolution: 1.0,
                output: output.0.clone(),
                geolocation_rules: Vec::new(),
            };
            if value == 9007199254740992 {
                export_subset(&request).unwrap();
            } else {
                let message = export_subset(&request).unwrap_err();
                assert!(
                    message.contains("cannot be represented exactly"),
                    "{message}"
                );
                assert!(!output.0.exists());
            }
        }
    }
}

fn file_attribute_text(file: &netcdf::File, name: &str) -> String {
    match file.attribute(name).unwrap().value().unwrap() {
        netcdf::AttributeValue::Str(value) => value,
        value => panic!("Expected a string {name} attribute, found {value:?}"),
    }
}

fn variable_attribute_text(variable: &netcdf::Variable<'_>, name: &str) -> String {
    match variable.attribute_value(name).unwrap().unwrap() {
        netcdf::AttributeValue::Str(value) => value,
        value => panic!("Expected a string {name} attribute, found {value:?}"),
    }
}

fn export_test_variable(
    source: &Path,
    variable: &str,
    mode: h5jive_data::SubsetMode,
    series_group: &str,
) -> Fixture {
    use h5jive_data::*;
    let selected = inspect_subset_product(source)
        .unwrap()
        .into_iter()
        .find(|candidate| candidate.path == variable)
        .unwrap();
    let output = Fixture::new();
    export_subset(&SubsetRequest {
        products: vec![source.to_path_buf()],
        variables: vec![selected],
        bounds: SubsetBounds {
            west: 0.5,
            east: 4.5,
            south: 49.5,
            north: 52.5,
        },
        from_date: String::new(),
        through_date: String::new(),
        mode,
        series_group: series_group.into(),
        series_dimension: "product".into(),
        mosaic_method: MosaicMethod::Mean,
        mosaic_sampling: MosaicSampling::Center,
        scan_filter: ScanFilter::Both,
        resolution: 1.0,
        output: output.0.clone(),
        geolocation_rules: Vec::new(),
    })
    .unwrap();
    output
}

fn check_no_non_root_conventions(file: &netcdf::File) {
    fn visit(group: &netcdf::Group<'_>, path: &str) {
        assert!(
            group.attribute("Conventions").is_none(),
            "Conventions must not appear in non-root group {path}"
        );
        assert!(
            group.attribute("external_variables").is_none(),
            "external_variables must not appear in non-root group {path}"
        );
        for child in group.groups() {
            let child_path = format!("{path}{}/", child.name());
            visit(&child, &child_path);
        }
    }
    for group in file.groups().unwrap() {
        visit(&group, &format!("{}/", group.name()));
    }
}

#[test]
fn cf_exports_declare_cf_1_13_and_required_coordinate_metadata() {
    use h5jive_data::*;
    let regular = Fixture::new();
    {
        let mut file = netcdf::create(&regular.0).unwrap();
        for (name, len) in [("time", 2), ("row", 2), ("column", 2)] {
            file.add_dimension(name, len).unwrap();
        }
        let mut time = file.add_variable::<f64>("time", &["time"]).unwrap();
        time.put_attribute("units", "days since 2024-01-01 00:00:00")
            .unwrap();
        time.put_values(&[0.0, 1.0], ..).unwrap();
        let mut latitude = file.add_variable::<f64>("lat", &["row"]).unwrap();
        latitude.put_attribute("units", "degrees_north").unwrap();
        latitude.put_values(&[50.0, 51.0], ..).unwrap();
        let mut longitude = file.add_variable::<f64>("lon", &["column"]).unwrap();
        longitude
            .put_attribute("standard_name", "longitude")
            .unwrap();
        longitude.put_values(&[1.0, 2.0], ..).unwrap();
        let mut temperature = file
            .add_variable::<f32>("temperature", &["time", "row", "column"])
            .unwrap();
        temperature
            .put_attribute("standard_name", "air_temperature")
            .unwrap();
        temperature.put_attribute("units", "K").unwrap();
        temperature.put_values(&[280.0_f32; 8], ..).unwrap();
    }
    for (mode, group) in [
        (SubsetMode::Native, ""),
        (SubsetMode::TimeSeries, "combined"),
        (SubsetMode::Mosaic, ""),
    ] {
        let output = export_test_variable(&regular.0, "temperature", mode, group);
        let file = netcdf::open(&output.0).unwrap();
        assert_eq!(file_attribute_text(&file, "Conventions"), "CF-1.13");
        assert_eq!(file_attribute_text(&file, "title"), "H5Jive subset export");
        assert!(file_attribute_text(&file, "history").contains("H5Jive"));
        check_no_non_root_conventions(&file);
        let prefix = match mode {
            SubsetMode::Native => "product_0000/",
            SubsetMode::TimeSeries => "combined/",
            SubsetMode::Mosaic => "",
        };
        for (name, standard_name, units) in [
            ("latitude", "latitude", "degrees_north"),
            ("longitude", "longitude", "degrees_east"),
        ] {
            let coordinate = file.variable(&format!("{prefix}{name}")).unwrap();
            assert_eq!(
                variable_attribute_text(&coordinate, "standard_name"),
                standard_name
            );
            assert_eq!(variable_attribute_text(&coordinate, "units"), units);
        }
        if mode == SubsetMode::Mosaic {
            assert!(file.dimension("time").is_none());
            let count = file.variable("temperature_count").unwrap();
            assert_eq!(
                variable_attribute_text(&count, "long_name"),
                "number of contributing source samples"
            );
            assert_eq!(variable_attribute_text(&count, "units"), "1");
        } else {
            let time = file.variable(&format!("{prefix}time")).unwrap();
            assert_eq!(variable_attribute_text(&time, "standard_name"), "time");
            assert!(variable_attribute_text(&time, "units").contains(" since "));
            assert_eq!(
                variable_attribute_text(&time, "units_metadata"),
                "leap_seconds: unknown"
            );
        }
    }

    let four_dimensional = Fixture::new();
    {
        let mut file = netcdf::create(&four_dimensional.0).unwrap();
        for (name, len) in [("time", 2), ("scan", 2), ("pixel", 2), ("channel", 3)] {
            file.add_dimension(name, len).unwrap();
        }
        let mut time = file.add_variable::<f64>("time", &["time"]).unwrap();
        time.put_attribute("standard_name", "time").unwrap();
        time.put_attribute("units", "days since 2024-01-01 00:00:00")
            .unwrap();
        time.put_attribute("calendar", "standard").unwrap();
        time.put_values(&[0.0, 1.0], ..).unwrap();
        let mut latitude = file
            .add_variable::<f64>("latitude", &["scan", "pixel"])
            .unwrap();
        latitude.put_attribute("standard_name", "latitude").unwrap();
        latitude.put_attribute("units", "degrees_north").unwrap();
        latitude.put_values(&[50.0, 50.5, 51.0, 51.5], ..).unwrap();
        let mut longitude = file
            .add_variable::<f64>("longitude", &["scan", "pixel"])
            .unwrap();
        longitude
            .put_attribute("standard_name", "longitude")
            .unwrap();
        longitude.put_attribute("units", "degrees_east").unwrap();
        longitude.put_values(&[1.0, 1.5, 2.0, 2.5], ..).unwrap();
        let mut radiance = file
            .add_variable::<f32>("radiance", &["time", "scan", "pixel", "channel"])
            .unwrap();
        radiance.put_attribute("long_name", "Radiance").unwrap();
        radiance.put_attribute("units", "W m-2 sr-1").unwrap();
        radiance
            .put_attribute("coordinates", "latitude longitude")
            .unwrap();
        radiance.put_values(&[2.0_f32; 24], ..).unwrap();
    }
    for (mode, group) in [
        (SubsetMode::Native, ""),
        (SubsetMode::TimeSeries, "combined"),
        (SubsetMode::Mosaic, ""),
    ] {
        let output = export_test_variable(&four_dimensional.0, "radiance", mode, group);
        let file = netcdf::open(&output.0).unwrap();
        assert_eq!(file_attribute_text(&file, "Conventions"), "CF-1.13");
        check_no_non_root_conventions(&file);
        let prefix = match mode {
            SubsetMode::Native => "product_0000/",
            SubsetMode::TimeSeries => "combined/",
            SubsetMode::Mosaic => "",
        };
        let channel_name = if mode == SubsetMode::Mosaic {
            "channel_0"
        } else {
            "channel"
        };
        let channel = file.variable(&format!("{prefix}{channel_name}")).unwrap();
        assert_eq!(
            variable_attribute_text(&channel, "long_name"),
            "spectral channel index"
        );
        assert_eq!(variable_attribute_text(&channel, "units"), "1");
        let time = file.variable(&format!("{prefix}time")).unwrap();
        assert_eq!(variable_attribute_text(&time, "standard_name"), "time");
        assert_eq!(variable_attribute_text(&time, "calendar"), "standard");
        assert_eq!(
            variable_attribute_text(&time, "units_metadata"),
            "leap_seconds: unknown"
        );
        if mode == SubsetMode::Mosaic {
            assert_eq!(variable_attribute_text(&time, "bounds"), "time_bounds");
            let bounds = file.variable("time_bounds").unwrap();
            assert_eq!(
                bounds
                    .dimensions()
                    .iter()
                    .map(|dimension| dimension.name())
                    .collect::<Vec<_>>(),
                vec!["time", "nv2"]
            );
        }
    }
}

fn cf_reference_source(path: &Path, day: f64) {
    let mut file = netcdf::create(path).unwrap();
    for (name, len) in [("time", 1), ("row", 2), ("column", 2)] {
        file.add_dimension(name, len).unwrap();
    }
    let mut time = file.add_variable::<f64>("time", &["time"]).unwrap();
    time.put_attribute("standard_name", "time").unwrap();
    time.put_attribute("units", "days since 2024-01-01 00:00:00")
        .unwrap();
    time.put_values(&[day], ..).unwrap();
    let mut latitude = file
        .add_variable::<f64>("latitude", &["row", "column"])
        .unwrap();
    latitude.put_attribute("standard_name", "latitude").unwrap();
    latitude.put_attribute("units", "degrees_north").unwrap();
    latitude.put_values(&[50.0, 50.5, 51.0, 51.5], ..).unwrap();
    let mut longitude = file
        .add_variable::<f64>("longitude", &["row", "column"])
        .unwrap();
    longitude
        .put_attribute("standard_name", "longitude")
        .unwrap();
    longitude.put_attribute("units", "degrees_east").unwrap();
    longitude.put_values(&[1.0, 1.5, 2.0, 2.5], ..).unwrap();
    let mut values = file
        .add_variable::<f32>("v", &["time", "row", "column"])
        .unwrap();
    values
        .put_attribute("coordinates", "latitude longitude")
        .unwrap();
    values.put_attribute("ancillary_variables", "qa").unwrap();
    values.put_attribute("units", "1").unwrap();
    values.put_values(&[1.0_f32; 4], ..).unwrap();
    let mut qa = file
        .add_variable::<i32>("qa", &["time", "row", "column"])
        .unwrap();
    qa.put_attribute("coordinates", "latitude longitude")
        .unwrap();
    qa.put_values(&[0_i32; 4], ..).unwrap();
}

fn assert_group_references_are_local(group: &netcdf::Group<'_>, path: &str) {
    assert!(
        group.attribute("Conventions").is_none(),
        "Conventions must not appear in non-root group {path}"
    );
    assert!(
        group.attribute("external_variables").is_none(),
        "external_variables must not appear in non-root group {path}"
    );
    let local = group
        .variables()
        .map(|variable| variable.name())
        .collect::<Vec<_>>();
    for variable in group.variables() {
        for attribute in [
            "coordinates",
            "bounds",
            "climatology",
            "grid_mapping",
            "ancillary_variables",
            "cell_measures",
        ] {
            let Some(value) = variable.attribute_value(attribute) else {
                continue;
            };
            let netcdf::AttributeValue::Str(value) = value.unwrap() else {
                panic!("CF {attribute} must be text");
            };
            let references = if attribute == "cell_measures" {
                value
                    .split_whitespace()
                    .filter(|token| !token.ends_with(':'))
                    .collect::<Vec<_>>()
            } else {
                value
                    .split_whitespace()
                    .map(|token| token.trim_end_matches(':'))
                    .collect::<Vec<_>>()
            };
            for reference in references {
                assert!(
                    !reference.contains('/'),
                    "{path}{}: {attribute} reference {reference} is not group-local",
                    variable.name()
                );
                assert!(
                    local.iter().any(|name| name == reference),
                    "{path}{}: {attribute} reference {reference} is not in this group",
                    variable.name()
                );
            }
        }
    }
    for child in group.groups() {
        let child_path = format!("{path}{}/", child.name());
        assert_group_references_are_local(&child, &child_path);
    }
}

#[test]
fn cf_exports_keep_group_references_local() {
    use h5jive_data::*;
    let source_0 = Fixture::new();
    let source_1 = Fixture::new();
    cf_reference_source(&source_0.0, 0.0);
    cf_reference_source(&source_1.0, 1.0);
    for (mode, group) in [
        (SubsetMode::Native, ""),
        (SubsetMode::TimeSeries, "combined"),
    ] {
        let selected = inspect_subset_product(&source_0.0)
            .unwrap()
            .into_iter()
            .find(|candidate| candidate.path == "v")
            .unwrap();
        let output = Fixture::new();
        export_subset(&SubsetRequest {
            products: vec![source_0.0.clone(), source_1.0.clone()],
            variables: vec![selected],
            bounds: SubsetBounds {
                west: 0.5,
                east: 2.5,
                south: 49.5,
                north: 51.5,
            },
            from_date: String::new(),
            through_date: String::new(),
            mode,
            series_group: group.into(),
            series_dimension: "product".into(),
            mosaic_method: MosaicMethod::Mean,
            mosaic_sampling: MosaicSampling::Center,
            scan_filter: ScanFilter::Both,
            resolution: 1.0,
            output: output.0.clone(),
            geolocation_rules: Vec::new(),
        })
        .unwrap();
        let file = netcdf::open(&output.0).unwrap();
        assert_eq!(file_attribute_text(&file, "Conventions"), "CF-1.13");
        for root_group in file.groups().unwrap() {
            let path = format!("{}/", root_group.name());
            assert_group_references_are_local(&root_group, &path);
        }
    }
}

#[test]
fn cf_projected_axes_follow_dimension_identity_in_both_spatial_orders() {
    for (nx, ny) in [(2, 2), (3, 2)] {
        for transpose in [false, true] {
            let source = Fixture::new();
            {
                let mut file = netcdf::create(&source.0).unwrap();
                file.add_dimension("x", nx).unwrap();
                file.add_dimension("y", ny).unwrap();
                for (name, dimension, standard) in [
                    ("east", "x", "projection_x_coordinate"),
                    ("north", "y", "projection_y_coordinate"),
                ] {
                    let mut axis = file.add_variable::<f64>(name, &[dimension]).unwrap();
                    axis.put_attribute("standard_name", standard).unwrap();
                    axis.put_attribute("units", "m").unwrap();
                }
                let mut crs = file.add_variable::<u8>("crs", &[]).unwrap();
                crs.put_attribute("grid_mapping_name", "transverse_mercator")
                    .unwrap();
                crs.put_attribute("longitude_of_central_meridian", 3.0)
                    .unwrap();
                let dimensions = if transpose { ["x", "y"] } else { ["y", "x"] };
                let mut data = file.add_variable::<f64>("data", &dimensions).unwrap();
                data.put_attribute("grid_mapping", "crs").unwrap();
                data.put_attribute("coordinates", "east north").unwrap();
            }
            let file = File::open(&source.0).unwrap();
            // Bare paths must be as safe as absolute paths.
            let geo = file
                .geolocation("data")
                .unwrap()
                .unwrap()
                .projected
                .unwrap();
            assert_eq!(geo.x_axis, usize::from(!transpose));
            assert_eq!(geo.y_axis, usize::from(transpose));
        }
    }
}

#[test]
fn cf_projected_axes_reject_unrelated_equal_length_dimensions() {
    let source = Fixture::new();
    {
        let mut file = netcdf::create(&source.0).unwrap();
        for name in ["x", "y", "unrelated"] {
            file.add_dimension(name, 2).unwrap();
        }
        for (name, dimension, standard) in [
            ("east", "unrelated", "projection_x_coordinate"),
            ("north", "y", "projection_y_coordinate"),
        ] {
            let mut axis = file.add_variable::<f64>(name, &[dimension]).unwrap();
            axis.put_attribute("standard_name", standard).unwrap();
            axis.put_attribute("units", "m").unwrap();
        }
        let mut crs = file.add_variable::<u8>("crs", &[]).unwrap();
        crs.put_attribute("grid_mapping_name", "transverse_mercator")
            .unwrap();
        crs.put_attribute("longitude_of_central_meridian", 3.0)
            .unwrap();
        let mut data = file.add_variable::<f64>("data", &["y", "x"]).unwrap();
        data.put_attribute("grid_mapping", "crs").unwrap();
        data.put_attribute("coordinates", "east north").unwrap();
    }
    assert!(File::open(&source.0)
        .unwrap()
        .geolocation("/data")
        .unwrap()
        .is_none());
}

#[test]
fn cf_projected_bounds_require_coordinate_dimension_identity() {
    for unrelated in [false, true] {
        let source = Fixture::new();
        {
            let mut file = netcdf::create(&source.0).unwrap();
            for name in ["x", "y", "unrelated", "nv"] {
                file.add_dimension(name, 2).unwrap();
            }
            for (name, standard) in [
                ("x", "projection_x_coordinate"),
                ("y", "projection_y_coordinate"),
            ] {
                let mut axis = file.add_variable::<f64>(name, &[name]).unwrap();
                axis.put_attribute("standard_name", standard).unwrap();
                axis.put_attribute("units", "m").unwrap();
            }
            file.variable_mut("x")
                .unwrap()
                .put_attribute("bounds", "x_bounds")
                .unwrap();
            file.add_variable::<f64>(
                "x_bounds",
                &[if unrelated { "unrelated" } else { "x" }, "nv"],
            )
            .unwrap();
            let mut crs = file.add_variable::<u8>("crs", &[]).unwrap();
            crs.put_attribute("grid_mapping_name", "transverse_mercator")
                .unwrap();
            crs.put_attribute("longitude_of_central_meridian", 3.0)
                .unwrap();
            let mut data = file.add_variable::<f64>("data", &["y", "x"]).unwrap();
            data.put_attribute("grid_mapping", "crs").unwrap();
        }
        let file = File::open(&source.0).unwrap();
        let result = file.geolocation("/data");
        if unrelated {
            assert!(result.unwrap_err().to_string().contains("dimensions"));
        } else {
            assert_eq!(
                result
                    .unwrap()
                    .unwrap()
                    .projected
                    .unwrap()
                    .x_bounds
                    .as_deref(),
                Some("/x_bounds")
            );
        }
    }
}
