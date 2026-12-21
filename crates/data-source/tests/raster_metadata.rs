use h5jive_data::{File, TempWorkspace};
use std::io::Write as _;
use tiff::{
    encoder::{colortype, TiffEncoder},
    tags::Tag,
};
use zip::write::{FileOptions, ZipWriter};

#[test]
fn raster_metadata_coordinates_match_across_envi_geotiff_and_enmap() {
    let workspace = TempWorkspace::new("raster-metadata-parity").unwrap();
    let header = b"ENVI\nsamples = 2\nlines = 2\nbands = 3\ndata type = 1\nmap info = {Geographic Lat/Lon, 1, 1, -10, 50, 1, 1, WGS-84, units=Degrees}\nwavelength = {500, 600, 700}\nfwhm = {10, 20, 30}\nwavelength units = nm\n";
    let values = [1_u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
    let envi = workspace.path().join("scene.bsq");
    std::fs::write(workspace.path().join("scene.hdr"), header).unwrap();
    std::fs::write(&envi, values).unwrap();
    let zip = workspace.path().join("scene.zip");
    {
        let mut writer = ZipWriter::new(std::fs::File::create(&zip).unwrap());
        for (name, data) in [
            ("scene.hdr", header.as_slice()),
            ("scene.bsq", values.as_slice()),
        ] {
            writer
                .start_file(name, FileOptions::<()>::default())
                .unwrap();
            writer.write_all(data).unwrap();
        }
        writer.finish().unwrap();
    }
    let tiff = workspace.path().join("scene.tif");
    {
        let mut encoder = TiffEncoder::new(std::fs::File::create(&tiff).unwrap()).unwrap();
        let mut image = encoder.new_image::<colortype::RGB8>(2, 2).unwrap();
        image
            .encoder()
            .write_tag(Tag::ModelPixelScaleTag, &[1.0_f64, 1.0, 0.0][..])
            .unwrap();
        image
            .encoder()
            .write_tag(
                Tag::ModelTiepointTag,
                &[0.0_f64, 0.0, 0.0, -10.0, 50.0, 0.0][..],
            )
            .unwrap();
        image
            .encoder()
            .write_tag(
                Tag::GeoKeyDirectoryTag,
                &[
                    1_u16, 1, 0, 4, 1024, 0, 1, 2, 1025, 0, 1, 1, 2048, 0, 1, 4326, 2054, 0, 1,
                    9102,
                ][..],
            )
            .unwrap();
        image
            .write_data(&[1, 5, 9, 2, 6, 10, 3, 7, 11, 4, 8, 12])
            .unwrap();
    }
    let files = [
        File::open(&envi).unwrap(),
        File::open(&tiff).unwrap(),
        File::open(&zip).unwrap(),
    ];
    for (name, expected) in [
        ("latitude", vec![49.5, 49.5, 48.5, 48.5]),
        ("longitude", vec![-9.5, -8.5, -9.5, -8.5]),
        (
            "latitude_bounds",
            vec![
                50.0, 50.0, 49.0, 49.0, 50.0, 50.0, 49.0, 49.0, 49.0, 49.0, 48.0, 48.0, 49.0, 49.0,
                48.0, 48.0,
            ],
        ),
        (
            "longitude_bounds",
            vec![
                -10.0, -9.0, -9.0, -10.0, -9.0, -8.0, -8.0, -9.0, -10.0, -9.0, -9.0, -10.0, -9.0,
                -8.0, -8.0, -9.0,
            ],
        ),
    ] {
        let path = format!("/scene/derived/{name}");
        let shape = if name.ends_with("_bounds") {
            vec![2, 2, 4]
        } else {
            vec![2, 2]
        };
        for file in &files {
            assert_eq!(file.dataset_info(&path).unwrap().shape, shape);
            assert_eq!(
                file.values(&path, expected.len()).unwrap().data,
                expected,
                "{}: {name}",
                file.format.label()
            );
            assert!(file.values(&path, expected.len() - 1).is_err());
            assert!(file.dataset_info(&format!("{path}/trailing")).is_err());
            let axes = file.coordinate_axes(&path).unwrap();
            assert_eq!(axes.len(), shape.len());
            assert!(axes.iter().all(|axis| axis.variable.is_none()));
            if name.ends_with("_bounds") {
                let region = file.region(&path, &[1, 1, 1], &[1, 1, 2]).unwrap();
                assert_eq!(region.shape, [1, 1, 2]);
                assert_eq!(region.data, expected[13..15]);
            } else {
                assert!(file
                    .attributes(&path)
                    .unwrap()
                    .iter()
                    .any(|attribute| attribute.name == "bounds"
                        && attribute.value == format!("{path}_bounds")));
            }
        }
    }
    for name in ["wavelength", "fwhm"] {
        let path = format!("/scene/derived/{name}");
        assert_eq!(
            files[0].values(&path, 3).unwrap().data,
            files[2].values(&path, 3).unwrap().data
        );
        assert_eq!(files[0].axis_names(&path).unwrap(), ["band"]);
        assert_eq!(files[2].axis_names(&path).unwrap(), ["band"]);
        assert!(
            files[1].dataset_info(&path).is_err(),
            "TIFF must not invent spectral coordinates"
        );
    }
}
