//! Common path-addressable metadata datasets for native raster adapters.
use super::{
    coordinate_attributes, coordinate_bounds_attributes, coordinate_bounds_dataset_info,
    coordinate_dataset_info, fwhm_attributes, projected_axis_attributes, read_vector_region,
    vector_dataset_info, wavelength_attributes, CoordinateRole, ProjectedAxisRole,
    ProjectedAxisValues,
};
use crate::{AttributeValue, DataError, DatasetInfo, Region, REGION_VALUE_LIMIT};

pub(crate) struct RasterCatalog<'a> {
    pub(crate) root: &'a str,
    pub(crate) shape: [usize; 3],
    pub(crate) geographic: bool,
    pub(crate) projected: Option<&'a ProjectedAxisValues>,
    pub(crate) wavelengths: &'a [f64],
    pub(crate) fwhm: &'a [f64],
    pub(crate) wavelength_units: Option<&'a str>,
}

#[derive(Clone, Copy)]
enum VectorRole {
    Wavelength,
    Fwhm,
    Easting,
    Northing,
}

enum DatasetKind<'a> {
    Coordinate { role: CoordinateRole, bounds: bool },
    Vector { values: &'a [f64], role: VectorRole },
}

pub(crate) struct RasterDataset<'a> {
    root: &'a str,
    lines: usize,
    samples: usize,
    wavelength_units: Option<&'a str>,
    kind: DatasetKind<'a>,
}

impl<'a> RasterCatalog<'a> {
    pub(crate) fn path(&self, name: &str) -> String {
        format!("{}/derived/{name}", self.root)
    }

    /// Read a matching latitude/longitude coordinate pair in one traversal.
    ///
    /// Returns `None` when the paths are not the virtual geographic latitude
    /// and longitude pair of this catalog so callers can fall back to
    /// independent region reads.
    pub(crate) fn read_geographic_pair_region(
        &self,
        latitude_path: &str,
        longitude_path: &str,
        start: &[usize],
        count: &[usize],
        mut coordinate: impl FnMut(usize, usize, Option<usize>) -> Option<(f64, f64)>,
    ) -> Option<Result<(Region, Region), DataError>> {
        let latitude = self.dataset(latitude_path)?;
        let longitude = self.dataset(longitude_path)?;
        let bounds = match (latitude.kind, longitude.kind) {
            (
                DatasetKind::Coordinate {
                    role: CoordinateRole::Latitude,
                    bounds: latitude_bounds,
                },
                DatasetKind::Coordinate {
                    role: CoordinateRole::Longitude,
                    bounds: longitude_bounds,
                },
            ) if latitude_bounds == longitude_bounds => latitude_bounds,
            _ => return None,
        };
        if latitude.lines != longitude.lines || latitude.samples != longitude.samples {
            return None;
        }
        let shape = if bounds {
            vec![latitude.lines, latitude.samples, 4]
        } else {
            vec![latitude.lines, latitude.samples]
        };
        if start.len() != shape.len()
            || count.len() != shape.len()
            || count.contains(&0)
            || start
                .iter()
                .zip(count)
                .zip(&shape)
                .any(|((&first, &length), &size)| first >= size || length > size - first)
        {
            return Some(Err(DataError(
                "Invalid raster coordinate region bounds".into(),
            )));
        }
        let Some(total) = count
            .iter()
            .try_fold(1_usize, |n, &length| n.checked_mul(length))
            .filter(|&n| n <= REGION_VALUE_LIMIT)
        else {
            return Some(Err(DataError(
                "Raster coordinate region exceeds the compiled region limit".into(),
            )));
        };
        let mut latitude_data = Vec::with_capacity(total);
        let mut longitude_data = Vec::with_capacity(total);
        for line in start[0]..start[0] + count[0] {
            for sample in start[1]..start[1] + count[1] {
                let corners = if bounds {
                    start[2]..start[2] + count[2]
                } else {
                    0..1
                };
                for corner in corners {
                    let Some((latitude, longitude)) =
                        coordinate(line, sample, bounds.then_some(corner))
                    else {
                        return Some(Err(DataError(
                            "Raster coordinate is outside the supported geolocation domain".into(),
                        )));
                    };
                    latitude_data.push(latitude);
                    longitude_data.push(longitude);
                }
            }
        }
        let shape = count.to_vec();
        let region = |data| Region {
            data,
            shape: shape.clone(),
            fill_value: None,
            missing: None,
        };
        Some(Ok((region(latitude_data), region(longitude_data))))
    }

    pub(crate) fn dataset(&self, path: &str) -> Option<RasterDataset<'a>> {
        let name = path.strip_prefix(self.root)?.strip_prefix("/derived/")?;
        let kind = match name {
            "wavelength" if self.shape[0] > 0 && self.wavelengths.len() == self.shape[0] => {
                DatasetKind::Vector {
                    values: self.wavelengths,
                    role: VectorRole::Wavelength,
                }
            }
            "fwhm" if self.shape[0] > 0 && self.fwhm.len() == self.shape[0] => {
                DatasetKind::Vector {
                    values: self.fwhm,
                    role: VectorRole::Fwhm,
                }
            }
            "easting" => DatasetKind::Vector {
                values: &self.projected?.easting,
                role: VectorRole::Easting,
            },
            "northing" => DatasetKind::Vector {
                values: &self.projected?.northing,
                role: VectorRole::Northing,
            },
            "latitude" if self.geographic => DatasetKind::Coordinate {
                role: CoordinateRole::Latitude,
                bounds: false,
            },
            "longitude" if self.geographic => DatasetKind::Coordinate {
                role: CoordinateRole::Longitude,
                bounds: false,
            },
            "latitude_bounds" if self.geographic => DatasetKind::Coordinate {
                role: CoordinateRole::Latitude,
                bounds: true,
            },
            "longitude_bounds" if self.geographic => DatasetKind::Coordinate {
                role: CoordinateRole::Longitude,
                bounds: true,
            },
            _ => return None,
        };
        Some(RasterDataset {
            root: self.root,
            lines: self.shape[1],
            samples: self.shape[2],
            wavelength_units: self.wavelength_units,
            kind,
        })
    }
}

impl RasterDataset<'_> {
    pub(crate) fn dataset_info(&self) -> DatasetInfo {
        match self.kind {
            DatasetKind::Vector { values, .. } => vector_dataset_info(values.len()),
            DatasetKind::Coordinate { bounds: true, .. } => {
                coordinate_bounds_dataset_info(self.lines, self.samples)
            }
            DatasetKind::Coordinate { bounds: false, .. } => {
                coordinate_dataset_info(self.lines, self.samples)
            }
        }
    }

    pub(crate) fn attributes(&self) -> Vec<AttributeValue> {
        match self.kind {
            DatasetKind::Vector {
                role: VectorRole::Wavelength,
                ..
            } => wavelength_attributes(self.wavelength_units),
            DatasetKind::Vector {
                role: VectorRole::Fwhm,
                ..
            } => fwhm_attributes(self.wavelength_units),
            DatasetKind::Vector {
                role: VectorRole::Easting,
                ..
            } => projected_axis_attributes(ProjectedAxisRole::Easting),
            DatasetKind::Vector {
                role: VectorRole::Northing,
                ..
            } => projected_axis_attributes(ProjectedAxisRole::Northing),
            DatasetKind::Coordinate { role, bounds: true } => coordinate_bounds_attributes(role),
            DatasetKind::Coordinate {
                role,
                bounds: false,
            } => {
                let name = match role {
                    CoordinateRole::Latitude => "latitude_bounds",
                    CoordinateRole::Longitude => "longitude_bounds",
                };
                coordinate_attributes(&format!("{}/derived/{name}", self.root), role)
            }
        }
    }

    pub(crate) fn axis_names(&self) -> Vec<String> {
        match self.kind {
            DatasetKind::Vector { role, .. } => vec![match role {
                VectorRole::Wavelength | VectorRole::Fwhm => "band",
                VectorRole::Easting => "sample",
                VectorRole::Northing => "line",
            }
            .into()],
            DatasetKind::Coordinate { bounds: true, .. } => {
                vec!["line".into(), "sample".into(), "corner".into()]
            }
            DatasetKind::Coordinate { bounds: false, .. } => vec!["line".into(), "sample".into()],
        }
    }

    pub(crate) fn axis_coordinates(&self) -> Vec<Option<String>> {
        vec![None; self.axis_names().len()]
    }

    pub(crate) fn read_region(
        &self,
        start: &[usize],
        count: &[usize],
        mut coordinate: impl FnMut(usize, usize, Option<usize>) -> Option<(f64, f64)>,
    ) -> Result<Region, DataError> {
        let (role, bounds) = match self.kind {
            DatasetKind::Vector { values, .. } => return read_vector_region(values, start, count),
            DatasetKind::Coordinate { role, bounds } => (role, bounds),
        };
        let shape = if bounds {
            vec![self.lines, self.samples, 4]
        } else {
            vec![self.lines, self.samples]
        };
        if start.len() != shape.len()
            || count.len() != shape.len()
            || count.contains(&0)
            || start
                .iter()
                .zip(count)
                .zip(&shape)
                .any(|((&first, &length), &size)| first >= size || length > size - first)
        {
            return Err(DataError("Invalid raster coordinate region bounds".into()));
        }
        let total = count
            .iter()
            .try_fold(1_usize, |n, &length| n.checked_mul(length))
            .filter(|&n| n <= REGION_VALUE_LIMIT)
            .ok_or_else(|| {
                DataError("Raster coordinate region exceeds the compiled region limit".into())
            })?;
        let mut data = Vec::with_capacity(total);
        for line in start[0]..start[0] + count[0] {
            for sample in start[1]..start[1] + count[1] {
                let corners = if bounds {
                    start[2]..start[2] + count[2]
                } else {
                    0..1
                };
                for corner in corners {
                    let (latitude, longitude) = coordinate(line, sample, bounds.then_some(corner))
                        .ok_or_else(|| {
                            DataError(
                                "Raster coordinate is outside the supported geolocation domain"
                                    .into(),
                            )
                        })?;
                    data.push(match role {
                        CoordinateRole::Latitude => latitude,
                        CoordinateRole::Longitude => longitude,
                    });
                }
            }
        }
        Ok(Region {
            data,
            shape: count.to_vec(),
            fill_value: None,
            missing: None,
        })
    }

    pub(crate) fn values(
        &self,
        limit: usize,
        coordinate: impl FnMut(usize, usize, Option<usize>) -> Option<(f64, f64)>,
    ) -> Result<Region, DataError> {
        let info = self.dataset_info();
        if info.elements > limit as u128 {
            return Err(DataError(format!(
                "dataset has {} values; limit is {limit}",
                info.elements
            )));
        }
        self.read_region(&vec![0; info.shape.len()], &info.shape, coordinate)
    }
}
