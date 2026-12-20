use super::*;

pub(crate) const ID: &str = "normalized_difference";

pub(crate) struct NormalizedDifferenceOperation;

impl DerivedOperationHandler for NormalizedDifferenceOperation {
    fn id(&self) -> &'static str {
        ID
    }

    fn arity(&self) -> usize {
        2
    }

    fn label(&self, arguments: &[String]) -> String {
        format!("Normalized difference [{}, {}]", arguments[0], arguments[1])
    }

    fn semantics(&self) -> DerivedSemantics {
        DerivedSemantics::Scalar
    }

    fn validate(
        &self,
        context: &DerivedContext<'_>,
        arguments: &[String],
    ) -> Result<DerivedOutput> {
        let [positive, negative] = decimal_arguments::<2>(arguments)?;
        context.require_band_cube()?;
        context.require_band(positive)?;
        context.require_band(negative)?;
        if positive == negative {
            return Err(error("Normalized difference requires two different bands"));
        }
        Ok(DerivedOutput {
            shape: context.source_shape[1..].to_vec(),
            semantics: DerivedSemantics::Scalar,
            axes: DerivedAxisLayout::DropLeading,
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
        let [positive, negative] = decimal_arguments::<2>(arguments)?;
        let spatial_start = [start[0], start[1]];
        let spatial_count = [count[0], count[1]];
        let a = context.read_band(positive, spatial_start, spatial_count)?;
        let b = context.read_band(negative, spatial_start, spatial_count)?;
        let total = spatial_count[0]
            .checked_mul(spatial_count[1])
            .ok_or_else(|| error("Derived region size overflow"))?;
        let mut data = Vec::with_capacity(total);
        let mut missing = Vec::with_capacity(total);
        for index in 0..total {
            let a_value = a.values[index];
            let b_value = b.values[index];
            let scale = a_value.abs().max(b_value.abs());
            let value = if !a.missing[index]
                && !b.missing[index]
                && a_value.is_finite()
                && b_value.is_finite()
                && scale > 0.0
            {
                let (numerator, denominator) = (a_value - b_value, a_value + b_value);
                if numerator.is_finite() && denominator.is_finite() {
                    if denominator != 0.0 {
                        numerator / denominator
                    } else {
                        f64::NAN
                    }
                } else {
                    let (a, b) = (a_value / scale, b_value / scale);
                    if a + b != 0.0 {
                        (a - b) / (a + b)
                    } else {
                        f64::NAN
                    }
                }
            } else {
                f64::NAN
            };
            missing.push(!value.is_finite());
            data.push(value);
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
        _context: &DerivedContext<'_>,
        _arguments: &[String],
    ) -> Result<Vec<AttributeValue>> {
        Ok(vec![
            raster::attribute("units", "1".into()),
            raster::attribute(
                "formula",
                "(positive - negative) / (positive + negative); NDVI only for NIR/red reflectance"
                    .into(),
            ),
        ])
    }
}
