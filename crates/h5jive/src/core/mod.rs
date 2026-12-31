//! Dataset selection, loading, and value logic independent of the GUI.
use h5jive_data::{
    AttributeValue, CoordinateAxis, File, Geolocation, OpenOptions, ProjectedGeolocation, Region,
    ScanDirectionClass,
};

#[cfg(test)]
mod cf_conformance;
mod data_toolkit;
mod dataset_catalog;
mod dataset_index;
mod dipl_data_pattern;
mod geographic_projection;
mod geospatial;
mod heatmap;
mod map_plane_cache;
mod model;
// Retained as the tested backend for a future overpass plugin.
#[cfg(test)]
#[path = "../../../../conformance/independent/workflows/spectrum_fixture.rs"]
mod independent_spectrum_reference;
#[allow(dead_code)]
mod overpass;
mod pinned_default;
mod profile_view;
mod resolution;
mod rgb;
mod satellite;
mod spectrum;
mod subsetting;
mod value_comparison;
mod value_visibility;
mod volume;

pub(crate) use data_toolkit::*;
pub(crate) use dataset_catalog::*;
pub(crate) use dataset_index::*;
pub(crate) use dipl_data_pattern::*;
pub(crate) use geographic_projection::*;
pub(crate) use geospatial::*;
pub(crate) use h5jive_data::{
    prepare_plot, PlotData, PlotMapping, PlotNormalization, PlotRequest, PlotSource, PlotSpec,
    PlotXMode, PLOT_BIN_CEILING, PLOT_POINT_CEILING,
};
pub(crate) use heatmap::*;
pub(crate) use map_plane_cache::*;
pub(crate) use model::*;
pub(crate) use overpass::*;
pub(crate) use pinned_default::*;
pub(crate) use profile_view::*;
pub(crate) use resolution::*;
pub(crate) use rgb::*;
pub(crate) use satellite::*;
pub(crate) use spectrum::*;
pub(crate) use subsetting::*;
pub(crate) use value_comparison::*;
pub(crate) use value_visibility::*;
pub(crate) use volume::*;
