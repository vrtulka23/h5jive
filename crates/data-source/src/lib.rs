//! HDF5/NetCDF access and bounded NetCDF export for H5Jive.
use hdf5_metno::{
    dataset::Layout as H5Layout,
    filters::Filter as H5Filter,
    types::{
        FixedAscii, FixedUnicode, FloatSize, IntSize, TypeDescriptor, VarLenArray, VarLenAscii,
        VarLenUnicode,
    },
    Attribute as H5Attribute, Dataset as H5Dataset, File as H5File, Group, Hyperslab, LocationType,
    ObjectReference1, ReferencedObject, SliceOrIndex,
};
use ndarray::{ArrayD, IxDyn};
use netcdf_reader::{
    NcAttrValue, NcAttribute, NcFile, NcFormat, NcSliceInfo, NcSliceInfoElem, NcType,
};
use std::{
    cell::RefCell,
    error::Error,
    fmt,
    path::{Component, Path, PathBuf},
};
pub mod cf;
mod dataset_content;
mod dataset_operations;
mod dipl_data_pattern;
mod enmap;
mod file_operations;
mod find_replace;
mod formats;
mod geolocation;
mod metadata;
mod model;
mod numeric;
use numeric::NumericMetadata;
mod statistics;
mod subset;
pub use dataset_content::{compare_dataset_contents, DatasetContentComparison};
pub use dataset_operations::{
    execute_dataset_operation, AxisRange, DatasetOperation, DatasetOperationRequest,
    DatasetOutputTarget,
};
pub use dipl_data_pattern::{
    extract_dipl_data_pattern, DataPatternAttribute, DataPatternDataset, DataPatternDimension,
    DataPatternFlags, DataPatternFormat, DataPatternGroup, DataPatternGroupNode,
    DataPatternOptions, DataPatternType, DataPatternValue, DiplDataPattern,
};
use enmap::EnmapArchive;
pub use file_operations::{
    copy_hdf5_object, copy_missing_objects, copy_plan, dataset_path_parts, replace_hdf5_object,
    same_file, CopyItem, CopyOutcome, Hdf5ObjectKind, StagedOutput, WritableFile,
};
pub use find_replace::{
    NumericMatch, NumericReplaceOutcome, NumericSearchMatch, NumericSearchSummary,
};
use formats::*;
pub use geolocation::{
    geographic_coordinate_role, select_geographic_axes, CoordinateCandidate, CoordinateRole,
    GeographicAxes, Geolocation, GeolocationRule, ScanDirection, ScanDirectionClass,
    ScanDirectionRule, ScanFilter,
};
pub use metadata::{
    apply_metadata_delete, apply_metadata_edit, attribute_copy_restriction,
    copy_metadata_attribute, inspect_metadata, inspect_metadata_batch, validate_metadata_delete,
    validate_metadata_edit, FixedString, MetadataAttribute, MetadataDelete, MetadataEdit,
    MetadataFormat, MetadataKind, MetadataSnapshot,
};
pub use model::*;
pub use statistics::{DatasetAnalysis, DatasetDistribution, DatasetStatistics};
pub use subset::{
    export_subset, export_subset_with_limits, export_subset_with_options, inspect_subset_product,
    inspect_subset_product_with_rules, preview_subset_coverage,
    preview_subset_coverage_with_filter, CoveragePreview, MosaicChannelRange, MosaicLimits,
    MosaicMethod, MosaicSampling, SubsetBounds, SubsetMode, SubsetRequest, SubsetVariable,
};

#[derive(Debug)]
pub struct DataError(pub String);
impl fmt::Display for DataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl Error for DataError {}
type Result<T> = std::result::Result<T, DataError>;
fn error(value: impl fmt::Display) -> DataError {
    DataError(value.to_string())
}

/// Resolve a filesystem path without Windows verbatim prefixes.
///
/// If the path cannot be resolved, normalize it lexically so displayed paths
/// are still absolute and do not contain parent-directory segments.
pub fn canonical_path(path: &Path) -> PathBuf {
    let resolved = dunce::canonicalize(path).unwrap_or_else(|_| {
        let absolute = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()
                .map(|directory| directory.join(path))
                .unwrap_or_else(|_| path.to_path_buf())
        };
        lexical_path(&absolute)
    });
    dunce::simplified(&resolved).to_path_buf()
}

/// Format a filesystem path for user-visible messages.
pub fn display_path(path: &Path) -> String {
    canonical_path(path).display().to_string()
}

fn lexical_path(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(_) | Component::RootDir | Component::Normal(_) => {
                normalized.push(component.as_os_str());
            }
            Component::CurDir => {}
            Component::ParentDir => {
                if normalized
                    .components()
                    .next_back()
                    .is_some_and(|last| matches!(last, Component::Normal(_)))
                {
                    normalized.pop();
                }
            }
        }
    }
    normalized
}

enum Backend {
    Hdf5(H5File),
    ClassicNetcdf(NcFile),
    Enmap(EnmapArchive),
    Unavailable,
}

fn file_format_from_netcdf(format: NcFormat) -> FileFormat {
    match format {
        NcFormat::Nc4 => FileFormat::Netcdf4,
        NcFormat::Nc4Classic => FileFormat::Netcdf4Classic,
        NcFormat::Classic => FileFormat::NetcdfClassic,
        NcFormat::Offset64 => FileFormat::Netcdf64BitOffset,
        NcFormat::Cdf5 => FileFormat::Cdf5,
    }
}

pub struct File {
    inner: Backend,
    region_datasets: RefCell<Vec<(String, H5Dataset)>>,
    netcdf_metadata: Option<NcFile>,
    pub format: FileFormat,
    pub name: String,
    pub tree: Entry,
}
#[derive(Debug, Clone, Copy)]
pub struct OpenOptions {
    pub max_depth: usize,
    pub max_objects: usize,
}
impl Default for OpenOptions {
    fn default() -> Self {
        Self {
            max_depth: 24,
            max_objects: 10_000,
        }
    }
}
impl File {
    /// Read one editable cell as text, regardless of whether it is numeric or textual.
    pub fn cell_text(&self, path: &str, coordinates: &[usize]) -> Result<String> {
        let Backend::Hdf5(file) = &self.inner else {
            return Err(error("Editing requires an HDF5 or NetCDF-4 file"));
        };
        let dataset = self.region_h5_dataset(file, path)?;
        read_h5_cell_text(&dataset, coordinates)
    }

    /// Validate and normalize a replacement cell value for the dataset's type.
    pub fn validate_cell_edit(&self, path: &str, value: &str) -> Result<String> {
        let Backend::Hdf5(file) = &self.inner else {
            return Err(error("Editing requires an HDF5 or NetCDF-4 file"));
        };
        let dataset = self.region_h5_dataset(file, path)?;
        let descriptor = dataset
            .dtype()
            .map_err(error)?
            .to_descriptor()
            .map_err(error)?;
        normalize_h5_cell_value(&dataset, &descriptor, value)
    }

    pub fn release_for_edit(&mut self) -> Result<()> {
        if !matches!(self.inner, Backend::Hdf5(_)) {
            return Err(error("Editing requires an HDF5 or NetCDF-4 file"));
        }
        self.release_for_metadata_edit()
    }

    pub fn release_for_metadata_edit(&mut self) -> Result<()> {
        if matches!(self.inner, Backend::Unavailable) {
            return Err(error("File is already being updated"));
        }
        self.region_datasets.borrow_mut().clear();
        self.netcdf_metadata = None;
        drop(std::mem::replace(&mut self.inner, Backend::Unavailable));
        Ok(())
    }

    pub fn apply_cell_edits(
        path: &Path,
        dataset_path: &str,
        edits: &[CellEdit],
    ) -> CellApplyOutcome {
        let fail = |message: String| CellApplyOutcome {
            applied: 0,
            error: Some(message),
        };
        let file = match WritableFile::open(path) {
            Ok(file) => file,
            Err(err) => return fail(err.to_string()),
        };
        let dataset = match file.dataset(dataset_path) {
            Ok(dataset) => dataset,
            Err(err) => return fail(err.to_string()),
        };
        let descriptor = match dataset.dtype().and_then(|dtype| dtype.to_descriptor()) {
            Ok(descriptor) => descriptor,
            Err(err) => return fail(err.to_string()),
        };
        let mut replacements = Vec::with_capacity(edits.len());
        for edit in edits {
            match normalize_h5_cell_value(&dataset, &descriptor, &edit.replacement) {
                Ok(replacement) => replacements.push(replacement),
                Err(err) => return fail(err.to_string()),
            }
            match read_h5_cell_text(&dataset, &edit.coordinates) {
                Ok(current) if current == edit.original => {}
                Ok(current) => {
                    return fail(format!(
                        "Cell {:?} changed on disk (expected {}, found {}). No edits were written.",
                        edit.coordinates, edit.original, current
                    ))
                }
                Err(err) => return fail(err.to_string()),
            }
        }
        let mut applied = 0;
        for (edit, replacement) in edits.iter().zip(&replacements) {
            if let Err(err) =
                write_h5_cell_value(&dataset, &edit.coordinates, &descriptor, replacement)
            {
                return CellApplyOutcome {
                    applied,
                    error: Some(err.to_string()),
                };
            }
            applied += 1;
        }
        if let Err(err) = file.flush() {
            return CellApplyOutcome {
                applied,
                error: Some(err.to_string()),
            };
        }
        CellApplyOutcome {
            applied,
            error: None,
        }
    }

    fn region_h5_dataset(&self, file: &H5File, path: &str) -> Result<H5Dataset> {
        let mut cached = self.region_datasets.borrow_mut();
        if let Some(index) = cached.iter().position(|(name, _)| name == path) {
            let entry = cached.remove(index);
            let dataset = entry.1.clone();
            cached.push(entry);
            return Ok(dataset);
        }
        let dataset = file.dataset(path).map_err(error)?;
        if cached.len() == 6 {
            cached.remove(0);
        }
        cached.push((path.to_owned(), dataset.clone()));
        Ok(dataset)
    }
    pub fn statistics(&self, path: &str, sample_limit: usize) -> Result<DatasetStatistics> {
        self.statistics_with_encoding(path, sample_limit, ValueEncoding::Stored)
    }
    pub fn statistics_with_encoding(
        &self,
        path: &str,
        sample_limit: usize,
        encoding: ValueEncoding,
    ) -> Result<DatasetStatistics> {
        statistics::calculate(self, path, sample_limit, encoding)
    }
    pub fn statistics_and_distribution(
        &self,
        path: &str,
        sample_limit: usize,
        bin_count: usize,
    ) -> Result<DatasetAnalysis> {
        self.statistics_and_distribution_with_encoding(
            path,
            sample_limit,
            bin_count,
            ValueEncoding::Stored,
        )
    }
    pub fn statistics_and_distribution_with_encoding(
        &self,
        path: &str,
        sample_limit: usize,
        bin_count: usize,
        encoding: ValueEncoding,
    ) -> Result<DatasetAnalysis> {
        self.statistics_and_distribution_with_cancel(
            path,
            sample_limit,
            bin_count,
            encoding,
            &|| false,
        )
    }

    /// Cancellation is checked between bounded reads so writers can release readers.
    pub fn statistics_and_distribution_with_cancel(
        &self,
        path: &str,
        sample_limit: usize,
        bin_count: usize,
        encoding: ValueEncoding,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<DatasetAnalysis> {
        statistics::analyze(self, path, sample_limit, bin_count, encoding, cancelled)
    }
    pub fn distribution(
        &self,
        path: &str,
        statistics: &DatasetStatistics,
        bin_count: usize,
    ) -> Result<DatasetDistribution> {
        self.distribution_with_encoding(path, statistics, bin_count, ValueEncoding::Stored)
    }
    pub fn distribution_with_encoding(
        &self,
        path: &str,
        statistics: &DatasetStatistics,
        bin_count: usize,
        encoding: ValueEncoding,
    ) -> Result<DatasetDistribution> {
        statistics::distribution(self, path, statistics, bin_count, encoding)
    }
    /// Describe the CF packing applied by `physical_values`, if any.
    ///
    /// Standard `scale_factor` and `add_offset` attributes are discovered for
    /// both HDF5/NetCDF-4 and classic NetCDF variables. Identity transforms are
    /// omitted so callers only offer a value-mode switch when it changes data.
    pub fn numeric_packing(&self, path: &str) -> Result<Option<NumericPacking>> {
        Ok(self.numeric_metadata(path)?.packing)
    }
    fn numeric_metadata(&self, path: &str) -> Result<NumericMetadata> {
        Ok(match &self.inner {
            Backend::Hdf5(file) => {
                let dataset = self.region_h5_dataset(file, path)?;
                let metadata = NumericMetadata::read(|name| {
                    dataset
                        .attr(name)
                        .and_then(|attribute| attribute.read_raw::<f64>())
                        .unwrap_or_default()
                })
                .map_err(error)?;
                if self.format != FileFormat::Hdf5 {
                    numeric::NumericType::from_hdf5(
                        &dataset
                            .dtype()
                            .map_err(error)?
                            .to_descriptor()
                            .map_err(error)?,
                    )
                    .map(|kind| metadata.with_netcdf_defaults(kind))
                    .ok_or_else(|| {
                        error("Numeric interpretation requires a primitive numeric type")
                    })?
                } else {
                    metadata
                }
            }
            Backend::ClassicNetcdf(file) => {
                let variable = file.variable(path.trim_start_matches('/')).map_err(error)?;
                let metadata = NumericMetadata::read(|name| {
                    variable
                        .attribute(name)
                        .map(|attribute| netcdf_numeric_attribute(&attribute.value))
                        .unwrap_or_default()
                })
                .map_err(error)?;
                numeric::NumericType::from_reader(variable.dtype())
                    .map(|kind| metadata.with_netcdf_defaults(kind))
                    .ok_or_else(|| {
                        error("Numeric interpretation requires a primitive numeric type")
                    })?
            }
            Backend::Enmap(_) => NumericMetadata::read(|_| Vec::new()).map_err(error)?,
            Backend::Unavailable => return Err(error("file is being updated")),
        })
    }
    pub fn dataset_info(&self, path: &str) -> Result<DatasetInfo> {
        let (
            shape,
            element_size,
            datatype,
            numeric,
            storage_layout,
            chunk_shape,
            compression,
            stored_byte_size,
        ) = match &self.inner {
            Backend::Hdf5(file) => {
                let dataset = file.dataset(path).map_err(error)?;
                let datatype = dataset.dtype().map_err(error)?;
                let stored = dataset.storage_size();
                (
                    dataset.shape(),
                    datatype.size(),
                    datatype.to_descriptor().map_err(error)?.to_string(),
                    datatype.conv_to::<f64>().is_some(),
                    hdf5_layout_label(dataset.layout()),
                    dataset.chunk(),
                    hdf5_filter_summary(&dataset.filters()),
                    (stored > 0).then_some(stored as u128),
                )
            }
            Backend::ClassicNetcdf(file) => {
                let variable = file.variable(path.trim_start_matches('/')).map_err(error)?;
                let datatype = variable.dtype();
                (
                    variable
                        .shape()
                        .iter()
                        .map(|&length| length as usize)
                        .collect(),
                    datatype.size().map_err(error)?,
                    format!("{datatype:?}"),
                    netcdf_type_is_numeric(datatype),
                    "Contiguous".to_owned(),
                    None,
                    "None".to_owned(),
                    None,
                )
            }
            Backend::Enmap(archive) => {
                return archive.dataset_info(path);
            }
            Backend::Unavailable => return Err(error("file is being updated")),
        };
        let elements = shape
            .iter()
            .try_fold(1_u128, |total, &length| total.checked_mul(length as u128))
            .ok_or_else(|| error("dataset element count overflow"))?;
        let byte_size = elements
            .checked_mul(element_size as u128)
            .ok_or_else(|| error("dataset byte size overflow"))?;
        Ok(DatasetInfo {
            shape,
            elements,
            byte_size,
            datatype,
            numeric,
            storage_layout,
            chunk_shape,
            compression,
            stored_byte_size,
        })
    }

    pub fn attributes(&self, path: &str) -> Result<Vec<AttributeValue>> {
        match &self.inner {
            Backend::Hdf5(file) => {
                if let Ok(group) = file.group(path) {
                    read_h5_attributes(group.attr_names().map_err(error)?, |name| group.attr(name))
                } else {
                    let dataset = file.dataset(path).map_err(error)?;
                    let mut attributes =
                        read_h5_attributes(dataset.attr_names().map_err(error)?, |name| {
                            dataset.attr(name)
                        })?;
                    if let Some(dimension_list) = attributes
                        .iter_mut()
                        .find(|attribute| attribute.name == "DIMENSION_LIST")
                    {
                        let names = self.axis_names(path)?;
                        if !names.iter().any(|name| name.starts_with("Dimension ")) {
                            dimension_list.value = names.join(", ");
                        }
                    }
                    Ok(attributes)
                }
            }
            Backend::ClassicNetcdf(file) => {
                let convert = |attributes: &[NcAttribute]| {
                    attributes
                        .iter()
                        .map(|attribute| AttributeValue {
                            name: attribute.name.clone(),
                            value: format_netcdf_attribute(&attribute.value),
                            float_values: match &attribute.value {
                                NcAttrValue::Floats(values) => {
                                    Some(values.iter().map(|&value| value as f64).collect())
                                }
                                NcAttrValue::Doubles(values) => Some(values.clone()),
                                _ => None,
                            },
                        })
                        .collect()
                };
                if path == "/" {
                    return Ok(convert(file.global_attributes().map_err(error)?));
                }
                let variable = file.variable(path.trim_start_matches('/')).map_err(error)?;
                Ok(convert(variable.attributes()))
            }
            Backend::Enmap(archive) => archive.attributes(path),
            Backend::Unavailable => Err(error("file is being updated")),
        }
    }
    pub fn axis_names(&self, path: &str) -> Result<Vec<String>> {
        match &self.inner {
            Backend::Hdf5(file) => {
                let dataset = file.dataset(path).map_err(error)?;
                let count = dataset.ndim();
                if let Some(netcdf) = &self.netcdf_metadata {
                    if let Ok(variable) = netcdf.variable(path.trim_start_matches('/')) {
                        let names: Vec<String> = variable
                            .dimensions
                            .iter()
                            .map(|dimension| dimension.name.clone())
                            .collect();
                        if names.len() == count {
                            return Ok(names);
                        }
                    }
                }
                if let Ok(references) = dataset
                    .attr("DIMENSION_LIST")
                    .and_then(|attribute| attribute.read_raw::<VarLenArray<ObjectReference1>>())
                {
                    let names: Vec<String> = references
                        .iter()
                        .filter_map(|references| references.as_slice().first())
                        .filter_map(|reference| match dataset.dereference(reference).ok()? {
                            ReferencedObject::Dataset(scale) => {
                                Some(scale.name().rsplit('/').next()?.to_owned())
                            }
                            _ => None,
                        })
                        .collect();
                    if names.len() == count {
                        return Ok(names);
                    }
                }
                let names = dataset
                    .attr("dimensions")
                    .or_else(|_| dataset.attr("coordinates"))
                    .ok()
                    .and_then(|attribute| {
                        attribute
                            .read_scalar::<VarLenUnicode>()
                            .ok()
                            .map(|value| value.as_str().to_owned())
                            .or_else(|| {
                                attribute
                                    .read_scalar::<VarLenAscii>()
                                    .ok()
                                    .map(|value| value.as_str().to_owned())
                            })
                    });
                let names: Vec<String> = names
                    .unwrap_or_default()
                    .split_whitespace()
                    .map(str::to_owned)
                    .collect();
                if names.len() == count {
                    Ok(names)
                } else {
                    Ok((0..count).map(|axis| format!("Dimension {axis}")).collect())
                }
            }
            Backend::ClassicNetcdf(file) => Ok(file
                .variable(path.trim_start_matches('/'))
                .map_err(error)?
                .dimensions
                .iter()
                .map(|dimension| dimension.name.clone())
                .collect()),
            Backend::Enmap(archive) => archive.axis_names(path),
            Backend::Unavailable => Err(error("file is being updated")),
        }
    }
    pub fn coordinate_axes(&self, path: &str) -> Result<Vec<CoordinateAxis>> {
        let shape = self.dataset_info(path)?.shape;
        let names = self.axis_names(path)?;
        Ok(names
            .into_iter()
            .zip(shape)
            .map(|(name, length)| {
                let parent = path.rsplit_once('/').map_or("", |(parent, _)| parent);
                let mut candidates = vec![format!("{parent}/{name}")];
                let mut ancestor = parent;
                while let Some((next, _)) = ancestor.rsplit_once('/') {
                    candidates.push(format!("{next}/{name}"));
                    ancestor = next;
                    if ancestor.is_empty() {
                        break;
                    }
                }
                candidates.push(format!("/coordinates/{name}"));
                let variable = candidates.into_iter().find(|candidate| {
                    let Some(Entry {
                        kind:
                            Kind::Dataset {
                                shape,
                                numeric: true,
                            },
                        ..
                    }) = find_entry(&self.tree, candidate)
                    else {
                        return false;
                    };
                    if shape.as_slice() != [length] && shape.as_slice() != [1, length] {
                        return false;
                    }
                    !self.attributes(candidate).ok().is_some_and(|attributes| {
                        attributes.iter().any(|attribute| {
                            attribute.name == "NAME"
                                && attribute.value.starts_with(
                                    "This is a netCDF dimension but not a netCDF variable",
                                )
                        })
                    })
                });
                let (units, first, last) = if let Some(variable) = &variable {
                    let units = self.attributes(variable).ok().and_then(|attributes| {
                        attributes
                            .into_iter()
                            .find(|attribute| attribute.name == "units")
                            .map(|attribute| attribute.value)
                    });
                    let variable_rank = self
                        .dataset_info(variable)
                        .ok()
                        .map_or(1, |info| info.shape.len());
                    let sample = |index| {
                        let (start, count) = if variable_rank == 2 {
                            (vec![0, index], vec![1, 1])
                        } else {
                            (vec![index], vec![1])
                        };
                        self.region(variable, &start, &count)
                            .ok()
                            .and_then(|region| region.data.into_iter().next())
                    };
                    let first = (length > 0).then(|| sample(0)).flatten();
                    let last = (length > 0).then(|| sample(length - 1)).flatten();
                    (units, first, last)
                } else {
                    (None, None, None)
                };
                CoordinateAxis {
                    name,
                    length,
                    variable,
                    units,
                    first,
                    last,
                }
            })
            .collect())
    }
    /// CF validity is retained separately from values, so a valid decoded
    /// sample may equal a stored fill marker without becoming missing.
    pub fn cf_region_with_encoding(
        &self,
        path: &str,
        start: &[usize],
        count: &[usize],
        encoding: ValueEncoding,
    ) -> Result<cf::CfRegion> {
        let region =
            if start.is_empty() && count.is_empty() && self.dataset_info(path)?.shape.is_empty() {
                let values = self.values_with_encoding(path, 1, ValueEncoding::Stored)?;
                Region {
                    data: values.data,
                    shape: Vec::new(),
                    fill_value: values.fill_value,
                    missing: None,
                }
            } else {
                self.region(path, start, count)?
            };
        let metadata = self.numeric_metadata(path)?;
        let missing: Vec<bool> =
            if let Some(mask) = self.integer_missing_mask(path, start, count)? {
                mask
            } else {
                region
                    .data
                    .iter()
                    .map(|value| metadata.is_missing(*value))
                    .collect()
            };
        let values = region
            .data
            .into_iter()
            .zip(&missing)
            .map(|(value, missing)| {
                if *missing {
                    value
                } else {
                    metadata.decode_valid(value, encoding)
                }
            })
            .collect();
        Ok(cf::CfRegion {
            values,
            shape: region.shape,
            missing,
        })
    }

    fn integer_missing_mask(
        &self,
        path: &str,
        start: &[usize],
        count: &[usize],
    ) -> Result<Option<Vec<bool>>> {
        use numeric::integer::IntegerValidity;
        macro_rules! hdf_mask {
            ($dataset:expr, $ty:ty) => {{
                let dataset = $dataset;
                let validity = IntegerValidity::<$ty>::read(
                    |name| {
                        dataset
                            .attr(name)
                            .and_then(|attribute| attribute.read_raw::<$ty>())
                            .unwrap_or_default()
                    },
                    self.format != FileFormat::Hdf5,
                )
                .map_err(error)?;
                let values = if count.is_empty() {
                    dataset.read_raw::<$ty>().map_err(error)?
                } else {
                    let slices: Vec<SliceOrIndex> = start
                        .iter()
                        .zip(count)
                        .map(|(&first, &length)| (first..first + length).into())
                        .collect();
                    dataset
                        .read_slice::<$ty, _, IxDyn>(Hyperslab::from(slices))
                        .map_err(error)?
                        .into_raw_vec_and_offset()
                        .0
                };
                Some(
                    values
                        .into_iter()
                        .map(|value| validity.is_missing(value))
                        .collect(),
                )
            }};
        }
        macro_rules! nc_mask {
            ($file:expr, $variable:expr, $ty:ty) => {{
                let variable = $variable;
                let validity = IntegerValidity::<$ty>::read(
                    |name| {
                        variable
                            .attribute(name)
                            .map(|attr| match &attr.value {
                                NcAttrValue::Int64s(values) => {
                                    values.iter().map(|v| *v as $ty).collect()
                                }
                                NcAttrValue::UInt64s(values) => {
                                    values.iter().map(|v| *v as $ty).collect()
                                }
                                _ => Vec::new(),
                            })
                            .unwrap_or_default()
                    },
                    true,
                )
                .map_err(error)?;
                let selections = start
                    .iter()
                    .zip(count)
                    .map(|(&first, &length)| NcSliceInfoElem::Slice {
                        start: first as u64,
                        end: (first + length) as u64,
                        step: 1,
                    })
                    .collect();
                let values = $file
                    .read_variable_slice::<$ty>(
                        path.trim_start_matches('/'),
                        &NcSliceInfo { selections },
                    )
                    .map_err(error)?
                    .into_raw_vec_and_offset()
                    .0;
                Some(
                    values
                        .into_iter()
                        .map(|value| validity.is_missing(value))
                        .collect(),
                )
            }};
        }
        Ok(match &self.inner {
            Backend::Hdf5(file) => {
                let dataset = self.region_h5_dataset(file, path)?;
                match dataset
                    .dtype()
                    .map_err(error)?
                    .to_descriptor()
                    .map_err(error)?
                {
                    TypeDescriptor::Integer(IntSize::U8) => hdf_mask!(&dataset, i64),
                    TypeDescriptor::Unsigned(IntSize::U8) => hdf_mask!(&dataset, u64),
                    _ => None,
                }
            }
            Backend::ClassicNetcdf(file) => {
                let variable = file.variable(path.trim_start_matches('/')).map_err(error)?;
                match variable.dtype() {
                    NcType::Int64 => nc_mask!(file, variable, i64),
                    NcType::UInt64 => nc_mask!(file, variable, u64),
                    _ => None,
                }
            }
            Backend::Enmap(_) => None,
            Backend::Unavailable => return Err(error("file is being updated")),
        })
    }

    /// Read a region with all declared missing markers represented by one fill value.
    ///
    /// Analysis and visualization can use the returned `fill_value` consistently
    /// for both `_FillValue` and `missing_value` (including vector attributes).
    /// Use `region` when the original numeric samples must be preserved.
    pub fn masked_region(&self, path: &str, start: &[usize], count: &[usize]) -> Result<Region> {
        self.masked_region_with_encoding(path, start, count, ValueEncoding::Stored)
    }

    /// Read a region using the selected value encoding.
    ///
    /// Missing markers are matched in stored space. Physical mode converts only
    /// finite, non-fill samples, so Fill, NaN, and infinities keep their normal
    /// display classes.
    pub fn masked_region_with_encoding(
        &self,
        path: &str,
        start: &[usize],
        count: &[usize],
        encoding: ValueEncoding,
    ) -> Result<Region> {
        let cf = self.cf_region_with_encoding(path, start, count, encoding)?;
        let metadata = self.numeric_metadata(path)?;
        let fill_value = metadata
            .fill_marker()
            .filter(|value| value.is_finite())
            .or_else(|| {
                cf.values
                    .iter()
                    .zip(&cf.missing)
                    .find_map(|(&value, &missing)| (missing && value.is_finite()).then_some(value))
            })
            .or_else(|| metadata.fill_marker());
        let mut region = Region {
            data: cf.values,
            shape: cf.shape,
            fill_value,
            missing: Some(cf.missing),
        };
        // Keep the legacy representative for missing finite values, while
        // consumers use the independent mask to distinguish valid collisions.
        if let Some(fill) = region.fill_value {
            for (index, value) in region.data.iter_mut().enumerate() {
                if region.missing.as_ref().unwrap()[index] && value.is_finite() {
                    *value = fill;
                }
            }
        }
        Ok(region)
    }

    /// Read only the requested rectangular region; all axes retain their rank.
    pub fn region(&self, path: &str, start: &[usize], count: &[usize]) -> Result<Region> {
        self.region_with_encoding(path, start, count, ValueEncoding::Stored)
    }

    /// Read only the requested rectangular region using the selected encoding.
    pub fn region_with_encoding(
        &self,
        path: &str,
        start: &[usize],
        count: &[usize],
        encoding: ValueEncoding,
    ) -> Result<Region> {
        if start.len() != count.len() || count.is_empty() || count.iter().any(|&n| n == 0) {
            return Err(error("invalid region dimensions"));
        }
        let shape = match &self.inner {
            Backend::Hdf5(file) => self.region_h5_dataset(file, path)?.shape(),
            Backend::ClassicNetcdf(file) => file
                .variable(path.trim_start_matches('/'))
                .map_err(error)?
                .shape()
                .iter()
                .map(|&n| n as usize)
                .collect(),
            Backend::Enmap(archive) => archive.dataset_info(path)?.shape,
            Backend::Unavailable => return Err(error("file is being updated")),
        };
        if shape.len() != count.len()
            || start
                .iter()
                .zip(count)
                .zip(&shape)
                .any(|((&first, &length), &total)| first >= total || length > total - first)
            || count
                .iter()
                .try_fold(1usize, |total, &n| total.checked_mul(n))
                .is_none_or(|n| n > 1_000_000)
        {
            return Err(error("region exceeds dataset bounds or 1,000,000 values"));
        }
        let (data, fill_value) = match &self.inner {
            Backend::Hdf5(file) => {
                let slices: Vec<SliceOrIndex> = start
                    .iter()
                    .zip(count)
                    .map(|(&first, &length)| (first..first + length).into())
                    .collect();
                let dataset = self.region_h5_dataset(file, path)?;
                let fill_value = dataset
                    .attr("_FillValue")
                    .ok()
                    .and_then(|attr| read_h5_fill_value(&attr));
                let data = dataset
                    .read_slice::<f64, _, IxDyn>(Hyperslab::from(slices))
                    .map_err(error)?
                    .into_raw_vec_and_offset()
                    .0;
                (data, fill_value)
            }
            Backend::ClassicNetcdf(file) => {
                let fill_value = file
                    .variable(path.trim_start_matches('/'))
                    .map_err(error)?
                    .attribute("_FillValue")
                    .and_then(|attribute| attribute.value.as_f64());
                let selections = start
                    .iter()
                    .zip(count)
                    .map(|(&first, &length)| NcSliceInfoElem::Slice {
                        start: first as u64,
                        end: (first + length) as u64,
                        step: 1,
                    })
                    .collect();
                let data = file
                    .read_variable_slice_as_f64(
                        path.trim_start_matches('/'),
                        &NcSliceInfo { selections },
                    )
                    .map_err(error)?
                    .into_raw_vec_and_offset()
                    .0;
                (data, fill_value)
            }
            Backend::Enmap(archive) => {
                let region = archive.read_region(path, start, count)?;
                (region.data, region.fill_value)
            }
            Backend::Unavailable => return Err(error("file is being updated")),
        };
        let mut region = Region {
            data,
            shape: count.to_vec(),
            fill_value,
            missing: None,
        };
        if encoding == ValueEncoding::Physical {
            self.numeric_metadata(path)?
                .apply(&mut region, encoding, false);
        }
        Ok(region)
    }
    pub fn open(path: &Path) -> Result<Self> {
        Self::open_with_options(path, OpenOptions::default())
    }
    pub fn open_with_options(path: &Path, options: OpenOptions) -> Result<Self> {
        if options.max_depth == 0 || options.max_objects == 0 {
            return Err(error("tree limits must be positive"));
        }
        let name = path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned();
        // Keep enough decoded chunks for repeated slices through multi-time products.
        let mut hdf5_builder = H5File::with_options();
        hdf5_builder.with_fapl(|fapl| fapl.chunk_cache(521, 16 * 1024 * 1024, 0.75));
        let (inner, netcdf_metadata, format, children) = if path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("zip"))
        {
            let archive = EnmapArchive::open(path)?;
            let children = archive.tree_children();
            (Backend::Enmap(archive), None, FileFormat::Enmap, children)
        } else if let Ok(hdf5) = hdf5_builder.open(path) {
            let root = hdf5.group("/").map_err(error)?;
            let netcdf_metadata = if root.attr("_NCProperties").is_ok() {
                NcFile::open(path).ok()
            } else {
                None
            };
            let format = netcdf_metadata.as_ref().map_or(FileFormat::Hdf5, |file| {
                file_format_from_netcdf(file.format())
            });
            let mut count = 0;
            let children = children(&root, "/", 0, &mut count, options)?;
            (Backend::Hdf5(hdf5), netcdf_metadata, format, children)
        } else {
            let nc = NcFile::open(path).map_err(error)?;
            let format = file_format_from_netcdf(nc.format());
            let mut entries: Vec<Entry> = nc
                .variables()
                .map_err(error)?
                .iter()
                .map(|variable| Entry {
                    name: variable.name().to_owned(),
                    path: format!("/{}", variable.name()),
                    kind: Kind::Dataset {
                        shape: variable.shape().iter().map(|n| *n as usize).collect(),
                        numeric: netcdf_type_is_numeric(variable.dtype()),
                    },
                    is_dimension_scale: false,
                    children: vec![],
                })
                .collect();
            entries.sort_by(|a, b| {
                let group_rank = |e: &Entry| {
                    if matches!(e.kind, Kind::Group) {
                        0u8
                    } else {
                        1u8
                    }
                };
                group_rank(a)
                    .cmp(&group_rank(b))
                    .then_with(|| a.name.cmp(&b.name))
            });
            (Backend::ClassicNetcdf(nc), None, format, entries)
        };
        Ok(Self {
            inner,
            region_datasets: RefCell::new(Vec::new()),
            netcdf_metadata,
            format,
            name,
            tree: Entry {
                name: "/".into(),
                path: "/".into(),
                kind: Kind::Group,
                is_dimension_scale: false,
                children,
            },
        })
    }
    pub fn values(&self, path: &str, limit: usize) -> Result<Values> {
        self.values_with_encoding(path, limit, ValueEncoding::Stored)
    }

    /// Read a bounded numeric dataset using the selected value encoding.
    pub fn values_with_encoding(
        &self,
        path: &str,
        limit: usize,
        encoding: ValueEncoding,
    ) -> Result<Values> {
        let mut values = match &self.inner {
            Backend::Hdf5(file) => {
                let dataset = file.dataset(path).map_err(error)?;
                if dataset.size() > limit {
                    return Err(error(format!(
                        "dataset has {} values; limit is {limit}",
                        dataset.size()
                    )));
                }
                let fill_value = dataset
                    .attr("_FillValue")
                    .ok()
                    .and_then(|attr| read_h5_fill_value(&attr));
                Ok(Values {
                    data: dataset.read_raw::<f64>().map_err(error)?,
                    fill_value,
                })
            }
            Backend::ClassicNetcdf(file) => {
                let name = path.trim_start_matches('/');
                let variable = file.variable(name).map_err(error)?;
                let count = variable
                    .shape()
                    .iter()
                    .try_fold(1usize, |value, dimension| {
                        value.checked_mul(*dimension as usize)
                    })
                    .ok_or_else(|| error("variable size overflow"))?;
                if count > limit {
                    return Err(error(format!(
                        "variable has {count} values; limit is {limit}"
                    )));
                }
                let array = file.read_variable_as_f64(name).map_err(error)?;
                Ok(Values {
                    data: array.iter().copied().collect(),
                    fill_value: None,
                })
            }
            Backend::Enmap(archive) => {
                let region = archive.values(path, limit)?;
                Ok(Values {
                    data: region.data,
                    fill_value: region.fill_value,
                })
            }
            Backend::Unavailable => Err(error("file is being updated")),
        }?;
        if encoding == ValueEncoding::Physical {
            let metadata = self.numeric_metadata(path)?;
            for value in &mut values.data {
                *value = metadata.decode(*value, encoding);
            }
        }
        Ok(values)
    }
    /// Read one scalar dataset as display text, including string scalars.
    pub fn scalar_text(&self, path: &str) -> Result<String> {
        match &self.inner {
            Backend::Hdf5(file) => {
                let dataset = self.region_h5_dataset(file, path)?;
                read_h5_scalar_text(&dataset)
            }
            Backend::ClassicNetcdf(file) => read_netcdf_scalar_text(file, path),
            Backend::Enmap(_) => Err(error("EnMAP datasets do not contain text values")),
            Backend::Unavailable => Err(error("file is being updated")),
        }
    }
    /// Read textual dataset values for table display.
    pub fn text_values(&self, path: &str, limit: usize) -> Result<Vec<String>> {
        match &self.inner {
            Backend::Hdf5(file) => {
                let dataset = self.region_h5_dataset(file, path)?;
                read_h5_text_values(&dataset, limit)
            }
            Backend::ClassicNetcdf(file) => read_netcdf_text_values(file, path, limit),
            Backend::Enmap(_) => Err(error("EnMAP datasets do not contain text values")),
            Backend::Unavailable => Err(error("file is being updated")),
        }
    }
}

fn hdf5_layout_label(layout: H5Layout) -> String {
    if layout == H5Layout::Compact {
        "Compact".to_owned()
    } else if layout == H5Layout::Contiguous {
        "Contiguous".to_owned()
    } else if layout == H5Layout::Chunked {
        "Chunked".to_owned()
    } else {
        format!("{layout:?}")
    }
}

fn hdf5_filter_summary(filters: &[H5Filter]) -> String {
    if filters.is_empty() {
        return "None".to_owned();
    }
    filters
        .iter()
        .map(hdf5_filter_label)
        .collect::<Vec<_>>()
        .join(" + ")
}

fn hdf5_filter_label(filter: &H5Filter) -> String {
    match filter {
        H5Filter::Deflate(level) => format!("GZIP (level {level})"),
        H5Filter::Shuffle => "Shuffle".to_owned(),
        H5Filter::Fletcher32 => "Fletcher32 checksum".to_owned(),
        H5Filter::SZip(coding, pixels) => format!("SZIP ({coding:?}, {pixels} px/block)"),
        H5Filter::NBit => "N-bit".to_owned(),
        H5Filter::ScaleOffset(mode) => format!("Scale-offset ({mode:?})"),
        other => format!("{other:?}"),
    }
}

#[cfg(test)]
mod path_tests {
    use super::*;

    #[test]
    fn missing_paths_are_absolute_and_have_no_parent_segments() {
        let path = std::env::temp_dir()
            .join("h5jive-path-display-test")
            .join("..")
            .join("missing.nc");
        let displayed = display_path(&path);
        let displayed = Path::new(&displayed);
        assert!(displayed.is_absolute());
        assert!(!displayed
            .components()
            .any(|part| part == Component::ParentDir));
    }

    #[cfg(windows)]
    #[test]
    fn lexical_windows_paths_keep_drive_and_unc_roots() {
        assert_eq!(
            lexical_path(Path::new(r"C:\data\products\..\missing.nc")),
            PathBuf::from(r"C:\data\missing.nc")
        );
        assert_eq!(
            lexical_path(Path::new(r"C:/data/products/../missing.nc")),
            PathBuf::from(r"C:\data\missing.nc")
        );
        assert_eq!(
            lexical_path(Path::new(r"\\server\share\products\..\missing.nc")),
            PathBuf::from(r"\\server\share\missing.nc")
        );
        assert_eq!(
            dunce::simplified(&lexical_path(Path::new(
                r"\\?\C:\data\products\..\missing.nc"
            ))),
            Path::new(r"C:\data\missing.nc")
        );
    }

    #[cfg(windows)]
    #[test]
    fn displayed_windows_paths_have_no_verbatim_prefix() {
        let root = std::env::temp_dir().join(format!(
            "h5jive-display-path-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("sample.nc");
        std::fs::write(&file, b"test").unwrap();

        let displayed = display_path(&file);
        assert!(!displayed.starts_with(r"\\?\"));
        assert!(!displayed.contains('/'));

        std::fs::remove_file(file).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}

#[cfg(test)]
mod file_format_tests {
    use super::*;

    #[test]
    fn netcdf_container_formats_map_to_user_facing_labels() {
        assert_eq!(file_format_from_netcdf(NcFormat::Nc4), FileFormat::Netcdf4);
        assert_eq!(
            file_format_from_netcdf(NcFormat::Nc4Classic),
            FileFormat::Netcdf4Classic
        );
        assert_eq!(
            file_format_from_netcdf(NcFormat::Classic),
            FileFormat::NetcdfClassic
        );
        assert_eq!(
            file_format_from_netcdf(NcFormat::Offset64),
            FileFormat::Netcdf64BitOffset
        );
        assert_eq!(file_format_from_netcdf(NcFormat::Cdf5), FileFormat::Cdf5);
        assert_eq!(FileFormat::Hdf5.label(), "HDF5");
        assert_eq!(FileFormat::Netcdf4.label(), "NetCDF-4 (HDF5)");
    }
}

#[cfg(test)]
mod dataset_info_tests {
    use super::*;

    fn temporary_file() -> PathBuf {
        std::env::temp_dir().join(format!(
            "h5jive-dataset-info-{}-{}.h5",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn hdf5_dataset_info_reports_storage_and_filter_pipeline() {
        let path = temporary_file();
        let writer = H5File::create(&path).unwrap();
        writer
            .new_dataset_builder()
            .with_data(&[7.5_f64; 4096])
            .chunk([64])
            .shuffle()
            .deflate(6)
            .create("compressed")
            .unwrap();
        writer
            .new_dataset_builder()
            .with_data(&[1.0_f64, 2.0, 3.0, 4.0])
            .create("plain")
            .unwrap();
        drop(writer);

        let file = File::open(&path).unwrap();
        let compressed = file.dataset_info("/compressed").unwrap();
        assert_eq!(compressed.storage_layout, "Chunked");
        assert_eq!(compressed.chunk_shape.as_deref(), Some(&[64_usize][..]));
        assert!(compressed.compression.contains("Shuffle"));
        assert!(compressed.compression.contains("GZIP (level 6)"));
        assert!(compressed.stored_byte_size.unwrap() < compressed.byte_size);

        let plain = file.dataset_info("/plain").unwrap();
        assert_eq!(plain.storage_layout, "Contiguous");
        assert_eq!(plain.chunk_shape, None);
        assert_eq!(plain.compression, "None");
        assert_eq!(plain.stored_byte_size, Some(32));

        drop(file);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn bundled_gridmet_example_preserves_packing_and_coordinate_order() {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/climate/tmmn_2025.nc");
        let file = File::open(&path).unwrap();

        let info = file.dataset_info("/air_temperature").unwrap();
        assert_eq!(info.shape, vec![2, 585, 1386]);
        assert_eq!(info.compression, "Shuffle + GZIP (level 9)");
        assert_eq!(
            file.numeric_packing("/air_temperature").unwrap(),
            Some(NumericPacking {
                scale_factor: 0.1,
                add_offset: 210.0,
            })
        );

        let start = [0, 300, 700];
        let count = [1, 1, 1];
        let stored = file.region("/air_temperature", &start, &count).unwrap();
        let physical = file
            .region_with_encoding("/air_temperature", &start, &count, ValueEncoding::Physical)
            .unwrap();
        assert_eq!(physical.data[0], stored.data[0] * 0.1 + 210.0);

        let latitude = file.values("/lat", 1000).unwrap();
        let longitude = file.values("/lon", 2000).unwrap();
        assert!(latitude.data[0] > latitude.data[1]);
        assert!(longitude.data[0] < longitude.data[1]);
    }

    #[test]
    fn bundled_lin_log_example_covers_profiles_slices_volumes_and_maps() {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/scaling/lin_log_scaling.nc");
        let file = File::open(&path).unwrap();

        assert_eq!(file.dataset_info("/lin_log_1d").unwrap().shape, vec![256]);
        assert_eq!(
            file.dataset_info("/lin_log_2d").unwrap().shape,
            vec![73, 145]
        );
        assert_eq!(
            file.dataset_info("/lin_log_3d").unwrap().shape,
            vec![24, 73, 145]
        );

        for path in ["/lin_log_1d", "/lin_log_2d", "/lin_log_3d"] {
            let values = file.values(path, 1_000_000).unwrap();
            let finite = values
                .data
                .iter()
                .copied()
                .filter(|value| value.is_finite())
                .collect::<Vec<_>>();
            assert!(finite.iter().copied().fold(f64::INFINITY, f64::min) <= 1.01e-3);
            assert!(finite.iter().copied().fold(f64::NEG_INFINITY, f64::max) >= 9.9e5);
        }

        for path in ["/lin_log_2d", "/lin_log_3d"] {
            let geolocation = file.geolocation(path).unwrap().unwrap();
            assert_eq!(geolocation.latitude, "/lat");
            assert_eq!(geolocation.longitude, "/lon");
        }

        let mixed = file.values("/mixed_specials_2d", 1_000_000).unwrap();
        assert!(mixed.data.contains(&-9999.0));
        assert!(mixed.data.contains(&0.0));
        assert!(mixed.data.iter().any(|value| *value == -1.0));
        assert!(mixed.data.iter().any(|value| value.is_nan()));
        assert!(mixed.data.iter().any(|value| *value == f64::INFINITY));
        assert!(mixed.data.iter().any(|value| *value == f64::NEG_INFINITY));
    }
}
