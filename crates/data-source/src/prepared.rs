//! Process-wide sharing of immutable prepared sources and bounded artifacts.
//!
//! Only backends whose prepared state is immutable opt in here. Prepared
//! sources are held weakly, so closing the last owner releases the backend and
//! any temporary workspace it owns. Derived artifacts are bounded in number
//! and held strongly until evicted. Source metadata is part of every key so a
//! changed source is prepared again instead of reusing stale state.

use crate::{canonical_path, DataError};
use std::{
    any::{Any, TypeId},
    collections::HashMap,
    fs,
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock, Weak},
    time::UNIX_EPOCH,
};

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct SourceFileIdentity {
    path: PathBuf,
    length: u64,
    modified_nanos: u128,
    created_nanos: Option<u128>,
    #[cfg(unix)]
    device: u64,
    #[cfg(unix)]
    inode: u64,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct SourceIdentity {
    files: Vec<SourceFileIdentity>,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct CacheKey {
    type_id: TypeId,
    source: SourceIdentity,
}

impl CacheKey {
    fn new<T: Any>(source: SourceIdentity) -> Self {
        Self {
            type_id: TypeId::of::<T>(),
            source,
        }
    }
}

impl SourceIdentity {
    fn from_paths(paths: &[PathBuf]) -> Option<Self> {
        if paths.is_empty() {
            return None;
        }
        let mut files = Vec::with_capacity(paths.len());
        for path in paths {
            let path = canonical_path(path);
            let metadata = fs::metadata(&path).ok()?;
            let modified = metadata.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
            let created = metadata
                .created()
                .ok()
                .and_then(|value| value.duration_since(UNIX_EPOCH).ok())
                .map(|duration| duration.as_nanos());
            #[cfg(unix)]
            let (device, inode) = {
                use std::os::unix::fs::MetadataExt;
                (metadata.dev(), metadata.ino())
            };
            files.push(SourceFileIdentity {
                path,
                length: metadata.len(),
                modified_nanos: modified.as_nanos(),
                created_nanos: created,
                #[cfg(unix)]
                device,
                #[cfg(unix)]
                inode,
            });
        }
        files.sort_by(|left, right| left.path.cmp(&right.path));
        files.dedup_by(|left, right| left.path == right.path);
        Some(Self { files })
    }
}

type ErasedPrepared = dyn Any + Send + Sync;

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct ArtifactKey {
    namespace: &'static str,
    type_id: TypeId,
    source: SourceIdentity,
    key: String,
}

#[derive(Default)]
struct ArtifactCacheState {
    entries: Vec<(ArtifactKey, Arc<ErasedPrepared>)>,
    locks: HashMap<ArtifactKey, Weak<Mutex<()>>>,
}

#[derive(Default)]
struct ArtifactCache {
    state: Mutex<ArtifactCacheState>,
}

impl ArtifactCache {
    const MAX_ENTRIES: usize = 8;
    const PRUNE_THRESHOLD: usize = 64;

    fn global() -> &'static Self {
        static CACHE: OnceLock<ArtifactCache> = OnceLock::new();
        CACHE.get_or_init(Self::default)
    }

    fn lookup<T>(&self, key: &ArtifactKey) -> Option<Arc<T>>
    where
        T: Any + Send + Sync,
    {
        let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        let (_, value) = state.entries.iter().find(|(cached, _)| cached == key)?;
        Arc::clone(value).downcast::<T>().ok()
    }

    fn key_lock(&self, key: &ArtifactKey) -> Arc<Mutex<()>> {
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        if state.locks.len() >= Self::PRUNE_THRESHOLD {
            state.locks.retain(|_, lock| lock.strong_count() > 0);
        }
        if let Some(lock) = state.locks.get(key).and_then(Weak::upgrade) {
            return lock;
        }
        let lock = Arc::new(Mutex::new(()));
        state.locks.insert(key.clone(), Arc::downgrade(&lock));
        lock
    }

    fn store<T>(&self, key: ArtifactKey, value: &Arc<T>)
    where
        T: Any + Send + Sync,
    {
        let erased: Arc<ErasedPrepared> = value.clone();
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        if let Some((_, cached)) = state.entries.iter_mut().find(|(cached, _)| cached == &key) {
            *cached = erased;
            return;
        }
        while state.entries.len() >= Self::MAX_ENTRIES {
            state.entries.remove(0);
        }
        state.entries.push((key, erased));
    }

    fn get_or_load<T, F>(&self, key: ArtifactKey, load: F) -> Result<Arc<T>, DataError>
    where
        T: Any + Send + Sync,
        F: FnOnce() -> Result<T, DataError>,
    {
        if let Some(value) = self.lookup::<T>(&key) {
            return Ok(value);
        }
        let lock = self.key_lock(&key);
        let _guard = lock.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(value) = self.lookup::<T>(&key) {
            return Ok(value);
        }
        let value = Arc::new(load()?);
        self.store(key, &value);
        Ok(value)
    }
}

#[derive(Default)]
struct CacheState {
    entries: HashMap<CacheKey, Weak<ErasedPrepared>>,
    locks: HashMap<CacheKey, Weak<Mutex<()>>>,
}

#[derive(Default)]
struct PreparedSourceCache {
    state: Mutex<CacheState>,
}

impl PreparedSourceCache {
    const PRUNE_THRESHOLD: usize = 64;

    fn global() -> &'static Self {
        static CACHE: OnceLock<PreparedSourceCache> = OnceLock::new();
        CACHE.get_or_init(Self::default)
    }

    fn lookup<T>(&self, key: &CacheKey) -> Option<Arc<T>>
    where
        T: Any + Send + Sync,
    {
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        let weak = state.entries.get(key)?;
        let Some(erased) = weak.upgrade() else {
            state.entries.remove(key);
            return None;
        };
        erased.downcast::<T>().ok()
    }

    fn key_lock(&self, key: &CacheKey) -> Arc<Mutex<()>> {
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        if state.locks.len() >= Self::PRUNE_THRESHOLD {
            state.locks.retain(|_, lock| lock.strong_count() > 0);
        }
        if let Some(lock) = state.locks.get(key).and_then(Weak::upgrade) {
            return lock;
        }
        let lock = Arc::new(Mutex::new(()));
        state.locks.insert(key.clone(), Arc::downgrade(&lock));
        lock
    }

    fn store<T>(&self, key: &CacheKey, value: &Arc<T>)
    where
        T: Any + Send + Sync,
    {
        let erased: Arc<ErasedPrepared> = value.clone();
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        if state.entries.len() >= Self::PRUNE_THRESHOLD {
            state.entries.retain(|_, entry| entry.strong_count() > 0);
        }
        state.entries.insert(key.clone(), Arc::downgrade(&erased));
    }

    fn get_or_prepare<T, F>(&self, key: SourceIdentity, prepare: F) -> Result<Arc<T>, DataError>
    where
        T: Any + Send + Sync,
        F: FnOnce() -> Result<T, DataError>,
    {
        let key = CacheKey::new::<T>(key);
        if let Some(value) = self.lookup::<T>(&key) {
            return Ok(value);
        }
        let lock = self.key_lock(&key);
        let _guard = lock.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(value) = self.lookup::<T>(&key) {
            return Ok(value);
        }
        let value = Arc::new(prepare()?);
        self.store(&key, &value);
        Ok(value)
    }
}

pub(crate) fn shared_prepared_source<T, F>(
    paths: &[PathBuf],
    prepare: F,
) -> Result<Arc<T>, DataError>
where
    T: Any + Send + Sync,
    F: FnOnce() -> Result<T, DataError>,
{
    let Some(key) = SourceIdentity::from_paths(paths) else {
        return prepare().map(Arc::new);
    };
    PreparedSourceCache::global().get_or_prepare(key, prepare)
}

pub(crate) fn shared_file_artifact<T, F>(
    paths: &[PathBuf],
    namespace: &'static str,
    key: String,
    prepare: F,
) -> Result<Arc<T>, DataError>
where
    T: Any + Send + Sync,
    F: FnOnce() -> Result<T, DataError>,
{
    let Some(source) = SourceIdentity::from_paths(paths) else {
        return prepare().map(Arc::new);
    };
    let key = ArtifactKey {
        namespace,
        type_id: TypeId::of::<T>(),
        source,
        key,
    };
    ArtifactCache::global().get_or_load(key, prepare)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TempWorkspace;
    use std::{
        fs,
        sync::{
            atomic::{AtomicUsize, Ordering},
            Arc, Barrier,
        },
        thread,
    };

    struct TestSource {
        drops: Arc<AtomicUsize>,
    }

    impl Drop for TestSource {
        fn drop(&mut self) {
            self.drops.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn source_file(name: &str) -> (TempWorkspace, PathBuf) {
        let workspace = TempWorkspace::new("prepared-cache-test").unwrap();
        let path = workspace.path().join(name);
        fs::write(&path, b"initial").unwrap();
        (workspace, path)
    }

    fn identity(path: &PathBuf) -> SourceIdentity {
        SourceIdentity::from_paths(std::slice::from_ref(path)).unwrap()
    }

    #[test]
    fn prepared_sources_are_shared_while_alive_and_released_after_drop() {
        let cache = PreparedSourceCache::default();
        let (_workspace, path) = source_file("source.bin");
        let key = identity(&path);
        let created = AtomicUsize::new(0);
        let drops = Arc::new(AtomicUsize::new(0));
        let prepare = || {
            created.fetch_add(1, Ordering::SeqCst);
            Ok(TestSource {
                drops: Arc::clone(&drops),
            })
        };

        let first = cache.get_or_prepare(key.clone(), &prepare).unwrap();
        let second = cache.get_or_prepare(key.clone(), &prepare).unwrap();
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(created.load(Ordering::SeqCst), 1);

        drop(first);
        assert_eq!(drops.load(Ordering::SeqCst), 0);
        drop(second);
        assert_eq!(drops.load(Ordering::SeqCst), 1);

        let third = cache.get_or_prepare(key, &prepare).unwrap();
        assert_eq!(created.load(Ordering::SeqCst), 2);
        drop(third);
    }

    #[test]
    fn source_identity_changes_when_a_dependency_changes() {
        let (_workspace, path) = source_file("source.bin");
        let first = identity(&path);
        fs::write(&path, b"changed-length").unwrap();
        let second = identity(&path);
        assert_ne!(first, second);

        let second_path = path.with_file_name("other.bin");
        fs::write(&second_path, b"other").unwrap();
        let one = SourceIdentity::from_paths(std::slice::from_ref(&path)).unwrap();
        let two = SourceIdentity::from_paths(&[path.clone(), second_path.clone()]).unwrap();
        assert_ne!(one, two);
    }

    #[test]
    fn concurrent_preparations_share_one_instance() {
        let cache = Arc::new(PreparedSourceCache::default());
        let (_workspace, path) = source_file("source.bin");
        let key = identity(&path);
        let created = Arc::new(AtomicUsize::new(0));
        let drops = Arc::new(AtomicUsize::new(0));
        let barrier = Arc::new(Barrier::new(8));

        let handles: Vec<_> = (0..8)
            .map(|_| {
                let cache = Arc::clone(&cache);
                let key = key.clone();
                let created = Arc::clone(&created);
                let drops = Arc::clone(&drops);
                let barrier = Arc::clone(&barrier);
                thread::spawn(move || {
                    barrier.wait();
                    cache
                        .get_or_prepare(key, || {
                            created.fetch_add(1, Ordering::SeqCst);
                            thread::sleep(std::time::Duration::from_millis(25));
                            Ok(TestSource { drops })
                        })
                        .unwrap()
                })
            })
            .collect();

        let values: Vec<_> = handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect();
        assert_eq!(created.load(Ordering::SeqCst), 1);
        assert!(values.iter().all(|value| Arc::ptr_eq(value, &values[0])));
        drop(values);
        assert_eq!(drops.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn failed_preparation_is_not_cached() {
        let cache = PreparedSourceCache::default();
        let (_workspace, path) = source_file("source.bin");
        let key = identity(&path);
        let attempts = AtomicUsize::new(0);

        for _ in 0..2 {
            let result = cache.get_or_prepare::<TestSource, _>(key.clone(), || {
                attempts.fetch_add(1, Ordering::SeqCst);
                Err(DataError("failed".into()))
            });
            assert!(result.is_err());
        }
        assert_eq!(attempts.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn distinct_prepared_types_with_the_same_source_do_not_collide() {
        struct FirstSource;
        struct SecondSource;

        let cache = PreparedSourceCache::default();
        let (_workspace, path) = source_file("source.bin");
        let key = identity(&path);
        let first = cache
            .get_or_prepare::<FirstSource, _>(key.clone(), || Ok(FirstSource))
            .unwrap();
        let _second = cache
            .get_or_prepare::<SecondSource, _>(key.clone(), || Ok(SecondSource))
            .unwrap();
        let first_again = cache
            .get_or_prepare::<FirstSource, _>(key, || panic!("first source was evicted"))
            .unwrap();
        assert!(Arc::ptr_eq(&first, &first_again));
    }
}
