//! Bounded, on-demand dataset value comparison.

use hdf5_metno::{
    types::{FloatSize, IntSize, TypeDescriptor, VarLenAscii, VarLenUnicode},
    Dataset as H5Dataset, File as H5File, H5Type, Hyperslab, SliceOrIndex,
};
use ndarray::IxDyn;
use netcdf_reader::{NcFile, NcReadable, NcSliceInfo, NcSliceInfoElem, NcType};
use std::path::Path;
use twox_hash::XxHash3_128;

use crate::display_path;

const DEFAULT_CHUNK_ELEMENTS: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatasetContentComparison {
    pub same: bool,
    pub compared_elements: u64,
    /// Digest of the ordered tile hashes when the complete datasets compare equal.
    pub equal_digest: Option<u128>,
}

/// Compare two dataset payloads without loading either dataset in full.
///
/// The datasets are traversed in row-major tiles of bounded element count. Each
/// tile is hashed as native-endian typed values so files with different stored
/// byte order compare equal when their values match.
pub fn compare_dataset_contents(
    left_path: &Path,
    left_object: &str,
    right_path: &Path,
    right_object: &str,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<DatasetContentComparison, String> {
    compare_dataset_contents_with_chunk_elements(
        left_path,
        left_object,
        right_path,
        right_object,
        DEFAULT_CHUNK_ELEMENTS,
        cancelled,
    )
}

fn compare_dataset_contents_with_chunk_elements(
    left_path: &Path,
    left_object: &str,
    right_path: &Path,
    right_object: &str,
    chunk_elements: usize,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<DatasetContentComparison, String> {
    let left_hdf5 = H5File::open(left_path).ok();
    let right_hdf5 = H5File::open(right_path).ok();
    match (left_hdf5, right_hdf5) {
        (Some(left), Some(right)) => compare_hdf5_datasets(
            &left,
            left_object,
            &right,
            right_object,
            chunk_elements,
            cancelled,
        ),
        (None, None) => compare_classic_netcdf_datasets(
            left_path,
            left_object,
            right_path,
            right_object,
            chunk_elements,
            cancelled,
        ),
        _ => Err("Dataset value comparison requires matching file formats.".into()),
    }
}

fn compare_hdf5_datasets(
    left_file: &H5File,
    left_object: &str,
    right_file: &H5File,
    right_object: &str,
    chunk_elements: usize,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<DatasetContentComparison, String> {
    let left = left_file
        .dataset(left_object)
        .map_err(|error| format!("A: {error}"))?;
    let right = right_file
        .dataset(right_object)
        .map_err(|error| format!("B: {error}"))?;
    let shape = left.shape();
    if shape != right.shape() {
        return Err("The datasets have different shapes; compare their metadata first.".into());
    }
    let left_descriptor = left
        .dtype()
        .and_then(|datatype| datatype.to_descriptor())
        .map_err(|error| format!("A: {error}"))?;
    let right_descriptor = right
        .dtype()
        .and_then(|datatype| datatype.to_descriptor())
        .map_err(|error| format!("B: {error}"))?;
    if left_descriptor != right_descriptor {
        return Err("The datasets have different datatypes; compare their metadata first.".into());
    }
    let kind = Hdf5HashKind::new(&left_descriptor)?;
    let (same, compared_elements, equal_digest) =
        compare_tiles(&shape, chunk_elements, cancelled, |offset, count| {
            let left_hash = hash_hdf5_chunk(kind, &left, offset, count)?;
            let right_hash = hash_hdf5_chunk(kind, &right, offset, count)?;
            Ok((left_hash == right_hash, left_hash))
        })?;
    Ok(DatasetContentComparison {
        same,
        compared_elements,
        equal_digest,
    })
}

fn compare_classic_netcdf_datasets(
    left_path: &Path,
    left_object: &str,
    right_path: &Path,
    right_object: &str,
    chunk_elements: usize,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<DatasetContentComparison, String> {
    let left_file = NcFile::open(left_path)
        .map_err(|error| format!("Could not open {}: {error}", display_path(left_path)))?;
    let right_file = NcFile::open(right_path)
        .map_err(|error| format!("Could not open {}: {error}", display_path(right_path)))?;
    let left_name = left_object.trim_start_matches('/');
    let right_name = right_object.trim_start_matches('/');
    let left = left_file
        .variable(left_name)
        .map_err(|error| format!("A: {error}"))?;
    let right = right_file
        .variable(right_name)
        .map_err(|error| format!("B: {error}"))?;
    let left_shape = left
        .shape()
        .iter()
        .map(|&length| length as usize)
        .collect::<Vec<_>>();
    let right_shape = right
        .shape()
        .iter()
        .map(|&length| length as usize)
        .collect::<Vec<_>>();
    if left_shape != right_shape {
        return Err("The variables have different shapes; compare their metadata first.".into());
    }
    if left.dtype() != right.dtype() {
        return Err("The variables have different datatypes; compare their metadata first.".into());
    }
    let kind = NetcdfHashKind::new(left.dtype())?;
    let (same, compared_elements, equal_digest) =
        compare_tiles(&left_shape, chunk_elements, cancelled, |offset, count| {
            let left_hash = hash_netcdf_chunk(kind, &left_file, left_name, offset, count)?;
            let right_hash = hash_netcdf_chunk(kind, &right_file, right_name, offset, count)?;
            Ok((left_hash == right_hash, left_hash))
        })?;
    Ok(DatasetContentComparison {
        same,
        compared_elements,
        equal_digest,
    })
}

fn compare_tiles(
    shape: &[usize],
    chunk_elements: usize,
    cancelled: &(dyn Fn() -> bool + Sync),
    mut compare_chunk: impl FnMut(&[usize], &[usize]) -> Result<(bool, u128), String>,
) -> Result<(bool, u64, Option<u128>), String> {
    let total_elements = shape.iter().try_fold(1_u64, |total, &length| {
        total
            .checked_mul(length as u64)
            .ok_or_else(|| "Dataset element count overflow".to_owned())
    })?;
    if total_elements == 0 {
        return Ok((true, 0, Some(XxHash3_128::new().finish_128())));
    }
    let mut same = true;
    let mut compared_elements = 0_u64;
    let mut digest = XxHash3_128::new();
    visit_tiles(shape, chunk_elements, |offset, count| {
        if cancelled() {
            return Err("Dataset value comparison cancelled".into());
        }
        let (equal, chunk_hash) = compare_chunk(offset, count)?;
        compared_elements = compared_elements.saturating_add(tile_elements(count));
        if !equal {
            same = false;
            return Ok(false);
        }
        digest.write(&chunk_hash.to_ne_bytes());
        Ok(true)
    })?;
    Ok((same, compared_elements, same.then(|| digest.finish_128())))
}

fn tile_elements(count: &[usize]) -> u64 {
    count
        .iter()
        .fold(1_u64, |total, &length| total.saturating_mul(length as u64))
}

fn visit_tiles(
    shape: &[usize],
    max_elements: usize,
    mut visit: impl FnMut(&[usize], &[usize]) -> Result<bool, String>,
) -> Result<(), String> {
    if shape.is_empty() {
        visit(&[], &[])?;
        return Ok(());
    }
    let mut capacity = max_elements.max(1);
    let mut tile = vec![1; shape.len()];
    for axis in (0..shape.len()).rev() {
        tile[axis] = shape[axis].min(capacity.max(1));
        capacity = (capacity / tile[axis].max(1)).max(1);
    }
    let mut offset = vec![0; shape.len()];
    loop {
        let count = offset
            .iter()
            .enumerate()
            .map(|(axis, &start)| tile[axis].min(shape[axis] - start))
            .collect::<Vec<_>>();
        if !visit(&offset, &count)? {
            return Ok(());
        }
        let mut axis = shape.len();
        loop {
            if axis == 0 {
                return Ok(());
            }
            axis -= 1;
            offset[axis] += tile[axis];
            if offset[axis] < shape[axis] {
                break;
            }
            offset[axis] = 0;
        }
    }
}

#[derive(Clone, Copy)]
enum Hdf5HashKind {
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
    Bool,
    Ascii,
    Unicode,
}

impl Hdf5HashKind {
    fn new(descriptor: &TypeDescriptor) -> Result<Self, String> {
        Ok(match descriptor {
            TypeDescriptor::Integer(IntSize::U1) => Self::I8,
            TypeDescriptor::Unsigned(IntSize::U1) => Self::U8,
            TypeDescriptor::Integer(IntSize::U2) => Self::I16,
            TypeDescriptor::Unsigned(IntSize::U2) => Self::U16,
            TypeDescriptor::Integer(IntSize::U4) => Self::I32,
            TypeDescriptor::Unsigned(IntSize::U4) => Self::U32,
            TypeDescriptor::Integer(IntSize::U8) => Self::I64,
            TypeDescriptor::Unsigned(IntSize::U8) => Self::U64,
            TypeDescriptor::Float(FloatSize::U4) => Self::F32,
            TypeDescriptor::Float(FloatSize::U8) => Self::F64,
            TypeDescriptor::Boolean => Self::Bool,
            TypeDescriptor::FixedAscii(_) | TypeDescriptor::VarLenAscii => Self::Ascii,
            TypeDescriptor::FixedUnicode(_) | TypeDescriptor::VarLenUnicode => Self::Unicode,
            other => {
                return Err(format!(
                    "Dataset value comparison does not support the {other} datatype."
                ))
            }
        })
    }
}

#[derive(Clone, Copy)]
enum NetcdfHashKind {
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
}

impl NetcdfHashKind {
    fn new(datatype: &NcType) -> Result<Self, String> {
        Ok(match datatype {
            NcType::Byte | NcType::Char => Self::I8,
            NcType::UByte => Self::U8,
            NcType::Short => Self::I16,
            NcType::UShort => Self::U16,
            NcType::Int => Self::I32,
            NcType::UInt => Self::U32,
            NcType::Int64 => Self::I64,
            NcType::UInt64 => Self::U64,
            NcType::Float => Self::F32,
            NcType::Double => Self::F64,
            other => {
                return Err(format!(
                    "Dataset value comparison does not support the {other:?} NetCDF datatype."
                ))
            }
        })
    }
}

fn hash_hdf5_chunk(
    kind: Hdf5HashKind,
    dataset: &H5Dataset,
    offset: &[usize],
    count: &[usize],
) -> Result<u128, String> {
    match kind {
        Hdf5HashKind::I8 => hash_hdf5_values::<i8>(dataset, offset, count),
        Hdf5HashKind::U8 => hash_hdf5_values::<u8>(dataset, offset, count),
        Hdf5HashKind::I16 => hash_hdf5_values::<i16>(dataset, offset, count),
        Hdf5HashKind::U16 => hash_hdf5_values::<u16>(dataset, offset, count),
        Hdf5HashKind::I32 => hash_hdf5_values::<i32>(dataset, offset, count),
        Hdf5HashKind::U32 => hash_hdf5_values::<u32>(dataset, offset, count),
        Hdf5HashKind::I64 => hash_hdf5_values::<i64>(dataset, offset, count),
        Hdf5HashKind::U64 => hash_hdf5_values::<u64>(dataset, offset, count),
        Hdf5HashKind::F32 => hash_hdf5_values::<f32>(dataset, offset, count),
        Hdf5HashKind::F64 => hash_hdf5_values::<f64>(dataset, offset, count),
        Hdf5HashKind::Bool => hash_hdf5_values::<bool>(dataset, offset, count),
        Hdf5HashKind::Ascii => hash_hdf5_values::<VarLenAscii>(dataset, offset, count),
        Hdf5HashKind::Unicode => hash_hdf5_values::<VarLenUnicode>(dataset, offset, count),
    }
}

fn hash_hdf5_values<T: H5Type + HashElement>(
    dataset: &H5Dataset,
    offset: &[usize],
    count: &[usize],
) -> Result<u128, String> {
    let values = if offset.is_empty() {
        dataset.read_raw::<T>().map_err(|error| error.to_string())?
    } else {
        let selection = Hyperslab::from(
            offset
                .iter()
                .zip(count)
                .map(|(&start, &length)| SliceOrIndex::from(start..start + length))
                .collect::<Vec<_>>(),
        );
        dataset
            .read_slice::<T, _, IxDyn>(selection)
            .map_err(|error| error.to_string())?
            .into_raw_vec_and_offset()
            .0
    };
    Ok(hash_elements(&values))
}

fn hash_netcdf_chunk(
    kind: NetcdfHashKind,
    file: &NcFile,
    name: &str,
    offset: &[usize],
    count: &[usize],
) -> Result<u128, String> {
    match kind {
        NetcdfHashKind::I8 => hash_netcdf_values::<i8>(file, name, offset, count),
        NetcdfHashKind::U8 => hash_netcdf_values::<u8>(file, name, offset, count),
        NetcdfHashKind::I16 => hash_netcdf_values::<i16>(file, name, offset, count),
        NetcdfHashKind::U16 => hash_netcdf_values::<u16>(file, name, offset, count),
        NetcdfHashKind::I32 => hash_netcdf_values::<i32>(file, name, offset, count),
        NetcdfHashKind::U32 => hash_netcdf_values::<u32>(file, name, offset, count),
        NetcdfHashKind::I64 => hash_netcdf_values::<i64>(file, name, offset, count),
        NetcdfHashKind::U64 => hash_netcdf_values::<u64>(file, name, offset, count),
        NetcdfHashKind::F32 => hash_netcdf_values::<f32>(file, name, offset, count),
        NetcdfHashKind::F64 => hash_netcdf_values::<f64>(file, name, offset, count),
    }
}

fn hash_netcdf_values<T: NcReadable + HashElement>(
    file: &NcFile,
    name: &str,
    offset: &[usize],
    count: &[usize],
) -> Result<u128, String> {
    let values = if offset.is_empty() {
        file.read_variable::<T>(name)
            .map_err(|error| error.to_string())?
    } else {
        let selection = NcSliceInfo {
            selections: offset
                .iter()
                .zip(count)
                .map(|(&start, &length)| NcSliceInfoElem::Slice {
                    start: start as u64,
                    end: (start + length) as u64,
                    step: 1,
                })
                .collect(),
        };
        file.read_variable_slice::<T>(name, &selection)
            .map_err(|error| error.to_string())?
    };
    Ok(hash_elements(&values.into_raw_vec_and_offset().0))
}

fn hash_elements<T: HashElement>(values: &[T]) -> u128 {
    let mut hasher = XxHash3_128::new();
    for value in values {
        value.hash_element(&mut hasher);
    }
    hasher.finish_128()
}

trait HashElement {
    fn hash_element(&self, hasher: &mut XxHash3_128);
}

macro_rules! hash_numeric {
    ($($ty:ty),* $(,)?) => {
        $(
            impl HashElement for $ty {
                fn hash_element(&self, hasher: &mut XxHash3_128) {
                    hasher.write(&self.to_ne_bytes());
                }
            }
        )*
    };
}

hash_numeric!(i8, u8, i16, u16, i32, u32, i64, u64, f32, f64);

impl HashElement for bool {
    fn hash_element(&self, hasher: &mut XxHash3_128) {
        hasher.write(&[*self as u8]);
    }
}

impl HashElement for VarLenAscii {
    fn hash_element(&self, hasher: &mut XxHash3_128) {
        hash_string(self.as_str(), hasher);
    }
}

impl HashElement for VarLenUnicode {
    fn hash_element(&self, hasher: &mut XxHash3_128) {
        hash_string(self.as_str(), hasher);
    }
}

fn hash_string(value: &str, hasher: &mut XxHash3_128) {
    hasher.write(&(value.len() as u64).to_ne_bytes());
    hasher.write(value.as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "h5jive_content_{}_{}_{}.h5",
            name,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn hdf5_comparison_detects_equal_and_changed_values_in_chunks() {
        let left_path = path("hdf5_left");
        let right_path = path("hdf5_right");
        let values = (0..10_000).map(|value| value as f64).collect::<Vec<_>>();
        for (file_path, values) in [(&left_path, &values), (&right_path, &values)] {
            let file = H5File::create(file_path).unwrap();
            file.new_dataset_builder()
                .with_data(values)
                .create("values")
                .unwrap();
        }
        let result = compare_dataset_contents_with_chunk_elements(
            &left_path,
            "/values",
            &right_path,
            "/values",
            1024,
            &|| false,
        )
        .unwrap();
        assert!(result.same);
        assert_eq!(result.compared_elements, values.len() as u64);
        assert!(result.equal_digest.is_some());

        let mut changed = values.clone();
        changed[9000] = -1.0;
        let file = H5File::create(&right_path).unwrap();
        file.new_dataset_builder()
            .with_data(&changed)
            .create("values")
            .unwrap();
        drop(file);
        let result = compare_dataset_contents_with_chunk_elements(
            &left_path,
            "/values",
            &right_path,
            "/values",
            1024,
            &|| false,
        )
        .unwrap();
        assert!(!result.same);
        assert!(result.compared_elements <= changed.len() as u64);
        assert!(result.equal_digest.is_none());

        std::fs::remove_file(left_path).unwrap();
        std::fs::remove_file(right_path).unwrap();
    }

    #[test]
    fn classic_netcdf_comparison_detects_value_changes() {
        let left_path = path("netcdf_left").with_extension("nc");
        let right_path = path("netcdf_right").with_extension("nc");
        for (file_path, values) in [
            (&left_path, vec![1.0_f32, 2.0, 3.0]),
            (&right_path, vec![1.0_f32, 2.0, 9.0]),
        ] {
            let mut file = netcdf::create(file_path).unwrap();
            file.add_dimension("sample", 3).unwrap();
            let mut variable = file.add_variable::<f32>("values", &["sample"]).unwrap();
            variable.put_values(&values, ..).unwrap();
        }
        let result =
            compare_dataset_contents(&left_path, "/values", &right_path, "/values", &|| false)
                .unwrap();
        assert!(!result.same);
        assert_eq!(result.compared_elements, 3);
        assert!(result.equal_digest.is_none());

        std::fs::remove_file(left_path).unwrap();
        std::fs::remove_file(right_path).unwrap();
    }

    #[test]
    fn cancellation_stops_before_reading() {
        let left_path = path("cancel_left");
        let right_path = path("cancel_right");
        for file_path in [&left_path, &right_path] {
            let file = H5File::create(file_path).unwrap();
            file.new_dataset_builder()
                .with_data(&[1.0_f64, 2.0])
                .create("values")
                .unwrap();
        }
        let result =
            compare_dataset_contents(&left_path, "/values", &right_path, "/values", &|| true);
        assert!(result.unwrap_err().contains("cancelled"));
        std::fs::remove_file(left_path).unwrap();
        std::fs::remove_file(right_path).unwrap();
    }
}
