use super::*;
use dear_app::imgui::MouseButton;
use h5jive_data::{
    attribute_copy_restriction, compare_dataset_contents, copy_metadata_attribute,
    copy_missing_objects, copy_plan, inspect_metadata_batch, replace_hdf5_object, same_file,
    CopyItem, DatasetContentComparison, Hdf5ObjectKind, MetadataAttribute, MetadataFormat,
    MetadataSnapshot,
};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SyncDirection {
    AToB,
    BToA,
}

impl SyncDirection {
    fn slots(self) -> (usize, usize) {
        match self {
            Self::AToB => (0, 1),
            Self::BToA => (1, 0),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::AToB => "A -> B",
            Self::BToA => "B -> A",
        }
    }
}

enum SyncRequest {
    Missing(SyncDirection, Vec<CopyItem>),
    Replace(SyncDirection, CopyItem),
    Attribute(SyncDirection, AttributeCopyRequest),
}

#[derive(Clone)]
struct AttributeCopyRequest {
    object_path: String,
    name: String,
    source: MetadataAttribute,
    destination: Option<MetadataAttribute>,
}

#[derive(Clone)]
struct AttributeResolution {
    object_path: String,
    name: String,
    a: Option<MetadataAttribute>,
    b: Option<MetadataAttribute>,
    a_format: Option<MetadataFormat>,
    b_format: Option<MetadataFormat>,
}

impl SyncRequest {
    fn direction(&self) -> SyncDirection {
        match self {
            Self::Missing(direction, _)
            | Self::Replace(direction, _)
            | Self::Attribute(direction, _) => *direction,
        }
    }
}

pub(super) fn draw_icon(draw: &DrawListMut<'_>, min: [f32; 2], max: [f32; 2], color: [f32; 4]) {
    let width = max[0] - min[0];
    let height = max[1] - min[1];
    let side = width.min(height).min(38.0);
    let origin = [
        min[0] + (width - side) * 0.5,
        min[1] + (height - side) * 0.5,
    ];
    let p = |x: f32, y: f32| [origin[0] + side * x, origin[1] + side * y];
    for (left, right) in [(0.12, 0.43), (0.57, 0.88)] {
        draw.add_rect(p(left, 0.17), p(right, 0.83), color)
            .rounding(2.0)
            .thickness(1.5)
            .build();
        draw.add_line(p(left + 0.07, 0.38), p(right - 0.07, 0.38), color)
            .thickness(1.5)
            .build();
        draw.add_line(p(left + 0.07, 0.60), p(right - 0.07, 0.60), color)
            .thickness(1.5)
            .build();
    }
    draw.add_line(p(0.46, 0.43), p(0.54, 0.43), color)
        .thickness(1.7)
        .build();
    draw.add_line(p(0.46, 0.57), p(0.54, 0.57), color)
        .thickness(1.7)
        .build();
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum PathKind {
    Group,
    Dataset { shape: Vec<usize> },
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct EntrySummary {
    kind: PathKind,
    datatype: Option<String>,
    format: Option<MetadataFormat>,
    attributes: BTreeMap<String, MetadataAttribute>,
    errors: Vec<String>,
}

impl EntrySummary {
    fn detail(&self) -> String {
        match (&self.kind, &self.datatype) {
            (PathKind::Dataset { shape }, Some(datatype)) => {
                format!("Dataset {shape:?} · {datatype}")
            }
            _ => self.kind.label(),
        }
    }
}

impl PathKind {
    fn from_entry(entry: &Entry) -> Self {
        match &entry.kind {
            Kind::Group => Self::Group,
            Kind::Dataset { shape, .. } => Self::Dataset {
                shape: shape.clone(),
            },
            Kind::Other => Self::Other,
        }
    }

    fn label(&self) -> String {
        match self {
            Self::Group => "Group".into(),
            Self::Dataset { shape, .. } => format!("Dataset {shape:?}"),
            Self::Other => "Other".into(),
        }
    }

    fn name(&self) -> &'static str {
        match self {
            Self::Group => "Group",
            Self::Dataset { .. } => "Dataset",
            Self::Other => "Other",
        }
    }

    fn object_kind(&self) -> Option<Hdf5ObjectKind> {
        match self {
            Self::Group => Some(Hdf5ObjectKind::Group),
            Self::Dataset { .. } => Some(Hdf5ObjectKind::Dataset),
            Self::Other => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status {
    Same,
    Different,
    OnlyA,
    OnlyB,
    Unavailable,
    NotCompared,
    Comparing,
}

impl Status {
    fn label(self) -> &'static str {
        match self {
            Self::Same => "Same",
            Self::Different => "Different",
            Self::OnlyA => "Only A",
            Self::OnlyB => "Only B",
            Self::Unavailable => "Unavailable",
            Self::NotCompared => "Values not compared",
            Self::Comparing => "Comparing values",
        }
    }

    fn path_label(self) -> &'static str {
        match self {
            Self::Same => "Same metadata",
            Self::Different => "Different metadata",
            Self::Unavailable => "Metadata unavailable",
            _ => self.label(),
        }
    }
}

fn status_color(status: Status, palette: &Palette) -> [f32; 4] {
    match status {
        Status::Same => palette.status_same,
        Status::Different => palette.status_different,
        Status::OnlyA => palette.accent,
        Status::OnlyB => mix_color(palette.heatmap_low, palette.text, 0.38),
        Status::Unavailable => palette.muted,
        Status::NotCompared => palette.muted,
        Status::Comparing => palette.accent,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ContentState {
    NotCompared,
    Comparing,
    Same {
        elements: u64,
        digest: Option<String>,
    },
    Different {
        elements: u64,
    },
    Unavailable {
        error: String,
    },
}

impl ContentState {
    fn status(&self) -> Status {
        match self {
            Self::NotCompared => Status::NotCompared,
            Self::Comparing => Status::Comparing,
            Self::Same { .. } => Status::Same,
            Self::Different { .. } => Status::Different,
            Self::Unavailable { .. } => Status::Unavailable,
        }
    }

    fn from_result(result: DatasetContentComparison) -> Self {
        if result.same {
            Self::Same {
                elements: result.compared_elements,
                digest: result.equal_digest.map(|digest| format!("{digest:032x}")),
            }
        } else {
            Self::Different {
                elements: result.compared_elements,
            }
        }
    }
}

const STATUS_ICON_SIZE: [f32; 2] = [32.0, 28.0];
const DETAIL_ICON_SIZE: [f32; 2] = [18.0, 18.0];
const DATASET_FIELD_ICON_SIZE: [f32; 2] = [14.0, 14.0];

fn draw_status_icon(
    draw: &DrawListMut<'_>,
    status: Status,
    min: [f32; 2],
    size: [f32; 2],
    color: [f32; 4],
) {
    let p = |x: f32, y: f32| [min[0] + x * size[0] / 32.0, min[1] + y * size[1] / 28.0];
    let radius = size[0].min(size[1]) * 0.36;
    match status {
        Status::Same => {
            draw.add_circle(p(16.0, 14.0), radius, color)
                .thickness(1.3)
                .build();
            draw.add_line(p(10.0, 14.0), p(14.0, 18.0), color)
                .thickness(1.5)
                .build();
            draw.add_line(p(14.0, 18.0), p(22.0, 10.0), color)
                .thickness(1.5)
                .build();
        }
        Status::Different => {
            draw.add_circle(p(16.0, 14.0), radius, color)
                .thickness(1.3)
                .build();
            draw.add_line(p(16.0, 8.0), p(16.0, 15.0), color)
                .thickness(1.5)
                .build();
            draw.add_circle(p(16.0, 20.0), 1.0, color)
                .filled(true)
                .build();
        }
        Status::OnlyA | Status::OnlyB => {
            // The arrow points from the existing object to the missing side.
            let (start, end, tip) = if status == Status::OnlyA {
                (9.0, 23.0, 23.0)
            } else {
                (23.0, 9.0, 9.0)
            };
            draw.add_line(p(start, 14.0), p(end, 14.0), color)
                .thickness(1.5)
                .build();
            let wing = if status == Status::OnlyA { -5.0 } else { 5.0 };
            draw.add_line(p(tip, 14.0), p(tip + wing, 9.0), color)
                .thickness(1.5)
                .build();
            draw.add_line(p(tip, 14.0), p(tip + wing, 19.0), color)
                .thickness(1.5)
                .build();
        }
        Status::Unavailable => {
            draw.add_circle(p(16.0, 14.0), radius, color)
                .thickness(1.3)
                .build();
            draw.add_line(p(16.0, 8.0), p(16.0, 15.0), color)
                .thickness(1.5)
                .build();
            draw.add_circle(p(16.0, 20.0), 1.0, color)
                .filled(true)
                .build();
        }
        Status::NotCompared => {
            draw.add_circle(p(16.0, 14.0), radius, color)
                .thickness(1.3)
                .build();
            draw.add_line(p(12.0, 11.0), p(16.0, 8.0), color)
                .thickness(1.4)
                .build();
            draw.add_line(p(16.0, 8.0), p(20.0, 11.0), color)
                .thickness(1.4)
                .build();
            draw.add_line(p(20.0, 11.0), p(18.0, 16.0), color)
                .thickness(1.4)
                .build();
            draw.add_line(p(18.0, 16.0), p(16.0, 18.0), color)
                .thickness(1.4)
                .build();
            draw.add_circle(p(16.0, 21.0), 1.0, color)
                .filled(true)
                .build();
        }
        Status::Comparing => {
            draw.add_circle(p(16.0, 14.0), radius, color)
                .thickness(1.3)
                .build();
            for x in [11.0, 16.0, 21.0] {
                draw.add_circle(p(x, 14.0), 1.4, color).filled(true).build();
            }
        }
    }
}

fn draw_status_icon_for_item(ui: &Ui, status: Status, size: [f32; 2], color: [f32; 4]) {
    let draw = ui.get_window_draw_list();
    let min = ui.item_rect_min();
    let max = ui.item_rect_max();
    let _clip = draw.push_clip_rect(min, max, true);
    draw_status_icon(&draw, status, min, size, color);
}

pub(super) fn draw_help_details(ui: &Ui, palette: &Palette) {
    help_heading(ui, palette, "Comparing paths and values");
    help_paragraph(
        ui,
        palette,
        "The initial scan compares path presence, object kind, dataset shape and datatype, and attributes without reading dataset values. The file root / is included when it has attributes (and whenever groups are shown), so file-level metadata is compared too. Use the status buttons to filter paths and click a path to expand aligned detail rows. A matching dataset starts with a grey tick: click it to compare values in bounded chunks. The tick turns green or red, and a complete match adds a compact content hash beside Values.",
    );
    help_heading(ui, palette, "Resolving differences");
    help_paragraph(
        ui,
        palette,
        "Click a path-level status icon to copy a missing object or replace the whole object in the chosen direction. The file root / cannot be copied or replaced as a whole; expand it and copy individual attributes instead. Click an attribute status to copy only that attribute. The Dataset row's center icon compares unchecked values or opens replacement when values differ.",
    );
    help_heading(ui, palette, "Icons and colors");
    help_paragraph(
        ui,
        palette,
        "Path kind icons identify groups, datasets, and other objects. Status icons report the comparison state and the action available when clicked.",
    );
    help_heading(ui, palette, "Path kind icons");
    draw_help_legend_row(
        ui,
        palette,
        palette.accent,
        "Group",
        "Accent folder icon: this path is a group.",
        |draw, min, max, color| {
            draw_path_kind_icon(
                draw,
                &PathKind::Group,
                [min[0] + 3.0, (min[1] + max[1]) * 0.5],
                color,
            );
        },
    );
    draw_help_legend_row(
        ui,
        palette,
        palette.muted,
        "Dataset",
        "Muted rectangle icon: this path is a dataset.",
        |draw, min, max, color| {
            draw_path_kind_icon(
                draw,
                &PathKind::Dataset { shape: Vec::new() },
                [min[0] + 3.0, (min[1] + max[1]) * 0.5],
                color,
            );
        },
    );
    draw_help_legend_row(
        ui,
        palette,
        palette.muted,
        "Other",
        "Muted circle icon: another HDF5 object type.",
        |draw, min, max, color| {
            draw_path_kind_icon(
                draw,
                &PathKind::Other,
                [min[0] + 3.0, (min[1] + max[1]) * 0.5],
                color,
            );
        },
    );

    help_heading(ui, palette, "Status icons");
    for (status, label, explanation) in [
        (
            Status::Same,
            "Same",
            "Green check: metadata matches. Dataset values may still be unchecked.",
        ),
        (
            Status::Different,
            "Different",
            "Red exclamation: metadata or checked values differ; click to resolve.",
        ),
        (
            Status::OnlyA,
            "Only A",
            "Accent right arrow: present only in A; click to copy it to B.",
        ),
        (
            Status::OnlyB,
            "Only B",
            "Muted left arrow: present only in B; click to copy it to A.",
        ),
        (
            Status::Unavailable,
            "Unavailable",
            "Muted exclamation: metadata is unreadable or values cannot be compared.",
        ),
        (
            Status::NotCompared,
            "Waiting for values",
            "Grey question mark: a dataset field is waiting for an on-demand value check.",
        ),
        (
            Status::Comparing,
            "Comparing",
            "Accent dots: the dataset value comparison is running.",
        ),
    ] {
        draw_help_legend_row(
            ui,
            palette,
            status_color(status, palette),
            label,
            explanation,
            |draw, min, max, color| {
                draw_status_icon(draw, status, min, [max[0] - min[0], max[1] - min[1]], color);
            },
        );
    }
    draw_help_legend_row(
        ui,
        palette,
        unverified_check_color(palette),
        "Values unchecked",
        "Grey check: metadata matches, but this dataset's values are not compared yet.",
        |draw, min, max, color| {
            draw_status_icon(
                draw,
                Status::Same,
                min,
                [max[0] - min[0], max[1] - min[1]],
                color,
            );
        },
    );
    help_paragraph(
        ui,
        palette,
        "Shape, Datatype, Values, the combined Dataset status, attribute rows, and the path status use these colors. Green means equal, red means different, and grey means unchecked or unavailable.",
    );
}

fn draw_help_legend_row(
    ui: &Ui,
    palette: &Palette,
    color: [f32; 4],
    label: &str,
    explanation: &str,
    draw_icon: impl FnOnce(&DrawListMut<'_>, [f32; 2], [f32; 2], [f32; 4]),
) {
    let size = [18.0, 18.0];
    ui.dummy(size);
    let min = ui.item_rect_min();
    let max = ui.item_rect_max();
    {
        let draw = ui.get_window_draw_list();
        let _clip = draw.push_clip_rect(min, max, true);
        draw_icon(&draw, min, max, color);
    }
    ui.same_line_with_spacing(0.0, PANEL_GAP);
    ui.text_colored(palette.text, label);
    ui.same_line_with_spacing(0.0, PANEL_GAP);
    muted_paragraph(ui, palette, explanation);
}

fn path_icon_status(row: &Row) -> Status {
    if !path_values_clickable(row) {
        return row.status;
    }
    match &row.content {
        ContentState::NotCompared => Status::Same,
        ContentState::Comparing => Status::Comparing,
        ContentState::Same { .. } => Status::Same,
        ContentState::Different { .. } => Status::Different,
        ContentState::Unavailable { .. } => Status::Unavailable,
    }
}

fn path_icon_color(row: &Row, palette: &Palette) -> [f32; 4] {
    if !path_values_clickable(row) {
        return status_color(row.status, palette);
    }
    match &row.content {
        ContentState::NotCompared => unverified_check_color(palette),
        ContentState::Comparing => palette.accent,
        ContentState::Same { .. } => palette.status_same,
        ContentState::Different { .. } => palette.status_different,
        ContentState::Unavailable { .. } => palette.muted,
    }
}

fn unverified_check_color(palette: &Palette) -> [f32; 4] {
    mix_color(palette.muted, palette.text, 0.35)
}

fn path_values_clickable(row: &Row) -> bool {
    row.status == Status::Same && content_comparable(row)
}

fn path_level_action_available(row: &Row) -> bool {
    row.path != "/"
}

fn path_dataset_note(row: &Row) -> &'static str {
    let has_dataset = row
        .a
        .iter()
        .chain(row.b.iter())
        .any(|summary| matches!(summary.kind, PathKind::Dataset { .. }));
    if !has_dataset {
        return "";
    }
    match &row.content {
        ContentState::NotCompared if path_values_clickable(row) => {
            "\nDataset values are not compared. Click the grey tick to compare them."
        }
        ContentState::NotCompared => "\nDataset values are not compared.",
        ContentState::Comparing => "\nDataset values are being compared.",
        ContentState::Same { .. } if row.status == Status::Same => {
            "\nDataset values were compared and are identical."
        }
        ContentState::Same { .. } => {
            "\nDataset values were compared and are identical, but their metadata differs."
        }
        ContentState::Different { .. } => "\nDataset values were compared and differ.",
        ContentState::Unavailable { .. } => "\nDataset values could not be compared.",
    }
}

fn center_status_cell(ui: &Ui, width: f32) {
    let offset = (ui.content_region_avail()[0] - width).max(0.0) * 0.5;
    ui.set_cursor_pos_x(ui.cursor_pos_x() + offset);
}

fn draw_path_kind_icon(draw: &DrawListMut<'_>, kind: &PathKind, origin: [f32; 2], color: [f32; 4]) {
    let [x, y] = origin;
    match kind {
        PathKind::Group => {
            draw.add_rect([x, y - 6.0], [x + 6.0, y - 3.0], color)
                .filled(true)
                .build();
            draw.add_rect([x, y - 3.0], [x + 13.0, y + 6.0], color)
                .rounding(1.0)
                .filled(true)
                .build();
        }
        PathKind::Dataset { .. } => {
            draw.add_rect([x, y - 6.0], [x + 12.0, y + 6.0], color)
                .rounding(1.0)
                .thickness(1.2)
                .build();
            for offset in [-2.0, 2.0] {
                draw.add_line([x + 3.0, y + offset], [x + 9.0, y + offset], color)
                    .thickness(1.0)
                    .build();
            }
        }
        PathKind::Other => {
            draw.add_circle([x + 6.0, y], 5.5, color)
                .thickness(1.2)
                .build();
            draw.add_circle([x + 6.0, y], 1.5, color)
                .filled(true)
                .build();
        }
    }
}

fn draw_entry_header(
    ui: &Ui,
    row: &Row,
    summary: Option<&EntrySummary>,
    slot: usize,
    index: usize,
    expanded: bool,
    current: Option<&Selection>,
    palette: &Palette,
    cell_background: [f32; 4],
) -> (bool, Option<Selection>) {
    let is_dataset = summary.is_some_and(|entry| matches!(entry.kind, PathKind::Dataset { .. }));
    let active = is_dataset
        && current.is_some_and(|selection| selection.file == slot && selection.path == row.path);
    let label = if summary.is_some() {
        &row.path
    } else {
        "Not present"
    };
    let column_color = if slot == 0 {
        palette.accent
    } else {
        palette.heatmap_low
    };
    let clicked = {
        let _selected = ui.push_style_color(
            StyleColor::Header,
            mix_color(cell_background, column_color, 0.24),
        );
        let _hover = ui.push_style_color(
            StyleColor::HeaderHovered,
            mix_color(cell_background, column_color, 0.36),
        );
        let _pressed = ui.push_style_color(
            StyleColor::HeaderActive,
            mix_color(cell_background, column_color, 0.52),
        );
        ui.selectable_config(format!("##path_{slot}_{index}"))
            .size([0.0, STATUS_ICON_SIZE[1]])
            .selected(active)
            .allow_double_click(true)
            .build()
    };
    let min = ui.item_rect_min();
    let max = ui.item_rect_max();
    let center_y = (min[1] + max[1]) * 0.5;
    let chevron_x = min[0] + 12.0;
    let draw = ui.get_window_draw_list();
    let _clip = draw.push_clip_rect(min, max, true);
    let stroke = if summary.is_some() {
        palette.text
    } else {
        palette.muted
    };
    let chevron = if expanded {
        (
            [chevron_x - 4.0, center_y - 2.0],
            [chevron_x, center_y + 2.0],
            [chevron_x + 4.0, center_y - 2.0],
        )
    } else {
        (
            [chevron_x - 2.0, center_y - 4.0],
            [chevron_x + 2.0, center_y],
            [chevron_x - 2.0, center_y + 4.0],
        )
    };
    draw.add_line(chevron.0, chevron.1, stroke)
        .thickness(1.5)
        .build();
    draw.add_line(chevron.1, chevron.2, stroke)
        .thickness(1.5)
        .build();
    if let Some(summary) = summary {
        let color = match summary.kind {
            PathKind::Group => palette.accent,
            PathKind::Dataset { .. } | PathKind::Other => palette.muted,
        };
        draw_path_kind_icon(&draw, &summary.kind, [min[0] + 27.0, center_y], color);
    }
    draw.add_text(
        [min[0] + 45.0, center_y - ui.text_line_height() * 0.5],
        stroke,
        label,
    );
    let toggled = clicked && !ui.is_mouse_double_clicked(MouseButton::Left);
    let mut selected = None;
    if clicked && is_dataset && ui.is_mouse_double_clicked(MouseButton::Left) {
        selected = Some(Selection {
            file: slot,
            path: row.path.clone(),
        });
    }
    if ui.is_item_hovered() {
        let kind = summary.map_or_else(String::new, |summary| format!("{}\n", summary.kind.name()));
        item_plain_tip(
            ui,
            &if is_dataset {
                format!(
                    "{}\n{kind}Click to expand or collapse both sides; double-click to inspect",
                    row.path,
                )
            } else {
                format!("{}\n{kind}Click to expand or collapse both sides", row.path)
            },
        );
    }
    (toggled, selected)
}

fn attribute_equal(a: &MetadataAttribute, b: &MetadataAttribute) -> bool {
    a.value == b.value && a.kind == b.kind && a.shape == b.shape
}

fn attributes_equal(
    a: &BTreeMap<String, MetadataAttribute>,
    b: &BTreeMap<String, MetadataAttribute>,
) -> bool {
    a.len() == b.len()
        && a.iter().all(|(name, left)| {
            b.get(name)
                .is_some_and(|right| attribute_equal(left, right))
        })
}

fn presence_status(a: bool, b: bool) -> Option<Status> {
    match (a, b) {
        (true, false) => Some(Status::OnlyA),
        (false, true) => Some(Status::OnlyB),
        _ => None,
    }
}

fn dataset_field_status(row: &Row, field: DatasetField) -> Status {
    let a = row.a.as_ref();
    let b = row.b.as_ref();
    if let Some(status) = presence_status(a.is_some(), b.is_some()) {
        return status;
    }
    let (Some(a), Some(b)) = (a, b) else {
        return Status::Unavailable;
    };
    match field {
        DatasetField::Shape => match (&a.kind, &b.kind) {
            (PathKind::Dataset { shape: left }, PathKind::Dataset { shape: right })
                if left == right =>
            {
                Status::Same
            }
            (PathKind::Dataset { .. }, PathKind::Dataset { .. }) => Status::Different,
            (PathKind::Dataset { .. }, _) | (_, PathKind::Dataset { .. }) => Status::Different,
            _ => Status::Same,
        },
        DatasetField::Datatype => {
            if a.datatype == b.datatype {
                Status::Same
            } else {
                Status::Different
            }
        }
        DatasetField::Values => {
            if content_comparable(row) {
                row.content.status()
            } else {
                Status::Unavailable
            }
        }
    }
}

fn dataset_field_icon_status(row: &Row, field: DatasetField) -> Status {
    let status = dataset_field_status(row, field);
    if field == DatasetField::Values && status == Status::NotCompared && content_comparable(row) {
        Status::Same
    } else {
        status
    }
}

fn dataset_field_color(row: &Row, field: DatasetField, palette: &Palette) -> [f32; 4] {
    if field == DatasetField::Values
        && dataset_field_status(row, field) == Status::NotCompared
        && content_comparable(row)
    {
        unverified_check_color(palette)
    } else {
        status_color(dataset_field_icon_status(row, field), palette)
    }
}

fn dataset_details_status(row: &Row) -> Status {
    if let Some(status) = presence_status(row.a.is_some(), row.b.is_some()) {
        return status;
    }
    let statuses = DatasetField::ALL.map(|field| dataset_field_status(row, field));
    if statuses.contains(&Status::Different) {
        Status::Different
    } else if statuses.contains(&Status::Comparing) {
        Status::Comparing
    } else if statuses.contains(&Status::Unavailable) {
        Status::Unavailable
    } else if statuses.contains(&Status::NotCompared) {
        Status::NotCompared
    } else {
        Status::Same
    }
}

fn dataset_field_text(summary: Option<&EntrySummary>, field: DatasetField) -> Option<String> {
    let summary = summary?;
    match field {
        DatasetField::Shape => match &summary.kind {
            PathKind::Dataset { shape } => Some(format!("{shape:?}")),
            _ => None,
        },
        DatasetField::Datatype => summary.datatype.clone(),
        DatasetField::Values => None,
    }
}

fn dataset_values_text(row: &Row) -> Option<String> {
    let ContentState::Same {
        digest: Some(digest),
        ..
    } = &row.content
    else {
        return None;
    };
    Some(format!("#{}", digest.get(..12).unwrap_or(digest)))
}

fn dataset_values_tooltip(row: &Row) -> String {
    if !content_comparable(row) {
        return "Dataset values cannot be compared because shape or datatype differs.".into();
    }
    match &row.content {
        ContentState::NotCompared => {
            "Dataset values are not compared.\nClick the center status icon to compare them in bounded chunks."
                .into()
        }
        ContentState::Comparing => {
            "Comparing dataset values in the background. Memory use stays bounded by chunk size."
                .into()
        }
        ContentState::Same { elements, digest } => {
            let digest = digest
                .as_ref()
                .map(|digest| format!("\nContent hash: {digest}"))
                .unwrap_or_default();
            format!(
                "Dataset values are the same.\nCompared {elements} elements in bounded chunks.{digest}"
            )
        }
        ContentState::Different { elements } => format!(
            "Dataset values differ.\nChecked {elements} elements before finding a differing chunk.\nClick the center status icon to resolve by replacing the whole object."
        ),
        ContentState::Unavailable { error } => format!(
            "Dataset values could not be compared.\n{error}\nClick the center status icon to retry."
        ),
    }
}

fn dataset_field_tooltip(row: &Row, field: DatasetField) -> String {
    if field == DatasetField::Values {
        return dataset_values_tooltip(row);
    }
    let mut lines = vec![format!(
        "{}: {}",
        field.label(),
        dataset_field_status(row, field).label()
    )];
    for (label, summary) in [("A", row.a.as_ref()), ("B", row.b.as_ref())] {
        let value = dataset_field_text(summary, field).unwrap_or_else(|| "Not present".into());
        lines.push(format!("{label}: {value}"));
    }
    lines.join("\n")
}

fn dataset_details_tooltip(row: &Row, status: Status) -> String {
    let mut lines = DatasetField::ALL
        .iter()
        .map(|field| {
            format!(
                "{}: {}",
                field.label(),
                dataset_field_status(row, *field).label()
            )
        })
        .collect::<Vec<_>>();
    match status {
        Status::Different => lines
            .push("Click the center status icon to resolve by replacing the whole object.".into()),
        Status::OnlyA | Status::OnlyB => {
            lines.push("Click the center status icon to review copying the missing object.".into())
        }
        Status::NotCompared => {
            lines.push("Click the center status icon to compare dataset values.".into())
        }
        Status::Unavailable if content_comparable(row) => {
            lines.push("Click the center status icon to retry the dataset value comparison.".into())
        }
        _ => {}
    }
    lines.join("\n")
}

fn draw_dataset_details_cell(
    ui: &Ui,
    row: &Row,
    summary: Option<&EntrySummary>,
    palette: &Palette,
) {
    let Some(summary) = summary else {
        muted_text(ui, palette, "Not present");
        return;
    };
    if !matches!(summary.kind, PathKind::Dataset { .. }) {
        muted_text(ui, palette, "Not a dataset");
        return;
    }
    for (index, field) in DatasetField::ALL.into_iter().enumerate() {
        if index > 0 {
            ui.same_line_with_spacing(0.0, 10.0);
        }
        ui.dummy(DATASET_FIELD_ICON_SIZE);
        draw_status_icon_for_item(
            ui,
            dataset_field_icon_status(row, field),
            DATASET_FIELD_ICON_SIZE,
            dataset_field_color(row, field, palette),
        );
        if ui.is_item_hovered() {
            item_plain_tip(ui, &dataset_field_tooltip(row, field));
        }
        ui.same_line_with_spacing(0.0, CONTROL_INLINE_GAP);
        muted_text(ui, palette, field.label());
        let value = if field == DatasetField::Values {
            dataset_values_text(row)
        } else {
            dataset_field_text(Some(summary), field)
        };
        if let Some(value) = value {
            ui.same_line_with_spacing(0.0, CONTROL_INLINE_GAP);
            ui.text_colored(palette.text, value);
            if field == DatasetField::Values && ui.is_item_hovered() {
                item_plain_tip(ui, &dataset_values_tooltip(row));
            }
        }
    }
}

fn detail_status(row: &Row, kind: &DisplayKind) -> Status {
    let a = row.a.as_ref();
    let b = row.b.as_ref();
    if let Some(status) = presence_status(a.is_some(), b.is_some()) {
        return status;
    }
    let (Some(a), Some(b)) = (a, b) else {
        return Status::Unavailable;
    };
    match kind {
        DisplayKind::Header => row.status,
        DisplayKind::Dataset => dataset_details_status(row),
        DisplayKind::Attribute(name) => match (a.attributes.get(name), b.attributes.get(name)) {
            (Some(left), Some(right)) if attribute_equal(left, right) => Status::Same,
            (Some(_), Some(_)) => Status::Different,
            (Some(_), None) => Status::OnlyA,
            (None, Some(_)) => Status::OnlyB,
            (None, None) => Status::Unavailable,
        },
        DisplayKind::NoAttributes => Status::Same,
        DisplayKind::Unavailable => Status::Unavailable,
    }
}

fn detail_text(summary: Option<&EntrySummary>, kind: &DisplayKind) -> String {
    let Some(summary) = summary else {
        return "Not present".into();
    };
    match kind {
        DisplayKind::Header => summary.detail(),
        DisplayKind::Dataset => summary.detail(),
        DisplayKind::Attribute(name) => summary.attributes.get(name).map_or_else(
            || "Not present".into(),
            |attribute| format!("{name}: {}", compact_attribute_value(&attribute.value)),
        ),
        DisplayKind::NoAttributes => "No attributes".into(),
        DisplayKind::Unavailable => "Metadata unavailable".into(),
    }
}

fn detail_tooltip(row: &Row, kind: &DisplayKind, status: Status) -> String {
    let mut lines = Vec::new();
    match kind {
        DisplayKind::Dataset => return dataset_details_tooltip(row, status),
        DisplayKind::Attribute(name) => {
            for (label, summary) in [("A", row.a.as_ref()), ("B", row.b.as_ref())] {
                let Some(attribute) = summary.and_then(|summary| summary.attributes.get(name))
                else {
                    lines.push(format!("{label}: Not present"));
                    continue;
                };
                let dimensions = if attribute.shape.is_empty() {
                    "scalar".into()
                } else {
                    format!("shape {:?}", attribute.shape)
                };
                lines.push(format!(
                    "{label}: {} ({}; {})",
                    attribute.value,
                    attribute.kind.label(),
                    dimensions
                ));
            }
            if let Some(reason) = attribute_action_restriction(row, name) {
                lines.push(reason);
            } else if status != Status::Same && status != Status::Unavailable {
                lines.push("Click to review and copy this attribute.".into());
            }
        }
        _ => {
            lines.push(format!("{}: {}", kind_label(kind), status.label()));
            if !path_level_action_available(row)
                && matches!(status, Status::Different | Status::OnlyA | Status::OnlyB)
            {
                lines.push("The file root cannot be copied or replaced as a whole; expand it to copy individual attributes.".into());
            } else if status == Status::Different {
                lines.push("Click to review the path-level replacement.".into());
            } else if matches!(status, Status::OnlyA | Status::OnlyB) {
                lines.push("Click to review copying the missing object.".into());
            }
        }
    }
    lines.join("\n")
}

fn kind_label(kind: &DisplayKind) -> &str {
    match kind {
        DisplayKind::Header => "Path",
        DisplayKind::Dataset => "Dataset",
        DisplayKind::Attribute(_) => "Attribute",
        DisplayKind::NoAttributes => "Attributes",
        DisplayKind::Unavailable => "Metadata",
    }
}

fn compact_attribute_value(value: &str) -> String {
    if value.is_empty() {
        return "empty".into();
    }
    let mut lines = value.lines();
    let first = lines.next().unwrap_or("");
    let mut chars = first.chars();
    let compact = chars.by_ref().take(48).collect::<String>();
    if chars.next().is_some() || lines.next().is_some() {
        format!("{compact}...")
    } else {
        compact
    }
}

fn attribute_action_restriction(row: &Row, name: &str) -> Option<String> {
    let a = row.a.as_ref()?;
    let b = row.b.as_ref()?;
    let (Some(a_format), Some(b_format)) = (a.format, b.format) else {
        return Some("Metadata is unavailable for this path.".into());
    };
    if a_format != b_format {
        return Some("Attribute copying requires matching file formats.".into());
    }
    a.attributes
        .get(name)
        .and_then(|attribute| attribute_copy_restriction(a_format, attribute))
        .or_else(|| {
            b.attributes
                .get(name)
                .and_then(|attribute| attribute_copy_restriction(b_format, attribute))
        })
}

fn attribute_direction_restriction(
    resolution: &AttributeResolution,
    direction: SyncDirection,
    same_file: bool,
    write_allowed: [bool; 2],
) -> Option<String> {
    if same_file {
        return Some("Synchronization requires two different files.".into());
    }
    let (source, destination) = direction.slots();
    let (source_attribute, source_format, destination_attribute, destination_format) =
        match direction {
            SyncDirection::AToB => (
                resolution.a.as_ref(),
                resolution.a_format,
                resolution.b.as_ref(),
                resolution.b_format,
            ),
            SyncDirection::BToA => (
                resolution.b.as_ref(),
                resolution.b_format,
                resolution.a.as_ref(),
                resolution.a_format,
            ),
        };
    let Some(source_attribute) = source_attribute else {
        return Some(format!(
            "The attribute is not present on side {}.",
            if source == 0 { "A" } else { "B" }
        ));
    };
    let (Some(source_format), Some(destination_format)) = (source_format, destination_format)
    else {
        return Some("The object is not present on both sides; copy the path first.".into());
    };
    if source_format != destination_format {
        return Some("Attribute copying requires matching file formats.".into());
    }
    if !write_allowed[destination] {
        return Some("The destination file cannot be written while other work is active.".into());
    }
    attribute_copy_restriction(source_format, source_attribute).or_else(|| {
        destination_attribute
            .and_then(|attribute| attribute_copy_restriction(destination_format, attribute))
    })
}

fn attribute_copy_request(
    resolution: &AttributeResolution,
    direction: SyncDirection,
) -> Option<AttributeCopyRequest> {
    let (source, destination) = match direction {
        SyncDirection::AToB => (resolution.a.clone()?, resolution.b.clone()),
        SyncDirection::BToA => (resolution.b.clone()?, resolution.a.clone()),
    };
    Some(AttributeCopyRequest {
        object_path: resolution.object_path.clone(),
        name: resolution.name.clone(),
        source,
        destination,
    })
}

#[derive(Clone)]
struct Row {
    path: String,
    a: Option<EntrySummary>,
    b: Option<EntrySummary>,
    status: Status,
    differences: Vec<&'static str>,
    content: ContentState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DatasetField {
    Shape,
    Datatype,
    Values,
}

impl DatasetField {
    const ALL: [Self; 3] = [Self::Shape, Self::Datatype, Self::Values];

    fn label(self) -> &'static str {
        match self {
            Self::Shape => "Shape",
            Self::Datatype => "Datatype",
            Self::Values => "Values",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum DisplayKind {
    Header,
    Dataset,
    Attribute(String),
    NoAttributes,
    Unavailable,
}

fn display_items<'a>(
    rows: &'a [Row],
    filter: Option<Status>,
    expanded: &BTreeSet<String>,
) -> Vec<(&'a Row, DisplayKind, usize)> {
    let mut items = Vec::new();
    for (row_index, row) in rows
        .iter()
        .filter(|row| filter.is_none_or(|status| row.status == status))
        .enumerate()
    {
        items.push((row, DisplayKind::Header, row_index));
        if expanded.contains(&row.path) {
            if row
                .a
                .iter()
                .chain(row.b.iter())
                .any(|summary| !summary.errors.is_empty())
            {
                items.push((row, DisplayKind::Unavailable, row_index));
                continue;
            }
            if row
                .a
                .iter()
                .chain(row.b.iter())
                .any(|summary| matches!(summary.kind, PathKind::Dataset { .. }))
            {
                items.push((row, DisplayKind::Dataset, row_index));
            }
            let names = row
                .a
                .iter()
                .chain(row.b.iter())
                .flat_map(|summary| summary.attributes.keys().cloned())
                .collect::<BTreeSet<_>>();
            if names.is_empty() {
                items.push((row, DisplayKind::NoAttributes, row_index));
            } else {
                items.extend(
                    names
                        .into_iter()
                        .map(|name| (row, DisplayKind::Attribute(name), row_index)),
                );
            }
        }
    }
    items
}

fn content_comparable(row: &Row) -> bool {
    let (Some(a), Some(b)) = (row.a.as_ref(), row.b.as_ref()) else {
        return false;
    };
    match (&a.kind, &b.kind) {
        (PathKind::Dataset { shape: left }, PathKind::Dataset { shape: right }) => {
            left == right && a.datatype == b.datatype
        }
        _ => false,
    }
}

fn collect(
    file: &File,
    entry: &Entry,
    show_groups: bool,
    metadata: &BTreeMap<String, Result<MetadataSnapshot, String>>,
    paths: &mut BTreeMap<String, EntrySummary>,
) {
    let include = if entry.path == "/" {
        show_groups
            || metadata.get("/").is_none_or(|snapshot| match snapshot {
                Ok(snapshot) => !snapshot.attributes.is_empty(),
                Err(_) => true,
            })
    } else {
        show_groups || !matches!(entry.kind, Kind::Group)
    };
    if include {
        let mut summary = EntrySummary {
            kind: PathKind::from_entry(entry),
            datatype: None,
            format: None,
            attributes: BTreeMap::new(),
            errors: Vec::new(),
        };
        if matches!(entry.kind, Kind::Dataset { .. }) {
            match file.dataset_info(&entry.path) {
                Ok(info) => summary.datatype = Some(info.datatype),
                Err(error) => summary.errors.push(format!("Datatype: {error}")),
            }
        }
        if !matches!(entry.kind, Kind::Other) {
            match metadata.get(&entry.path) {
                Some(Ok(snapshot)) => {
                    summary.format = Some(snapshot.format);
                    summary.attributes = snapshot
                        .attributes
                        .iter()
                        .cloned()
                        .map(|attribute| (attribute.name.clone(), attribute))
                        .collect();
                }
                Some(Err(error)) => summary.errors.push(format!("Metadata: {error}")),
                None => summary
                    .errors
                    .push("Metadata was not collected for this path".into()),
            }
        }
        paths.insert(entry.path.clone(), summary);
    }
    for child in &entry.children {
        collect(file, child, show_groups, metadata, paths);
    }
}

fn collect_tree_paths(entry: &Entry, show_groups: bool, paths: &mut Vec<String>) {
    if entry.path == "/" || show_groups || !matches!(entry.kind, Kind::Group) {
        paths.push(entry.path.clone());
    }
    for child in &entry.children {
        collect_tree_paths(child, show_groups, paths);
    }
}

fn metadata_map(
    file_path: &Path,
    file: &File,
    show_groups: bool,
) -> BTreeMap<String, Result<MetadataSnapshot, String>> {
    let mut paths = Vec::new();
    collect_tree_paths(&file.tree, show_groups, &mut paths);
    inspect_metadata_batch(file_path, &paths)
        .into_iter()
        .collect()
}

fn compare(a_path: &Path, a: &File, b_path: &Path, b: &File, show_groups: bool) -> Vec<Row> {
    let mut left = BTreeMap::new();
    let mut right = BTreeMap::new();
    let left_metadata = metadata_map(a_path, a, show_groups);
    let right_metadata = metadata_map(b_path, b, show_groups);
    collect(a, &a.tree, show_groups, &left_metadata, &mut left);
    collect(b, &b.tree, show_groups, &right_metadata, &mut right);
    let mut paths: Vec<_> = left.keys().chain(right.keys()).cloned().collect();
    paths.sort();
    paths.dedup();
    paths
        .into_iter()
        .map(|path| {
            let a = left.remove(&path);
            let b = right.remove(&path);
            let mut differences = Vec::new();
            let status = match (&a, &b) {
                (Some(a), Some(b)) if !a.errors.is_empty() || !b.errors.is_empty() => {
                    Status::Unavailable
                }
                (Some(a), Some(b)) => {
                    if a.kind != b.kind {
                        differences.push(
                            if matches!(a.kind, PathKind::Dataset { .. })
                                && matches!(b.kind, PathKind::Dataset { .. })
                            {
                                "shape"
                            } else {
                                "object kind"
                            },
                        );
                    }
                    if a.datatype != b.datatype {
                        differences.push("datatype");
                    }
                    if !attributes_equal(&a.attributes, &b.attributes) {
                        differences.push("attributes");
                    }
                    if differences.is_empty() {
                        Status::Same
                    } else {
                        Status::Different
                    }
                }
                (Some(_), None) => Status::OnlyA,
                (None, Some(_)) => Status::OnlyB,
                (None, None) => unreachable!(),
            };
            Row {
                path,
                a,
                b,
                status,
                differences,
                content: ContentState::NotCompared,
            }
        })
        .collect()
}

#[derive(Default)]
pub(super) struct State {
    rows: Option<Vec<Row>>,
    job: BackgroundJob<(), Vec<Row>>,
    error: Option<String>,
    filter: Option<Status>,
    expanded: BTreeSet<String>,
    needs_redraw: bool,
    pending_sync: Option<(SyncDirection, Vec<CopyItem>)>,
    show_sync_prompt: bool,
    pending_resolution: Option<Row>,
    show_resolution_prompt: bool,
    pending_attribute: Option<AttributeResolution>,
    show_attribute_prompt: bool,
    sync_request: Option<SyncRequest>,
    content_job: BackgroundJob<String, DatasetContentComparison>,
}

impl State {
    pub(super) fn expand_snapshot(
        &mut self,
        options: &super::SnapshotOptions,
    ) -> Result<(), String> {
        let Some(rows) = &self.rows else {
            return Ok(());
        };
        for path in &options.expanded_paths {
            if !rows.iter().any(|row| row.path == *path) {
                return Err(format!(
                    "Screenshot path comparison path was not found: {path}"
                ));
            }
        }
        self.expanded.extend(options.expanded_paths.iter().cloned());
        Ok(())
    }

    pub(super) fn snapshot_ready(&self, options: &super::SnapshotOptions) -> bool {
        self.rows.is_some()
            && !self.is_busy()
            && options
                .expanded_paths
                .iter()
                .all(|path| self.expanded.contains(path))
    }

    pub fn invalidate(&mut self) {
        self.rows = None;
        self.job.reset();
        self.error = None;
        self.filter = None;
        self.expanded.clear();
        self.needs_redraw = false;
        self.pending_sync = None;
        self.show_sync_prompt = false;
        self.pending_resolution = None;
        self.show_resolution_prompt = false;
        self.pending_attribute = None;
        self.show_attribute_prompt = false;
        self.sync_request = None;
        self.content_job.reset();
    }

    pub fn is_busy(&self) -> bool {
        self.job.is_busy() || self.content_job.is_busy()
    }

    pub fn take_redraw(&mut self) -> bool {
        std::mem::take(&mut self.needs_redraw)
    }

    pub fn active_tasks(&self) -> Vec<PluginLoadingTask> {
        let mut tasks = Vec::new();
        if self.job.is_busy() {
            tasks.push(PluginLoadingTask::PathComparison);
        }
        if self.content_job.is_busy() {
            tasks.push(PluginLoadingTask::DatasetContentComparison);
        }
        tasks
    }

    pub fn cancel_task(&mut self, task: PluginLoadingTask) {
        match task {
            PluginLoadingTask::PathComparison => {
                self.job.cancel();
            }
            PluginLoadingTask::DatasetContentComparison => {
                self.content_job.cancel();
            }
            PluginLoadingTask::PathSynchronization => {}
            _ => {}
        }
    }

    pub(super) fn take_mutation_request(
        &mut self,
        paths: &[PathBuf],
    ) -> Option<PluginMutationRequest> {
        let request = self.sync_request.take()?;
        let (source, destination) = request.direction().slots();
        let source_path = paths.get(source)?.clone();
        let destination_path = paths.get(destination)?.clone();
        Some(PluginMutationRequest {
            target: Some(destination),
            task: PluginLoadingTask::PathSynchronization,
            work: Box::new(move || {
                let (copied, error, action, noun) = match request {
                    SyncRequest::Missing(_, plan) => {
                        let outcome = copy_missing_objects(&source_path, &destination_path, &plan);
                        (outcome.copied, outcome.error, "Copied", "object")
                    }
                    SyncRequest::Replace(_, item) => {
                        let outcome = replace_hdf5_object(&source_path, &destination_path, &item);
                        (outcome.copied, outcome.error, "Replaced", "object")
                    }
                    SyncRequest::Attribute(_, request) => {
                        let result = copy_metadata_attribute(
                            &source_path,
                            &destination_path,
                            &request.object_path,
                            &request.name,
                            &request.source,
                            request.destination.as_ref(),
                        );
                        match result {
                            Ok(()) => (1, None, "Copied", "attribute"),
                            Err(error) => (0, Some(error), "Copied", "attribute"),
                        }
                    }
                };
                let noun = if copied == 1 {
                    noun.to_owned()
                } else {
                    format!("{noun}s")
                };
                match error {
                    Some(error) => Err(format!(
                        "{action} {copied} {noun}; synchronization stopped: {error}"
                    )),
                    None => Ok(format!("{action} {copied} {noun}.")),
                }
            }),
        })
    }

    pub(super) fn poll(&mut self, notices: &mut NoticeCenter) {
        if let Some((_, result)) = self.job.poll("Comparison worker stopped unexpectedly") {
            match result {
                Ok(rows) => {
                    self.rows = Some(rows);
                }
                Err(error) => {
                    notices.error(format!("Comparison failed: {error}"));
                    self.error = Some(error);
                }
            }
            self.needs_redraw = true;
        }
        if let Some((path, result)) = self
            .content_job
            .poll("Dataset content comparison worker stopped unexpectedly")
        {
            let content = match result {
                Ok(result) => ContentState::from_result(result),
                Err(error) => {
                    notices.error(format!(
                        "Dataset value comparison failed for {path}: {error}"
                    ));
                    ContentState::Unavailable { error }
                }
            };
            if let Some(row) = self
                .rows
                .as_mut()
                .and_then(|rows| rows.iter_mut().find(|row| row.path == path))
            {
                row.content = content;
            }
            self.needs_redraw = true;
        }
    }

    fn start_content_job(&mut self, path: String, paths: &[PathBuf]) {
        let Some(a_path) = paths.first().cloned() else {
            return;
        };
        let Some(b_path) = paths.get(1).cloned() else {
            return;
        };
        let object_path = path.clone();
        self.content_job.start(path, move |cancelled| {
            compare_dataset_contents(&a_path, &object_path, &b_path, &object_path, cancelled)
        });
        self.needs_redraw = true;
    }

    fn start(&mut self, paths: &[PathBuf], options: OpenOptions, show_groups: bool) {
        let Some(a_path) = paths.first().cloned() else {
            return;
        };
        let Some(b_path) = paths.get(1).cloned() else {
            return;
        };
        self.job.start((), move |_| {
            let a = File::open_with_options(&a_path, options.clone()).map_err(|e| e.to_string())?;
            let b = File::open_with_options(&b_path, options).map_err(|e| e.to_string())?;
            Ok(compare(&a_path, &a, &b_path, &b, show_groups))
        });
    }
}

pub(super) fn draw(lab: &mut PluginLab, ui: &Ui, context: PluginContext<'_>) -> Option<Selection> {
    let has_example = super::draw_example_pair_button(
        ui,
        lab,
        context.settings,
        context.file_paths,
        "Path comparison A + B",
    );
    if has_example {
        ui.spacing();
    }
    if context.files.len() < 2 {
        empty_state(
            ui,
            &context.settings.palette,
            if has_example {
                "Load files A and B from the Files menu, or use the example button above."
            } else {
                "Load files A and B from the Files menu to compare their paths."
            },
        );
        return None;
    }
    let a = context.files.first().expect("checked A is loaded");
    let b = context.files.get(1).expect("checked B is loaded");
    if lab.comparison.rows.is_none()
        && !lab.comparison.job.is_busy()
        && lab.comparison.error.is_none()
        && !lab.comparison.job.is_cancelled_for(&())
    {
        lab.comparison.start(
            context.file_paths,
            OpenOptions {
                spectral: None,
                max_depth: context.settings.tree_max_depth,
                max_objects: context.settings.tree_max_objects,
            },
            context.settings.path_comparison_show_groups,
        );
    }
    if let Some(error) = &lab.comparison.error {
        inline_error(
            ui,
            &context.settings.palette,
            format!("Comparison failed: {error}"),
        );
        return None;
    }
    let Some(mut rows) = lab.comparison.rows.take() else {
        return None;
    };
    let counts = [
        Status::Same,
        Status::Different,
        Status::OnlyA,
        Status::OnlyB,
        Status::Unavailable,
    ]
    .map(|status| rows.iter().filter(|row| row.status == status).count());
    let palette = &context.settings.palette;
    let available_width = ui.content_region_avail()[0];
    let mut line_width = 0.0;
    let plans = [copy_plan(a, b), copy_plan(b, a)];
    let same_file =
        context.file_paths.len() < 2 || same_file(&context.file_paths[0], &context.file_paths[1]);
    let mut start_sync: Option<SyncRequest> = None;
    let mut content_request: Option<String> = None;
    let filters = [
        (None, format!("All {}##filter_all", rows.len())),
        (
            Some(Status::Same),
            format!("Same metadata {}##filter_same", counts[0]),
        ),
        (
            Some(Status::Different),
            format!("Different metadata {}##filter_different", counts[1]),
        ),
        (
            Some(Status::OnlyA),
            format!("Only A {}##filter_only_a", counts[2]),
        ),
        (
            Some(Status::OnlyB),
            format!("Only B {}##filter_only_b", counts[3]),
        ),
        (
            Some(Status::Unavailable),
            format!("Unavailable {}##filter_unavailable", counts[4]),
        ),
    ];
    for (target, label) in filters {
        if target == Some(Status::Unavailable) && counts[4] == 0 {
            continue;
        }
        let width = ui.calc_text_size(label.split("##").next().unwrap_or(""))[0] + 20.0;
        if line_width > 0.0 && line_width + 8.0 + width <= available_width {
            ui.same_line_with_spacing(0.0, PANEL_GAP);
            line_width += 8.0 + width;
        } else {
            line_width = width;
        }
        let active = lab.comparison.filter == target;
        let color = target.map_or(palette.accent, |status| status_color(status, palette));
        let _button = ui.push_style_color(
            StyleColor::Button,
            if active {
                mix_color(palette.panel, color, 0.65)
            } else {
                mix_color(palette.panel, color, 0.28)
            },
        );
        let _border =
            ui.push_style_color(StyleColor::Border, mix_color(palette.border, color, 0.35));
        let _frame_border = ui.push_style_var(StyleVar::FrameBorderSize(1.0));
        let _hover = ui.push_style_color(
            StyleColor::ButtonHovered,
            mix_color(palette.panel, color, 0.46),
        );
        let _active = ui.push_style_color(
            StyleColor::ButtonActive,
            mix_color(palette.panel, color, 0.60),
        );
        if ui.button(label) {
            lab.comparison.filter = if active { None } else { target };
        }
        item_tip(
            ui,
            context.settings.tutorial_tips,
            "",
            "Filter the path table by this comparison status.",
        );
    }
    if !same_file && context.write_allowed.iter().all(|allowed| *allowed) {
        for (index, direction) in [SyncDirection::AToB, SyncDirection::BToA]
            .into_iter()
            .enumerate()
        {
            let label = format!(
                "Copy missing {} ({})",
                direction.label(),
                plans[index].len()
            );
            let width = ui.calc_text_size(&label)[0] + 20.0;
            if line_width > 0.0 && line_width + 8.0 + width <= available_width {
                ui.same_line_with_spacing(0.0, PANEL_GAP);
                line_width += 8.0 + width;
            } else {
                line_width = width;
            }
            if ui.button(label) && !plans[index].is_empty() {
                lab.comparison.pending_sync = Some((direction, plans[index].clone()));
                lab.comparison.show_sync_prompt = true;
            }
            item_tip(
                ui,
                context.settings.tutorial_tips,
                "",
                "Review missing paths before copying them to the other file.",
            );
        }
    }
    ui.spacing();
    if same_file {
        ui.text_wrapped("Synchronization requires two different files.");
    }
    let items = display_items(&rows, lab.comparison.filter, &lab.comparison.expanded);
    let cell_padding = ui.clone_style().cell_padding();
    let row_height = (STATUS_ICON_SIZE[1] + cell_padding[1] * 2.0)
        .max(ui.text_line_height() + 4.0 + cell_padding[1] * 2.0);
    let mut selected = None;
    let flags = TableFlags::SCROLL_Y | TableFlags::BORDERS_INNER_V | TableFlags::BORDERS_OUTER;
    let height = ui.content_region_avail()[1].max(1.0);
    let mut toggled_paths = Vec::new();
    if let Some(_table) =
        ui.begin_table_with_sizing("comparison_table", 3, flags, [0.0, height], 0.0)
    {
        ui.table_setup_column_stretch_weight("File A", TableColumnFlags::NONE, 1.0);
        ui.table_setup_column_fixed_width("Status", TableColumnFlags::NONE, 48.0);
        ui.table_setup_column_stretch_weight("File B", TableColumnFlags::NONE, 1.0);
        ui.table_setup_scroll_freeze(0, 1);
        ui.table_next_row();
        ui.table_set_cell_bg_color(mix_color(palette.panel, palette.accent, 0.35), 0);
        ui.table_set_cell_bg_color(palette.panel, 1);
        ui.table_set_cell_bg_color(
            mix_color(palette.panel, status_color(Status::OnlyB, palette), 0.35),
            2,
        );
        ui.table_next_column();
        ui.text(format!("A  ·  {}", a.name));
        if ui.is_item_hovered() {
            item_plain_tip(ui, &a.name);
        }
        ui.table_next_column();
        center_status_cell(ui, ui.calc_text_size("Status")[0]);
        ui.text("Status");
        ui.table_next_column();
        ui.text(format!("B  ·  {}", b.name));
        if ui.is_item_hovered() {
            item_plain_tip(ui, &b.name);
        }
        let mut render_item = |index: usize| {
            let (row, kind, row_index) = items[index].clone();
            let detail = if matches!(kind, DisplayKind::Header) {
                None
            } else {
                Some((
                    detail_text(row.a.as_ref(), &kind),
                    detail_text(row.b.as_ref(), &kind),
                    detail_status(row, &kind),
                ))
            };
            ui.table_next_row_with_flags(TableRowFlags::NONE, row_height);
            let tint = if matches!(kind, DisplayKind::Header) {
                if row_index % 2 == 0 {
                    0.16
                } else {
                    0.22
                }
            } else if row_index % 2 == 0 {
                0.08
            } else {
                0.12
            };
            let a_background = mix_color(palette.panel, palette.accent, tint);
            let b_background = mix_color(palette.panel, status_color(Status::OnlyB, palette), tint);
            ui.table_set_cell_bg_color(a_background, 0);
            ui.table_set_cell_bg_color(palette.background, 1);
            ui.table_set_cell_bg_color(b_background, 2);
            ui.table_next_column();
            match kind.clone() {
                DisplayKind::Header => {
                    let expanded = lab.comparison.expanded.contains(&row.path);
                    let (toggled, next) = draw_entry_header(
                        ui,
                        row,
                        row.a.as_ref(),
                        0,
                        index,
                        expanded,
                        context.selection,
                        palette,
                        a_background,
                    );
                    if toggled {
                        toggled_paths.push(row.path.clone());
                    }
                    if let Some(next) = next {
                        selected = Some(next);
                    }
                    ui.table_next_column();
                    center_status_cell(ui, STATUS_ICON_SIZE[0]);
                    let status_clicked =
                        ui.invisible_button(format!("##status_{index}"), STATUS_ICON_SIZE);
                    if status_clicked {
                        if path_values_clickable(row) {
                            if !lab.comparison.content_job.is_busy()
                                && !matches!(row.content, ContentState::Comparing)
                            {
                                content_request = Some(row.path.clone());
                            }
                        } else if path_level_action_available(row)
                            && context.write_allowed.iter().all(|allowed| *allowed)
                            && !same_file
                        {
                            if row.status == Status::Different {
                                lab.comparison.pending_resolution = Some(row.clone());
                                lab.comparison.show_resolution_prompt = true;
                            }
                            let transfer = match row.status {
                                Status::OnlyA => {
                                    row.a.as_ref().map(|entry| (SyncDirection::AToB, entry))
                                }
                                Status::OnlyB => {
                                    row.b.as_ref().map(|entry| (SyncDirection::BToA, entry))
                                }
                                _ => None,
                            };
                            if let Some((direction, entry)) = transfer {
                                if let Some(kind) = entry.kind.object_kind() {
                                    lab.comparison.pending_sync = Some((
                                        direction,
                                        vec![CopyItem {
                                            path: row.path.clone(),
                                            kind,
                                        }],
                                    ));
                                    lab.comparison.show_sync_prompt = true;
                                }
                            }
                        }
                    }
                    draw_status_icon_for_item(
                        ui,
                        path_icon_status(row),
                        STATUS_ICON_SIZE,
                        path_icon_color(row, palette),
                    );
                    if ui.is_item_hovered() {
                        let dataset_note = path_dataset_note(row);
                        let detail = if row.status == Status::Different {
                            if path_level_action_available(row) {
                                format!(
                                    "Different metadata: {}. Click to resolve.{dataset_note}",
                                    row.differences.join(", "),
                                )
                            } else {
                                format!(
                                    "Different metadata: {}. Expand to copy individual root attributes.{dataset_note}",
                                    row.differences.join(", "),
                                )
                            }
                        } else if row.status == Status::Unavailable {
                            let errors = row
                                .a
                                .iter()
                                .chain(row.b.iter())
                                .flat_map(|summary| summary.errors.iter())
                                .cloned()
                                .collect::<Vec<_>>()
                                .join("\n");
                            format!("Metadata unavailable\n{errors}{dataset_note}")
                        } else {
                            match row.status {
                                Status::OnlyA if !same_file && path_level_action_available(row) => {
                                    format!("Only A: click to copy this path to B.{dataset_note}")
                                }
                                Status::OnlyB if !same_file && path_level_action_available(row) => {
                                    format!("Only B: click to copy this path to A.{dataset_note}")
                                }
                                _ => format!("{}.{dataset_note}", row.status.path_label()),
                            }
                        };
                        item_plain_tip(ui, &detail);
                    }
                    ui.table_next_column();
                    let (toggled, next) = draw_entry_header(
                        ui,
                        row,
                        row.b.as_ref(),
                        1,
                        index,
                        expanded,
                        context.selection,
                        palette,
                        b_background,
                    );
                    if toggled {
                        toggled_paths.push(row.path.clone());
                    }
                    if let Some(next) = next {
                        selected = Some(next);
                    }
                }
                _ => {
                    let (a_detail, b_detail, status) = detail.as_ref().expect("detail row");
                    let status = *status;
                    let text_offset =
                        ((row_height - ui.text_line_height()) * 0.5 - cell_padding[1]).max(0.0);
                    ui.set_cursor_pos_y(ui.cursor_pos_y() + text_offset);
                    ui.set_cursor_pos_x(ui.cursor_pos_x() + 12.0);
                    if matches!(kind, DisplayKind::Dataset) {
                        draw_dataset_details_cell(ui, row, row.a.as_ref(), palette);
                    } else {
                        muted_text(ui, palette, &a_detail);
                        if ui.is_item_hovered() {
                            item_plain_tip(ui, &detail_tooltip(row, &kind, status));
                        }
                    }
                    ui.table_next_column();
                    ui.set_cursor_pos_y(
                        ui.cursor_pos_y()
                            + ((row_height - DETAIL_ICON_SIZE[1]) * 0.5 - cell_padding[1]).max(0.0),
                    );
                    center_status_cell(ui, DETAIL_ICON_SIZE[0]);
                    let status_clicked =
                        ui.invisible_button(format!("##detail_status_{index}"), DETAIL_ICON_SIZE);
                    if status_clicked {
                        match kind.clone() {
                            DisplayKind::Dataset
                                if matches!(status, Status::NotCompared | Status::Unavailable) =>
                            {
                                if content_comparable(row)
                                    && !lab.comparison.content_job.is_busy()
                                    && !matches!(row.content, ContentState::Comparing)
                                {
                                    content_request = Some(row.path.clone());
                                }
                            }
                            _ if !context.write_allowed.iter().all(|allowed| *allowed)
                                || same_file => {}
                            DisplayKind::Attribute(name)
                                if !matches!(status, Status::Same | Status::Unavailable) =>
                            {
                                lab.comparison.pending_attribute =
                                    Some(AttributeResolution {
                                        object_path: row.path.clone(),
                                        name: name.clone(),
                                        a: row.a.as_ref().and_then(|summary| {
                                            summary.attributes.get(&name).cloned()
                                        }),
                                        b: row.b.as_ref().and_then(|summary| {
                                            summary.attributes.get(&name).cloned()
                                        }),
                                        a_format: row.a.as_ref().and_then(|summary| summary.format),
                                        b_format: row.b.as_ref().and_then(|summary| summary.format),
                                    });
                                lab.comparison.show_attribute_prompt = true;
                            }
                            DisplayKind::Unavailable | DisplayKind::NoAttributes => {}
                            _ if status == Status::Different
                                && path_level_action_available(row) =>
                            {
                                lab.comparison.pending_resolution = Some(row.clone());
                                lab.comparison.show_resolution_prompt = true;
                            }
                            _ if matches!(status, Status::OnlyA | Status::OnlyB)
                                && path_level_action_available(row) =>
                            {
                                let transfer = match status {
                                    Status::OnlyA => {
                                        row.a.as_ref().map(|entry| (SyncDirection::AToB, entry))
                                    }
                                    Status::OnlyB => {
                                        row.b.as_ref().map(|entry| (SyncDirection::BToA, entry))
                                    }
                                    _ => None,
                                };
                                if let Some((direction, entry)) = transfer {
                                    if let Some(kind) = entry.kind.object_kind() {
                                        lab.comparison.pending_sync = Some((
                                            direction,
                                            vec![CopyItem {
                                                path: row.path.clone(),
                                                kind,
                                            }],
                                        ));
                                        lab.comparison.show_sync_prompt = true;
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    draw_status_icon_for_item(
                        ui,
                        status,
                        DETAIL_ICON_SIZE,
                        status_color(status, palette),
                    );
                    if ui.is_item_hovered() {
                        item_plain_tip(ui, &detail_tooltip(row, &kind, status));
                    }
                    ui.table_next_column();
                    ui.set_cursor_pos_y(ui.cursor_pos_y() + text_offset);
                    ui.set_cursor_pos_x(ui.cursor_pos_x() + 12.0);
                    if matches!(kind, DisplayKind::Dataset) {
                        draw_dataset_details_cell(ui, row, row.b.as_ref(), palette);
                    } else {
                        muted_text(ui, palette, &b_detail);
                        if ui.is_item_hovered() {
                            item_plain_tip(ui, &detail_tooltip(row, &kind, status));
                        }
                    }
                }
            }
        };
        let mut clipper = ListClipper::new(items.len())
            .items_height(row_height)
            .begin(ui);
        while clipper.step() {
            for index in clipper.display_start()..clipper.display_end() {
                render_item(index);
            }
        }
    }
    drop(items);
    toggled_paths.sort();
    toggled_paths.dedup();
    for path in toggled_paths {
        if !lab.comparison.expanded.insert(path.clone()) {
            lab.comparison.expanded.remove(&path);
        }
        lab.comparison.needs_redraw = true;
    }
    if let Some(path) = content_request {
        if let Some(row) = rows.iter_mut().find(|row| row.path == path) {
            row.content = ContentState::Comparing;
        }
        lab.comparison.start_content_job(path, context.file_paths);
    }
    const SYNC_PROMPT: &str = "Confirm path copy##path_sync_prompt";
    if std::mem::take(&mut lab.comparison.show_sync_prompt) {
        ui.open_popup(SYNC_PROMPT);
    }
    if let Some(_popup) = ui
        .begin_modal_popup_config(SYNC_PROMPT)
        .flags(WindowFlags::ALWAYS_AUTO_RESIZE)
        .begin()
    {
        if let Some((direction, plan)) = lab.comparison.pending_sync.clone() {
            ui.text(format!(
                "Copy {} missing object(s) {}?",
                plan.len(),
                direction.label()
            ));
            ui.separator();
            ui.text("Groups include their children and attributes.");
            ui.text("Missing parent groups will be created.");
            ui.text("Existing paths stay unchanged.");
            ui.text("Referenced objects may also be copied.");
            ui.spacing();
            if ui.button("Copy##confirm_path_sync") {
                start_sync = Some(SyncRequest::Missing(direction, plan));
                lab.comparison.pending_sync = None;
                ui.close_current_popup();
            }
            ui.same_line();
            if ui.button("Cancel##cancel_path_sync") {
                lab.comparison.pending_sync = None;
                ui.close_current_popup();
            }
        } else {
            ui.close_current_popup();
        }
    } else if !ui.is_popup_open(SYNC_PROMPT) {
        lab.comparison.pending_sync = None;
    }
    const RESOLUTION_PROMPT: &str = "Resolve different path##path_resolution_prompt";
    if std::mem::take(&mut lab.comparison.show_resolution_prompt) {
        ui.open_popup(RESOLUTION_PROMPT);
    }
    if let Some(_popup) = ui
        .begin_modal_popup_config(RESOLUTION_PROMPT)
        .flags(WindowFlags::ALWAYS_AUTO_RESIZE)
        .begin()
    {
        if let Some(row) = lab.comparison.pending_resolution.clone() {
            ui.text(format!("Resolve {}", row.path));
            let mut differences = row.differences.clone();
            if matches!(row.content, ContentState::Different { .. }) {
                differences.push("dataset values");
            }
            ui.text(format!("Different: {}", differences.join(", ")));
            ui.separator();
            let may_replace = path_level_action_available(&row);
            if may_replace {
                ui.text("The chosen side replaces the entire object on the other side.");
                ui.text("Dataset values are copied too; path filters compare metadata only.");
                ui.text("References to the old destination object may need review.");
            } else {
                ui.text("The file root cannot be replaced as a whole.");
                ui.text("Expand it and copy individual root attributes instead.");
            }
            if may_replace
                && (row
                    .a
                    .as_ref()
                    .is_some_and(|entry| matches!(entry.kind, PathKind::Group))
                    || row
                        .b
                        .as_ref()
                        .is_some_and(|entry| matches!(entry.kind, PathKind::Group)))
            {
                ui.text("Replacing a group removes destination-only children.");
            }
            ui.spacing();
            for (direction, summary, label) in [
                (SyncDirection::AToB, row.a.as_ref(), "Replace B with A"),
                (SyncDirection::BToA, row.b.as_ref(), "Replace A with B"),
            ] {
                if may_replace {
                    if let Some(summary) =
                        summary.filter(|entry| !matches!(entry.kind, PathKind::Other))
                    {
                        if ui.button(label) {
                            if let Some(kind) = summary.kind.object_kind() {
                                start_sync = Some(SyncRequest::Replace(
                                    direction,
                                    CopyItem {
                                        path: row.path.clone(),
                                        kind,
                                    },
                                ));
                            }
                            lab.comparison.pending_resolution = None;
                            ui.close_current_popup();
                        }
                        ui.same_line();
                    }
                }
            }
            if ui.button("Cancel##cancel_path_resolution") {
                lab.comparison.pending_resolution = None;
                ui.close_current_popup();
            }
        } else {
            ui.close_current_popup();
        }
    } else if !ui.is_popup_open(RESOLUTION_PROMPT) {
        lab.comparison.pending_resolution = None;
    }
    const ATTRIBUTE_PROMPT: &str = "Resolve different attribute##path_attribute_prompt";
    if std::mem::take(&mut lab.comparison.show_attribute_prompt) {
        ui.open_popup(ATTRIBUTE_PROMPT);
    }
    if let Some(_popup) = ui
        .begin_modal_popup_config(ATTRIBUTE_PROMPT)
        .flags(WindowFlags::ALWAYS_AUTO_RESIZE)
        .begin()
    {
        if let Some(resolution) = lab.comparison.pending_attribute.clone() {
            ui.text(format!(
                "Attribute {} at {}",
                resolution.name, resolution.object_path
            ));
            ui.separator();
            for (label, attribute) in [("A", resolution.a.as_ref()), ("B", resolution.b.as_ref())] {
                match attribute {
                    Some(attribute) => ui.text(format!(
                        "{label}: present [{}; shape {:?}]",
                        attribute.kind.label(),
                        attribute.shape
                    )),
                    None => ui.text(format!("{label}: Not present")),
                }
            }
            ui.text("Only this attribute is changed. Dataset values, shape, datatype, and other metadata stay unchanged.");
            ui.separator();
            for (direction, label) in [
                (
                    SyncDirection::AToB,
                    "Copy attribute A -> B##copy_attribute_a_b",
                ),
                (
                    SyncDirection::BToA,
                    "Copy attribute B -> A##copy_attribute_b_a",
                ),
            ] {
                match attribute_direction_restriction(
                    &resolution,
                    direction,
                    same_file,
                    context.write_allowed,
                ) {
                    Some(reason) => {
                        ui.text_wrapped(format!("{}: {reason}", direction.label()));
                    }
                    None => {
                        if ui.button(label) {
                            if let Some(request) = attribute_copy_request(&resolution, direction) {
                                start_sync = Some(SyncRequest::Attribute(direction, request));
                            }
                            lab.comparison.pending_attribute = None;
                            ui.close_current_popup();
                        }
                    }
                }
            }
            ui.spacing();
            if ui.button("Cancel##cancel_attribute_resolution") {
                lab.comparison.pending_attribute = None;
                ui.close_current_popup();
            }
        } else {
            ui.close_current_popup();
        }
    } else if !ui.is_popup_open(ATTRIBUTE_PROMPT) {
        lab.comparison.pending_attribute = None;
    }
    if let Some(request) = start_sync {
        lab.comparison.sync_request = Some(request);
        lab.comparison.pending_sync = None;
    }
    lab.comparison.rows = Some(rows);
    selected
}

#[cfg(test)]
mod tests {
    use super::*;
    use dear_app::imgui::{Condition, Context};

    #[cfg(windows)]
    type TestReference = hdf5_metno::ObjectReference2;
    #[cfg(not(windows))]
    type TestReference = hdf5_metno::ObjectReference1;

    fn demo_files() -> ([PathBuf; 2], [File; 2]) {
        let examples = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/plugins/path_comparison");
        let paths = ["plugin_demo_a.hdf5", "plugin_demo_b.hdf5"].map(|name| examples.join(name));
        let files = paths.each_ref().map(|path| File::open(path).unwrap());
        (paths, files)
    }

    #[test]
    fn verified_checks_stay_green_across_gui_and_data_profiles() {
        let settings = Settings::load().unwrap();
        let ([a_path, b_path], [a, b]) = demo_files();
        let rows = compare(&a_path, &a, &b_path, &b, true);
        let mut row = rows
            .into_iter()
            .find(|row| row.path == "/measurements/value_only")
            .unwrap();
        row.content = ContentState::Same {
            elements: 1,
            digest: None,
        };
        for theme in &settings.profiles {
            for data in &settings.data_color_profiles {
                let mut palette = theme.palette.clone();
                palette.nan = data.nan;
                palette.fill = data.fill;
                palette.positive_inf = data.positive_inf;
                palette.negative_inf = data.negative_inf;
                let green = palette.status_same;
                assert!(green[1] > green[0] && green[1] > green[2], "{}", theme.name);
                // Neither legacy GUI colormap fields nor active special colors
                // may determine a comparison result's semantic status.
                palette.heatmap_mid = [1.0; 4];
                assert_eq!(status_color(Status::Same, &palette), green);
                assert_eq!(path_icon_color(&row, &palette), green);
                assert_eq!(
                    status_color(Status::Different, &palette),
                    palette.status_different
                );
                row.content = ContentState::NotCompared;
                assert_ne!(path_icon_color(&row, &palette), green);
                row.content = ContentState::Same {
                    elements: 1,
                    digest: None,
                };
            }
        }
    }

    #[test]
    fn compares_demo_shapes_datatypes_attributes_and_paths() {
        let ([a_path, b_path], [a, b]) = demo_files();
        let rows = compare(&a_path, &a, &b_path, &b, true);
        let row = |path: &str| rows.iter().find(|row| row.path == path).unwrap();
        assert_eq!(row("/").status, Status::Different);
        assert_eq!(row("/").differences, ["attributes"]);
        assert_eq!(row("/measurements/shared").status, Status::Different);
        assert_eq!(row("/measurements/shared").differences, ["attributes"]);
        assert_eq!(row("/measurements/value_only").status, Status::Same);
        assert_eq!(row("/measurements/changed_shape").differences, ["shape"]);
        assert_eq!(
            row("/measurements/changed_datatype").differences,
            ["datatype"]
        );
        assert_eq!(
            row("/measurements/changed_attribute").differences,
            ["attributes"]
        );
        assert_eq!(
            row("/measurements/missing_attribute").differences,
            ["attributes"]
        );
        assert_eq!(row("/measurements").differences, ["attributes"]);
        assert_eq!(
            row("/measurements/many_attributes").differences,
            ["attributes"]
        );
        assert_eq!(
            row("/measurements/long_path_without_spaces_that_must_wrap_inside_the_comparison_cell")
                .status,
            Status::Same
        );
        assert_eq!(
            row("/structure_variant").differences,
            ["object kind", "datatype", "attributes"]
        );
        assert_eq!(row("/measurements/only_a").status, Status::OnlyA);
        assert_eq!(row("/measurements/only_b").status, Status::OnlyB);
        assert_eq!(row("/coordinates/latitude").status, Status::Same);
    }

    #[test]
    fn compares_root_attributes_and_displays_them_when_expanded() {
        let ([a_path, b_path], [a, b]) = demo_files();
        let rows = compare(&a_path, &a, &b_path, &b, true);
        let root = rows.iter().find(|row| row.path == "/").unwrap();
        assert_eq!(root.status, Status::Different);
        assert_eq!(root.differences, ["attributes"]);
        assert!(!path_level_action_available(root));
        assert!(!path_values_clickable(root));
        assert_eq!(
            root.a.as_ref().unwrap().attributes["title"].value,
            "H5Jive path comparison demo"
        );
        assert_eq!(
            root.a.as_ref().unwrap().attributes["processing_level"].value,
            "baseline"
        );
        assert_eq!(
            root.b.as_ref().unwrap().attributes["processing_level"].value,
            "reprocessed"
        );

        let mut expanded = BTreeSet::new();
        expanded.insert("/".into());
        let items = display_items(&rows, Some(Status::Different), &expanded);
        let root_items = items
            .iter()
            .filter(|(row, _, _)| row.path == "/")
            .map(|(_, kind, _)| kind.clone())
            .collect::<Vec<_>>();
        assert_eq!(
            root_items,
            [
                DisplayKind::Header,
                DisplayKind::Attribute("processing_level".into()),
                DisplayKind::Attribute("title".into()),
            ]
        );
        let status = |name: &str| {
            let (row, kind, _) = items
                .iter()
                .find(|(row, kind, _)| {
                    row.path == "/" && *kind == DisplayKind::Attribute(name.into())
                })
                .unwrap();
            detail_status(row, kind)
        };
        assert_eq!(status("processing_level"), Status::Different);
        assert_eq!(status("title"), Status::Same);

        let equal_rows = compare(&a_path, &a, &a_path, &a, true);
        let equal_root = equal_rows.iter().find(|row| row.path == "/").unwrap();
        assert_eq!(equal_root.status, Status::Same);
        assert_eq!(path_icon_status(equal_root), Status::Same);
        assert!(path_level_action_available(
            rows.iter()
                .find(|row| row.path == "/measurements/changed_shape")
                .unwrap()
        ));
    }

    #[test]
    fn root_attributes_remain_visible_when_groups_are_hidden() {
        let ([a_path, b_path], [a, b]) = demo_files();
        let rows = compare(&a_path, &a, &b_path, &b, false);
        assert!(rows.iter().any(|row| row.path == "/"));
        assert!(!rows.iter().any(|row| row.path == "/measurements"));
        assert!(!rows.iter().any(|row| row.path == "/coordinates"));
        assert!(rows.iter().any(|row| row.path == "/coordinates/latitude"));
    }

    #[test]
    fn hides_root_when_groups_are_hidden_and_root_has_no_attributes() {
        let suffix = format!(
            "{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let paths = [
            std::env::temp_dir().join(format!("h5jive_root_empty_a_{suffix}.hdf5")),
            std::env::temp_dir().join(format!("h5jive_root_empty_b_{suffix}.hdf5")),
        ];
        for path in &paths {
            let file = hdf5_metno::File::create(path).unwrap();
            file.new_dataset_builder()
                .with_data(&[1_i32])
                .create("value")
                .unwrap();
        }
        let a = File::open(&paths[0]).unwrap();
        let b = File::open(&paths[1]).unwrap();
        let rows = compare(&paths[0], &a, &paths[1], &b, false);
        assert!(rows.iter().all(|row| row.path != "/"));
        assert!(rows.iter().any(|row| row.path == "/value"));
        drop((a, b));
        for path in paths {
            std::fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn copies_an_individual_root_attribute() {
        let (examples, _) = demo_files();
        let suffix = format!(
            "{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let paths = [
            std::env::temp_dir().join(format!("h5jive_root_copy_a_{suffix}.hdf5")),
            std::env::temp_dir().join(format!("h5jive_root_copy_b_{suffix}.hdf5")),
        ];
        for index in 0..2 {
            std::fs::copy(&examples[index], &paths[index]).unwrap();
        }
        let root_snapshot = |path: &Path| {
            inspect_metadata_batch(path, &["/".to_owned()])
                .into_iter()
                .next()
                .unwrap()
                .1
                .unwrap()
        };
        let source = root_snapshot(&paths[0]);
        let destination = root_snapshot(&paths[1]);
        let source_attribute = source
            .attributes
            .iter()
            .find(|attribute| attribute.name == "processing_level")
            .unwrap();
        let destination_attribute = destination
            .attributes
            .iter()
            .find(|attribute| attribute.name == "processing_level")
            .unwrap();
        copy_metadata_attribute(
            &paths[0],
            &paths[1],
            "/",
            "processing_level",
            source_attribute,
            Some(destination_attribute),
        )
        .unwrap();
        let updated = root_snapshot(&paths[1]);
        assert_eq!(
            updated
                .attributes
                .iter()
                .find(|attribute| attribute.name == "processing_level")
                .unwrap()
                .value,
            "baseline"
        );
        assert_eq!(
            updated
                .attributes
                .iter()
                .find(|attribute| attribute.name == "title")
                .unwrap()
                .value,
            "H5Jive path comparison demo"
        );
        for path in paths {
            std::fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn dataset_values_are_checked_on_demand_from_the_path_tick() {
        let ([a_path, b_path], [a, b]) = demo_files();
        let mut rows = compare(&a_path, &a, &b_path, &b, true);
        let value_row = rows
            .iter()
            .find(|row| row.path == "/measurements/value_only")
            .unwrap();
        assert_eq!(value_row.status, Status::Same);
        assert_eq!(value_row.content, ContentState::NotCompared);
        assert_eq!(path_icon_status(value_row), Status::Same);

        let mut expanded = BTreeSet::new();
        expanded.insert("/measurements/value_only".into());
        expanded.insert("/measurements/shared".into());
        let items = display_items(&rows, None, &expanded);
        for path in ["/measurements/value_only", "/measurements/shared"] {
            assert_eq!(
                items
                    .iter()
                    .filter(|(row, kind, _)| row.path == path && *kind == DisplayKind::Dataset)
                    .count(),
                1
            );
        }
        assert_eq!(
            dataset_field_status(value_row, DatasetField::Values),
            Status::NotCompared
        );
        assert_eq!(
            dataset_field_icon_status(value_row, DatasetField::Values),
            Status::Same
        );
        assert_eq!(
            detail_status(value_row, &DisplayKind::Dataset),
            Status::NotCompared
        );

        let result = compare_dataset_contents(
            &a_path,
            "/measurements/value_only",
            &b_path,
            "/measurements/value_only",
            &|| false,
        )
        .unwrap();
        assert!(!result.same);
        let value_row = rows
            .iter_mut()
            .find(|row| row.path == "/measurements/value_only")
            .unwrap();
        value_row.content = ContentState::from_result(result);
        assert_eq!(
            dataset_field_icon_status(value_row, DatasetField::Values),
            Status::Different
        );
        assert_eq!(
            detail_status(value_row, &DisplayKind::Dataset),
            Status::Different
        );
        assert_eq!(path_icon_status(value_row), Status::Different);
        assert_eq!(
            path_dataset_note(value_row),
            "\nDataset values were compared and differ."
        );
    }

    #[test]
    fn path_icon_tracks_on_demand_value_verification() {
        let ([a_path, b_path], [a, b]) = demo_files();
        let mut rows = compare(&a_path, &a, &b_path, &b, true);
        let row = rows
            .iter_mut()
            .find(|row| row.path == "/measurements/value_only")
            .unwrap();

        assert_eq!(row.status, Status::Same);
        assert!(path_values_clickable(row));
        assert_eq!(path_icon_status(row), Status::Same);
        assert_eq!(
            path_dataset_note(row),
            "\nDataset values are not compared. Click the grey tick to compare them."
        );

        row.content = ContentState::Comparing;
        assert_eq!(path_icon_status(row), Status::Comparing);

        row.content = ContentState::Same {
            elements: 3,
            digest: Some("0123456789abcdef0123456789abcdef".into()),
        };
        assert_eq!(path_icon_status(row), Status::Same);
        assert_eq!(
            path_dataset_note(row),
            "\nDataset values were compared and are identical."
        );
        assert_eq!(dataset_values_text(row).as_deref(), Some("#0123456789ab"));

        row.content = ContentState::Different { elements: 3 };
        assert_eq!(path_icon_status(row), Status::Different);
        assert_eq!(
            path_dataset_note(row),
            "\nDataset values were compared and differ."
        );

        row.status = Status::Different;
        assert!(!path_values_clickable(row));
        assert_eq!(path_icon_status(row), Status::Different);
    }

    #[test]
    fn matching_groups_stay_green_and_have_no_value_comparison() {
        let ([a_path, b_path], [a, b]) = demo_files();
        let rows = compare(&a_path, &a, &b_path, &b, true);
        let row = rows
            .iter()
            .find(|row| {
                row.status == Status::Same
                    && row
                        .a
                        .as_ref()
                        .is_some_and(|summary| matches!(summary.kind, PathKind::Group))
            })
            .expect("demo contains a matching group");

        assert!(!path_values_clickable(row));
        assert_eq!(path_icon_status(row), Status::Same);
        assert_eq!(path_dataset_note(row), "");
    }

    #[test]
    fn copies_missing_objects_both_ways_without_replacing_existing_paths() {
        let (examples, _) = demo_files();
        let suffix = format!(
            "{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let paths = [
            std::env::temp_dir().join(format!("h5jive_sync_a_{suffix}.hdf5")),
            std::env::temp_dir().join(format!("h5jive_sync_b_{suffix}.hdf5")),
        ];
        for index in 0..2 {
            std::fs::copy(&examples[index], &paths[index]).unwrap();
        }
        // Build the plan from the same loaded file trees used by the UI.
        let a = File::open(&paths[0]).unwrap();
        let b = File::open(&paths[1]).unwrap();
        let a_to_b = copy_plan(&a, &b);
        let b_to_a = copy_plan(&b, &a);
        assert!(a_to_b
            .iter()
            .any(|item| item.path == "/measurements/only_a"));
        assert!(b_to_a
            .iter()
            .any(|item| item.path == "/measurements/only_b"));
        // The app releases its read handles before opening a destination for writing.
        drop((a, b));
        assert_eq!(
            copy_missing_objects(&paths[0], &paths[1], &a_to_b).error,
            None
        );
        assert_eq!(
            copy_missing_objects(&paths[1], &paths[0], &b_to_a).error,
            None
        );
        let left = hdf5_metno::File::open(&paths[0]).unwrap();
        let right = hdf5_metno::File::open(&paths[1]).unwrap();
        assert!(left.dataset("/measurements/only_b").is_ok());
        assert!(right.dataset("/measurements/only_a").is_ok());
        assert!(left.dataset("/extra_b/signal").is_ok());
        assert!(right.dataset("/extra_a/signal").is_ok());
        assert!(right
            .dataset("/extra_a/signal")
            .unwrap()
            .attr("units")
            .is_ok());
        assert_ne!(
            left.dataset("/measurements/changed_shape").unwrap().shape(),
            right
                .dataset("/measurements/changed_shape")
                .unwrap()
                .shape()
        );
        drop((left, right));
        assert_eq!(
            copy_missing_objects(&paths[0], &paths[1], &a_to_b).copied,
            0
        );
        for path in paths {
            std::fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn copied_dataset_references_still_resolve() {
        let suffix = format!(
            "{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let source_path = std::env::temp_dir().join(format!("h5jive_ref_source_{suffix}.h5"));
        let target_path = std::env::temp_dir().join(format!("h5jive_ref_target_{suffix}.h5"));
        let source = hdf5_metno::File::create(&source_path).unwrap();
        source
            .new_dataset_builder()
            .with_data(&[42_i32])
            .create("target")
            .unwrap();
        let reference: TestReference = source.group("/").unwrap().reference("target").unwrap();
        source
            .new_dataset_builder()
            .with_data(&[reference])
            .create("refs")
            .unwrap();
        drop(source);
        drop(hdf5_metno::File::create(&target_path).unwrap());
        let plan = [CopyItem {
            path: "/refs".into(),
            kind: Hdf5ObjectKind::Dataset,
        }];
        assert_eq!(
            copy_missing_objects(&source_path, &target_path, &plan).error,
            None
        );
        let target = hdf5_metno::File::open(&target_path).unwrap();
        let references = target
            .dataset("refs")
            .unwrap()
            .read_1d::<TestReference>()
            .unwrap();
        assert!(matches!(
            target
                .group("/")
                .unwrap()
                .dereference(&references[0])
                .unwrap(),
            hdf5_metno::ReferencedObject::Dataset(_)
        ));
        drop(references);
        drop(target);
        std::fs::remove_file(source_path).unwrap();
        std::fs::remove_file(target_path).unwrap();
    }

    #[test]
    fn resolves_different_datasets_and_groups_in_both_directions() {
        let (examples, _) = demo_files();
        let suffix = format!(
            "{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let paths = [
            std::env::temp_dir().join(format!("h5jive_resolve_a_{suffix}.hdf5")),
            std::env::temp_dir().join(format!("h5jive_resolve_b_{suffix}.hdf5")),
        ];
        for index in 0..2 {
            std::fs::copy(&examples[index], &paths[index]).unwrap();
        }
        let shape_path = "/measurements/changed_shape";
        let shape = File::open(&paths[0])
            .unwrap()
            .dataset_info(shape_path)
            .unwrap()
            .shape;
        let item = CopyItem {
            path: shape_path.into(),
            kind: Hdf5ObjectKind::Dataset,
        };
        assert_eq!(replace_hdf5_object(&paths[0], &paths[1], &item).error, None);
        let b = hdf5_metno::File::open(&paths[1]).unwrap();
        assert_eq!(b.dataset(shape_path).unwrap().shape(), shape);
        assert!(b
            .group("/measurements")
            .unwrap()
            .member_names()
            .unwrap()
            .iter()
            .all(|name| !name.starts_with(".__h5jive_")));
        drop(b);

        let group = CopyItem {
            path: "/measurements".into(),
            kind: Hdf5ObjectKind::Group,
        };
        assert_eq!(
            replace_hdf5_object(&paths[0], &paths[1], &group).error,
            None
        );
        let b = hdf5_metno::File::open(&paths[1]).unwrap();
        assert!(b.dataset("/measurements/only_a").is_ok());
        assert!(b.dataset("/measurements/only_b").is_err());
        drop(b);
        let many_attributes = "/measurements/many_attributes".to_owned();
        let expected = inspect_metadata_batch(&paths[0], std::slice::from_ref(&many_attributes))
            .into_iter()
            .next()
            .unwrap()
            .1
            .unwrap()
            .attributes
            .into_iter()
            .map(|attribute| (attribute.name.clone(), attribute))
            .collect::<BTreeMap<_, _>>();
        let copied = inspect_metadata_batch(&paths[1], std::slice::from_ref(&many_attributes))
            .into_iter()
            .next()
            .unwrap()
            .1
            .unwrap()
            .attributes
            .into_iter()
            .map(|attribute| (attribute.name.clone(), attribute))
            .collect::<BTreeMap<_, _>>();
        assert_eq!(copied, expected);

        let changed_kind = CopyItem {
            path: "/structure_variant".into(),
            kind: Hdf5ObjectKind::Dataset,
        };
        assert_eq!(
            replace_hdf5_object(&paths[1], &paths[0], &changed_kind).error,
            None
        );
        let a = hdf5_metno::File::open(&paths[0]).unwrap();
        assert!(a.dataset("/structure_variant").is_ok());
        assert!(a.group("/structure_variant").is_err());
        drop(a);
        for path in paths {
            std::fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn filters_paths_and_expands_both_columns_together() {
        let ([a_path, b_path], [a, b]) = demo_files();
        let rows = compare(&a_path, &a, &b_path, &b, true);
        let mut expanded = BTreeSet::new();
        let different_count = rows
            .iter()
            .filter(|row| row.status == Status::Different)
            .count();
        assert_eq!(
            display_items(&rows, Some(Status::Different), &expanded).len(),
            different_count
        );
        expanded.insert("/measurements/changed_shape".into());
        let items = display_items(&rows, Some(Status::Different), &expanded);
        let kinds: Vec<_> = items
            .iter()
            .filter(|(row, _, _)| row.path == "/measurements/changed_shape")
            .map(|(_, kind, _)| kind.clone())
            .collect();
        assert_eq!(
            kinds,
            [
                DisplayKind::Header,
                DisplayKind::Dataset,
                DisplayKind::Attribute("units".into())
            ]
        );
        assert!(items
            .iter()
            .all(|(row, _, _)| row.status == Status::Different));
        assert_eq!(
            display_items(&rows, Some(Status::OnlyA), &expanded).len(),
            rows.iter()
                .filter(|row| row.status == Status::OnlyA)
                .count()
        );
    }

    #[test]
    fn aligns_attributes_and_reports_individual_statuses() {
        let ([a_path, b_path], [a, b]) = demo_files();
        let rows = compare(&a_path, &a, &b_path, &b, true);
        let row = |path: &str| rows.iter().find(|row| row.path == path).unwrap();
        let mut expanded = BTreeSet::new();
        expanded.insert("/measurements/changed_attribute".into());
        expanded.insert("/measurements/missing_attribute".into());
        expanded.insert("/measurements/many_attributes".into());
        expanded.insert("/measurements/shared".into());
        let items = display_items(&rows, Some(Status::Different), &expanded);
        let detail = |path: &str, kind: &DisplayKind| {
            items
                .iter()
                .find(|(row, item_kind, _)| row.path == path && item_kind == kind)
                .map(|(row, kind, _)| detail_status(row, kind))
        };
        assert_eq!(
            detail(
                "/measurements/changed_attribute",
                &DisplayKind::Attribute("units".into())
            ),
            Some(Status::Different)
        );
        assert_eq!(
            dataset_field_status(row("/measurements/changed_attribute"), DatasetField::Shape),
            Status::Same
        );
        assert_eq!(
            dataset_field_status(
                row("/measurements/changed_attribute"),
                DatasetField::Datatype
            ),
            Status::Same
        );
        assert_eq!(
            detail(
                "/measurements/missing_attribute",
                &DisplayKind::Attribute("calibration".into())
            ),
            Some(Status::OnlyA)
        );
        assert_eq!(
            detail(
                "/measurements/missing_attribute",
                &DisplayKind::Attribute("calibration_b".into())
            ),
            Some(Status::OnlyB)
        );
        assert_eq!(
            detail(
                "/measurements/shared",
                &DisplayKind::Attribute("empty_note".into())
            ),
            Some(Status::Same)
        );
        assert_eq!(
            detail(
                "/measurements/shared",
                &DisplayKind::Attribute("source".into())
            ),
            Some(Status::Different)
        );
        assert_eq!(
            detail(
                "/measurements/many_attributes",
                &DisplayKind::Attribute("field_00".into())
            ),
            Some(Status::Same)
        );
        assert_eq!(
            detail(
                "/measurements/many_attributes",
                &DisplayKind::Attribute("field_05".into())
            ),
            Some(Status::Different)
        );
        assert_eq!(
            detail("/measurements/changed_shape", &DisplayKind::Dataset),
            None
        );
        assert_eq!(row("/measurements/changed_shape").differences, ["shape"]);
        assert_eq!(
            row("/measurements/changed_datatype").differences,
            ["datatype"]
        );
        assert_eq!(
            detail_text(
                row("/measurements/changed_attribute").a.as_ref(),
                &DisplayKind::Attribute("units".into())
            ),
            "units: K"
        );
        assert_eq!(
            detail_text(
                row("/measurements/missing_attribute").b.as_ref(),
                &DisplayKind::Attribute("calibration".into())
            ),
            "Not present"
        );
    }

    #[test]
    fn path_attribute_equality_uses_value_type_and_shape_only() {
        let ([a_path, b_path], [a, b]) = demo_files();
        let rows = compare(&a_path, &a, &b_path, &b, true);
        let row = rows
            .iter()
            .find(|row| row.path == "/measurements/shared")
            .unwrap();
        let left = row.a.as_ref().unwrap().attributes.clone();
        let mut right = left.clone();
        let name = left.keys().next().unwrap().clone();
        let right_attribute = right.get_mut(&name).unwrap();
        right_attribute.editable = !left[&name].editable;
        right_attribute.read_only_reason = Some("presentation-only difference".into());
        assert!(attributes_equal(&left, &right));
        right.get_mut(&name).unwrap().value.push('x');
        assert!(!attributes_equal(&left, &right));
    }

    #[test]
    fn side_by_side_table_renders_with_one_scroll_area() {
        let (paths, mut files) = demo_files();
        let settings = Settings::load().unwrap();
        let browser = DatasetBrowser::new(&[]);
        let mut picker_request = None;
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([900.0, 600.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let mut lab = PluginLab::default();
        lab.comparison.rows = Some(compare(&paths[0], &files[0], &paths[1], &files[1], true));
        lab.comparison
            .expanded
            .insert("/measurements/changed_shape".into());
        let ui = context.frame();
        ui.window("Comparison")
            .size([850.0, 550.0], Condition::Always)
            .build(|| {
                assert!(draw(
                    &mut lab,
                    ui,
                    PluginContext {
                        files: &mut files,
                        file_paths: &paths,
                        settings: &settings,
                        selection: None,
                        write_allowed: [true, true],
                        browser: &browser,
                        picker_request: &mut picker_request,
                        notices: &mut NoticeCenter::default(),
                    }
                )
                .is_none());
            });
        context.end_frame();
    }

    #[test]
    fn help_legend_renders_path_and_status_icons() {
        let settings = Settings::load().unwrap();
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([720.0, 700.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let ui = context.frame();
        ui.window("Path comparison help")
            .size([680.0, 650.0], Condition::Always)
            .build(|| draw_help_details(ui, &settings.palette));
        context.end_frame();
    }

    #[test]
    fn long_paths_and_many_attributes_render_at_narrow_width() {
        let (paths, mut files) = demo_files();
        let settings = Settings::load().unwrap();
        let browser = DatasetBrowser::new(&[]);
        let mut picker_request = None;
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([520.0, 420.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let mut lab = PluginLab::default();
        lab.comparison.rows = Some(compare(&paths[0], &files[0], &paths[1], &files[1], true));
        lab.comparison
            .expanded
            .insert("/measurements/many_attributes".into());
        lab.comparison.expanded.insert(
            "/measurements/long_path_without_spaces_that_must_wrap_inside_the_comparison_cell"
                .into(),
        );
        let ui = context.frame();
        ui.window("Narrow comparison")
            .size([430.0, 360.0], Condition::Always)
            .build(|| {
                assert!(draw(
                    &mut lab,
                    ui,
                    PluginContext {
                        files: &mut files,
                        file_paths: &paths,
                        settings: &settings,
                        selection: None,
                        write_allowed: [true, true],
                        browser: &browser,
                        picker_request: &mut picker_request,
                        notices: &mut NoticeCenter::default(),
                    }
                )
                .is_none());
            });
        context.end_frame();
    }
}
