use h5jive_data::{
    apply_metadata_delete, apply_metadata_edit, copy_missing_objects, copy_plan,
    execute_dataset_operation, inspect_metadata, same_file, validate_metadata_edit, AxisRange,
    CellEdit, CopyItem, DatasetOperation, DatasetOperationRequest, DatasetOutputTarget, File,
    FileFormat, Hdf5ObjectKind, Kind, MetadataDelete, MetadataEdit, MetadataFormat, MetadataKind,
};
use hdf5_metno::{
    dataset::Layout,
    datatype::{BitfieldLayout, ByteOrder, CompoundMember, EnumVariant, Padding},
    filters::ScaleOffset,
    types::{FixedAscii, FixedUnicode, VarLenAscii, VarLenUnicode},
    Datatype, File as H5File, IndexType, IterationOrder, LinkType,
};
use std::{
    path::{Path, PathBuf},
    str::FromStr,
    sync::atomic::{AtomicUsize, Ordering},
};

#[cfg(windows)]
type TestReference = hdf5_metno::ObjectReference2;
#[cfg(not(windows))]
type TestReference = hdf5_metno::ObjectReference1;

static NEXT_TEMP: AtomicUsize = AtomicUsize::new(0);

#[test]
fn hdf5_group_copy_preserves_cyclic_and_shared_hard_links() {
    let source = TempPath::new("cyclic-copy-source", "h5");
    let destination = TempPath::new("cyclic-copy-destination", "h5");
    {
        let file = H5File::create(source.path()).unwrap();
        let group = file.create_group("graph").unwrap();
        group.link_hard(".", "self").unwrap();
        let child = group.create_group("child").unwrap();
        child.link_hard("/graph", "parent").unwrap();
        group.link_hard("child", "shared").unwrap();
        group
            .new_attr::<i32>()
            .create("root_attribute")
            .unwrap()
            .write_scalar(&7)
            .unwrap();
        child
            .new_attr::<i32>()
            .create("child_attribute")
            .unwrap()
            .write_scalar(&8)
            .unwrap();
        child
            .new_dataset_builder()
            .with_data(&[3_i32, 4])
            .create("values")
            .unwrap();
        H5File::create(destination.path()).unwrap();
    }
    let outcome = copy_missing_objects(
        source.path(),
        destination.path(),
        &[CopyItem {
            path: "/graph".into(),
            kind: Hdf5ObjectKind::Group,
        }],
    );
    assert!(outcome.error.is_none(), "{outcome:?}");
    assert_eq!(outcome.copied, 1);
    let file = H5File::open(destination.path()).unwrap();
    let group = file.group("graph").unwrap();
    assert_eq!(
        group.loc_info().unwrap().token,
        group.group("self").unwrap().loc_info().unwrap().token
    );
    assert_eq!(
        group.loc_info().unwrap().token,
        group
            .group("child/parent")
            .unwrap()
            .loc_info()
            .unwrap()
            .token
    );
    assert_eq!(
        group.group("child").unwrap().loc_info().unwrap().token,
        group.group("shared").unwrap().loc_info().unwrap().token
    );
    assert_eq!(
        group
            .group("self")
            .unwrap()
            .attr("root_attribute")
            .unwrap()
            .read_scalar::<i32>()
            .unwrap(),
        7
    );
    assert_eq!(
        group
            .group("shared")
            .unwrap()
            .attr("child_attribute")
            .unwrap()
            .read_scalar::<i32>()
            .unwrap(),
        8
    );
    assert_eq!(
        group
            .dataset("self/shared/values")
            .unwrap()
            .read_raw::<i32>()
            .unwrap(),
        [3, 4]
    );
}

#[test]
fn hdf5_copy_rejects_hard_links_to_the_same_physical_file() {
    let source = TempPath::new("same-file-source", "h5");
    let alias = TempPath::new("same-file-alias", "h5");
    {
        let file = H5File::create(source.path()).unwrap();
        file.new_dataset_builder()
            .with_data(&[12_i32])
            .create("value")
            .unwrap();
    }
    std::fs::hard_link(source.path(), alias.path()).unwrap();
    assert!(same_file(source.path(), alias.path()));
    let item = CopyItem {
        path: "/value".into(),
        kind: Hdf5ObjectKind::Dataset,
    };
    let copied = copy_missing_objects(source.path(), alias.path(), std::slice::from_ref(&item));
    assert_eq!(copied.copied, 0);
    assert!(copied.error.unwrap().contains("different files"));
    let replaced = h5jive_data::replace_hdf5_object(source.path(), alias.path(), &item);
    assert_eq!(replaced.copied, 0);
    assert!(replaced.error.unwrap().contains("different files"));
    assert_eq!(
        H5File::open(source.path())
            .unwrap()
            .dataset("value")
            .unwrap()
            .read_raw::<i32>()
            .unwrap(),
        [12]
    );
}

#[test]
fn hdf5_cyclic_copy_checks_reference_attributes_before_destination_changes() {
    let source = TempPath::new("cyclic-reference-source", "h5");
    let destination = TempPath::new("cyclic-reference-destination", "h5");
    {
        let file = H5File::create(source.path()).unwrap();
        let group = file.create_group("graph").unwrap();
        group.link_hard(".", "self").unwrap();
        let child = group.create_group("child").unwrap();
        child.link_hard("/graph", "parent").unwrap();
        let reference: TestReference = group.reference("child").unwrap();
        child
            .new_attr::<TestReference>()
            .create("reference")
            .unwrap()
            .write_scalar(&reference)
            .unwrap();
        H5File::create(destination.path()).unwrap();
    }
    let outcome = copy_missing_objects(
        source.path(),
        destination.path(),
        &[CopyItem {
            path: "/graph".into(),
            kind: Hdf5ObjectKind::Group,
        }],
    );
    assert_eq!(outcome.copied, 0);
    assert!(outcome.error.unwrap().contains("reference"));
    assert!(H5File::open(destination.path())
        .unwrap()
        .member_names()
        .unwrap()
        .is_empty());
}

struct TempPath(PathBuf);

impl TempPath {
    fn new(stem: &str, extension: &str) -> Self {
        let index = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        Self(std::env::temp_dir().join(format!(
            "h5jive-hdf5-conformance-{}-{index}-{stem}.{extension}",
            std::process::id()
        )))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempPath {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn find_entry<'a>(entry: &'a h5jive_data::Entry, path: &str) -> &'a h5jive_data::Entry {
    if entry.path == path {
        return entry;
    }
    entry
        .children
        .iter()
        .find_map(|child| {
            if child.path == path || path.starts_with(&format!("{}/", child.path)) {
                Some(find_entry(child, path))
            } else {
                None
            }
        })
        .unwrap_or_else(|| panic!("missing tree entry {path}"))
}

fn write_enum_raw(dataset: &hdf5_metno::Dataset, enum_type: &Datatype, values: &[i8]) {
    let status = hdf5_metno::sync::sync(|| unsafe {
        hdf5_metno_sys::h5d::H5Dwrite(
            dataset.id(),
            enum_type.id(),
            hdf5_metno_sys::h5p::H5P_DEFAULT,
            hdf5_metno_sys::h5p::H5P_DEFAULT,
            hdf5_metno_sys::h5p::H5P_DEFAULT,
            values.as_ptr().cast(),
        )
    });
    assert_eq!(status, 0, "could not write raw enum values");
}

fn create_link_fixture(path: &Path, external: &Path) -> H5File {
    let _ = std::fs::remove_file(external);
    let external_file = H5File::create(external).unwrap();
    external_file
        .new_dataset_builder()
        .with_data(&[2.5_f64, 3.5])
        .create("target")
        .unwrap();
    external_file.flush().unwrap();
    drop(external_file);

    let _ = std::fs::remove_file(path);
    let file = H5File::create(path).unwrap();
    file.new_dataset_builder()
        .with_data(&[9_i32, 10])
        .create("z_data")
        .unwrap();
    file.new_dataset_builder()
        .with_data(&[1_i32, 2])
        .create("a_data")
        .unwrap();
    file.create_group("zeta")
        .unwrap()
        .new_dataset_builder()
        .with_data(&[5.0_f32, 6.0])
        .create("inner")
        .unwrap();
    let alpha = file.create_group("alpha").unwrap();
    let inner = alpha
        .new_dataset_builder()
        .with_data(&[3_i32, 4])
        .create("inner")
        .unwrap();
    inner
        .new_attr::<VarLenAscii>()
        .create("unit")
        .unwrap()
        .write_scalar(&VarLenAscii::from_ascii("count").unwrap())
        .unwrap();
    file.link_hard("alpha/inner", "hard_alias").unwrap();
    file.link_soft("alpha/inner", "soft_alias").unwrap();
    file.link_external(
        external.file_name().unwrap().to_str().unwrap(),
        "/target",
        "external_alias",
    )
    .unwrap();
    file.link_soft("missing/target", "broken_soft").unwrap();
    file.link_external("missing_external.hdf5", "/target", "broken_external")
        .unwrap();
    file.flush().unwrap();
    file
}

#[test]
fn hdf5_links_order_and_broken_links_are_discovered() {
    let external = TempPath::new("external", "hdf5");
    let path = TempPath::new("links-order", "hdf5");
    let fixture = create_link_fixture(path.path(), external.path());
    drop(fixture);
    let file = File::open(path.path()).unwrap();
    let names: Vec<&str> = file
        .tree
        .children
        .iter()
        .map(|entry| entry.name.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "alpha",
            "zeta",
            "a_data",
            "broken_external",
            "broken_soft",
            "external_alias",
            "hard_alias",
            "soft_alias",
            "z_data",
        ]
    );
    assert!(matches!(find_entry(&file.tree, "/alpha").kind, Kind::Group));
    assert!(matches!(find_entry(&file.tree, "/zeta").kind, Kind::Group));
    assert!(matches!(
        find_entry(&file.tree, "/broken_soft").kind,
        Kind::Other
    ));
    assert!(matches!(
        find_entry(&file.tree, "/broken_external").kind,
        Kind::Other
    ));
    assert!(matches!(
        find_entry(&file.tree, "/hard_alias").kind,
        Kind::Dataset { ref shape, .. } if shape == &[2]
    ));
    assert!(matches!(
        find_entry(&file.tree, "/soft_alias").kind,
        Kind::Dataset { ref shape, .. } if shape == &[2]
    ));
    assert!(matches!(
        find_entry(&file.tree, "/external_alias").kind,
        Kind::Dataset { ref shape, .. } if shape == &[2]
    ));
    assert_eq!(file.values("/hard_alias", 10).unwrap().data, [3.0, 4.0]);
    assert_eq!(file.values("/soft_alias", 10).unwrap().data, [3.0, 4.0]);
    assert_eq!(file.values("/external_alias", 10).unwrap().data, [2.5, 3.5]);
    assert_eq!(file.values("/zeta/inner", 10).unwrap().data, [5.0, 6.0]);
    assert!(file.dataset_info("/broken_soft").is_err());
    assert!(file.dataset_info("/broken_external").is_err());
}

#[test]
fn hdf5_primitive_numeric_and_text_datatypes_are_read() {
    let path = TempPath::new("datatypes", "hdf5");
    {
        let file = H5File::create(path.path()).unwrap();
        file.new_dataset_builder()
            .with_data(&[-8_i8, 8])
            .create("i8")
            .unwrap();
        file.new_dataset_builder()
            .with_data(&[0_u8, 255])
            .create("u8")
            .unwrap();
        file.new_dataset_builder()
            .with_data(&[-300_i16, 300])
            .create("i16")
            .unwrap();
        file.new_dataset_builder()
            .with_data(&[0_u16, 60_000])
            .create("u16")
            .unwrap();
        file.new_dataset_builder()
            .with_data(&[-70_000_i32, 70_000])
            .create("i32")
            .unwrap();
        file.new_dataset_builder()
            .with_data(&[0_u32, 4_000_000_000])
            .create("u32")
            .unwrap();
        file.new_dataset_builder()
            .with_data(&[-9_000_000_000_000_i64, 9_000_000_000_000])
            .create("i64")
            .unwrap();
        file.new_dataset_builder()
            .with_data(&[0_u64, 9_000_000_000_000_000])
            .create("u64")
            .unwrap();
        file.new_dataset_builder()
            .with_data(&[1.5_f32, -2.5])
            .create("f32")
            .unwrap();
        file.new_dataset_builder()
            .with_data(&[1.25_f64, -2.75])
            .create("f64")
            .unwrap();
        file.new_dataset_builder()
            .with_data(&[true, false])
            .create("bool")
            .unwrap();

        let big_endian = Datatype::from_type::<f64>()
            .unwrap()
            .with_byte_order(ByteOrder::BigEndian)
            .unwrap();
        let be = file
            .new_dataset_builder()
            .empty_as(&big_endian)
            .shape([2])
            .create("be_f64")
            .unwrap();
        be.write_raw(&[4.5_f64, 5.5]).unwrap();

        file.new_dataset_builder()
            .with_data(&[
                FixedAscii::<8>::from_ascii("alpha").unwrap(),
                FixedAscii::<8>::from_ascii("beta").unwrap(),
            ])
            .create("fixed_ascii")
            .unwrap();
        file.new_dataset_builder()
            .with_data(&[
                FixedUnicode::<16>::from_str("café").unwrap(),
                FixedUnicode::<16>::from_str("naïve").unwrap(),
            ])
            .create("fixed_unicode")
            .unwrap();
        file.new_dataset_builder()
            .with_data(&[
                VarLenAscii::from_ascii("one").unwrap(),
                VarLenAscii::from_ascii("two").unwrap(),
            ])
            .create("vlen_ascii")
            .unwrap();
        file.new_dataset_builder()
            .with_data(&[
                VarLenUnicode::from_str("temperature").unwrap(),
                VarLenUnicode::from_str("湿度").unwrap(),
            ])
            .create("vlen_unicode")
            .unwrap();
        file.new_dataset::<VarLenUnicode>()
            .create("label")
            .unwrap()
            .write_scalar(&VarLenUnicode::from_str("original time").unwrap())
            .unwrap();
        file.flush().unwrap();
    }

    let file = File::open(path.path()).unwrap();
    for (path, expected) in [
        ("/i8", vec![-8.0, 8.0]),
        ("/u8", vec![0.0, 255.0]),
        ("/i16", vec![-300.0, 300.0]),
        ("/u16", vec![0.0, 60_000.0]),
        ("/i32", vec![-70_000.0, 70_000.0]),
        ("/u32", vec![0.0, 4_000_000_000.0]),
        ("/i64", vec![-9_000_000_000_000.0, 9_000_000_000_000.0]),
        ("/u64", vec![0.0, 9_000_000_000_000_000.0]),
        ("/f32", vec![1.5, -2.5]),
        ("/f64", vec![1.25, -2.75]),
        ("/be_f64", vec![4.5, 5.5]),
    ] {
        let info = file.dataset_info(path).unwrap();
        assert!(info.numeric, "{path} should be numeric: {info:?}");
        assert_eq!(file.values(path, 10).unwrap().data, expected, "{path}");
    }
    assert_eq!(file.text_values("/bool", 10).unwrap(), ["true", "false"]);
    assert!(file.validate_cell_edit("/bool", "true").is_err());
    assert_eq!(
        file.text_values("/fixed_ascii", 10).unwrap(),
        ["alpha", "beta"]
    );
    assert_eq!(
        file.text_values("/fixed_unicode", 10).unwrap(),
        ["café", "naïve"]
    );
    assert_eq!(file.text_values("/vlen_ascii", 10).unwrap(), ["one", "two"]);
    assert_eq!(
        file.text_values("/vlen_unicode", 10).unwrap(),
        ["temperature", "湿度"]
    );
    assert_eq!(file.cell_text("/vlen_ascii", &[1]).unwrap(), "two");
    assert_eq!(file.scalar_text("/label").unwrap(), "original time");
    assert_eq!(file.dataset_info("/fixed_ascii").unwrap().numeric, false);
    assert_eq!(file.dataset_info("/vlen_unicode").unwrap().numeric, false);
}

#[test]
fn hdf5_enum_datasets_are_visible_and_read_as_numeric_values() {
    let path = TempPath::new("enum", "hdf5");
    {
        let file = H5File::create(path.path()).unwrap();
        let enum_type = Datatype::enumeration(
            &Datatype::from_type::<i8>().unwrap(),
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
        )
        .unwrap();
        let dataset = file
            .new_dataset_builder()
            .empty_as(&enum_type)
            .shape([2])
            .create("enum_values")
            .unwrap();
        write_enum_raw(&dataset, &enum_type, &[0_i8, 1_i8]);
        file.flush().unwrap();
    }

    let file = File::open(path.path()).unwrap();
    assert!(matches!(
        find_entry(&file.tree, "/enum_values").kind,
        Kind::Dataset { numeric: true, .. }
    ));
    assert!(file.dataset_info("/enum_values").unwrap().numeric);
    assert_eq!(file.values("/enum_values", 10).unwrap().data, [0.0, 1.0]);
    assert!(file.validate_cell_edit("/enum_values", "1").is_err());
    assert!(file.text_values("/enum_values", 10).is_err());
}

#[test]
fn hdf5_unsupported_datatypes_are_visible_but_not_numeric() {
    let path = TempPath::new("unsupported-types", "hdf5");
    {
        let file = H5File::create(path.path()).unwrap();
        let compound = Datatype::compound(&[
            CompoundMember {
                name: "value".into(),
                offset: 0,
                datatype: Datatype::from_type::<f64>().unwrap(),
            },
            CompoundMember {
                name: "id".into(),
                offset: 8,
                datatype: Datatype::from_type::<u16>().unwrap(),
            },
        ])
        .unwrap();
        file.new_dataset_builder()
            .empty_as(&compound)
            .shape([2])
            .create("compound_values")
            .unwrap();
        file.new_dataset_builder()
            .empty_as(&Datatype::opaque(4).unwrap())
            .shape([2])
            .create("opaque_values")
            .unwrap();
        let mut bitfield_layout = BitfieldLayout::builder();
        bitfield_layout
            .size(2)
            .byte_order(ByteOrder::BigEndian)
            .bit_precision(12)
            .low_padding(Padding::Zero)
            .high_padding(Padding::Zero);
        let bitfield = Datatype::from_bitfield_layout(&bitfield_layout.build().unwrap()).unwrap();
        file.new_dataset_builder()
            .empty_as(&bitfield)
            .shape([2])
            .create("bitfield_values")
            .unwrap();
        file.flush().unwrap();
    }

    let file = File::open(path.path()).unwrap();
    for path in ["/compound_values", "/opaque_values", "/bitfield_values"] {
        let entry = find_entry(&file.tree, path);
        assert!(
            matches!(entry.kind, Kind::Dataset { numeric: false, .. }),
            "{path} should be visible but non-numeric"
        );
        if path == "/compound_values" {
            let info = file.dataset_info(path).unwrap();
            assert!(!info.numeric, "{path} should not be numeric");
        } else {
            assert!(file.dataset_info(path).is_err(), "{path} descriptor");
        }
        assert!(file.values(path, 10).is_err(), "{path} numeric read");
        assert!(file.text_values(path, 10).is_err(), "{path} text read");
        assert!(file.cell_text(path, &[0]).is_err(), "{path} cell read");
        assert!(file.validate_cell_edit(path, "1").is_err(), "{path} edit");
    }
}

#[test]
fn hdf5_storage_layouts_and_filter_pipelines_are_reported_and_read() {
    let path = TempPath::new("layouts", "hdf5");
    let expected_float = [1.25_f64, 2.5, 3.75, 5.0, 6.25, 7.5, 8.75, 10.0];
    {
        let file = H5File::create(path.path()).unwrap();
        file.new_dataset_builder()
            .with_data(&[1.0_f64, 2.0, 3.0, 4.0])
            .create("contiguous")
            .unwrap();
        file.new_dataset_builder()
            .with_data(&[8.0_f64, 9.0])
            .layout(Layout::Compact)
            .create("compact")
            .unwrap();
        let chunked_values: Vec<f64> = (1..=16).map(f64::from).collect();
        file.new_dataset_builder()
            .with_data(&chunked_values)
            .chunk([4])
            .shuffle()
            .deflate(6)
            .create("shuffle_deflate")
            .unwrap();
        file.new_dataset_builder()
            .with_data(&[1_i32, 2, 3, 4, 5, 6, 7, 8])
            .chunk([4])
            .fletcher32()
            .create("fletcher32")
            .unwrap();
        file.new_dataset_builder()
            .with_data(&[10_i32, 20, 30, 40, 50, 60, 70, 80])
            .chunk([8])
            .nbit()
            .create("nbit")
            .unwrap();
        file.new_dataset_builder()
            .with_data(&[10_i32, 20, 30, 40, 50, 60, 70, 80])
            .chunk([8])
            .scale_offset(ScaleOffset::Integer(8))
            .create("scale_offset_integer")
            .unwrap();
        file.new_dataset_builder()
            .with_data(&expected_float)
            .chunk([8])
            .scale_offset(ScaleOffset::FloatDScale(2))
            .create("scale_offset_float")
            .unwrap();
        file.flush().unwrap();
    }

    let file = File::open(path.path()).unwrap();
    let compact = file.dataset_info("/compact").unwrap();
    assert_eq!(compact.storage_layout, "Compact");
    assert_eq!(compact.chunk_shape, None);
    assert_eq!(compact.compression, "None");
    assert_eq!(file.values("/compact", 10).unwrap().data, [8.0, 9.0]);

    let contiguous = file.dataset_info("/contiguous").unwrap();
    assert_eq!(contiguous.storage_layout, "Contiguous");
    assert_eq!(contiguous.chunk_shape, None);
    assert_eq!(
        file.values("/contiguous", 10).unwrap().data,
        [1.0, 2.0, 3.0, 4.0]
    );

    let shuffle = file.dataset_info("/shuffle_deflate").unwrap();
    assert_eq!(shuffle.storage_layout, "Chunked");
    assert_eq!(shuffle.chunk_shape, Some(vec![4]));
    assert!(
        shuffle.compression.contains("Shuffle"),
        "{}",
        shuffle.compression
    );
    assert!(
        shuffle.compression.contains("GZIP (level 6)"),
        "{}",
        shuffle.compression
    );
    let values = file.values("/shuffle_deflate", 20).unwrap().data;
    assert_eq!(values, (1..=16).map(f64::from).collect::<Vec<_>>());

    let fletcher = file.dataset_info("/fletcher32").unwrap();
    assert_eq!(fletcher.compression, "Fletcher32 checksum");
    assert_eq!(
        file.values("/fletcher32", 10).unwrap().data,
        [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]
    );

    let nbit = file.dataset_info("/nbit").unwrap();
    assert_eq!(nbit.compression, "N-bit");
    assert_eq!(
        file.values("/nbit", 10).unwrap().data,
        [10.0, 20.0, 30.0, 40.0, 50.0, 60.0, 70.0, 80.0]
    );

    let scale_integer = file.dataset_info("/scale_offset_integer").unwrap();
    assert!(
        scale_integer.compression.starts_with("Scale-offset ("),
        "{}",
        scale_integer.compression
    );
    assert_eq!(
        file.values("/scale_offset_integer", 10).unwrap().data,
        [10.0, 20.0, 30.0, 40.0, 50.0, 60.0, 70.0, 80.0]
    );

    let scale_float = file.dataset_info("/scale_offset_float").unwrap();
    assert!(
        scale_float.compression.starts_with("Scale-offset ("),
        "{}",
        scale_float.compression
    );
    assert_eq!(
        file.values("/scale_offset_float", 10).unwrap().data,
        expected_float
    );
}

#[test]
fn hdf5_typed_attributes_are_inspected_edited_and_deleted_with_stale_guard() {
    let path = TempPath::new("attributes", "hdf5");
    {
        let file = H5File::create(path.path()).unwrap();
        file.new_attr::<VarLenAscii>()
            .create("title")
            .unwrap()
            .write_scalar(&VarLenAscii::from_ascii("typed attribute fixture").unwrap())
            .unwrap();
        let group = file.create_group("measurements").unwrap();
        let dataset = group
            .new_dataset_builder()
            .with_data(&[1.0_f64, -9999.0, 3.0, -9999.0])
            .create("values")
            .unwrap();
        dataset
            .new_attr::<i16>()
            .create("quality")
            .unwrap()
            .write_scalar(&3_i16)
            .unwrap();
        dataset
            .new_attr::<i32>()
            .shape([2, 2])
            .create("limits")
            .unwrap()
            .write_raw(&[1_i32, 2, 3, 4])
            .unwrap();
        dataset
            .new_attr::<FixedAscii<16>>()
            .create("fixed_label")
            .unwrap()
            .write_scalar(&FixedAscii::<16>::from_ascii("alpha").unwrap())
            .unwrap();
        dataset
            .new_attr::<VarLenUnicode>()
            .create("note")
            .unwrap()
            .write_scalar(&VarLenUnicode::from_str("café").unwrap())
            .unwrap();
        dataset
            .new_attr::<VarLenAscii>()
            .create("source")
            .unwrap()
            .write_scalar(&VarLenAscii::from_ascii("sensor").unwrap())
            .unwrap();
        dataset
            .new_attr::<f64>()
            .create("_FillValue")
            .unwrap()
            .write_scalar(&-9999.0_f64)
            .unwrap();
        group
            .new_attr::<VarLenAscii>()
            .create("title")
            .unwrap()
            .write_scalar(&VarLenAscii::from_ascii("measurements").unwrap())
            .unwrap();
        file.flush().unwrap();
    }

    let root = inspect_metadata(path.path(), "/").unwrap();
    assert_eq!(root.format, MetadataFormat::Hdf5);
    assert!(root.attributes.iter().any(|attribute| {
        attribute.name == "title"
            && attribute.kind == MetadataKind::Text
            && attribute.value == "typed attribute fixture"
    }));

    let group = inspect_metadata(path.path(), "/measurements").unwrap();
    assert_eq!(group.format, MetadataFormat::Hdf5);
    assert!(group
        .attributes
        .iter()
        .any(|attribute| { attribute.name == "title" && attribute.value == "measurements" }));

    let snapshot = inspect_metadata(path.path(), "/measurements/values").unwrap();
    assert_eq!(snapshot.format, MetadataFormat::Hdf5);
    assert_eq!(snapshot.dataset_kind, Some(MetadataKind::F64));
    let quality = snapshot
        .attributes
        .iter()
        .find(|attribute| attribute.name == "quality")
        .unwrap();
    assert_eq!(
        (
            quality.kind,
            quality.value.as_str(),
            quality.shape.as_slice()
        ),
        (MetadataKind::I16, "3", &[][..])
    );
    let limits = snapshot
        .attributes
        .iter()
        .find(|attribute| attribute.name == "limits")
        .unwrap();
    assert_eq!(limits.kind, MetadataKind::I32);
    assert_eq!(limits.shape, vec![2, 2]);
    assert_eq!(limits.value, "[1, 2, 3, 4]");
    let fixed = snapshot
        .attributes
        .iter()
        .find(|attribute| attribute.name == "fixed_label")
        .unwrap();
    assert_eq!(fixed.fixed_string.unwrap().length, 16);
    assert!(snapshot
        .attributes
        .iter()
        .any(|attribute| { attribute.name == "note" && attribute.value == "café" }));
    assert!(snapshot.attributes.iter().any(|attribute| {
        attribute.name == "_FillValue" && attribute.kind == MetadataKind::F64 && attribute.editable
    }));

    let stale = MetadataEdit {
        name: "quality".into(),
        value: "9".into(),
        kind: MetadataKind::I16,
        array: false,
        expected: Some("99".into()),
    };
    assert!(
        validate_metadata_edit(path.path(), "/measurements/values", &stale)
            .unwrap_err()
            .contains("changed on disk")
    );
    let too_long = MetadataEdit {
        name: "fixed_label".into(),
        value: "x".repeat(17),
        kind: MetadataKind::Text,
        array: false,
        expected: Some("alpha".into()),
    };
    assert!(
        validate_metadata_edit(path.path(), "/measurements/values", &too_long)
            .unwrap_err()
            .contains("at most 16 bytes")
    );

    apply_metadata_edit(
        path.path(),
        "/measurements/values",
        &MetadataEdit {
            name: "quality".into(),
            value: "9".into(),
            kind: MetadataKind::I16,
            array: false,
            expected: Some("3".into()),
        },
    )
    .unwrap();
    apply_metadata_delete(
        path.path(),
        "/measurements/values",
        &MetadataDelete {
            name: "source".into(),
            expected: "sensor".into(),
        },
    )
    .unwrap();

    let reopened = File::open(path.path()).unwrap();
    assert!(reopened
        .attributes("/measurements/values")
        .unwrap()
        .iter()
        .any(|attribute| attribute.name == "quality" && attribute.value == "9"));
    assert!(!reopened
        .attributes("/measurements/values")
        .unwrap()
        .iter()
        .any(|attribute| attribute.name == "source"));
    assert_eq!(
        reopened.values("/measurements/values", 10).unwrap().data,
        [1.0, -9999.0, 3.0, -9999.0]
    );
    assert!(reopened
        .attributes("/")
        .unwrap()
        .iter()
        .any(|attribute| attribute.name == "title"));
    assert!(reopened
        .attributes("/measurements")
        .unwrap()
        .iter()
        .any(|attribute| attribute.name == "title"));
}

#[test]
fn hdf5_cell_edit_and_slice_preserve_type_and_untouched_values() {
    let path = TempPath::new("mutations", "hdf5");
    {
        let file = H5File::create(path.path()).unwrap();
        let dataset = file
            .new_dataset::<i64>()
            .shape([4])
            .create("values")
            .unwrap();
        dataset.write_raw(&[1_i64, 2, 3, 4]).unwrap();
        dataset
            .new_attr::<i16>()
            .create("quality")
            .unwrap()
            .write_scalar(&3_i16)
            .unwrap();
        let nested = file.create_group("nested").unwrap();
        nested
            .new_dataset::<f64>()
            .shape([2])
            .create("keep")
            .unwrap()
            .write_raw(&[1.0_f64, 2.0])
            .unwrap();
        file.flush().unwrap();
    }

    let mut file = File::open(path.path()).unwrap();
    assert_eq!(file.cell_text("/values", &[1]).unwrap(), "2");
    assert_eq!(file.validate_cell_edit("/values", "20").unwrap(), "20");
    file.release_for_edit().unwrap();
    let outcome = File::apply_cell_edits(
        path.path(),
        "/values",
        &[CellEdit {
            coordinates: vec![1],
            original: "2".into(),
            replacement: "20".into(),
        }],
    );
    assert!(outcome.error.is_none(), "{:?}", outcome.error);
    assert_eq!(outcome.applied, 1);
    let stale = File::apply_cell_edits(
        path.path(),
        "/values",
        &[CellEdit {
            coordinates: vec![2],
            original: "2".into(),
            replacement: "30".into(),
        }],
    );
    assert_eq!(stale.applied, 0);
    assert!(stale.error.unwrap().contains("changed on disk"));

    execute_dataset_operation(&DatasetOperationRequest {
        mode: h5jive_data::ComparisonMode::Index,
        encoding: h5jive_data::ValueEncoding::Stored,
        left_file: path.path().to_path_buf(),
        left_path: "/values".into(),
        right: None,
        operation: DatasetOperation::Slice,
        ranges: vec![AxisRange {
            start: 0,
            stop: 4,
            step: 2,
        }],
        destination: DatasetOutputTarget::Existing(path.path().to_path_buf()),
        output_path: "/sliced".into(),
        chunk_elements: 2,
    })
    .unwrap();

    let reopened = File::open(path.path()).unwrap();
    assert_eq!(
        reopened.values("/values", 10).unwrap().data,
        [1.0, 20.0, 3.0, 4.0]
    );
    let info = reopened.dataset_info("/values").unwrap();
    assert_eq!(info.shape, vec![4]);
    assert!(info.numeric);
    assert!(reopened
        .attributes("/values")
        .unwrap()
        .iter()
        .any(|attribute| attribute.name == "quality" && attribute.value == "3"));
    let sliced = reopened.dataset_info("/sliced").unwrap();
    assert_eq!(sliced.shape, vec![2]);
    assert_eq!(reopened.values("/sliced", 10).unwrap().data, [1.0, 3.0]);
    assert_eq!(
        reopened.values("/nested/keep", 10).unwrap().data,
        [1.0, 2.0]
    );
}

#[test]
fn hdf5_dimension_scales_are_identified_and_axis_names_resolve() {
    let path = TempPath::new("dimension-scales", "nc");
    {
        let mut file = netcdf::create(path.path()).unwrap();
        file.add_dimension("time", 3).unwrap();
        file.add_dimension("station", 2).unwrap();
        let mut time = file.add_variable::<f64>("time", &["time"]).unwrap();
        time.put_attribute("units", "days since 2024-01-01 00:00:00")
            .unwrap();
        let mut station = file.add_variable::<i32>("station", &["station"]).unwrap();
        station
            .put_attribute("long_name", "Station identifier")
            .unwrap();
        file.add_variable::<f32>("temperature", &["time", "station"])
            .unwrap()
            .put_attribute("units", "K")
            .unwrap();
        file.add_attribute("title", "dimension scale fixture")
            .unwrap();
        file.enddef().unwrap();
        file.variable_mut("time")
            .unwrap()
            .put_values(&[0.0, 1.0, 2.0], ..)
            .unwrap();
        file.variable_mut("station")
            .unwrap()
            .put_values(&[10_i32, 20], ..)
            .unwrap();
        file.variable_mut("temperature")
            .unwrap()
            .put_values(&[270.0_f32, 271.0, 272.0, 273.0, 274.0, 275.0], ..)
            .unwrap();
        file.close().unwrap();
    }

    let file = File::open(path.path()).unwrap();
    assert_eq!(file.format, FileFormat::Netcdf4);
    assert!(find_entry(&file.tree, "/time").is_dimension_scale);
    assert!(find_entry(&file.tree, "/station").is_dimension_scale);
    assert!(!find_entry(&file.tree, "/temperature").is_dimension_scale);
    assert_eq!(
        file.axis_names("/temperature").unwrap(),
        ["time", "station"]
    );
    let dimensions = file
        .attributes("/temperature")
        .unwrap()
        .into_iter()
        .find(|attribute| attribute.name == "DIMENSION_LIST")
        .unwrap();
    assert_eq!(dimensions.value, "time, station");
    assert_eq!(file.values("/temperature", 10).unwrap().data.len(), 6);

    let snapshot = inspect_metadata(path.path(), "/temperature").unwrap();
    assert_eq!(snapshot.format, MetadataFormat::Netcdf4);
    let hidden = snapshot
        .attributes
        .iter()
        .find(|attribute| attribute.name == "DIMENSION_LIST")
        .unwrap();
    assert!(!hidden.editable);
    assert!(hidden
        .read_only_reason
        .as_deref()
        .unwrap_or("")
        .contains("hidden from the NetCDF attribute API"));
}

#[test]
fn hdf5_group_copy_preserves_links_and_attributes() {
    let external = TempPath::new("copy-external", "hdf5");
    {
        let file = H5File::create(external.path()).unwrap();
        file.new_dataset_builder()
            .with_data(&[42_i32])
            .create("target")
            .unwrap();
        file.flush().unwrap();
    }
    let source_path = TempPath::new("copy-source", "hdf5");
    {
        let file = H5File::create(source_path.path()).unwrap();
        let tree = file.create_group("tree").unwrap();
        let values = tree
            .new_dataset_builder()
            .with_data(&[11.0_f32, 12.0])
            .create("values")
            .unwrap();
        values
            .new_attr::<VarLenAscii>()
            .create("units")
            .unwrap()
            .write_scalar(&VarLenAscii::from_ascii("K").unwrap())
            .unwrap();
        tree.link_hard("values", "hard").unwrap();
        tree.link_soft("values", "soft").unwrap();
        tree.link_external(
            external.path().file_name().unwrap().to_str().unwrap(),
            "/target",
            "external",
        )
        .unwrap();
        tree.new_attr::<VarLenAscii>()
            .create("title")
            .unwrap()
            .write_scalar(&VarLenAscii::from_ascii("copied tree").unwrap())
            .unwrap();
        file.flush().unwrap();
    }
    let destination_path = TempPath::new("copy-destination", "hdf5");
    {
        let file = H5File::create(destination_path.path()).unwrap();
        file.new_dataset_builder()
            .with_data(&[1_i32, 2])
            .create("existing")
            .unwrap();
        file.flush().unwrap();
    }

    let source = File::open(source_path.path()).unwrap();
    let destination = File::open(destination_path.path()).unwrap();
    let plan = copy_plan(&source, &destination);
    assert_eq!(
        plan,
        [CopyItem {
            path: "/tree".into(),
            kind: Hdf5ObjectKind::Group,
        }]
    );
    drop(source);
    drop(destination);
    let outcome = copy_missing_objects(source_path.path(), destination_path.path(), &plan);
    assert_eq!(outcome.copied, 1);
    assert!(outcome.error.is_none(), "{:?}", outcome.error);

    let destination = H5File::open(destination_path.path()).unwrap();
    assert_eq!(
        destination
            .dataset("/tree/values")
            .unwrap()
            .read_raw::<f32>()
            .unwrap(),
        [11.0, 12.0]
    );
    assert!(destination
        .dataset("/tree/values")
        .unwrap()
        .attr("units")
        .is_ok());
    let group = destination.group("/tree").unwrap();
    let links: std::collections::BTreeMap<String, LinkType> = group
        .links(IndexType::Name, IterationOrder::Increasing)
        .unwrap()
        .into_iter()
        .map(|(name, link)| (name, link.link_type))
        .collect();
    assert_eq!(links.get("hard"), Some(&LinkType::Hard));
    assert_eq!(links.get("soft"), Some(&LinkType::Soft));
    assert_eq!(links.get("external"), Some(&LinkType::External));
    assert_eq!(
        destination
            .dataset("/tree/hard")
            .unwrap()
            .read_raw::<f32>()
            .unwrap(),
        [11.0, 12.0]
    );
    assert_eq!(
        destination
            .dataset("/tree/soft")
            .unwrap()
            .read_raw::<f32>()
            .unwrap(),
        [11.0, 12.0]
    );
    assert!(group.attr("title").is_ok());
    assert_eq!(
        destination
            .dataset("/existing")
            .unwrap()
            .read_raw::<i32>()
            .unwrap(),
        [1, 2]
    );
    drop(destination);

    let source = File::open(source_path.path()).unwrap();
    let destination = File::open(destination_path.path()).unwrap();
    let second_plan = copy_plan(&source, &destination);
    drop(source);
    drop(destination);
    assert!(second_plan.is_empty());
    assert_eq!(
        copy_missing_objects(source_path.path(), destination_path.path(), &second_plan).copied,
        0
    );
}

#[test]
fn hdf5_dataset_references_survive_copy() {
    let source_path = TempPath::new("reference-source", "hdf5");
    let destination_path = TempPath::new("reference-destination", "hdf5");
    {
        let source = H5File::create(source_path.path()).unwrap();
        source
            .new_dataset_builder()
            .with_data(&[42_i32])
            .create("target")
            .unwrap();
        let reference: TestReference = source.group("/").unwrap().reference("target").unwrap();
        source
            .new_dataset_builder()
            .with_data(&[reference])
            .create("refs")
            .unwrap();
        source.flush().unwrap();
    }
    drop(H5File::create(destination_path.path()).unwrap());
    let plan = [CopyItem {
        path: "/refs".into(),
        kind: Hdf5ObjectKind::Dataset,
    }];
    assert_eq!(
        copy_missing_objects(source_path.path(), destination_path.path(), &plan).error,
        None
    );
    let destination = H5File::open(destination_path.path()).unwrap();
    let references = destination
        .dataset("/refs")
        .unwrap()
        .read_1d::<TestReference>()
        .unwrap();
    assert!(matches!(
        destination
            .group("/")
            .unwrap()
            .dereference(&references[0])
            .unwrap(),
        hdf5_metno::ReferencedObject::Dataset(_)
    ));
}

#[test]
fn hdf5_copy_rejects_reference_attributes_before_mutating_destination() {
    let source_path = TempPath::new("guard-source", "nc");
    let destination_path = TempPath::new("guard-destination", "nc");
    {
        let mut source = netcdf::create(source_path.path()).unwrap();
        source.add_group("copied").unwrap();
        source.add_dimension("copied/n", 2).unwrap();
        source
            .add_variable::<f64>("copied/values", &["n"])
            .unwrap()
            .put_attribute("units", "m")
            .unwrap();
        source
            .add_attribute("copied/title", "Copied group")
            .unwrap();
        source.enddef().unwrap();
        source
            .variable_mut("copied/values")
            .unwrap()
            .put_values(&[7.5_f64, 8.5], ..)
            .unwrap();
        source.close().unwrap();
    }
    {
        let mut destination = netcdf::create(destination_path.path()).unwrap();
        destination.add_dimension("x", 3).unwrap();
        destination
            .add_variable::<f64>("x", &["x"])
            .unwrap()
            .put_attribute("units", "m")
            .unwrap();
        destination.enddef().unwrap();
        destination
            .variable_mut("x")
            .unwrap()
            .put_values(&[0.5_f64, 1.5, 2.5], ..)
            .unwrap();
        destination.close().unwrap();
    }

    let source = File::open(source_path.path()).unwrap();
    let destination = File::open(destination_path.path()).unwrap();
    let plan = copy_plan(&source, &destination);
    assert_eq!(plan.len(), 1);
    assert_eq!(plan[0].path, "/copied");
    drop(source);
    drop(destination);
    let outcome = copy_missing_objects(source_path.path(), destination_path.path(), &plan);
    assert_eq!(outcome.copied, 0);
    let error = outcome.error.unwrap();
    assert!(error.contains("reference"), "{error}");

    let reopened = netcdf::open(destination_path.path()).unwrap();
    assert!(reopened.group("copied").unwrap().is_none());
    assert_eq!(
        reopened
            .variable("x")
            .unwrap()
            .get_values::<f64, _>(..)
            .unwrap()
            .as_slice(),
        [0.5, 1.5, 2.5]
    );
}

#[test]
fn hdf5_netcdf4_hidden_attributes_are_visible_and_protected() {
    let path = TempPath::new("boundary", "nc");
    {
        let mut file = netcdf::create(path.path()).unwrap();
        file.add_dimension("x", 4).unwrap();
        let mut coordinate = file.add_variable::<f64>("x", &["x"]).unwrap();
        coordinate.put_attribute("units", "m").unwrap();
        let mut values = file.add_variable::<i16>("values", &["x"]).unwrap();
        values.put_attribute("_FillValue", -32767_i16).unwrap();
        values.put_attribute("scale_factor", 0.1_f64).unwrap();
        values.put_attribute("add_offset", 20.0_f64).unwrap();
        values
            .put_attribute("long_name", "Boundary values")
            .unwrap();
        file.add_attribute("Conventions", "CF-1.13").unwrap();
        file.enddef().unwrap();
        file.variable_mut("x")
            .unwrap()
            .put_values(&[0.5_f64, 1.5, 2.5, 3.5], ..)
            .unwrap();
        file.variable_mut("values")
            .unwrap()
            .put_values(&[1_i16, 2, -32767, 4], ..)
            .unwrap();
        file.close().unwrap();
    }

    {
        let file = File::open(path.path()).unwrap();
        assert_eq!(file.format, FileFormat::Netcdf4);
        let root_attributes = file.attributes("/").unwrap();
        assert!(root_attributes.iter().any(|attribute| {
            attribute.name == "_NCProperties" && attribute.value.contains("netcdf")
        }));
    }
    let root_snapshot = inspect_metadata(path.path(), "/").unwrap();
    let properties = root_snapshot
        .attributes
        .iter()
        .find(|attribute| attribute.name == "_NCProperties")
        .unwrap();
    assert!(!properties.editable);
    let snapshot = inspect_metadata(path.path(), "/values").unwrap();
    assert_eq!(snapshot.format, MetadataFormat::Netcdf4);
    for name in ["_FillValue", "scale_factor", "add_offset", "long_name"] {
        assert!(
            snapshot
                .attributes
                .iter()
                .any(|attribute| attribute.name == name),
            "missing {name}"
        );
    }
    let hidden = snapshot
        .attributes
        .iter()
        .find(|attribute| attribute.name == "DIMENSION_LIST")
        .unwrap();
    assert!(!hidden.editable);
    assert!(validate_metadata_edit(
        path.path(),
        "/",
        &MetadataEdit {
            name: "_NCProperties".into(),
            value: "changed".into(),
            kind: MetadataKind::Text,
            array: false,
            expected: Some(properties.value.clone()),
        }
    )
    .is_err());

    apply_metadata_edit(
        path.path(),
        "/values",
        &MetadataEdit {
            name: "long_name".into(),
            value: "Edited boundary".into(),
            kind: MetadataKind::Text,
            array: false,
            expected: Some("Boundary values".into()),
        },
    )
    .unwrap();
    let reopened = File::open(path.path()).unwrap();
    assert_eq!(reopened.format, FileFormat::Netcdf4);
    assert!(reopened
        .attributes("/")
        .unwrap()
        .iter()
        .any(|attribute| attribute.name == "_NCProperties"));
    assert_eq!(
        reopened.values("/values", 10).unwrap().data,
        [1.0, 2.0, -32767.0, 4.0]
    );
}
