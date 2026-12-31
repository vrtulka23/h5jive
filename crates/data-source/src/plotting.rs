//! Bounded, jointly masked XY selection and exact histogram preparation.
use crate::{File, ValueEncoding};

pub const PLOT_POINT_CEILING: usize = 1_000_000;
pub const PLOT_BIN_CEILING: usize = 65_536;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlotMapping {
    #[default]
    Line,
    Histogram,
    Scatter,
}
impl PlotMapping {
    pub fn key(self) -> &'static str {
        match self {
            Self::Line => "line",
            Self::Histogram => "histogram",
            Self::Scatter => "scatter",
        }
    }
    pub fn from_key(s: &str) -> Option<Self> {
        Some(match s {
            "line" => Self::Line,
            "histogram" => Self::Histogram,
            "scatter" => Self::Scatter,
            _ => return None,
        })
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlotXMode {
    #[default]
    Index,
    Coordinate,
    Dataset,
}
impl PlotXMode {
    pub fn key(self) -> &'static str {
        match self {
            Self::Index => "index",
            Self::Coordinate => "coordinate",
            Self::Dataset => "dataset",
        }
    }
    pub fn from_key(s: &str) -> Option<Self> {
        Some(match s {
            "index" => Self::Index,
            "coordinate" => Self::Coordinate,
            "dataset" => Self::Dataset,
            _ => return None,
        })
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlotNormalization {
    #[default]
    Count,
    Probability,
    Density,
}
impl PlotNormalization {
    pub fn key(self) -> &'static str {
        match self {
            Self::Count => "count",
            Self::Probability => "probability",
            Self::Density => "density",
        }
    }
    pub fn from_key(s: &str) -> Option<Self> {
        Some(match s {
            "count" => Self::Count,
            "probability" => Self::Probability,
            "density" => Self::Density,
            _ => return None,
        })
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlotSource {
    pub file: usize,
    pub path: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlotSpec {
    pub mapping: PlotMapping,
    pub x_mode: PlotXMode,
    /// False selects one dimension with all remaining axes pinned.
    pub whole_dataset: bool,
    pub axis: usize,
    pub pinned: Vec<usize>,
    /// Explicit index pairing permits equal selected lengths without asserting
    /// coordinate alignment. Coordinate pairing uses the existing strict validator.
    pub coordinate_pairing: bool,
    pub encoding: ValueEncoding,
    pub point_budget: usize,
    pub bins: usize,
    pub histogram_range: Option<[f64; 2]>,
    pub normalization: PlotNormalization,
    pub logarithmic_x: bool,
    pub logarithmic_y: bool,
    pub horizontal: bool,
    pub bar_width: f64,
    pub marker_radius: f32,
    pub line_width: f32,
    /// Applied plotted-axis bounds; empty means automatic fit.
    pub limits: Option<[f64; 4]>,
}
impl Default for PlotSpec {
    fn default() -> Self {
        Self {
            mapping: PlotMapping::Line,
            x_mode: PlotXMode::Index,
            whole_dataset: false,
            axis: 0,
            pinned: Vec::new(),
            coordinate_pairing: false,
            encoding: ValueEncoding::Physical,
            point_budget: 50_000,
            bins: 64,
            histogram_range: None,
            normalization: PlotNormalization::Count,
            logarithmic_x: false,
            logarithmic_y: false,
            horizontal: false,
            bar_width: 0.8,
            marker_radius: 3.0,
            line_width: 1.5,
            limits: None,
        }
    }
}
impl PlotSpec {
    pub fn validate(&self) -> Result<(), String> {
        if !(1..=PLOT_POINT_CEILING).contains(&self.point_budget)
            || !(1..=PLOT_BIN_CEILING).contains(&self.bins)
        {
            return Err("Plot point or bin budget exceeds its supported range".into());
        }
        if !self.bar_width.is_finite()
            || self.bar_width <= 0.0
            || self.bar_width > 1.0
            || !self.marker_radius.is_finite()
            || self.marker_radius <= 0.0
            || self.marker_radius > 32.0
            || !self.line_width.is_finite()
            || self.line_width <= 0.0
            || self.line_width > 16.0
        {
            return Err("Invalid plot width or marker size".into());
        }
        if self
            .histogram_range
            .is_some_and(|[a, b]| !a.is_finite() || !b.is_finite() || a >= b)
        {
            return Err("Histogram range must have finite increasing limits".into());
        }
        if self.mapping == PlotMapping::Histogram
            && (if self.horizontal {
                self.logarithmic_y
            } else {
                self.logarithmic_x
            })
            && self.histogram_range.is_some_and(|r| r[0] <= 0.0)
        {
            return Err("Logarithmic histogram values require positive bin bounds".into());
        }
        if self.limits.is_some_and(|r| {
            r.iter().any(|v| !v.is_finite())
                || r[0] >= r[1]
                || r[2] >= r[3]
                || !(r[1] - r[0]).is_finite()
                || !(r[3] - r[2]).is_finite()
                || (self.logarithmic_x && r[0] <= 0.0)
                || (self.logarithmic_y && r[2] <= 0.0)
        }) {
            return Err(
                "Plot viewport must have finite increasing limits compatible with its scales"
                    .into(),
            );
        }
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct PlotRequest {
    pub y: PlotSource,
    pub x: Option<PlotSource>,
    pub spec: PlotSpec,
}

#[derive(Default)]
pub struct PlotData {
    pub x: Vec<f64>,
    pub y: Vec<f64>,
    pub source_indices: Vec<usize>,
    pub breaks: Vec<bool>,
    pub edges: Vec<f64>,
    pub counts: Vec<u64>,
    pub x_label: String,
    pub y_label: String,
    pub x_path: String,
    pub y_path: String,
    pub x_unit: Option<String>,
    pub y_unit: Option<String>,
    pub selection_start: Vec<usize>,
    pub selection_count: Vec<usize>,
    pub total: usize,
    pub valid: usize,
    pub excluded: usize,
    pub sampled: bool,
}

fn label(
    file: &File,
    path: &str,
    encoding: ValueEncoding,
) -> Result<(String, Option<String>), String> {
    let attrs = file.attributes(path).map_err(|e| e.to_string())?;
    let name = attrs
        .iter()
        .find(|a| a.name == "long_name")
        .map(|a| a.value.clone())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            path.rsplit('/')
                .find(|name| !name.is_empty())
                .unwrap_or(path)
                .to_owned()
        });
    let unit = attrs
        .iter()
        .find(|a| a.name == "units")
        .map(|a| a.value.trim())
        .filter(|s| !s.is_empty() && *s != "1");
    if encoding == ValueEncoding::Stored {
        Ok((format!("{name} (stored)"), None))
    } else {
        Ok((name, unit.map(str::to_owned)))
    }
}

struct Selection {
    start: Vec<usize>,
    count: Vec<usize>,
    total: usize,
}
fn selection(shape: &[usize], s: &PlotSpec) -> Result<Selection, String> {
    if shape.is_empty() || shape.contains(&0) || s.axis >= shape.len() {
        return Err("Choose a nonempty numeric array and a valid plot dimension".into());
    }
    let mut start = if s.pinned.is_empty() {
        vec![0; shape.len()]
    } else {
        s.pinned.clone()
    };
    if start.len() != shape.len() || start.iter().zip(shape).any(|(i, n)| i >= n) {
        return Err("Plot pins do not match the dataset shape".into());
    }
    let count = if s.whole_dataset {
        start.fill(0);
        shape.to_vec()
    } else {
        start[s.axis] = 0;
        let mut c = vec![1; shape.len()];
        c[s.axis] = shape[s.axis];
        c
    };
    let total = count
        .iter()
        .try_fold(1usize, |p, n| p.checked_mul(*n))
        .ok_or("Plot selection size overflow")?;
    Ok(Selection {
        start,
        count,
        total,
    })
}

/// Visits all selected values in bounded chunks. Pair filtering happens after
/// both arrays have been read at the same source positions, before thinning.
fn scan(
    files: &[File],
    r: &PlotRequest,
    selected: &Selection,
    cancelled: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(usize, usize),
    visit: &mut dyn FnMut(usize, Option<(f64, f64)>),
) -> Result<(), String> {
    let s = &r.spec;
    let yfile = files.get(r.y.file).ok_or("Y file is not loaded")?;
    let axis = (0..selected.count.len())
        .rev()
        .find(|&a| selected.count[a] > 1)
        .unwrap_or(s.axis);
    let length = selected.count[axis];
    let rows = selected.total / length;
    let coordinate = if s.x_mode == PlotXMode::Coordinate && s.mapping != PlotMapping::Histogram {
        yfile
            .coordinate_axes(&r.y.path)
            .map_err(|e| e.to_string())?
            .get(s.axis)
            .and_then(|a| a.variable.clone())
            .ok_or("The selected dimension has no supported numeric coordinate variable")?
            .into()
    } else {
        None::<String>
    };
    let xsource = if let Some(path) = coordinate {
        Some(PlotSource {
            file: r.y.file,
            path,
        })
    } else if s.mapping != PlotMapping::Histogram && s.x_mode == PlotXMode::Dataset {
        Some(r.x.clone().ok_or("Select an X dataset")?)
    } else {
        None
    };
    let xinfo = xsource
        .as_ref()
        .map(|x| {
            files
                .get(x.file)
                .ok_or("X file is not loaded")?
                .dataset_info(&x.path)
                .map_err(|e| e.to_string())
        })
        .transpose()?;
    let yshape = yfile
        .dataset_info(&r.y.path)
        .map_err(|e| e.to_string())?
        .shape;
    if let (Some(x), Some(info)) = (&xsource, &xinfo) {
        if !info.numeric {
            return Err("X must be numeric".into());
        }
        if s.x_mode == PlotXMode::Coordinate {
            if info.shape != [yshape[s.axis]] {
                return Err(
                    "Coordinate X must be a one-dimensional coordinate for the selected axis"
                        .into(),
                );
            }
        } else {
            let same_shape = info.shape == yshape;
            if !same_shape && info.shape != [selected.total] {
                return Err("X must have the Y shape or be a vector matching the selected observation count".into());
            }
            if s.coordinate_pairing {
                crate::comparison::validate_physical_alignment(
                    yfile,
                    &r.y.path,
                    &files[x.file],
                    &x.path,
                    cancelled,
                )?;
            }
        }
    }
    let mut ordinal = 0;
    for row in 0..rows {
        let mut start = selected.start.clone();
        let mut remainder = row;
        for a in (0..start.len()).rev().filter(|&a| a != axis) {
            start[a] += remainder % selected.count[a];
            remainder /= selected.count[a];
        }
        for offset in (0..length).step_by(1024) {
            if cancelled() {
                return Err("Plot preparation cancelled".into());
            }
            let n = (length - offset).min(1024);
            start[axis] = selected.start[axis] + offset;
            let mut count = vec![1; start.len()];
            count[axis] = n;
            let y = yfile
                .masked_region_with_encoding(&r.y.path, &start, &count, s.encoding)
                .map_err(|e| e.to_string())?;
            let x = if let (Some(source), Some(info)) = (&xsource, &xinfo) {
                let (xs, xc) = if s.x_mode == PlotXMode::Coordinate {
                    (
                        vec![start[s.axis]],
                        vec![if s.axis == axis { n } else { 1 }],
                    )
                } else if info.shape == yshape {
                    (start.clone(), count.clone())
                } else {
                    (vec![ordinal], vec![n])
                };
                Some(
                    files[source.file]
                        .masked_region_with_encoding(
                            &source.path,
                            &xs,
                            &xc,
                            if s.x_mode == PlotXMode::Coordinate {
                                ValueEncoding::Physical
                            } else {
                                s.encoding
                            },
                        )
                        .map_err(|e| e.to_string())?,
                )
            } else {
                None
            };
            for i in 0..n {
                let xv = x.as_ref().map_or_else(
                    || {
                        if s.whole_dataset {
                            ordinal as f64
                        } else {
                            (offset + i) as f64
                        }
                    },
                    |v| v.data[if v.data.len() == 1 { 0 } else { i }],
                );
                let yv = y.data[i];
                let missing = y.is_missing(i)
                    || !yv.is_finite()
                    || x.as_ref()
                        .is_some_and(|v| v.is_missing(if v.data.len() == 1 { 0 } else { i }))
                    || !xv.is_finite();
                let on_scale = if s.mapping == PlotMapping::Histogram {
                    !(if s.horizontal {
                        s.logarithmic_y
                    } else {
                        s.logarithmic_x
                    }) || yv > 0.0
                } else {
                    (!s.logarithmic_x || xv > 0.0) && (!s.logarithmic_y || yv > 0.0)
                };
                visit(ordinal, (!missing && on_scale).then_some((xv, yv)));
                ordinal += 1;
            }
            progress(ordinal, selected.total);
        }
    }
    Ok(())
}

pub fn prepare_plot(
    files: &[File],
    request: &PlotRequest,
    cancelled: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<PlotData, String> {
    let s = &request.spec;
    s.validate()?;
    let file = files.get(request.y.file).ok_or("Y file is not loaded")?;
    let info = file
        .dataset_info(&request.y.path)
        .map_err(|e| e.to_string())?;
    if !info.numeric {
        return Err("Y must be numeric".into());
    }
    let selected = selection(&info.shape, s)?;
    let (y_label, y_unit) = label(file, &request.y.path, s.encoding)?;
    let mut result = PlotData {
        x: Vec::new(),
        y: Vec::new(),
        source_indices: Vec::new(),
        breaks: Vec::new(),
        edges: Vec::new(),
        counts: Vec::new(),
        x_label: "Observation index".into(),
        x_path: String::new(),
        y_path: request.y.path.clone(),
        y_label,
        y_unit,
        x_unit: None,
        selection_start: selected.start.clone(),
        selection_count: selected.count.clone(),
        total: selected.total,
        valid: 0,
        excluded: 0,
        sampled: false,
    };
    if s.mapping != PlotMapping::Histogram {
        if s.x_mode == PlotXMode::Dataset {
            let x = request.x.as_ref().ok_or("Select an X dataset")?;
            result.x_path = x.path.clone();
            (result.x_label, result.x_unit) = label(
                files.get(x.file).ok_or("X file is not loaded")?,
                &x.path,
                s.encoding,
            )?;
        }
        if s.x_mode == PlotXMode::Coordinate {
            let axes = file
                .coordinate_axes(&request.y.path)
                .map_err(|e| e.to_string())?;
            let path = axes
                .get(s.axis)
                .and_then(|a| a.variable.as_deref())
                .ok_or("No coordinate variable for this axis")?;
            result.x_path = path.to_owned();
            (result.x_label, result.x_unit) = label(file, path, ValueEncoding::Physical)?;
        }
        // Count jointly valid pairs first, so missing values cannot consume the
        // display budget. The second bounded scan retains evenly spaced valid
        // observations in source order, including both endpoints when possible.
        scan(
            files,
            request,
            &selected,
            cancelled,
            progress,
            &mut |_, pair| {
                if pair.is_some() {
                    result.valid += 1;
                } else {
                    result.excluded += 1;
                }
            },
        )?;
        let budget = result.valid.min(s.point_budget);
        result.sampled = result.valid > budget;
        let mut sample = 0usize;
        let mut valid_index = 0usize;
        let mut gap = true;
        scan(
            files,
            request,
            &selected,
            cancelled,
            progress,
            &mut |i, pair| {
                let Some((x, y)) = pair else {
                    gap = true;
                    return;
                };
                let target = if budget <= 1 {
                    0
                } else {
                    ((sample as u128 * (result.valid - 1) as u128) / (budget - 1) as u128) as usize
                };
                if sample < budget && valid_index == target {
                    sample += 1;
                    result.x.push(x);
                    result.y.push(y);
                    result.source_indices.push(i);
                    result.breaks.push(gap);
                    gap = false;
                }
                valid_index += 1;
            },
        )?;
        return Ok(result);
    }
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    scan(
        files,
        request,
        &selected,
        cancelled,
        progress,
        &mut |_, v| {
            if let Some((_, v)) = v {
                lo = lo.min(v);
                hi = hi.max(v);
            }
        },
    )?;
    if let Some(range) = s.histogram_range {
        [lo, hi] = range;
    }
    if !lo.is_finite() || !hi.is_finite() {
        result.excluded = result.total;
        return Ok(result);
    }
    if lo == hi {
        let log_values = if s.horizontal {
            s.logarithmic_y
        } else {
            s.logarithmic_x
        };
        let pad = if log_values {
            lo * 0.01
        } else {
            (lo.abs() * 0.01).max(0.5)
        };
        lo -= pad;
        hi += pad;
    }
    if !lo.is_finite() || !hi.is_finite() || lo >= hi {
        return Err("Histogram range is not representable; select finite fixed bounds".into());
    }
    result.edges = (0..=s.bins)
        .map(|i| {
            let t = i as f64 / s.bins as f64;
            lo * (1.0 - t) + hi * t
        })
        .collect();
    if result
        .edges
        .windows(2)
        .any(|e| e[0] >= e[1] || !(e[1] - e[0]).is_finite())
    {
        return Err("The requested bins are narrower than the available numeric precision".into());
    }
    result.counts = vec![0; s.bins];
    scan(
        files,
        request,
        &selected,
        cancelled,
        progress,
        &mut |_, v| {
            if let Some((_, v)) = v.filter(|(_, v)| *v >= lo && *v <= hi) {
                let bin = result
                    .edges
                    .partition_point(|edge| *edge <= v)
                    .saturating_sub(1)
                    .min(s.bins - 1);
                result.counts[bin] += 1;
                result.valid += 1;
            } else {
                result.excluded += 1;
            }
        },
    )?;
    result.x = result
        .edges
        .windows(2)
        .map(|e| e[0] * 0.5 + e[1] * 0.5)
        .collect();
    result.y = result
        .counts
        .iter()
        .enumerate()
        .map(|(i, &n)| match s.normalization {
            PlotNormalization::Count => n as f64,
            PlotNormalization::Probability => n as f64 / result.valid.max(1) as f64,
            PlotNormalization::Density => {
                n as f64 / result.valid.max(1) as f64 / (result.edges[i + 1] - result.edges[i])
            }
        })
        .collect();
    if result.y.iter().any(|v| !v.is_finite()) {
        return Err("Histogram normalization is not representable for these bounds".into());
    }
    result.x_path = std::mem::take(&mut result.y_path);
    result.x_label = result.y_label;
    result.x_unit = result.y_unit.take();
    result.y_label = match s.normalization {
        PlotNormalization::Count => "Count",
        PlotNormalization::Probability => "Probability",
        PlotNormalization::Density => "Probability density (per source unit)",
    }
    .into();
    if s.normalization == PlotNormalization::Density {
        result.y_unit = result.x_unit.as_ref().map(|u| format!("1 / ({u})"));
    }
    result.source_indices = (0..s.bins).collect();
    result.breaks = vec![true; s.bins];
    Ok(result)
}
