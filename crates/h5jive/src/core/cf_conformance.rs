//! End-to-end evidence for GUI data consumers.
#[cfg(test)]
mod tests {
    //! End-to-end evidence for shared GUI data consumers, without GUI dependencies.
    use super::super::*;
    use h5jive_data::ValueEncoding;
    use std::{
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
    };

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            Self(std::env::temp_dir().join(format!(
                "h5jive-cf-views-{}-{}.h5",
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

    #[test]
    fn profile_zoom_window_recovers_native_samples_and_preserves_cf_masks() {
        let fixture = Fixture::new();
        let shape = [2, 10000];
        let mut stored = (0..20000).map(|i| i as f64 - 6000.).collect::<Vec<_>>();
        stored[4201] = -9999.;
        stored[4202] = -5000.; // Decodes to the stored fill marker, but remains valid.
        stored[4203] = f64::NAN;
        stored[14204] = f64::INFINITY;
        {
            let file = hdf5_metno::File::create(&fixture.0).unwrap();
            let dataset = file.new_dataset::<f64>().shape(shape).create("v").unwrap();
            dataset.write_raw(&stored).unwrap();
            for (name, value) in [
                ("_FillValue", -9999.),
                ("scale_factor", 2.),
                ("add_offset", 1.),
            ] {
                dataset
                    .new_attr::<f64>()
                    .create(name)
                    .unwrap()
                    .write_scalar(&value)
                    .unwrap();
            }
        }
        let file = File::open(&fixture.0).unwrap();
        let slice = ProfileSlice {
            x_axis: 1,
            y_axis: Some(0),
            pinned: vec![0; 2],
            y_indexes: "0,1".into(),
        };
        let visibility = ValueVisibility::default();
        let full = load_profile(&file, "/v", &shape, &slice, &visibility).unwrap();
        assert_eq!(full.lines[0].bins.len(), 4096);
        let detail = load_profile_range_with_cancel(
            &file,
            "/v",
            &shape,
            &slice,
            &visibility,
            [4200, 4300],
            4096,
            &|| false,
        )
        .unwrap();
        assert_eq!(detail.source_range, [4200, 4300]);
        assert_eq!(detail.x_len, 10000);
        assert_eq!(detail.lines[0].bins.len(), 100);
        assert_eq!(detail.lines[0].bins[2].first, -9999.);
        assert_eq!(detail.lines[0].bins[2].count, 1);
        for line in &detail.lines {
            for (offset, bin) in line.bins.iter().enumerate() {
                let raw = stored[line.index * 10000 + 4200 + offset];
                if raw.is_finite() && raw != -9999. {
                    assert_eq!(bin.count, 1);
                    assert_eq!(bin.first, raw * 2. + 1.);
                    assert_eq!(bin.last, bin.first);
                    assert_eq!(bin.min, bin.first);
                    assert_eq!(bin.max, bin.first);
                } else {
                    assert_eq!(bin.count, 0);
                }
            }
        }
        for range in [[10, 10], [0, 10001]] {
            assert!(load_profile_range_with_cancel(
                &file,
                "/v",
                &shape,
                &slice,
                &visibility,
                range,
                4096,
                &|| false
            )
            .is_err());
        }
        assert!(load_profile_range_with_cancel(
            &file,
            "/v",
            &shape,
            &slice,
            &visibility,
            [4200, 4300],
            4096,
            &|| true
        )
        .is_err());
    }

    fn assert_consumers(file: &File) {
        let shape = [1, 2, 2];
        let table = file
            .masked_region_with_encoding("/v", &[0, 0, 0], &shape, ValueEncoding::Physical)
            .unwrap();
        let classes = (0..4)
            .map(|i| SpecialValue::from_region(&table, i))
            .collect::<Vec<_>>();
        assert_eq!(classes, [Some(SpecialValue::Fill), None, None, None]);
        let slice = TableSlice::for_heatmap(&shape, true, PinnedDefault::Start);
        let tile = load_heatmap_tile_with_cancel(
            file,
            "/v",
            &shape,
            &slice,
            [0, 2, 0, 2],
            0.0,
            ValueEncoding::Physical,
            &|| false,
        )
        .unwrap();
        let preview = load_heatmap_overview_with_cancel(
            file,
            "/v",
            &shape,
            &slice,
            [0, 2, 0, 2],
            [2, 2],
            ValueEncoding::Physical,
            &|| false,
        )
        .unwrap();
        for image in [&tile, &preview] {
            assert_eq!(
                (0..4).map(|i| image.special_at(i)).collect::<Vec<_>>(),
                classes
            );
            assert!(image.ranges.linear.is_some());
        }
        let profile_slice = ProfileSlice {
            x_axis: 2,
            y_axis: Some(1),
            pinned: vec![0; 3],
            y_indexes: "0,1".into(),
        };
        let visibility = ValueVisibility::default();
        let profile = load_profile(file, "/v", &shape, &profile_slice, &visibility).unwrap();
        let preview = load_profile_preview_with_cancel(
            file,
            "/v",
            &shape,
            &profile_slice,
            &visibility,
            16,
            &|| false,
        )
        .unwrap();
        for profile in [&profile, &preview] {
            assert_eq!(
                profile
                    .lines
                    .iter()
                    .flat_map(|line| &line.bins)
                    .map(|bin| bin.count)
                    .sum::<usize>(),
                3
            );
        }
        let volume = load_volume_data_with_resolution_and_cancel(
            file,
            "/v",
            &shape,
            &VolumeSlice::new(&shape, false, PinnedDefault::Start),
            VolumeResolution::adaptive(100),
            ValueEncoding::Physical,
            &|| false,
        )
        .unwrap();
        assert_eq!(
            volume.specials.iter().filter(|&&class| class == 1).count(),
            1
        );
        assert_eq!(
            volume.specials.iter().filter(|&&class| class == 0).count(),
            3
        );
        let geo = Geolocation {
            latitude: "/lat".into(),
            longitude: "/lon".into(),
            latitude_bounds: None,
            longitude_bounds: None,
            projected: None,
            scan_direction: None,
            deduce_bounds: true,
            default_time: 0,
        };
        for batch_limit in [1, 4096] {
            // World and globe share this loader and its value classifications.
            let map = load_map_data_with_batch_limit_with_encoding(
                file,
                "/v",
                &shape,
                &geo,
                Some(0),
                0,
                4,
                batch_limit,
                ValueEncoding::Physical,
            )
            .unwrap();
            assert_eq!(
                map.points
                    .iter()
                    .filter(|p| p.special == Some(SpecialValue::Fill))
                    .count(),
                1
            );
            assert_eq!(map.points.iter().filter(|p| p.special.is_none()).count(), 3);
        }
        let stats = file
            .statistics_with_encoding("/v", 100, ValueEncoding::Physical)
            .unwrap();
        assert_eq!((stats.valid, stats.fill), (3, 1));
    }

    fn axes(file: &hdf5_metno::File) {
        file.new_dataset_builder()
            .with_data(&[0.0_f64, 1.0])
            .create("lat")
            .unwrap();
        file.new_dataset_builder()
            .with_data(&[0.0_f64, 1.0])
            .create("lon")
            .unwrap();
    }

    #[test]
    fn cf_gui_consumers_preserve_valid_decoded_fill_collisions() {
        let fixture = Fixture::new();
        {
            let file = hdf5_metno::File::create(&fixture.0).unwrap();
            axes(&file);
            let v = file
                .new_dataset::<i16>()
                .shape([1, 2, 2])
                .create("v")
                .unwrap();
            v.write_raw(&[-9_i16, 1, 2, 3]).unwrap();
            v.new_attr::<i16>()
                .create("_FillValue")
                .unwrap()
                .write_scalar(&-9_i16)
                .unwrap();
            v.new_attr::<f64>()
                .create("add_offset")
                .unwrap()
                .write_scalar(&-10.0)
                .unwrap();
            let scalar = file
                .new_dataset::<i16>()
                .shape(())
                .create("scalar")
                .unwrap();
            scalar.write_scalar(&1_i16).unwrap();
            scalar
                .new_attr::<i16>()
                .create("_FillValue")
                .unwrap()
                .write_scalar(&-9_i16)
                .unwrap();
            scalar
                .new_attr::<f64>()
                .create("add_offset")
                .unwrap()
                .write_scalar(&-10.0)
                .unwrap();
        }
        let file = File::open(&fixture.0).unwrap();
        assert_consumers(&file);
        let scalar = file
            .masked_region_with_encoding("/scalar", &[], &[], ValueEncoding::Physical)
            .unwrap();
        assert_eq!(scalar.data, [-9.0]);
        assert_eq!(SpecialValue::from_region(&scalar, 0), None);
    }

    #[test]
    fn cf_gui_consumers_preserve_adjacent_64_bit_integer_masks() {
        let fixture = Fixture::new();
        {
            let file = hdf5_metno::File::create(&fixture.0).unwrap();
            axes(&file);
            let marker = 9007199254740992_i64;
            let v = file
                .new_dataset::<i64>()
                .shape([1, 2, 2])
                .create("v")
                .unwrap();
            v.write_raw(&[marker, marker + 1, marker + 2, marker + 3])
                .unwrap();
            v.new_attr::<i64>()
                .create("missing_value")
                .unwrap()
                .write_scalar(&marker)
                .unwrap();
        }
        assert_consumers(&File::open(&fixture.0).unwrap());
    }

    #[test]
    fn cf_geographic_aggregation_keeps_averages_equal_to_stored_fill() {
        let fixture = Fixture::new();
        {
            let file = hdf5_metno::File::create(&fixture.0).unwrap();
            axes(&file);
            let lat = file
                .new_dataset::<f64>()
                .shape([2, 2])
                .create("lat2d")
                .unwrap();
            lat.write_raw(&[0.0, 0.0, 1.0, 1.0]).unwrap();
            let lon = file
                .new_dataset::<f64>()
                .shape([2, 2])
                .create("lon2d")
                .unwrap();
            lon.write_raw(&[0.0, 1.0, 0.0, 1.0]).unwrap();
            let lat_bounds = file
                .new_dataset::<f64>()
                .shape([2, 2, 4])
                .create("lat_bounds")
                .unwrap();
            lat_bounds
                .write_raw(&[
                    -0.5, -0.5, 0.5, 0.5, -0.5, -0.5, 0.5, 0.5, 0.5, 0.5, 1.5, 1.5, 0.5, 0.5, 1.5,
                    1.5,
                ])
                .unwrap();
            let lon_bounds = file
                .new_dataset::<f64>()
                .shape([2, 2, 4])
                .create("lon_bounds")
                .unwrap();
            lon_bounds
                .write_raw(&[
                    -0.5, 0.5, 0.5, -0.5, 0.5, 1.5, 1.5, 0.5, -0.5, 0.5, 0.5, -0.5, 0.5, 1.5, 1.5,
                    0.5,
                ])
                .unwrap();
            let v = file
                .new_dataset::<i16>()
                .shape([1, 2, 2])
                .create("v")
                .unwrap();
            v.write_raw(&[-9_i16, 1, 1, 1]).unwrap();
            v.new_attr::<i16>()
                .create("_FillValue")
                .unwrap()
                .write_scalar(&-9_i16)
                .unwrap();
            v.new_attr::<f64>()
                .create("add_offset")
                .unwrap()
                .write_scalar(&-10.0)
                .unwrap();
        }
        let file = File::open(&fixture.0).unwrap();
        let geo = Geolocation {
            latitude: "/lat2d".into(),
            longitude: "/lon2d".into(),
            latitude_bounds: Some("/lat_bounds".into()),
            longitude_bounds: Some("/lon_bounds".into()),
            projected: None,
            scan_direction: None,
            deduce_bounds: false,
            default_time: 0,
        };
        let map = load_map_data_with_encoding(
            &file,
            "/v",
            &[1, 2, 2],
            &geo,
            Some(0),
            0,
            1,
            ValueEncoding::Physical,
        )
        .unwrap();
        assert!(map.aggregated);
        assert!(!map.points.is_empty() && map.points.len() < 4);
        assert!(map
            .points
            .iter()
            .all(|point| point.value == -9.0 && point.special.is_none()));
    }
}
