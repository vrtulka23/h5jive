//! Shared admission and opening policy for mutations of HDF5 files.

use crate::{display_path, error, DataError, Entry, File, Kind, Result};
use hdf5_metno::{
    plist::ObjectCopy,
    types::{TypeDescriptor, VarLenAscii, VarLenUnicode},
    File as H5File, Group, IndexType, IterationOrder, LinkType, Location, LocationType,
    MinorErrorCode,
};
#[allow(deprecated)]
use hdf5_metno_sys::h5d::H5Dvlen_reclaim;
use hdf5_metno_sys::{
    h5a::{H5Aread, H5Awrite},
    h5o::{H5O_COPY_EXPAND_REFERENCE_FLAG, H5O_COPY_WITHOUT_ATTR_FLAG},
    h5p::{H5Pset_copy_object, H5P_DEFAULT},
    h5t::{H5T_class_t, H5Tdetect_class, H5Tis_variable_str},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write,
    ops::Deref,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const READ_HANDLE_RETRIES: usize = 50;
const READ_HANDLE_RETRY_DELAY: Duration = Duration::from_millis(100);

// HDF5 handles can be shared across app workers. Serializing writes here also
// prevents two independent plugin jobs from modifying files concurrently.
static WRITE_LOCK: Mutex<()> = Mutex::new(());

pub struct WritableFile {
    file: H5File,
    _lock: MutexGuard<'static, ()>,
}

impl WritableFile {
    pub fn open(path: &Path) -> Result<Self> {
        let metadata = std::fs::metadata(path).map_err(error)?;
        if !metadata.is_file() {
            return Err(error(format!(
                "Destination is not a regular file: {}",
                display_path(path)
            )));
        }
        if metadata.permissions().readonly() {
            return Err(error(format!(
                "Destination is read-only: {}",
                display_path(path)
            )));
        }
        let lock = WRITE_LOCK
            .lock()
            .map_err(|_| error("File write lock is poisoned"))?;
        for attempt in 0..=READ_HANDLE_RETRIES {
            match H5File::open_rw(path) {
                Ok(file) => return Ok(Self { file, _lock: lock }),
                Err(err)
                    if attempt < READ_HANDLE_RETRIES
                        && err.to_string().contains("already open for read-only") =>
                {
                    thread::sleep(READ_HANDLE_RETRY_DELAY);
                }
                Err(err) if is_file_lock_conflict(&err) => {
                    return Err(DataError(format!(
                        "Cannot open {} for writing because it is locked or still open for reading: {err}. Close other readers and retry.",
                        display_path(path)
                    )));
                }
                Err(err) => {
                    return Err(DataError(format!(
                        "Cannot open {} for writing: {err}",
                        display_path(path)
                    )))
                }
            }
        }
        unreachable!()
    }
}

fn is_file_lock_conflict(error: &hdf5_metno::Error) -> bool {
    let message = error.to_string();
    error.contains_minor(MinorErrorCode::CantLockFile)
        || message.contains("unable to lock file")
        || message.contains("already open for read-only")
}

impl Deref for WritableFile {
    type Target = H5File;

    fn deref(&self) -> &Self::Target {
        &self.file
    }
}

pub fn same_file(left: &Path, right: &Path) -> bool {
    if left == right {
        return true;
    }
    // Canonical paths resolve symlinks, but only filesystem identities also
    // recognize different hard links to the same file (on Unix and Windows).
    same_file::is_same_file(left, right).unwrap_or(false)
        || std::fs::canonicalize(left)
            .ok()
            .zip(std::fs::canonicalize(right).ok())
            .is_some_and(|(left, right)| left == right)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hdf5ObjectKind {
    Group,
    Dataset,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopyItem {
    pub path: String,
    pub kind: Hdf5ObjectKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopyOutcome {
    pub copied: usize,
    pub error: Option<String>,
}

fn validate_attribute_references(
    names: Vec<String>,
    mut open: impl FnMut(&str) -> hdf5_metno::Result<hdf5_metno::Attribute>,
    object_path: &str,
) -> Result<()> {
    for name in names {
        let attribute = open(&name).map_err(error)?;
        let dtype = attribute.dtype().map_err(error)?;
        let has_references = hdf5_metno::sync::sync(|| unsafe {
            H5Tdetect_class(dtype.id(), H5T_class_t::H5T_REFERENCE) > 0
        });
        if has_references {
            return Err(error(format!(
                "attribute {name} on {object_path} contains HDF5 object references (for example NetCDF-4 dimension scales), which cannot be remapped safely"
            )));
        }
    }
    Ok(())
}

fn validate_group_copy_attributes(group: &Group, object_path: &str) -> Result<()> {
    let mut pending = vec![(group.clone(), object_path.to_owned())];
    let mut visited = Vec::new();
    // HDF5 groups form a graph, including cycles. Walk iteratively and inspect
    // each physical group once, regardless of the hard-link paths reaching it.
    while let Some((group, object_path)) = pending.pop() {
        let info = group.loc_info().map_err(error)?;
        let identity = (info.fileno, info.token);
        if visited.contains(&identity) {
            continue;
        }
        visited.push(identity);
        validate_attribute_references(
            group.attr_names().map_err(error)?,
            |name| group.attr(name),
            &object_path,
        )?;
        for (name, link) in group
            .links(IndexType::Name, IterationOrder::Increasing)
            .map_err(error)?
        {
            if link.link_type != LinkType::Hard {
                continue;
            }
            let child_path = if object_path == "/" {
                format!("/{name}")
            } else {
                format!("{object_path}/{name}")
            };
            let info = group.loc_info_by_name(&name).map_err(error)?;
            match info.loc_type {
                LocationType::Group => {
                    let child = group.group(&name).map_err(error)?;
                    pending.push((child, child_path));
                }
                LocationType::Dataset => {
                    let child = group.dataset(&name).map_err(error)?;
                    validate_attribute_references(
                        child.attr_names().map_err(error)?,
                        |attribute| child.attr(attribute),
                        &child_path,
                    )?;
                }
                _ => {}
            }
        }
    }
    Ok(())
}

fn validate_copy_source_object(
    source: &H5File,
    source_path: &str,
    kind: Hdf5ObjectKind,
) -> Result<()> {
    match kind {
        Hdf5ObjectKind::Group => {
            let group = source.group(source_path).map_err(error)?;
            validate_group_copy_attributes(&group, source_path)
        }
        Hdf5ObjectKind::Dataset => {
            let dataset = source.dataset(source_path).map_err(error)?;
            validate_attribute_references(
                dataset.attr_names().map_err(error)?,
                |name| dataset.attr(name),
                source_path,
            )
        }
    }
}

fn copy_hdf5_object_unchecked(
    source: &H5File,
    source_path: &str,
    destination_parent: &Group,
    name: &str,
    kind: Hdf5ObjectKind,
    properties: Option<&ObjectCopy>,
) -> Result<()> {
    match kind {
        Hdf5ObjectKind::Group => source.group(source_path).and_then(|group| {
            group.copy_to_with_props(destination_parent, name, properties.map(|v| &**v), None)
        }),
        Hdf5ObjectKind::Dataset => source.dataset(source_path).and_then(|dataset| {
            dataset.copy_to_with_props(destination_parent, name, properties.map(|v| &**v), None)
        }),
    }
    .map_err(error)?;
    if properties.is_some_and(ObjectCopy::copy_without_attr) {
        restore_copied_attributes(source, source_path, destination_parent, name, kind)?;
    }
    Ok(())
}

/// Copy an HDF5 object with optional reference-expansion properties.
pub fn copy_hdf5_object(
    source: &H5File,
    source_path: &str,
    destination_parent: &Group,
    name: &str,
    kind: Hdf5ObjectKind,
    properties: Option<&ObjectCopy>,
) -> Result<()> {
    validate_copy_source_object(source, source_path, kind)?;
    copy_hdf5_object_unchecked(
        source,
        source_path,
        destination_parent,
        name,
        kind,
        properties,
    )
}

#[allow(deprecated)]
fn copy_h5_attributes(source: &Location, destination: &Location) -> Result<()> {
    copy_h5_attributes_filtered(source, destination, |_| true)
}

/// Reuse typed string and fixed-size attribute copying for reconstructed products.
#[allow(deprecated)]
pub(crate) fn copy_h5_attributes_filtered(
    source: &Location,
    destination: &Location,
    keep: impl Fn(&str) -> bool,
) -> Result<()> {
    let names = source
        .attr_names()
        .map_err(error)?
        .into_iter()
        .filter(|name| keep(name))
        .collect::<Vec<_>>();
    validate_attribute_references(names.clone(), |name| source.attr(name), &source.name())?;
    for name in names {
        if destination.attr(&name).is_ok() {
            destination.delete_attr(&name).map_err(error)?;
        }
        let source_attr = source.attr(&name).map_err(error)?;
        let dtype = source_attr.dtype().map_err(error)?;
        let descriptor = dtype.to_descriptor().map_err(error)?;
        let space = source_attr.space().map_err(error)?;
        let encoding = source_attr.create_plist().map_err(error)?.char_encoding();
        let destination_attr = destination
            .new_attr_builder()
            .char_encoding(encoding)
            .empty_as(dtype.clone())
            .shape(space.extents().map_err(error)?)
            .create(name.as_str())
            .map_err(error)?;

        match descriptor {
            TypeDescriptor::VarLenAscii => {
                let values = source_attr.read_raw::<VarLenAscii>().map_err(error)?;
                destination_attr
                    .as_writer()
                    .write_raw(values.as_slice())
                    .map_err(error)?;
                continue;
            }
            TypeDescriptor::VarLenUnicode => {
                let values = source_attr.read_raw::<VarLenUnicode>().map_err(error)?;
                destination_attr
                    .as_writer()
                    .write_raw(values.as_slice())
                    .map_err(error)?;
                continue;
            }
            _ => {}
        }

        let byte_len = dtype
            .size()
            .checked_mul(space.size())
            .ok_or_else(|| error(format!("Attribute {name} is too large to copy")))?;
        let mut buffer = vec![0_u128; byte_len.div_ceil(std::mem::size_of::<u128>())];
        let source_id = source_attr.id();
        let destination_id = destination_attr.id();
        let dtype_id = dtype.id();
        let read_result = hdf5_metno::sync::sync(|| unsafe {
            H5Aread(source_id, dtype_id, buffer.as_mut_ptr().cast())
        });
        if read_result < 0 {
            let _ = destination.delete_attr(&name);
            return Err(error(format!("Could not read attribute {name}")));
        }
        let write_result = hdf5_metno::sync::sync(|| unsafe {
            H5Awrite(destination_id, dtype_id, buffer.as_ptr().cast())
        });
        let reclaim_result = if h5_type_has_vlen_data(dtype_id) {
            hdf5_metno::sync::sync(|| unsafe {
                H5Dvlen_reclaim(
                    dtype_id,
                    space.id(),
                    H5P_DEFAULT,
                    buffer.as_mut_ptr().cast(),
                )
            })
        } else {
            0
        };
        if write_result < 0 {
            let _ = destination.delete_attr(&name);
            return Err(error(format!("Could not write attribute {name}")));
        }
        if reclaim_result < 0 {
            return Err(error(format!("Could not release attribute {name} data")));
        }
    }
    Ok(())
}

fn h5_type_has_vlen_data(dtype_id: hdf5_metno_sys::h5i::hid_t) -> bool {
    hdf5_metno::sync::sync(|| unsafe {
        H5Tdetect_class(dtype_id, H5T_class_t::H5T_VLEN) > 0 || H5Tis_variable_str(dtype_id) > 0
    })
}

fn copy_h5_attribute_tree(source: &Group, destination: &Group) -> Result<()> {
    let mut pending = vec![(source.clone(), destination.clone())];
    let mut visited = Vec::new();
    while let Some((source, destination)) = pending.pop() {
        let info = source.loc_info().map_err(error)?;
        let identity = (info.fileno, info.token);
        if visited.contains(&identity) {
            continue;
        }
        visited.push(identity);
        copy_h5_attributes(&source, &destination)?;
        for (name, link) in source
            .links(IndexType::Name, IterationOrder::Increasing)
            .map_err(error)?
        {
            if link.link_type != LinkType::Hard {
                continue;
            }
            let source_info = source.loc_info_by_name(&name).map_err(error)?;
            if source_info.loc_type == LocationType::Group {
                let source_group = source.group(&name).map_err(error)?;
                let destination_group = destination.group(&name).map_err(error)?;
                pending.push((source_group, destination_group));
            } else {
                let destination_info = destination.loc_info_by_name(&name).map_err(error)?;
                let source_object = source.open_by_token(source_info.token).map_err(error)?;
                let destination_object = destination
                    .open_by_token(destination_info.token)
                    .map_err(error)?;
                let identity = (source_info.fileno, source_info.token);
                if !visited.contains(&identity) {
                    visited.push(identity);
                    copy_h5_attributes(&source_object, &destination_object)?;
                }
            }
        }
    }
    Ok(())
}

fn restore_copied_attributes(
    source: &H5File,
    source_path: &str,
    destination_parent: &Group,
    name: &str,
    kind: Hdf5ObjectKind,
) -> Result<()> {
    match kind {
        Hdf5ObjectKind::Group => {
            let source_group = source.group(source_path).map_err(error)?;
            let destination_group = destination_parent.group(name).map_err(error)?;
            copy_h5_attribute_tree(&source_group, &destination_group)
        }
        Hdf5ObjectKind::Dataset => {
            let source_dataset = source.dataset(source_path).map_err(error)?;
            let destination_dataset = destination_parent.dataset(name).map_err(error)?;
            copy_h5_attributes(&source_dataset, &destination_dataset)
        }
    }
}

fn collect_copy_items(entry: &Entry, items: &mut BTreeMap<String, Hdf5ObjectKind>) {
    if entry.path != "/" {
        match entry.kind {
            Kind::Group => {
                items.insert(entry.path.clone(), Hdf5ObjectKind::Group);
            }
            Kind::Dataset { .. } => {
                items.insert(entry.path.clone(), Hdf5ObjectKind::Dataset);
            }
            Kind::Other => {}
        }
    }
    for child in &entry.children {
        collect_copy_items(child, items);
    }
}

/// Return the shallowest objects present in `source` but missing in `destination`.
pub fn copy_plan(source: &File, destination: &File) -> Vec<CopyItem> {
    let mut source_items = BTreeMap::new();
    let mut destination_items = BTreeMap::new();
    collect_copy_items(&source.tree, &mut source_items);
    collect_copy_items(&destination.tree, &mut destination_items);
    let mut plan = Vec::new();
    let mut copied_groups = BTreeSet::new();
    for (path, kind) in source_items {
        if destination_items.contains_key(&path) {
            continue;
        }
        // A copied group includes every child and all its attributes.
        let mut parent = path.as_str();
        let mut inside_copied_group = false;
        while let Some((ancestor, _)) = parent.rsplit_once('/') {
            if copied_groups.contains(ancestor) {
                inside_copied_group = true;
                break;
            }
            parent = ancestor;
        }
        if inside_copied_group {
            continue;
        }
        if kind == Hdf5ObjectKind::Group {
            copied_groups.insert(path.clone());
        }
        plan.push(CopyItem { path, kind });
    }
    plan
}

fn open_copy_files(
    source_path: &Path,
    destination_path: &Path,
) -> std::result::Result<(H5File, WritableFile, ObjectCopy), String> {
    if same_file(source_path, destination_path) {
        return Err("Source and destination must be different files".into());
    }
    let source = H5File::open(source_path).map_err(|e| e.to_string())?;
    let copy_properties = ObjectCopy::try_new().map_err(|e| format!("Copy properties: {e}"))?;
    // Expand references so copied datasets keep resolving. Attributes are restored
    // afterwards because HDF5 1.10 crashes while copying dense vlen attributes.
    let property_result = hdf5_metno::sync::sync(|| unsafe {
        H5Pset_copy_object(
            copy_properties.id(),
            H5O_COPY_EXPAND_REFERENCE_FLAG | H5O_COPY_WITHOUT_ATTR_FLAG,
        )
    });
    if property_result < 0 {
        return Err("Could not configure HDF5 object copying".into());
    }
    let destination = WritableFile::open(destination_path).map_err(|error| error.to_string())?;
    Ok((source, destination, copy_properties))
}

/// Copy missing objects without replacing anything already in the destination.
pub fn copy_missing_objects(
    source_path: &Path,
    destination_path: &Path,
    plan: &[CopyItem],
) -> CopyOutcome {
    let mut copied = 0;
    let result = (|| -> std::result::Result<(), String> {
        let paths = plan
            .iter()
            .map(|item| dataset_path_parts(&item.path).map_err(|error| error.to_string()))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let (source, destination, copy_properties) =
            open_copy_files(source_path, destination_path)?;
        for item in plan {
            validate_copy_source_object(&source, &item.path, item.kind)
                .map_err(|error| format!("{}: {error}", item.path))?;
        }
        for (item, (parent_path, name)) in plan.iter().zip(paths) {
            if destination.link_exists(&item.path) {
                continue;
            }
            let parent = if destination.link_exists(parent_path) {
                destination.group(parent_path)
            } else {
                destination.create_group(parent_path)
            }
            .map_err(|e| format!("{}: destination parent: {e}", item.path))?;
            copy_hdf5_object_unchecked(
                &source,
                &item.path,
                &parent,
                name,
                item.kind,
                Some(&copy_properties),
            )
            .map_err(|e| format!("{}: {e}", item.path))?;
            copied += 1;
        }
        destination.flush().map_err(|e| e.to_string())?;
        Ok(())
    })();
    CopyOutcome {
        copied,
        error: result.err(),
    }
}

fn replacement_name(parent: &Group, prefix: &str) -> String {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_nanos());
    for index in 0.. {
        let name = format!(".__h5jive_{prefix}_{}_{nonce}_{index}", std::process::id());
        if !parent.link_exists(&name) {
            return name;
        }
    }
    unreachable!()
}

/// Replace a destination object with a staged copy and restore it on failure.
pub fn replace_hdf5_object(
    source_path: &Path,
    destination_path: &Path,
    item: &CopyItem,
) -> CopyOutcome {
    let mut replaced = 0;
    let result = (|| -> std::result::Result<(), String> {
        let (parent_path, name) =
            dataset_path_parts(&item.path).map_err(|error| error.to_string())?;
        let (source, destination, copy_properties) =
            open_copy_files(source_path, destination_path)?;
        let parent = destination
            .group(parent_path)
            .map_err(|e| format!("{}: destination parent: {e}", item.path))?;
        if !parent.link_exists(name) {
            return Err(format!("{} no longer exists in the destination", item.path));
        }
        let staged = replacement_name(&parent, "stage");
        let backup = replacement_name(&parent, "previous");
        let copied = copy_hdf5_object(
            &source,
            &item.path,
            &parent,
            &staged,
            item.kind,
            Some(&copy_properties),
        );
        if let Err(error) = copied {
            if parent.link_exists(&staged) {
                let _ = parent.unlink(&staged);
            }
            return Err(format!("{}: staging copy failed: {error}", item.path));
        }
        if let Err(error) = parent.relink(name, &backup) {
            let _ = parent.unlink(&staged);
            return Err(format!(
                "{}: could not save the destination object: {error}",
                item.path
            ));
        }
        if let Err(error) = parent.relink(&staged, name) {
            let rollback = parent.relink(&backup, name);
            let _ = parent.unlink(&staged);
            return Err(match rollback {
                Ok(()) => format!("{}: replacement failed; original restored: {error}", item.path),
                Err(rollback_error) => format!(
                    "{}: replacement failed: {error}; original remains at {backup}: {rollback_error}",
                    item.path
                ),
            });
        }
        replaced = 1;
        parent.unlink(&backup).map_err(|e| {
            format!(
                "{}: replaced, but the old object remains at {backup}: {e}",
                item.path
            )
        })?;
        destination.flush().map_err(|e| e.to_string())?;
        Ok(())
    })();
    CopyOutcome {
        copied: replaced,
        error: result.err(),
    }
}

/// Validate an absolute HDF5 object path and return its parent and name.
pub fn dataset_path_parts(path: &str) -> Result<(&str, &str)> {
    let (parent, name) = path
        .rsplit_once('/')
        .ok_or_else(|| error("Use an absolute dataset path, such as /result"))?;
    if !path.starts_with('/')
        || name.is_empty()
        || path.contains("//")
        || path.split('/').any(|part| part == "." || part == "..")
    {
        return Err(error(
            "Use an absolute, nonempty dataset path without . or ..",
        ));
    }
    Ok((if parent.is_empty() { "/" } else { parent }, name))
}

/// How a staged output becomes visible at its destination.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PublishPolicy {
    /// Fail if a file appeared at the destination after staging began.
    CreateNew,
    /// Replace an existing destination only after staging succeeds.
    Replace,
}

/// A temporary sibling of an output file, removed unless published.
pub struct StagedOutput {
    path: PathBuf,
}

impl StagedOutput {
    pub fn new(destination: &Path, purpose: &str, extension: &str) -> Result<Self> {
        let parent = destination
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        if !parent.is_dir() {
            return Err(error("Output directory does not exist"));
        }
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(error)?
            .as_nanos();
        let path = parent.join(format!(
            ".h5jive-{purpose}-{}-{stamp}.{extension}",
            std::process::id()
        ));
        Ok(Self { path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Write bytes to the staged sibling and flush them before publication.
    pub fn write_bytes(&self, bytes: &[u8]) -> Result<()> {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&self.path)
            .map_err(error)?;
        file.write_all(bytes).map_err(error)?;
        file.sync_all().map_err(error)
    }

    /// Publish without replacing a file that appeared after staging began.
    pub fn publish_new(&self, destination: &Path) -> Result<()> {
        std::fs::hard_link(&self.path, destination).map_err(error)
    }

    /// Publish by replacing the destination after staging succeeded.
    pub fn publish_replace(&self, destination: &Path) -> Result<()> {
        std::fs::rename(&self.path, destination).map_err(error)
    }

    /// Publish using the caller's overwrite policy.
    pub fn publish(&self, destination: &Path, policy: PublishPolicy) -> Result<()> {
        match policy {
            PublishPolicy::CreateNew => self.publish_new(destination),
            PublishPolicy::Replace => self.publish_replace(destination),
        }
    }
}

impl Drop for StagedOutput {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod copy_tests {
    use super::*;

    #[test]
    fn copy_apis_reject_malformed_paths_without_opening_files() {
        let missing = Path::new("/missing-h5jive-copy-test.h5");
        for path in ["relative", "/", "/group//value", "/group/../value"] {
            let item = CopyItem {
                path: path.into(),
                kind: Hdf5ObjectKind::Dataset,
            };
            let copied = copy_missing_objects(missing, missing, &[item.clone()]);
            assert_eq!(copied.copied, 0);
            assert!(
                copied
                    .error
                    .as_deref()
                    .is_some_and(|error| error.contains("absolute")),
                "{path}"
            );
            let replaced = replace_hdf5_object(missing, missing, &item);
            assert_eq!(replaced.copied, 0);
            assert!(
                replaced
                    .error
                    .as_deref()
                    .is_some_and(|error| error.contains("absolute")),
                "{path}"
            );
        }
    }

    fn names(directory: &Path) -> Vec<String> {
        let mut names = std::fs::read_dir(directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        names.sort();
        names
    }

    #[test]
    fn staged_output_publishes_new_files_and_refuses_overwrite() {
        let workspace = crate::TempWorkspace::new("staged-output-new-test").unwrap();
        let destination = workspace.path().join("output.bin");

        let first = StagedOutput::new(&destination, "output", "bin").unwrap();
        first.write_bytes(b"first").unwrap();
        first
            .publish(&destination, PublishPolicy::CreateNew)
            .unwrap();
        drop(first);
        assert_eq!(std::fs::read(&destination).unwrap(), b"first");

        let second = StagedOutput::new(&destination, "output", "bin").unwrap();
        second.write_bytes(b"second").unwrap();
        assert!(second
            .publish(&destination, PublishPolicy::CreateNew)
            .is_err());
        drop(second);

        assert_eq!(std::fs::read(&destination).unwrap(), b"first");
        assert_eq!(names(workspace.path()), vec!["output.bin"]);
    }

    #[test]
    fn staged_output_replaces_only_after_the_staged_file_is_ready() {
        let workspace = crate::TempWorkspace::new("staged-output-replace-test").unwrap();
        let destination = workspace.path().join("output.bin");

        let initial = StagedOutput::new(&destination, "output", "bin").unwrap();
        initial.write_bytes(b"old").unwrap();
        initial
            .publish(&destination, PublishPolicy::CreateNew)
            .unwrap();
        drop(initial);

        let replacement = StagedOutput::new(&destination, "output", "bin").unwrap();
        replacement.write_bytes(b"new").unwrap();
        drop(replacement);
        assert_eq!(std::fs::read(&destination).unwrap(), b"old");

        let replacement = StagedOutput::new(&destination, "output", "bin").unwrap();
        replacement.write_bytes(b"new").unwrap();
        replacement
            .publish(&destination, PublishPolicy::Replace)
            .unwrap();

        assert_eq!(std::fs::read(&destination).unwrap(), b"new");
        assert_eq!(names(workspace.path()), vec!["output.bin"]);
    }
}
