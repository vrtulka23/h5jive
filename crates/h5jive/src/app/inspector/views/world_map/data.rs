use super::super::super::*;

#[cfg(test)]
mod tests {
    use super::super::super::geo_figure::{
        geospatial_point_budget, geospatial_source_points, regular_grid_axes,
    };
    use super::*;
    use h5jive_data::{
        export_subset, inspect_subset_product_with_rules, MosaicMethod, MosaicSampling,
        SubsetBounds, SubsetMode, SubsetRequest,
    };

    fn load_map_data(
        file: &File,
        path: &str,
        shape: &[usize],
        geolocation: &Geolocation,
        time: Option<usize>,
        spectral: usize,
        max_points: usize,
    ) -> Result<MapData, String> {
        let request = MapLoadRequest::new(path, shape, geolocation, max_points)
            .time(time)
            .spectral(spectral);
        crate::core::load_map_data(file, &request)
    }

    fn load_map_preview(
        file: &File,
        path: &str,
        shape: &[usize],
        geolocation: &Geolocation,
        time: Option<usize>,
        spectral: usize,
        max_points: usize,
    ) -> Result<MapData, String> {
        let request = MapLoadRequest::new(path, shape, geolocation, max_points)
            .time(time)
            .spectral(spectral)
            .preview(true);
        crate::core::load_map_data(file, &request)
    }

    fn load_map_data_with_batch_limit(
        file: &File,
        path: &str,
        shape: &[usize],
        geolocation: &Geolocation,
        time: Option<usize>,
        spectral: usize,
        max_points: usize,
        batch_limit: usize,
    ) -> Result<MapData, String> {
        let request = MapLoadRequest::new(path, shape, geolocation, max_points)
            .time(time)
            .spectral(spectral)
            .batch_limit(batch_limit);
        crate::core::load_map_data(file, &request)
    }

    fn load_map_data_with_radiance(
        file: &File,
        path: &str,
        shape: &[usize],
        geolocation: &Geolocation,
        time: Option<usize>,
        spectral: usize,
        max_points: usize,
        radiance: &Region,
    ) -> Result<MapData, String> {
        let request = MapLoadRequest::new(path, shape, geolocation, max_points)
            .time(time)
            .spectral(spectral)
            .radiance(radiance);
        crate::core::load_map_data(file, &request)
    }

    fn read_map_radiance_plane(
        file: &File,
        path: &str,
        shape: &[usize],
        time: Option<usize>,
        spectral: usize,
    ) -> Result<Region, String> {
        let request = MapRadianceRequest::new(path, shape, time, spectral);
        crate::core::read_map_radiance_plane(file, &request, &|| false)
    }

    fn read_map_radiance_plane_with_cancel(
        file: &File,
        path: &str,
        shape: &[usize],
        time: Option<usize>,
        spectral: usize,
        encoding: h5jive_data::ValueEncoding,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Region, String> {
        let request = MapRadianceRequest::new(path, shape, time, spectral).encoding(encoding);
        crate::core::read_map_radiance_plane(file, &request, cancelled)
    }

    #[test]
    fn exported_gome2_views_reopen_on_world_map() {
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/satellite/gome2_band3_20130106_gome.nc");
        let rules = Settings::load().unwrap().dataset_rules;
        let variable = inspect_subset_product_with_rules(&source, &rules)
            .unwrap()
            .into_iter()
            .find(|choice| choice.path.ends_with("/OBSERVATIONS/radiance"))
            .unwrap();
        let directory = std::env::temp_dir().join(format!(
            "h5jive-export-map-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&directory).unwrap();
        for mode in [
            SubsetMode::Native,
            SubsetMode::TimeSeries,
            SubsetMode::Mosaic,
        ] {
            let output = directory.join(format!("{mode:?}.nc"));
            export_subset(&SubsetRequest {
                products: vec![source.clone()],
                variables: vec![variable.clone()],
                bounds: SubsetBounds {
                    west: -180.0,
                    south: -90.0,
                    east: 180.0,
                    north: 90.0,
                },
                from_date: "2013-01-06".into(),
                through_date: "2013-01-06".into(),
                mode,
                mosaic_method: MosaicMethod::Mean,
                mosaic_sampling: MosaicSampling::FootprintOverlap,
                scan_filter: ScanFilter::Both,
                series_group: String::new(),
                series_dimension: "product".into(),
                resolution: 5.0,
                output: output.clone(),
                geolocation_rules: rules.clone(),
            })
            .unwrap();
            let file = File::open(&output).unwrap();
            let path = if mode == SubsetMode::Native {
                "product_0000/radiance"
            } else {
                "radiance"
            };
            let geo = file
                .geolocation(path)
                .unwrap()
                .unwrap_or_else(|| panic!("{mode:?} exported radiance geolocation"));
            let shape = file.dataset_info(path).unwrap().shape;
            let data = load_map_data(&file, path, &shape, &geo, Some(0), 3, 1000).unwrap();
            assert!(!data.points.is_empty(), "{mode:?}");
            if mode != SubsetMode::Mosaic {
                assert!(geo.latitude_bounds.is_some());
                assert!(geo.longitude_bounds.is_some());
                assert!(geo.scan_direction.is_some());
                assert!(data.points.iter().any(|point| point.footprint.is_some()));
                assert!(data
                    .points
                    .iter()
                    .any(|point| point.scan_direction.is_some()));
            } else {
                assert!(geo.latitude_bounds.is_some());
                assert!(geo.longitude_bounds.is_some());
                assert!(geo.scan_direction.is_none());
                assert!(data.points.iter().any(|point| point.footprint.is_some()));
            }
            drop(file);
            std::fs::remove_file(output).unwrap();
        }
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn exported_era5_grid_reopens_on_world_map() {
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/plugins/spatiotemporal_subset/era5/ERA5_2026_04.nc");
        let variable = inspect_subset_product_with_rules(&source, &[])
            .unwrap()
            .into_iter()
            .find(|choice| choice.path == "u10")
            .unwrap();
        let directory = std::env::temp_dir().join(format!(
            "h5jive-era5-map-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&directory).unwrap();
        for mode in [
            SubsetMode::Native,
            SubsetMode::TimeSeries,
            SubsetMode::Mosaic,
        ] {
            let output = directory.join(format!("{mode:?}.nc"));
            export_subset(&SubsetRequest {
                products: vec![source.clone()],
                variables: vec![variable.clone()],
                bounds: SubsetBounds {
                    west: 114.0,
                    south: 21.0,
                    east: 116.0,
                    north: 24.0,
                },
                from_date: "2026-04-02".into(),
                through_date: "2026-04-02".into(),
                mode,
                mosaic_method: MosaicMethod::Mean,
                mosaic_sampling: MosaicSampling::FootprintOverlap,
                scan_filter: ScanFilter::Both,
                series_group: String::new(),
                series_dimension: "product".into(),
                resolution: 0.25,
                output: output.clone(),
                geolocation_rules: Vec::new(),
            })
            .unwrap();
            let file = File::open(&output).unwrap();
            let path = if mode == SubsetMode::Native {
                "product_0000/u10"
            } else {
                "u10"
            };
            if mode == SubsetMode::TimeSeries {
                assert_eq!(file.dataset_info(path).unwrap().shape[0], 24);
            }
            let geo = file
                .geolocation(path)
                .unwrap()
                .expect("exported ERA5 geolocation");
            assert_eq!(geo.latitude_bounds.is_some(), mode == SubsetMode::Mosaic);
            assert_eq!(geo.longitude_bounds.is_some(), mode == SubsetMode::Mosaic);
            assert!(geo.scan_direction.is_none());
            let shape = file.dataset_info(path).unwrap().shape;
            let map = load_map_data(&file, path, &shape, &geo, Some(0), 0, 1000).unwrap();
            assert!(
                map.points.iter().any(|point| point.value.is_finite()),
                "{mode:?}"
            );
            drop(file);
            std::fs::remove_file(output).unwrap();
        }
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn regular_grid_can_deduce_map_footprints_without_bounds_variables() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/plugins/spatiotemporal_subset/era5/ERA5_2026_04.nc");
        let file = File::open(&path).unwrap();
        let dataset = "u10";
        let shape = file.dataset_info(dataset).unwrap().shape;
        let mut geo = file.geolocation(dataset).unwrap().unwrap();
        assert!(geo.latitude_bounds.is_none());
        assert!(geo.longitude_bounds.is_none());

        let raw = load_map_data(&file, dataset, &shape, &geo, Some(0), 0, 1000).unwrap();
        assert!(raw.points.iter().all(|point| point.footprint.is_none()));

        geo.deduce_bounds = true;
        let deduced = load_map_data(&file, dataset, &shape, &geo, Some(0), 0, 1000).unwrap();
        assert_eq!(deduced.points.len(), 21 * 17);
        assert!(deduced.points.iter().all(|point| point.footprint.is_some()));
        let footprint = deduced.points[0].footprint.unwrap();
        let west = footprint
            .iter()
            .map(|corner| corner[0])
            .fold(f32::INFINITY, f32::min);
        let east = footprint
            .iter()
            .map(|corner| corner[0])
            .fold(f32::NEG_INFINITY, f32::max);
        let south = footprint
            .iter()
            .map(|corner| corner[1])
            .fold(f32::INFINITY, f32::min);
        let north = footprint
            .iter()
            .map(|corner| corner[1])
            .fold(f32::NEG_INFINITY, f32::max);
        assert!((east - west - 0.25).abs() < 1e-4);
        assert!((north - south - 0.25).abs() < 1e-4);
    }

    #[test]
    fn bundled_gridmet_example_uses_deduced_grid_footprints() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/climate/tmmn_2025.nc");
        let file = File::open(&path).unwrap();
        let dataset = "/air_temperature";
        let geolocation = file
            .geolocation_with_rules(dataset, &Settings::load().unwrap().dataset_rules)
            .unwrap()
            .unwrap();
        assert!(geolocation.deduce_bounds);
        let shape = file.dataset_info(dataset).unwrap().shape;
        assert!(regular_grid_axes(&file, &shape, &geolocation));
        let map = load_map_data(&file, dataset, &shape, &geolocation, Some(0), 0, 500).unwrap();
        assert!(!map.points.is_empty());
        assert!(map.points.iter().all(|point| point.footprint.is_some()));
    }

    #[test]
    fn sampling_includes_both_ends_without_duplicates() {
        assert_eq!(sampled_indexes(48, 5), [0, 11, 23, 35, 47]);
        assert_eq!(sampled_indexes(3, 20), [0, 1, 2]);
    }

    #[test]
    fn zoom_raises_detail_until_every_pixel_is_available() {
        assert_eq!(
            geospatial_point_budget(30_000, 4.0, 1.0, 1_681_200, usize::MAX),
            30_000
        );
        assert_eq!(
            geospatial_point_budget(30_000, 4.0, 2.0, 1_681_200, usize::MAX),
            120_000
        );
        assert_eq!(
            geospatial_point_budget(30_000, 4.0, 4.0, 1_681_200, usize::MAX),
            480_000
        );
        assert_eq!(
            geospatial_point_budget(30_000, 4.0, 8.0, 1_681_200, usize::MAX),
            1_681_200
        );
        assert_eq!(
            geospatial_point_budget(30_000, 4.0, 8.0, 100_000_000, 1_000_000),
            1_000_000
        );
    }

    #[test]
    fn point_total_uses_only_the_displayed_spatial_planes() {
        assert_eq!(geospatial_source_points(&[1563, 1743], None), 1563 * 1743);
        assert_eq!(
            geospatial_source_points(&[284, 1563, 1743], Some(142)),
            1563 * 1743
        );
        assert_eq!(
            geospatial_source_points(&[284, 1563, 1743], None),
            284 * 1563 * 1743
        );
        assert_eq!(
            geospatial_source_points(&[4, 100, 200, 284], Some(1)),
            100 * 200
        );
        assert_eq!(
            geospatial_source_points(&[4, 100, 200, 284], None),
            4 * 100 * 200
        );
    }

    #[test]
    fn stale_zoom_detail_is_subsampled_to_the_current_budget() {
        assert_eq!(geo_point_stride(30_000, 30_000), 1);
        assert_eq!(geo_point_stride(1_920_000, 30_000), 64);
        assert_eq!(geo_point_stride(1_000_000, 1_000_000), 1);
    }

    #[test]
    fn bundled_band3_has_values_and_footprints() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/satellite/gome2_band3_20130106_gome.nc");
        let file = File::open(&path).unwrap();
        let dataset = "/MODE_NADIR/BAND_3/OBSERVATIONS/radiance";
        let geo = file
            .geolocation_with_rules(dataset, &Settings::load().unwrap().dataset_rules)
            .unwrap()
            .unwrap();
        let shape = file.dataset_info(dataset).unwrap().shape;
        let data = load_map_data(&file, dataset, &shape, &geo, Some(0), 32, 30_000).unwrap();
        assert_eq!(data.points.len(), 15_574);
        assert!(data.points.iter().all(|point| point.footprint.is_some()));
        assert!(data
            .points
            .iter()
            .all(|point| (-90.0..=90.0).contains(&point.latitude)));
        assert!(data.ranges.linear.is_some_and(|(min, max)| min < max));
        assert!(data
            .points
            .iter()
            .any(|point| point.scan_direction == Some(h5jive_data::ScanDirectionClass::Forward)));
        assert!(data
            .points
            .iter()
            .any(|point| point.scan_direction == Some(h5jive_data::ScanDirectionClass::Backward)));
        let controls = GeoViewControls::new(true, 0.8);
        assert_eq!(controls.applied.scan_filter, ScanFilter::Both);
        assert!(data
            .points
            .iter()
            .all(|point| controls.applied.scan_filter.allows(point.scan_direction)));
    }

    #[test]
    fn gome2_binning_uses_its_native_corner_orientation() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/satellite/gome2_band3_20130106_gome.nc");
        let file = File::open(&path).unwrap();
        let dataset = "/MODE_NADIR/BAND_3/OBSERVATIONS/radiance";
        let geo = file
            .geolocation_with_rules(dataset, &Settings::load().unwrap().dataset_rules)
            .unwrap()
            .unwrap();
        assert!(geo.scan_direction.is_some());
        let shape = file.dataset_info(dataset).unwrap().shape;
        let map = load_map_data(&file, dataset, &shape, &geo, Some(0), 32, 500).unwrap();
        assert!(map.aggregated);
        let sampled_rows = (500 / shape[2]).max(1).min(shape[1]);
        assert!(
            map.points.len() >= sampled_rows * shape[2] * 3 / 4,
            "sampled swath should retain its unpadded across-track pixels: {} points, {sampled_rows} rows, {} columns, shape {shape:?}",
            map.points.len(), shape[2]
        );
        assert!(map
            .points
            .iter()
            .all(|point| point.scan_direction.is_some()));
        assert!(
            map.points
                .iter()
                .filter(|point| point.footprint.is_some())
                .count()
                > map.points.len() / 2
        );
        assert!(map.ranges.linear.is_some_and(|(min, max)| min < max));
    }

    #[test]
    fn s5p_radiance_bands_map_with_pixel_footprints_when_available() {
        let directory =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../mock_datasets/S5P");
        if !directory.is_dir() {
            return;
        }
        for band in [3, 4, 5] {
            let prefix = format!("S5P_OFFL_L1B_RA_BD{band}_");
            let fixture = std::fs::read_dir(&directory)
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .find(|path| {
                    path.file_name()
                        .is_some_and(|name| name.to_string_lossy().starts_with(&prefix))
                });
            let Some(fixture) = fixture else {
                continue;
            };
            let file = File::open(&fixture).unwrap();
            let dataset = format!("/BAND{band}_RADIANCE/STANDARD_MODE/OBSERVATIONS/radiance");
            let geo = file.geolocation(&dataset).unwrap().unwrap();
            assert!(geo.latitude.ends_with("/GEODATA/latitude"));
            assert!(geo.latitude_bounds.is_some());
            assert!(geo.longitude_bounds.is_some());
            let shape = file.dataset_info(&dataset).unwrap().shape;
            let map = load_map_data(&file, &dataset, &shape, &geo, Some(0), 248, 160).unwrap();
            assert!(map.points.len() >= 100, "band {band}");
            assert!(map.points.iter().any(|point| point.footprint.is_some()));
            assert!(map
                .points
                .iter()
                .filter_map(|point| point.footprint)
                .any(|corners| {
                    let latitude_span = corners
                        .iter()
                        .map(|corner| corner[1])
                        .fold(f32::NEG_INFINITY, f32::max)
                        - corners
                            .iter()
                            .map(|corner| corner[1])
                            .fold(f32::INFINITY, f32::min);
                    latitude_span > 1.0
                }));
            assert!(map.ranges.linear.is_some_and(|(min, max)| min < max));
        }
    }

    #[test]
    #[ignore = "manual full-resolution performance measurement"]
    fn benchmark_s5p_full_resolution_map_loading() {
        let directory =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../mock_datasets/S5P");
        let Some(fixture) = std::fs::read_dir(directory).ok().and_then(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .find(|path| {
                    path.file_name().is_some_and(|name| {
                        name.to_string_lossy().starts_with("S5P_OFFL_L1B_RA_BD3_")
                    })
                })
        }) else {
            return;
        };
        let file = File::open(&fixture).unwrap();
        let dataset = "/BAND3_RADIANCE/STANDARD_MODE/OBSERVATIONS/radiance";
        let geo = file.geolocation(dataset).unwrap().unwrap();
        let shape = file.dataset_info(dataset).unwrap().shape;
        let start = std::time::Instant::now();
        let map = load_map_data(&file, dataset, &shape, &geo, Some(0), 248, usize::MAX).unwrap();
        eprintln!(
            "S5P full map: {:.2}s, {} points",
            start.elapsed().as_secs_f64(),
            map.points.len()
        );
    }

    #[test]
    #[ignore = "manual preview and cached-plane measurement with a local S5P product"]
    fn benchmark_s5p_preview_and_cached_map() {
        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(
            "../../../mock_datasets/S5P/S5P_OFFL_L1B_RA_BD3_20260130T102501_20260130T120631_43003_03_030000_20260130T135257.nc",
        );
        if !fixture.exists() {
            return;
        }
        let file = File::open(&fixture).unwrap();
        let dataset = "/BAND3_RADIANCE/STANDARD_MODE/OBSERVATIONS/radiance";
        let shape = file.dataset_info(dataset).unwrap().shape;
        let geo = file.geolocation(dataset).unwrap().unwrap();
        let preview_start = std::time::Instant::now();
        let preview = load_map_preview(&file, dataset, &shape, &geo, Some(0), 248, 30_000).unwrap();
        eprintln!(
            "S5P sampled preview: {:.2}s, {} points",
            preview_start.elapsed().as_secs_f64(),
            preview.points.len()
        );
        let read_start = std::time::Instant::now();
        let plane = read_map_radiance_plane(&file, dataset, &shape, Some(0), 248).unwrap();
        eprintln!(
            "S5P radiance plane read: {:.2}s",
            read_start.elapsed().as_secs_f64()
        );
        for budget in [30_000, 120_000] {
            let start = std::time::Instant::now();
            let map = load_map_data_with_radiance(
                &file,
                dataset,
                &shape,
                &geo,
                Some(0),
                248,
                budget,
                &plane,
            )
            .unwrap();
            eprintln!(
                "S5P cached-plane map {budget} points: {:.2}s, {} output points",
                start.elapsed().as_secs_f64(),
                map.points.len()
            );
        }
    }

    #[test]
    fn batched_and_row_reads_produce_the_same_map() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/satellite/gome2_band3_20130106_gome.nc");
        let file = File::open(&path).unwrap();
        let dataset = "/MODE_NADIR/BAND_3/OBSERVATIONS/radiance";
        let geo = file.geolocation(dataset).unwrap().unwrap();
        let shape = file.dataset_info(dataset).unwrap().shape;
        let batched = load_map_data_with_batch_limit(
            &file,
            dataset,
            &shape,
            &geo,
            Some(0),
            32,
            30_000,
            250_000,
        )
        .unwrap();
        let rows =
            load_map_data_with_batch_limit(&file, dataset, &shape, &geo, Some(0), 32, 30_000, 0)
                .unwrap();
        let plane = read_map_radiance_plane(&file, dataset, &shape, Some(0), 32).unwrap();
        assert!(read_map_radiance_plane_with_cancel(
            &file,
            dataset,
            &shape,
            Some(0),
            32,
            h5jive_data::ValueEncoding::Stored,
            &|| true,
        )
        .unwrap_err()
        .contains("cancelled"));
        let cached =
            load_map_data_with_radiance(&file, dataset, &shape, &geo, Some(0), 32, 30_000, &plane)
                .unwrap();
        assert_eq!(batched.ranges, rows.ranges);
        assert_eq!(batched.ranges, cached.ranges);
        assert_eq!(batched.points.len(), rows.points.len());
        for (left, right) in batched.points.iter().zip(&rows.points) {
            assert_eq!(left.latitude, right.latitude);
            assert_eq!(left.longitude, right.longitude);
            assert_eq!(left.value.to_bits(), right.value.to_bits());
            assert_eq!(left.special, right.special);
            assert_eq!(left.footprint, right.footprint);
        }
        for (left, right) in batched.points.iter().zip(&cached.points) {
            assert_eq!(left.value.to_bits(), right.value.to_bits());
            assert_eq!(left.footprint, right.footprint);
        }
        let preview = load_map_preview(&file, dataset, &shape, &geo, Some(0), 32, 500).unwrap();
        assert!(preview.preview);
        assert!(preview.aggregated);
        assert!(!preview.points.is_empty());
        assert!(
            preview
                .points
                .iter()
                .filter(|point| point.footprint.is_some())
                .count()
                > preview.points.len() / 2
        );
    }

    #[test]
    fn gome_l1b_radiance_maps_one_spectral_channel_when_fixture_is_available() {
        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(
            "../../PROPOSALS/ER2_RPRO_GOM_L1B____20090606T091303_20090606T093454_73866_02_051000_20171108T192200.nc",
        );
        if !fixture.exists() {
            return;
        }
        let file = File::open(&fixture).unwrap();
        let path = "/MODE_NADIR/BAND_3/OBSERVATIONS/radiance";
        let rule = GeolocationRule {
            file_glob: "ER2_RPRO_GOM_L1B*.nc".into(),
            platform: "ERS-2".into(),
            sensor: "GOME".into(),
            product_type: "GOM_L1B___".into(),
            observation_group: "OBSERVATIONS".into(),
            coordinate_group: "GEODATA".into(),
            latitude: "latitude".into(),
            longitude: "longitude".into(),
            latitude_bounds: "latitude_bounds".into(),
            longitude_bounds: "longitude_bounds".into(),
            time_coordinate: String::new(),
            scan_direction: None,
            ..Default::default()
        };
        let geo = file.geolocation_with_rules(path, &[rule]).unwrap().unwrap();
        let shape = file.dataset_info(path).unwrap().shape;
        for channel in [0, 1, 100, 500, 900, 1023] {
            let map = load_map_data(&file, path, &shape, &geo, Some(0), channel, 250).unwrap();
            assert_eq!(map.points.len(), 135, "channel {channel}");
            assert!(map.points.iter().any(|point| point.footprint.is_some()));
        }
    }

    #[test]
    fn projected_utm_grid_geolocates_derives_footprints_and_aggregates_on_map() {
        const WKT: &str = "PROJCS[\"WGS 84 / UTM zone 16N\",GEOGCS[\"WGS 84\",DATUM[\"WGS_1984\",SPHEROID[\"WGS 84\",6378137,298.257223563,AUTHORITY[\"EPSG\",\"7030\"]],AUTHORITY[\"EPSG\",\"6326\"]],PRIMEM[\"Greenwich\",0,AUTHORITY[\"EPSG\",\"8901\"]],UNIT[\"degree\",0.0174532925199433,AUTHORITY[\"EPSG\",\"9122\"]],AUTHORITY[\"EPSG\",\"4326\"]],PROJECTION[\"Transverse_Mercator\"],PARAMETER[\"latitude_of_origin\",0],PARAMETER[\"central_meridian\",-87],PARAMETER[\"scale_factor\",0.9996],PARAMETER[\"false_easting\",500000],PARAMETER[\"false_northing\",0],UNIT[\"metre\",1,AUTHORITY[\"EPSG\",\"9001\"]],AXIS[\"Easting\",EAST],AXIS[\"Northing\",NORTH],AUTHORITY[\"EPSG\",\"32616\"]]";
        let path = std::env::temp_dir().join(format!(
            "h5jive-projected-map-{}-{}.h5",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        {
            use hdf5_metno::types::{FixedAscii, VarLenAscii};
            let file = hdf5_metno::File::create(&path).unwrap();
            let easting = file
                .new_dataset::<f64>()
                .shape([4])
                .create("easting")
                .unwrap();
            easting
                .write_raw(&[876_664.71, 876_668.21, 876_671.71, 876_675.21])
                .unwrap();
            easting
                .new_attr::<VarLenAscii>()
                .create("standard_name")
                .unwrap()
                .write_scalar(&VarLenAscii::from_ascii("projection_x_coordinate").unwrap())
                .unwrap();
            easting
                .new_attr::<VarLenAscii>()
                .create("units")
                .unwrap()
                .write_scalar(&VarLenAscii::from_ascii("m").unwrap())
                .unwrap();
            let northing = file
                .new_dataset::<f64>()
                .shape([3])
                .create("northing")
                .unwrap();
            northing
                .write_raw(&[997_312.60, 997_309.10, 997_305.60])
                .unwrap();
            northing
                .new_attr::<VarLenAscii>()
                .create("standard_name")
                .unwrap()
                .write_scalar(&VarLenAscii::from_ascii("projection_y_coordinate").unwrap())
                .unwrap();
            northing
                .new_attr::<VarLenAscii>()
                .create("units")
                .unwrap()
                .write_scalar(&VarLenAscii::from_ascii("m").unwrap())
                .unwrap();
            let crs = file.new_dataset::<u8>().create("crs").unwrap();
            crs.new_attr::<FixedAscii<600>>()
                .create("crs_wkt")
                .unwrap()
                .write_scalar(&FixedAscii::<600>::from_ascii(WKT).unwrap())
                .unwrap();
            let reflectance = file
                .new_dataset::<f32>()
                .shape([2, 3, 4])
                .create("reflectance")
                .unwrap();
            reflectance
                .write_raw(&(1..=24).map(|value| value as f32).collect::<Vec<_>>())
                .unwrap();
            reflectance
                .new_attr::<VarLenAscii>()
                .create("grid_mapping")
                .unwrap()
                .write_scalar(&VarLenAscii::from_ascii("crs").unwrap())
                .unwrap();
            reflectance
                .new_attr::<VarLenAscii>()
                .create("coordinates")
                .unwrap()
                .write_scalar(&VarLenAscii::from_ascii("northing easting").unwrap())
                .unwrap();
        }

        let mut file = File::open(&path).unwrap();
        let mut geo = file
            .geolocation("/reflectance")
            .unwrap()
            .expect("projected geolocation");
        geo.deduce_bounds = true;
        assert!(geo.is_projected());
        assert!(geo.latitude.is_empty());
        assert!(geo.longitude.is_empty());
        let projected = geo.projected.as_ref().unwrap();
        assert_eq!(projected.x, "/easting");
        assert_eq!(projected.y, "/northing");
        assert_eq!(projected.crs.epsg, Some(32_616));
        assert!(projected.crs.name.contains("UTM zone 16N"));

        let shape = file.dataset_info("/reflectance").unwrap().shape;
        let map = load_map_data(&file, "/reflectance", &shape, &geo, Some(0), 0, 1000).unwrap();
        assert_eq!(map.points.len(), 12);
        assert!(!map.sampled);
        assert!(!map.aggregated);
        let first = &map.points[0];
        assert!((first.longitude - (-83.574_99)).abs() < 1.0e-4);
        assert!((first.latitude - 9.0063).abs() < 1.0e-4);
        assert_eq!(first.value, 1.0);
        assert_eq!(map.points[11].value, 12.0);
        assert!(map.points.iter().all(|point| point.footprint.is_some()));

        let aggregated = load_map_data(&file, "/reflectance", &shape, &geo, Some(0), 0, 2).unwrap();
        assert!(aggregated.sampled);
        assert!(aggregated.aggregated);
        assert_eq!(aggregated.points.len(), 2);
        let mut values = aggregated
            .points
            .iter()
            .map(|point| point.value)
            .collect::<Vec<_>>();
        values.sort_by(f64::total_cmp);
        assert_eq!(values, [4.5, 10.5]);
        assert!(aggregated
            .points
            .iter()
            .all(|point| point.footprint.is_some()));

        let rgb = file
            .add_derived_view(h5jive_data::DerivedRecipe::rgb("/reflectance", [0, 1, 0]))
            .unwrap();
        let rgb_shape = file.dataset_info(&rgb).unwrap().shape;
        let mut rgb_geo = file.geolocation(&rgb).unwrap().unwrap();
        rgb_geo.deduce_bounds = true;
        let rgb_map = load_map_data(&file, &rgb, &rgb_shape, &rgb_geo, Some(0), 0, 2).unwrap();
        assert!(rgb_map.sampled);
        assert!(rgb_map.aggregated);
        assert_eq!(rgb_map.points.len(), 2);
        assert_eq!(rgb_map.points[0].value, 4.5);
        assert_eq!(rgb_map.points[1].value, 10.5);
        let samples = rgb_map.rgb_samples.unwrap();
        assert_eq!(samples.values, [[4.5, 16.5, 4.5], [10.5, 22.5, 10.5]]);
        assert_eq!(samples.missing, [false, false]);
        assert!(rgb_map.points.iter().all(|point| point.footprint.is_some()));

        let preview = load_map_preview(&file, "/reflectance", &shape, &geo, Some(0), 0, 2).unwrap();
        assert!(preview.preview);
        assert!(preview.sampled);
        assert!(preview.aggregated);
        assert_eq!(preview.points.len(), 2);
        assert!(preview
            .points
            .iter()
            .all(|point| point.special.is_none() && point.footprint.is_some()));

        drop(file);
        {
            use hdf5_metno::types::VarLenAscii;
            let writer = hdf5_metno::File::open_rw(&path).unwrap();
            let x = writer.dataset("easting").unwrap();
            let kilometres = x
                .read_raw::<f64>()
                .unwrap()
                .into_iter()
                .map(|value| value / 1000.0)
                .collect::<Vec<_>>();
            x.write_raw(&kilometres).unwrap();
            x.attr("units")
                .unwrap()
                .write_scalar(&VarLenAscii::from_ascii("km").unwrap())
                .unwrap();
        }
        let file = File::open(&path).unwrap();
        let mut geo = file.geolocation("/reflectance").unwrap().unwrap();
        geo.deduce_bounds = true;
        for (budget, expected) in [(1000, &map), (2, &aggregated)] {
            let converted =
                load_map_data(&file, "/reflectance", &shape, &geo, Some(0), 0, budget).unwrap();
            assert_eq!(converted.points.len(), expected.points.len());
            for (converted, expected) in converted.points.iter().zip(&expected.points) {
                assert_eq!(converted.longitude, expected.longitude);
                assert_eq!(converted.latitude, expected.latitude);
                assert_eq!(converted.footprint, expected.footprint);
                assert_eq!(converted.value, expected.value);
            }
        }
        drop(file);
        std::fs::remove_file(path).unwrap();
    }

    fn projected_bounds_fixture(dimensions: &str, bounds: bool) -> (std::path::PathBuf, File) {
        use hdf5_metno::types::VarLenAscii;
        use hdf5_metno::{Dataset, File as H5File};
        let path = std::env::temp_dir().join(format!(
            "h5jive-projected-bounds-{}-{}.h5",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fn text(dataset: &Dataset, name: &str, value: &str) {
            dataset
                .new_attr::<VarLenAscii>()
                .create(name)
                .unwrap()
                .write_scalar(&VarLenAscii::from_ascii(value).unwrap())
                .unwrap();
        }
        {
            let file = H5File::create(&path).unwrap();
            for (name, standard, values, endpoints) in [
                (
                    "x",
                    "projection_x_coordinate",
                    [500000.0, 500100.0],
                    [499990.0, 500010.0, 500090.0, 500110.0],
                ),
                (
                    "y",
                    "projection_y_coordinate",
                    [0.0, 100.0],
                    [-10.0, 10.0, 90.0, 110.0],
                ),
            ] {
                let axis = file.new_dataset::<f64>().shape([2]).create(name).unwrap();
                axis.write_raw(&values).unwrap();
                text(&axis, "standard_name", standard);
                text(&axis, "units", "m");
                if bounds {
                    let bounds_name = format!("{name}_bounds");
                    text(&axis, "bounds", &bounds_name);
                    file.new_dataset::<f64>()
                        .shape([2, 2])
                        .create(bounds_name.as_str())
                        .unwrap()
                        .write_raw(&endpoints)
                        .unwrap();
                }
            }
            let crs = file.new_dataset::<u8>().create("crs").unwrap();
            text(&crs, "grid_mapping_name", "transverse_mercator");
            for (name, value) in [
                ("longitude_of_central_meridian", 3.0),
                ("false_easting", 500000.0),
                ("scale_factor_at_central_meridian", 0.9996),
            ] {
                crs.new_attr::<f64>()
                    .create(name)
                    .unwrap()
                    .write_scalar(&value)
                    .unwrap();
            }
            let data = file
                .new_dataset::<f64>()
                .shape([2, 2])
                .create("data")
                .unwrap();
            data.write_raw(&[1., 2., 3., 4.]).unwrap();
            text(&data, "dimensions", dimensions);
            text(&data, "coordinates", "x y");
            text(&data, "grid_mapping", "crs");
        }
        let file = File::open(&path).unwrap();
        (path, file)
    }

    #[test]
    fn projected_spatial_orders_and_explicit_gapped_bounds_preserve_locations() {
        for transpose in [false, true] {
            let (path, file) =
                projected_bounds_fixture(if transpose { "x y" } else { "y x" }, true);
            let mut geo = file.geolocation("/data").unwrap().unwrap();
            // Even explicitly enabled deduction must never replace declared bounds.
            geo.deduce_bounds = true;
            let projected = geo.projected.as_ref().unwrap();
            let data = load_map_data(&file, "/data", &[2, 2], &geo, None, 0, 4).unwrap();
            let expected = projected
                .inverse(
                    if transpose { 500000. } else { 500100. },
                    if transpose { 100. } else { 0. },
                )
                .unwrap();
            assert_eq!(data.points[1].value, 2.0);
            assert!((f64::from(data.points[1].longitude) - expected.0).abs() < 3e-7);
            assert!((f64::from(data.points[1].latitude) - expected.1).abs() < 1e-8);
            let expected_corner = projected.inverse(499990., -10.).unwrap();
            let corner = data.points[0].footprint.unwrap()[0];
            assert!((f64::from(corner[0]) - expected_corner.0).abs() < 3e-7);
            assert!((f64::from(corner[1]) - expected_corner.1).abs() < 1e-8);
            let reduced = load_map_data(&file, "/data", &[2, 2], &geo, None, 0, 1).unwrap();
            assert!(
                !reduced.aggregated,
                "gaps must not become filled grouped cells"
            );
            assert_eq!(reduced.points[0].footprint, data.points[0].footprint);
            let plane = read_map_radiance_plane(&file, "/data", &[2, 2], None, 0).unwrap();
            let cached =
                load_map_data_with_radiance(&file, "/data", &[2, 2], &geo, None, 0, 4, &plane)
                    .unwrap();
            for (a, b) in data.points.iter().zip(&cached.points) {
                assert_eq!(
                    (a.longitude, a.latitude, a.value, a.footprint),
                    (b.longitude, b.latitude, b.value, b.footprint)
                );
            }
            drop(file);
            std::fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn projected_footprint_deduction_requires_explicit_opt_in() {
        let (path, file) = projected_bounds_fixture("y x", false);
        let mut geo = file.geolocation("/data").unwrap().unwrap();
        let points = load_map_data(&file, "/data", &[2, 2], &geo, None, 0, 4).unwrap();
        assert!(points.points.iter().all(|point| point.footprint.is_none()));
        geo.deduce_bounds = true;
        let inferred = load_map_data(&file, "/data", &[2, 2], &geo, None, 0, 4).unwrap();
        assert!(inferred
            .points
            .iter()
            .all(|point| point.footprint.is_some()));
        drop(file);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn avuelo_metadata_names_the_wavelength_slice_axis() {
        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(
            "../../../mock_datasets/AVUELO/AV320250228t154201_000_L2A_OE_5988d8f5_RFL_ORT_enhanced_v1.nc",
        );
        if !fixture.exists() {
            return;
        }
        let file = File::open(&fixture).unwrap();
        let dataset = "/reflectance";
        let shape = file.dataset_info(dataset).unwrap().shape;
        assert_eq!(shape.len(), 3);
        let names = file.axis_names(dataset).unwrap();
        assert_eq!(names, ["wavelength", "northing", "easting"]);
        let axes = file.coordinate_axes(dataset).unwrap();
        assert_eq!(axes[0].name, "wavelength");
        assert_eq!(axes[0].units.as_deref(), Some("nm"));

        let mut controls = GeoViewControls::new(true, 0.8);
        let selection = Selection {
            file: 0,
            path: dataset.into(),
        };
        controls.sync_source(
            Some((&selection, shape.as_slice())),
            PinnedDefault::Middle,
            ScanFilter::Both,
            0,
        );
        assert_eq!(controls.applied.time, Some(shape[0] / 2));
    }

    #[test]
    fn avuelo_mock_reflectance_maps_via_projected_utm_crs_when_available() {
        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(
            "../../../mock_datasets/AVUELO/AV320250228t154201_000_L2A_OE_5988d8f5_RFL_ORT_enhanced_v1.nc",
        );
        if !fixture.exists() {
            return;
        }
        let file = File::open(&fixture).unwrap();
        let dataset = "/reflectance";
        let mut geo = file
            .geolocation(dataset)
            .unwrap()
            .expect("AVUELO projected geolocation");
        geo.deduce_bounds = true;
        assert!(geo.is_projected());
        let projected = geo.projected.as_ref().unwrap();
        assert_eq!(projected.crs.epsg, Some(32_616));
        let shape = file.dataset_info(dataset).unwrap().shape;
        let preview = load_map_preview(&file, dataset, &shape, &geo, Some(0), 0, 2000).unwrap();
        assert!(preview.preview);
        assert!(preview.sampled);
        assert!(preview.aggregated);
        assert!(!preview.points.is_empty());
        assert!(preview.points.iter().all(|point| {
            (-83.60..=-83.50).contains(&point.longitude)
                && (8.94..=9.02).contains(&point.latitude)
                && point.footprint.is_some()
        }));
        let full = load_map_data(&file, dataset, &shape, &geo, Some(0), 0, 300).unwrap();
        assert!(full.sampled);
        assert!(full.aggregated);
        assert!(!full.points.is_empty());
        assert!(full.points.iter().all(|point| {
            (-83.60..=-83.50).contains(&point.longitude)
                && (8.94..=9.02).contains(&point.latitude)
                && point.footprint.is_some()
        }));
    }

    #[test]
    #[ignore = "manual performance measurement with local mock dataset"]
    fn benchmark_gome2_map_loading() {
        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../mock_datasets/GOME2/01/12/20130112080756Z_32344_gome.nc");
        if !fixture.exists() {
            return;
        }
        let file = open_dataset_reader(&fixture).unwrap();
        let path = "/MODE_NADIR/BAND_1A/OBSERVATIONS/radiance";
        let settings = Settings::load().unwrap();
        let geo = file
            .geolocation_with_rules(path, &settings.dataset_rules)
            .unwrap()
            .unwrap();
        let shape = file.dataset_info(path).unwrap().shape;
        let start = std::time::Instant::now();
        for _ in 0..5 {
            let map = load_map_data(&file, path, &shape, &geo, Some(0), 0, 30_000).unwrap();
            std::hint::black_box(map.points.len());
        }
        eprintln!(
            "GOME-2 map: {:.2} ms/load",
            start.elapsed().as_secs_f64() * 200.0
        );
    }

    #[test]
    #[ignore = "manual performance measurement with local EnMAP fixture"]
    fn benchmark_enmap_rgb_map_loading() {
        fn first_data_path(entry: &h5jive_data::Entry) -> Option<String> {
            if entry.name == "data" {
                return Some(entry.path.clone());
            }
            entry.children.iter().find_map(first_data_path)
        }

        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../mock_datasets/ENMAP/Tyrol_Austria_L1C.zip");
        if !fixture.exists() {
            return;
        }
        let mut file = File::open(&fixture).unwrap();
        let data = first_data_path(&file.tree).expect("cube data");
        let rgb = file
            .add_derived_view(h5jive_data::DerivedRecipe::rgb(data, [0, 10, 20]))
            .unwrap();
        let shape = file.dataset_info(&rgb).unwrap().shape;
        let geo = file.geolocation(&rgb).unwrap().unwrap();
        let display = crate::core::RgbDisplay {
            stretch: crate::core::RgbStretch::SharedPercentile,
            lower_percentile: 2.0,
            upper_percentile: 98.0,
            fixed_lower: 0.0,
            fixed_upper: 1.0,
            transfer: crate::core::RgbTransfer::Srgb,
            gamma: 2.2,
        };
        let stretch_cache = crate::core::RgbStretchSampleCache::default();
        let stretch_key = crate::core::RgbStretchSampleKey {
            file: 0,
            version: crate::core::DatasetVersion::default(),
            path: rgb.clone(),
            max_cells: 65_536,
        };
        for label in ["first", "cached"] {
            let start = std::time::Instant::now();
            let limits = crate::core::rgb_stretch_limits(
                &file,
                display,
                stretch_key.clone(),
                &stretch_cache,
                &|| false,
            )
            .unwrap();
            std::hint::black_box(limits);
            eprintln!(
                "EnMAP RGB stretch limits {label}: {:.2} ms",
                start.elapsed().as_secs_f64() * 1e3,
            );
        }
        for (label, preview, budget) in [("preview", true, 30_000), ("final 1M", false, 1_000_000)]
        {
            let request = MapLoadRequest::new(&rgb, &shape, &geo, budget).preview(preview);
            let start = std::time::Instant::now();
            let map = crate::core::load_map_data(&file, &request).unwrap();
            eprintln!(
                "EnMAP RGB map {label}: {:.2} s, {} points",
                start.elapsed().as_secs_f64(),
                map.points.len()
            );
            std::hint::black_box(map.ranges);
        }
        let rows = shape[1];
        let columns = shape[2];
        for grid in [256, 512] {
            let start = std::time::Instant::now();
            let samples = crate::core::load_rgb_samples(
                &file,
                &rgb,
                [0, rows, 0, columns],
                [grid, grid],
                grid * grid,
                &|| false,
            )
            .unwrap();
            eprintln!(
                "EnMAP RGB 2D {grid}x{grid}: {:.2} s, {} samples",
                start.elapsed().as_secs_f64(),
                samples.values.len()
            );
        }
    }

    #[test]
    #[ignore = "manual performance measurement with local FDR product"]
    fn benchmark_fdr_multi_time_map_loading() {
        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(
            "../../../mock_datasets/FDR/ESA_FDR_ATMOS__L1B_UVN__20090606_20251029T193846_v01_01.nc",
        );
        if !fixture.exists() {
            return;
        }
        let file = open_dataset_reader(&fixture).unwrap();
        let path = "/GOME/NIR/OBSERVATIONS/radiance_fdr";
        let settings = Settings::load().unwrap();
        let geo = file
            .geolocation_with_rules(path, &settings.dataset_rules)
            .unwrap()
            .unwrap();
        let shape = file.dataset_info(path).unwrap().shape;
        for run in 0..2 {
            let start = std::time::Instant::now();
            let map = load_map_data(&file, path, &shape, &geo, None, 0, 30_000).unwrap();
            eprintln!(
                "FDR multi-time map run {run}: {:.2} ms, {} points",
                start.elapsed().as_secs_f64() * 1_000.0,
                map.points.len()
            );
            std::hint::black_box(map.ranges);
        }
    }
}
