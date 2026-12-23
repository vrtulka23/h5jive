//! Pane-owned, bounded reads for table cells and coordinate labels.
use super::{background_job::BackgroundJob, model::NoticeKind, App};
use crate::core::{format_value, open_dataset_reader, DatasetVersion, RegionKey, Selection};
use h5jive_data::Region;
use std::sync::Arc;

type CachedRead<T> = Arc<Result<T, String>>;

pub(in crate::app) const TABLE_REGION_ROWS: usize = 128;

pub(in crate::app) fn table_block_range(block: usize, rows: usize) -> (usize, usize) {
    let start = block.saturating_mul(TABLE_REGION_ROWS).min(rows);
    let end = start.saturating_add(TABLE_REGION_ROWS).min(rows);
    (start, end)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TextReadKey {
    version: DatasetVersion,
    selection: Selection,
    limit: usize,
    scalar: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CoordinateReadKey {
    version: DatasetVersion,
    selection: Selection,
    variable: String,
    axis: usize,
    start: usize,
    count: usize,
    decimals: usize,
}

#[derive(Default)]
pub(in crate::app) struct TableReads {
    region_job: BackgroundJob<RegionKey, Region>,
    cancelled_regions: Vec<RegionKey>,
    protected_regions: Vec<RegionKey>,
    last_visible_row_start: Option<usize>,
    text_job: BackgroundJob<TextReadKey, Vec<String>>,
    text_cache: Option<(TextReadKey, CachedRead<Vec<String>>)>,
    coordinate_job: BackgroundJob<CoordinateReadKey, Vec<Option<String>>>,
    cancelled_coordinates: Vec<CoordinateReadKey>,
}

impl TableReads {
    pub(in crate::app) fn is_busy(&self) -> bool {
        self.region_job.is_busy() || self.text_job.is_busy() || self.coordinate_job.is_busy()
    }

    pub(in crate::app) fn cancel(&mut self) {
        if let Some(key) = self.region_job.key() {
            self.cancelled_regions.push(key.clone());
        }
        if let Some(key) = self.coordinate_job.key() {
            self.cancelled_coordinates.push(key.clone());
        }
        self.region_job.cancel();
        self.text_job.cancel();
        self.coordinate_job.cancel();
    }

    pub(in crate::app) fn reset(&mut self) {
        self.region_job.reset();
        self.text_job.reset();
        self.coordinate_job.reset();
        self.text_cache = None;
        self.cancelled_regions.clear();
        self.protected_regions.clear();
        self.last_visible_row_start = None;
        self.cancelled_coordinates.clear();
    }

    pub(in crate::app) fn scroll_direction(&mut self, row_start: usize) -> i8 {
        let direction = match self.last_visible_row_start {
            Some(previous) if row_start > previous => 1,
            Some(previous) if row_start < previous => -1,
            _ => 0,
        };
        self.last_visible_row_start = Some(row_start);
        direction
    }
}

impl Drop for TableReads {
    fn drop(&mut self) {
        // A pane may disappear while native I/O is still completing.
        self.cancel();
    }
}

impl App {
    pub(in crate::app) fn poll_table_reads(&mut self) {
        if let Some((key, result)) = self
            .pane
            .table_reads
            .region_job
            .poll("Table reader stopped unexpectedly")
        {
            if let Err(error) = &result {
                self.show_notice(
                    NoticeKind::Error,
                    format!("Could not read table data: {error}"),
                );
            }
            if let Some(index) = self
                .pane
                .region_cache
                .iter()
                .position(|(cached, _)| cached == &key)
            {
                self.pane.region_cache.remove(index);
            }
            let protected = self.pane.table_reads.protected_regions.clone();
            while self.pane.region_cache.len() >= self.settings.region_cache_entries {
                let Some(index) = self
                    .pane
                    .region_cache
                    .iter()
                    .position(|(cached, _)| !protected.contains(cached))
                else {
                    break;
                };
                self.pane.region_cache.remove(index);
            }
            self.pane.region_cache.push((key, Arc::new(result)));
        }
        if let Some((key, result)) = self
            .pane
            .table_reads
            .text_job
            .poll("Text reader stopped unexpectedly")
        {
            if let Err(error) = &result {
                self.show_notice(
                    NoticeKind::Error,
                    format!("Could not read text values: {error}"),
                );
            }
            self.pane.table_reads.text_cache = Some((key, Arc::new(result)));
        }
        if let Some((key, result)) = self
            .pane
            .table_reads
            .coordinate_job
            .poll("Coordinate reader stopped unexpectedly")
        {
            if let Err(error) = &result {
                self.show_notice(
                    NoticeKind::Error,
                    format!("Could not read coordinate values: {error}"),
                );
            }
            if self
                .pane
                .coordinate_value_cache
                .len()
                .saturating_add(key.count)
                > self.settings.coordinate_cache_entries
            {
                self.pane.coordinate_value_cache.clear();
            }
            for offset in 0..key.count {
                let value = result
                    .as_ref()
                    .ok()
                    .and_then(|values| values.get(offset))
                    .cloned()
                    .flatten();
                self.pane
                    .coordinate_value_cache
                    .insert((key.axis, key.start + offset), value);
            }
        }
    }

    /// Cache misses schedule work and leave the frame free to draw other controls.
    pub(crate) fn cached_region(&mut self, key: &RegionKey) -> Option<CachedRead<Region>> {
        if let Some(value) = self.touch_cached_region(key) {
            return Some(value);
        }
        let _ = self.start_region_read(key);
        None
    }

    pub(in crate::app) fn prefetch_region(&mut self, key: &RegionKey) -> bool {
        self.touch_cached_region(key).is_some() || self.start_region_read(key)
    }

    pub(in crate::app) fn protect_table_regions(&mut self, keys: Vec<RegionKey>) {
        self.pane.table_reads.protected_regions = keys;
    }

    fn touch_cached_region(&mut self, key: &RegionKey) -> Option<CachedRead<Region>> {
        let index = self
            .pane
            .region_cache
            .iter()
            .position(|(cached, _)| cached == key)?;
        let entry = self.pane.region_cache.remove(index);
        let value = Arc::clone(&entry.1);
        self.pane.region_cache.push(entry);
        Some(value)
    }

    fn start_region_read(&mut self, key: &RegionKey) -> bool {
        if self.file_mutation_busy()
            || self.pane.table_reads.region_job.is_busy()
            || self.pane.table_reads.cancelled_regions.contains(key)
        {
            return false;
        }
        let path = self.session.file_paths[key.file].clone();
        let request = key.clone();
        self.pane
            .table_reads
            .region_job
            .start(key.clone(), move |cancelled| {
                if cancelled() {
                    return Err("Table read cancelled".into());
                }
                let file = open_dataset_reader(&path)?;
                if cancelled() {
                    return Err("Table read cancelled".into());
                }
                file.masked_region_with_encoding(
                    &request.path,
                    &request.start,
                    &request.count,
                    request.version.encoding,
                )
                .map_err(|error| error.to_string())
            });
        true
    }

    pub(in crate::app) fn cached_text_values(
        &mut self,
        selection: &Selection,
        scalar: bool,
    ) -> Option<CachedRead<Vec<String>>> {
        let key = TextReadKey {
            version: self.dataset_version(selection.file),
            selection: selection.clone(),
            limit: self.settings.table_text_value_limit,
            scalar,
        };
        if let Some((cached, value)) = &self.pane.table_reads.text_cache {
            if cached == &key {
                return Some(Arc::clone(value));
            }
        }
        if !self.file_mutation_busy()
            && !self.pane.table_reads.text_job.is_busy()
            && !self.pane.table_reads.text_job.is_cancelled_for(&key)
        {
            let path = self.session.file_paths[selection.file].clone();
            let request = key.clone();
            self.pane.table_reads.text_job.start(key, move |cancelled| {
                if cancelled() {
                    return Err("Text read cancelled".into());
                }
                let file = open_dataset_reader(&path)?;
                if cancelled() {
                    return Err("Text read cancelled".into());
                }
                if request.scalar {
                    file.scalar_text(&request.selection.path)
                        .map(|value| vec![value])
                } else {
                    file.text_values(&request.selection.path, request.limit)
                }
                .map_err(|error| error.to_string())
            });
        }
        None
    }

    pub(in crate::app) fn request_coordinate_values(
        &mut self,
        selection: &Selection,
        variable: String,
        axis: usize,
        start: usize,
        count: usize,
    ) {
        if self.file_mutation_busy() || self.pane.table_reads.coordinate_job.is_busy() {
            return;
        }
        // Split requests to fit the user's cache budget as well as the backend ceiling.
        let count = count
            .min(self.settings.coordinate_cache_entries)
            .min(h5jive_data::REGION_VALUE_LIMIT);
        let key = CoordinateReadKey {
            version: self.dataset_version(selection.file),
            selection: selection.clone(),
            variable,
            axis,
            start,
            count,
            decimals: self.settings.display_decimals,
        };
        if self.pane.table_reads.cancelled_coordinates.contains(&key) {
            return;
        }
        let path = self.session.file_paths[selection.file].clone();
        let request = key.clone();
        self.pane
            .table_reads
            .coordinate_job
            .start(key, move |cancelled| {
                if cancelled() {
                    return Err("Coordinate read cancelled".into());
                }
                let file = open_dataset_reader(&path)?;
                if cancelled() {
                    return Err("Coordinate read cancelled".into());
                }
                let rank = file
                    .dataset_info(&request.variable)
                    .map_err(|error| error.to_string())?
                    .shape
                    .len();
                let values = if rank == 2 {
                    file.masked_region(&request.variable, &[0, request.start], &[1, request.count])
                } else {
                    file.masked_region(&request.variable, &[request.start], &[request.count])
                }
                .map_err(|error| error.to_string())?;
                Ok((0..request.count)
                    .map(|offset| {
                        values.data.get(offset).map(|&value| {
                            if values.is_missing(offset) {
                                "Fill".into()
                            } else {
                                format_value(value, request.decimals)
                            }
                        })
                    })
                    .collect())
            });
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        DatasetState, MetadataState, PaneState, ResourceMonitor, SessionState, Settings, ViewMode,
        WorkspaceState,
    };
    use super::*;
    use h5jive_data::{canonical_path, File};
    use hdf5_metno::{types::VarLenUnicode, File as H5File};
    use std::{
        path::PathBuf,
        str::FromStr,
        sync::{
            atomic::{AtomicBool, Ordering},
            Barrier,
        },
        time::{Duration, Instant},
    };

    impl App {
        pub(in crate::app) fn start_blocked_table_read_for_test(
            &mut self,
            key: RegionKey,
            gate: Arc<Barrier>,
        ) {
            self.pane
                .region_cache
                .push((key.clone(), Arc::new(Err("completed cache".into()))));
            self.pane.table_reads.region_job.start(key, move |_| {
                gate.wait();
                Err("discarded late result".into())
            });
        }
    }

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "h5jive-table-reads-{}-{}.h5",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let file = H5File::create(&path).unwrap();
            let packed = file
                .new_dataset_builder()
                .with_data(&[0_i16, -9])
                .create("packed")
                .unwrap();
            packed
                .new_attr::<i16>()
                .create("_FillValue")
                .unwrap()
                .write_scalar(&-9)
                .unwrap();
            packed
                .new_attr::<f64>()
                .create("scale_factor")
                .unwrap()
                .write_scalar(&2.0)
                .unwrap();
            packed
                .new_attr::<f64>()
                .create("add_offset")
                .unwrap()
                .write_scalar(&-9.0)
                .unwrap();
            file.new_dataset::<f64>()
                .create("scalar")
                .unwrap()
                .write_scalar(&12.5)
                .unwrap();
            let text = [
                VarLenUnicode::from_str("alpha").unwrap(),
                VarLenUnicode::from_str("beta").unwrap(),
            ];
            file.new_dataset_builder()
                .with_data(&text)
                .create("text")
                .unwrap();
            file.new_dataset::<VarLenUnicode>()
                .create("text_scalar")
                .unwrap()
                .write_scalar(&text[0])
                .unwrap();
            Self(path)
        }

        fn app(&self) -> App {
            let settings = Settings::load().unwrap();
            App {
                session: SessionState::new(
                    vec![File::open(&self.0).unwrap()],
                    &[(self.0.clone(), None)],
                    None,
                ),
                workspace: WorkspaceState::new(&settings),
                dataset: DatasetState::new(),
                metadata: MetadataState::default(),
                pane: PaneState::new(&settings, ViewMode::Data),
                resource_monitor: ResourceMonitor::new(),
                gpu_initialized: Arc::new(AtomicBool::new(false)),
                wayland_session: false,
                forwarded_x11: false,
                display_backend: None,
                settings,
            }
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    fn finish_reads(app: &mut App) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while app.pane.table_reads.is_busy() {
            assert!(Instant::now() < deadline, "table reader did not finish");
            app.poll_table_reads();
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn region_key(app: &App, path: &str, scalar: bool) -> RegionKey {
        RegionKey {
            version: app.dataset_version(0),
            file: 0,
            path: path.into(),
            start: if scalar { vec![] } else { vec![0] },
            count: if scalar { vec![] } else { vec![2] },
        }
    }

    fn region_slice_key(app: &App, path: &str, start: usize, count: usize) -> RegionKey {
        RegionKey {
            version: app.dataset_version(0),
            file: 0,
            path: path.into(),
            start: vec![start],
            count: vec![count],
        }
    }

    #[test]
    fn small_row_movements_reuse_the_same_row_block_key() {
        let slice = crate::core::TableSlice {
            row_axis: Some(0),
            column_axis: 1,
            pinned: vec![0, 0],
        };
        let shape = [1024, 3];
        let key_for = |row_start: usize| {
            let block = row_start / TABLE_REGION_ROWS;
            let (block_start, block_end) = table_block_range(block, shape[0]);
            let (start, count) = slice.region(&shape, block_start, block_end, 0, 3);
            RegionKey {
                version: DatasetVersion::default(),
                file: 0,
                path: "/values".into(),
                start,
                count,
            }
        };
        assert_eq!(key_for(10), key_for(24));
        assert_ne!(key_for(10), key_for(128));
        assert_eq!(table_block_range(7, 1024), (896, 1024));
        assert_eq!(table_block_range(8, 1024), (1024, 1024));
    }

    #[test]
    fn scroll_direction_tracks_visible_row_movement() {
        let mut reads = TableReads::default();
        assert_eq!(reads.scroll_direction(10), 0);
        assert_eq!(reads.scroll_direction(10), 0);
        assert_eq!(reads.scroll_direction(12), 1);
        assert_eq!(reads.scroll_direction(8), -1);
    }

    #[test]
    fn touching_a_cached_region_moves_it_to_the_back_of_the_cache() {
        let fixture = Fixture::new();
        let mut app = fixture.app();
        app.settings.region_cache_entries = 2;
        let first = region_slice_key(&app, "/packed", 0, 1);
        let second = region_slice_key(&app, "/packed", 1, 1);
        let third = region_slice_key(&app, "/packed", 0, 2);
        for key in [&first, &second] {
            assert!(app.cached_region(key).is_none());
            finish_reads(&mut app);
            assert!(app.cached_region(key).is_some());
        }
        assert!(app.cached_region(&first).is_some());
        assert!(app.cached_region(&third).is_none());
        finish_reads(&mut app);
        assert!(app.cached_region(&first).is_some());
        assert!(app.cached_region(&second).is_none());
        assert_eq!(app.session.notices.iter().count(), 0);
    }

    #[test]
    fn protected_visible_blocks_survive_cache_eviction() {
        let fixture = Fixture::new();
        let mut app = fixture.app();
        app.settings.region_cache_entries = 2;
        let visible = region_slice_key(&app, "/packed", 0, 1);
        let older = region_slice_key(&app, "/packed", 1, 1);
        let incoming = region_slice_key(&app, "/packed", 0, 2);
        for key in [&visible, &older] {
            assert!(app.cached_region(key).is_none());
            finish_reads(&mut app);
            assert!(app.cached_region(key).is_some());
        }
        app.protect_table_regions(vec![visible.clone()]);
        assert!(app.cached_region(&incoming).is_none());
        finish_reads(&mut app);
        assert!(app.cached_region(&visible).is_some());
        assert!(app.cached_region(&older).is_none());
    }

    #[test]
    fn table_regions_load_asynchronously_and_preserve_decoded_fill_collisions() {
        let fixture = Fixture::new();
        let mut app = fixture.app();
        app.pane.value_visibility.encoding = h5jive_data::ValueEncoding::Physical;
        let key = region_key(&app, "/packed", false);
        assert!(app.cached_region(&key).is_none());
        finish_reads(&mut app);
        let cached = app.cached_region(&key).unwrap();
        let region = cached.as_ref().as_ref().unwrap();
        assert_eq!(region.finite_at(0), Some(-9.0));
        assert!(region.is_missing(1));
        assert!(Arc::ptr_eq(&cached, &app.cached_region(&key).unwrap()));
        app.pane.value_visibility.encoding = h5jive_data::ValueEncoding::Stored;
        app.clear_selected_dataset_views();
        let stored = region_key(&app, "/packed", false);
        assert!(app.cached_region(&stored).is_none());
        finish_reads(&mut app);
        assert_eq!(
            app.cached_region(&stored)
                .unwrap()
                .as_ref()
                .as_ref()
                .unwrap()
                .finite_at(0),
            Some(0.0)
        );
    }

    #[test]
    fn cancelled_table_reads_keep_completed_caches_and_discard_late_results() {
        let fixture = Fixture::new();
        let mut app = fixture.app();
        let completed = region_key(&app, "/scalar", true);
        assert!(app.cached_region(&completed).is_none());
        finish_reads(&mut app);
        let cached = app.cached_region(&completed).unwrap();
        let blocked = region_key(&app, "/packed", false);
        let gate = Arc::new(Barrier::new(2));
        let worker_gate = Arc::clone(&gate);
        let finished = Arc::new(AtomicBool::new(false));
        let worker_finished = Arc::clone(&finished);
        app.pane
            .table_reads
            .region_job
            .start(blocked.clone(), move |_| {
                worker_gate.wait();
                worker_finished.store(true, Ordering::Release);
                Err("late result must never become a notice or cache entry".into())
            });
        app.pane.table_reads.cancel();
        assert!(Arc::ptr_eq(
            &cached,
            &app.cached_region(&completed).unwrap()
        ));
        assert!(app.cached_region(&blocked).is_none());
        assert!(!app.pane.table_reads.is_busy());
        gate.wait();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !finished.load(Ordering::Acquire) {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        app.poll_table_reads();
        assert_eq!(app.pane.region_cache.len(), 1);
        assert_eq!(app.session.notices.iter().count(), 0);
        app.session.file_revisions[0] += 1;
        app.clear_selected_dataset_views();
        let revised = region_key(&app, "/packed", false);
        assert!(app.cached_region(&revised).is_none());
        finish_reads(&mut app);
        assert!(app.cached_region(&revised).unwrap().is_ok());
    }

    #[test]
    fn table_scalars_and_text_are_cached_and_respect_the_runtime_text_limit() {
        let fixture = Fixture::new();
        let mut app = fixture.app();
        let scalar = region_key(&app, "/scalar", true);
        assert!(app.cached_region(&scalar).is_none());
        let text_scalar = Selection {
            file: 0,
            path: "/text_scalar".into(),
        };
        assert!(app.cached_text_values(&text_scalar, true).is_none());
        finish_reads(&mut app);
        assert_eq!(
            app.cached_region(&scalar)
                .unwrap()
                .as_ref()
                .as_ref()
                .unwrap()
                .data,
            [12.5]
        );
        assert_eq!(
            app.cached_text_values(&text_scalar, true)
                .unwrap()
                .as_ref()
                .as_ref()
                .unwrap(),
            &["alpha"]
        );
        let text = Selection {
            file: 0,
            path: "/text".into(),
        };
        assert!(app.cached_text_values(&text, false).is_none());
        finish_reads(&mut app);
        let cached = app.cached_text_values(&text, false).unwrap();
        assert_eq!(cached.as_ref().as_ref().unwrap(), &["alpha", "beta"]);
        assert!(Arc::ptr_eq(
            &cached,
            &app.cached_text_values(&text, false).unwrap()
        ));
        app.settings.table_text_value_limit = 1;
        assert!(app.cached_text_values(&text, false).is_none());
        finish_reads(&mut app);
        assert!(app
            .cached_text_values(&text, false)
            .unwrap()
            .as_ref()
            .as_ref()
            .unwrap_err()
            .contains("limit is 1"));
        assert_eq!(
            app.session
                .notices
                .iter()
                .filter(|notice| notice.kind == NoticeKind::Error)
                .count(),
            1
        );
        app.poll_table_reads();
        assert_eq!(app.session.notices.iter().count(), 1);
    }

    #[test]
    fn write_admission_rejects_the_same_file_opened_through_hard_links() {
        let fixture = Fixture::new();
        let alias = fixture.0.with_extension("alias.h5");
        std::fs::hard_link(&fixture.0, &alias).unwrap();
        {
            let mut app = fixture.app();
            app.session.files.push(File::open(&alias).unwrap());
            app.session.file_paths.push(canonical_path(&alias));
            assert!(app
                .file_mutation_admission(Some(0), false)
                .unwrap_err()
                .contains("same file"));
            assert!(app
                .file_mutation_admission(Some(1), false)
                .unwrap_err()
                .contains("same file"));
        }
        std::fs::remove_file(alias).unwrap();
    }

    #[test]
    fn coordinate_values_load_asynchronously_with_bounded_label_caches() {
        let fixture = Fixture::new();
        let mut app = fixture.app();
        app.settings.coordinate_cache_entries = 1;
        let selection = Selection {
            file: 0,
            path: "/packed".into(),
        };
        app.request_coordinate_values(&selection, "/packed".into(), 0, 0, 2);
        assert!(app.pane.coordinate_value_cache.is_empty());
        finish_reads(&mut app);
        assert_eq!(app.cached_coordinate_label(0, 0), "0");
        assert_eq!(app.cached_coordinate_label(0, 1), "1");
        app.request_coordinate_values(&selection, "/packed".into(), 0, 1, 1);
        finish_reads(&mut app);
        assert_eq!(app.pane.coordinate_value_cache.len(), 1);
        assert_eq!(app.cached_coordinate_label(0, 1), "1 (Fill)");
    }
}
