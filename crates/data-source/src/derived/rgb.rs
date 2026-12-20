use super::*;

pub(crate) const ID: &str = "rgb";
pub(crate) const NAMED_ID: &str = "rgb_named";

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

fn read_rgb_region(
    context: &DerivedContext<'_>,
    arguments: &[String],
    start: &[usize],
    count: &[usize],
) -> Result<Region> {
    let bands = decimal_arguments::<3>(arguments)?;
    let spatial_start = [start[1], start[2]];
    let spatial_count = [count[1], count[2]];
    let total = spatial_count[0]
        .checked_mul(spatial_count[1])
        .ok_or_else(|| error("Derived region size overflow"))?;
    let mut data = Vec::with_capacity(count[0] * total);
    let mut missing = Vec::with_capacity(count[0] * total);
    for band in bands[start[0]..start[0] + count[0]].iter().copied() {
        let region = context.read_band(band, spatial_start, spatial_count)?;
        for (&value, &absent) in region.values.iter().zip(&region.missing) {
            let absent = absent || !value.is_finite();
            data.push(if absent { f64::NAN } else { value });
            missing.push(absent);
        }
    }
    Ok(Region {
        data,
        shape: count.to_vec(),
        fill_value: Some(f64::NAN),
        missing: Some(missing),
    })
}

fn read_rgb_channel(
    context: &DerivedContext<'_>,
    arguments: &[String],
    channel: usize,
    start: &[usize],
    count: &[usize],
) -> Result<Region> {
    let bands = decimal_arguments::<3>(arguments)?;
    let spatial_start = [start[0], start[1]];
    let spatial_count = [count[0], count[1]];
    let total = spatial_count[0]
        .checked_mul(spatial_count[1])
        .ok_or_else(|| error("Derived region size overflow"))?;
    let regions = [
        context.read_band(bands[0], spatial_start, spatial_count)?,
        context.read_band(bands[1], spatial_start, spatial_count)?,
        context.read_band(bands[2], spatial_start, spatial_count)?,
    ];
    let mut data = Vec::with_capacity(total);
    let mut missing = Vec::with_capacity(total);
    for index in 0..total {
        let absent = regions
            .iter()
            .any(|region| region.missing[index] || !region.values[index].is_finite());
        data.push(if absent {
            f64::NAN
        } else {
            regions[channel].values[index]
        });
        missing.push(absent);
    }
    Ok(Region {
        data,
        shape: count.to_vec(),
        fill_value: Some(f64::NAN),
        missing: Some(missing),
    })
}

fn rgb_attributes(
    context: &DerivedContext<'_>,
    _arguments: &[String],
) -> Result<Vec<AttributeValue>> {
    Ok(context
        .file
        .attributes(context.source)?
        .into_iter()
        .find(|attribute| attribute.name == "units")
        .into_iter()
        .collect())
}
