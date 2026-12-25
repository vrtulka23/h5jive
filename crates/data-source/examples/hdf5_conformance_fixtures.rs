//! Deterministic HDF5 fixtures for independent HDF5-tool verification.
//!
//! Usage: cargo run --locked -p h5jive-data --example hdf5_conformance_fixtures -- <directory>
//! Each generated fixture is reported as `FIXTURE <name> <absolute path>`.
use h5jive_data::{
    apply_metadata_edit, copy_missing_objects, execute_dataset_operation, AxisRange, CellEdit,
    DatasetOperation, DatasetOperationRequest, DatasetOutputTarget, File, MetadataEdit,
    MetadataKind,
};
use hdf5_metno::{
    dataset::Layout,
    datatype::{BitfieldLayout, ByteOrder, CompoundMember, EnumVariant, Padding},
    filters::ScaleOffset,
    types::{FixedAscii, FixedUnicode, VarLenAscii, VarLenUnicode},
    Datatype, File as H5File,
};
use std::{
    error::Error,
    path::{Path, PathBuf},
    str::FromStr,
};

fn create_hdf5(path: &Path) -> Result<H5File, Box<dyn Error>> {
    let _ = std::fs::remove_file(path);
    Ok(H5File::create(path)?)
}

fn create_netcdf(path: &Path) -> Result<netcdf::FileMut, Box<dyn Error>> {
    let _ = std::fs::remove_file(path);
    Ok(netcdf::create(path)?)
}

fn make_external_source(path: &Path) -> Result<(), Box<dyn Error>> {
    let file = create_hdf5(path)?;
    file.new_dataset_builder()
        .with_data(&[2.5_f64, 3.5])
        .create("target")?;
    file.flush()?;
    Ok(())
}

fn make_links_order(path: &Path, external_source: &Path) -> Result<(), Box<dyn Error>> {
    let file = create_hdf5(path)?;
    file.new_dataset_builder()
        .with_data(&[9_i32, 10])
        .create("z_data")?;
    file.new_dataset_builder()
        .with_data(&[1_i32, 2])
        .create("a_data")?;
    let zeta = file.create_group("zeta")?;
    zeta.new_dataset_builder()
        .with_data(&[5.0_f32, 6.0])
        .create("inner")?;
    let alpha = file.create_group("alpha")?;
    let inner = alpha
        .new_dataset_builder()
        .with_data(&[3_i32, 4])
        .create("inner")?;
    inner
        .new_attr::<VarLenAscii>()
        .create("unit")?
        .write_scalar(&VarLenAscii::from_ascii("count")?)?;
    file.link_hard("alpha/inner", "hard_alias")?;
    file.link_soft("alpha/inner", "soft_alias")?;
    file.link_external(
        external_source
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or("external source needs a UTF-8 file name")?,
        "/target",
        "external_alias",
    )?;
    file.link_soft("missing/target", "broken_soft")?;
    file.link_external("missing_external.hdf5", "/target", "broken_external")?;
    file.new_attr::<VarLenAscii>()
        .create("description")?
        .write_scalar(&VarLenAscii::from_ascii("link and ordering fixture")?)?;
    file.flush()?;
    Ok(())
}

fn make_datatype_matrix(path: &Path) -> Result<(), Box<dyn Error>> {
    let file = create_hdf5(path)?;
    file.new_dataset_builder()
        .with_data(&[-8_i8, 8])
        .create("i8")?;
    file.new_dataset_builder()
        .with_data(&[0_u8, 255])
        .create("u8")?;
    file.new_dataset_builder()
        .with_data(&[-300_i16, 300])
        .create("i16")?;
    file.new_dataset_builder()
        .with_data(&[0_u16, 60_000])
        .create("u16")?;
    file.new_dataset_builder()
        .with_data(&[-70_000_i32, 70_000])
        .create("i32")?;
    file.new_dataset_builder()
        .with_data(&[0_u32, 4_000_000_000])
        .create("u32")?;
    file.new_dataset_builder()
        .with_data(&[-9_000_000_000_000_i64, 9_000_000_000_000])
        .create("i64")?;
    file.new_dataset_builder()
        .with_data(&[0_u64, 18_000_000_000_000_000_000])
        .create("u64")?;
    file.new_dataset_builder()
        .with_data(&[1.5_f32, -2.5])
        .create("f32")?;
    file.new_dataset_builder()
        .with_data(&[1.25_f64, -2.75])
        .create("f64")?;
    file.new_dataset_builder()
        .with_data(&[true, false])
        .create("bool")?;

    let big_endian = Datatype::from_type::<f64>()?.with_byte_order(ByteOrder::BigEndian)?;
    let be = file
        .new_dataset_builder()
        .empty_as(&big_endian)
        .shape([2])
        .create("be_f64")?;
    be.write_raw(&[4.5_f64, 5.5])?;

    file.new_dataset_builder()
        .with_data(&[
            FixedAscii::<8>::from_ascii("alpha")?,
            FixedAscii::<8>::from_ascii("beta")?,
        ])
        .create("fixed_ascii")?;
    file.new_dataset_builder()
        .with_data(&[
            FixedUnicode::<16>::from_str("café")?,
            FixedUnicode::<16>::from_str("naïve")?,
        ])
        .create("fixed_unicode")?;
    file.new_dataset_builder()
        .with_data(&[
            VarLenAscii::from_ascii("one")?,
            VarLenAscii::from_ascii("two")?,
        ])
        .create("vlen_ascii")?;
    file.new_dataset_builder()
        .with_data(&[
            VarLenUnicode::from_str("temperature")?,
            VarLenUnicode::from_str("湿度")?,
        ])
        .create("vlen_unicode")?;

    let compound = Datatype::compound(&[
        CompoundMember {
            name: "value".into(),
            offset: 0,
            datatype: Datatype::from_type::<f64>()?,
        },
        CompoundMember {
            name: "id".into(),
            offset: 8,
            datatype: Datatype::from_type::<u16>()?,
        },
    ])?;
    file.new_dataset_builder()
        .empty_as(&compound)
        .shape([2])
        .create("compound_values")?;

    let enum_type = Datatype::enumeration(
        &Datatype::from_type::<i8>()?,
        &[
            EnumVariant {
                name: "LOW".into(),
                value: 0,
            },
            EnumVariant {
                name: "HIGH".into(),
                value: 1,
            },
        ],
    )?;
    let enum_values = file
        .new_dataset_builder()
        .empty_as(&enum_type)
        .shape([2])
        .create("enum_values")?;
    let enum_status = hdf5_metno::sync::sync(|| unsafe {
        hdf5_metno_sys::h5d::H5Dwrite(
            enum_values.id(),
            enum_type.id(),
            hdf5_metno_sys::h5p::H5P_DEFAULT,
            hdf5_metno_sys::h5p::H5P_DEFAULT,
            hdf5_metno_sys::h5p::H5P_DEFAULT,
            [0_i8, 1_i8].as_ptr().cast(),
        )
    });
    if enum_status != 0 {
        return Err("could not write raw enum values".into());
    }
    file.new_dataset_builder()
        .empty_as(&Datatype::opaque(4)?)
        .shape([2])
        .create("opaque_values")?;

    let mut bitfield_layout = BitfieldLayout::builder();
    bitfield_layout
        .size(2)
        .byte_order(ByteOrder::BigEndian)
        .bit_precision(12)
        .low_padding(Padding::Zero)
        .high_padding(Padding::Zero);
    let bitfield = Datatype::from_bitfield_layout(&bitfield_layout.build()?)?;
    file.new_dataset_builder()
        .empty_as(&bitfield)
        .shape([2])
        .create("bitfield_values")?;

    file.flush()?;
    Ok(())
}

fn make_layouts_filters(path: &Path) -> Result<(), Box<dyn Error>> {
    let file = create_hdf5(path)?;
    file.new_dataset_builder()
        .with_data(&[1.0_f64, 2.0, 3.0, 4.0])
        .create("contiguous")?;
    file.new_dataset_builder()
        .with_data(&[8.0_f64, 9.0])
        .layout(Layout::Compact)
        .create("compact")?;
    let chunked_values: Vec<f64> = (1..=16).map(f64::from).collect();
    file.new_dataset_builder()
        .with_data(&chunked_values)
        .chunk([4])
        .shuffle()
        .deflate(6)
        .create("shuffle_deflate")?;
    file.new_dataset_builder()
        .with_data(&[1_i32, 2, 3, 4, 5, 6, 7, 8])
        .chunk([4])
        .fletcher32()
        .create("fletcher32")?;
    file.new_dataset_builder()
        .with_data(&[10_i32, 20, 30, 40, 50, 60, 70, 80])
        .chunk([8])
        .nbit()
        .create("nbit")?;
    file.new_dataset_builder()
        .with_data(&[10_i32, 20, 30, 40, 50, 60, 70, 80])
        .chunk([8])
        .scale_offset(ScaleOffset::Integer(8))
        .create("scale_offset_integer")?;
    file.new_dataset_builder()
        .with_data(&[1.25_f64, 2.5, 3.75, 5.0, 6.25, 7.5, 8.75, 10.0])
        .chunk([8])
        .scale_offset(ScaleOffset::FloatDScale(2))
        .create("scale_offset_float")?;
    file.flush()?;
    Ok(())
}

fn make_typed_attributes(path: &Path) -> Result<(), Box<dyn Error>> {
    let file = create_hdf5(path)?;
    file.new_attr::<VarLenAscii>()
        .create("title")?
        .write_scalar(&VarLenAscii::from_ascii("typed attribute fixture")?)?;
    let group = file.create_group("measurements")?;
    let dataset = group
        .new_dataset_builder()
        .with_data(&[1.0_f64, -9999.0, 3.0, -9999.0])
        .create("values")?;
    dataset
        .new_attr::<i16>()
        .create("quality")?
        .write_scalar(&3_i16)?;
    dataset
        .new_attr::<i32>()
        .shape([2, 2])
        .create("limits")?
        .write_raw(&[1_i32, 2, 3, 4])?;
    dataset
        .new_attr::<FixedAscii<16>>()
        .create("fixed_label")?
        .write_scalar(&FixedAscii::<16>::from_ascii("alpha")?)?;
    dataset
        .new_attr::<VarLenUnicode>()
        .create("note")?
        .write_scalar(&VarLenUnicode::from_str("café")?)?;
    dataset
        .new_attr::<VarLenAscii>()
        .create("source")?
        .write_scalar(&VarLenAscii::from_ascii("sensor")?)?;
    dataset
        .new_attr::<f64>()
        .create("_FillValue")?
        .write_scalar(&-9999.0_f64)?;
    group
        .new_attr::<VarLenAscii>()
        .create("title")?
        .write_scalar(&VarLenAscii::from_ascii("measurements")?)?;
    file.flush()?;
    Ok(())
}

fn make_dimension_scales(path: &Path) -> Result<(), Box<dyn Error>> {
    let mut file = create_netcdf(path)?;
    file.add_dimension("time", 3)?;
    file.add_dimension("station", 2)?;
    let mut time = file.add_variable::<f64>("time", &["time"])?;
    time.put_attribute("standard_name", "time")?;
    time.put_attribute("units", "days since 2024-01-01 00:00:00")?;
    time.put_values(&[0.0_f64, 1.0, 2.0], ..)?;
    let mut station = file.add_variable::<i32>("station", &["station"])?;
    station.put_attribute("long_name", "Station identifier")?;
    station.put_values(&[10_i32, 20], ..)?;
    let mut temperature = file.add_variable::<f32>("temperature", &["time", "station"])?;
    temperature.put_attribute("standard_name", "air_temperature")?;
    temperature.put_attribute("units", "K")?;
    temperature.put_attribute("_FillValue", -9999.0_f32)?;
    temperature.put_values(&[270.0_f32, 271.0, 272.0, 273.0, 274.0, -9999.0], ..)?;
    file.add_attribute("Conventions", "CF-1.13")?;
    file.add_attribute("title", "HDF5 dimension scale fixture")?;
    file.close()?;
    Ok(())
}

fn make_netcdf4_boundary(path: &Path) -> Result<(), Box<dyn Error>> {
    let mut file = create_netcdf(path)?;
    file.add_dimension("x", 4)?;
    let mut coordinate = file.add_variable::<f64>("x", &["x"])?;
    coordinate.put_attribute("units", "m")?;
    coordinate.put_values(&[0.5_f64, 1.5, 2.5, 3.5], ..)?;
    let mut values = file.add_variable::<i16>("values", &["x"])?;
    values.put_attribute("_FillValue", -32767_i16)?;
    values.put_attribute("scale_factor", 0.1_f64)?;
    values.put_attribute("add_offset", 20.0_f64)?;
    values.put_values(&[1_i16, 2, -32767, 4], ..)?;
    file.add_attribute("Conventions", "CF-1.13")?;
    file.add_attribute("title", "NetCDF-4 boundary fixture")?;
    file.close()?;
    Ok(())
}

fn make_mutation_result(path: &Path, root: &Path) -> Result<(), Box<dyn Error>> {
    let file = create_hdf5(path)?;
    file.new_dataset_builder()
        .with_data(&[7.5_f32, 8.5])
        .create("untouched")?
        .new_attr::<VarLenAscii>()
        .create("units")?
        .write_scalar(&VarLenAscii::from_ascii("m")?)?;
    let nested = file.create_group("nested")?;
    nested
        .new_dataset_builder()
        .with_data(&[1.0_f64, 2.0])
        .create("keep")?;
    nested
        .new_attr::<VarLenAscii>()
        .create("title")?
        .write_scalar(&VarLenAscii::from_ascii("nested group")?)?;
    let values = file
        .new_dataset_builder()
        .with_data(&[1_i64, 2, -9999, 4])
        .create("values")?;
    values
        .new_attr::<i16>()
        .create("quality")?
        .write_scalar(&3_i16)?;
    values
        .new_attr::<i64>()
        .create("_FillValue")?
        .write_scalar(&-9999_i64)?;
    file.flush()?;
    drop(file);

    let outcome = File::apply_cell_edits(
        path,
        "/values",
        &[CellEdit {
            coordinates: vec![1],
            original: "2".into(),
            replacement: "20".into(),
        }],
    );
    if let Some(error) = outcome.error {
        return Err(error.into());
    }
    apply_metadata_edit(
        path,
        "/values",
        &MetadataEdit {
            name: "quality".into(),
            value: "9".into(),
            kind: MetadataKind::I16,
            array: false,
            expected: Some("3".into()),
        },
    )?;
    apply_metadata_edit(
        path,
        "/values",
        &MetadataEdit {
            name: "_FillValue".into(),
            value: "-12345".into(),
            kind: MetadataKind::I64,
            array: false,
            expected: Some("-9999".into()),
        },
    )?;
    execute_dataset_operation(&DatasetOperationRequest {
        mode: h5jive_data::ComparisonMode::Index,
        encoding: h5jive_data::ValueEncoding::Stored,
        left_file: path.to_path_buf(),
        left_path: "/values".into(),
        right: None,
        operation: DatasetOperation::Slice,
        ranges: vec![AxisRange {
            start: 0,
            stop: 4,
            step: 1,
        }],
        destination: DatasetOutputTarget::Existing(path.to_path_buf()),
        output_path: "/sliced".into(),
        chunk_elements: 2,
    })?;

    let copy_source = root.join("mutation_copy_source.hdf5");
    let source_file = create_hdf5(&copy_source)?;
    let copied = source_file.create_group("copied")?;
    copied
        .new_dataset_builder()
        .with_data(&[11.0_f32, 12.0])
        .create("values")?
        .new_attr::<VarLenAscii>()
        .create("units")?
        .write_scalar(&VarLenAscii::from_ascii("K")?)?;
    copied
        .new_attr::<VarLenAscii>()
        .create("title")?
        .write_scalar(&VarLenAscii::from_ascii("copied group")?)?;
    source_file.flush()?;
    drop(source_file);
    let source = File::open(&copy_source)?;
    let destination = File::open(path)?;
    let plan = h5jive_data::copy_plan(&source, &destination);
    let copied = copy_missing_objects(&copy_source, path, &plan);
    if let Some(error) = copied.error {
        return Err(error.into());
    }
    let _ = std::fs::remove_file(copy_source);
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let directory = PathBuf::from(
        std::env::args()
            .nth(1)
            .ok_or("usage: hdf5_conformance_fixtures <directory>")?,
    );
    std::fs::create_dir_all(&directory)?;
    let directory = directory.canonicalize()?;
    let external_source = directory.join("external_source.hdf5");
    let links = directory.join("links_order.hdf5");
    let datatypes = directory.join("datatype_matrix.hdf5");
    let layouts = directory.join("layouts_filters.hdf5");
    let attributes = directory.join("typed_attributes.hdf5");
    let scales = directory.join("dimension_scales.nc");
    let mutation = directory.join("mutation_result.hdf5");
    let boundary = directory.join("netcdf4_boundary.nc");

    make_external_source(&external_source)?;
    make_links_order(&links, &external_source)?;
    make_datatype_matrix(&datatypes)?;
    make_layouts_filters(&layouts)?;
    make_typed_attributes(&attributes)?;
    make_dimension_scales(&scales)?;
    make_mutation_result(&mutation, &directory)?;
    make_netcdf4_boundary(&boundary)?;

    for (name, path) in [
        ("links_order", &links),
        ("datatype_matrix", &datatypes),
        ("layouts_filters", &layouts),
        ("typed_attributes", &attributes),
        ("dimension_scales", &scales),
        ("mutation_result", &mutation),
        ("netcdf4_boundary", &boundary),
    ] {
        println!("FIXTURE {name} {}", path.display());
    }
    Ok(())
}
