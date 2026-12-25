//! Metadata-preserving scientific operations; unsupported relationships fail closed.
use super::*;
use crate::{ComparisonMode, File, ValueEncoding};
use hdf5_metno::{types::VarLenUnicode, Location};
use std::str::FromStr;

pub(super) fn text(location: &Location, name: &str, value: &str) -> Result<(), String> {
    location
        .new_attr::<VarLenUnicode>()
        .create(name)
        .and_then(|a| {
            a.write_scalar(
                &VarLenUnicode::from_str(value)
                    .map_err(|e| hdf5_metno::Error::from(e.to_string()))?,
            )
        })
        .map_err(|e| e.to_string())
}

fn copy_attributes(source: &Dataset, target: &Dataset, omit: &[&str]) -> Result<(), String> {
    crate::file_operations::copy_h5_attributes_filtered(source, target, |name| {
        !name.starts_with("H5Jive_")
            && !omit.contains(&name)
            && ![
                "DIMENSION_LIST",
                "REFERENCE_LIST",
                "CLASS",
                "NAME",
                "DIMENSION_LABELS",
                "_Netcdf4Dimid",
                "_Netcdf4Coordinates",
                "_NCProperties",
                "actual_range",
                "dimensions",
                "coordinates",
                "bounds",
            ]
            .contains(&name)
    })
    .map_err(|e| e.to_string())
}

fn reject_relationships(
    reader: &File,
    path: &str,
    allowed_coordinates: &[String],
    allow_bounds: bool,
) -> Result<(), String> {
    let attrs = reader.attributes(path).map_err(|e| e.to_string())?;
    for attr in attrs {
        if [
            "grid_mapping",
            "ancillary_variables",
            "cell_measures",
            "formula_terms",
            "climatology",
            "mesh",
            "geometry",
        ]
        .contains(&attr.name.as_str())
            || (attr.name == "bounds" && !allow_bounds)
        {
            return Err(format!("Scientific dataset operation cannot preserve {} on {path}; use subset export or explicitly select raw index output",attr.name));
        }
        if attr.name == "coordinates" {
            for token in attr.value.split_whitespace() {
                let resolved =
                    crate::cf::resolve_reference(path, token, |p| reader.dataset_info(p).is_ok())?;
                if !allowed_coordinates.contains(&resolved) {
                    return Err("Scientific dataset operations support one-dimensional axis coordinates only; use subset export or raw index output for auxiliary coordinates".into());
                }
            }
        }
    }
    Ok(())
}

pub(super) fn metadata(
    stage: &hdf5_metno::File,
    source: &Dataset,
    target: &Dataset,
    reader: &File,
    request: &DatasetOperationRequest,
    ranges: &[AxisRange],
) -> Result<Option<String>, String> {
    provenance(target, request, ranges)?;
    if request.mode == ComparisonMode::Index {
        text(
            target,
            "H5Jive_interpretation",
            "raw array; coordinate, unit and quantity compatibility unverified",
        )?;
        return Ok(None);
    }
    let slicing = request.operation == DatasetOperation::Slice;
    let axes = reader
        .coordinate_axes(&request.left_path)
        .map_err(|e| e.to_string())?;
    let coordinates = axes
        .iter()
        .filter_map(|a| a.variable.clone())
        .collect::<Vec<_>>();
    reject_relationships(reader, &request.left_path, &coordinates, false)?;
    if slicing {
        copy_attributes(source, target, &[])?;
        if reader.format != crate::FileFormat::Hdf5 {
            netcdf_validity(source, target)?;
        }
    } else {
        for name in ["units"] {
            if let Some(value) = reader
                .attributes(&request.left_path)
                .map_err(|e| e.to_string())?
                .iter()
                .find(|a| a.name == name)
            {
                let units = match request.operation {
                    DatasetOperation::Ratio => "1".to_owned(),
                    DatasetOperation::Product => format!("({})*({})", value.value, value.value),
                    _ => value.value.clone(),
                };
                text(target, name, &units)?;
            }
        }
        text(
            target,
            "long_name",
            &format!("H5Jive {:?} result", request.operation),
        )?;
        target
            .new_attr::<f64>()
            .create("_FillValue")
            .and_then(|a| a.write_scalar(&f64::NAN))
            .map_err(|e| e.to_string())?;
    }
    if coordinates.is_empty() {
        return Ok(None);
    }
    if axes.iter().any(|a| a.variable.is_none()) {
        return Err("Scientific slicing requires all declared axis coordinates to be resolvable; choose raw index output for an unannotated slice".into());
    }
    let group_path = format!("{}_coordinates", target.name());
    let group = stage.create_group(&group_path).map_err(|e| e.to_string())?;
    let mut output_axes = Vec::new();
    for (index, axis) in axes.iter().enumerate() {
        let path = axis.variable.as_ref().unwrap();
        let original = source
            .file()
            .map_err(|e| e.to_string())?
            .dataset(path)
            .map_err(|e| e.to_string())?;
        if original.shape() != [axis.length] {
            return Err(
                "Scientific operations currently require one-dimensional axis coordinates".into(),
            );
        }
        reject_relationships(reader, path, &[], true)?;
        let descriptor = numeric_descriptor(&original)?;
        let range = ranges[index];
        let count = range.count(axis.length)?;
        let name = format!("axis_{index}");
        let destination = group
            .new_dataset_builder()
            .empty_as(&original.dtype().map_err(|e| e.to_string())?)
            .shape([count])
            .create(name.as_str())
            .map_err(|e| e.to_string())?;
        copy_coordinate(
            &original,
            &destination,
            &descriptor,
            &[range],
            &[count],
            request.chunk_elements,
        )?;
        copy_attributes(&original, &destination, &[])?;
        if reader.format != crate::FileFormat::Hdf5 {
            netcdf_validity(&original, &destination)?;
        }
        let new_path = format!("{group_path}/{name}");
        output_axes.push(new_path.clone());
        if let Some(bounds) = reader
            .attributes(path)
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|a| a.name == "bounds")
        {
            let bounds_path = crate::cf::resolve_reference(path, &bounds.value, |p| {
                reader.dataset_info(p).is_ok()
            })?;
            let bounds_source = source
                .file()
                .map_err(|e| e.to_string())?
                .dataset(&bounds_path)
                .map_err(|e| e.to_string())?;
            if bounds_source.shape() != [axis.length, 2] {
                return Err("Scientific operations support two-endpoint bounds on one-dimensional coordinates only".into());
            }
            reject_relationships(reader, &bounds_path, &[], false)?;
            let name = format!("axis_{index}_bounds");
            let dest = group
                .new_dataset_builder()
                .empty_as(&bounds_source.dtype().map_err(|e| e.to_string())?)
                .shape([count, 2])
                .create(name.as_str())
                .map_err(|e| e.to_string())?;
            let ranges = [
                range,
                AxisRange {
                    start: 0,
                    stop: 2,
                    step: 1,
                },
            ];
            copy_coordinate(
                &bounds_source,
                &dest,
                &numeric_descriptor(&bounds_source)?,
                &ranges,
                &[count, 2],
                request.chunk_elements,
            )?;
            copy_attributes(&bounds_source, &dest, &[])?;
            if reader.format != crate::FileFormat::Hdf5 {
                netcdf_validity(&bounds_source, &dest)?;
            }
            text(&destination, "bounds", &format!("{group_path}/{name}"))?;
            text(&dest, "dimensions", &format!("{new_path} vertex"))?;
        }
    }
    text(target, "dimensions", &output_axes.join(" "))?;
    text(target, "coordinates", &output_axes.join(" "))?;
    Ok(Some(group_path))
}

fn copy_coordinate(
    source: &Dataset,
    target: &Dataset,
    descriptor: &TypeDescriptor,
    ranges: &[AxisRange],
    shape: &[usize],
    budget: usize,
) -> Result<(), String> {
    crate::traversal::for_each_tile(
        shape,
        budget,
        "Coordinate size overflow",
        |offset, count| {
            copy_slice(
                source,
                target,
                descriptor,
                selection(ranges, offset, count, true),
                selection(ranges, offset, count, false),
            )?;
            Ok(true)
        },
    )
}

pub(super) fn calculate(
    reader: &File,
    right: &File,
    target: &Dataset,
    request: &DatasetOperationRequest,
    offset: &[usize],
    count: &[usize],
) -> Result<(), String> {
    let b = request
        .right
        .as_ref()
        .ok_or("Arithmetic needs a second operand")?;
    let a = reader
        .cf_region_with_encoding(&request.left_path, offset, count, request.encoding)
        .map_err(|e| e.to_string())?;
    let b_region = right
        .cf_region_with_encoding(&b.1, offset, count, request.encoding)
        .map_err(|e| e.to_string())?;
    // The mask is exact even when the displayed double would merge adjacent integers.
    for (file, path, missing) in [
        (&request.left_file, request.left_path.as_str(), &a.missing),
        (&b.0, b.1.as_str(), &b_region.missing),
    ] {
        let h5 = hdf5_metno::File::open(file).map_err(|e| e.to_string())?;
        let source = h5.dataset(path).map_err(|e| e.to_string())?;
        let descriptor = numeric_descriptor(&source)?;
        if matches!(
            descriptor,
            TypeDescriptor::Integer(IntSize::U8) | TypeDescriptor::Unsigned(IntSize::U8)
        ) {
            let ranges = source
                .shape()
                .into_iter()
                .map(|stop| AxisRange {
                    start: 0,
                    stop,
                    step: 1,
                })
                .collect::<Vec<_>>();
            for (value, missing) in read_integer(
                &source,
                &descriptor,
                selection(&ranges, offset, count, true),
            )?
            .into_iter()
            .zip(missing)
            {
                if !missing && (value as f64) as i128 != value {
                    return Err("Scientific floating arithmetic cannot represent a valid wide integer exactly; use exact stored index arithmetic or a raw slice".into());
                }
            }
        }
    }
    let values = a
        .values
        .into_iter()
        .zip(b_region.values)
        .zip(a.missing)
        .zip(b_region.missing)
        .map(|(((a, b), am), bm)| {
            if am || bm || !a.is_finite() || !b.is_finite() {
                return f64::NAN;
            }
            let result = match request.operation {
                DatasetOperation::Sum => a + b,
                DatasetOperation::Difference => a - b,
                DatasetOperation::Product => a * b,
                DatasetOperation::Ratio if b != 0. => a / b,
                _ => f64::NAN,
            };
            if result.is_finite() {
                result
            } else {
                f64::NAN
            }
        })
        .collect::<Vec<_>>();
    let array = ArrayD::from_shape_vec(IxDyn(count), values).map_err(|e| e.to_string())?;
    let ranges = reader
        .dataset_info(&request.left_path)
        .map_err(|e| e.to_string())?
        .shape
        .into_iter()
        .map(|stop| AxisRange {
            start: 0,
            stop,
            step: 1,
        })
        .collect::<Vec<_>>();
    target
        .write_slice(array.view(), selection(&ranges, offset, count, false))
        .map_err(|e| e.to_string())
}

fn provenance(
    target: &Dataset,
    request: &DatasetOperationRequest,
    ranges: &[AxisRange],
) -> Result<(), String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    text(target, "H5Jive_version", env!("CARGO_PKG_VERSION"))?;
    text(
        target,
        "H5Jive_source_revision",
        env!("H5JIVE_SOURCE_REVISION"),
    )?;
    text(
        target,
        "H5Jive_operation",
        &format!("{:?}", request.operation),
    )?;
    text(target, "H5Jive_operation_mode", request.mode.key())?;
    text(
        target,
        "H5Jive_value_encoding",
        if request.operation == DatasetOperation::Slice || request.encoding == ValueEncoding::Stored
        {
            "stored"
        } else {
            "physical"
        },
    )?;
    text(
        target,
        "H5Jive_slice_ranges",
        &ranges
            .iter()
            .map(|r| format!("{}:{}:{}", r.start, r.stop, r.step))
            .collect::<Vec<_>>()
            .join(","),
    )?;
    for (role, file, path) in std::iter::once(("left", &request.left_file, &request.left_path))
        .chain(request.right.iter().map(|(f, p)| ("right", f, p)))
    {
        text(
            target,
            &format!("H5Jive_{role}_file"),
            &crate::display_path(file),
        )?;
        text(target, &format!("H5Jive_{role}_dataset"), path)?;
        let mut input = std::fs::File::open(file).map_err(|e| e.to_string())?;
        let mut hash = Sha256::new();
        let mut buffer = [0_u8; 65536];
        loop {
            let n = input.read(&mut buffer).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            hash.update(&buffer[..n]);
        }
        text(
            target,
            &format!("H5Jive_{role}_sha256"),
            &format!("{:x}", hash.finalize()),
        )?;
    }
    Ok(())
}

// A plain HDF5 result must express the NUG defaults that its NetCDF source implied.
fn netcdf_validity(source: &Dataset, target: &Dataset) -> Result<(), String> {
    macro_rules! integer {
        ($ty:ty,$default:expr) => {{
            let existing = source.attr("_FillValue").ok();
            let fill = existing
                .as_ref()
                .map(|a| a.read_scalar::<$ty>().map_err(|e| e.to_string()))
                .transpose()?
                .unwrap_or($default);
            if existing.is_none() {
                target
                    .new_attr::<$ty>()
                    .create("_FillValue")
                    .and_then(|a| a.write_scalar(&fill))
                    .map_err(|e| e.to_string())?;
            }
            if !["valid_min", "valid_max", "valid_range"]
                .iter()
                .any(|name| source.attr(name).is_ok())
            {
                let (name, limit) = if fill > 0 {
                    ("valid_max", fill.checked_sub(1))
                } else {
                    ("valid_min", fill.checked_add(1))
                };
                if let Some(limit) = limit {
                    target
                        .new_attr::<$ty>()
                        .create(name)
                        .and_then(|a| a.write_scalar(&limit))
                        .map_err(|e| e.to_string())?;
                }
            }
        }};
    }
    match numeric_descriptor(source)? {
        TypeDescriptor::Integer(IntSize::U1) if source.attr("_FillValue").is_err() => {}
        TypeDescriptor::Integer(IntSize::U1) => integer!(i8, -127),
        TypeDescriptor::Integer(IntSize::U2) => integer!(i16, -32767),
        TypeDescriptor::Integer(IntSize::U4) => integer!(i32, -2147483647),
        TypeDescriptor::Integer(IntSize::U8) => integer!(i64, -9223372036854775806),
        TypeDescriptor::Unsigned(IntSize::U1) => integer!(u8, 255),
        TypeDescriptor::Unsigned(IntSize::U2) => integer!(u16, 65535),
        TypeDescriptor::Unsigned(IntSize::U4) => integer!(u32, 4294967295),
        TypeDescriptor::Unsigned(IntSize::U8) => integer!(u64, 18446744073709551614),
        TypeDescriptor::Float(size) => {
            macro_rules! float {
                ($ty:ty,$default:expr) => {{
                    let existing = source.attr("_FillValue").ok();
                    let fill = existing
                        .as_ref()
                        .map(|a| a.read_scalar::<$ty>().map_err(|e| e.to_string()))
                        .transpose()?
                        .unwrap_or($default);
                    if existing.is_none() {
                        target
                            .new_attr::<$ty>()
                            .create("_FillValue")
                            .and_then(|a| a.write_scalar(&fill))
                            .map_err(|e| e.to_string())?;
                    }
                    if fill.is_finite()
                        && !["valid_min", "valid_max", "valid_range"]
                            .iter()
                            .any(|name| source.attr(name).is_ok())
                    {
                        let (name, limit) = if fill > 0. {
                            ("valid_max", fill.next_down().next_down())
                        } else {
                            ("valid_min", fill.next_up().next_up())
                        };
                        target
                            .new_attr::<$ty>()
                            .create(name)
                            .and_then(|a| a.write_scalar(&limit))
                            .map_err(|e| e.to_string())?;
                    }
                }};
            }
            if size == FloatSize::U4 {
                float!(f32, netcdf_sys::NC_FILL_FLOAT);
            } else {
                float!(f64, netcdf_sys::NC_FILL_DOUBLE);
            }
        }
        _ => return Err("Unsupported NetCDF numeric type".into()),
    }
    Ok(())
}
