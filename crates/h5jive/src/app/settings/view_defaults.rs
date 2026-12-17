use super::super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) struct ResolutionDefaults {
    pub(in crate::app) mode: ResolutionMode,
    pub(in crate::app) fixed_percent: usize,
}

pub(in crate::app) struct ViewDefaults {
    pub(in crate::app) heatmap_log_scale: bool,
    pub(in crate::app) heatmap_resolution: ResolutionDefaults,
    pub(in crate::app) profile_log_scale: bool,
    pub(in crate::app) profile_resolution: ResolutionDefaults,
    pub(in crate::app) volume_opacity: f32,
    pub(in crate::app) volume_log_scale: bool,
    pub(in crate::app) volume_resolution: ResolutionDefaults,
    pub(in crate::app) map_resolution: ResolutionDefaults,
    pub(in crate::app) map_log_scale: bool,
    pub(in crate::app) map_opacity: f32,
    pub(in crate::app) globe_log_scale: bool,
    pub(in crate::app) globe_opacity: f32,
}
