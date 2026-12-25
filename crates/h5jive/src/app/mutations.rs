//! Shared admission, reader suspension, and completion for file mutations.
use super::*;

pub(super) struct FileMutation {
    slot: usize,
    path: PathBuf,
    options: OpenOptions,
}

pub(super) struct CompletedFileMutation {
    slot: usize,
    path: PathBuf,
    reopened: Result<File, String>,
}

pub(super) struct PluginMutationRequest {
    pub(super) target: Option<usize>,
    pub(super) task: PluginLoadingTask,
    pub(super) work: Box<dyn FnOnce() -> Result<String, String> + Send>,
}

impl FileMutation {
    /// Reopen even when the operation reports a failure or a partial write.
    pub(super) fn run<T>(
        self,
        work: impl FnOnce(&std::path::Path) -> T,
    ) -> (T, CompletedFileMutation) {
        let outcome = work(&self.path);
        let reopened =
            File::open_with_options(&self.path, self.options).map_err(|error| error.to_string());
        (
            outcome,
            CompletedFileMutation {
                slot: self.slot,
                path: self.path,
                reopened,
            },
        )
    }
}

impl App {
    pub(super) fn file_mutation_busy(&self) -> bool {
        self.dataset.cell_edit_job.is_some()
            || self.dataset.bulk_replace_job.is_some()
            || self.metadata.edit_job.is_some()
            || self.session.plugin_write_job.is_busy()
    }

    pub(super) fn file_mutation_admission(
        &self,
        slot: Option<usize>,
        allow_staged: bool,
    ) -> Result<(), String> {
        if self.file_mutation_busy()
            || self
                .workspace
                .plugins
                .active_tasks()
                .iter()
                .any(|task| !task.cancellable())
            || self
                .session
                .file_open_jobs
                .iter()
                .any(BackgroundJob::is_busy)
        {
            return Err("Wait for file operations to finish before writing.".into());
        }
        if !allow_staged && !self.dataset.pending_cell_edits.is_empty() {
            return Err("Apply or discard pending cell edits before writing.".into());
        }
        if let Some(slot) = slot {
            let path = self
                .session
                .file_paths
                .get(slot)
                .filter(|_| self.session.files.get(slot).is_some())
                .ok_or("The destination file is no longer loaded.")?;
            if self
                .session
                .file_paths
                .iter()
                .enumerate()
                .any(|(other, candidate)| other != slot && same_file(candidate, path))
            {
                return Err(
                    "The same file is open in both slots. Replace the other slot before writing."
                        .into(),
                );
            }
        }
        Ok(())
    }

    pub(super) fn prepare_file_mutation(
        &mut self,
        slot: usize,
        metadata: bool,
        allow_staged: bool,
    ) -> Result<FileMutation, String> {
        self.file_mutation_admission(Some(slot), allow_staged)?;
        // Stop readers before releasing the owning file. Write jobs are retained.
        self.workspace.plugins.invalidate();
        self.clear_selection_details();
        self.clear_selected_dataset_views();
        self.metadata.load_job.reset();
        self.metadata.snapshot = None;
        if let Some(dialog) = self.pane.find_replace_dialog.as_mut() {
            dialog.cancel.store(true, Ordering::Relaxed);
            dialog.search_job.reset();
        }
        self.with_inactive_view_state(|app| {
            app.clear_selected_dataset_views();
            if let Some(dialog) = app.pane.find_replace_dialog.as_mut() {
                dialog.cancel.store(true, Ordering::Relaxed);
                dialog.search_job.reset();
            }
        });
        if metadata {
            self.session.files[slot].release_for_metadata_edit()
        } else {
            self.session.files[slot].release_for_edit()
        }
        .map_err(|error| error.to_string())?;
        Ok(FileMutation {
            slot,
            path: self.session.file_paths[slot].clone(),
            options: OpenOptions {
                products: self.settings.products.clone(),
                spectral: self.settings.rgb.options(),
                max_depth: self.settings.tree_max_depth,
                max_objects: self.settings.tree_max_objects,
            },
        })
    }

    pub(super) fn finish_file_mutation(&mut self, completed: CompletedFileMutation) -> bool {
        let CompletedFileMutation {
            slot,
            path,
            reopened,
        } = completed;
        let mut file = match reopened {
            Ok(file) => file,
            Err(error) => {
                self.show_notice(
                    NoticeKind::Error,
                    format!(
                        "Could not reopen {} after writing: {error}",
                        display_path(&path)
                    ),
                );
                return false;
            }
        };
        for recipe in self.session.files[slot].derived_views() {
            if let Err(error) = file.add_derived_view(recipe) {
                self.show_notice(
                    NoticeKind::Warning,
                    format!("A derived view is no longer available after writing: {error}"),
                );
            }
        }
        self.session.files[slot] = file;
        self.session.file_revisions[slot] = self.session.file_revisions[slot].wrapping_add(1);
        self.dataset.tree_label_cache.clear();
        self.dataset
            .tree_geolocation_cache
            .retain(|(file, _), _| *file != slot);
        self.invalidate_mutated_selection(slot);
        let inactive_selection = self
            .workspace
            .dual_view
            .as_ref()
            .and_then(|dual| dual.inactive.as_ref())
            .and_then(|pane| pane.selection.clone());
        if inactive_selection
            .as_ref()
            .is_some_and(|selection| selection.file == slot)
        {
            let active_selection = self.session.selection.clone();
            self.with_inactive_view_state(|app| {
                app.session.selection = inactive_selection;
                app.invalidate_mutated_selection(slot);
            });
            let updated = self.session.selection.clone();
            self.session.selection = active_selection;
            if let Some(dual) = self.workspace.dual_view.as_mut() {
                let other = 1 - dual.active;
                dual.selections[other] = updated.clone();
                if let Some(pane) = dual.inactive.as_mut() {
                    pane.selection = updated;
                }
            }
        }
        // Split/mirror histories must not resurrect objects removed by replacement.
        let tree = &self.session.files[slot].tree;
        let prune = |selections: &mut [Option<Selection>]| {
            for selection in selections {
                *selection = selection.take().filter(|selection| {
                    selection.file != slot || find_entry(tree, &selection.path).is_some()
                });
            }
        };
        prune(&mut self.workspace.dual_selections);
        for selections in &mut self.workspace.mirror_selections {
            prune(selections);
        }
        if let Some(dual) = self.workspace.dual_view.as_mut() {
            prune(&mut dual.selections);
        }
        self.workspace.plugins.invalidate();
        true
    }

    fn invalidate_mutated_selection(&mut self, slot: usize) {
        if self
            .session
            .selection
            .as_ref()
            .is_some_and(|selection| selection.file == slot)
        {
            self.session.selection = self.session.selection.take().filter(|selection| {
                find_entry(&self.session.files[slot].tree, &selection.path).is_some()
            });
            self.pane.selection_key = None;
            self.dataset.details_key = None;
            self.metadata.selection = None;
            self.metadata.snapshot = None;
            self.clear_selection_details();
            self.clear_selected_dataset_views();
            if let Some(dialog) = self.pane.find_replace_dialog.take() {
                dialog.cancel.store(true, Ordering::Relaxed);
            }
            self.refresh_selection();
        }
    }

    pub(super) fn start_plugin_mutation(&mut self, request: PluginMutationRequest) {
        if let Err(error) = self.file_mutation_admission(request.target, false) {
            self.show_notice(NoticeKind::Warning, error);
            return;
        }
        let mutation = match request
            .target
            .map(|slot| self.prepare_file_mutation(slot, true, false))
            .transpose()
        {
            Ok(mutation) => mutation,
            Err(error) => {
                self.show_notice(NoticeKind::Error, error);
                return;
            }
        };
        self.session.plugin_write_job.start(request.task, move |_| {
            Ok(match mutation {
                Some(mutation) => {
                    let (result, completed) = mutation.run(|_| (request.work)());
                    (result, Some(completed))
                }
                None => ((request.work)(), None),
            })
        });
    }

    pub(super) fn poll_plugin_mutation(&mut self) {
        if let Some((_, result)) = self
            .session
            .plugin_write_job
            .poll("File writer stopped unexpectedly. Reload the destination before retrying.")
        {
            match result {
                Ok((outcome, completed)) => {
                    if let Some(completed) = completed {
                        self.finish_file_mutation(completed);
                    }
                    match outcome {
                        Ok(message) => self.show_notice(NoticeKind::Success, message),
                        Err(error) => self.show_notice(NoticeKind::Error, error),
                    }
                }
                Err(error) => self.show_notice(NoticeKind::Error, error),
            }
        }
    }
}
