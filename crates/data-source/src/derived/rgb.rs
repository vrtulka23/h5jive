use super::*;

pub(crate) const ID: &str = "rgb";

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

    fn read_region(
        &self,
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

    fn read_channel(
        &self,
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

    fn attributes(
        &self,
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
}
