use super::*;

pub(crate) const ID: &str = "normalized_difference";
pub(crate) const PRODUCT_ID: &str = "normalized_difference_product";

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
        let (data, missing) = normalized_difference_values(&a, &b, spatial_count)?;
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
        Ok(normalized_difference_attributes(&[context.source]))
    }
}

pub(crate) struct NormalizedDifferenceProductOperation;

impl DerivedOperationHandler for NormalizedDifferenceProductOperation {
    fn id(&self) -> &'static str {
        PRODUCT_ID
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
        let band = |index: usize| {
            arguments[index]
                .parse::<usize>()
                .map_err(|_| error("Invalid derived operation argument"))
        };
        Ok(vec![
            canonical_source_argument(&arguments[0])?,
            band(1)?.to_string(),
            canonical_source_argument(&arguments[2])?,
            band(3)?.to_string(),
        ])
    }

    fn label(&self, arguments: &[String]) -> String {
        format!("Normalized difference [{}, {}]", arguments[1], arguments[3])
    }

    fn semantics(&self) -> DerivedSemantics {
        DerivedSemantics::Scalar
    }

    fn validate(
        &self,
        context: &DerivedContext<'_>,
        arguments: &[String],
    ) -> Result<DerivedOutput> {
        let (positive, negative) = decode_product_bands(arguments)?;
        context.require_band_cube()?;
        if context.source != positive.0 && context.source != negative.0 {
            return Err(error(
                "Normalized-difference product recipes must be anchored at a participating source cube",
            ));
        }
        let positive_shape = require_source_band(context, &positive.0, positive.1)?;
        let negative_shape = require_source_band(context, &negative.0, negative.1)?;
        if positive == negative {
            return Err(error("Normalized difference requires two different bands"));
        }
        if positive.0 != negative.0 {
            let left = context.file.spatial_signature(&positive.0, &positive_shape);
            let right = context.file.spatial_signature(&negative.0, &negative_shape);
            if !left.compatible(&right) {
                return Err(error(
                    "Derived product operations require compatible spatial coordinates",
                ));
            }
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
        let (positive, negative) = decode_product_bands(arguments)?;
        let spatial_start = [start[0], start[1]];
        let spatial_count = [count[0], count[1]];
        let a = context.read_band_from(&positive.0, positive.1, spatial_start, spatial_count)?;
        let b = context.read_band_from(&negative.0, negative.1, spatial_start, spatial_count)?;
        let (data, missing) = normalized_difference_values(&a, &b, spatial_count)?;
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
        arguments: &[String],
    ) -> Result<Vec<AttributeValue>> {
        let (positive, negative) = decode_product_bands(arguments)?;
        let mut sources = vec![context.source];
        for source in [positive.0.as_str(), negative.0.as_str()] {
            if !sources.contains(&source) {
                sources.push(source);
            }
        }
        Ok(normalized_difference_attributes(&sources))
    }
}

fn decode_product_bands(arguments: &[String]) -> Result<((String, usize), (String, usize))> {
    if arguments.len() != 4 {
        return Err(error(
            "Normalized-difference product operation requires four arguments",
        ));
    }
    Ok((
        (
            decode_source_argument(&arguments[0])?,
            arguments[1]
                .parse::<usize>()
                .map_err(|_| error("Invalid derived operation argument"))?,
        ),
        (
            decode_source_argument(&arguments[2])?,
            arguments[3]
                .parse::<usize>()
                .map_err(|_| error("Invalid derived operation argument"))?,
        ),
    ))
}

fn require_source_band(
    context: &DerivedContext<'_>,
    source: &str,
    band: usize,
) -> Result<Vec<usize>> {
    let info = context.file.dataset_info(source)?;
    if !info.numeric || info.shape.len() != 3 || info.shape.contains(&0) {
        return Err(error(
            "Derived spectral operations require a numeric [band, row, column] cube",
        ));
    }
    if band >= info.shape[0] {
        return Err(error("A derived operation band is outside the source cube"));
    }
    if info.shape[1..] != context.source_shape[1..] {
        return Err(error(
            "Derived product operations require matching spatial dimensions",
        ));
    }
    context.require_shared_spatial_coordinates(source)?;
    Ok(info.shape)
}

fn normalized_difference_values(
    a: &cf::CfRegion,
    b: &cf::CfRegion,
    shape: [usize; 2],
) -> Result<(Vec<f64>, Vec<bool>)> {
    let total = shape[0]
        .checked_mul(shape[1])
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
    Ok((data, missing))
}

fn normalized_difference_attributes(sources: &[&str]) -> Vec<AttributeValue> {
    let mut attributes = vec![
        raster::attribute("units", "1".into()),
        raster::attribute(
            "formula",
            "(positive - negative) / (positive + negative); NDVI only for NIR/red reflectance"
                .into(),
        ),
    ];
    let mut unique = Vec::new();
    for source in sources {
        if !unique.contains(source) {
            unique.push(*source);
        }
    }
    if unique.len() > 1 {
        attributes.push(raster::attribute("source_datasets", unique.join(" ")));
    }
    attributes
}
