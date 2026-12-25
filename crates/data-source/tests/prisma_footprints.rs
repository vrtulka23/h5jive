#[path = "support/prisma.rs"]
#[allow(dead_code)]
mod support;
use h5jive_data::{DerivedRecipe, File, OpenOptions, ProductOptions, TempWorkspace, ValueEncoding};

const DATA: &str = "/PRISMA/HCO/VNIR/data";
const LAT: &str = "/PRISMA/HCO/VNIR/latitude_bounds";
const LON: &str = "/PRISMA/HCO/VNIR/longitude_bounds";
const SOURCE_LAT: &str = "/HDFEOS/SWATHS/PRS_L1_HCO/Geolocation Fields/Latitude_VNIR";

fn coordinate(row: f64, column: f64) -> [f64; 2] {
    [
        50. - row * 0.0003 + column * 0.00004 + row * column * 0.00000001,
        10. + column * 0.0004 + row * 0.00002 + row * column * 0.00000002,
    ]
}
fn near(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 2e-11, "{actual} != {expected}");
}
fn same(left: &h5jive_data::Region, right: &h5jive_data::Region) {
    assert_eq!(left.shape, right.shape);
    for i in 0..left.data.len() {
        assert_eq!(left.is_missing(i), right.is_missing(i));
        if !left.is_missing(i) {
            assert_eq!(left.data[i].to_bits(), right.data[i].to_bits());
        } else {
            assert!(left.data[i].is_nan() && right.data[i].is_nan());
        }
    }
}

#[test]
fn prisma_estimated_corners_share_edges_and_preserve_tiled_partial_reads() {
    let workspace = TempWorkspace::new("prisma-footprint-grid").unwrap();
    let path = workspace.path().join("grid.he5");
    support::footprint_fixture(&path, 67, 68, |r, c| coordinate(r as f64, c as f64));
    let file = File::open(&path).unwrap();
    assert_eq!(file.dataset_info(LAT).unwrap().shape, [67, 68, 4]);
    assert_eq!(file.axis_names(LAT).unwrap(), ["line", "sample", "corner"]);
    let whole = file
        .geographic_coordinate_pair(LAT, LON, &[0, 0, 0], &[67, 68, 4], ValueEncoding::Physical)
        .unwrap();
    assert!(whole
        .0
        .missing
        .as_ref()
        .unwrap()
        .iter()
        .all(|missing| !missing));
    for &(r, c) in &[(0, 0), (0, 67), (66, 0), (66, 67), (63, 63), (64, 64)] {
        let expected = [
            coordinate(r as f64 - 0.5, c as f64 - 0.5),
            coordinate(r as f64 - 0.5, c as f64 + 0.5),
            coordinate(r as f64 + 0.5, c as f64 + 0.5),
            coordinate(r as f64 + 0.5, c as f64 - 0.5),
        ];
        let pixel = file
            .geographic_coordinate_pair(LAT, LON, &[r, c, 0], &[1, 1, 4], ValueEncoding::Stored)
            .unwrap();
        for i in 0..4 {
            near(pixel.0.data[i], expected[i][0]);
            near(pixel.1.data[i], expected[i][1]);
            assert_eq!(
                pixel.0.data[i].to_bits(),
                whole.0.data[(r * 68 + c) * 4 + i].to_bits()
            );
            assert_eq!(
                pixel.1.data[i].to_bits(),
                whole.1.data[(r * 68 + c) * 4 + i].to_bits()
            );
        }
    }
    for r in 0..67 {
        for c in 0..68 {
            let first = (r * 68 + c) * 4;
            for region in [&whole.0, &whole.1] {
                if c + 1 < 68 {
                    let next = first + 4;
                    assert_eq!(
                        region.data[first + 1].to_bits(),
                        region.data[next].to_bits()
                    );
                    assert_eq!(
                        region.data[first + 2].to_bits(),
                        region.data[next + 3].to_bits()
                    );
                }
                if r + 1 < 67 {
                    let next = first + 68 * 4;
                    assert_eq!(
                        region.data[first + 3].to_bits(),
                        region.data[next].to_bits()
                    );
                    assert_eq!(
                        region.data[first + 2].to_bits(),
                        region.data[next + 1].to_bits()
                    );
                }
            }
        }
    }
    let partial = file
        .geographic_coordinate_pair(LAT, LON, &[63, 63, 1], &[3, 4, 2], ValueEncoding::Physical)
        .unwrap();
    same(
        &partial.0,
        &file
            .masked_region_with_encoding(LAT, &[63, 63, 1], &[3, 4, 2], ValueEncoding::Physical)
            .unwrap(),
    );
    same(
        &partial.1,
        &file.masked_region(LON, &[63, 63, 1], &[3, 4, 2]).unwrap(),
    );
    assert!(file.region(LAT, &[0, 0, 3], &[1, 1, 2]).is_err());
    assert!(file.region(LAT, &[67, 0, 0], &[1, 1, 4]).is_err());
}

#[test]
fn prisma_footprint_metadata_marks_estimates_and_keeps_native_geography() {
    let workspace = TempWorkspace::new("prisma-footprint-metadata").unwrap();
    let path = workspace.path().join("scene.he5");
    support::footprint_fixture(&path, 4, 5, |r, c| coordinate(r as f64, c as f64));
    let mut file = File::open(&path).unwrap();
    let geo = file.geolocation(DATA).unwrap().unwrap();
    assert_eq!(geo.latitude_bounds.as_deref(), Some(LAT));
    assert_eq!(geo.longitude_bounds.as_deref(), Some(LON));
    let center = file.values(&geo.latitude, 20).unwrap();
    let original = file.values(SOURCE_LAT, 20).unwrap();
    assert_eq!(center.data, original.data);
    for (bounds, coordinate) in [(LAT, &geo.latitude), (LON, &geo.longitude)] {
        let attrs = file.attributes(bounds).unwrap();
        assert!(attrs
            .iter()
            .any(|a| a.name == "boundary_status" && a.value == "estimated"));
        assert!(attrs
            .iter()
            .any(|a| a.name == "bounds_method" && a.value == "center_grid_bilinear_v1"));
        assert!(!attrs.iter().any(|a| a.name == "standard_name"));
        let parent_units = file
            .attributes(coordinate)
            .unwrap()
            .into_iter()
            .find(|a| a.name == "units")
            .unwrap()
            .value;
        assert!(attrs
            .iter()
            .any(|a| a.name == "units" && a.value == parent_units));
    }
    let coordinates = file.auxiliary_coordinates(DATA).unwrap();
    assert!(coordinates
        .iter()
        .any(|c| c.path == LAT && c.is_derived && c.shape == [4, 5, 4]));
    assert!(coordinates
        .iter()
        .any(|c| c.path == geo.latitude && !c.is_derived));
    let rgb = file
        .add_derived_view(DerivedRecipe::rgb(DATA, [2, 1, 0]))
        .unwrap();
    assert_eq!(
        file.geolocation(&rgb)
            .unwrap()
            .unwrap()
            .latitude_bounds
            .as_deref(),
        Some(LAT)
    );
    let values = file.region(DATA, &[0, 0, 0], &[3, 4, 5]).unwrap().data;
    let stats = file.statistics(DATA, 60).unwrap();
    drop(file);
    let disabled = File::open_with_options(
        &path,
        OpenOptions {
            products: ProductOptions {
                prisma_infer_footprints: false,
                ..Default::default()
            },
            ..Default::default()
        },
    )
    .unwrap();
    assert!(disabled
        .geolocation(DATA)
        .unwrap()
        .unwrap()
        .latitude_bounds
        .is_none());
    assert!(disabled.dataset_info(LAT).is_err());
    assert_eq!(
        disabled.region(DATA, &[0, 0, 0], &[3, 4, 5]).unwrap().data,
        values
    );
    let other = disabled.statistics(DATA, 60).unwrap();
    assert_eq!(stats.valid, other.valid);
    assert_eq!(stats.mean, other.mean);
}

#[test]
fn prisma_estimated_corners_wrap_the_dateline_without_spanning_the_world() {
    let workspace = TempWorkspace::new("prisma-footprint-dateline").unwrap();
    let path = workspace.path().join("dateline.he5");
    let wrap = |lon: f64| (lon + 180.).rem_euclid(360.) - 180.;
    support::footprint_fixture(&path, 3, 4, |r, c| {
        [10. - r as f64 * 0.0003, wrap(179.9995 + c as f64 * 0.0004)]
    });
    let file = File::open(&path).unwrap();
    let lon = file.region(LON, &[0, 0, 0], &[3, 4, 4]).unwrap();
    for r in 0..3 {
        for c in 0..4 {
            for (corner, delta) in [(0, -0.5), (1, 0.5), (2, 0.5), (3, -0.5)] {
                near(
                    lon.data[(r * 4 + c) * 4 + corner],
                    wrap(179.9995 + (c as f64 + delta) * 0.0004),
                );
                assert!(!lon.is_missing((r * 4 + c) * 4 + corner));
            }
        }
    }
}

#[test]
fn prisma_estimated_footprints_keep_missing_masks_and_reject_bad_neighborhoods() {
    let workspace = TempWorkspace::new("prisma-footprint-invalid").unwrap();
    for kind in ["missing", "fold", "jump", "degenerate"] {
        let path = workspace.path().join(format!("{kind}.he5"));
        support::footprint_fixture(&path, 5, 5, |r, c| match kind {
            "missing" if r == 2 && c == 2 => [f64::NAN, 10.],
            "fold" => [
                50. - r as f64 * 0.0003,
                10. + if r == 2 {
                    -(c as f64) * 0.0004
                } else {
                    c as f64 * 0.0004
                },
            ],
            "jump" => [
                50. - r as f64 * 0.0003 + if r >= 2 { 10. } else { 0. },
                10. + c as f64 * 0.0004,
            ],
            "degenerate" => [50., 10. + c as f64 * 0.0004],
            _ => coordinate(r as f64, c as f64),
        });
        let file = File::open(&path).unwrap();
        let pair = file
            .geographic_coordinate_pair(LAT, LON, &[1, 1, 0], &[1, 1, 4], ValueEncoding::Physical)
            .unwrap();
        for region in [&pair.0, &pair.1] {
            assert!(region.data.iter().all(|value| value.is_nan()));
            assert!(region
                .missing
                .as_ref()
                .unwrap()
                .iter()
                .all(|missing| *missing));
        }
        same(
            &pair.0,
            &file.masked_region(LAT, &[1, 1, 0], &[1, 1, 4]).unwrap(),
        );
        same(
            &pair.1,
            &file.masked_region(LON, &[1, 1, 0], &[1, 1, 4]).unwrap(),
        );
    }
    let path = workspace.path().join("fill.he5");
    support::footprint_fixture(&path, 5, 5, |r, c| {
        if r == 2 && c == 2 {
            [-9999., 10.]
        } else {
            coordinate(r as f64, c as f64)
        }
    });
    {
        let native = hdf5_metno::File::open_rw(&path).unwrap();
        native
            .dataset(SOURCE_LAT)
            .unwrap()
            .new_attr::<f64>()
            .shape(())
            .create("_FillValue")
            .unwrap()
            .write_scalar(&-9999.)
            .unwrap();
    }
    let file = File::open(&path).unwrap();
    assert!(file
        .region(LAT, &[1, 1, 0], &[1, 1, 4])
        .unwrap()
        .missing
        .unwrap()
        .iter()
        .all(|missing| *missing));
}

#[test]
fn prisma_footprint_settings_and_small_grids_have_explicit_fallbacks() {
    let workspace = TempWorkspace::new("prisma-footprint-options").unwrap();
    let path = workspace.path().join("grid.he5");
    support::footprint_fixture(&path, 3, 4, |r, c| coordinate(r as f64, c as f64));
    let expected = {
        let file = File::open(&path).unwrap();
        file.region(LAT, &[0, 0, 0], &[3, 4, 4]).unwrap()
    };
    {
        let file = File::open_with_options(
            &path,
            OpenOptions {
                products: ProductOptions {
                    prisma_footprint_cache_tiles: 1,
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .unwrap();
        same(
            &expected,
            &file.region(LAT, &[0, 0, 0], &[3, 4, 4]).unwrap(),
        );
    }
    {
        let file = File::open_with_options(
            &path,
            OpenOptions {
                products: ProductOptions {
                    prisma_footprint_max_spacing: 1.,
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .unwrap();
        assert!(file
            .region(LAT, &[0, 0, 0], &[3, 4, 4])
            .unwrap()
            .missing
            .unwrap()
            .iter()
            .all(|missing| *missing));
    }
    for shape in [[1, 3], [3, 1]] {
        let path = workspace
            .path()
            .join(format!("small-{}-{}.he5", shape[0], shape[1]));
        support::footprint_fixture(&path, shape[0], shape[1], |r, c| {
            coordinate(r as f64, c as f64)
        });
        let file = File::open(&path).unwrap();
        assert!(file
            .geolocation(DATA)
            .unwrap()
            .unwrap()
            .latitude_bounds
            .is_none());
        assert!(file.dataset_info(LAT).is_err());
    }
}

#[test]
fn prisma_estimated_corners_respect_polar_and_outer_edge_limits() {
    let workspace = TempWorkspace::new("prisma-footprint-polar").unwrap();
    let path = workspace.path().join("polar.he5");
    support::footprint_fixture(&path, 3, 4, |r, c| {
        [89.99999 - r as f64 * 0.0003, 15. + c as f64 * 0.0004]
    });
    let file = File::open(&path).unwrap();
    let edge = file.region(LAT, &[0, 0, 0], &[1, 4, 4]).unwrap();
    assert!(edge.missing.unwrap().iter().all(|missing| *missing));
    let interior = file.region(LAT, &[1, 0, 0], &[1, 4, 4]).unwrap();
    assert!(interior
        .data
        .iter()
        .all(|value| value.is_finite() && *value <= 90.));
    assert!(file
        .geographic_footprint_block_is_valid(LAT, LON, &[1, 0], &[2, 4])
        .unwrap());
    assert!(!file
        .geographic_footprint_block_is_valid(LAT, LON, &[0, 0], &[3, 4])
        .unwrap());
}
