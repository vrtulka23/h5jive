use super::*;

impl SpecialValue {
    pub(in crate::app) fn color(self, palette: &Palette) -> [f32; 4] {
        match self {
            Self::Fill => palette.fill,
            Self::Nan => palette.nan,
            Self::PositiveInf => palette.positive_inf,
            Self::NegativeInf => palette.negative_inf,
        }
    }
}

impl App {
    pub(in crate::app) fn ensure_attributes_loaded(&mut self, selection: &Selection) {
        if self.dataset.attributes_cache.is_some() {
            return;
        }
        let Some(file) = self.session.files.get(selection.file) else {
            return;
        };
        if find_entry(&file.tree, &selection.path).is_none() {
            return;
        }
        let result = file
            .attributes(&selection.path)
            .map_err(|err| err.to_string());
        if let Err(error) = &result {
            self.show_notice(
                NoticeKind::Error,
                format!("Could not read dataset attributes: {error}"),
            );
        }
        self.dataset.attributes_cache = Some(result);
    }

    pub(in crate::app) fn ensure_coordinates_loaded(&mut self, selection: &Selection) {
        if self.pane.coordinates_cache.is_some() {
            return;
        }
        let is_dataset = find_entry(&self.session.files[selection.file].tree, &selection.path)
            .is_some_and(|entry| matches!(entry.kind, Kind::Dataset { .. }));
        if !is_dataset {
            self.pane.coordinates_cache = Some(Ok(Vec::new()));
            return;
        }
        let result = self.session.files[selection.file]
            .coordinate_axes(&selection.path)
            .map_err(|err| err.to_string());
        if let Err(error) = &result {
            self.show_notice(
                NoticeKind::Error,
                format!("Could not read coordinate metadata: {error}"),
            );
        }
        self.pane.coordinates_cache = Some(result);
    }

    pub(in crate::app) fn ensure_auxiliary_coordinates_loaded(&mut self, selection: &Selection) {
        if self.pane.auxiliary_coordinates_cache.is_some() {
            return;
        }
        let is_dataset = find_entry(&self.session.files[selection.file].tree, &selection.path)
            .is_some_and(|entry| matches!(entry.kind, Kind::Dataset { .. }));
        if !is_dataset {
            self.pane.auxiliary_coordinates_cache = Some(Ok(Vec::new()));
            return;
        }
        let result = self.session.files[selection.file]
            .auxiliary_coordinates(&selection.path)
            .map_err(|err| err.to_string());
        if let Err(error) = &result {
            self.show_notice(
                NoticeKind::Error,
                format!("Could not read auxiliary coordinates: {error}"),
            );
        }
        self.pane.auxiliary_coordinates_cache = Some(result);
    }

    pub(in crate::app) fn cached_coordinate_label(&self, axis: usize, index: usize) -> String {
        let value = self
            .pane
            .coordinate_value_cache
            .get(&(axis, index))
            .and_then(Option::as_ref);
        index_with_coordinate(index, value.map(String::as_str))
    }

    pub(in crate::app) fn cached_pinned_coordinate_labels(&self, pinned: &[usize]) -> Vec<String> {
        pinned
            .iter()
            .enumerate()
            .map(|(axis, &index)| {
                let label = self.cached_coordinate_label(axis, index);
                if label == index.to_string() {
                    "index".into()
                } else {
                    label
                }
            })
            .collect()
    }

    pub(in crate::app) fn pinned_coordinate_labels(&mut self, pinned: &[usize]) -> Vec<String> {
        let selection = self.session.selection.clone();
        pinned
            .iter()
            .enumerate()
            .map(|(axis, &index)| {
                let label = selection.as_ref().map_or_else(
                    || index.to_string(),
                    |selection| self.coordinate_label(selection, axis, index),
                );
                if label == index.to_string() {
                    "index".into()
                } else {
                    label
                }
            })
            .collect()
    }
    pub(in crate::app) fn coordinate_axes_for(
        &mut self,
        selection: &Selection,
    ) -> Option<&[CoordinateAxis]> {
        self.ensure_coordinates_loaded(selection);
        self.pane
            .coordinates_cache
            .as_ref()?
            .as_ref()
            .ok()
            .map(Vec::as_slice)
    }
    pub(in crate::app) fn coordinate_labels(
        &mut self,
        selection: &Selection,
        axis: usize,
        start: usize,
        count: usize,
    ) -> Vec<String> {
        if count == 0 {
            return Vec::new();
        }
        let variable = self
            .coordinate_axes_for(selection)
            .and_then(|axes| axes.get(axis).and_then(|axis| axis.variable.clone()));
        let Some(variable) = variable else {
            return (start..start + count)
                .map(|index| index.to_string())
                .collect();
        };
        if (start..start + count).any(|index| {
            !self
                .pane
                .coordinate_value_cache
                .contains_key(&(axis, index))
        }) {
            let first_missing = (start..start + count)
                .find(|index| {
                    !self
                        .pane
                        .coordinate_value_cache
                        .contains_key(&(axis, *index))
                })
                .unwrap_or(start);
            self.request_coordinate_values(
                selection,
                variable,
                axis,
                first_missing,
                start + count - first_missing,
            );
        }
        (start..start + count)
            .map(|index| {
                let value = self
                    .pane
                    .coordinate_value_cache
                    .get(&(axis, index))
                    .and_then(Option::as_ref);
                index_with_coordinate(index, value.map(String::as_str))
            })
            .collect()
    }
    pub(in crate::app) fn coordinate_label(
        &mut self,
        selection: &Selection,
        axis: usize,
        index: usize,
    ) -> String {
        self.coordinate_labels(selection, axis, index, 1)
            .into_iter()
            .next()
            .unwrap_or_else(|| index.to_string())
    }

    pub(in crate::app) fn hover_coordinate(
        &mut self,
        tooltip: HoverValueTooltip,
        selection: &Selection,
        position: &str,
        axis: usize,
        index: usize,
    ) -> HoverValueTooltip {
        let axis_label = control_axis_name(&self.pane.coordinate_controls, axis);
        let unit = if self.settings.show_axis_units {
            self.coordinate_axes_for(selection)
                .and_then(|axes| axes.get(axis))
                .and_then(|axis| physical_units(axis.units.as_deref()))
                .map(str::to_owned)
        } else {
            None
        };
        let _ = self.coordinate_labels(selection, axis, index, 1);
        let value = self
            .pane
            .coordinate_value_cache
            .get(&(axis, index))
            .and_then(|value| value.as_ref())
            .cloned();
        tooltip.coordinate(
            position,
            &axis_label,
            index,
            value.as_deref(),
            unit.as_deref(),
        )
    }
}
