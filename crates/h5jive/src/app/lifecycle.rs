use super::*;

impl App {
    pub(super) fn dataset_version(&self, file: usize) -> DatasetVersion {
        DatasetVersion {
            revision: self.session.file_revisions[file],
            encoding: self.pane.value_visibility.encoding,
        }
    }

    /// Invalidate the selected dataset's derived data without changing view controls.
    pub(super) fn reload_selected_dataset(&mut self) {
        let Some(selection) = self.session.selection.clone() else {
            return;
        };
        self.dataset
            .tree_geolocation_cache
            .remove(&(selection.file, selection.path.clone()));
        self.dataset
            .tree_label_cache
            .remove(&(selection.file, selection.path.clone()));
        self.refresh_dataset_labels(Some(selection));
        self.dataset.details_key = None;
        self.clear_selected_dataset_views();
        self.reset_colorbar_ranges();
        self.pane.geo.globe_auto_center_source = None;
        self.pane.geo.globe_rotation = None;
        self.pane.geo.map_auto_fit_source = None;
        self.pane.geo.map_auto_fit_pending = false;
    }

    /// Return every graphical colorbar to its automatic range after a data change.
    pub(super) fn reset_colorbar_ranges(&mut self) {
        self.pane.heatmap.colorbar.reset_to_auto();
        self.pane.volume.colorbar.reset_to_auto();
        self.pane.geo.map_colorbar.reset_to_auto();
        self.pane.geo.globe_colorbar.reset_to_auto();
    }

    pub(super) fn handle_colorbar_interaction(&mut self, interaction: ColorbarInteraction) {
        if let Some(preference) = interaction.preferred_range {
            self.apply_colorbar_preference(preference);
        }
    }

    pub(super) fn apply_colorbar_preference(&mut self, preference: PreferredColorRange) {
        if let Err(error) = self.settings.set_colorbar_preferred_range(preference) {
            self.show_notice(
                NoticeKind::Error,
                format!("Could not save preferred color range: {error}"),
            );
        }
    }

    /// Clear metadata derived from the currently selected file entry.
    pub(super) fn clear_selection_details(&mut self) {
        self.dataset.details_default_pending = true;
        self.dataset.statistics_cache.clear();
        self.dataset.statistics_job.reset();
        self.dataset.attributes_cache = None;
        self.pane.coordinates_cache = None;
        self.pane.auxiliary_coordinates_cache = None;
        self.pane.coordinate_value_cache.clear();
        self.pane.table_reads.reset();
    }

    /// Invalidate data derived from the selected numeric dataset, including in-flight work.
    pub(super) fn clear_selected_dataset_views(&mut self) {
        self.pane.readonly_metadata = None;
        self.pane.rgb.invalidate();
        self.pane.spectrum.invalidate();
        self.pane.hover_tip.reset();
        self.pane
            .view_load_generation
            .fetch_add(1, Ordering::Relaxed);
        self.pane.region_cache.clear();
        self.pane.table_reads.reset();
        self.pane.heatmap.cache = None;
        self.pane.heatmap.tiles.clear();
        self.pane.heatmap.tile_job.reset();
        self.pane.heatmap.overview_cache = None;
        self.pane.heatmap.overview_job.reset();
        self.pane.heatmap.view_overview_cache = None;
        self.pane.heatmap.view_overview_job.reset();
        self.pane.heatmap.range_cache = None;
        self.pane.heatmap.tick_view = None;
        self.pane.heatmap.range_job.reset();
        self.pane.profile.cache = None;
        self.pane.plot.invalidate();
        self.pane.profile.full_cache = None;
        self.pane.profile.job.reset();
        self.pane.profile.navigation = ProfileNavigation::default();
        self.pane.volume.cache = None;
        self.pane.volume.overview_cache = None;
        self.pane.volume.refined_cache.clear();
        self.pane.volume.job.reset();
        self.pane.volume.raster = None;
        self.pane.volume.overview_raster = None;
        self.pane.volume.raster_job = None;
        self.pane.volume.raster_cancelled = None;
        self.pane.geo.map_cache = None;
        self.pane.geo.map_preview_cache = None;
        self.pane.geo.map_job.reset();
        self.pane.geo.map_overview_cache = None;
        self.pane.geo.map_plane = None;
        self.pane
            .geo
            .map_load_generation
            .fetch_add(1, Ordering::Relaxed);
        self.pane.geo.map_auto_fit_pending = false;
        self.pane.geo.satellite_animation.reset_track();
    }
}
