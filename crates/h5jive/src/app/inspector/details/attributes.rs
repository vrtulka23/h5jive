use super::super::*;

impl App {
    pub(crate) fn draw_attributes_tab(&mut self, ui: &Ui) {
        let Some(selection) = self.session.selection.clone() else {
            empty_state(
                ui,
                &self.settings.palette,
                "Select a group or dataset to see its attributes.",
            );
            return;
        };
        let Some(file) = self.session.files.get(selection.file) else {
            empty_state(
                ui,
                &self.settings.palette,
                "The selected file is no longer available.",
            );
            return;
        };
        if find_entry(&file.tree, &selection.path).is_none() {
            empty_state(
                ui,
                &self.settings.palette,
                "The selected object is no longer available.",
            );
            return;
        }
        self.ensure_attributes_loaded(&selection);
        let Some(result) = &self.dataset.attributes_cache else {
            return;
        };
        let attributes = match result {
            Ok(attributes) => attributes,
            Err(err) => {
                inline_error(
                    ui,
                    &self.settings.palette,
                    format!("Attributes unavailable: {err}"),
                );
                return;
            }
        };
        draw_attribute_rows(ui, attributes, &self.settings);
    }
}
