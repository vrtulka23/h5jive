//! Typed attribute inspection and edits, with NetCDF conventions kept in the backend.

use crate::{geographic_coordinate_role, same_file, File, Kind, WritableFile};
use hdf5_metno::{
    types::{
        FixedAscii, FixedUnicode, FloatSize, IntSize, TypeDescriptor, VarLenArray, VarLenAscii,
        VarLenUnicode,
    },
    Attribute as H5Attribute, Dataset as H5Dataset, File as H5File, H5Type, Hyperslab, Location,
    ObjectReference1, ReferencedObject, SliceOrIndex,
};
use ndarray::{ArrayD, IxDyn};
use netcdf::{
    types::{FloatType, IntType, NcTypeDescriptor, NcVariableType},
    AttributeValue as NcValue,
};
use std::{
    ffi::{CStr, CString},
    path::Path,
    str::FromStr,
};

mod copy;
mod edit;
mod inspect;
mod markers;
mod parse;
mod write;

pub use copy::*;
pub use edit::*;
pub use inspect::*;
pub use markers::*;
pub use parse::*;
pub use write::*;

const FILL_CHUNK: usize = 4096;
const MAX_FIXED_STRING_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetadataFormat {
    Hdf5,
    Netcdf4,
    NetcdfClassic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetadataKind {
    Text,
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    I64,
    U64,
    F32,
    F64,
    Other,
}

impl MetadataKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::I8 => "i8",
            Self::U8 => "u8",
            Self::I16 => "i16",
            Self::U16 => "u16",
            Self::I32 => "i32",
            Self::U32 => "u32",
            Self::I64 => "i64",
            Self::U64 => "u64",
            Self::F32 => "f32",
            Self::F64 => "f64",
            Self::Other => "Other",
        }
    }

    pub fn is_numeric(self) -> bool {
        matches!(
            self,
            Self::I8
                | Self::U8
                | Self::I16
                | Self::U16
                | Self::I32
                | Self::U32
                | Self::I64
                | Self::U64
                | Self::F32
                | Self::F64
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetadataAttribute {
    pub name: String,
    pub value: String,
    pub kind: MetadataKind,
    /// Empty for scalar attributes and the original dimensions for array attributes.
    pub shape: Vec<usize>,
    /// Stored byte capacity for scalar fixed-length HDF5 text attributes.
    pub fixed_string: Option<FixedString>,
    pub editable: bool,
    pub read_only_reason: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FixedString {
    pub length: usize,
    pub ascii: bool,
}

impl FixedString {
    pub fn encoding_label(self) -> &'static str {
        if self.ascii {
            "ASCII"
        } else {
            "Unicode"
        }
    }

    pub fn validate_value(self, value: &str) -> Result<(), String> {
        if value.contains('\0') {
            return Err("Text attributes cannot contain NUL characters".into());
        }
        let bytes = value.len();
        if bytes > self.length {
            return Err(format!(
                "Value is {bytes} bytes, but this fixed-length {} attribute holds at most {} bytes",
                self.encoding_label(),
                self.length
            ));
        }
        if self.ascii && !value.is_ascii() {
            return Err("This fixed-length attribute only accepts ASCII text".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct MetadataSnapshot {
    pub format: MetadataFormat,
    pub attributes: Vec<MetadataAttribute>,
    pub dataset_kind: Option<MetadataKind>,
    pub latitude_candidates: Vec<String>,
    pub longitude_candidates: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct MetadataEdit {
    pub name: String,
    pub value: String,
    pub kind: MetadataKind,
    /// Whether this edit writes a one-dimensional array. Existing arrays keep their shape.
    pub array: bool,
    /// Value read when the edit was created; None means the attribute must not exist.
    pub expected: Option<String>,
}

#[derive(Clone, Debug)]
pub struct MetadataDelete {
    pub name: String,
    /// Value read when the delete was requested; protects against stale metadata.
    pub expected: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "h5jive_metadata_{}_{}_{}.nc",
            name,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn hdf5_scalar_attribute_is_typed_and_checked_against_stale_value() {
        let file_path = path("hdf5");
        let file = H5File::create(&file_path).unwrap();
        file.new_dataset::<f64>()
            .shape([2])
            .create("values")
            .unwrap();
        file.dataset("values")
            .unwrap()
            .new_attr::<i16>()
            .create("quality")
            .unwrap()
            .write_scalar(&3)
            .unwrap();
        drop(file);
        let snapshot = inspect_metadata(&file_path, "/values").unwrap();
        assert_eq!(snapshot.format, MetadataFormat::Hdf5);
        let edit = MetadataEdit {
            name: "quality".into(),
            value: "7".into(),
            kind: MetadataKind::I16,
            array: false,
            expected: Some("3".into()),
        };
        apply_metadata_edit(&file_path, "/values", &edit).unwrap();
        assert_eq!(
            H5File::open(&file_path)
                .unwrap()
                .dataset("values")
                .unwrap()
                .attr("quality")
                .unwrap()
                .read_scalar::<i16>()
                .unwrap(),
            7
        );
        assert!(apply_metadata_edit(&file_path, "/values", &edit)
            .unwrap_err()
            .contains("changed on disk"));
        std::fs::remove_file(file_path).unwrap();
    }

    #[test]
    fn hdf5_fixed_length_scalar_text_is_editable_and_length_checked() {
        let file_path = path("hdf5_fixed_text");
        let file = H5File::create(&file_path).unwrap();
        file.new_attr::<FixedAscii<8>>()
            .create("Conventions")
            .unwrap()
            .write_scalar(&FixedAscii::<8>::from_ascii("CF-1.6").unwrap())
            .unwrap();
        file.new_attr::<FixedUnicode<8>>()
            .create("title")
            .unwrap()
            .write_scalar(&FixedUnicode::<8>::from_str("café").unwrap())
            .unwrap();
        drop(file);

        let snapshot = inspect_metadata(&file_path, "/").unwrap();
        let conventions = snapshot
            .attributes
            .iter()
            .find(|attribute| attribute.name == "Conventions")
            .unwrap();
        assert_eq!(conventions.kind, MetadataKind::Text);
        assert_eq!(
            conventions.fixed_string,
            Some(FixedString {
                length: 8,
                ascii: true
            })
        );
        assert!(conventions.editable);
        let title = snapshot
            .attributes
            .iter()
            .find(|attribute| attribute.name == "title")
            .unwrap();
        assert_eq!(
            title.fixed_string,
            Some(FixedString {
                length: 8,
                ascii: false
            })
        );

        let edit = MetadataEdit {
            name: "Conventions".into(),
            value: "CF-1.7".into(),
            kind: MetadataKind::Text,
            array: false,
            expected: Some(conventions.value.clone()),
        };
        apply_metadata_edit(&file_path, "/", &edit).unwrap();

        let snapshot = inspect_metadata(&file_path, "/").unwrap();
        let conventions = snapshot
            .attributes
            .iter()
            .find(|attribute| attribute.name == "Conventions")
            .unwrap();
        assert_eq!(conventions.value, "CF-1.7");
        let too_long = MetadataEdit {
            name: "Conventions".into(),
            value: "CF-1.7-TOO-LONG".into(),
            kind: MetadataKind::Text,
            array: false,
            expected: Some(conventions.value.clone()),
        };
        let error = validate_metadata_edit(&file_path, "/", &too_long).unwrap_err();
        assert!(error.contains("at most 8 bytes"), "{error}");

        let title_edit = MetadataEdit {
            name: "title".into(),
            value: "café!".into(),
            kind: MetadataKind::Text,
            array: false,
            expected: Some(title.value.clone()),
        };
        apply_metadata_edit(&file_path, "/", &title_edit).unwrap();
        let snapshot = inspect_metadata(&file_path, "/").unwrap();
        assert_eq!(
            snapshot
                .attributes
                .iter()
                .find(|attribute| attribute.name == "title")
                .unwrap()
                .value,
            "café!"
        );

        let file = H5File::open(&file_path).unwrap();
        let attribute = file.attr("Conventions").unwrap();
        assert_eq!(
            attribute.dtype().unwrap().to_descriptor().unwrap(),
            TypeDescriptor::FixedAscii(8)
        );
        drop(attribute);
        drop(file);
        let _ = std::fs::remove_file(file_path);
    }

    #[test]
    fn hdf5_attribute_copy_preserves_type_shape_and_unrelated_data() {
        let source_path = path("hdf5_attr_copy_source");
        let destination_path = path("hdf5_attr_copy_destination");
        let source = H5File::create(&source_path).unwrap();
        let destination = H5File::create(&destination_path).unwrap();
        for file in [&source, &destination] {
            file.new_dataset_builder()
                .with_data(&[1.0_f64, 2.0, 3.0])
                .create("values")
                .unwrap();
        }
        let source_dataset = source.dataset("values").unwrap();
        source_dataset
            .new_attr::<i16>()
            .shape([2, 2])
            .create("quality")
            .unwrap()
            .write_raw(&[1_i16, 2, 3, 4])
            .unwrap();
        source_dataset
            .new_attr::<VarLenUnicode>()
            .create("keep")
            .unwrap()
            .write_scalar(&VarLenUnicode::from_str("source").unwrap())
            .unwrap();
        let destination_dataset = destination.dataset("values").unwrap();
        destination_dataset
            .new_attr::<f32>()
            .create("quality")
            .unwrap()
            .write_scalar(&9.0_f32)
            .unwrap();
        destination_dataset
            .new_attr::<VarLenUnicode>()
            .create("keep")
            .unwrap()
            .write_scalar(&VarLenUnicode::from_str("destination").unwrap())
            .unwrap();
        drop((source_dataset, destination_dataset));
        drop((source, destination));

        let source_snapshot = inspect_metadata(&source_path, "/values").unwrap();
        let destination_snapshot = inspect_metadata(&destination_path, "/values").unwrap();
        let expected_source = source_snapshot
            .attributes
            .iter()
            .find(|attribute| attribute.name == "quality")
            .unwrap();
        let expected_destination = destination_snapshot
            .attributes
            .iter()
            .find(|attribute| attribute.name == "quality")
            .unwrap();
        copy_metadata_attribute(
            &source_path,
            &destination_path,
            "/values",
            "quality",
            expected_source,
            Some(expected_destination),
        )
        .unwrap();

        let file = H5File::open(&destination_path).unwrap();
        let dataset = file.dataset("values").unwrap();
        let quality = dataset.attr("quality").unwrap();
        assert_eq!(quality.shape(), [2, 2]);
        assert_eq!(quality.read_raw::<i16>().unwrap(), [1, 2, 3, 4]);
        assert_eq!(dataset.read_raw::<f64>().unwrap(), [1.0, 2.0, 3.0]);
        assert_eq!(
            dataset
                .attr("keep")
                .unwrap()
                .read_scalar::<VarLenUnicode>()
                .unwrap()
                .as_str(),
            "destination"
        );
        drop(quality);
        drop((dataset, file));

        let destination_snapshot = inspect_metadata(&destination_path, "/values").unwrap();
        let expected_destination = destination_snapshot
            .attributes
            .iter()
            .find(|attribute| attribute.name == "quality")
            .unwrap();
        let stale = H5File::open_rw(&destination_path).unwrap();
        stale
            .dataset("values")
            .unwrap()
            .attr("quality")
            .unwrap()
            .write_raw(&[8_i16, 9, 10, 11])
            .unwrap();
        stale.flush().unwrap();
        drop(stale);
        let error = copy_metadata_attribute(
            &source_path,
            &destination_path,
            "/values",
            "quality",
            expected_source,
            Some(expected_destination),
        )
        .unwrap_err();
        assert!(error.contains("changed on disk"));
        let file = H5File::open(&destination_path).unwrap();
        assert_eq!(
            file.dataset("values")
                .unwrap()
                .attr("quality")
                .unwrap()
                .read_raw::<i16>()
                .unwrap(),
            [8, 9, 10, 11]
        );
        drop(file);
        std::fs::remove_file(source_path).unwrap();
        std::fs::remove_file(destination_path).unwrap();
    }

    #[test]
    fn hdf5_attribute_copy_creates_missing_attributes_and_rejects_same_file() {
        let source_path = path("hdf5_attr_create_source");
        let destination_path = path("hdf5_attr_create_destination");
        let source = H5File::create(&source_path).unwrap();
        let destination = H5File::create(&destination_path).unwrap();
        for file in [&source, &destination] {
            file.new_dataset_builder()
                .with_data(&[1_u8, 2])
                .create("values")
                .unwrap();
        }
        source
            .dataset("values")
            .unwrap()
            .new_attr::<u16>()
            .shape([2])
            .create("flags")
            .unwrap()
            .write_raw(&[4_u16, 5])
            .unwrap();
        destination
            .dataset("values")
            .unwrap()
            .new_attr::<i8>()
            .create("destination_only")
            .unwrap()
            .write_scalar(&-3)
            .unwrap();
        drop((source, destination));

        let expected = inspect_metadata(&source_path, "/values")
            .unwrap()
            .attributes
            .into_iter()
            .find(|attribute| attribute.name == "flags")
            .unwrap();
        copy_metadata_attribute(
            &source_path,
            &destination_path,
            "/values",
            "flags",
            &expected,
            None,
        )
        .unwrap();
        let copied = inspect_metadata(&destination_path, "/values").unwrap();
        let flags = copied
            .attributes
            .iter()
            .find(|attribute| attribute.name == "flags")
            .unwrap();
        assert_eq!(flags.kind, MetadataKind::U16);
        assert_eq!(flags.shape, [2]);
        assert_eq!(flags.value, "[4, 5]");
        let reverse_expected = inspect_metadata(&destination_path, "/values")
            .unwrap()
            .attributes
            .into_iter()
            .find(|attribute| attribute.name == "destination_only")
            .unwrap();
        copy_metadata_attribute(
            &destination_path,
            &source_path,
            "/values",
            "destination_only",
            &reverse_expected,
            None,
        )
        .unwrap();
        let reverse = inspect_metadata(&source_path, "/values").unwrap();
        let destination_only = reverse
            .attributes
            .iter()
            .find(|attribute| attribute.name == "destination_only")
            .unwrap();
        assert_eq!(destination_only.kind, MetadataKind::I8);
        assert_eq!(destination_only.value, "-3");
        assert!(copy_metadata_attribute(
            &source_path,
            &source_path,
            "/values",
            "flags",
            &expected,
            None,
        )
        .unwrap_err()
        .contains("different files"));

        let source = H5File::open_rw(&source_path).unwrap();
        source
            .dataset("values")
            .unwrap()
            .new_attr::<u8>()
            .create("read_only_probe")
            .unwrap()
            .write_scalar(&1)
            .unwrap();
        source.flush().unwrap();
        drop(source);
        let probe = inspect_metadata(&source_path, "/values")
            .unwrap()
            .attributes
            .into_iter()
            .find(|attribute| attribute.name == "read_only_probe")
            .unwrap();
        let mut permissions = std::fs::metadata(&destination_path).unwrap().permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(&destination_path, permissions.clone()).unwrap();
        assert!(copy_metadata_attribute(
            &source_path,
            &destination_path,
            "/values",
            "read_only_probe",
            &probe,
            None,
        )
        .unwrap_err()
        .contains("read-only"));
        permissions.set_readonly(false);
        std::fs::set_permissions(&destination_path, permissions).unwrap();
        assert!(inspect_metadata(&destination_path, "/values")
            .unwrap()
            .attributes
            .iter()
            .all(|attribute| attribute.name != "read_only_probe"));
        std::fs::remove_file(source_path).unwrap();
        std::fs::remove_file(destination_path).unwrap();
    }

    #[test]
    fn netcdf_attribute_copy_respects_protected_attributes() {
        fn check(classic: bool) {
            let source_path = path(if classic {
                "netcdf_attr_copy_classic_source"
            } else {
                "netcdf_attr_copy4_source"
            });
            let destination_path = path(if classic {
                "netcdf_attr_copy_classic_destination"
            } else {
                "netcdf_attr_copy4_destination"
            });
            for (path, description) in [
                (&source_path, Some("source description")),
                (&destination_path, None),
            ] {
                let options = if classic {
                    netcdf::Options::empty()
                } else {
                    netcdf::Options::NETCDF4
                };
                let mut file = netcdf::create_with(path, options).unwrap();
                file.add_dimension("sample", 2).unwrap();
                let mut variable = file.add_variable::<f32>("values", &["sample"]).unwrap();
                if let Some(description) = description {
                    variable.put_attribute("description", description).unwrap();
                }
                variable.put_attribute("scale_factor", 0.5_f32).unwrap();
                drop(variable);
                file.enddef().unwrap();
                let mut variable = file.variable_mut("values").unwrap();
                variable.put_values(&[1.0_f32, 2.0], ..).unwrap();
                drop(variable);
                drop(file);
            }
            let source_snapshot = inspect_metadata(&source_path, "/values").unwrap();
            let expected = source_snapshot
                .attributes
                .iter()
                .find(|attribute| attribute.name == "description")
                .unwrap();
            copy_metadata_attribute(
                &source_path,
                &destination_path,
                "/values",
                "description",
                expected,
                None,
            )
            .unwrap();
            let file = netcdf::open(&destination_path).unwrap();
            let variable = file.variable("values").unwrap();
            assert_eq!(
                variable.attribute_value("description").unwrap().unwrap(),
                NcValue::Str("source description".into())
            );
            assert_eq!(variable.get_values::<f32, _>(..).unwrap(), [1.0, 2.0]);
            drop(variable);
            drop(file);

            let protected = source_snapshot
                .attributes
                .iter()
                .find(|attribute| attribute.name == "scale_factor")
                .unwrap();
            assert!(copy_metadata_attribute(
                &source_path,
                &destination_path,
                "/values",
                "scale_factor",
                protected,
                source_snapshot
                    .attributes
                    .iter()
                    .find(|attribute| attribute.name == "scale_factor"),
            )
            .unwrap_err()
            .contains("dedicated editor"));
            std::fs::remove_file(source_path).unwrap();
            std::fs::remove_file(destination_path).unwrap();
        }
        check(true);
        check(false);
    }

    #[test]
    fn hdf5_attribute_delete_requires_the_current_value_and_removes_it() {
        let file_path = path("hdf5_delete");
        let file = H5File::create(&file_path).unwrap();
        let dataset = file
            .new_dataset::<f64>()
            .shape([2])
            .create("values")
            .unwrap();
        dataset
            .new_attr::<i16>()
            .create("quality")
            .unwrap()
            .write_scalar(&3)
            .unwrap();
        dataset
            .new_attr::<i16>()
            .create("keep")
            .unwrap()
            .write_scalar(&4)
            .unwrap();
        drop(dataset);
        drop(file);

        let stale = MetadataDelete {
            name: "quality".into(),
            expected: "2".into(),
        };
        assert!(validate_metadata_delete(&file_path, "/values", &stale)
            .unwrap_err()
            .contains("changed on disk"));
        let deletion = MetadataDelete {
            name: "quality".into(),
            expected: "3".into(),
        };
        apply_metadata_delete(&file_path, "/values", &deletion).unwrap();

        let file = H5File::open(&file_path).unwrap();
        let dataset = file.dataset("values").unwrap();
        assert!(dataset.attr("quality").is_err());
        assert_eq!(
            dataset.attr("keep").unwrap().read_scalar::<i16>().unwrap(),
            4
        );
        drop(dataset);
        drop(file);
        std::fs::remove_file(file_path).unwrap();
    }

    #[test]
    fn netcdf_attribute_delete_works_for_classic_and_netcdf4() {
        fn check(classic: bool) {
            let file_path = path(if classic {
                "netcdf_delete_classic"
            } else {
                "netcdf_delete4"
            });
            let mut file = netcdf::create_with(
                &file_path,
                if classic {
                    netcdf::Options::empty()
                } else {
                    netcdf::Options::NETCDF4
                },
            )
            .unwrap();
            file.add_dimension("sample", 2).unwrap();
            let mut variable = file.add_variable::<f32>("values", &["sample"]).unwrap();
            variable.put_attribute("description", "measured").unwrap();
            variable.put_attribute("keep", 7_i16).unwrap();
            variable.put_attribute("scale_factor", 0.5_f32).unwrap();
            drop(variable);
            drop(file);

            let snapshot = inspect_metadata(&file_path, "/values").unwrap();
            assert_eq!(
                snapshot.format,
                if classic {
                    MetadataFormat::NetcdfClassic
                } else {
                    MetadataFormat::Netcdf4
                }
            );
            let protected = MetadataDelete {
                name: "scale_factor".into(),
                expected: "0.5".into(),
            };
            assert!(validate_metadata_delete(&file_path, "/values", &protected).is_err());
            let deletion = MetadataDelete {
                name: "description".into(),
                expected: "measured".into(),
            };
            apply_metadata_delete(&file_path, "/values", &deletion).unwrap();

            let file = netcdf::open(&file_path).unwrap();
            let variable = file.variable("values").unwrap();
            assert!(variable.attribute_value("description").is_none());
            assert_eq!(
                variable.attribute_value("keep").unwrap().unwrap(),
                NcValue::Short(7)
            );
            drop(file);
            std::fs::remove_file(file_path).unwrap();
        }

        check(true);
        check(false);
    }

    #[test]
    fn hdf5_numeric_arrays_preserve_shape_and_support_creation() {
        let file_path = path("hdf5_array");
        let file = H5File::create(&file_path).unwrap();
        let dataset = file
            .new_dataset::<f32>()
            .shape([2])
            .create("values")
            .unwrap();
        dataset
            .new_attr::<i16>()
            .shape([2, 2])
            .create("limits")
            .unwrap()
            .write_raw(&[1_i16, 2, 3, 4])
            .unwrap();
        dataset
            .new_attr::<VarLenUnicode>()
            .shape([2])
            .create("labels")
            .unwrap()
            .write_raw(&[
                VarLenUnicode::from_str("alpha").unwrap(),
                VarLenUnicode::from_str("beta").unwrap(),
            ])
            .unwrap();
        drop(dataset);
        drop(file);

        let snapshot = inspect_metadata(&file_path, "/values").unwrap();
        let limits = snapshot
            .attributes
            .iter()
            .find(|attribute| attribute.name == "limits")
            .unwrap();
        assert_eq!(limits.shape, vec![2, 2]);
        assert_eq!(limits.value, "[1, 2, 3, 4]");
        assert!(limits.editable);
        let labels = snapshot
            .attributes
            .iter()
            .find(|attribute| attribute.name == "labels")
            .unwrap();
        assert_eq!(labels.shape, vec![2]);
        assert_eq!(labels.value, "[\"alpha\", \"beta\"]");
        assert!(labels.editable);

        let edit = MetadataEdit {
            name: "limits".into(),
            value: "[9, 8, 7, 6]".into(),
            kind: MetadataKind::I16,
            array: true,
            expected: Some(limits.value.clone()),
        };
        apply_metadata_edit(&file_path, "/values", &edit).unwrap();
        let labels_edit = MetadataEdit {
            name: "labels".into(),
            value: "[\"gamma, one\", \"delta\"]".into(),
            kind: MetadataKind::Text,
            array: true,
            expected: Some(labels.value.clone()),
        };
        apply_metadata_edit(&file_path, "/values", &labels_edit).unwrap();
        let file = H5File::open(&file_path).unwrap();
        let limits = file.dataset("values").unwrap().attr("limits").unwrap();
        assert_eq!(limits.shape(), vec![2, 2]);
        assert_eq!(limits.read_raw::<i16>().unwrap(), vec![9, 8, 7, 6]);
        let labels = file.dataset("values").unwrap().attr("labels").unwrap();
        assert_eq!(labels.shape(), vec![2]);
        assert_eq!(
            labels
                .read_raw::<VarLenUnicode>()
                .unwrap()
                .into_iter()
                .map(|value| value.to_string())
                .collect::<Vec<_>>(),
            vec!["gamma, one", "delta"]
        );
        drop(labels);
        drop(limits);
        drop(file);

        let wrong_count = MetadataEdit {
            value: "[1, 2]".into(),
            expected: Some("[9, 8, 7, 6]".into()),
            ..edit
        };
        assert!(validate_metadata_edit(&file_path, "/values", &wrong_count)
            .unwrap_err()
            .contains("Expected 4"));

        let new_array = MetadataEdit {
            name: "new_values".into(),
            value: "[5, 6, 7]".into(),
            kind: MetadataKind::I16,
            array: true,
            expected: None,
        };
        apply_metadata_edit(&file_path, "/values", &new_array).unwrap();
        let new_labels = MetadataEdit {
            name: "new_labels".into(),
            value: "[\"one\", \"two\"]".into(),
            kind: MetadataKind::Text,
            array: true,
            expected: None,
        };
        apply_metadata_edit(&file_path, "/values", &new_labels).unwrap();
        let file = H5File::open(&file_path).unwrap();
        let created = file.dataset("values").unwrap().attr("new_values").unwrap();
        assert_eq!(created.shape(), vec![3]);
        assert_eq!(created.read_raw::<i16>().unwrap(), vec![5, 6, 7]);
        let created_labels = file.dataset("values").unwrap().attr("new_labels").unwrap();
        assert_eq!(created_labels.shape(), vec![2]);
        assert_eq!(
            created_labels
                .read_raw::<VarLenUnicode>()
                .unwrap()
                .into_iter()
                .map(|value| value.to_string())
                .collect::<Vec<_>>(),
            vec!["one", "two"]
        );
        drop(created_labels);
        drop(created);
        drop(file);
        std::fs::remove_file(file_path).unwrap();
    }

    #[test]
    fn netcdf_numeric_arrays_round_trip_and_create_new_attributes() {
        let file_path = path("netcdf_array");
        let mut file = netcdf::create(&file_path).unwrap();
        file.add_dimension("sample", 2).unwrap();
        let mut variable = file.add_variable::<f32>("values", &["sample"]).unwrap();
        variable
            .put_attribute("array_values", vec![1_i16, 2, 3])
            .unwrap();
        variable
            .put_attribute("array_labels", vec!["alpha".to_owned(), "beta".to_owned()])
            .unwrap();
        drop(variable);
        drop(file);

        let snapshot = inspect_metadata(&file_path, "/values").unwrap();
        let array_values = snapshot
            .attributes
            .iter()
            .find(|attribute| attribute.name == "array_values")
            .unwrap();
        assert_eq!(array_values.shape, vec![3]);
        assert_eq!(array_values.value, "[1, 2, 3]");
        assert!(array_values.editable);
        let array_labels = snapshot
            .attributes
            .iter()
            .find(|attribute| attribute.name == "array_labels")
            .unwrap();
        assert_eq!(array_labels.shape, vec![2]);
        assert_eq!(array_labels.value, "[\"alpha\", \"beta\"]");
        assert!(array_labels.editable);

        let edit = MetadataEdit {
            name: "array_values".into(),
            value: "[4, 5, 6]".into(),
            kind: MetadataKind::I16,
            array: true,
            expected: Some(array_values.value.clone()),
        };
        apply_metadata_edit(&file_path, "/values", &edit).unwrap();
        let labels_edit = MetadataEdit {
            name: "array_labels".into(),
            value: "[\"gamma, one\", \"delta\"]".into(),
            kind: MetadataKind::Text,
            array: true,
            expected: Some(array_labels.value.clone()),
        };
        apply_metadata_edit(&file_path, "/values", &labels_edit).unwrap();
        let file = netcdf::open(&file_path).unwrap();
        assert!(matches!(
            file.variable("values")
                .unwrap()
                .attribute_value("array_values")
                .unwrap()
                .unwrap(),
            NcValue::Shorts(values) if values == vec![4, 5, 6]
        ));
        assert_eq!(
            file.variable("values")
                .unwrap()
                .attribute_value("array_labels")
                .unwrap()
                .unwrap(),
            NcValue::Strs(vec!["gamma, one".into(), "delta".into()])
        );
        drop(file);

        let wrong_count = MetadataEdit {
            value: "[1, 2]".into(),
            expected: Some("[4, 5, 6]".into()),
            ..edit
        };
        assert!(validate_metadata_edit(&file_path, "/values", &wrong_count).is_err());

        let new_array = MetadataEdit {
            name: "new_array".into(),
            value: "1.5, 2.5".into(),
            kind: MetadataKind::F32,
            array: true,
            expected: None,
        };
        apply_metadata_edit(&file_path, "/values", &new_array).unwrap();
        let new_labels = MetadataEdit {
            name: "new_labels".into(),
            value: "[\"one\", \"two\"]".into(),
            kind: MetadataKind::Text,
            array: true,
            expected: None,
        };
        apply_metadata_edit(&file_path, "/values", &new_labels).unwrap();
        let file = netcdf::open(&file_path).unwrap();
        assert!(matches!(
            file.variable("values")
                .unwrap()
                .attribute_value("new_array")
                .unwrap()
                .unwrap(),
            NcValue::Floats(values) if values == vec![1.5, 2.5]
        ));
        assert_eq!(
            file.variable("values")
                .unwrap()
                .attribute_value("new_labels")
                .unwrap()
                .unwrap(),
            NcValue::Strs(vec!["one".into(), "two".into()])
        );
        drop(file);
        std::fs::remove_file(file_path).unwrap();
    }

    #[test]
    fn text_arrays_use_quoted_values_and_round_trip_escapes() {
        let values = parsed_values(
            MetadataKind::Text,
            r#"["alpha", "a, b", "quote\"d", "back\\slash", "line\nbreak"]"#,
            true,
            Some(5),
        )
        .unwrap();
        assert_eq!(
            values,
            NcValue::Strs(vec![
                "alpha".into(),
                "a, b".into(),
                "quote\"d".into(),
                "back\\slash".into(),
                "line\nbreak".into(),
            ])
        );
        assert_eq!(
            format_string_array(&[
                "alpha".into(),
                "a, b".into(),
                "quote\"d".into(),
                "back\\slash".into(),
                "line\nbreak".into(),
            ]),
            r#"["alpha", "a, b", "quote\"d", "back\\slash", "line\nbreak"]"#
        );
        assert!(parsed_values(MetadataKind::Text, "[\"alpha\", beta]", true, None).is_err());
        assert!(parsed_values(MetadataKind::Text, "[\"alpha\",]", true, None).is_err());
        assert!(parsed_values(MetadataKind::Text, "[\"alpha\"]", true, Some(2)).is_err());
    }

    #[test]
    fn hdf5_fill_marker_keeps_the_dataset_numeric_type() {
        let file_path = path("hdf5_fill");
        let file = H5File::create(&file_path).unwrap();
        let dataset = file
            .new_dataset::<i16>()
            .shape([4])
            .create("values")
            .unwrap();
        dataset
            .new_attr::<i16>()
            .create("_FillValue")
            .unwrap()
            .write_scalar(&-1)
            .unwrap();
        dataset.write_raw(&[1_i16, -1, 2, -1]).unwrap();
        drop(dataset);
        drop(file);
        let edit = MetadataEdit {
            name: "_FillValue".into(),
            value: "-99".into(),
            kind: MetadataKind::I16,
            array: false,
            expected: Some("-1".into()),
        };
        apply_metadata_edit(&file_path, "/values", &edit).unwrap();
        let file = H5File::open(&file_path).unwrap();
        let dataset = file.dataset("values").unwrap();
        assert_eq!(
            dataset
                .attr("_FillValue")
                .unwrap()
                .read_scalar::<i16>()
                .unwrap(),
            -99
        );
        assert_eq!(dataset.read_raw::<i16>().unwrap(), vec![1, -99, 2, -99]);
        drop(dataset);
        drop(file);
        std::fs::remove_file(file_path).unwrap();
    }

    #[test]
    fn hdf5_missing_markers_rewrite_as_one_mapping() {
        let file_path = path("hdf5_missing");
        let file = H5File::create(&file_path).unwrap();
        let dataset = file
            .new_dataset::<f64>()
            .shape([4])
            .create("values")
            .unwrap();
        dataset
            .new_attr::<f64>()
            .shape([2])
            .create("missing_value")
            .unwrap()
            .write_raw(&[-8888.0, -7777.0])
            .unwrap();
        dataset
            .write_raw(&[1.0_f64, -8888.0, -7777.0, 3.0])
            .unwrap();
        drop(dataset);
        drop(file);

        let snapshot = inspect_metadata(&file_path, "/values").unwrap();
        let missing = snapshot
            .attributes
            .iter()
            .find(|attribute| attribute.name == "missing_value")
            .unwrap();
        assert_eq!(missing.value, "[-8888, -7777]");
        assert_eq!(missing.shape, vec![2]);
        assert!(missing.editable);
        let edit = MetadataEdit {
            name: "missing_value".into(),
            value: "[-7777, -8888]".into(),
            kind: MetadataKind::F64,
            array: true,
            expected: Some(missing.value.clone()),
        };
        apply_metadata_edit(&file_path, "/values", &edit).unwrap();

        let file = H5File::open(&file_path).unwrap();
        let dataset = file.dataset("values").unwrap();
        assert_eq!(
            dataset
                .attr("missing_value")
                .unwrap()
                .read_raw::<f64>()
                .unwrap(),
            vec![-7777.0, -8888.0]
        );
        assert_eq!(
            dataset.read_raw::<f64>().unwrap(),
            vec![1.0, -7777.0, -8888.0, 3.0]
        );
        drop(dataset);
        drop(file);
        std::fs::remove_file(file_path).unwrap();
    }

    #[test]
    fn netcdf_classic_missing_marker_rewrites_stored_values() {
        let file_path = path("missing_classic");
        let mut file = netcdf::create_with(&file_path, netcdf::Options::empty()).unwrap();
        file.add_dimension("sample", 4).unwrap();
        let mut variable = file.add_variable::<i16>("values", &["sample"]).unwrap();
        variable.put_attribute("missing_value", -1_i16).unwrap();
        drop(variable);
        file.enddef().unwrap();
        file.variable_mut("values")
            .unwrap()
            .put_values(&[1_i16, -1, 2, -1], ..)
            .unwrap();
        drop(file);

        let edit = MetadataEdit {
            name: "missing_value".into(),
            value: "-99".into(),
            kind: MetadataKind::I16,
            array: false,
            expected: Some("-1".into()),
        };
        apply_metadata_edit(&file_path, "/values", &edit).unwrap();

        let file = netcdf::open(&file_path).unwrap();
        let variable = file.variable("values").unwrap();
        assert!(matches!(
            variable.attribute_value("missing_value").unwrap().unwrap(),
            NcValue::Short(-99)
        ));
        assert_eq!(
            variable.get_values::<i16, _>(..).unwrap(),
            vec![1, -99, 2, -99]
        );
        drop(file);
        std::fs::remove_file(file_path).unwrap();
    }

    #[test]
    fn netcdf_coordinates_accept_compatible_variables_and_reject_missing_ones() {
        let file_path = path("netcdf4");
        let mut file = netcdf::create(&file_path).unwrap();
        file.add_dimension("row", 2).unwrap();
        file.add_dimension("column", 3).unwrap();
        file.add_variable::<f32>("lat", &["row"]).unwrap();
        file.add_variable::<f32>("lon", &["column"]).unwrap();
        file.add_variable::<f32>("longitude_wrong", &["row"])
            .unwrap();
        file.add_variable::<f32>("values", &["row", "column"])
            .unwrap();
        drop(file);
        let snapshot = inspect_metadata(&file_path, "/values").unwrap();
        assert_eq!(snapshot.format, MetadataFormat::Netcdf4);
        let dimensions = snapshot
            .attributes
            .iter()
            .find(|attribute| attribute.name == "DIMENSION_LIST")
            .unwrap();
        assert_eq!(dimensions.value, "[/row, /column]");
        assert!(!dimensions.editable);
        assert!(dimensions.read_only_reason.is_some());
        assert!(validate_metadata_edit(
            &file_path,
            "/values",
            &MetadataEdit {
                name: "DIMENSION_LIST".into(),
                value: "[/column, /row]".into(),
                kind: dimensions.kind,
                array: false,
                expected: Some(dimensions.value.clone()),
            }
        )
        .is_err());
        assert_eq!(snapshot.latitude_candidates, vec!["/lat"]);
        assert!(snapshot.longitude_candidates.contains(&"/lon".into()));
        let edit = MetadataEdit {
            name: "coordinates".into(),
            value: "lat lon".into(),
            kind: MetadataKind::Text,
            array: false,
            expected: None,
        };
        apply_metadata_edit(&file_path, "/values", &edit).unwrap();
        let actual = netcdf::open(&file_path)
            .unwrap()
            .variable("values")
            .unwrap()
            .attribute_value("coordinates")
            .unwrap()
            .unwrap();
        assert!(matches!(actual, NcValue::Str(value) if value == "lat lon"));
        let invalid = MetadataEdit {
            name: "coordinates".into(),
            value: "bad lon".into(),
            kind: MetadataKind::Text,
            array: false,
            expected: Some("lat lon".into()),
        };
        assert!(validate_metadata_edit(&file_path, "/values", &invalid).is_err());
        let wrong_axis = MetadataEdit {
            name: "coordinates".into(),
            value: "lat longitude_wrong".into(),
            kind: MetadataKind::Text,
            array: false,
            expected: Some("lat lon".into()),
        };
        assert!(validate_metadata_edit(&file_path, "/values", &wrong_axis).is_err());
        std::fs::remove_file(file_path).unwrap();
    }

    #[test]
    fn netcdf_reference_attributes_validate_targets_and_axis_codes() {
        let file_path = path("netcdf_references");
        let mut file = netcdf::create(&file_path).unwrap();
        file.add_dimension("row", 2).unwrap();
        file.add_dimension("column", 3).unwrap();
        file.add_dimension("nv", 2).unwrap();
        let mut latitude = file.add_variable::<f32>("lat", &["row"]).unwrap();
        latitude.put_values(&[50.0_f32, 51.0], ..).unwrap();
        drop(latitude);
        let mut bounds = file
            .add_variable::<f32>("lat_bnds", &["row", "nv"])
            .unwrap();
        bounds
            .put_values(&[49.0_f32, 49.5, 50.5, 51.5], ..)
            .unwrap();
        drop(bounds);
        let mut crs = file.add_variable::<i32>("crs", &[]).unwrap();
        crs.put_attribute("grid_mapping_name", "latitude_longitude")
            .unwrap();
        drop(crs);
        file.add_variable::<f32>("values", &["row", "column"])
            .unwrap();
        drop(file);

        let axis = MetadataEdit {
            name: "axis".into(),
            value: "Y".into(),
            kind: MetadataKind::Text,
            array: false,
            expected: None,
        };
        validate_metadata_edit(&file_path, "/lat", &axis).unwrap();
        assert!(validate_metadata_edit(
            &file_path,
            "/lat",
            &MetadataEdit {
                value: "Q".into(),
                ..axis
            }
        )
        .is_err());

        let bounds_edit = MetadataEdit {
            name: "bounds".into(),
            value: "lat_bnds".into(),
            kind: MetadataKind::Text,
            array: false,
            expected: None,
        };
        validate_metadata_edit(&file_path, "/lat", &bounds_edit).unwrap();
        assert!(validate_metadata_edit(
            &file_path,
            "/lat",
            &MetadataEdit {
                value: "missing_bounds".into(),
                ..bounds_edit
            }
        )
        .is_err());

        let grid_mapping = MetadataEdit {
            name: "grid_mapping".into(),
            value: "crs".into(),
            kind: MetadataKind::Text,
            array: false,
            expected: None,
        };
        validate_metadata_edit(&file_path, "/values", &grid_mapping).unwrap();
        assert!(validate_metadata_edit(
            &file_path,
            "/values",
            &MetadataEdit {
                value: "lat".into(),
                ..grid_mapping
            }
        )
        .is_err());
        std::fs::remove_file(file_path).unwrap();
    }

    #[test]
    fn classic_netcdf_ordinary_attribute_uses_netcdf_api() {
        let file_path = path("classic");
        let mut file = netcdf::create_with(&file_path, netcdf::Options::empty()).unwrap();
        file.add_dimension("sample", 2).unwrap();
        file.add_variable::<f32>("values", &["sample"]).unwrap();
        drop(file);
        let snapshot = inspect_metadata(&file_path, "/values").unwrap();
        assert_eq!(snapshot.format, MetadataFormat::NetcdfClassic);
        let edit = MetadataEdit {
            name: "description".into(),
            value: "measured".into(),
            kind: MetadataKind::Text,
            array: false,
            expected: None,
        };
        apply_metadata_edit(&file_path, "/values", &edit).unwrap();
        let actual = netcdf::open(&file_path)
            .unwrap()
            .variable("values")
            .unwrap()
            .attribute_value("description")
            .unwrap()
            .unwrap();
        assert!(matches!(actual, NcValue::Str(value) if value == "measured"));
        std::fs::remove_file(file_path).unwrap();
    }

    #[test]
    fn netcdf_fill_marker_rewrites_stored_values() {
        fn check(classic: bool) {
            let file_path = path(if classic {
                "fill_classic"
            } else {
                "fill_netcdf4"
            });
            let mut file = if classic {
                netcdf::create_with(&file_path, netcdf::Options::empty()).unwrap()
            } else {
                netcdf::create(&file_path).unwrap()
            };
            file.add_dimension("sample", 4).unwrap();
            let mut variable = file.add_variable::<i16>("values", &["sample"]).unwrap();
            variable.put_attribute("_FillValue", -1_i16).unwrap();
            drop(variable);
            if classic {
                file.enddef().unwrap();
            }
            file.variable_mut("values")
                .unwrap()
                .put_values(&[1_i16, -1, 2, -1], ..)
                .unwrap();
            drop(file);

            let edit = MetadataEdit {
                name: "_FillValue".into(),
                value: "-99".into(),
                kind: MetadataKind::I16,
                array: false,
                expected: Some("-1".into()),
            };
            apply_metadata_edit(&file_path, "/values", &edit).unwrap();

            let file = netcdf::open(&file_path).unwrap();
            let variable = file.variable("values").unwrap();
            let fill = variable.attribute_value("_FillValue").unwrap().unwrap();
            assert!(matches!(fill, NcValue::Short(-99)));
            assert_eq!(
                variable.get_values::<i16, _>(..).unwrap(),
                vec![1, -99, 2, -99]
            );
            drop(file);
            std::fs::remove_file(file_path).unwrap();
        }

        check(false);
        check(true);
    }

    #[test]
    fn netcdf_fill_marker_requires_the_exact_dataset_type() {
        let file_path = path("fill_type");
        let mut file = netcdf::create(&file_path).unwrap();
        file.add_dimension("sample", 2).unwrap();
        let mut variable = file.add_variable::<i16>("values", &["sample"]).unwrap();
        variable.put_attribute("_FillValue", -1_i16).unwrap();
        drop(variable);
        drop(file);
        let wrong = MetadataEdit {
            name: "_FillValue".into(),
            value: "-9".into(),
            kind: MetadataKind::F64,
            array: false,
            expected: Some("-1".into()),
        };
        assert!(validate_metadata_edit(&file_path, "/values", &wrong).is_err());
        std::fs::remove_file(file_path).unwrap();
    }
}
