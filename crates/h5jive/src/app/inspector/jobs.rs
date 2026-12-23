use super::*;

impl App {
    pub(in crate::app) fn refinement_settled(activity: Option<Instant>) -> bool {
        activity.is_none_or(|at| at.elapsed() >= REFINEMENT_IDLE)
    }

    pub(in crate::app) fn note_heatmap_navigation(&mut self) {
        self.pane.heatmap.navigation_at = Some(Instant::now());
        let tile_cancelled = self.pane.heatmap.tile_job.reset();
        let view_cancelled = self.pane.heatmap.view_overview_job.reset();
        if tile_cancelled || view_cancelled {
            self.pane
                .heatmap
                .refine_generation
                .fetch_add(1, Ordering::Relaxed);
        }
    }

    pub(in crate::app) fn note_volume_zoom(&mut self) {
        self.pane.volume.navigation_at = Some(Instant::now());
        let overview = self.pane.volume.applied_slice.as_ref();
        if self
            .pane
            .volume
            .job
            .key()
            .is_some_and(|key| Some(&key.slice) != overview)
        {
            self.pane
                .volume
                .refine_generation
                .fetch_add(1, Ordering::Relaxed);
            self.pane.volume.job.reset();
        }
        if self.pane.volume.raster_job.take().is_some() {
            self.pane
                .volume
                .raster_generation
                .fetch_add(1, Ordering::Relaxed);
        }
    }

    pub(in crate::app) fn switch_view(&mut self, view: ViewMode) {
        if self.pane.view == view {
            return;
        }
        self.pane.rgb.job.reset();
        self.pane.spectrum.leave_view();
        self.pane.rgb.reset_navigation();
        let keep_map_job = matches!(self.pane.view, ViewMode::WorldMap | ViewMode::Globe)
            && matches!(view, ViewMode::WorldMap | ViewMode::Globe);
        self.pane
            .view_load_generation
            .fetch_add(1, Ordering::Relaxed);
        self.pane.heatmap.tile_job.reset();
        self.pane.heatmap.overview_job.reset();
        self.pane.heatmap.view_overview_job.reset();
        self.pane.heatmap.range_job.reset();
        self.pane.profile.job.reset();
        self.pane.volume.job.reset();
        self.pane.volume.raster_job = None;
        self.pane.volume.raster_cancelled = None;
        if !keep_map_job {
            self.pane.geo.map_job.reset();
            self.pane
                .geo
                .map_load_generation
                .fetch_add(1, Ordering::Relaxed);
        }
        if !matches!(view, ViewMode::WorldMap | ViewMode::Globe) {
            self.pane.geo.earth_background_job.reset();
        }
        self.pane.heatmap.navigation_at = None;
        self.pane.volume.navigation_at = None;
        self.pane.hover_tip.reset();
        self.pane.view = view;
        if let Some(active) = self.workspace.dual_view.as_ref().map(|dual| dual.active) {
            self.workspace.dual_views[active] = Some(view);
        }
        if view != ViewMode::Globe {
            self.pane.geo.globe_rotation = None;
            self.pane.geo.satellite_animation.reset_all();
        }
    }

    pub(in crate::app) fn with_inactive_view_state<R>(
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

    pub(in crate::app) fn poll_heatmap_tile(
        &mut self,
        key: HeatmapKey,
        shape: &[usize],
        replacement: f64,
        allow_start: bool,
    ) {
        if let Some((running, image)) = self
            .pane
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
                self.pane
                    .heatmap
                    .tiles
                    .retain(|(cached, _)| cached != &running);
                self.pane
                    .heatmap
                    .tiles
                    .push((running.clone(), Arc::clone(data)));
                if self.pane.heatmap.tiles.len() > 4 {
                    self.pane.heatmap.tiles.remove(0);
                }
            }
            self.pane.heatmap.cache = Some((running, image));
        }
        if self
            .pane
            .heatmap
            .cache
            .as_ref()
            .is_some_and(|(cached, _)| cached == &key)
        {
            return;
        }
        if let Some((_, image)) = self
            .pane
            .heatmap
            .tiles
            .iter()
            .find(|(cached, _)| cached == &key)
        {
            self.pane.heatmap.cache = Some((key, Ok(Arc::clone(image))));
            return;
        }
        if self.pane.heatmap.tile_job.is_cancelled_for(&key) {
            return;
        }
        if self.pane.heatmap.tile_job.is_busy() || !allow_start {
            return;
        }
        let file_path = self.session.file_paths[key.file].clone();
        let dataset_path = key.path.clone();
        let slice = key.slice.clone();
        let bounds = key.bounds;
        let shape = shape.to_vec();
        let encoding = key.version.encoding;
        let generation = GenerationToken::capture(&self.pane.view_load_generation);
        let refinement = GenerationToken::capture(&self.pane.heatmap.refine_generation);
        self.pane.heatmap.tile_job.start(key, move |job_cancelled| {
            let cancelled = || job_cancelled() || generation.is_stale() || refinement.is_stale();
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

    pub(in crate::app) fn poll_heatmap_overview(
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
        let key = match request_cached_job(
            &mut self.pane.heatmap.overview_cache,
            &mut self.pane.heatmap.overview_job,
            key,
            true,
            "Overview worker stopped",
        ) {
            CachedJobDecision::Cached
            | CachedJobDecision::Waiting { .. }
            | CachedJobDecision::Cancelled => return,
            CachedJobDecision::Finished { error: Some(error) } => {
                self.session
                    .notices
                    .error(format!("Could not load 2D overview: {error}"));
                return;
            }
            CachedJobDecision::Finished { error: None } => return,
            CachedJobDecision::Start { key, .. } => key,
        };
        let file_path = self.session.file_paths[selection.file].clone();
        let path = selection.path.clone();
        let shape = shape.to_vec();
        let slice = slice.clone();
        let encoding = key.version.encoding;
        let generation = GenerationToken::capture(&self.pane.view_load_generation);
        self.pane
            .heatmap
            .overview_job
            .start(key, move |job_cancelled| {
                let cancelled = || job_cancelled() || generation.is_stale();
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

    pub(in crate::app) fn poll_heatmap_view_overview(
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
        let key = match request_cached_job(
            &mut self.pane.heatmap.view_overview_cache,
            &mut self.pane.heatmap.view_overview_job,
            key,
            allow_start,
            "2D view worker stopped",
        ) {
            CachedJobDecision::Cached | CachedJobDecision::Cancelled => return,
            CachedJobDecision::Waiting { cancelled_previous } => {
                if cancelled_previous {
                    self.pane
                        .heatmap
                        .refine_generation
                        .fetch_add(1, Ordering::Relaxed);
                }
                return;
            }
            CachedJobDecision::Finished { error: Some(error) } => {
                self.session
                    .notices
                    .error(format!("Could not load 2D view: {error}"));
                return;
            }
            CachedJobDecision::Finished { error: None } => return,
            CachedJobDecision::Start {
                key,
                cancelled_previous,
            } => {
                if cancelled_previous {
                    self.pane
                        .heatmap
                        .refine_generation
                        .fetch_add(1, Ordering::Relaxed);
                }
                key
            }
        };
        let file_path = self.session.file_paths[selection.file].clone();
        let path = selection.path.clone();
        let shape = shape.to_vec();
        let slice = slice.clone();
        let encoding = key.version.encoding;
        let generation = GenerationToken::capture(&self.pane.view_load_generation);
        let refinement = GenerationToken::capture(&self.pane.heatmap.refine_generation);
        self.pane
            .heatmap
            .view_overview_job
            .start(key, move |job_cancelled| {
                let cancelled =
                    || job_cancelled() || generation.is_stale() || refinement.is_stale();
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

    pub(in crate::app) fn poll_heatmap_range(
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
        let key = match request_cached_job(
            &mut self.pane.heatmap.range_cache,
            &mut self.pane.heatmap.range_job,
            key,
            true,
            "Range worker stopped",
        ) {
            CachedJobDecision::Cached
            | CachedJobDecision::Waiting { .. }
            | CachedJobDecision::Cancelled => return,
            CachedJobDecision::Finished { error: Some(error) } => {
                self.session
                    .notices
                    .error(format!("Could not scan 2D range: {error}"));
                return;
            }
            CachedJobDecision::Finished { error: None } => return,
            CachedJobDecision::Start { key, .. } => key,
        };
        let file_path = self.session.file_paths[selection.file].clone();
        let path = selection.path.clone();
        let shape = shape.to_vec();
        let slice = slice.clone();
        let encoding = key.version.encoding;
        let generation = GenerationToken::capture(&self.pane.view_load_generation);
        self.pane
            .heatmap
            .range_job
            .start(key, move |job_cancelled| {
                let cancelled = || job_cancelled() || generation.is_stale();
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

    pub(in crate::app) fn poll_profile(
        &mut self,
        selection: &Selection,
        shape: &[usize],
        slice: &ProfileSlice,
        resolution: ProfileResolution,
    ) {
        let visibility = ValueVisibility {
            encoding: self.pane.value_visibility.encoding,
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
            .pane
            .profile
            .job
            .key()
            .is_some_and(|active| !same_source(active))
            || self
                .pane
                .profile
                .cache
                .as_ref()
                .is_some_and(|(cached, _)| !same_source(cached))
            || self
                .pane
                .profile
                .full_cache
                .as_ref()
                .is_some_and(|(cached, _)| !same_source(cached));
        let resolution_changed = self
            .pane
            .profile
            .job
            .key()
            .is_some_and(|active| active.resolution != resolution)
            || self
                .pane
                .profile
                .cache
                .as_ref()
                .is_some_and(|(cached, _)| cached.resolution != resolution)
            || self
                .pane
                .profile
                .full_cache
                .as_ref()
                .is_some_and(|(cached, _)| cached.resolution != resolution);
        if source_changed {
            self.pane.profile.job.reset();
            self.pane.profile.full_cache = None;
            self.pane.profile.cache = None;
            self.pane.profile.navigation = ProfileNavigation::default();
        } else if resolution_changed {
            self.pane.profile.job.reset();
            self.pane.profile.full_cache = None;
            self.pane.profile.cache = None;
        }
        while let Some((running, event)) = self
            .pane
            .profile
            .job
            .poll("Profile worker stopped unexpectedly.")
        {
            match event {
                JobEvent::Progress(data) => self.pane.profile.cache = Some((running, Ok(data))),
                JobEvent::Finished(result) => {
                    if let Err(error) = &result {
                        self.session
                            .notices
                            .error(format!("Could not load profile: {error}"));
                    }
                    if running.source_range == [0, shape[slice.x_axis]] {
                        if let Ok(data) = &result {
                            self.pane.profile.full_cache =
                                Some((running.clone(), Arc::clone(data)));
                        }
                    }
                    self.pane.profile.cache = Some((running, result));
                }
            }
        }
        if self.pane.profile.job.is_busy() && self.pane.profile.full_cache.is_none() {
            return;
        }
        if self.pane.profile.full_cache.is_some() {
            key.source_range = self
                .pane
                .profile
                .navigation
                .viewport
                .source_range(shape[slice.x_axis]);
            if key.source_range == [0, shape[slice.x_axis]] {
                self.pane.profile.job.reset();
                let (full_key, data) = self.pane.profile.full_cache.as_ref().unwrap();
                self.pane.profile.cache = Some((full_key.clone(), Ok(Arc::clone(data))));
                return;
            }
            if self
                .pane
                .profile
                .navigation
                .changed_at
                .is_some_and(|at| at.elapsed() < self.settings.profile_refinement_delay)
            {
                return;
            }
        }
        if self.pane.profile.job.key() == Some(&key)
            || self
                .pane
                .profile
                .cache
                .as_ref()
                .is_some_and(|(cached, _)| cached == &key)
            || self.pane.profile.job.is_cancelled_for(&key)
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
        let generation = GenerationToken::capture(&self.pane.view_load_generation);
        self.pane
            .profile
            .job
            .start(key, move |job_cancelled, progress| {
                let cancelled = || job_cancelled() || generation.is_stale();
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

    pub(in crate::app) fn poll_statistics(&mut self, selection: &Selection) {
        let requested = (selection.clone(), self.dataset_version(selection.file));
        if let Some((key, result)) = self
            .dataset
            .statistics_job
            .poll("Statistics worker stopped")
        {
            match result {
                Ok(analysis) => {
                    self.dataset.statistics_cache.insert(key, Ok(analysis));
                }
                Err(error) => {
                    self.session
                        .notices
                        .error(format!("Could not calculate statistics: {error}"));
                    self.dataset.statistics_cache.insert(key, Err(error));
                }
            }
        }
        if !self.dataset.statistics_cache.contains_key(&requested)
            && !self.dataset.statistics_job.is_busy()
            && !self.dataset.statistics_job.is_cancelled_for(&requested)
        {
            let file_path = self.session.file_paths[selection.file].clone();
            let dataset_path = selection.path.clone();
            let sample_limit = self.settings.statistics_sample_values;
            let bin_count = self.settings.histogram_bins;
            let encoding = self.pane.value_visibility.encoding;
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

    #[cfg(test)]
    pub(in crate::app) fn poll_statistics_quartiles(
        &mut self,
        selection: &Selection,
    ) -> Option<(f64, f64)> {
        self.poll_statistics_quantiles(selection, QuartileRangePreference::Quartiles)
    }

    #[cfg(test)]
    pub(in crate::app) fn poll_statistics_quantiles(
        &mut self,
        selection: &Selection,
        preference: QuartileRangePreference,
    ) -> Option<(f64, f64)> {
        self.poll_statistics_quantile_ranges(selection)
            .for_quartile_preference(preference)
    }

    pub(in crate::app) fn poll_statistics_quantile_ranges(
        &mut self,
        selection: &Selection,
    ) -> QuantileRanges {
        self.poll_statistics(selection);
        let requested = (selection.clone(), self.dataset_version(selection.file));
        let Some(analysis) = self
            .dataset
            .statistics_cache
            .get(&requested)
            .and_then(|result| result.as_ref().ok())
        else {
            return QuantileRanges::default();
        };
        let statistics = &analysis.statistics;
        QuantileRanges {
            quartiles: statistics.first_quartile.zip(statistics.third_quartile),
            percentiles: statistics
                .lower_2_percentile
                .zip(statistics.upper_98_percentile),
        }
    }

    pub(in crate::app) fn refresh_selection(&mut self) {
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
            && matches!(self.pane.view, ViewMode::WorldMap | ViewMode::Globe)
            && self.selected_geo_source().is_none()
        {
            self.switch_view(ViewMode::Data);
        }
    }

    pub(in crate::app) fn refresh_selected_view(&mut self) {
        let key = self.session.selection.as_ref().and_then(|selection| {
            let entry = find_entry(&self.session.files[selection.file].tree, &selection.path)?;
            if matches!(entry.kind, Kind::Dataset { numeric: true, .. }) {
                Some(selection.clone())
            } else {
                None
            }
        });
        let selection_changed = key != self.pane.selection_key;
        if selection_changed {
            self.pane.selection_key = key;
            self.pane.volume.pan = [0.0, 0.0];
            self.pane.profile.navigation = ProfileNavigation::default();
            self.pane.heatmap.nav_override = None;
            self.pane.heatmap.tick_view = None;
            self.pane.heatmap.navigation_at = None;
            self.pane.volume.navigation_at = None;
            self.clear_selected_dataset_views();
            self.reset_colorbar_ranges();
            self.refresh_dataset_labels(self.pane.selection_key.clone());
        }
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
        let selected_rgb = self.selected_rgb_composite();
        if selected_rgb && matches!(self.pane.view, ViewMode::Profiles1d | ViewMode::Spatial3d) {
            self.switch_view(ViewMode::Slice2d);
        }
        if selection_changed && selected_shape.is_some() {
            let mut first_is_time = self
                .pane
                .axis_names
                .first()
                .is_some_and(|name| name.to_ascii_lowercase().contains("time"));
            if !first_is_time {
                if let Some(selection) = self.session.selection.clone() {
                    self.ensure_coordinates_loaded(&selection);
                    first_is_time = self
                        .pane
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
            let spatial_axes = self.session.selection.as_ref().and_then(|selection| {
                self.session
                    .files
                    .get(selection.file)
                    .and_then(|file| file.spatial_axes(&selection.path).ok().flatten())
            });
            self.pane.draft_table = selected_shape.as_deref().map(|shape| {
                TableSlice::with_default_axes(
                    shape,
                    first_is_time,
                    spatial_axes,
                    self.settings.pinned_default,
                )
            });
            self.pane.applied_table = self.pane.draft_table.clone();
            self.pane.heatmap.draft_slice = selected_shape.as_deref().map(|shape| {
                TableSlice::for_heatmap_with_axes(
                    shape,
                    first_is_time,
                    spatial_axes,
                    self.settings.pinned_default,
                )
            });
            self.pane.heatmap.applied_slice = self.pane.heatmap.draft_slice.clone();
            self.pane.profile.draft_slice = selected_shape
                .as_deref()
                .map(|shape| ProfileSlice::new(shape, first_is_time, self.settings.pinned_default));
            self.pane.profile.applied_slice = self.pane.profile.draft_slice.clone();
            self.pane.volume.draft_slice = selected_shape.as_deref().map(|shape| {
                if selected_rgb {
                    VolumeSlice::for_rgb(shape)
                } else {
                    VolumeSlice::new(shape, first_is_time, self.settings.pinned_default)
                }
            });
            self.pane.volume.applied_slice = self.pane.volume.draft_slice.clone();
            self.pane.volume.draft_opacity = self.pane.volume.opacity;
            self.pane.table_column_page = 0;
        }
    }

    pub(in crate::app) fn selected_rgb_composite(&self) -> bool {
        self.session.selection.as_ref().is_some_and(|selection| {
            self.session.files[selection.file].derived_semantics(&selection.path)
                == Some(h5jive_data::DerivedSemantics::Rgb)
        })
    }

    pub(in crate::app) fn sync_dual_active_from_selection(&mut self) {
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

    pub(in crate::app) fn set_dual_active(&mut self, target: usize) {
        let Some(active) = self.workspace.dual_view.as_ref().map(|dual| dual.active) else {
            return;
        };
        if active == target {
            return;
        }
        let previous_view = self.pane.view;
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
        self.workspace.dual_views[target] = Some(self.pane.view);
        if let Some(dual) = self.workspace.dual_view.as_mut() {
            dual.active = target;
            dual.inactive = Some(inactive);
        }
    }

    pub(in crate::app) fn sync_dual_inactive(&mut self) {
        if self.workspace.dual_view.is_none() {
            return;
        }
        let (wanted, wanted_view) =
            self.workspace
                .dual_view
                .as_ref()
                .map_or((None, self.pane.view), |dual| {
                    let other = 1 - dual.active;
                    (
                        dual.selections[other]
                            .clone()
                            .filter(|selection| self.session.files.get(selection.file).is_some()),
                        self.workspace.dual_views[other].unwrap_or(self.pane.view),
                    )
                });
        let existing = self
            .workspace
            .dual_view
            .as_mut()
            .and_then(|dual| dual.inactive.take());
        if let Some(existing) = existing {
            if existing.selection == wanted && existing.view() == wanted_view {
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
