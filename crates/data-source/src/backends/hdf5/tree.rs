//! Native HDF5 tree operations.
use crate::{error, Entry, Kind, OpenOptions, Result};
use hdf5_metno::{
    types::{FixedAscii, VarLenAscii},
    Dataset as H5Dataset, Group, LocationType,
};

pub(crate) fn children(
    group: &Group,
    path: &str,
    depth: usize,
    count: &mut usize,
    options: &OpenOptions,
) -> Result<Vec<Entry>> {
    if depth >= options.max_depth || *count >= options.max_objects {
        return Ok(vec![]);
    }
    let mut entries = Vec::new();
    let mut names = group.member_names().map_err(error)?;
    names.sort();
    for name in names {
        if *count >= options.max_objects {
            break;
        }
        *count += 1;
        let child_path = if path == "/" {
            format!("/{name}")
        } else {
            format!("{path}/{name}")
        };
        let (kind, is_dimension_scale) = match group.loc_type_by_name(&name) {
            Ok(LocationType::Group) => (Kind::Group, false),
            Ok(LocationType::Dataset) => match group.dataset(&name) {
                Ok(dataset) => (
                    Kind::Dataset {
                        shape: dataset.shape(),
                        numeric: dataset
                            .dtype()
                            .map(|dtype| dtype.conv_to::<f64>().is_some())
                            .unwrap_or(false),
                    },
                    h5_dimension_scale(&dataset),
                ),
                Err(_) => (Kind::Other, false),
            },
            _ => (Kind::Other, false),
        };
        let descendants = if matches!(kind, Kind::Group) {
            group
                .group(&name)
                .ok()
                .map(|child| children(&child, &child_path, depth + 1, count, options))
                .transpose()?
                .unwrap_or_default()
        } else {
            vec![]
        };
        entries.push(Entry {
            name,
            path: child_path,
            kind,
            is_dimension_scale,
            children: descendants,
        });
    }
    // Groups first, then datasets (and other entries), each section sorted alphabetically.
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
    Ok(entries)
}

fn h5_dimension_scale(dataset: &H5Dataset) -> bool {
    dataset.attr("CLASS").ok().is_some_and(|attribute| {
        attribute
            .read_raw::<FixedAscii<256>>()
            .ok()
            .is_some_and(|values| {
                values
                    .iter()
                    .any(|value| value.as_str().trim() == "DIMENSION_SCALE")
            })
            || attribute
                .read_raw::<VarLenAscii>()
                .ok()
                .is_some_and(|values| {
                    values
                        .iter()
                        .any(|value| value.as_str().trim() == "DIMENSION_SCALE")
                })
    })
}
