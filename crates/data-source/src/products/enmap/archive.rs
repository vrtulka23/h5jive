//! ZIP member discovery, workspace-owned extraction, and product assembly.
use super::footprint::parse_bounding_polygon;
use super::metadata::{
    parse_band_ids, parse_data_unit, parse_processing_level, parse_product_formats,
};
use super::{absolute_zip_path, EnmapArchive, EnmapCube, EnmapLayer};
use crate::{
    backends::{envi::parse_header_with_default_units, geotiff::TiffPixels},
    DataError, TempWorkspace,
};
use std::{
    fs,
    io::{self, Cursor, Read},
    path::Path,
};

impl EnmapArchive {
    pub(crate) fn open(path: &Path) -> Result<Self, DataError> {
        let workspace = TempWorkspace::new("enmap")?;
        Self::open_with_workspace(path, workspace)
    }

    pub(super) fn open_with_workspace(
        path: &Path,
        workspace: TempWorkspace,
    ) -> Result<Self, DataError> {
        let file = fs::File::open(path)
            .map_err(|error| DataError(format!("Could not open EnMAP zip: {error}")))?;
        let mut archive = zip::ZipArchive::new(file)
            .map_err(|error| DataError(format!("Could not read EnMAP zip: {error}")))?;

        let mut hdr_names = Vec::new();
        let mut bsq_names = Vec::new();
        let mut xml_names = Vec::new();
        let mut tif_names = Vec::new();
        for index in 0..archive.len() {
            let entry = archive
                .by_index(index)
                .map_err(|error| DataError(format!("Could not list EnMAP zip entry: {error}")))?;
            let name = entry.name().to_owned();
            if name.to_ascii_lowercase().ends_with(".hdr") {
                hdr_names.push(name);
            } else if name.to_ascii_lowercase().ends_with(".bsq") {
                bsq_names.push(name);
            } else if name.to_ascii_lowercase().ends_with(".xml") {
                xml_names.push(name);
            } else if name.to_ascii_lowercase().ends_with(".tif")
                || name.to_ascii_lowercase().ends_with(".tiff")
            {
                tif_names.push(name);
            }
        }
        if hdr_names.is_empty() {
            return Err(DataError("The zip contains no EnMAP .HDR files".into()));
        }

        let dir = workspace.path().to_path_buf();

        let mut cubes = Vec::new();
        for hdr_name in hdr_names {
            let mut text = String::new();
            {
                let mut entry = archive
                    .by_name(&hdr_name)
                    .map_err(|error| DataError(format!("Could not read {hdr_name}: {error}")))?;
                entry
                    .read_to_string(&mut text)
                    .map_err(|error| DataError(format!("Could not read {hdr_name}: {error}")))?;
            }
            let mut cube = parse_hdr(&hdr_name, &text)?;
            let cube_stem = hdr_name
                .rsplit_once('.')
                .map(|(stem, _)| stem)
                .unwrap_or(&hdr_name)
                .to_ascii_lowercase();
            let bsq_name = bsq_names
                .iter()
                .find(|name| {
                    name.rsplit_once('.')
                        .map(|(stem, _)| stem.eq_ignore_ascii_case(&cube_stem))
                        .unwrap_or(false)
                })
                .cloned();
            if let Some(bsq_name) = bsq_name {
                let expected = cube.header.expected_byte_len()?;
                let cache_path = dir.join(format!("cube-{}.bsq", cubes.len()));
                {
                    let mut entry = archive.by_name(&bsq_name).map_err(|error| {
                        DataError(format!("Could not read {bsq_name}: {error}"))
                    })?;
                    if u128::from(entry.size()) < expected as u128 {
                        return Err(DataError(format!("EnMAP cube {bsq_name} is truncated: expected at least {expected} bytes")));
                    }
                    let mut output = fs::File::create(&cache_path).map_err(|error| {
                        DataError(format!("Could not create EnMAP cache: {error}"))
                    })?;
                    io::copy(&mut entry, &mut output).map_err(|error| {
                        DataError(format!("Could not extract {bsq_name}: {error}"))
                    })?;
                }
                let mapped_file = fs::File::open(&cache_path)
                    .map_err(|error| DataError(format!("Could not open EnMAP cache: {error}")))?;
                let mmap = unsafe {
                    memmap2::MmapOptions::new()
                        .map(&mapped_file)
                        .map_err(|error| DataError(format!("Could not map EnMAP cache: {error}")))?
                };
                cube.mmap = Some(mmap);
            }
            cubes.push(cube);
        }

        let mut wavelengths = Vec::new();
        let mut fwhm = Vec::new();
        let mut bounding_polygon = None;
        let mut product_formats = Vec::new();
        let mut processing_level = None;
        for xml_name in xml_names {
            let mut text = String::new();
            {
                let mut entry = archive
                    .by_name(&xml_name)
                    .map_err(|error| DataError(format!("Could not read {xml_name}: {error}")))?;
                entry
                    .read_to_string(&mut text)
                    .map_err(|error| DataError(format!("Could not read {xml_name}: {error}")))?;
            }
            let parsed = parse_band_ids(&text);
            if processing_level.is_none() {
                processing_level = parse_processing_level(&text);
            }
            if parsed.len() > wavelengths.len() {
                wavelengths = parsed.iter().map(|(center, _)| *center).collect();
                fwhm = parsed.iter().map(|(_, width)| *width).collect();
            }
            if bounding_polygon.is_none() {
                bounding_polygon = parse_bounding_polygon(&text);
            }
            let parsed_formats = parse_product_formats(&text);
            if !parsed_formats.is_empty() {
                product_formats = parsed_formats;
            }
        }
        for cube in &mut cubes {
            cube.processing_level = processing_level.clone();
            if cube.header.wavelengths.len() != cube.header.bands
                && wavelengths.len() == cube.header.bands
            {
                cube.header.wavelengths = wavelengths.clone();
                cube.header.fwhm = fwhm.clone();
                cube.header.wavelength_units = Some("nm".into());
            }
            if cube.header.wavelengths.len() != cube.header.bands {
                cube.header.wavelengths.clear();
                cube.header.fwhm.clear();
                cube.header.wavelength_units = None;
            }
            if cube.georef.is_none() {
                cube.bounding_polygon = bounding_polygon;
            }
            if let Some((_, format)) = product_formats
                .iter()
                .find(|(stem, _)| stem.eq_ignore_ascii_case(&cube.name))
            {
                cube.data_format = Some(format.clone());
                cube.data_unit = parse_data_unit(format);
            }
        }
        if cubes.len() == 1 && cubes[0].data_format.is_none() && product_formats.len() == 1 {
            let format = &product_formats[0].1;
            cubes[0].data_format = Some(format.clone());
            cubes[0].data_unit = parse_data_unit(format);
        }

        let mut layers = Vec::new();
        for tif_name in tif_names {
            let mut bytes = Vec::new();
            {
                let mut entry = archive
                    .by_name(&tif_name)
                    .map_err(|error| DataError(format!("Could not read {tif_name}: {error}")))?;
                entry
                    .read_to_end(&mut bytes)
                    .map_err(|error| DataError(format!("Could not read {tif_name}: {error}")))?;
            }
            let mut decoder = tiff::decoder::Decoder::new(Cursor::new(bytes))
                .map_err(|error| DataError(format!("Could not open {tif_name}: {error}")))?;
            let pixels = TiffPixels::decode(&mut decoder)
                .map_err(|error| DataError(format!("Could not decode {tif_name}: {error}")))?;
            let layer_name = Path::new(&tif_name)
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or("quality")
                .to_owned();
            layers.push(EnmapLayer {
                name: layer_name.clone(),
                path: absolute_zip_path(&tif_name),
                pixels,
            });
        }

        Ok(Self {
            cubes,
            layers,
            _workspace: workspace,
        })
    }
}

fn parse_hdr(name: &str, text: &str) -> Result<EnmapCube, DataError> {
    let cube_name = Path::new(name)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("SPECTRAL_IMAGE")
        .to_owned();
    let path = format!("/{cube_name}");
    // EnMAP header wavelengths default to nm; standalone ENVI defaults to um.
    let header = parse_header_with_default_units(text, name, "nm")?;
    let georef = header.georeference();
    let projected_axes = georef
        .as_ref()
        .and_then(|georef| georef.projected_axes(header.lines, header.samples));
    Ok(EnmapCube {
        path,
        name: cube_name,
        header,
        georef,
        bounding_polygon: None,
        data_format: None,
        data_unit: None,
        processing_level: None,
        projected_axes,
        mmap: None,
    })
}
