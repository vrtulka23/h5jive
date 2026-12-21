//! GeoTIFF GeoKeys and affine raster georeferencing.
use super::tags::{f64_tag, u16_tag};
use crate::{
    raster::{RasterCrs, RasterGeoreference},
    Ellipsoid, ProjectedCrs, TransverseMercator,
};
use std::io::{Read, Seek};
use tiff::{decoder::Decoder, tags::Tag};

pub(super) fn parse_georeference<R: Read + Seek>(
    decoder: &mut Decoder<R>,
) -> Option<RasterGeoreference> {
    let keys = read_geo_keys(decoder);
    let crs = crs_from_keys(&keys)?;
    let pixel_is_point = keys.short(1025) == Some(2);
    if let Some(matrix) = f64_tag(decoder, Tag::ModelTransformationTag) {
        if matrix.len() >= 16 {
            if let Some(georef) = RasterGeoreference::new_affine(
                matrix[0],
                matrix[1],
                matrix[3],
                matrix[4],
                matrix[5],
                matrix[7],
                pixel_is_point,
                crs.clone(),
            ) {
                return Some(georef);
            }
        }
    }
    let scale = f64_tag(decoder, Tag::ModelPixelScaleTag)?;
    let tiepoint = f64_tag(decoder, Tag::ModelTiepointTag)?;
    if scale.len() < 2 || tiepoint.len() < 6 {
        return None;
    }
    let (scale_x, scale_y) = (scale[0], scale[1]);
    if !scale_x.is_finite() || !scale_y.is_finite() || scale_x <= 0.0 || scale_y <= 0.0 {
        return None;
    }
    let x0 = tiepoint[3] - tiepoint[0] * scale_x;
    let y0 = tiepoint[4] + tiepoint[1] * scale_y;
    RasterGeoreference::new_affine(scale_x, 0.0, x0, 0.0, -scale_y, y0, pixel_is_point, crs)
}

fn read_geo_keys<R: Read + Seek>(decoder: &mut Decoder<R>) -> GeoKeys {
    GeoKeys {
        directory: u16_tag(decoder, Tag::GeoKeyDirectoryTag),
        doubles: f64_tag(decoder, Tag::GeoDoubleParamsTag).unwrap_or_default(),
    }
}

#[derive(Default)]
struct GeoKeys {
    directory: Vec<u16>,
    doubles: Vec<f64>,
}

impl GeoKeys {
    fn entry(&self, key: u16) -> Option<(u16, u16, usize)> {
        if self.directory.len() < 4 {
            return None;
        }
        let count = self.directory[3] as usize;
        if self.directory.len() < 4 + count * 4 {
            return None;
        }
        for index in 0..count {
            let base = 4 + index * 4;
            if self.directory[base] == key {
                return Some((
                    self.directory[base + 1],
                    self.directory[base + 2],
                    self.directory[base + 3] as usize,
                ));
            }
        }
        None
    }

    fn short(&self, key: u16) -> Option<u16> {
        let (location, _count, offset) = self.entry(key)?;
        match location {
            0 => Some(offset as u16),
            34735 => self.directory.get(offset).copied(),
            34736 => self.doubles.get(offset).map(|value| *value as u16),
            _ => None,
        }
    }

    fn double(&self, key: u16) -> Option<f64> {
        let (location, _count, offset) = self.entry(key)?;
        match location {
            0 => Some(offset as f64),
            34736 => self.doubles.get(offset).copied(),
            34735 => self.directory.get(offset).map(|value| f64::from(*value)),
            _ => None,
        }
    }
}

fn crs_from_keys(keys: &GeoKeys) -> Option<RasterCrs> {
    let model_type = keys.short(1024);
    let geographic_type = keys.short(2048);
    let projected_type = keys.short(3072);
    let linear_units_ok = matches!(keys.short(3076), None | Some(9001));
    let angular_units_ok = matches!(keys.short(2054), None | Some(9102));
    if model_type == Some(2) || (model_type.is_none() && projected_type.is_none()) {
        return (matches!(geographic_type, Some(4326 | 4979)) && angular_units_ok)
            .then_some(RasterCrs::Geographic);
    }
    if matches!(model_type, Some(1) | None) || projected_type.is_some() {
        if let Some(epsg) = projected_type {
            if let Some((zone, north)) = crate::crs::epsg_utm(u32::from(epsg)) {
                if linear_units_ok {
                    return ProjectedCrs::wgs84_utm(zone, north).map(RasterCrs::Projected);
                }
            }
        }
        let transverse_mercator = keys.short(3075) == Some(1);
        let wgs84 = matches!(geographic_type, Some(4326 | 4979));
        if transverse_mercator && wgs84 && linear_units_ok && angular_units_ok {
            let central_meridian = keys
                .double(3080)
                .or_else(|| keys.double(3084))
                .or_else(|| keys.double(3088))?;
            let latitude_of_origin = keys
                .double(3081)
                .or_else(|| keys.double(3085))
                .or_else(|| keys.double(3089))
                .unwrap_or(0.0);
            let false_easting = keys
                .double(3082)
                .or_else(|| keys.double(3086))
                .or_else(|| keys.double(3090))
                .unwrap_or(0.0);
            let false_northing = keys
                .double(3083)
                .or_else(|| keys.double(3087))
                .or_else(|| keys.double(3091))
                .unwrap_or(0.0);
            let scale_factor = keys
                .double(3092)
                .or_else(|| keys.double(3093))
                .unwrap_or(1.0);
            return Some(RasterCrs::Projected(ProjectedCrs::transverse_mercator(
                "GeoTIFF Transverse Mercator",
                None,
                Ellipsoid::WGS84,
                TransverseMercator {
                    latitude_of_origin,
                    central_meridian,
                    scale_factor,
                    false_easting,
                    false_northing,
                },
            )));
        }
    }
    None
}
