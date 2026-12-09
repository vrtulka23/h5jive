use super::super::*;

impl App {
    pub(crate) fn draw_file_tab(&mut self, ui: &Ui) {
        let Some(slot) = self.details_file_slot() else {
            ui.text_wrapped("Open a file to see its details.");
            return;
        };
        let Some(file) = self.session.files.get(slot) else {
            ui.text_wrapped("The file is no longer available.");
            return;
        };
        let Some(path) = self.session.file_paths.get(slot) else {
            ui.text_wrapped("The file path is no longer available.");
            return;
        };
        let directory = path
            .parent()
            .map(display_path)
            .unwrap_or_else(|| "-".to_owned());
        let metadata = std::fs::metadata(path);
        let size = metadata
            .as_ref()
            .map(|metadata| format_file_size(metadata.len(), self.settings.display_decimals))
            .unwrap_or_else(|error| format!("Unavailable ({error})"));
        let created = metadata
            .as_ref()
            .ok()
            .and_then(|metadata| metadata.created().ok())
            .map(format_utc);
        let modified = metadata
            .as_ref()
            .ok()
            .and_then(|metadata| metadata.modified().ok())
            .map(format_utc);
        if let Some(_table) = ui.begin_table_with_flags(
            "file_details_rows",
            2,
            TableOptions::new()
                .flags(
                    TableFlags::ROW_BG | TableFlags::BORDERS_INNER_H | TableFlags::NO_HOST_EXTEND_X,
                )
                .sizing_policy(TableSizingPolicy::FixedFit),
        ) {
            let width = ui.content_region_avail()[0].min(self.settings.details_max_width);
            let key_width = (width * 0.36).clamp(50.0, 108.0);
            ui.table_setup_column_fixed_width("Property", TableColumnFlags::NONE, key_width);
            ui.table_setup_column_fixed_width(
                "Value",
                TableColumnFlags::NONE,
                (width - key_width - 2.0 * PANEL_GAP).max(24.0),
            );
            detail_row(ui, "File name", &file.name);
            detail_row(ui, "Directory", directory);
            detail_row(ui, "Type", file.format.label());
            detail_row(ui, "Size", size);
            if let Some(created) = created {
                detail_row(ui, "Created (UTC)", created);
            }
            if let Some(modified) = modified {
                detail_row(ui, "Modified (UTC)", modified);
            }
        }
    }

    fn details_file_slot(&self) -> Option<usize> {
        self.session
            .selection
            .as_ref()
            .map(|selection| selection.file)
            .or_else(|| {
                self.workspace
                    .dual_view
                    .as_ref()
                    .map(|dual| dual.pane_file(dual.active))
            })
            .filter(|slot| self.session.files.get(*slot).is_some())
            .or_else(|| (!self.session.files.is_empty()).then_some(0))
    }
}

fn format_file_size(bytes: u64, decimals: usize) -> String {
    format!("{bytes} B ({})", human_bytes(bytes as u128, decimals))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_size_reports_bytes_and_a_human_readable_value() {
        assert_eq!(format_file_size(1536, 4), "1536 B (1.5 KiB)");
        assert_eq!(format_file_size(512, 4), "512 B (512 B)");
    }
}
