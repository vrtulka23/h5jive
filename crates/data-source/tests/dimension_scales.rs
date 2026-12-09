use h5jive_data::{Entry, File, Kind};
use std::path::Path;

fn find<'a>(entry: &'a Entry, path: &str) -> &'a Entry {
    if entry.path == path {
        return entry;
    }
    entry
        .children
        .iter()
        .find_map(|child| {
            if child.path == path || path.starts_with(&format!("{}/", child.path)) {
                Some(find(child, path))
            } else {
                None
            }
        })
        .unwrap_or_else(|| panic!("missing tree entry {path}"))
}

#[test]
fn netcdf4_dimension_scales_are_distinguished_from_variables() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/metadata/netcdf4_metadata.nc");
    let file = File::open(&path).expect("open NetCDF-4 metadata fixture");

    for path in ["/time", "/lat", "/lon", "/nv"] {
        let entry = find(&file.tree, path);
        assert!(matches!(entry.kind, Kind::Dataset { .. }), "{path}");
        assert!(
            entry.is_dimension_scale,
            "{path} should be a dimension scale"
        );
    }

    for path in ["/time_bnds", "/crs", "/values"] {
        let entry = find(&file.tree, path);
        assert!(matches!(entry.kind, Kind::Dataset { .. }), "{path}");
        assert!(!entry.is_dimension_scale, "{path} should be a variable");
    }
}
