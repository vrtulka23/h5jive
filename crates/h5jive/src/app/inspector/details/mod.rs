use super::*;

mod attributes;
mod coordinates;
mod distribution;
mod file;
mod statistics;

impl App {
    pub(crate) fn draw_details_panel(&mut self, ui: &Ui, height: f32) {
        let origin = ui.cursor_screen_pos();
        let available = ui.content_region_avail();
        screenshots::record_region(
            "details",
            [
                origin[0],
                origin[1],
                origin[0] + available[0],
                origin[1] + height,
            ],
        );
        ui.child_window("selection_details")
            .size([0.0, height])
            .flags(WindowFlags::NO_SCROLLBAR)
            .build(ui, || {
                let _content_padding = ui.push_style_var(StyleVar::WindowPadding(FLUSH_PADDING));
                if self.dataset.details_default_pending {
                    self.dataset.details_tab = DetailsTab::default();
                    self.dataset.details_default_pending = false;
                }
                let palette = self.settings.palette.clone();
                if let Some(tab) = draw_details_tabs(ui, self.dataset.details_tab, &palette) {
                    self.dataset.details_tab = tab;
                }
                ui.set_cursor_pos([ui.cursor_pos_x(), ui.cursor_pos_y() + TAB_CONTENT_GAP]);
                match self.dataset.details_tab {
                    DetailsTab::File => {
                        ui.child_window("file_content")
                            .size([0.0, 0.0])
                            .build(ui, || self.draw_file_tab(ui));
                    }
                    DetailsTab::Attributes => {
                        ui.child_window("attributes_content")
                            .size([0.0, 0.0])
                            .build(ui, || self.draw_attributes_tab(ui));
                    }
                    DetailsTab::Statistics => {
                        ui.child_window("statistics_content")
                            .size([0.0, 0.0])
                            .build(ui, || self.draw_statistics_tab(ui));
                    }
                    DetailsTab::Distribution => {
                        ui.child_window("distribution_content")
                            .size([0.0, 0.0])
                            .build(ui, || self.draw_distribution_tab(ui));
                    }
                    DetailsTab::Coordinates => {
                        ui.child_window("coordinates_content")
                            .size([0.0, 0.0])
                            .build(ui, || self.draw_coordinates_tab(ui));
                    }
                }
            });
    }
}

fn draw_details_tabs(ui: &Ui, selected: DetailsTab, palette: &Palette) -> Option<DetailsTab> {
    let labels = DetailsTab::ALL.map(DetailsTab::title);
    let selected_index = DetailsTab::ALL
        .iter()
        .position(|tab| *tab == selected)
        .unwrap_or(0);
    draw_tab_bar(ui, "details_tabs", &labels, selected_index, palette)
        .map(|index| DetailsTab::ALL[index])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_tab_is_the_default_and_first_tab() {
        assert_eq!(DetailsTab::default(), DetailsTab::File);
        assert_eq!(DetailsTab::ALL.first(), Some(&DetailsTab::File));
    }

    #[test]
    fn details_tab_labels_match_tab_order() {
        assert_eq!(
            DetailsTab::ALL.map(DetailsTab::title),
            [
                "File",
                "Attributes",
                "Statistics",
                "Distribution",
                "Coordinates"
            ]
        );
    }
}
