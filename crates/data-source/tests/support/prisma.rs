use hdf5_metno::{types::FixedAscii, File};
use std::{io::Write, path::Path};

pub fn fixture(path: &Path) {
    let file = File::create(path).unwrap();
    file.new_attr::<FixedAscii<2>>()
        .shape(())
        .create("Processing_Level")
        .unwrap()
        .write_scalar(&FixedAscii::<2>::from_ascii("1").unwrap())
        .unwrap();
    for (suffix, centers, widths) in [
        (
            "Vnir",
            vec![0., 700., 550., 450., 0.],
            vec![0., 7., 5.5, 4.5, 0.],
        ),
        ("Swir", vec![1500., 1000., 0.], vec![15., 10., 0.]),
    ] {
        for (prefix, values) in [("List_Cw", centers), ("List_Fwhm", widths)] {
            file.new_attr_builder()
                .with_data(&values)
                .create(format!("{prefix}_{suffix}").as_str())
                .unwrap();
        }
    }
    for suffix in ["Vnir", "Swir", "Pan"] {
        for (prefix, value) in [("ScaleFactor", 10_f32), ("Offset", 2_f32)] {
            file.new_attr::<f32>()
                .shape(())
                .create(format!("{prefix}_{suffix}").as_str())
                .unwrap()
                .write_scalar(&value)
                .unwrap();
        }
    }
    for swath in ["HCO", "HRC", "PCO", "PRC"] {
        let group = file
            .create_group(&format!("/HDFEOS/SWATHS/PRS_L1_{swath}"))
            .unwrap();
        let data = group.create_group("Data Fields").unwrap();
        let geo = group.create_group("Geolocation Fields").unwrap();
        if swath.starts_with('H') {
            for (detector, bands) in [("VNIR", 5), ("SWIR", 3)] {
                let mut values: Vec<u16> = (0..2)
                    .flat_map(|row| {
                        (0..bands).flat_map(move |band| {
                            (0..3).map(move |col| (row * 100 + band * 10 + col) as u16)
                        })
                    })
                    .collect();
                if detector == "VNIR" {
                    values[9] = 0;
                    values[23] = 65535;
                }
                let cube = data
                    .new_dataset::<u16>()
                    .shape([2, bands, 3])
                    .chunk([1, bands, 3])
                    .deflate(1)
                    .create(format!("{detector}_Cube").as_str())
                    .unwrap();
                cube.write_raw(&values).unwrap();
                cube.new_attr::<u16>()
                    .shape(())
                    .create("_FillValue")
                    .unwrap()
                    .write_scalar(&65535)
                    .unwrap();
                let errors: Vec<u8> = (0..values.len()).map(|index| (index % 4) as u8).collect();
                data.new_dataset::<u8>()
                    .shape([2, bands, 3])
                    .create(format!("{detector}_PIXEL_SAT_ERR_MATRIX").as_str())
                    .unwrap()
                    .write_raw(&errors)
                    .unwrap();
                let shift = if detector == "SWIR" { 0.25 } else { 0. };
                for (role, values) in [
                    (
                        "Latitude",
                        vec![
                            50. + shift,
                            50.1 + shift,
                            50.2 + shift,
                            49. + shift,
                            49.1 + shift,
                            49.2 + shift,
                        ],
                    ),
                    ("Longitude", vec![10., 11., 12., 10., 11., 12.]),
                ] {
                    geo.new_dataset::<f32>()
                        .shape([2, 3])
                        .create(format!("{role}_{detector}").as_str())
                        .unwrap()
                        .write_raw(&values)
                        .unwrap();
                }
            }
        } else {
            data.new_dataset::<u16>()
                .shape([4, 6])
                .create("Cube")
                .unwrap()
                .write_raw(&(0..24).collect::<Vec<u16>>())
                .unwrap();
            for (role, value) in [("Latitude", 50_f32), ("Longitude", 10_f32)] {
                geo.new_dataset::<f32>()
                    .shape([4, 6])
                    .create(role)
                    .unwrap()
                    .write_raw(&[value; 24])
                    .unwrap();
            }
        }
    }
    file.new_dataset_builder()
        .with_data(&[9007199254740992_u64, 9007199254740993_u64])
        .create("wide")
        .unwrap()
        .new_attr::<u64>()
        .shape(())
        .create("missing_value")
        .unwrap()
        .write_scalar(&9007199254740993_u64)
        .unwrap();
    file.new_dataset::<FixedAscii<8>>()
        .shape(())
        .create("description")
        .unwrap()
        .write_scalar(&FixedAscii::<8>::from_ascii("fixture").unwrap())
        .unwrap();
}

pub fn bundle(source: &Path, zip_path: &Path, names: &[&str]) {
    let bytes = std::fs::read(source).unwrap();
    let mut zip = zip::ZipWriter::new(std::fs::File::create(zip_path).unwrap());
    for name in names {
        zip.start_file(
            *name,
            zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated),
        )
        .unwrap();
        zip.write_all(&bytes).unwrap();
    }
    zip.finish().unwrap();
}

/// A small native L1 cube with an independently specified geographic grid.
pub fn footprint_fixture(
    path: &Path,
    rows: usize,
    columns: usize,
    point: impl Fn(usize, usize) -> [f64; 2],
) {
    let file = File::create(path).unwrap();
    file.new_attr::<FixedAscii<2>>()
        .shape(())
        .create("Processing_Level")
        .unwrap()
        .write_scalar(&FixedAscii::<2>::from_ascii("1").unwrap())
        .unwrap();
    for (name, value) in [("ScaleFactor_Vnir", 1_f64), ("Offset_Vnir", 0_f64)] {
        file.new_attr::<f64>()
            .shape(())
            .create(name)
            .unwrap()
            .write_scalar(&value)
            .unwrap();
    }
    file.new_attr_builder()
        .with_data(&[650_f64, 550., 450.])
        .create("List_Cw_Vnir")
        .unwrap();
    let swath = file.create_group("/HDFEOS/SWATHS/PRS_L1_HCO").unwrap();
    let data = swath.create_group("Data Fields").unwrap();
    let values: Vec<u16> = (0..rows)
        .flat_map(|row| {
            (0..3).flat_map(move |band| {
                (0..columns).map(move |column| (band * 1000 + row * columns + column) as u16)
            })
        })
        .collect();
    data.new_dataset::<u16>()
        .shape([rows, 3, columns])
        .chunk([rows.min(16), 3, columns.min(64)])
        .deflate(1)
        .create("VNIR_Cube")
        .unwrap()
        .write_raw(&values)
        .unwrap();
    let geo = swath.create_group("Geolocation Fields").unwrap();
    let centers: Vec<[f64; 2]> = (0..rows)
        .flat_map(|r| (0..columns).map(move |c| (r, c)))
        .map(|(r, c)| point(r, c))
        .collect();
    for (name, axis) in [("Latitude_VNIR", 0), ("Longitude_VNIR", 1)] {
        geo.new_dataset::<f64>()
            .shape([rows, columns])
            .create(name)
            .unwrap()
            .write_raw(&centers.iter().map(|p| p[axis]).collect::<Vec<_>>())
            .unwrap();
    }
}
