use super::super::super::*;

#[cfg(test)]
mod tests {
    use super::super::geospatial_point_budget;
    use super::*;
    use h5jive_data::{
        export_subset, inspect_subset_product_with_rules, MosaicMethod, MosaicSampling,
        SubsetBounds, SubsetMode, SubsetRequest,
    };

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
        assert!(super::super::regular_grid_axes(&file, &shape, &geolocation));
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
        let controls = GeoViewControls::new(true, false);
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
