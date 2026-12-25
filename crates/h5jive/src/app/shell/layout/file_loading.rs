use super::super::*;

/// Owns the file-slot installation and selection restoration flow.
pub(super) struct FileLoadFlow;

impl FileLoadFlow {
    pub(super) fn start_load(app: &mut App, slot: usize) {
        if app.file_mutation_busy()
            || app
                .dataset
                .pending_cell_edits
                .keys()
                .any(|key| key.file == slot)
        {
            app.show_notice(
                NoticeKind::Warning,
                "Apply or discard pending edits and wait for file writes before opening another file.",
            );
            return;
        }
        let path = app.session.file_path_inputs[slot].trim();
        if path.is_empty() {
            app.show_notice(
                NoticeKind::Warning,
                format!(
                    "Enter a path for input file {}.",
                    if slot == 0 { "A" } else { "B" }
                ),
            );
            return;
        }
        if slot == 1 && app.session.files.is_empty() {
            app.show_notice(
                NoticeKind::Warning,
                "Load input file A before input file B.",
            );
            return;
        }
        let path = canonical_path(std::path::Path::new(path));
        let worker_path = path.clone();
        let options = OpenOptions {
            products: app.settings.products.clone(),
            spectral: app.settings.rgb.options(),
            max_depth: app.settings.tree_max_depth,
            max_objects: app.settings.tree_max_objects,
        };
        app.session.file_open_jobs[slot].start(path, move |_| {
            File::open_with_options(&worker_path, options).map_err(|error| error.to_string())
        });
    }

    fn install_loaded_file(app: &mut App, slot: usize, path: &PathBuf, file: File) {
        app.session.file_revisions[slot] = app.session.file_revisions[slot].wrapping_add(1);
        let path = canonical_path(path);
        if slot < app.session.files.len() {
            app.session.files[slot] = file;
            app.session.file_paths[slot] = path;
        } else {
            app.session.files.push(file);
            app.session.file_paths.push(path);
        }
        app.session.file_path_inputs[slot] = display_path(&app.session.file_paths[slot]);
        app.dataset.tree_label_cache.clear();
        app.dataset
            .tree_geolocation_cache
            .retain(|(file, _), _| *file != slot);
        app.workspace.plugins.invalidate();
    }

    pub(super) fn finish(
        app: &mut App,
        slot: usize,
        path: PathBuf,
        file: File,
        different_file: bool,
    ) {
        Self::install_loaded_file(app, slot, &path, file);
        if app
            .workspace
            .dual_view
            .as_ref()
            .is_some_and(|dual| dual.mode == DualViewMode::Mirror)
        {
            Self::finish_mirror(app, slot, different_file);
            return;
        }
        if different_file {
            if let Some(dual) = app.workspace.dual_view.as_mut() {
                dual.selections[slot] = None;
            }
            app.workspace.dual_selections[slot] = None;
        }
        let dual_active = app.workspace.dual_view.as_ref().map(|dual| dual.active);
        if let Some(active) = dual_active {
            if slot != active {
                if different_file {
                    if let Some(dual) = app.workspace.dual_view.as_mut() {
                        dual.inactive = None;
                    }
                    app.workspace.dual_views[slot] = Some(ViewMode::Data);
                } else {
                    // Reopening the same path can change its contents or schema.
                    // Preserve the pane's camera, but discard derived data.
                    let selection = app
                        .workspace
                        .dual_view
                        .as_ref()
                        .and_then(|dual| dual.selections[slot].clone())
                        .filter(|selection| {
                            find_entry(&app.session.files[slot].tree, &selection.path).is_some()
                        });
                    if let Some(dual) = app.workspace.dual_view.as_mut() {
                        dual.selections[slot] = selection.clone();
                        if let Some(inactive) = dual.inactive.as_mut() {
                            inactive.selection = selection.clone();
                        }
                    }
                    app.workspace.dual_selections[slot] = selection.clone();
                    let active_selection = std::mem::replace(&mut app.session.selection, selection);
                    app.with_inactive_view_state(|app| {
                        app.pane.selection_key = None;
                        app.clear_selection_details();
                        app.clear_selected_dataset_views();
                        if let Some(dialog) = app.pane.find_replace_dialog.take() {
                            dialog.cancel.store(true, Ordering::Relaxed);
                        }
                        app.refresh_selected_view();
                    });
                    app.session.selection = active_selection;
                }
                app.sync_dual_inactive();
                return;
            }
            let keep_selection = app
                .session
                .selection
                .as_ref()
                .is_some_and(|selection| selection.file != slot);
            if different_file || !keep_selection {
                let other = 1 - slot;
                let preserved = app.workspace.dual_view.as_mut().map(|dual| {
                    let selection = dual.selections[other].clone();
                    let inactive = dual.inactive.take();
                    (selection, inactive)
                });
                Self::reset_selection(app);
                if let Some((selection, inactive)) = preserved {
                    if let Some(dual) = app.workspace.dual_view.as_mut() {
                        dual.selections[other] = selection;
                        dual.inactive = inactive;
                    }
                }
            }
            if different_file {
                app.switch_view(ViewMode::Data);
                app.workspace.dual_views[active] = Some(ViewMode::Data);
            }
            return;
        }
        let keep_selection = app
            .session
            .selection
            .as_ref()
            .is_some_and(|selection| selection.file != slot);
        if !keep_selection {
            Self::reset_selection(app);
        }
        if different_file {
            app.switch_view(ViewMode::Data);
        }
    }

    fn finish_mirror(app: &mut App, slot: usize, different_file: bool) {
        let Some((active, mirror_file)) = app
            .workspace
            .dual_view
            .as_ref()
            .map(|dual| (dual.active, dual.mirror_file))
        else {
            return;
        };
        if different_file {
            app.workspace.mirror_selections[slot] = [None, None];
            if slot != mirror_file {
                return;
            }
            Self::reset_selection(app);
            app.workspace.mirror_selections[slot] = [None, None];
            app.switch_view(ViewMode::Data);
            app.workspace.dual_views = [Some(ViewMode::Data); 2];
            app.session.tree_tab_request = Some(slot);
            return;
        }

        let mut selections = app.workspace.mirror_selections[slot].clone();
        for selection in &mut selections {
            if selection.as_ref().is_some_and(|selection| {
                find_entry(&app.session.files[slot].tree, &selection.path).is_none()
            }) {
                *selection = None;
            }
        }
        app.workspace.mirror_selections[slot] = selections.clone();
        if slot != mirror_file {
            return;
        }
        app.workspace.dual_selections = selections.clone();
        if let Some(dual) = app.workspace.dual_view.as_mut() {
            dual.selections = selections.clone();
        }
        let previous_selection = app.session.selection.clone();
        app.session.selection = selections[active].clone();
        if previous_selection != app.session.selection {
            app.refresh_selection();
        }
        let inactive_selection = selections[1 - active].clone();
        let mut inactive = app
            .workspace
            .dual_view
            .as_mut()
            .and_then(|dual| dual.inactive.take());
        if let Some(state) = inactive.as_mut() {
            state.selection = inactive_selection;
            state.swap_with_app(app);
            app.pane.selection_key = None;
            app.clear_selection_details();
            app.clear_selected_dataset_views();
            if let Some(dialog) = app.pane.find_replace_dialog.take() {
                dialog.cancel.store(true, Ordering::Relaxed);
            }
            app.refresh_selected_view();
            state.swap_with_app(app);
        }
        if let Some(dual) = app.workspace.dual_view.as_mut() {
            dual.inactive = inactive;
        }
        app.sync_dual_inactive();
    }

    pub(super) fn reset_selection(app: &mut App) {
        app.metadata.load_job.reset();
        app.metadata.snapshot = None;
        app.metadata.selection = None;
        app.metadata.selected_attribute = None;
        app.metadata.creating_attribute = false;
        app.metadata.editor_height = 0.0;
        app.metadata.pending_delete = None;
        app.session.selection = None;
        app.pane.selection_key = None;
        app.dataset.details_key = None;
        app.clear_selection_details();
        app.dataset.tree_geolocation_cache.clear();
        app.dataset.tree_label_cache.clear();
        app.pane.label_metadata = DatasetLabelMetadata::default();
        app.pane.axis_names.clear();
        app.pane.coordinate_controls.clear();
        app.clear_selected_dataset_views();
        app.reset_colorbar_ranges();
        app.pane.heatmap.overview_cache = None;
        app.pane.heatmap.overview_job.reset();
        app.pane.heatmap.range_cache = None;
        app.pane.heatmap.tick_view = None;
        app.pane.heatmap.range_job.reset();
        app.pane.volume.draft_slice = None;
        app.pane.volume.applied_slice = None;
        app.pane.geo.map_controls = GeoViewControls::new(
            app.settings.map_show_pics,
            app.settings.view_defaults.map_opacity,
        );
        app.pane.geo.globe_controls = GeoViewControls::new(
            app.settings.map_show_pics,
            app.settings.view_defaults.globe_opacity,
        );
        app.pane.geo.map_viewport = MapViewport::default();
        app.pane.geo.globe_auto_center_source = None;
        app.pane.geo.globe_auto_center_pending = false;
        app.pane.geo.globe_rotation = None;
        app.pane.heatmap.draft_slice = None;
        app.pane.heatmap.applied_slice = None;
        app.pane.draft_table = None;
        app.pane.applied_table = None;
        app.pane.profile.draft_slice = None;
        app.pane.profile.applied_slice = None;
        if let Some(dual) = app.workspace.dual_view.as_mut() {
            if dual.mode == DualViewMode::Mirror {
                app.workspace.mirror_selections[dual.mirror_file] = [None, None];
            }
            dual.inactive = None;
            dual.selections = [None, None];
        }
    }
}
