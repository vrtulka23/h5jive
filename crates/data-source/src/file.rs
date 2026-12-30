use super::*;
use crate::backends::hdf5::{
    children, normalize_h5_cell_value, read_h5_attributes, read_h5_cell_text, read_h5_fill_value,
    read_h5_scalar_text, read_h5_text_values, write_h5_cell_value,
};
use crate::backends::netcdf::{
    format_netcdf_attribute, netcdf_numeric_attribute, netcdf_type_is_numeric,
    read_netcdf_scalar_text, read_netcdf_text_values,
};
use crate::backends::{envi, geotiff};
use crate::formats::find_entry;
use crate::prepared::shared_prepared_source;

enum BackendRef<'a> {
    Hdf5(&'a H5File),
    ClassicNetcdf(&'a NcFile),
    Enmap(&'a EnmapArchive),
    Prisma(&'a PrismaProduct),
    Envi(&'a EnviRaster),
    GeoTiff(&'a GeoTiffRaster),
}

impl File {
    /// Optional descriptive name prepared by the source adapter at open time.
    /// This performs no metadata or data reads and preserves the dataset path.
    pub fn dataset_display_name(&self, path: &str) -> Option<String> {
        match &self.inner {
            Backend::Enmap(archive) => archive.dataset_display_name(path),
            Backend::Prisma(product) => product.dataset_display_name(path),
            _ => None,
        }
    }

    /// Share a bounded, process-wide typed artifact for this file's current source identity.
    pub fn shared_artifact<T, F>(
        &self,
        namespace: &'static str,
        key: String,
        prepare: F,
    ) -> Result<Arc<T>>
    where
        T: std::any::Any + Send + Sync,
        F: FnOnce() -> Result<T>,
    {
        crate::prepared::shared_file_artifact(&self.source_paths, namespace, key, prepare)
    }

    /// Product-wide approximate bounds cannot establish pixel registration
    /// between independently sampled source cubes.
    pub(crate) fn spatial_grid_allows_collocation(&self, path: &str) -> bool {
        match &self.inner {
            Backend::Enmap(archive) => archive.spatial_grid_allows_collocation(path),
            _ => true,
        }
    }

    pub(crate) fn native_path_exists(&self, path: &str) -> bool {
        match &self.inner {
            Backend::Hdf5(file) => file.link_exists(path),
            _ => find_entry(&self.tree, path).is_some() && !self.derived_groups.contains(path),
        }
    }

    fn backend(&self) -> Result<BackendRef<'_>> {
        match &self.inner {
            Backend::Hdf5(file) => Ok(BackendRef::Hdf5(file)),
            Backend::ClassicNetcdf(file) => Ok(BackendRef::ClassicNetcdf(file)),
            Backend::Enmap(archive) => Ok(BackendRef::Enmap(archive.as_ref())),
            Backend::Prisma(product) => Ok(BackendRef::Prisma(product)),
            Backend::Envi(raster) => Ok(BackendRef::Envi(raster.as_ref())),
            Backend::GeoTiff(raster) => Ok(BackendRef::GeoTiff(raster.as_ref())),
            Backend::Unavailable => Err(error("file is being updated")),
        }
    }

    fn hdf5_for_edit(&self) -> Result<&H5File> {
        match self.backend()? {
            BackendRef::Hdf5(file) => Ok(file),
            BackendRef::ClassicNetcdf(_)
            | BackendRef::Enmap(_)
            | BackendRef::Prisma(_)
            | BackendRef::Envi(_)
            | BackendRef::GeoTiff(_) => Err(error("Editing requires an HDF5 or NetCDF-4 file")),
        }
    }
}

impl File {
    /// Whether this object has the native typed metadata editor. Product and
    /// virtual attributes remain inspectable through `attributes`, read-only.
    /// This describes backend capability, not filesystem write permission.
    pub fn supports_metadata_editor(&self, path: &str) -> bool {
        matches!(
            self.format,
            FileFormat::Hdf5
                | FileFormat::Netcdf4
                | FileFormat::Netcdf4Classic
                | FileFormat::NetcdfClassic
                | FileFormat::Netcdf64BitOffset
                | FileFormat::Cdf5
        ) && self.derived_recipe(path).is_none()
            && !self.derived_groups.contains(path)
            && self.native_path_exists(path)
    }

    /// Read one editable cell as text, regardless of whether it is numeric or textual.
    pub fn cell_text(&self, path: &str, coordinates: &[usize]) -> Result<String> {
        let file = self.hdf5_for_edit()?;
        let dataset = self.region_h5_dataset(file, path)?;
        read_h5_cell_text(&dataset, coordinates)
    }

    /// Validate and normalize a replacement cell value for the dataset's type.
    pub fn validate_cell_edit(&self, path: &str, value: &str) -> Result<String> {
        let file = self.hdf5_for_edit()?;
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
        self.derived_plan_cache.borrow_mut().take();
        self.region_datasets.borrow_mut().clear();
        self.spatial_signatures.borrow_mut().clear();
        self.spatial_compatibility.borrow_mut().clear();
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
        if self.derived_recipe(path).is_some() {
            return Err(error("Derived datasets are read-only virtual views"));
        }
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
    pub(crate) fn numeric_metadata(&self, path: &str) -> Result<NumericMetadata> {
        if self.derived_recipe(path).is_some() {
            return raster::numeric_metadata_for_fill(Some(f64::NAN));
        }
        Ok(match self.backend()? {
            BackendRef::Hdf5(file) => {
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
            BackendRef::ClassicNetcdf(file) => {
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
            BackendRef::Enmap(archive) => archive.numeric_metadata(path)?,
            BackendRef::Prisma(product) => product.numeric_metadata(path)?,
            BackendRef::Envi(raster) => raster.numeric_metadata(path)?,
            BackendRef::GeoTiff(raster) => raster.numeric_metadata(path)?,
        })
    }
    pub fn dataset_info(&self, path: &str) -> Result<DatasetInfo> {
        if let Some(recipe) = self.derived_recipe(path) {
            return self.derived_info(&recipe);
        }
        let (
            shape,
            element_size,
            datatype,
            numeric,
            storage_layout,
            chunk_shape,
            compression,
            stored_byte_size,
        ) = match self.backend()? {
            BackendRef::Hdf5(file) => {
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
            BackendRef::ClassicNetcdf(file) => {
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
            BackendRef::Enmap(archive) => return archive.dataset_info(path),
            BackendRef::Prisma(product) => return product.dataset_info(path),
            BackendRef::Envi(raster) => return raster.dataset_info(path),
            BackendRef::GeoTiff(raster) => return raster.dataset_info(path),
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
        if self.derived_groups.contains(path) && path == format!("{}views", derived::MARKER) {
            return Ok(vec![raster::attribute(
                "long_name",
                "Virtual derived views".into(),
            )]);
        }
        if self.derived_groups.contains(path) {
            if let Some(source) = path.strip_suffix("/@h5jive/views") {
                return Ok(vec![
                    raster::attribute("long_name", "Virtual derived views".into()),
                    raster::attribute("source_dataset", source.to_owned()),
                ]);
            }
        }
        if let Some(recipe) = self.derived_recipe(path) {
            return self.derived_attributes(&recipe);
        }
        match self.backend()? {
            BackendRef::Hdf5(file) => {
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
            BackendRef::ClassicNetcdf(file) => {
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
            BackendRef::Enmap(archive) => archive.attributes(path),
            BackendRef::Prisma(product) => product.attributes(path),
            BackendRef::Envi(raster) => raster.attributes(path),
            BackendRef::GeoTiff(raster) => raster.attributes(path),
        }
    }
    pub fn axis_names(&self, path: &str) -> Result<Vec<String>> {
        if let Some(recipe) = self.derived_recipe(path) {
            let plan = self.derived_plan(&recipe)?;
            let names = self.axis_names(recipe.source())?;
            return plan.transform_axis_names(names);
        }
        match self.backend()? {
            BackendRef::Hdf5(file) => {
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
            BackendRef::ClassicNetcdf(file) => Ok(file
                .variable(path.trim_start_matches('/'))
                .map_err(error)?
                .dimensions
                .iter()
                .map(|dimension| dimension.name.clone())
                .collect()),
            BackendRef::Enmap(archive) => archive.axis_names(path),
            BackendRef::Prisma(product) => product.axis_names(path),
            BackendRef::Envi(raster) => raster.axis_names(path),
            BackendRef::GeoTiff(raster) => raster.axis_names(path),
        }
    }

    fn explicit_axis_coordinates(&self, path: &str) -> Vec<Option<String>> {
        match &self.inner {
            Backend::Enmap(archive) => archive.axis_coordinates(path),
            Backend::Prisma(product) => product.axis_coordinates(path),
            Backend::Envi(raster) => raster.axis_coordinates(path),
            Backend::GeoTiff(raster) => raster.axis_coordinates(path),
            Backend::Hdf5(_) | Backend::ClassicNetcdf(_) | Backend::Unavailable => Vec::new(),
        }
    }

    pub(crate) fn is_derived_coordinate(&self, path: &str) -> bool {
        if self.derived_recipe(path).is_some() {
            return true;
        }
        let in_derived_group = |root: &str| path.starts_with(&format!("{root}/derived/"));
        match &self.inner {
            Backend::Enmap(archive) => archive.is_derived_coordinate(path),
            Backend::Prisma(product) => product.is_derived_coordinate(path),
            Backend::Envi(raster) => in_derived_group(&raster.path),
            Backend::GeoTiff(raster) => in_derived_group(&raster.path),
            Backend::Hdf5(_) | Backend::ClassicNetcdf(_) | Backend::Unavailable => false,
        }
    }

    pub fn coordinate_axes(&self, path: &str) -> Result<Vec<CoordinateAxis>> {
        if let Some(recipe) = self.derived_recipe(path) {
            let plan = self.derived_plan(&recipe)?;
            let axes = self.coordinate_axes(recipe.source())?;
            return plan.transform_coordinate_axes(axes);
        }
        let shape = self.dataset_info(path)?.shape;
        let names = self.axis_names(path)?;
        let explicit = self.explicit_axis_coordinates(path);
        Ok(names
            .into_iter()
            .zip(shape)
            .enumerate()
            .map(|(axis_index, (name, length))| {
                let parent = path.rsplit_once('/').map_or("", |(parent, _)| parent);
                let mut candidates = if name.starts_with('/') {
                    vec![name.clone()]
                } else {
                    vec![format!("{parent}/{name}")]
                };
                let mut ancestor = parent;
                while let Some((next, _)) = ancestor.rsplit_once('/') {
                    candidates.push(format!("{next}/{name}"));
                    ancestor = next;
                    if ancestor.is_empty() {
                        break;
                    }
                }
                candidates.push(format!("/coordinates/{name}"));
                let matches_axis = |candidate: &str| {
                    if candidate == path {
                        return false;
                    }
                    // Product metadata vectors stay addressable when their
                    // swath is hidden or the browser tree is depth-limited.
                    if let Backend::Prisma(product) = &self.inner {
                        if product.is_metadata_vector(candidate) {
                            return product
                                .dataset_info(candidate)
                                .is_ok_and(|info| info.shape == [length]);
                        }
                    }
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
                };
                let variable = explicit
                    .get(axis_index)
                    .cloned()
                    .flatten()
                    .filter(|candidate| matches_axis(candidate))
                    .or_else(|| {
                        candidates
                            .into_iter()
                            .find(|candidate| matches_axis(candidate))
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
        let missing: Vec<bool> = if let Some(mask) = region.missing {
            mask
        } else if let Some(mask) = self.integer_missing_mask(path, start, count)? {
            mask
        } else {
            region
                .data
                .iter()
                .map(|value| metadata.is_missing(*value))
                .collect()
        };
        let band_stride = (metadata.has_band_packing() && region.shape.len() == 3)
            .then(|| region.shape[1].saturating_mul(region.shape[2]).max(1));
        let band_start = start.first().copied().unwrap_or(0);
        let values = region
            .data
            .into_iter()
            .zip(&missing)
            .enumerate()
            .map(|(index, (value, missing))| {
                if *missing {
                    value
                } else {
                    let band = band_stride.map_or(0, |stride| band_start + index / stride);
                    metadata.decode_valid_at(value, band, encoding)
                }
            })
            .collect();
        Ok(cf::CfRegion {
            values,
            shape: region.shape,
            missing,
        })
    }

    pub(crate) fn integer_missing_mask(
        &self,
        path: &str,
        start: &[usize],
        count: &[usize],
    ) -> Result<Option<Vec<bool>>> {
        if self.derived_recipe(path).is_some() {
            return Ok(None);
        }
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
        Ok(match self.backend()? {
            BackendRef::Hdf5(file) => {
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
            BackendRef::ClassicNetcdf(file) => {
                let variable = file.variable(path.trim_start_matches('/')).map_err(error)?;
                match variable.dtype() {
                    NcType::Int64 => nc_mask!(file, variable, i64),
                    NcType::UInt64 => nc_mask!(file, variable, u64),
                    _ => None,
                }
            }
            BackendRef::Prisma(product) => product.integer_missing_mask(path, start, count)?,
            BackendRef::Enmap(_) | BackendRef::Envi(_) | BackendRef::GeoTiff(_) => None,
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

    /// Read matching virtual geographic latitude and longitude raster regions.
    ///
    /// The result matches two `masked_region_with_encoding` calls. When both
    /// paths are the virtual latitude/longitude pair of one raster catalog, the
    /// backend evaluates the georeference once per pixel or corner and returns
    /// both arrays from that traversal.
    pub fn geographic_coordinate_pair(
        &self,
        latitude_path: &str,
        longitude_path: &str,
        start: &[usize],
        count: &[usize],
        encoding: ValueEncoding,
    ) -> Result<(Region, Region)> {
        let paired = match self.backend()? {
            BackendRef::Enmap(archive) => {
                archive.read_geographic_pair(latitude_path, longitude_path, start, count)
            }
            BackendRef::Envi(raster) => {
                raster.read_geographic_pair(latitude_path, longitude_path, start, count)
            }
            BackendRef::GeoTiff(raster) => {
                raster.read_geographic_pair(latitude_path, longitude_path, start, count)
            }
            BackendRef::Prisma(product) => {
                product.read_geographic_pair(latitude_path, longitude_path, start, count)
            }
            BackendRef::Hdf5(_) | BackendRef::ClassicNetcdf(_) => None,
        };
        if let Some(paired) = paired {
            let (mut latitude, mut longitude) = paired?;
            for region in [&mut latitude, &mut longitude] {
                if region.missing.is_none() {
                    region.missing = Some(vec![false; region.data.len()]);
                }
            }
            return Ok((latitude, longitude));
        }
        Ok((
            self.masked_region_with_encoding(latitude_path, start, count, encoding)?,
            self.masked_region_with_encoding(longitude_path, start, count, encoding)?,
        ))
    }

    /// Ask an estimated-geometry backend whether an entire native source block
    /// has usable bounds before replacing it with one display quadrilateral.
    /// Native bounds without such a backend policy return true; this is not a
    /// general topology certificate for arbitrary stored polygons.
    pub fn geographic_footprint_block_is_valid(
        &self,
        latitude_bounds: &str,
        longitude_bounds: &str,
        start: &[usize],
        count: &[usize],
    ) -> Result<bool> {
        match &self.inner {
            Backend::Prisma(product) => product
                .bounds_block_is_valid(latitude_bounds, longitude_bounds, start, count)
                .unwrap_or(Ok(true)),
            _ => Ok(true),
        }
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
        if let Some(recipe) = self.derived_recipe(path) {
            return self.derived_region(&recipe, start, count);
        }
        if start.len() != count.len() || count.is_empty() || count.iter().any(|&n| n == 0) {
            return Err(error("invalid region dimensions"));
        }
        let shape = match self.backend()? {
            BackendRef::Hdf5(file) => self.region_h5_dataset(file, path)?.shape(),
            BackendRef::ClassicNetcdf(file) => file
                .variable(path.trim_start_matches('/'))
                .map_err(error)?
                .shape()
                .iter()
                .map(|&n| n as usize)
                .collect(),
            BackendRef::Enmap(archive) => archive.dataset_info(path)?.shape,
            BackendRef::Prisma(product) => product.dataset_info(path)?.shape,
            BackendRef::Envi(raster) => raster.dataset_info(path)?.shape,
            BackendRef::GeoTiff(raster) => raster.dataset_info(path)?.shape,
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
                .is_none_or(|n| n > REGION_VALUE_LIMIT)
        {
            return Err(error(format!(
                "region exceeds dataset bounds or {} values",
                REGION_VALUE_LIMIT
            )));
        }
        let (data, fill_value, missing) = match self.backend()? {
            BackendRef::Hdf5(file) => {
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
                (data, fill_value, None)
            }
            BackendRef::ClassicNetcdf(file) => {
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
                (data, fill_value, None)
            }
            BackendRef::Enmap(archive) => {
                let region = archive.read_region(path, start, count)?;
                (region.data, region.fill_value, region.missing)
            }
            BackendRef::Prisma(product) => {
                let region = product.read_region(path, start, count)?;
                (region.data, region.fill_value, region.missing)
            }
            BackendRef::Envi(raster) => {
                let region = raster.read_region(path, start, count)?;
                (region.data, region.fill_value, region.missing)
            }
            BackendRef::GeoTiff(raster) => {
                let region = raster.read_region(path, start, count)?;
                (region.data, region.fill_value, region.missing)
            }
        };
        let mut region = Region {
            data,
            shape: count.to_vec(),
            fill_value,
            missing,
        };
        if encoding == ValueEncoding::Physical {
            self.numeric_metadata(path)?
                .apply(&mut region, start, encoding, false);
        }
        Ok(region)
    }
    pub fn open(path: &Path) -> Result<Self> {
        Self::open_with_options(path, OpenOptions::default())
    }
    pub fn open_with_options(path: &Path, options: OpenOptions) -> Result<Self> {
        Self::open_impl(path, options, true)
    }

    pub(crate) fn open_native(path: &Path, options: OpenOptions) -> Result<Self> {
        Self::open_impl(path, options, false)
    }

    fn open_impl(path: &Path, options: OpenOptions, products: bool) -> Result<Self> {
        if options.max_depth == 0 || options.max_objects == 0 {
            return Err(error("tree limits must be positive"));
        }
        let source_path = canonical_path(path);
        let name = path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned();
        // Keep enough decoded chunks for repeated slices through multi-time products.
        let mut hdf5_builder = H5File::with_options();
        let chunk_cache = if products {
            16 * 1024 * 1024
        } else {
            // This private native-open path belongs to the PRISMA adapter.
            // Bound user overrides while admitting its whole-cube chunks.
            options
                .products
                .prisma_chunk_cache
                .clamp(1, PRISMA_CHUNK_CACHE_LIMIT)
        };
        hdf5_builder.with_fapl(|fapl| fapl.chunk_cache(521, chunk_cache, 0.75));
        let prisma = if products {
            PrismaProduct::open_if_supported(&source_path, &options)?
        } else {
            None
        };
        let (inner, netcdf_metadata, format, children, source_paths) = if let Some(product) = prisma
        {
            let children = product.tree_children(&options)?;
            (
                Backend::Prisma(Box::new(product)),
                None,
                FileFormat::Prisma,
                children,
                vec![source_path.clone()],
            )
        } else if path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("zip"))
        {
            let source_paths = vec![source_path.clone()];
            let archive = shared_prepared_source(&source_paths, || EnmapArchive::open(path))?;
            let children = archive.tree_children_with_quality(options.products.enmap_show_quality);
            (
                Backend::Enmap(archive),
                None,
                FileFormat::Enmap,
                children,
                source_paths,
            )
        } else if envi::is_envi_path(path) {
            let source_paths = envi::source_paths(path)?;
            let raster = shared_prepared_source(&source_paths, || EnviRaster::open(path))?;
            let children = raster.tree_children();
            (
                Backend::Envi(raster),
                None,
                FileFormat::Envi,
                children,
                source_paths,
            )
        } else if geotiff::looks_like_geotiff(path) {
            let source_paths = vec![source_path.clone()];
            let raster = shared_prepared_source(&source_paths, || GeoTiffRaster::open(path))?;
            let children = raster.tree_children();
            (
                Backend::GeoTiff(raster),
                None,
                FileFormat::GeoTiff,
                children,
                source_paths,
            )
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
            let children = children(&root, "/", 0, &mut count, &options)?;
            (
                Backend::Hdf5(hdf5),
                netcdf_metadata,
                format,
                children,
                vec![source_path.clone()],
            )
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
            (
                Backend::ClassicNetcdf(nc),
                None,
                format,
                entries,
                vec![source_path.clone()],
            )
        };
        let mut file = Self {
            derived: Vec::new(),
            derived_plan_cache: RefCell::new(None),
            derived_groups: Default::default(),
            inner,
            source_path,
            source_paths,
            region_datasets: RefCell::new(Vec::new()),
            spatial_signatures: RefCell::new(HashMap::new()),
            spatial_compatibility: RefCell::new(HashMap::new()),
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
        };
        if let Some(defaults) = options.spectral {
            file.add_spectral_views(defaults)?;
        }
        Ok(file)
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
        if let Some(recipe) = self.derived_recipe(path) {
            let info = self.derived_info(&recipe)?;
            if info.elements > limit as u128 {
                return Err(error("Derived dataset exceeds the requested value limit"));
            }
            let region = self.derived_region(&recipe, &vec![0; info.shape.len()], &info.shape)?;
            return Ok(Values {
                data: region.data,
                fill_value: region.fill_value,
            });
        }
        let mut values = match self.backend()? {
            BackendRef::Hdf5(file) => {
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
            BackendRef::ClassicNetcdf(file) => {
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
            BackendRef::Enmap(archive) => {
                let region = archive.values(path, limit)?;
                Ok(Values {
                    data: region.data,
                    fill_value: region.fill_value,
                })
            }
            BackendRef::Prisma(product) => product.values(path, limit),
            BackendRef::Envi(raster) => {
                let region = raster.values(path, limit)?;
                Ok(Values {
                    data: region.data,
                    fill_value: region.fill_value,
                })
            }
            BackendRef::GeoTiff(raster) => {
                let region = raster.values(path, limit)?;
                Ok(Values {
                    data: region.data,
                    fill_value: region.fill_value,
                })
            }
        }?;
        if encoding == ValueEncoding::Physical {
            let metadata = self.numeric_metadata(path)?;
            let band_stride = if metadata.has_band_packing() {
                let shape = self.dataset_info(path)?.shape;
                (shape.len() == 3).then(|| shape[1].saturating_mul(shape[2]).max(1))
            } else {
                None
            };
            for (index, value) in values.data.iter_mut().enumerate() {
                let band = band_stride.map_or(0, |stride| index / stride);
                *value = metadata.decode_at(*value, band, encoding);
            }
        }
        Ok(values)
    }
    /// Read one scalar dataset as display text, including string scalars.
    pub fn scalar_text(&self, path: &str) -> Result<String> {
        match self.backend()? {
            BackendRef::Hdf5(file) => {
                let dataset = self.region_h5_dataset(file, path)?;
                read_h5_scalar_text(&dataset)
            }
            BackendRef::Prisma(product) => product.raw.scalar_text(path),
            BackendRef::ClassicNetcdf(file) => read_netcdf_scalar_text(file, path),
            BackendRef::Enmap(_) | BackendRef::Envi(_) | BackendRef::GeoTiff(_) => {
                Err(error("Raster datasets do not contain text values"))
            }
        }
    }
    /// Read textual dataset values for table display.
    pub fn text_values(&self, path: &str, limit: usize) -> Result<Vec<String>> {
        match self.backend()? {
            BackendRef::Hdf5(file) => {
                let dataset = self.region_h5_dataset(file, path)?;
                read_h5_text_values(&dataset, limit)
            }
            BackendRef::Prisma(product) => product.raw.text_values(path, limit),
            BackendRef::ClassicNetcdf(file) => read_netcdf_text_values(file, path, limit),
            BackendRef::Enmap(_) | BackendRef::Envi(_) | BackendRef::GeoTiff(_) => {
                Err(error("Raster datasets do not contain text values"))
            }
        }
    }
}

#[cfg(test)]
mod prepared_source_tests {
    use super::*;
    use crate::TempWorkspace;
    use std::sync::Arc;
    use tiff::encoder::{colortype::Gray8, TiffEncoder};

    fn write_gray_tiff(path: &Path, width: u32, height: u32, pixels: &[u8]) {
        let mut encoder = TiffEncoder::new(std::fs::File::create(path).unwrap()).unwrap();
        let image = encoder.new_image::<Gray8>(width, height).unwrap();
        image.write_data(pixels).unwrap();
    }

    #[test]
    fn worker_opens_share_prepared_envi_and_geotiff_backends() {
        let workspace = TempWorkspace::new("prepared-file-backends").unwrap();
        let envi_header = workspace.path().join("scene.hdr");
        let envi_data = workspace.path().join("scene.bsq");
        std::fs::write(
            &envi_header,
            "ENVI\nsamples = 2\nlines = 1\nbands = 1\ndata type = 1\ninterleave = bsq\nbyte order = 0\n",
        )
        .unwrap();
        std::fs::write(&envi_data, [1_u8, 2]).unwrap();
        let geotiff = workspace.path().join("scene.tif");
        write_gray_tiff(&geotiff, 2, 1, &[3, 4]);
        let options = OpenOptions {
            products: Default::default(),
            spectral: None,
            max_depth: 1,
            max_objects: 1,
        };

        let first_envi = File::open(&envi_data).unwrap();
        let second_envi = File::open_with_options(&envi_data, options.clone()).unwrap();
        let (first_arc, second_arc) = match (&first_envi.inner, &second_envi.inner) {
            (Backend::Envi(first), Backend::Envi(second)) => (first, second),
            _ => panic!("expected ENVI backends"),
        };
        assert!(Arc::ptr_eq(first_arc, second_arc));
        assert_eq!(
            second_envi.values("/scene/data", 2).unwrap().data,
            [1.0, 2.0]
        );

        let first_geotiff = File::open(&geotiff).unwrap();
        let second_geotiff = File::open_with_options(&geotiff, options).unwrap();
        let (first_arc, second_arc) = match (&first_geotiff.inner, &second_geotiff.inner) {
            (Backend::GeoTiff(first), Backend::GeoTiff(second)) => (first, second),
            _ => panic!("expected GeoTIFF backends"),
        };
        assert!(Arc::ptr_eq(first_arc, second_arc));
        assert_eq!(
            second_geotiff.values("/scene/data", 2).unwrap().data,
            [3.0, 4.0]
        );
    }

    #[test]
    fn source_change_invalidates_prepared_geotiff_backend() {
        let workspace = TempWorkspace::new("prepared-file-invalidation").unwrap();
        let path = workspace.path().join("scene.tif");
        write_gray_tiff(&path, 1, 1, &[5]);

        let first = File::open(&path).unwrap();
        write_gray_tiff(&path, 2, 1, &[6, 7]);
        let second = File::open(&path).unwrap();
        let (first_arc, second_arc) = match (&first.inner, &second.inner) {
            (Backend::GeoTiff(first), Backend::GeoTiff(second)) => (first, second),
            _ => panic!("expected GeoTIFF backends"),
        };
        assert!(!Arc::ptr_eq(first_arc, second_arc));
        assert_eq!(first.values("/scene/data", 1).unwrap().data, [5.0]);
        assert_eq!(second.values("/scene/data", 2).unwrap().data, [6.0, 7.0]);
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_sources_share_backends_with_canonical_names() {
        let workspace = TempWorkspace::new("prepared-file-aliases").unwrap();

        let real_tiff = workspace.path().join("real.tif");
        let alias_tiff = workspace.path().join("alias.tif");
        write_gray_tiff(&real_tiff, 2, 1, &[7, 8]);
        std::os::unix::fs::symlink(&real_tiff, &alias_tiff).unwrap();

        let first_tiff = File::open(&alias_tiff).unwrap();
        let second_tiff = File::open(&real_tiff).unwrap();
        let (first_arc, second_arc) = match (&first_tiff.inner, &second_tiff.inner) {
            (Backend::GeoTiff(first), Backend::GeoTiff(second)) => (first, second),
            _ => panic!("expected GeoTIFF backends"),
        };
        assert!(Arc::ptr_eq(first_arc, second_arc));
        assert_eq!(first_tiff.tree.children[0].path, "/real");
        assert_eq!(second_tiff.tree.children[0].path, "/real");
        assert_eq!(
            second_tiff.values("/real/data", 2).unwrap().data,
            [7.0, 8.0]
        );

        let real_header = workspace.path().join("real.hdr");
        let real_data = workspace.path().join("real.bsq");
        let alias_header = workspace.path().join("alias.hdr");
        let alias_data = workspace.path().join("alias.bsq");
        std::fs::write(
            &real_header,
            "ENVI\nsamples = 2\nlines = 1\nbands = 1\ndata type = 1\ninterleave = bsq\nbyte order = 0\n",
        )
        .unwrap();
        std::fs::write(&real_data, [9_u8, 10]).unwrap();
        std::os::unix::fs::symlink(&real_header, &alias_header).unwrap();
        std::os::unix::fs::symlink(&real_data, &alias_data).unwrap();

        let first_envi = File::open(&alias_data).unwrap();
        let second_envi = File::open(&real_data).unwrap();
        let (first_arc, second_arc) = match (&first_envi.inner, &second_envi.inner) {
            (Backend::Envi(first), Backend::Envi(second)) => (first, second),
            _ => panic!("expected ENVI backends"),
        };
        assert!(Arc::ptr_eq(first_arc, second_arc));
        assert_eq!(first_envi.tree.children[0].path, "/real");
        assert_eq!(second_envi.tree.children[0].path, "/real");
        assert_eq!(
            second_envi.values("/real/data", 2).unwrap().data,
            [9.0, 10.0]
        );
    }
}
