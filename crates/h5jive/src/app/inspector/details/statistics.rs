use super::super::*;

impl App {
    pub(crate) fn draw_statistics_tab(&mut self, ui: &Ui) {
        let Some(selection) = self.session.selection.clone() else {
            empty_state(
                ui,
                &self.settings.palette,
                "Select a dataset to see its statistics.",
            );
            return;
        };
        let Some(entry) = find_entry(&self.session.files[selection.file].tree, &selection.path)
        else {
            return;
        };
        match &entry.kind {
            Kind::Group => {
                ui.text(format!("# Children: {}", entry.children.len()));
                return;
            }
            Kind::Other => {
                empty_state(
                    ui,
                    &self.settings.palette,
                    "No numeric statistics for this object.",
                );
                return;
            }
            Kind::Dataset { .. } => {}
        }
        let requested = (selection.clone(), self.dataset_version(selection.file));
        self.poll_statistics(&selection);
        self.ensure_attributes_loaded(&selection);
        let Some(result) = self.dataset.statistics_cache.get(&requested) else {
            return;
        };
        let statistics = match result {
            Ok(analysis) => &analysis.statistics,
            Err(err) => {
                inline_error(
                    ui,
                    &self.settings.palette,
                    format!("Statistics unavailable: {err}"),
                );
                return;
            }
        };
        let min_key_width =
            required_property_key_width(ui, &["Compression / filters", "# Outliers (approx.)"]);
        if let Some(_table) = begin_property_table_with_min_key_width(
            ui,
            "statistics_rows",
            "Statistic",
            self.settings.details_max_width,
            min_key_width,
        ) {
            detail_row(ui, "Shape", format!("{:?}", statistics.info.shape));
            detail_row(
                ui,
                "Byte size",
                format!(
                    "{} B ({})",
                    statistics.info.byte_size,
                    human_bytes(statistics.info.byte_size, self.settings.display_decimals)
                ),
            );
            detail_row(ui, "Storage layout", &statistics.info.storage_layout);
            if let Some(chunk_shape) = &statistics.info.chunk_shape {
                detail_row(ui, "Chunk shape", format!("{chunk_shape:?}"));
            }
            detail_row(ui, "Compression / filters", &statistics.info.compression);
            if let Some(stored) = statistics.info.stored_byte_size {
                let ratio = if statistics.info.byte_size == 0 {
                    String::new()
                } else {
                    format!(
                        " · {:.1}% of logical",
                        100.0 * stored as f64 / statistics.info.byte_size as f64
                    )
                };
                detail_row(
                    ui,
                    "Stored size",
                    format!(
                        "{} B ({}){ratio}",
                        stored,
                        human_bytes(stored, self.settings.display_decimals)
                    ),
                );
            }
            detail_row(ui, "Datatype", &statistics.info.datatype);
            if let Some(attribute) = self
                .dataset
                .attributes_cache
                .as_ref()
                .and_then(|result| result.as_ref().ok())
                .and_then(|attributes| {
                    attributes
                        .iter()
                        .find(|attribute| attribute.name == "_FillValue")
                })
            {
                detail_row(
                    ui,
                    "Fill value",
                    format_attribute_value(attribute, self.settings.display_decimals),
                );
            }
            if statistics.info.numeric {
                detail_row(
                    ui,
                    "Min",
                    format_stat(statistics.min, self.settings.display_decimals),
                );
                detail_row(
                    ui,
                    "Max",
                    format_stat(statistics.max, self.settings.display_decimals),
                );
                detail_row(
                    ui,
                    "Mean",
                    format_stat(statistics.mean, self.settings.display_decimals),
                );
                detail_row(
                    ui,
                    "Std. deviation",
                    format_stat(
                        statistics.standard_deviation,
                        self.settings.display_decimals,
                    ),
                );
                detail_row(
                    ui,
                    "Variance",
                    if statistics.valid > 0 && statistics.variance.is_none() {
                        "Unrepresentable in f64".into()
                    } else {
                        format_stat(statistics.variance, self.settings.display_decimals)
                    },
                );
                let qualifier = if statistics.approximate_quartiles {
                    " (approx.)"
                } else {
                    ""
                };
                detail_row(
                    ui,
                    &format!("Q1{qualifier}"),
                    format_stat(statistics.first_quartile, self.settings.display_decimals),
                );
                detail_row(
                    ui,
                    "Q2 (Median)",
                    format_stat(statistics.median, self.settings.display_decimals),
                );
                detail_row(
                    ui,
                    &format!("Q3{qualifier}"),
                    format_stat(statistics.third_quartile, self.settings.display_decimals),
                );
                let total = statistics.info.elements;
                let count =
                    |value| format_count_percentage(value, total, self.settings.display_decimals);
                detail_row(ui, "# Values", count(total));
                let outlier_qualifier = if statistics.approximate_outliers {
                    " (approx.)"
                } else {
                    ""
                };
                detail_row(
                    ui,
                    &format!("# Outliers{outlier_qualifier}"),
                    count(statistics.outliers),
                );
                detail_row(ui, "# Positives", count(statistics.positive));
                detail_row(ui, "# Zeros", count(statistics.zero));
                detail_row(ui, "# Negatives", count(statistics.negative));
                detail_row_special(
                    ui,
                    "# NaN",
                    SpecialValue::Nan,
                    statistics.nan,
                    total,
                    self.settings.display_decimals,
                    &self.settings.palette,
                );
                detail_row_special(
                    ui,
                    "# -Inf",
                    SpecialValue::NegativeInf,
                    statistics.negative_infinity,
                    total,
                    self.settings.display_decimals,
                    &self.settings.palette,
                );
                detail_row_special(
                    ui,
                    "# +Inf",
                    SpecialValue::PositiveInf,
                    statistics.positive_infinity,
                    total,
                    self.settings.display_decimals,
                    &self.settings.palette,
                );
                detail_row_special(
                    ui,
                    "# Fills",
                    SpecialValue::Fill,
                    statistics.fill,
                    total,
                    self.settings.display_decimals,
                    &self.settings.palette,
                );
            } else {
                detail_row(
                    ui,
                    "# Values",
                    format_count_percentage(
                        statistics.info.elements,
                        statistics.info.elements,
                        self.settings.display_decimals,
                    ),
                );
            }
        }
    }
}
