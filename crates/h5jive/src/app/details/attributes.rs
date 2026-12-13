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
        if attributes.is_empty() {
            empty_state(ui, &self.settings.palette, "No attributes");
        } else if let Some(_table) = begin_property_table(
            ui,
            "attribute_rows",
            "Attribute",
            self.settings.details_max_width,
        ) {
            for attribute in attributes {
                detail_row(
                    ui,
                    &attribute.name,
                    format_attribute_value(attribute, self.settings.display_decimals),
                );
            }
        }
    }
}
