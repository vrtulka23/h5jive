use super::*;

impl App {
    pub(super) fn refinement_settled(activity: Option<Instant>) -> bool {
        activity.is_none_or(|at| at.elapsed() >= REFINEMENT_IDLE)
    }

    pub(super) fn note_heatmap_navigation(&mut self) {
        self.heatmap.navigation_at = Some(Instant::now());
        let tile_cancelled = self.heatmap.tile_job.reset();
        let view_cancelled = self.heatmap.view_overview_job.reset();
        if tile_cancelled || view_cancelled {
            self.heatmap
                .refine_generation
                .fetch_add(1, Ordering::Relaxed);
        }
    }

    pub(super) fn note_volume_zoom(&mut self) {
        self.volume.navigation_at = Some(Instant::now());
        let overview = self.volume.applied_slice.as_ref();
        if self
            .volume
            .job
            .key()
            .is_some_and(|key| Some(&key.slice) != overview)
        {
            self.volume
                .refine_generation
                .fetch_add(1, Ordering::Relaxed);
            self.volume.job.reset();
        }
        if self.volume.raster_job.take().is_some() {
            self.volume
                .raster_generation
                .fetch_add(1, Ordering::Relaxed);
        }
    }

    pub(super) fn switch_view(&mut self, view: ViewMode) {
        if self.workspace.view == view {
            return;
        }
        let keep_map_job = matches!(self.workspace.view, ViewMode::WorldMap | ViewMode::Globe)
            && matches!(view, ViewMode::WorldMap | ViewMode::Globe);
        self.workspace
            .view_load_generation
            .fetch_add(1, Ordering::Relaxed);
        self.heatmap.tile_job.reset();
        self.heatmap.overview_job.reset();
        self.heatmap.view_overview_job.reset();
        self.heatmap.range_job.reset();
        self.profile.job.reset();
        self.volume.job.reset();
        self.volume.raster_job = None;
        self.volume.raster_cancelled = None;
        if !keep_map_job {
            self.geo.map_job.reset();
            self.geo.map_load_generation.fetch_add(1, Ordering::Relaxed);
        }
        if !matches!(view, ViewMode::WorldMap | ViewMode::Globe) {
            self.geo.earth_background_job.reset();
        }
        self.heatmap.navigation_at = None;
        self.volume.navigation_at = None;
        self.workspace.view = view;
        if let Some(active) = self.workspace.dual_view.as_ref().map(|dual| dual.active) {
            self.workspace.dual_views[active] = Some(view);
        }
        if view != ViewMode::Globe {
            self.geo.globe_rotation = None;
        }
    }

    pub(super) fn with_inactive_view_state<R>(
        &mut self,
        f: impl FnOnce(&mut App) -> R,
    ) -> Option<R> {
        let mut state = self.workspace.dual_view.as_mut()?.inactive.take()?;
        state.swap_with_app(self);
        let result = f(self);
        state.swap_with_app(self);
        if let Some(dual) = self.workspace.dual_view.as_mut() {
            dual.inactive = Some(state);
        }
        Some(result)
    }

    pub(super) fn poll_heatmap_tile(
        &mut self,
        key: HeatmapKey,
        shape: &[usize],
        replacement: f64,
        allow_start: bool,
    ) {
        if let Some((running, image)) = self
            .heatmap
            .tile_job
            .poll("Could not load 2D tile: worker stopped unexpectedly.")
        {
            let image = image.map(Arc::new);
            if let Err(error) = &image {
                self.session
                    .notices
                    .error(format!("Could not load 2D tile: {error}"));
            }
            if let Ok(data) = &image {
                self.heatmap.tiles.retain(|(cached, _)| cached != &running);
                self.heatmap.tiles.push((running.clone(), Arc::clone(data)));
                if self.heatmap.tiles.len() > 4 {
                    self.heatmap.tiles.remove(0);
                }
            }
            self.heatmap.cache = Some((running, image));
        }
        if self
            .heatmap
            .cache
            .as_ref()
            .is_some_and(|(cached, _)| cached == &key)
        {
            return;
        }
        if let Some((_, image)) = self.heatmap.tiles.iter().find(|(cached, _)| cached == &key) {
            self.heatmap.cache = Some((key, Ok(Arc::clone(image))));
            return;
        }
        if self.heatmap.tile_job.is_cancelled_for(&key) {
            return;
        }
        if self.heatmap.tile_job.is_busy() || !allow_start {
            return;
        }
        let file_path = self.session.file_paths[key.file].clone();
        let dataset_path = key.path.clone();
        let slice = key.slice.clone();
        let bounds = key.bounds;
        let shape = shape.to_vec();
        let encoding = key.version.encoding;
        let generation = Arc::clone(&self.workspace.view_load_generation);
        let expected = generation.load(Ordering::Relaxed);
        let refinement = Arc::clone(&self.heatmap.refine_generation);
        let expected_refinement = refinement.load(Ordering::Relaxed);
        self.heatmap.tile_job.start(key, move |job_cancelled| {
            let cancelled = || {
                job_cancelled()
                    || generation.load(Ordering::Relaxed) != expected
                    || refinement.load(Ordering::Relaxed) != expected_refinement
            };
            if cancelled() {
                return Err("2D tile work was cancelled".into());
            }
            open_dataset_reader(&file_path).and_then(|file| {
                load_heatmap_tile_with_cancel(
                    &file,
                    &dataset_path,
                    &shape,
                    &slice,
                    bounds,
                    replacement,
                    encoding,
                    &cancelled,
                )
            })
        });
    }

    pub(super) fn poll_heatmap_overview(
        &mut self,
        selection: &Selection,
        shape: &[usize],
        slice: &TableSlice,
        grid: [usize; 2],
    ) {
        let bounds = [0, slice.rows(shape), 0, slice.columns(shape)];
        let key = HeatmapOverviewKey {
            version: self.dataset_version(selection.file),
            file: selection.file,
            path: selection.path.clone(),
            slice: slice.clone(),
            bounds,
            grid,
        };
        if self
            .heatmap
            .overview_cache
            .as_ref()
            .is_some_and(|(cached, _)| cached == &key)
        {
            return;
        }
        if self.heatmap.overview_job.is_cancelled_for(&key) {
            return;
        }
        self.heatmap.overview_cache = None;
        if self.heatmap.overview_job.key() == Some(&key) {
            if let Some(error) = self
                .heatmap
                .overview_job
                .finish_into(&mut self.heatmap.overview_cache, "Overview worker stopped")
            {
                self.session
                    .notices
                    .error(format!("Could not load 2D overview: {error}"));
            }
            return;
        }
        self.heatmap.overview_job.cancel();
        let file_path = self.session.file_paths[selection.file].clone();
        let path = selection.path.clone();
        let shape = shape.to_vec();
        let slice = slice.clone();
        let encoding = key.version.encoding;
        let generation = Arc::clone(&self.workspace.view_load_generation);
        let expected = generation.load(Ordering::Relaxed);
        self.heatmap.overview_job.start(key, move |job_cancelled| {
            let cancelled = || job_cancelled() || generation.load(Ordering::Relaxed) != expected;
            if cancelled() {
                return Err("2D overview work was cancelled".into());
            }
            open_dataset_reader(&file_path).and_then(|file| {
                load_heatmap_overview_with_cancel(
                    &file, &path, &shape, &slice, bounds, grid, encoding, &cancelled,
                )
            })
        });
    }

    pub(super) fn poll_heatmap_view_overview(
        &mut self,
        selection: &Selection,
        shape: &[usize],
        slice: &TableSlice,
        bounds: [usize; 4],
        grid: [usize; 2],
        allow_start: bool,
    ) {
        let key = HeatmapOverviewKey {
            version: self.dataset_version(selection.file),
            file: selection.file,
            path: selection.path.clone(),
            slice: slice.clone(),
            bounds,
            grid,
        };
        if self
            .heatmap
            .view_overview_cache
            .as_ref()
            .is_some_and(|(cached, _)| cached == &key)
        {
            return;
        }
        if self.heatmap.view_overview_job.is_cancelled_for(&key) {
            return;
        }
        self.heatmap.view_overview_cache = None;
        if self.heatmap.view_overview_job.key() == Some(&key) {
            if let Some(error) = self.heatmap.view_overview_job.finish_into(
                &mut self.heatmap.view_overview_cache,
                "2D view worker stopped",
            ) {
                self.session
                    .notices
                    .error(format!("Could not load 2D view: {error}"));
            }
            return;
        }
        if self.heatmap.view_overview_job.cancel() {
            self.heatmap
                .refine_generation
                .fetch_add(1, Ordering::Relaxed);
        }
        if !allow_start {
            return;
        }
        let file_path = self.session.file_paths[selection.file].clone();
        let path = selection.path.clone();
        let shape = shape.to_vec();
        let slice = slice.clone();
        let encoding = key.version.encoding;
        let generation = Arc::clone(&self.workspace.view_load_generation);
        let expected = generation.load(Ordering::Relaxed);
        let refinement = Arc::clone(&self.heatmap.refine_generation);
        let expected_refinement = refinement.load(Ordering::Relaxed);
        self.heatmap
            .view_overview_job
            .start(key, move |job_cancelled| {
                let cancelled = || {
                    job_cancelled()
                        || generation.load(Ordering::Relaxed) != expected
                        || refinement.load(Ordering::Relaxed) != expected_refinement
                };
                if cancelled() {
                    return Err("2D view work was cancelled".into());
                }
                open_dataset_reader(&file_path).and_then(|file| {
                    load_heatmap_overview_with_cancel(
                        &file, &path, &shape, &slice, bounds, grid, encoding, &cancelled,
                    )
                })
            });
    }

    pub(super) fn poll_heatmap_range(
        &mut self,
        selection: &Selection,
        shape: &[usize],
        slice: &TableSlice,
        automatic: bool,
    ) {
        if !automatic {
            return;
        }
        let key = HeatmapRangeKey {
            version: self.dataset_version(selection.file),
            file: selection.file,
            path: selection.path.clone(),
            slice: slice.clone(),
        };
        if self
            .heatmap
            .range_cache
            .as_ref()
            .is_some_and(|(cached, _)| cached == &key)
        {
            return;
        }
        if self.heatmap.range_job.is_cancelled_for(&key) {
            return;
        }
        self.heatmap.range_cache = None;
        if self.heatmap.range_job.key() == Some(&key) {
            if let Some(error) = self
                .heatmap
                .range_job
                .finish_into(&mut self.heatmap.range_cache, "Range worker stopped")
            {
                self.session
                    .notices
                    .error(format!("Could not scan 2D range: {error}"));
            }
            return;
        }
        self.heatmap.range_job.cancel();
        let file_path = self.session.file_paths[selection.file].clone();
        let path = selection.path.clone();
        let shape = shape.to_vec();
        let slice = slice.clone();
        let encoding = key.version.encoding;
        let generation = Arc::clone(&self.workspace.view_load_generation);
        let expected = generation.load(Ordering::Relaxed);
        self.heatmap.range_job.start(key, move |job_cancelled| {
            let cancelled = || job_cancelled() || generation.load(Ordering::Relaxed) != expected;
            if cancelled() {
                return Err("2D range work was cancelled".into());
            }
            open_dataset_reader(&file_path).and_then(|file| {
                scan_heatmap_ranges_with_cancel(&file, &path, &shape, &slice, encoding, &|| {
                    cancelled()
                })
            })
        });
    }

    pub(super) fn poll_profile(
        &mut self,
        selection: &Selection,
        shape: &[usize],
        slice: &ProfileSlice,
        resolution: ProfileResolution,
    ) {
        let visibility = ValueVisibility {
            encoding: self.workspace.value_visibility.encoding,
            ..ValueVisibility::default()
        };
        let mut key = ProfileKey {
            source_range: [0, shape[slice.x_axis]],
            version: self.dataset_version(selection.file),
            selection: selection.clone(),
            slice: slice.clone(),
            visibility,
            resolution,
        };
        let same_source = |other: &ProfileKey| {
            other.version == key.version
                && other.selection == key.selection
                && other.slice == key.slice
                && other.visibility == key.visibility
        };
        let source_changed = self
            .profile
            .job
            .key()
            .is_some_and(|active| !same_source(active))
            || self
                .profile
                .cache
                .as_ref()
                .is_some_and(|(cached, _)| !same_source(cached))
            || self
                .profile
                .full_cache
                .as_ref()
                .is_some_and(|(cached, _)| !same_source(cached));
        let resolution_changed = self
            .profile
            .job
            .key()
            .is_some_and(|active| active.resolution != resolution)
            || self
                .profile
                .cache
                .as_ref()
                .is_some_and(|(cached, _)| cached.resolution != resolution)
            || self
                .profile
                .full_cache
                .as_ref()
                .is_some_and(|(cached, _)| cached.resolution != resolution);
        if source_changed {
            self.profile.job.reset();
            self.profile.full_cache = None;
            self.profile.cache = None;
            self.profile.navigation = ProfileNavigation::default();
        } else if resolution_changed {
            self.profile.job.reset();
            self.profile.full_cache = None;
            self.profile.cache = None;
        }
        while let Some((running, event)) = self
            .profile
            .job
            .poll("Profile worker stopped unexpectedly.")
        {
            match event {
                JobEvent::Progress(data) => self.profile.cache = Some((running, Ok(data))),
                JobEvent::Finished(result) => {
                    if let Err(error) = &result {
                        self.session
                            .notices
                            .error(format!("Could not load profile: {error}"));
                    }
                    if running.source_range == [0, shape[slice.x_axis]] {
                        if let Ok(data) = &result {
                            self.profile.full_cache = Some((running.clone(), Arc::clone(data)));
                        }
                    }
                    self.profile.cache = Some((running, result));
                }
            }
        }
        if self.profile.job.is_busy() && self.profile.full_cache.is_none() {
            return;
        }
        if self.profile.full_cache.is_some() {
            key.source_range = self
                .profile
                .navigation
                .viewport
                .source_range(shape[slice.x_axis]);
            if key.source_range == [0, shape[slice.x_axis]] {
                self.profile.job.reset();
                let (full_key, data) = self.profile.full_cache.as_ref().unwrap();
                self.profile.cache = Some((full_key.clone(), Ok(Arc::clone(data))));
                return;
            }
            if self
                .profile
                .navigation
                .changed_at
                .is_some_and(|at| at.elapsed() < self.settings.profile_refinement_delay)
            {
                return;
            }
        }
        if self.profile.job.key() == Some(&key)
            || self
                .profile
                .cache
                .as_ref()
                .is_some_and(|(cached, _)| cached == &key)
            || self.profile.job.is_cancelled_for(&key)
        {
            return;
        }
        let file_path = self.session.file_paths[selection.file].clone();
        let path = selection.path.clone();
        let shape = shape.to_vec();
        let slice = slice.clone();
        let range = key.source_range;
        let max_bins = resolution.budget();
        let preview_total = resolution.preview_total();
        let generation = Arc::clone(&self.workspace.view_load_generation);
        let expected = generation.load(Ordering::Relaxed);
        self.profile.job.start(key, move |job_cancelled, progress| {
            let cancelled = || job_cancelled() || generation.load(Ordering::Relaxed) != expected;
            let file = open_dataset_reader(&file_path)?;
            if range == [0, shape[slice.x_axis]] && profile_needs_preview(&shape, &slice) {
                let data = load_profile_preview_with_cancel(
                    &file,
                    &path,
                    &shape,
                    &slice,
                    &visibility,
                    preview_total,
                    &cancelled,
                )?;
                if !progress(Arc::new(data)) {
                    return Err("Profile work was cancelled".into());
                }
            }
            load_profile_range_with_cancel(
                &file,
                &path,
                &shape,
                &slice,
                &visibility,
                range,
                max_bins,
                &cancelled,
            )
            .map(Arc::new)
        });
    }

    pub(super) fn poll_statistics(&mut self, selection: &Selection) {
        let requested = (selection.clone(), self.dataset_version(selection.file));
        if let Some((key, result)) = self
            .dataset
            .statistics_job
            .poll("Statistics worker stopped")
        {
            if key == requested {
                match result {
                    Ok(analysis) => {
                        self.dataset.statistics_cache = Some(Ok(analysis.statistics));
                        self.dataset.distribution_cache = Some(Ok(analysis.distribution));
                    }
                    Err(error) => {
                        self.session
                            .notices
                            .error(format!("Could not calculate statistics: {error}"));
                        self.dataset.statistics_cache = Some(Err(error.clone()));
                        self.dataset.distribution_cache = Some(Err(error));
                    }
                }
            }
        }
        if self.dataset.statistics_cache.is_none()
            && !self.dataset.statistics_job.is_busy()
            && !self.dataset.statistics_job.is_cancelled_for(&requested)
        {
            let file_path = self.session.file_paths[selection.file].clone();
            let dataset_path = selection.path.clone();
            let sample_limit = self.settings.statistics_sample_values;
            let bin_count = self.settings.histogram_bins;
            let encoding = self.workspace.value_visibility.encoding;
            self.dataset
                .statistics_job
                .start(requested, move |cancelled| {
                    open_dataset_reader(&file_path).and_then(|file| {
                        file.statistics_and_distribution_with_cancel(
                            &dataset_path,
                            sample_limit,
                            bin_count,
                            encoding,
                            cancelled,
                        )
                        .map_err(|err| err.to_string())
                    })
                });
        }
    }

    pub(super) fn refresh_selection(&mut self) {
        let details_key = self.session.selection.clone();
        let details_changed = details_key != self.dataset.details_key;
        if details_changed {
            self.dataset.details_key = details_key;
            let selected_raw_bytes = self.session.selection.as_ref().and_then(|selection| {
                self.session
                    .files
                    .get(selection.file)?
                    .dataset_info(&selection.path)
                    .ok()
                    .map(|info| info.byte_size)
            });
            self.resource_monitor
                .set_selected_raw_bytes(selected_raw_bytes);
            self.clear_selection_details();
        }
        self.refresh_selected_view();
        if details_changed
            && matches!(self.workspace.view, ViewMode::WorldMap | ViewMode::Globe)
            && self.selected_geo_source().is_none()
        {
            self.switch_view(ViewMode::Data);
        }
    }

    pub(super) fn refresh_selected_view(&mut self) {
        let key = self.session.selection.as_ref().and_then(|selection| {
            let entry = find_entry(&self.session.files[selection.file].tree, &selection.path)?;
            if matches!(entry.kind, Kind::Dataset { numeric: true, .. }) {
                Some(selection.clone())
            } else {
                None
            }
        });
        let selection_changed = key != self.dataset.selection_key;
        if selection_changed {
            self.dataset.selection_key = key;
            self.volume.pan = [0.0, 0.0];
            self.profile.navigation = ProfileNavigation::default();
            self.heatmap.nav_override = None;
            self.heatmap.tick_view = None;
            self.heatmap.navigation_at = None;
            self.volume.navigation_at = None;
            self.clear_selected_dataset_views();
            self.reset_colorbar_ranges();
            self.refresh_dataset_labels(self.dataset.selection_key.clone());
        }
        self.dataset.numeric_packing = self.dataset.selection_key.as_ref().and_then(|selection| {
            self.session.files[selection.file]
                .numeric_packing(&selection.path)
                .ok()
                .flatten()
        });
        let selected_shape = self.session.selection.as_ref().and_then(|selection| {
            let entry = find_entry(&self.session.files[selection.file].tree, &selection.path)?;
            match &entry.kind {
                Kind::Dataset {
                    shape,
                    numeric: true,
                } if (1..=4).contains(&shape.len()) => Some(shape.clone()),
                _ => None,
            }
        });
        if selection_changed && selected_shape.is_some() {
            let mut first_is_time = self
                .dataset
                .axis_names
                .first()
                .is_some_and(|name| name.to_ascii_lowercase().contains("time"));
            if !first_is_time {
                if let Some(selection) = self.session.selection.clone() {
                    self.ensure_coordinates_loaded(&selection);
                    first_is_time = self
                        .dataset
                        .coordinates_cache
                        .as_ref()
                        .and_then(|result| result.as_ref().ok())
                        .and_then(|axes| axes.first())
                        .is_some_and(|axis| {
                            axis.name.to_ascii_lowercase().contains("time")
                                || axis.units.as_ref().is_some_and(|units| {
                                    units.to_ascii_lowercase().contains("since")
                                })
                        });
                }
            }
            self.dataset.draft_table = selected_shape.as_deref().map(|shape| {
                TableSlice::with_leading_time(shape, first_is_time, self.settings.pinned_default)
            });
            self.dataset.applied_table = self.dataset.draft_table.clone();
            self.heatmap.draft_slice = selected_shape.as_deref().map(|shape| {
                TableSlice::for_heatmap(shape, first_is_time, self.settings.pinned_default)
            });
            self.heatmap.applied_slice = self.heatmap.draft_slice.clone();
            self.profile.draft_slice = selected_shape
                .as_deref()
                .map(|shape| ProfileSlice::new(shape, first_is_time, self.settings.pinned_default));
            self.profile.applied_slice = self.profile.draft_slice.clone();
            self.volume.draft_slice = selected_shape
                .as_deref()
                .map(|shape| VolumeSlice::new(shape, first_is_time, self.settings.pinned_default));
            self.volume.applied_slice = self.volume.draft_slice.clone();
            self.volume.draft_opacity = self.volume.opacity;
            self.dataset.table_column_page = 0;
        }
    }

    pub(super) fn sync_dual_active_from_selection(&mut self) {
        let mirror_state = self.workspace.dual_view.as_ref().and_then(|dual| {
            (dual.mode == DualViewMode::Mirror).then_some((dual.active, dual.mirror_file))
        });
        if let Some((active, mirror_file)) = mirror_state {
            let Some(selection) = self.session.selection.clone() else {
                return;
            };
            let file = selection.file;
            let mut selections = self.workspace.mirror_selections[file].clone();
            selections[active] = Some(selection.clone());
            self.workspace.mirror_selections[file] = selections.clone();
            self.workspace.mirror_file = file;
            self.workspace.dual_selections = selections.clone();
            if let Some(dual) = self.workspace.dual_view.as_mut() {
                dual.mirror_file = file;
                dual.selections = selections;
            }
            if file != mirror_file {
                self.session.tree_tab_request = Some(file);
                self.sync_dual_inactive();
            }
            return;
        }

        let Some(target) = self
            .session
            .selection
            .as_ref()
            .map(|selection| selection.file)
        else {
            return;
        };
        if let Some(dual) = self.workspace.dual_view.as_mut() {
            dual.selections[target] = self.session.selection.clone();
        }
        if let Some(selection) = self.session.selection.clone() {
            let pane = selection.file.min(1);
            self.workspace.dual_selections[pane] = Some(selection);
        }
        self.set_dual_active(target);
    }

    pub(super) fn set_dual_active(&mut self, target: usize) {
        let Some(active) = self.workspace.dual_view.as_ref().map(|dual| dual.active) else {
            return;
        };
        if active == target {
            return;
        }
        let previous_view = self.workspace.view;
        let existing = self
            .workspace
            .dual_view
            .as_mut()
            .and_then(|dual| dual.inactive.take());
        let mut inactive = existing.unwrap_or_else(|| {
            PaneViewState::new(
                &self.settings,
                self.workspace.dual_views[target].unwrap_or(previous_view),
            )
        });
        let previous_selection = self
            .workspace
            .dual_view
            .as_ref()
            .and_then(|dual| dual.selections[active].clone());
        inactive.swap_with_app(self);
        inactive.selection = previous_selection;
        self.workspace.dual_views[active] = Some(previous_view);
        self.workspace.dual_views[target] = Some(self.workspace.view);
        if let Some(dual) = self.workspace.dual_view.as_mut() {
            dual.active = target;
            dual.inactive = Some(inactive);
        }
    }

    pub(super) fn sync_dual_inactive(&mut self) {
        if self.workspace.dual_view.is_none() {
            return;
        }
        let (wanted, wanted_view) =
            self.workspace
                .dual_view
                .as_ref()
                .map_or((None, self.workspace.view), |dual| {
                    let other = 1 - dual.active;
                    (
                        dual.selections[other]
                            .clone()
                            .filter(|selection| self.session.files.get(selection.file).is_some()),
                        self.workspace.dual_views[other].unwrap_or(self.workspace.view),
                    )
                });
        let existing = self
            .workspace
            .dual_view
            .as_mut()
            .and_then(|dual| dual.inactive.take());
        if let Some(existing) = existing {
            if existing.selection == wanted && existing.view == wanted_view {
                if let Some(dual) = self.workspace.dual_view.as_mut() {
                    dual.inactive = Some(existing);
                }
                return;
            }
        }
        let mut state = PaneViewState::new(&self.settings, wanted_view);
        state.selection = wanted.clone();
        if wanted.is_some() {
            let saved_selection = self.session.selection.clone();
            state.swap_with_app(self);
            self.session.selection = wanted;
            self.refresh_selected_view();
            self.session.selection = saved_selection;
            state.swap_with_app(self);
        }
        if let Some(dual) = self.workspace.dual_view.as_mut() {
            dual.inactive = Some(state);
        }
    }
}
