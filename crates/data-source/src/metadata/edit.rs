use super::*;

pub fn validate_attribute_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.contains('/') || name.contains('\0') {
        Err("Attribute name must be nonempty and contain no slash".into())
    } else {
        Ok(())
    }
}

pub fn netcdf_protected_attribute(name: &str) -> bool {
    matches!(name, "scale_factor" | "add_offset" | "calendar")
}

pub fn validate_metadata_edit(
    file_path: &Path,
    object_path: &str,
    edit: &MetadataEdit,
) -> Result<(), String> {
    validate_attribute_name(&edit.name)?;
    let snapshot = inspect_metadata(file_path, object_path)?;
    let current = snapshot
        .attributes
        .iter()
        .find(|attr| attr.name == edit.name);
    if current.map(|attr| attr.value.as_str()) != edit.expected.as_deref() {
        return Err("Attribute changed on disk; reload metadata before applying".into());
    }
    if current.is_some_and(|attr| {
        !attr.editable || attr.kind != edit.kind || attr.shape.is_empty() == edit.array
    }) {
        return Err(current
            .and_then(|attribute| attribute.read_only_reason.clone())
            .unwrap_or_else(|| {
                "Existing attribute type or shape cannot be changed in place".into()
            }));
    }
    let expected_len = current
        .filter(|attr| !attr.shape.is_empty())
        .map(|attr| shape_len(&attr.shape))
        .transpose()?;
    let parsed = parsed_values(edit.kind, &edit.value, edit.array, expected_len)?;
    if let Some(fixed) = current.and_then(|attribute| attribute.fixed_string) {
        let NcValue::Str(value) = parsed else {
            return Err("Fixed-length text attributes require a scalar text value".into());
        };
        fixed.validate_value(&value)?;
    }
    if matches!(edit.name.as_str(), "_FillValue" | "missing_value") {
        if snapshot.dataset_kind.is_none() {
            return Err(format!("{} can only be edited on a dataset", edit.name));
        }
        if edit.name == "_FillValue" && edit.array {
            return Err("_FillValue must be a scalar attribute".into());
        }
        if !edit.kind.is_numeric() {
            return Err(format!("{} must be a numeric value", edit.name));
        }
        if snapshot.dataset_kind != Some(edit.kind) {
            return Err(format!(
                "{} must have the dataset's numeric type",
                edit.name
            ));
        }
    }
    if snapshot.format != MetadataFormat::Hdf5 {
        if matches!(
            edit.name.as_str(),
            "DIMENSION_LIST" | "REFERENCE_LIST" | "CLASS" | "NAME" | "_NCProperties"
        ) || edit.name.starts_with("_Netcdf4")
        {
            return Err("NetCDF manages this HDF5 attribute internally".into());
        }
        if netcdf_protected_attribute(&edit.name) {
            return Err("This NetCDF convention attribute needs a dedicated editor; use ordinary HDF5 mode only for raw edits".into());
        }
        if matches!(edit.name.as_str(), "units" | "standard_name")
            && (edit.kind != MetadataKind::Text || edit.value.trim().is_empty())
        {
            return Err("This NetCDF convention attribute requires nonempty text".into());
        }
        if edit.name == "coordinates" {
            let names = edit.value.split_whitespace().collect::<Vec<_>>();
            let lat = names
                .iter()
                .copied()
                .filter(|name| {
                    snapshot
                        .latitude_candidates
                        .iter()
                        .any(|p| p.rsplit('/').next() == Some(*name))
                })
                .collect::<Vec<_>>();
            let lon = names
                .iter()
                .copied()
                .filter(|name| {
                    snapshot
                        .longitude_candidates
                        .iter()
                        .any(|p| p.rsplit('/').next() == Some(*name))
                })
                .collect::<Vec<_>>();
            let parent = object_path
                .rsplit_once('/')
                .map_or("", |(parent, _)| parent);
            let nc = netcdf::open(file_path).map_err(|e| e.to_string())?;
            let valid = lat.len() == 1
                && lon.len() == 1
                && names.len() >= 2
                && names.iter().all(|name| {
                    nc.variable(format!("{parent}/{name}").trim_start_matches('/'))
                        .is_some()
                })
                && valid_netcdf_coordinate_pair(file_path, object_path, lat[0], lon[0])?;
            if !valid {
                return Err("Choose compatible latitude and longitude variables".into());
            }
            if edit.kind != MetadataKind::Text {
                return Err("coordinates must be text".into());
            }
        }
        if edit.name == "axis" {
            if edit.kind != MetadataKind::Text || edit.array {
                return Err("axis must be nonempty text".into());
            }
            if !matches!(edit.value.trim(), "X" | "Y" | "Z" | "T") {
                return Err("axis must be X, Y, Z, or T".into());
            }
        }
        if matches!(edit.name.as_str(), "bounds" | "grid_mapping") {
            if edit.kind != MetadataKind::Text || edit.array {
                return Err(format!("{} must name one variable", edit.name));
            }
            let names = edit.value.split_whitespace().collect::<Vec<_>>();
            if names.len() != 1 {
                return Err(format!("{} must name exactly one variable", edit.name));
            }
            let nc = netcdf::open(file_path).map_err(|e| e.to_string())?;
            let data = nc
                .variable(object_path.trim_start_matches('/'))
                .ok_or_else(|| format!("{} can only be edited on a variable", edit.name))?;
            let target_path = crate::cf::resolve_reference(object_path, names[0], |path| {
                nc.variable(path.trim_start_matches('/')).is_some()
            })?;
            let target = nc
                .variable(target_path.trim_start_matches('/'))
                .ok_or_else(|| format!("{} references missing variable {}", edit.name, names[0]))?;
            if edit.name == "bounds" {
                let data_dims = data
                    .dimensions()
                    .iter()
                    .map(netcdf::Dimension::len)
                    .collect::<Vec<_>>();
                let target_dims = target
                    .dimensions()
                    .iter()
                    .map(netcdf::Dimension::len)
                    .collect::<Vec<_>>();
                let identities = crate::cf::dimensions::variable_dimensions(
                    file_path,
                    &[object_path.to_owned(), target_path.clone()],
                )?;
                let source_ids = &identities[&format!("/{}", object_path.trim_start_matches('/'))];
                let target_ids = &identities[&target_path];
                let numeric = matches!(
                    target.vartype(),
                    netcdf::types::NcVariableType::Int(_) | netcdf::types::NcVariableType::Float(_)
                );
                let valid = numeric
                    && crate::cf::bounds_shape_valid(&data_dims, &target_dims)
                    && target_ids[..source_ids.len()] == *source_ids;
                if !valid {
                    return Err(
                        "bounds must be numeric, share the coordinate's dimension identities, and add two endpoints for a 1D coordinate or at least three vertices for a multidimensional coordinate"
                            .into(),
                    );
                }
            } else if !target.dimensions().is_empty() {
                return Err("grid_mapping must reference a scalar variable".into());
            }
        }
    }
    Ok(())
}

pub fn validate_metadata_delete(
    file_path: &Path,
    object_path: &str,
    deletion: &MetadataDelete,
) -> Result<(), String> {
    validate_attribute_name(&deletion.name)?;
    let snapshot = inspect_metadata(file_path, object_path)?;
    let current = snapshot
        .attributes
        .iter()
        .find(|attribute| attribute.name == deletion.name)
        .ok_or_else(|| "Attribute no longer exists; reload metadata before deleting".to_owned())?;
    if current.value != deletion.expected {
        return Err("Attribute changed on disk; reload metadata before deleting".into());
    }
    if !current.editable {
        return Err(current
            .read_only_reason
            .clone()
            .unwrap_or_else(|| "This attribute is read-only".into()));
    }
    if snapshot.format != MetadataFormat::Hdf5 && netcdf_protected_attribute(&deletion.name) {
        return Err("This NetCDF convention attribute needs a dedicated editor".into());
    }
    Ok(())
}

pub fn netcdf_status(code: i32, action: &str) -> Result<(), String> {
    if code == netcdf_sys::NC_NOERR {
        return Ok(());
    }
    let message = unsafe { CStr::from_ptr(netcdf_sys::nc_strerror(code)) };
    Err(format!("{action}: {}", message.to_string_lossy()))
}

pub fn delete_netcdf_attribute(
    file_path: &Path,
    object_path: &str,
    attribute_name: &str,
    classic: bool,
) -> Result<(), String> {
    let path = CString::new(
        file_path
            .to_str()
            .ok_or_else(|| "NetCDF file path is not valid UTF-8".to_owned())?,
    )
    .map_err(|e| e.to_string())?;
    let attribute = CString::new(attribute_name).map_err(|e| e.to_string())?;
    let mut segments = object_path
        .trim_matches('/')
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect::<Vec<_>>();
    let leaf = segments.pop();
    let groups = segments
        .into_iter()
        .map(CString::new)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    let leaf = leaf
        .map(CString::new)
        .transpose()
        .map_err(|e| e.to_string())?;

    let _lock = netcdf_sys::libnetcdf_lock.lock();
    let mut ncid = 0;
    netcdf_status(
        unsafe { netcdf_sys::nc_open(path.as_ptr(), netcdf_sys::NC_WRITE, &mut ncid) },
        "Could not open NetCDF file for attribute deletion",
    )?;
    let result = (|| {
        let mut object_ncid = ncid;
        for group in groups {
            let mut group_ncid = 0;
            netcdf_status(
                unsafe { netcdf_sys::nc_inq_ncid(object_ncid, group.as_ptr(), &mut group_ncid) },
                "Could not locate NetCDF group",
            )?;
            object_ncid = group_ncid;
        }
        let varid = if let Some(leaf) = leaf {
            let mut varid = 0;
            if unsafe { netcdf_sys::nc_inq_varid(object_ncid, leaf.as_ptr(), &mut varid) }
                == netcdf_sys::NC_NOERR
            {
                varid
            } else {
                let mut group_ncid = 0;
                netcdf_status(
                    unsafe { netcdf_sys::nc_inq_ncid(object_ncid, leaf.as_ptr(), &mut group_ncid) },
                    "Could not locate NetCDF variable or group",
                )?;
                object_ncid = group_ncid;
                netcdf_sys::NC_GLOBAL
            }
        } else {
            netcdf_sys::NC_GLOBAL
        };
        if classic {
            netcdf_status(
                unsafe { netcdf_sys::nc_redef(ncid) },
                "Could not enter NetCDF define mode",
            )?;
        }
        netcdf_status(
            unsafe { netcdf_sys::nc_del_att(object_ncid, varid, attribute.as_ptr()) },
            "Could not delete NetCDF attribute",
        )?;
        if classic {
            netcdf_status(
                unsafe { netcdf_sys::nc_enddef(ncid) },
                "Could not leave NetCDF define mode",
            )?;
        }
        netcdf_status(
            unsafe { netcdf_sys::nc_sync(ncid) },
            "Could not sync NetCDF file",
        )
    })();
    let close = netcdf_status(
        unsafe { netcdf_sys::nc_close(ncid) },
        "Could not close NetCDF file",
    );
    result.and(close)
}

pub fn apply_metadata_delete(
    file_path: &Path,
    object_path: &str,
    deletion: &MetadataDelete,
) -> Result<(), String> {
    validate_metadata_delete(file_path, object_path, deletion)?;
    let format = inspect_metadata(file_path, object_path)?.format;
    match format {
        MetadataFormat::Hdf5 => {
            let file = WritableFile::open(file_path).map_err(|e| e.to_string())?;
            h5_location(&file, object_path, |location| {
                location
                    .delete_attr(&deletion.name)
                    .map_err(|e| e.to_string())
            })?;
            file.flush().map_err(|e| e.to_string())?;
        }
        MetadataFormat::Netcdf4 | MetadataFormat::NetcdfClassic => delete_netcdf_attribute(
            file_path,
            object_path,
            &deletion.name,
            format == MetadataFormat::NetcdfClassic,
        )?,
    }
    Ok(())
}

pub fn write_netcdf_attribute(
    file: &mut netcdf::FileMut,
    object_path: &str,
    edit: &MetadataEdit,
) -> Result<(), String> {
    let value = parsed_values(edit.kind, &edit.value, edit.array, None)?;
    if object_path == "/" {
        file.add_attribute(&edit.name, value)
            .map_err(|e| e.to_string())?;
    } else if let Some(mut variable) = file.variable_mut(object_path.trim_start_matches('/')) {
        variable
            .put_attribute(&edit.name, value)
            .map_err(|e| e.to_string())?;
    } else {
        let mut group = file
            .group_mut(object_path.trim_start_matches('/'))
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Metadata group is no longer available".to_owned())?;
        group
            .add_attribute(&edit.name, value)
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn apply_metadata_edit(
    file_path: &Path,
    object_path: &str,
    edit: &MetadataEdit,
) -> Result<(), String> {
    validate_metadata_edit(file_path, object_path, edit)?;
    let format = inspect_metadata(file_path, object_path)?.format;
    if matches!(edit.name.as_str(), "_FillValue" | "missing_value") {
        let old = edit
            .expected
            .as_deref()
            .map(|value| parsed_markers(edit.kind, value, edit.array))
            .transpose()?;
        let new = parsed_markers(edit.kind, &edit.value, edit.array)?;
        if old.as_ref().is_some_and(|old| old.len() != new.len()) {
            return Err("Missing marker and replacement counts must match".into());
        }
        match format {
            MetadataFormat::Hdf5 | MetadataFormat::Netcdf4 => {
                if format == MetadataFormat::Netcdf4 && edit.name == "missing_value" {
                    let mut file = netcdf::append(file_path).map_err(|e| e.to_string())?;
                    write_netcdf_attribute(&mut file, object_path, edit)?;
                    file.sync().map_err(|e| e.to_string())?;
                    drop(file);
                    if let Some(old) = old {
                        let file = WritableFile::open(file_path).map_err(|e| e.to_string())?;
                        let dataset = file.dataset(object_path).map_err(|e| e.to_string())?;
                        rewrite_h5_markers(&dataset, &old, &new)?;
                        file.flush().map_err(|e| e.to_string())?;
                    }
                } else {
                    let file = WritableFile::open(file_path).map_err(|e| e.to_string())?;
                    let dataset = file.dataset(object_path).map_err(|e| e.to_string())?;
                    write_h5(&dataset, edit)?;
                    if let Some(old) = old {
                        rewrite_h5_markers(&dataset, &old, &new)?;
                    }
                    file.flush().map_err(|e| e.to_string())?;
                }
            }
            MetadataFormat::NetcdfClassic => {
                let mut file = netcdf::append(file_path).map_err(|e| e.to_string())?;
                file.redef().map_err(|e| e.to_string())?;
                write_netcdf_attribute(&mut file, object_path, edit)?;
                file.enddef().map_err(|e| e.to_string())?;
                if let Some(old) = old {
                    rewrite_netcdf_markers(
                        &mut file,
                        object_path.trim_start_matches('/'),
                        &old,
                        &new,
                    )?;
                }
                file.sync().map_err(|e| e.to_string())?;
            }
        }
        return Ok(());
    }
    match format {
        MetadataFormat::Hdf5 => {
            let file = WritableFile::open(file_path).map_err(|e| e.to_string())?;
            h5_location(&file, object_path, |location| write_h5(location, edit))?;
            file.flush().map_err(|e| e.to_string())?;
        }
        MetadataFormat::Netcdf4 | MetadataFormat::NetcdfClassic => {
            let mut file = netcdf::append(file_path).map_err(|e| e.to_string())?;
            if format == MetadataFormat::NetcdfClassic {
                file.redef().map_err(|e| e.to_string())?;
            }
            write_netcdf_attribute(&mut file, object_path, edit)?;
            if format == MetadataFormat::NetcdfClassic {
                file.enddef().map_err(|e| e.to_string())?;
            }
            file.sync().map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

pub fn attribute_snapshot_matches(
    current: &MetadataAttribute,
    expected: &MetadataAttribute,
) -> bool {
    current.value == expected.value
        && current.kind == expected.kind
        && current.shape == expected.shape
        && current.fixed_string == expected.fixed_string
        && current.editable == expected.editable
}

pub fn netcdf_managed_attribute(name: &str) -> bool {
    matches!(
        name,
        "DIMENSION_LIST"
            | "REFERENCE_LIST"
            | "CLASS"
            | "NAME"
            | "_NCProperties"
            | "coordinates"
            | "bounds"
            | "grid_mapping"
            | "axis"
    ) || name.starts_with("_Netcdf4")
}

pub fn attribute_copy_restriction(
    format: MetadataFormat,
    attribute: &MetadataAttribute,
) -> Option<String> {
    if !attribute.editable {
        return Some(
            attribute
                .read_only_reason
                .clone()
                .unwrap_or_else(|| "This attribute type cannot be copied safely.".into()),
        );
    }
    if matches!(attribute.name.as_str(), "_FillValue" | "missing_value") {
        return Some(format!(
            "{} is not copied individually because changing it can rewrite dataset values. Use whole-object replacement instead.",
            attribute.name
        ));
    }
    if attribute.fixed_string.is_some() {
        return Some(
            "Fixed-length text attributes can be edited but are not copied individually yet."
                .into(),
        );
    }
    if format != MetadataFormat::Hdf5 {
        if netcdf_managed_attribute(&attribute.name) {
            return Some(
                "NetCDF manages this attribute or it references other variables; use the metadata editor instead."
                    .into(),
            );
        }
        if netcdf_protected_attribute(&attribute.name) {
            return Some(
                "This NetCDF convention attribute needs a dedicated editor and is not copied individually."
                    .into(),
            );
        }
        if matches!(attribute.name.as_str(), "units" | "standard_name")
            && (attribute.kind != MetadataKind::Text || attribute.value.trim().is_empty())
        {
            return Some(format!(
                "{} requires nonempty text in NetCDF files.",
                attribute.name
            ));
        }
    }
    None
}
