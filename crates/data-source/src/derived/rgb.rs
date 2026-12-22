use super::*;

pub(crate) const ID: &str = "rgb";
pub(crate) const NAMED_ID: &str = "rgb_named";
pub(crate) const PRODUCT_ID: &str = "rgb_product";

#[derive(Clone, Debug, PartialEq)]
pub struct RgbPreset {
    label: String,
    wavelengths: [f64; 3],
}

impl RgbPreset {
    pub fn new(label: impl Into<String>, wavelengths: [f64; 3]) -> Result<Self> {
        let label = label.into();
        let label = label.trim();
        if label.is_empty() || label.contains('/') {
            return Err(error(
                "RGB preset labels must be non-empty and must not contain '/'",
            ));
        }
        if wavelengths
            .iter()
            .any(|wavelength| !wavelength.is_finite() || *wavelength <= 0.0)
        {
            return Err(error("RGB preset wavelengths must be finite and positive"));
        }
        Ok(Self {
            label: label.to_owned(),
            wavelengths,
        })
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn wavelengths(&self) -> [f64; 3] {
        self.wavelengths
    }
}

pub(crate) struct RgbOperation;

impl DerivedOperationHandler for RgbOperation {
    fn id(&self) -> &'static str {
        ID
    }

    fn arity(&self) -> usize {
        3
    }

    fn label(&self, arguments: &[String]) -> String {
        format!("RGB [{}, {}, {}]", arguments[0], arguments[1], arguments[2])
    }

    fn semantics(&self) -> DerivedSemantics {
        DerivedSemantics::Rgb
    }

    fn validate(
        &self,
        context: &DerivedContext<'_>,
        arguments: &[String],
    ) -> Result<DerivedOutput> {
        validate_rgb(context, arguments)
    }

    fn read_region(
        &self,
        context: &DerivedContext<'_>,
        arguments: &[String],
        start: &[usize],
        count: &[usize],
    ) -> Result<Region> {
        read_rgb_region(context, arguments, start, count)
    }

    fn read_channel(
        &self,
        context: &DerivedContext<'_>,
        arguments: &[String],
        channel: usize,
        start: &[usize],
        count: &[usize],
    ) -> Result<Region> {
        read_rgb_channel(context, arguments, channel, start, count)
    }

    fn attributes(
        &self,
        context: &DerivedContext<'_>,
        arguments: &[String],
    ) -> Result<Vec<AttributeValue>> {
        rgb_attributes(context, arguments)
    }
}

pub(crate) struct RgbNamedOperation;

impl DerivedOperationHandler for RgbNamedOperation {
    fn id(&self) -> &'static str {
        NAMED_ID
    }

    fn arity(&self) -> usize {
        4
    }

    fn canonicalize_arguments(&self, arguments: &[String]) -> Result<Vec<String>> {
        if arguments.len() != self.arity() {
            return Err(error(format!(
                "Derived operation {} requires {} arguments, found {}",
                self.id(),
                self.arity(),
                arguments.len()
            )));
        }
        let label = arguments[0].trim();
        if label.is_empty() || label.contains('/') {
            return Err(error("Invalid RGB preset label"));
        }
        let bands = decimal_arguments::<3>(&arguments[1..])?;
        let mut canonical = Vec::with_capacity(self.arity());
        canonical.push(label.to_owned());
        canonical.extend(bands.into_iter().map(|band| band.to_string()));
        Ok(canonical)
    }

    fn label(&self, arguments: &[String]) -> String {
        format!(
            "{} [{}, {}, {}]",
            arguments[0], arguments[1], arguments[2], arguments[3]
        )
    }

    fn semantics(&self) -> DerivedSemantics {
        DerivedSemantics::Rgb
    }

    fn validate(
        &self,
        context: &DerivedContext<'_>,
        arguments: &[String],
    ) -> Result<DerivedOutput> {
        validate_rgb(context, &arguments[1..])
    }

    fn read_region(
        &self,
        context: &DerivedContext<'_>,
        arguments: &[String],
        start: &[usize],
        count: &[usize],
    ) -> Result<Region> {
        read_rgb_region(context, &arguments[1..], start, count)
    }

    fn read_channel(
        &self,
        context: &DerivedContext<'_>,
        arguments: &[String],
        channel: usize,
        start: &[usize],
        count: &[usize],
    ) -> Result<Region> {
        read_rgb_channel(context, &arguments[1..], channel, start, count)
    }

    fn attributes(
        &self,
        context: &DerivedContext<'_>,
        arguments: &[String],
    ) -> Result<Vec<AttributeValue>> {
        rgb_attributes(context, &arguments[1..])
    }
}

pub(crate) struct RgbProductOperation;

impl DerivedOperationHandler for RgbProductOperation {
    fn id(&self) -> &'static str {
        PRODUCT_ID
    }

    fn arity(&self) -> usize {
        7
    }

    fn canonicalize_arguments(&self, arguments: &[String]) -> Result<Vec<String>> {
        if arguments.len() != self.arity() {
            return Err(error(format!(
                "Derived operation {} requires {} arguments, found {}",
                self.id(),
                self.arity(),
                arguments.len()
            )));
        }
        let label = arguments[0].trim();
        if label.is_empty() || label.contains('/') {
            return Err(error("Invalid RGB preset label"));
        }
        let mut canonical = Vec::with_capacity(self.arity());
        canonical.push(label.to_owned());
        for pair in arguments[1..].chunks_exact(2) {
            canonical.push(canonical_source_argument(&pair[0])?);
            let band = pair[1]
                .parse::<usize>()
                .map_err(|_| error("Invalid derived operation argument"))?;
            canonical.push(band.to_string());
        }
        Ok(canonical)
    }

    fn label(&self, arguments: &[String]) -> String {
        format!(
            "{} [{}, {}, {}]",
            arguments[0], arguments[2], arguments[4], arguments[6]
        )
    }

    fn semantics(&self) -> DerivedSemantics {
        DerivedSemantics::Rgb
    }

    fn validate(
        &self,
        context: &DerivedContext<'_>,
        arguments: &[String],
    ) -> Result<DerivedOutput> {
        let channels = decode_product_channels(&arguments[1..])?;
        validate_rgb_sources(context, &channels)
    }

    fn read_region(
        &self,
        context: &DerivedContext<'_>,
        arguments: &[String],
        start: &[usize],
        count: &[usize],
    ) -> Result<Region> {
        let channels = decode_product_channels(&arguments[1..])?;
        read_rgb_region_sources(context, &channels, start, count)
    }

    fn read_channel(
        &self,
        context: &DerivedContext<'_>,
        arguments: &[String],
        channel: usize,
        start: &[usize],
        count: &[usize],
    ) -> Result<Region> {
        let channels = decode_product_channels(&arguments[1..])?;
        read_rgb_channel_sources(context, &channels, channel, start, count)
    }

    fn attributes(
        &self,
        context: &DerivedContext<'_>,
        arguments: &[String],
    ) -> Result<Vec<AttributeValue>> {
        let channels = decode_product_channels(&arguments[1..])?;
        rgb_source_attributes(context, &channels)
    }
}

fn validate_rgb(context: &DerivedContext<'_>, arguments: &[String]) -> Result<DerivedOutput> {
    let bands = decimal_arguments::<3>(arguments)?;
    context.require_band_cube()?;
    for band in bands {
        context.require_band(band)?;
    }
    Ok(DerivedOutput {
        shape: vec![3, context.source_shape[1], context.source_shape[2]],
        semantics: DerivedSemantics::Rgb,
        axes: DerivedAxisLayout::ReplaceLeading {
            name: "RGB channel",
            length: 3,
        },
        shared_spatial_coordinates: true,
    })
}

fn validate_rgb_sources(
    context: &DerivedContext<'_>,
    channels: &[(String, usize); 3],
) -> Result<DerivedOutput> {
    context.require_band_cube()?;
    if !channels.iter().any(|(source, _)| source == context.source) {
        return Err(error(
            "RGB product recipes must be anchored at a participating source cube",
        ));
    }
    let mut sources: Vec<(&str, Vec<usize>)> = Vec::new();
    for (source, band) in channels {
        let info = context.file.dataset_info(source)?;
        if !info.numeric || info.shape.len() != 3 || info.shape.contains(&0) {
            return Err(error(
                "Derived spectral operations require a numeric [band, row, column] cube",
            ));
        }
        if *band >= info.shape[0] {
            return Err(error("A derived operation band is outside the source cube"));
        }
        if info.shape[1..] != context.source_shape[1..] {
            return Err(error(
                "Derived product operations require matching spatial dimensions",
            ));
        }
        if !sources.iter().any(|(seen, _)| *seen == source.as_str()) {
            context.require_shared_spatial_coordinates(source)?;
            sources.push((source.as_str(), info.shape));
        }
    }
    for left in 0..sources.len() {
        for right in left + 1..sources.len() {
            if !context.file.spatially_compatible(
                sources[left].0,
                &sources[left].1,
                sources[right].0,
                &sources[right].1,
            ) {
                return Err(error(
                    "Derived product operations require compatible spatial coordinates",
                ));
            }
        }
    }
    Ok(DerivedOutput {
        shape: vec![3, context.source_shape[1], context.source_shape[2]],
        semantics: DerivedSemantics::Rgb,
        axes: DerivedAxisLayout::ReplaceLeading {
            name: "RGB channel",
            length: 3,
        },
        shared_spatial_coordinates: true,
    })
}

fn read_rgb_region(
    context: &DerivedContext<'_>,
    arguments: &[String],
    start: &[usize],
    count: &[usize],
) -> Result<Region> {
    let bands = decimal_arguments::<3>(arguments)?;
    let channels = single_source_channels(context.source, bands);
    read_rgb_region_sources(context, &channels, start, count)
}

fn read_rgb_region_sources(
    context: &DerivedContext<'_>,
    channels: &[(String, usize); 3],
    start: &[usize],
    count: &[usize],
) -> Result<Region> {
    let spatial_start = [start[1], start[2]];
    let spatial_count = [count[1], count[2]];
    let total = spatial_count[0]
        .checked_mul(spatial_count[1])
        .ok_or_else(|| error("Derived region size overflow"))?;
    let mut data = Vec::with_capacity(count[0] * total);
    let mut missing = Vec::with_capacity(count[0] * total);
    // Validity belongs to the RGB pixel, including when a caller requests only
    // one channel. Tables/statistics and component projections must agree.
    let regions = [
        context.read_band_from(&channels[0].0, channels[0].1, spatial_start, spatial_count)?,
        context.read_band_from(&channels[1].0, channels[1].1, spatial_start, spatial_count)?,
        context.read_band_from(&channels[2].0, channels[2].1, spatial_start, spatial_count)?,
    ];
    let invalid_value = |index| {
        source_fill_value(&regions, index).or_else(|| {
            regions.iter().find_map(|region| {
                (!region.values[index].is_finite()).then_some(region.values[index])
            })
        })
    };
    for region in &regions[start[0]..start[0] + count[0]] {
        for (index, &value) in region.values.iter().enumerate() {
            let invalid = invalid_value(index);
            data.push(invalid.unwrap_or(value));
            missing.push(invalid.is_some());
        }
    }
    Ok(masked_derived_region(data, count.to_vec(), missing))
}

fn read_rgb_channel(
    context: &DerivedContext<'_>,
    arguments: &[String],
    channel: usize,
    start: &[usize],
    count: &[usize],
) -> Result<Region> {
    let bands = decimal_arguments::<3>(arguments)?;
    let channels = single_source_channels(context.source, bands);
    read_rgb_channel_sources(context, &channels, channel, start, count)
}

fn read_rgb_channel_sources(
    context: &DerivedContext<'_>,
    channels: &[(String, usize); 3],
    channel: usize,
    start: &[usize],
    count: &[usize],
) -> Result<Region> {
    let mut region = read_rgb_region_sources(
        context,
        channels,
        &[channel, start[0], start[1]],
        &[1, count[0], count[1]],
    )?;
    region.shape = count.to_vec();
    Ok(region)
}

fn rgb_attributes(
    context: &DerivedContext<'_>,
    _arguments: &[String],
) -> Result<Vec<AttributeValue>> {
    rgb_source_attributes(context, &single_source_channels(context.source, [0, 0, 0]))
}

fn rgb_source_attributes(
    context: &DerivedContext<'_>,
    channels: &[(String, usize); 3],
) -> Result<Vec<AttributeValue>> {
    let mut attributes: Vec<AttributeValue> = context
        .file
        .attributes(context.source)?
        .into_iter()
        .find(|attribute| attribute.name == "units")
        .into_iter()
        .collect();
    let mut sources = Vec::new();
    for (source, _) in channels {
        if !sources.contains(source) {
            sources.push(source.clone());
        }
    }
    if sources.len() > 1 {
        attributes.push(raster::attribute("source_datasets", sources.join(" ")));
    }
    Ok(attributes)
}

fn single_source_channels(source: &str, bands: [usize; 3]) -> [(String, usize); 3] {
    std::array::from_fn(|index| (source.to_owned(), bands[index]))
}

pub(super) fn decode_product_channels(arguments: &[String]) -> Result<[(String, usize); 3]> {
    if arguments.len() != 6 {
        return Err(error(
            "RGB product operation requires six channel arguments",
        ));
    }
    let band = |index: usize| {
        arguments[index]
            .parse::<usize>()
            .map_err(|_| error("Invalid derived operation argument"))
    };
    Ok([
        (decode_source_argument(&arguments[0])?, band(1)?),
        (decode_source_argument(&arguments[2])?, band(3)?),
        (decode_source_argument(&arguments[4])?, band(5)?),
    ])
}
