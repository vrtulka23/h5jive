//! Process-owned temporary workspaces with RAII cleanup and stale-run sweeping.

use super::{display_path, DataError, Result};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

const WORKSPACE_ROOT: &str = "h5jive-tmp";
const OWNER_MARKER: &str = ".h5jive-owner";
const MAX_CREATE_ATTEMPTS: usize = 64;

static NEXT_WORKSPACE_ID: AtomicU64 = AtomicU64::new(0);

/// A temporary directory owned by H5Jive.
///
/// Workspaces are created under the operating system temporary directory in
/// `h5jive-tmp` and removed when the value is dropped. Use
/// [`TempWorkspace::keep_for_process`] when another process continues using
/// the directory after the current process exits.
pub struct TempWorkspace {
    path: PathBuf,
    keep: bool,
}

impl TempWorkspace {
    /// Create a unique workspace and sweep stale H5Jive temporary directories.
    pub fn new(purpose: &str) -> Result<Self> {
        cleanup_stale_temp_workspaces();
        Self::new_in(&std::env::temp_dir(), purpose)
    }

    pub(crate) fn new_in(temp_root: &Path, purpose: &str) -> Result<Self> {
        validate_purpose(purpose)?;
        let root = workspace_root(temp_root);
        create_private_dir_all(&root)?;
        let pid = std::process::id();
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos() as u64)
            .unwrap_or(0);
        for _ in 0..MAX_CREATE_ATTEMPTS {
            let id = seed.wrapping_add(NEXT_WORKSPACE_ID.fetch_add(1, Ordering::Relaxed));
            let path = root.join(format!("{purpose}-{pid}-{id}"));
            match create_private_dir(&path) {
                Ok(()) => return Ok(Self { path, keep: false }),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => {
                    return Err(DataError(format!(
                        "Could not create temporary H5Jive workspace {}: {error}",
                        display_path(&path)
                    )));
                }
            }
        }
        Err(DataError(format!(
            "Could not create a unique temporary H5Jive workspace under {}",
            display_path(&root)
        )))
    }

    /// Return the root directory of this temporary workspace.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Retain this workspace for another process and record that process's PID.
    ///
    /// Stale cleanup keeps retained workspaces while the recorded process is
    /// running and removes them after it exits.
    pub fn keep_for_process(mut self, pid: u32) -> Result<PathBuf> {
        if pid == 0 {
            return Err(DataError(
                "Temporary H5Jive workspace owner PID must be nonzero".into(),
            ));
        }
        fs::write(self.path.join(OWNER_MARKER), pid.to_string()).map_err(|error| {
            DataError(format!(
                "Could not retain temporary H5Jive workspace {}: {error}",
                display_path(&self.path)
            ))
        })?;
        self.keep = true;
        Ok(self.path.clone())
    }
}

impl Drop for TempWorkspace {
    fn drop(&mut self) {
        if !self.keep {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

/// Remove H5Jive temporary directories left behind by processes that have exited.
pub fn cleanup_stale_temp_workspaces() {
    cleanup_stale_temp_workspaces_in(&std::env::temp_dir());
}

fn cleanup_stale_temp_workspaces_in(temp_root: &Path) {
    let own_pid = std::process::id();
    sweep_stale_workspaces(&workspace_root(temp_root), false, own_pid);
    sweep_stale_workspaces(temp_root, true, own_pid);
}

fn sweep_stale_workspaces(directory: &Path, require_h5jive_prefix: bool, own_pid: u32) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let Some(name) = file_name.to_str() else {
            continue;
        };
        if require_h5jive_prefix && !name.starts_with("h5jive-") {
            continue;
        }
        let Some(name_pid) = owner_pid_from_name(name) else {
            continue;
        };
        if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let Some(pid) = workspace_owner_pid(&entry.path(), name_pid) else {
            continue;
        };
        if pid == own_pid || process_is_running(pid) {
            continue;
        }
        let _ = fs::remove_dir_all(entry.path());
    }
}

fn workspace_root(temp_root: &Path) -> PathBuf {
    temp_root.join(WORKSPACE_ROOT)
}

fn validate_purpose(purpose: &str) -> Result<()> {
    if purpose.is_empty()
        || !purpose
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    {
        return Err(DataError(
            "Temporary H5Jive workspace purpose must use only ASCII letters, digits, '-' and '_'"
                .into(),
        ));
    }
    Ok(())
}

fn owner_pid_from_name(name: &str) -> Option<u32> {
    let (prefix, id) = name.rsplit_once('-')?;
    if prefix.is_empty() || id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let (_, pid) = prefix.rsplit_once('-')?;
    if pid.is_empty() || !pid.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    pid.parse().ok()
}

fn workspace_owner_pid(path: &Path, fallback: u32) -> Option<u32> {
    match fs::read_to_string(path.join(OWNER_MARKER)) {
        Ok(text) => text.trim().parse().ok(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Some(fallback),
        Err(_) => None,
    }
}

fn create_private_dir_all(path: &Path) -> Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(0o700);
    }
    builder.create(path).map_err(|error| {
        DataError(format!(
            "Could not create temporary H5Jive directory {}: {error}",
            display_path(path)
        ))
    })
}

fn create_private_dir(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(0o700);
    }
    builder.create(path)
}

#[cfg(unix)]
fn process_is_running(pid: u32) -> bool {
    use std::ffi::c_int;
    const EPERM: i32 = 1;
    unsafe extern "C" {
        fn kill(pid: c_int, sig: c_int) -> c_int;
    }
    let Ok(pid) = i32::try_from(pid) else {
        return false;
    };
    if pid <= 0 {
        return false;
    }
    if unsafe { kill(pid, 0) } == 0 {
        return true;
    }
    io::Error::last_os_error().raw_os_error() == Some(EPERM)
}

#[cfg(windows)]
fn process_is_running(pid: u32) -> bool {
    use std::ffi::c_void;
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const ERROR_ACCESS_DENIED: i32 = 5;
    const STILL_ACTIVE: u32 = 259;
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, process_id: u32) -> *mut c_void;
        fn CloseHandle(handle: *mut c_void) -> i32;
        fn GetExitCodeProcess(handle: *mut c_void, exit_code: *mut u32) -> i32;
    }
    if pid == 0 {
        return false;
    }
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return io::Error::last_os_error().raw_os_error() == Some(ERROR_ACCESS_DENIED);
    }
    let mut exit_code = 0u32;
    let queried = unsafe { GetExitCodeProcess(handle, &mut exit_code) } != 0;
    unsafe {
        CloseHandle(handle);
    }
    !queried || exit_code == STILL_ACTIVE
}

#[cfg(not(any(unix, windows)))]
fn process_is_running(_pid: u32) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_root(name: &str) -> PathBuf {
        let id = NEXT_WORKSPACE_ID.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "h5jive-tmp-test-{name}-{}-{id}",
            std::process::id()
        ))
    }

    #[test]
    fn workspace_is_removed_on_drop() {
        let root = test_root("drop");
        let workspace = TempWorkspace::new_in(&root, "enmap").unwrap();
        let path = workspace.path().to_path_buf();
        fs::write(path.join("cube.bsq"), b"data").unwrap();
        assert!(path.is_dir());

        drop(workspace);

        assert!(!path.exists());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn retained_workspace_records_the_owner_process() {
        let root = test_root("retain");
        let workspace = TempWorkspace::new_in(&root, "update").unwrap();
        let path = workspace.path().to_path_buf();

        let retained = workspace.keep_for_process(std::process::id()).unwrap();

        assert_eq!(retained, path);
        assert!(path.is_dir());
        assert_eq!(
            fs::read_to_string(path.join(OWNER_MARKER)).unwrap(),
            std::process::id().to_string()
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn stale_sweep_removes_only_dead_workspace_owners() {
        let root = test_root("sweep");
        let workspaces = workspace_root(&root);
        fs::create_dir_all(&workspaces).unwrap();
        let dead_pid = u32::MAX;
        let own_pid = std::process::id();
        let dead = workspaces.join(format!("enmap-{dead_pid}-7"));
        let live = workspaces.join(format!("enmap-{own_pid}-7"));
        let retained_dead = workspaces.join(format!("update-{dead_pid}-8"));
        let retained_live = workspaces.join(format!("update-{dead_pid}-9"));
        let legacy_dead = root.join(format!("h5jive-enmap-{dead_pid}-11"));
        let legacy_live = root.join(format!("h5jive-enmap-{own_pid}-11"));
        let unrelated = root.join(format!("other-{dead_pid}-11"));
        let matching_file = root.join(format!("h5jive-enmap-{dead_pid}-12"));
        fs::create_dir_all(&dead).unwrap();
        fs::write(dead.join("cube.bsq"), b"data").unwrap();
        fs::create_dir_all(&live).unwrap();
        fs::create_dir_all(&retained_dead).unwrap();
        fs::write(retained_dead.join(OWNER_MARKER), dead_pid.to_string()).unwrap();
        fs::create_dir_all(&retained_live).unwrap();
        fs::write(retained_live.join(OWNER_MARKER), own_pid.to_string()).unwrap();
        fs::create_dir_all(&legacy_dead).unwrap();
        fs::create_dir_all(&legacy_live).unwrap();
        fs::create_dir_all(&unrelated).unwrap();
        fs::write(&matching_file, b"keep").unwrap();

        cleanup_stale_temp_workspaces_in(&root);

        assert!(!dead.exists());
        assert!(live.exists());
        assert!(!retained_dead.exists());
        assert!(retained_live.exists());
        assert!(!legacy_dead.exists());
        assert!(legacy_live.exists());
        assert!(unrelated.exists());
        assert!(matching_file.is_file());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn invalid_purpose_is_rejected() {
        let root = test_root("invalid");
        assert!(TempWorkspace::new_in(&root, "../escape").is_err());
        assert!(!root.exists());
    }
}
