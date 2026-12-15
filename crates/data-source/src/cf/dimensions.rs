//! NetCDF dimension identity, including ancestor dimensions shadowed by names.
//! The safe netcdf wrapper exposes names and lengths but not comparable IDs.
use std::{
    collections::BTreeMap,
    ffi::{CStr, CString},
    path::Path,
};

fn status(code: i32) -> Result<(), String> {
    if code == netcdf_sys::NC_NOERR {
        Ok(())
    } else {
        // NetCDF owns this static, NUL-terminated error string.
        Err(unsafe { CStr::from_ptr(netcdf_sys::nc_strerror(code)) }
            .to_string_lossy()
            .into_owned())
    }
}

/// Retrieve actual dimension IDs under the same file handle. IDs are not
/// compared across files, and equal lengths/names do not establish identity.
pub(crate) fn variable_dimensions(
    path: &Path,
    variables: &[String],
) -> Result<BTreeMap<String, Vec<i32>>, String> {
    let path = crate::canonical_path(path);
    let path = CString::new(path.to_str().ok_or("NetCDF file path is not valid UTF-8")?)
        .map_err(|e| e.to_string())?;
    let _lock = netcdf_sys::libnetcdf_lock.lock();
    let mut root = 0;
    // The global NetCDF lock covers this handle's complete lifetime.
    status(unsafe { netcdf_sys::nc_open(path.as_ptr(), netcdf_sys::NC_NOWRITE, &mut root) })?;
    struct Handle(i32);
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe {
                netcdf_sys::nc_close(self.0);
            }
        }
    }
    let handle = Handle(root);
    let mut result = BTreeMap::new();
    for path in variables {
        let (group, name) = path.rsplit_once('/').unwrap_or(("", path));
        let mut ncid = handle.0;
        for component in group.split('/').filter(|s| !s.is_empty()) {
            let component = CString::new(component).map_err(|e| e.to_string())?;
            let mut child = 0;
            status(unsafe { netcdf_sys::nc_inq_ncid(ncid, component.as_ptr(), &mut child) })?;
            ncid = child;
        }
        let name = CString::new(name).map_err(|e| e.to_string())?;
        let mut varid = 0;
        status(unsafe { netcdf_sys::nc_inq_varid(ncid, name.as_ptr(), &mut varid) })?;
        let mut count = 0;
        status(unsafe { netcdf_sys::nc_inq_varndims(ncid, varid, &mut count) })?;
        let count = usize::try_from(count).map_err(|_| "Invalid NetCDF dimension count")?;
        let mut dimensions = vec![0; count];
        if count > 0 {
            status(unsafe { netcdf_sys::nc_inq_vardimid(ncid, varid, dimensions.as_mut_ptr()) })?;
        }
        result.insert(format!("/{}", path.trim_start_matches('/')), dimensions);
    }
    Ok(result)
}
