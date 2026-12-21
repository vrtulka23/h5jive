use h5jive_data::{File, Kind, TempWorkspace, ValueEncoding};
use std::{io::Cursor, io::Write as _, path::PathBuf};
use tiff::{
    encoder::{colortype, colortype::ColorType, TiffEncoder, TiffValue},
    tags::Tag,
};
use zip::write::{FileOptions, ZipWriter};

fn tiff_image<T: ColorType>(data: &[T::Inner], tags: &[(Tag, u16)], nodata: Option<&str>) -> Vec<u8>
where
    [T::Inner]: TiffValue,
{
    let mut bytes = Cursor::new(Vec::new());
    {
        let mut encoder = TiffEncoder::new(&mut bytes).unwrap();
        let mut image = encoder.new_image::<T>(2, 2).unwrap();
        for &(tag, value) in tags {
            image.encoder().write_tag(tag, value).unwrap();
        }
        if let Some(marker) = nodata {
            image.encoder().write_tag(Tag::GdalNodata, marker).unwrap();
        }
        image.write_data(data).unwrap();
    }
    bytes.into_inner()
}

fn write_u16_le(bytes: &mut [u8], offset: usize, value: u16) {
    bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

fn write_u32_le(bytes: &mut [u8], offset: usize, value: u32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn ifd_entry(bytes: &mut [u8], offset: usize, tag: u16, kind: u16, count: u32, value: u32) {
    write_u16_le(bytes, offset, tag);
    write_u16_le(bytes, offset + 2, kind);
    write_u32_le(bytes, offset + 4, count);
    write_u32_le(bytes, offset + 8, value);
}

fn planar_u8_tiff(width: u16, height: u16, planes: &[&[u8]]) -> Vec<u8> {
    let bands = u16::try_from(planes.len()).unwrap();
    let pixels = usize::from(width) * usize::from(height);
    assert!(!planes.is_empty());
    assert!(planes.iter().all(|plane| plane.len() == pixels));
    let entries = 11_usize;
    let ifd_offset = 8_u32;
    let mut payload = ifd_offset + 2 + (entries * 12) as u32 + 4;
    let bits_offset = payload;
    payload += 2 * u32::from(bands);
    let formats_offset = payload;
    payload += 2 * u32::from(bands);
    let offsets_offset = payload;
    payload += 4 * u32::from(bands);
    let counts_offset = payload;
    payload += 4 * u32::from(bands);
    let pixel_offset = payload;
    let mut bytes = vec![0_u8; pixel_offset as usize + pixels * planes.len()];
    bytes[0..2].copy_from_slice(b"II");
    write_u16_le(&mut bytes, 2, 42);
    write_u32_le(&mut bytes, 4, ifd_offset);
    write_u16_le(&mut bytes, 8, entries as u16);
    let entries_data = [
        (256, 3, 1, u32::from(width)),
        (257, 3, 1, u32::from(height)),
        (258, 3, u32::from(bands), bits_offset),
        (259, 3, 1, 1),
        (262, 3, 1, 1),
        (273, 4, u32::from(bands), offsets_offset),
        (277, 3, 1, u32::from(bands)),
        (278, 4, 1, u32::from(height)),
        (279, 4, u32::from(bands), counts_offset),
        (284, 3, 1, 2),
        (339, 3, u32::from(bands), formats_offset),
    ];
    for (index, (tag, kind, count, value)) in entries_data.into_iter().enumerate() {
        ifd_entry(&mut bytes, 10 + index * 12, tag, kind, count, value);
    }
    write_u32_le(&mut bytes, 10 + entries * 12, 0);
    for (band, plane) in planes.iter().enumerate() {
        let band = band as u32;
        write_u16_le(&mut bytes, bits_offset as usize + band as usize * 2, 8);
        write_u16_le(&mut bytes, formats_offset as usize + band as usize * 2, 1);
        let start = pixel_offset + band * pixels as u32;
        write_u32_le(
            &mut bytes,
            offsets_offset as usize + band as usize * 4,
            start,
        );
        write_u32_le(
            &mut bytes,
            counts_offset as usize + band as usize * 4,
            pixels as u32,
        );
        bytes[start as usize..start as usize + pixels].copy_from_slice(plane);
    }
    bytes
}

fn archive(workspace: &TempWorkspace, bytes: &[u8]) -> PathBuf {
    let path = workspace.path().join("scene.zip");
    let mut writer = ZipWriter::new(std::fs::File::create(&path).unwrap());
    for (name, data) in [
        (
            "scene.hdr",
            b"ENVI\nsamples = 2\nlines = 2\nbands = 1\ndata type = 1\nmap info = {Geographic Lat/Lon, 1, 1, -10, 50, 1, 1, WGS-84, units=Degrees}\n".as_slice(),
        ),
        ("scene.bsq", &[1, 2, 3, 4]),
        ("QUALITY/layer.tif", bytes),
    ] {
        writer
            .start_file(name, FileOptions::<()>::default())
            .unwrap();
        writer.write_all(data).unwrap();
    }
    writer.finish().unwrap();
    path
}

#[test]
fn enmap_quality_tiff_rejects_white_is_zero() {
    let workspace = TempWorkspace::new("enmap-tiff-photometric").unwrap();
    for bytes in [
        tiff_image::<colortype::Gray8>(
            &[0, 10, 20, 30],
            &[(Tag::PhotometricInterpretation, 0)],
            Some("0"),
        ),
        tiff_image::<colortype::Gray32Float>(
            &[0.0, 10.0, 20.0, 30.0],
            &[(Tag::PhotometricInterpretation, 0)],
            Some("0"),
        ),
    ] {
        let error = File::open(&archive(&workspace, &bytes))
            .err()
            .expect("WhiteIsZero must not expose normalized scientific samples");
        assert!(error.to_string().contains("WhiteIsZero"), "{error}");
        assert!(error.to_string().contains("QUALITY/layer.tif"), "{error}");
    }
}

#[test]
fn enmap_quality_tiff_rejects_non_top_left_orientation() {
    let workspace = TempWorkspace::new("enmap-tiff-orientation").unwrap();
    for orientation in [2, 3, 6, 8] {
        let bytes =
            tiff_image::<colortype::Gray8>(&[1, 2, 3, 4], &[(Tag::Orientation, orientation)], None);
        let error = File::open(&archive(&workspace, &bytes))
            .err()
            .expect("A mirrored or rotated quality layer must not be silently misread");
        assert!(error.to_string().contains("orientation"), "{error}");
        assert!(error.to_string().contains("QUALITY/layer.tif"), "{error}");
    }
}

#[test]
fn enmap_quality_tiff_preserves_multiband_layout() {
    let workspace = TempWorkspace::new("enmap-tiff-bands").unwrap();
    let bytes = tiff_image::<colortype::RGB8>(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], &[], None);
    let file = File::open(&archive(&workspace, &bytes)).unwrap();
    let path = "/QUALITY/layer";
    assert!(file.geolocation("/scene/data").unwrap().is_some());
    assert!(file.geolocation(path).unwrap().is_none());
    assert_eq!(file.dataset_info(path).unwrap().shape, [3, 2, 2]);
    assert_eq!(file.axis_names(path).unwrap(), ["band", "line", "sample"]);
    let axes = file.coordinate_axes(path).unwrap();
    assert_eq!(axes.len(), 3);
    assert!(axes.iter().all(|axis| axis.variable.is_none()));
    let group = file
        .tree
        .children
        .iter()
        .find(|e| e.path == "/QUALITY")
        .unwrap();
    assert!(matches!(&group.children[0].kind, Kind::Dataset { shape, .. } if shape == &[3, 2, 2]));
    assert_eq!(
        file.values(path, 12).unwrap().data,
        [1.0, 4.0, 7.0, 10.0, 2.0, 5.0, 8.0, 11.0, 3.0, 6.0, 9.0, 12.0]
    );
    assert_eq!(
        file.region(path, &[1, 0, 1], &[2, 2, 1]).unwrap().data,
        [5.0, 11.0, 6.0, 12.0]
    );
}

#[test]
fn enmap_quality_tiff_preserves_planar_multiband_layout() {
    let workspace = TempWorkspace::new("enmap-tiff-planar").unwrap();
    let planes: [[u8; 4]; 3] = [[1, 2, 3, 4], [5, 6, 7, 8], [9, 10, 11, 12]];
    let bytes = planar_u8_tiff(2, 2, &[&planes[0], &planes[1], &planes[2]]);
    let standalone = workspace.path().join("planar.tif");
    std::fs::write(&standalone, &bytes).unwrap();
    let direct = File::open(&standalone).unwrap();
    let zipped = File::open(&archive(&workspace, &bytes)).unwrap();
    for (file, path) in [(&direct, "/planar/data"), (&zipped, "/QUALITY/layer")] {
        assert_eq!(file.dataset_info(path).unwrap().shape, [3, 2, 2]);
        assert_eq!(file.axis_names(path).unwrap(), ["band", "line", "sample"]);
        assert_eq!(
            file.values(path, 12).unwrap().data,
            [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0]
        );
        assert_eq!(
            file.region(path, &[1, 0, 1], &[2, 2, 1]).unwrap().data,
            [6.0, 8.0, 10.0, 12.0]
        );
    }
}

#[test]
fn enmap_quality_tiff_preserves_nodata_masks_and_statistics() {
    let workspace = TempWorkspace::new("enmap-tiff-masks").unwrap();
    let adjacent = f32::from_bits(0.1_f32.to_bits() + 1);
    for (bytes, marker) in [
        (
            tiff_image::<colortype::Gray8>(&[0, 2, 4, 0], &[], Some("0")),
            "0",
        ),
        (
            tiff_image::<colortype::Gray32Float>(&[0.1, adjacent, 1.0, 0.1], &[], Some("0.1")),
            "0.1",
        ),
        (
            tiff_image::<colortype::GrayI64>(
                &[i64::MIN, i64::MIN + 1, 1, i64::MIN],
                &[],
                Some("-9223372036854775808"),
            ),
            "-9223372036854775808",
        ),
        (
            tiff_image::<colortype::Gray64>(
                &[u64::MAX, u64::MAX - 1, 1, u64::MAX],
                &[],
                Some("18446744073709551615"),
            ),
            "18446744073709551615",
        ),
    ] {
        let standalone = workspace.path().join("layer.tif");
        std::fs::write(&standalone, &bytes).unwrap();
        let direct = File::open(&standalone).unwrap();
        let zipped = File::open(&archive(&workspace, &bytes)).unwrap();
        for encoding in [ValueEncoding::Stored, ValueEncoding::Physical] {
            let a = direct
                .cf_region_with_encoding("/layer/data", &[0, 0], &[2, 2], encoding)
                .unwrap();
            let b = zipped
                .cf_region_with_encoding("/QUALITY/layer", &[0, 0], &[2, 2], encoding)
                .unwrap();
            assert_eq!(b.values, a.values, "{marker}");
            assert_eq!(b.missing, [true, false, false, true], "{marker}");
            assert_eq!(b.missing, a.missing, "{marker}");
            let slice = zipped
                .masked_region_with_encoding("/QUALITY/layer", &[0, 1], &[2, 1], encoding)
                .unwrap();
            assert_eq!(slice.missing.unwrap(), [false, true], "{marker}");
        }
        let a = direct.statistics("/layer/data", 4).unwrap();
        let b = zipped.statistics("/QUALITY/layer", 4).unwrap();
        assert_eq!((b.fill, b.valid, b.mean), (a.fill, a.valid, a.mean));
        assert_eq!((b.fill, b.valid), (2, 2));
        assert!(zipped
            .attributes("/QUALITY/layer")
            .unwrap()
            .iter()
            .any(|a| a.name == "_FillValue" && a.value == marker));
    }
}

#[test]
fn enmap_quality_tiff_reports_corrupt_pixel_data() {
    let workspace = TempWorkspace::new("enmap-tiff-corrupt").unwrap();
    let mut bytes = tiff_image::<colortype::Gray8>(&[1, 2, 3, 4], &[], None);
    // Keep the IFD readable but point its pixel strip beyond the end of the file.
    let little_endian = &bytes[..2] == b"II";
    let short = |data: &[u8]| {
        if little_endian {
            u16::from_le_bytes(data.try_into().unwrap())
        } else {
            u16::from_be_bytes(data.try_into().unwrap())
        }
    };
    let ifd = if little_endian {
        u32::from_le_bytes(bytes[4..8].try_into().unwrap())
    } else {
        u32::from_be_bytes(bytes[4..8].try_into().unwrap())
    } as usize;
    let entry = (0..short(&bytes[ifd..ifd + 2]) as usize)
        .map(|index| ifd + 2 + index * 12)
        .find(|&offset| short(&bytes[offset..offset + 2]) == 273)
        .expect("Fixture has a StripOffsets entry");
    let offset = if little_endian {
        u32::MAX.to_le_bytes()
    } else {
        u32::MAX.to_be_bytes()
    };
    bytes[entry + 8..entry + 12].copy_from_slice(&offset);
    let error = File::open(&archive(&workspace, &bytes))
        .err()
        .expect("Corrupt pixels must fail archive opening instead of hiding the quality layer");
    assert!(error.to_string().contains("QUALITY/layer.tif"), "{error}");
}
