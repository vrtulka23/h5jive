#[path = "support/prisma.rs"]
#[allow(dead_code)]
mod support;
use h5jive_data::{
    DerivedRecipe, File, FileFormat, Kind, OpenOptions, ProductOptions, RgbPreset,
    SpectralDefaults, TempWorkspace, ValueEncoding,
};

const VNIR: &str = "/PRISMA/HCO/VNIR/data";
const SWIR: &str = "/PRISMA/HCO/SWIR/data";
const RAW: &str = "/HDFEOS/SWATHS/PRS_L1_HCO/Data Fields/VNIR_Cube";

#[test]
fn product_options_hide_enmap_quality_layers_without_changing_cube() {
    use std::io::{Cursor, Write};
    let workspace = TempWorkspace::new("enmap-product-options").unwrap();
    let path = workspace.path().join("scene.zip");
    let mut quality = Vec::new();
    tiff::encoder::TiffEncoder::new(Cursor::new(&mut quality))
        .unwrap()
        .new_image::<tiff::encoder::colortype::Gray8>(3, 2)
        .unwrap()
        .write_data(&[0, 1, 2, 3, 4, 5])
        .unwrap();
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    for (name, bytes) in [
        (
            "scene.hdr",
            b"ENVI\nsamples = 3\nlines = 2\nbands = 1\ndata type = 1\n".as_slice(),
        ),
        ("scene.bsq", &[10, 11, 12, 13, 14, 15]),
        ("quality.tif", quality.as_slice()),
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap();
    let visible = File::open(&path).unwrap();
    let hidden = File::open_with_options(
        &path,
        OpenOptions {
            products: ProductOptions {
                enmap_show_quality: false,
                ..Default::default()
            },
            ..Default::default()
        },
    )
    .unwrap();
    assert!(visible.tree.children.iter().any(|e| e.path == "/quality"));
    assert!(!hidden.tree.children.iter().any(|e| e.path == "/quality"));
    assert_eq!(
        hidden.values("/scene/data", 6).unwrap().data,
        visible.values("/scene/data", 6).unwrap().data
    );
    assert_eq!(
        hidden.values("/quality", 6).unwrap().data,
        [0., 1., 2., 3., 4., 5.]
    );
}

#[test]
fn prisma_l1_permutation_keeps_native_pixels_and_source_band_identity() {
    let workspace = TempWorkspace::new("prisma-order").unwrap();
    let path = workspace.path().join("scene.he5");
    support::fixture(&path);
    let file = File::open(&path).unwrap();
    assert_eq!(file.format, FileFormat::Prisma);
    assert_eq!(file.dataset_info(VNIR).unwrap().shape, [3, 2, 3]);
    assert_eq!(file.dataset_info(RAW).unwrap().shape, [2, 5, 3]);
    assert_eq!(
        file.values("/PRISMA/HCO/VNIR/wavelength", 3).unwrap().data,
        [450., 550., 700.]
    );
    assert_eq!(
        file.values("/PRISMA/HCO/VNIR/fwhm", 3).unwrap().data,
        [4.5, 5.5, 7.]
    );
    assert_eq!(
        file.values("/PRISMA/HCO/VNIR/source_band", 3).unwrap().data,
        [4., 3., 2.]
    );
    assert_eq!(
        file.spectral_wavelengths(VNIR).unwrap().unwrap(),
        [450., 550., 700.]
    );
    assert!(file
        .spectral_wavelengths("/PRISMA/HCO/VNIR/quality")
        .unwrap()
        .is_none());
    let whole = file.values(VNIR, 18).unwrap().data;
    for band in 0..3 {
        let source_band = [3, 2, 1][band];
        for row in 0..2 {
            let raw = file
                .region(RAW, &[row, source_band, 0], &[1, 1, 3])
                .unwrap();
            assert_eq!(whole[band * 6 + row * 3..band * 6 + row * 3 + 3], raw.data);
        }
    }
    assert_eq!(
        file.region(VNIR, &[1, 1, 1], &[2, 1, 2]).unwrap().data,
        [121., 65535., 111., 112.]
    );
    assert!(file.region(VNIR, &[2, 0, 0], &[2, 1, 1]).is_err());
    assert!(file.region(VNIR, &[0, 0], &[1, 1]).is_err());
    assert!(file.region(VNIR, &[0, 0, 0], &[0, 1, 1]).is_err());
    assert!(file.values(VNIR, 17).is_err());
    assert_eq!(file.scalar_text("/description").unwrap(), "fixture");
    assert_eq!(
        file.cf_region_with_encoding("/wide", &[0], &[2], ValueEncoding::Physical)
            .unwrap()
            .missing,
        [false, true]
    );
}

#[test]
fn prisma_l1_calibration_preserves_zero_and_stored_missing_markers() {
    let workspace = TempWorkspace::new("prisma-radiance").unwrap();
    let path = workspace.path().join("scene.he5");
    support::fixture(&path);
    let file = File::open(&path).unwrap();
    let stored = file.region(VNIR, &[0, 0, 0], &[3, 2, 3]).unwrap();
    let physical = file
        .masked_region_with_encoding(VNIR, &[0, 0, 0], &[3, 2, 3], ValueEncoding::Physical)
        .unwrap();
    assert_eq!(stored.data[0], 0.);
    assert_eq!(physical.data[0], -2.);
    assert!(!physical.is_missing(0));
    for index in 0..stored.data.len() {
        assert_eq!(physical.is_missing(index), stored.data[index] == 65535.);
        if !physical.is_missing(index) {
            assert!((physical.data[index] - (stored.data[index] / 10. - 2.)).abs() < 1e-12);
        }
    }
    let values = file
        .values_with_encoding(VNIR, 18, ValueEncoding::Physical)
        .unwrap();
    assert_eq!(physical.data, values.data);
    assert_eq!(file.numeric_packing(RAW).unwrap(), None);
    assert_eq!(file.numeric_packing(VNIR).unwrap().unwrap().add_offset, -2.);
    assert_eq!(
        file.values_with_encoding("/PRISMA/PCO/PAN/data", 24, ValueEncoding::Physical)
            .unwrap()
            .data[10],
        -1.
    );
    let quality = file
        .region("/PRISMA/HCO/VNIR/quality", &[0, 0, 0], &[1, 1, 3])
        .unwrap();
    assert_eq!(quality.data, [1., 2., 3.]);
    assert_eq!(
        file.numeric_packing("/PRISMA/HCO/VNIR/quality").unwrap(),
        None
    );
    assert!(file
        .attributes(VNIR)
        .unwrap()
        .iter()
        .any(|a| a.name == "units" && a.value == "W/m^2/sr/um"));
    let stats = file
        .statistics_with_encoding(VNIR, 18, ValueEncoding::Physical)
        .unwrap();
    assert_eq!(stats.valid, 17);
}

#[test]
fn prisma_l1_geolocation_and_rgb_use_the_supplied_detector_grids() {
    let workspace = TempWorkspace::new("prisma-geography").unwrap();
    let path = workspace.path().join("scene.he5");
    support::fixture(&path);
    let mut file = File::open_with_options(
        &path,
        OpenOptions {
            spectral: Some(SpectralDefaults {
                tolerance: 1.,
                rgb_presets: vec![RgbPreset::new("Natural", [700., 550., 450.]).unwrap()],
            }),
            ..Default::default()
        },
    )
    .unwrap();
    let geo = file.geolocation(VNIR).unwrap().unwrap();
    assert_eq!(geo.latitude, "/PRISMA/HCO/VNIR/latitude");
    assert_eq!(
        file.values(&geo.latitude, 6).unwrap().data,
        file.values(
            "/HDFEOS/SWATHS/PRS_L1_HCO/Geolocation Fields/Latitude_VNIR",
            6
        )
        .unwrap()
        .data
    );
    let swir_geo = file.geolocation(SWIR).unwrap().unwrap();
    assert_ne!(
        file.values(&geo.latitude, 6).unwrap().data,
        file.values(&swir_geo.latitude, 6).unwrap().data
    );
    assert_eq!(
        file.dataset_info("/PRISMA/PCO/PAN/latitude").unwrap().shape,
        [4, 6]
    );
    assert!(file
        .attributes(&geo.latitude)
        .unwrap()
        .iter()
        .any(|a| a.name == "bounds" && a.value == "/PRISMA/HCO/VNIR/latitude_bounds"));
    let rgb = file
        .add_derived_view(DerivedRecipe::rgb(VNIR, [2, 1, 0]))
        .unwrap();
    assert_eq!(file.spectrum_sources(&rgb).unwrap(), [VNIR]);
    let values = file.region(&rgb, &[0, 0, 1], &[3, 1, 1]).unwrap();
    assert!((values.data[0] + 0.9).abs() < 1e-12);
    assert!((values.data[1] - 0.1).abs() < 1e-12);
    assert!((values.data[2] - 1.1).abs() < 1e-12);
    let cross =
        DerivedRecipe::rgb_product("Unregistered", [(VNIR, 0), (SWIR, 0), (VNIR, 1)]).unwrap();
    assert!(file.derived_plan(&cross).is_err());
    assert!(file
        .derived_views()
        .iter()
        .all(|recipe| !recipe.source().ends_with("/quality")));
}

#[test]
fn prisma_zip_and_he5_match_and_product_views_are_read_only() {
    let workspace = TempWorkspace::new("prisma-bundle").unwrap();
    let path = workspace.path().join("scene.he5");
    support::fixture(&path);
    let zip = workspace.path().join("scene.zip");
    support::bundle(&path, &zip, &["nested/scene.he5"]);
    let native = File::open(&path).unwrap();
    let bundled = File::open(&zip).unwrap();
    for dataset in [
        VNIR,
        SWIR,
        "/PRISMA/HRC/VNIR/data",
        "/PRISMA/PCO/PAN/data",
        RAW,
    ] {
        assert_eq!(
            native.dataset_info(dataset).unwrap().shape,
            bundled.dataset_info(dataset).unwrap().shape
        );
        assert_eq!(
            native
                .values_with_encoding(dataset, 100, ValueEncoding::Physical)
                .unwrap()
                .data,
            bundled
                .values_with_encoding(dataset, 100, ValueEncoding::Physical)
                .unwrap()
                .data
        );
    }
    assert!(bundled.validate_cell_edit(VNIR, "1").is_err());
    assert!(native.validate_cell_edit(VNIR, "1").is_err());
    let bad = workspace.path().join("ambiguous.zip");
    support::bundle(&path, &bad, &["a.he5", "b.he5"]);
    assert!(File::open(&bad)
        .err()
        .unwrap()
        .to_string()
        .contains("exactly one"));
    let unsafe_zip = workspace.path().join("unsafe.zip");
    support::bundle(&path, &unsafe_zip, &["../scene.he5"]);
    assert!(File::open(&unsafe_zip)
        .err()
        .unwrap()
        .to_string()
        .contains("Unsafe"));
    let truncated = workspace.path().join("truncated.zip");
    let mut bytes = std::fs::read(&zip).unwrap();
    bytes.truncate(bytes.len() / 2);
    std::fs::write(&truncated, bytes).unwrap();
    assert!(File::open(&truncated).is_err());
    let bogus = workspace.path().join("bogus.he5");
    std::fs::write(&bogus, b"not an HDF5 product").unwrap();
    let malformed = workspace.path().join("malformed.zip");
    support::bundle(&bogus, &malformed, &["scene.he5"]);
    assert!(File::open(&malformed).is_err());
}

#[test]
fn prisma_product_options_filter_browser_entries_without_changing_samples() {
    let workspace = TempWorkspace::new("prisma-options").unwrap();
    let path = workspace.path().join("scene.he5");
    support::fixture(&path);
    let file = File::open_with_options(
        &path,
        OpenOptions {
            products: ProductOptions {
                prisma_swaths: [true, false, true, false],
                prisma_show_quality: false,
                prisma_show_native: false,
                ..Default::default()
            },
            ..Default::default()
        },
    )
    .unwrap();
    fn paths(entry: &h5jive_data::Entry, output: &mut Vec<String>) {
        output.push(entry.path.clone());
        for child in &entry.children {
            paths(child, output);
        }
    }
    let mut listed = Vec::new();
    paths(&file.tree, &mut listed);
    assert!(listed.contains(&VNIR.to_owned()));
    assert!(!listed.iter().any(|p| p.starts_with("/HDFEOS")
        || p.starts_with("/PRISMA/HRC")
        || p.ends_with("/quality")));
    assert_eq!(
        file.region(RAW, &[0, 3, 1], &[1, 1, 1]).unwrap().data,
        [31.]
    );
    assert_eq!(
        file.region(VNIR, &[0, 0, 1], &[1, 1, 1]).unwrap().data,
        [31.]
    );
    assert_eq!(
        file.spectral_wavelengths("/PRISMA/HRC/VNIR/data")
            .unwrap()
            .unwrap(),
        [450., 550., 700.]
    );
    let limited = File::open_with_options(
        &path,
        OpenOptions {
            max_objects: 3,
            max_depth: 2,
            ..Default::default()
        },
    )
    .unwrap();
    fn count(entry: &h5jive_data::Entry) -> usize {
        entry.children.iter().map(|child| 1 + count(child)).sum()
    }
    assert!(count(&limited.tree) <= 3);
    assert!(matches!(limited.tree.kind, Kind::Group));
}

#[test]
fn prisma_invalid_metadata_is_rejected_without_guessing_calibration() {
    let workspace = TempWorkspace::new("prisma-invalid").unwrap();
    for (name, attribute, values) in [
        ("scale", "ScaleFactor_Vnir", vec![0.]),
        ("centers", "List_Cw_Vnir", vec![0., 550., 550., 450., 0.]),
    ] {
        let path = workspace.path().join(format!("{name}.he5"));
        support::fixture(&path);
        {
            let raw = hdf5_metno::File::open_rw(&path).unwrap();
            raw.attr(attribute).unwrap().write_raw(&values).unwrap();
        }
        assert!(File::open(&path).is_err());
    }
    let path = workspace.path().join("level.he5");
    support::fixture(&path);
    {
        let raw = hdf5_metno::File::open_rw(&path).unwrap();
        raw.attr("Processing_Level")
            .unwrap()
            .write_scalar(&hdf5_metno::types::FixedAscii::<2>::from_ascii("2D").unwrap())
            .unwrap();
    }
    assert!(File::open(&path)
        .err()
        .unwrap()
        .to_string()
        .contains("Processing_Level"));
}

// Supplemental local-product check; deterministic fixtures above are the CI evidence.
#[test]
fn prisma_local_product_reference_windows() {
    let Some(path) = std::env::var_os("H5JIVE_PRISMA_TEST_PRODUCT") else {
        return;
    };
    let file = File::open_with_options(
        std::path::Path::new(&path),
        OpenOptions {
            spectral: Some(SpectralDefaults {
                tolerance: 30.,
                rgb_presets: vec![RgbPreset::new("Natural", [650., 550., 470.]).unwrap()],
            }),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(!file.derived_views().is_empty());
    for recipe in file.derived_views() {
        let pixel = file
            .region(&recipe.path(), &[0, 420, 510], &[3, 1, 1])
            .unwrap();
        assert_eq!(pixel.data.len(), 3);
        assert!(file.geolocation(&recipe.path()).unwrap().is_some());
    }
    for (detector, bands, raw_band) in [("VNIR", 63, 65), ("SWIR", 171, 170)] {
        let normalized = format!("/PRISMA/HCO/{detector}/data");
        assert_eq!(
            file.dataset_info(&normalized).unwrap().shape,
            [bands, 1000, 1000]
        );
        let source = format!("/HDFEOS/SWATHS/PRS_L1_HCO/Data Fields/{detector}_Cube");
        let raw = file
            .region(&source, &[420, raw_band, 510], &[2, 1, 3])
            .unwrap();
        let stored = file
            .region(&normalized, &[0, 420, 510], &[1, 2, 3])
            .unwrap();
        let physical = file
            .region_with_encoding(
                &normalized,
                &[0, 420, 510],
                &[1, 2, 3],
                ValueEncoding::Physical,
            )
            .unwrap();
        assert_eq!(stored.data, raw.data);
        for (&dn, &radiance) in raw.data.iter().zip(&physical.data) {
            assert!((radiance - dn / 100.).abs() < 1e-12);
        }
        println!(
            "{detector}: raw {:?}, physical {:?}",
            raw.data, physical.data
        );
    }
    assert_eq!(
        file.dataset_info("/PRISMA/PCO/PAN/data").unwrap().shape,
        [6000, 6000]
    );
}
