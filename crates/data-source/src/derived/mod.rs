//! Read-only, path-addressable derived datasets evaluated on demand.
mod rgb;
mod spectral;

use super::*;
use std::sync::OnceLock;

pub use rgb::RgbPreset;
pub use spectral::nearest_spectral_band;
pub(crate) use spectral::SpatialSignature;
pub use spectral::SpectralDefaults;

pub(crate) const MARKER: &str = "/@h5jive/";

/// Keep finite masked source values available for Fill propagation.
/// Source order resolves multiple fill markers at the same output position.
fn source_fill_value<'a>(
    regions: impl IntoIterator<Item = &'a cf::CfRegion>,
    index: usize,
) -> Option<f64> {
    regions.into_iter().find_map(|region| {
        (region.missing[index] && region.values[index].is_finite()).then_some(region.values[index])
    })
}

fn masked_derived_region(data: Vec<f64>, shape: Vec<usize>, missing: Vec<bool>) -> Region {
    let fill_value = data
        .iter()
        .zip(&missing)
        .find_map(|(&value, &missing)| (missing && value.is_finite()).then_some(value))
        .unwrap_or(f64::NAN);
    Region {
        data,
        shape,
        fill_value: Some(fill_value),
        missing: Some(missing),
    }
}

const RGB_OPERATION: &str = rgb::ID;
const RGB_PRODUCT_OPERATION: &str = rgb::PRODUCT_ID;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DerivedSemantics {
    Scalar,
    Rgb,
}

impl DerivedSemantics {
    pub fn is_rgb(self) -> bool {
        matches!(self, Self::Rgb)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DerivedRecipe {
    source: String,
    operation: String,
    arguments: Vec<String>,
}

impl DerivedRecipe {
    pub fn rgb(source: impl Into<String>, bands: [usize; 3]) -> Self {
        Self {
            source: source.into(),
            operation: RGB_OPERATION.into(),
            arguments: bands.into_iter().map(|band| band.to_string()).collect(),
        }
    }

    pub fn rgb_named(
        source: impl Into<String>,
        label: impl Into<String>,
        bands: [usize; 3],
    ) -> Result<Self> {
        let mut arguments = vec![label.into()];
        arguments.extend(bands.into_iter().map(|band| band.to_string()));
        Self::new(source, rgb::NAMED_ID, arguments)
    }

    pub fn rgb_product(label: impl Into<String>, channels: [(&str, usize); 3]) -> Result<Self> {
        let anchor = channels[0].0.to_owned();
        let mut arguments = vec![label.into()];
        for (source, band) in channels {
            arguments.push(encode_source_argument(source));
            arguments.push(band.to_string());
        }
        Self::new(anchor, RGB_PRODUCT_OPERATION, arguments)
    }

    pub fn new(
        source: impl Into<String>,
        operation: impl Into<String>,
        arguments: Vec<String>,
    ) -> Result<Self> {
        let operation = operation.into();
        let handler = builtin_registry().get(&operation)?;
        let recipe = Self {
            source: source.into(),
            operation,
            arguments: handler.canonicalize_arguments(&arguments)?,
        };
        recipe.validate_path_syntax()?;
        Ok(recipe)
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn operation_id(&self) -> &str {
        &self.operation
    }

    pub fn arguments(&self) -> &[String] {
        &self.arguments
    }

    /// Native sources of an RGB presentation, in channel order. This inspects
    /// recipe identity only; it performs no file reads or grid validation.
    pub fn rgb_channels(&self) -> Option<[(String, usize); 3]> {
        match self.operation_id() {
            "rgb" | "rgb_named" => {
                let offset = usize::from(self.operation_id() == "rgb_named");
                let bands = decimal_arguments::<3>(&self.arguments[offset..]).ok()?;
                Some(bands.map(|band| (self.source.clone(), band)))
            }
            "rgb_product" => rgb::decode_product_channels(&self.arguments[1..]).ok(),
            _ => None,
        }
    }

    pub fn path(&self) -> String {
        let mut path = format!("{}{MARKER}{}", self.source, self.operation);
        for argument in &self.arguments {
            path.push('/');
            path.push_str(argument);
        }
        path
    }

    pub fn from_path(path: &str) -> Option<Self> {
        Self::from_path_in(path, builtin_registry()).ok()
    }

    pub fn semantics(&self) -> Option<DerivedSemantics> {
        builtin_registry()
            .get(&self.operation)
            .ok()
            .map(|handler| handler.semantics())
    }

    pub fn label(&self) -> String {
        builtin_registry()
            .get(&self.operation)
            .map(|handler| handler.label(&self.arguments))
            .unwrap_or_else(|_| format!("{} [{}]", self.operation, self.arguments.join(", ")))
    }

    pub(crate) fn placed_at_root(&self) -> bool {
        self.operation == RGB_PRODUCT_OPERATION
    }

    fn validate_path_syntax(&self) -> Result<()> {
        if !self.source.starts_with('/') || self.source.contains(MARKER) {
            return Err(error(
                "Derived recipes require an absolute native source path",
            ));
        }
        if self.operation.is_empty() || self.arguments.iter().any(|argument| argument.is_empty()) {
            return Err(error("Invalid derived recipe path"));
        }
        Ok(())
    }

    pub(crate) fn from_path_in(path: &str, registry: &DerivedRegistry) -> Result<Self> {
        let (source, suffix) = path
            .split_once(MARKER)
            .ok_or_else(|| error("Not a derived recipe path"))?;
        if suffix.contains(MARKER) {
            return Err(error("Invalid derived recipe path"));
        }
        let mut parts = suffix.split('/');
        let operation = parts
            .next()
            .filter(|part| !part.is_empty())
            .ok_or_else(|| error("Invalid derived operation"))?;
        let mut arguments = Vec::new();
        for part in parts {
            if part.is_empty() {
                return Err(error("Invalid derived recipe argument"));
            }
            arguments.push(part.to_owned());
        }
        let handler = registry.get(operation)?;
        let recipe = Self {
            source: source.to_owned(),
            operation: operation.to_owned(),
            arguments: handler.canonicalize_arguments(&arguments)?,
        };
        recipe.validate_path_syntax()?;
        if recipe.path() != path {
            return Err(error("Derived recipe path is not canonical"));
        }
        Ok(recipe)
    }
}

pub(crate) struct DerivedContext<'a> {
    pub(crate) file: &'a File,
    pub(crate) source: &'a str,
    pub(crate) source_shape: &'a [usize],
    pub(crate) source_numeric: bool,
}

impl DerivedContext<'_> {
    pub(crate) fn require_band_cube(&self) -> Result<()> {
        if !self.source_numeric || self.source_shape.len() != 3 || self.source_shape.contains(&0) {
            return Err(error(
                "Derived spectral operations require a numeric [band, row, column] cube",
            ));
        }
        Ok(())
    }

    pub(crate) fn require_band(&self, band: usize) -> Result<()> {
        if band >= self.source_shape[0] {
            return Err(error("A derived operation band is outside the source cube"));
        }
        Ok(())
    }

    pub(crate) fn require_shared_spatial_coordinates(&self, source: &str) -> Result<()> {
        if let Some(geo) = self.file.geolocation(source)? {
            for path in [&geo.latitude, &geo.longitude]
                .into_iter()
                .filter(|path| !path.is_empty())
            {
                if self.file.dataset_info(path)?.shape.len() > 2 {
                    return Err(error(
                        "Derived operations require shared spatial coordinates; band-varying coordinates are unsupported",
                    ));
                }
            }
        }
        Ok(())
    }

    pub(crate) fn read_band_from(
        &self,
        source: &str,
        band: usize,
        start: [usize; 2],
        count: [usize; 2],
    ) -> Result<cf::CfRegion> {
        self.file.cf_region_with_encoding(
            source,
            &[band, start[0], start[1]],
            &[1, count[0], count[1]],
            ValueEncoding::Physical,
        )
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum DerivedAxisLayout {
    #[allow(dead_code)]
    DropLeading,
    ReplaceLeading {
        name: &'static str,
        length: usize,
    },
}

impl DerivedAxisLayout {
    fn output_length(self, source_length: usize) -> Result<usize> {
        match self {
            Self::DropLeading => source_length
                .checked_sub(1)
                .ok_or_else(|| error("Derived operation cannot remove a missing leading axis")),
            Self::ReplaceLeading { length, .. } => {
                if source_length == 0 || length == 0 {
                    return Err(error("Derived operation requires a nonempty leading axis"));
                }
                Ok(source_length)
            }
        }
    }
}

#[derive(Clone)]
pub(crate) struct DerivedOutput {
    pub(crate) shape: Vec<usize>,
    pub(crate) semantics: DerivedSemantics,
    pub(crate) axes: DerivedAxisLayout,
    pub(crate) shared_spatial_coordinates: bool,
}

pub(crate) trait DerivedOperationHandler: Sync + Send {
    fn id(&self) -> &'static str;

    fn arity(&self) -> usize;

    fn canonicalize_arguments(&self, arguments: &[String]) -> Result<Vec<String>> {
        if arguments.len() != self.arity() {
            return Err(error(format!(
                "Derived operation {} requires {} arguments",
                self.id(),
                self.arity()
            )));
        }
        arguments
            .iter()
            .map(|argument| {
                Ok(argument
                    .parse::<usize>()
                    .map_err(|_| error("Invalid derived operation argument"))?
                    .to_string())
            })
            .collect()
    }

    fn label(&self, arguments: &[String]) -> String;

    fn semantics(&self) -> DerivedSemantics;

    fn validate(&self, context: &DerivedContext<'_>, arguments: &[String])
        -> Result<DerivedOutput>;

    fn read_region(
        &self,
        context: &DerivedContext<'_>,
        arguments: &[String],
        start: &[usize],
        count: &[usize],
    ) -> Result<Region>;

    fn read_channel(
        &self,
        _context: &DerivedContext<'_>,
        _arguments: &[String],
        _channel: usize,
        _start: &[usize],
        _count: &[usize],
    ) -> Result<Region> {
        Err(error(
            "Derived operation does not expose channel projections",
        ))
    }

    fn attributes(
        &self,
        context: &DerivedContext<'_>,
        arguments: &[String],
    ) -> Result<Vec<AttributeValue>>;
}

pub(crate) struct DerivedRegistry {
    handlers: Vec<&'static dyn DerivedOperationHandler>,
}

impl DerivedRegistry {
    pub(crate) fn empty() -> Self {
        Self {
            handlers: Vec::new(),
        }
    }

    pub(crate) fn register(&mut self, handler: &'static dyn DerivedOperationHandler) {
        debug_assert!(self.get(handler.id()).is_err());
        self.handlers.push(handler);
    }

    pub(crate) fn get(&self, id: &str) -> Result<&'static dyn DerivedOperationHandler> {
        self.handlers
            .iter()
            .copied()
            .find(|handler| handler.id() == id)
            .ok_or_else(|| error(format!("Unknown derived operation: {id}")))
    }
}

static BUILTIN_REGISTRY: OnceLock<DerivedRegistry> = OnceLock::new();

fn builtin_registry() -> &'static DerivedRegistry {
    BUILTIN_REGISTRY.get_or_init(|| {
        let mut registry = DerivedRegistry::empty();
        registry.register(&rgb::RgbOperation);
        registry.register(&rgb::RgbNamedOperation);
        registry.register(&rgb::RgbProductOperation);
        registry
    })
}

pub(crate) fn decimal_arguments<const N: usize>(arguments: &[String]) -> Result<[usize; N]> {
    if arguments.len() != N {
        return Err(error(format!(
            "Derived operation requires {N} arguments, found {}",
            arguments.len()
        )));
    }
    let mut values = [0_usize; N];
    for (value, argument) in values.iter_mut().zip(arguments) {
        *value = argument
            .parse()
            .map_err(|_| error("Invalid derived operation argument"))?;
    }
    Ok(values)
}

pub(crate) fn encode_source_argument(source: &str) -> String {
    let mut encoded = String::with_capacity(source.len());
    for byte in source.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

pub(crate) fn decode_source_argument(argument: &str) -> Result<String> {
    let bytes = argument.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len() {
                return Err(error("Invalid percent-encoding in derived source path"));
            }
            let high = hex_digit(bytes[index + 1])
                .ok_or_else(|| error("Invalid percent-encoding in derived source path"))?;
            let low = hex_digit(bytes[index + 2])
                .ok_or_else(|| error("Invalid percent-encoding in derived source path"))?;
            decoded.push((high << 4) | low);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(decoded).map_err(|_| error("Derived source path is not valid UTF-8"))
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}

pub(crate) fn canonical_source_argument(argument: &str) -> Result<String> {
    let source = decode_source_argument(argument)?;
    if !source.starts_with('/') || source.contains(MARKER) {
        return Err(error(
            "Derived source arguments require a native absolute dataset path",
        ));
    }
    Ok(encode_source_argument(&source))
}

#[derive(Clone)]
pub struct DerivedPlan {
    recipe: DerivedRecipe,
    handler: &'static dyn DerivedOperationHandler,
    output: DerivedOutput,
    source_shape: Vec<usize>,
    source_numeric: bool,
}

impl fmt::Debug for DerivedPlan {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("DerivedPlan")
            .field("recipe", &self.recipe)
            .field("shape", &self.output.shape)
            .field("semantics", &self.output.semantics)
            .finish()
    }
}

impl DerivedPlan {
    pub(crate) fn compile(
        file: &File,
        recipe: &DerivedRecipe,
        registry: &DerivedRegistry,
    ) -> Result<Self> {
        recipe.validate_path_syntax()?;
        let handler = registry.get(recipe.operation_id())?;
        let info = file.dataset_info(recipe.source())?;
        let context = DerivedContext {
            file,
            source: recipe.source(),
            source_shape: &info.shape,
            source_numeric: info.numeric,
        };
        let output = handler.validate(&context, recipe.arguments())?;
        if output.shape.iter().any(|&size| size == 0) {
            return Err(error("Derived operation produced an empty shape"));
        }
        let expected_axes = output.axes.output_length(info.shape.len())?;
        if output.shape.len() != expected_axes {
            return Err(error(
                "Derived operation produced a shape inconsistent with its axes",
            ));
        }
        if let DerivedAxisLayout::ReplaceLeading { length, .. } = output.axes {
            if output.shape.first() != Some(&length) {
                return Err(error(
                    "Derived operation channel axis does not match its output shape",
                ));
            }
        }
        if output.shared_spatial_coordinates {
            context.require_shared_spatial_coordinates(recipe.source())?;
        }
        Ok(Self {
            recipe: recipe.clone(),
            handler,
            output,
            source_shape: info.shape,
            source_numeric: info.numeric,
        })
    }

    pub fn recipe(&self) -> &DerivedRecipe {
        &self.recipe
    }

    pub fn shape(&self) -> &[usize] {
        &self.output.shape
    }

    pub fn semantics(&self) -> DerivedSemantics {
        self.output.semantics
    }

    pub fn label(&self) -> String {
        self.handler.label(self.recipe.arguments())
    }

    pub fn component_count(&self) -> Result<usize> {
        match self.output.semantics {
            DerivedSemantics::Scalar => Ok(1),
            DerivedSemantics::Rgb => self
                .output
                .shape
                .first()
                .copied()
                .filter(|&count| count > 0)
                .ok_or_else(|| error("Derived channel dataset has no channel axis")),
        }
    }

    pub fn region(&self, file: &File, start: &[usize], count: &[usize]) -> Result<Region> {
        validate_region_bounds(&self.output.shape, start, count)?;
        self.handler
            .read_region(&self.context(file), self.recipe.arguments(), start, count)
    }

    pub fn component_region(
        &self,
        file: &File,
        component: usize,
        start: &[usize],
        count: &[usize],
    ) -> Result<Region> {
        match self.output.semantics {
            DerivedSemantics::Scalar => {
                if component != 0 {
                    return Err(error("Derived dataset has only one component"));
                }
                self.region(file, start, count)
            }
            DerivedSemantics::Rgb => {
                let channel_count = self.component_count()?;
                if component >= channel_count || self.output.shape.len() < 2 {
                    return Err(error("Invalid derived channel"));
                }
                validate_region_bounds(&self.output.shape[1..], start, count)?;
                self.handler.read_channel(
                    &self.context(file),
                    self.recipe.arguments(),
                    component,
                    start,
                    count,
                )
            }
        }
    }

    pub(crate) fn attributes(&self, file: &File) -> Result<Vec<AttributeValue>> {
        let context = self.context(file);
        let mut attributes = file.attributes(self.recipe.source())?;
        attributes.retain(|attribute| {
            matches!(
                attribute.name.as_str(),
                "coordinates" | "crs" | "grid_mapping"
            )
        });
        for attribute in &mut attributes {
            if attribute.name == "grid_mapping" {
                if let Ok(resolved) =
                    cf::resolve_reference(self.recipe.source(), &attribute.value, |path| {
                        file.dataset_info(path).is_ok()
                    })
                {
                    attribute.value = resolved;
                }
            }
        }
        if let Some(geo) = file.geolocation(self.recipe.source())? {
            if geo.projected.is_none() {
                attributes.retain(|attribute| attribute.name != "coordinates");
                attributes.push(raster::attribute(
                    "coordinates",
                    format!("{} {}", geo.latitude, geo.longitude),
                ));
            }
        }
        attributes.push(raster::attribute("long_name", self.label()));
        attributes.push(raster::attribute(
            "source_dataset",
            self.recipe.source().to_owned(),
        ));
        attributes.push(raster::attribute(
            "derivation",
            "Read-only in-memory recipe; source physical values; no interpolation".into(),
        ));
        attributes.extend(self.handler.attributes(&context, self.recipe.arguments())?);
        Ok(attributes)
    }

    pub(crate) fn derive_geolocation(
        &self,
        file: &File,
        mut geolocation: Option<Geolocation>,
    ) -> Result<Option<Geolocation>> {
        if self.output.shared_spatial_coordinates {
            if let Some(geo) = &geolocation {
                for path in [&geo.latitude, &geo.longitude]
                    .into_iter()
                    .filter(|path| !path.is_empty())
                {
                    if file.dataset_info(path)?.shape.len() > 2 {
                        return Err(error(
                            "Derived operations require shared spatial coordinates; band-varying coordinates are unsupported",
                        ));
                    }
                }
            }
        }
        let removed_axes = self
            .source_shape
            .len()
            .saturating_sub(self.output.shape.len());
        if removed_axes > 0 {
            if let Some(projected) = geolocation.as_mut().and_then(|geo| geo.projected.as_mut()) {
                projected.x_axis = projected
                    .x_axis
                    .checked_sub(removed_axes)
                    .ok_or_else(|| error("Derived operation cannot remove a spatial axis"))?;
                projected.y_axis = projected
                    .y_axis
                    .checked_sub(removed_axes)
                    .ok_or_else(|| error("Derived operation cannot remove a spatial axis"))?;
            }
        }
        Ok(geolocation)
    }

    pub(crate) fn transform_axis_names(&self, source: Vec<String>) -> Result<Vec<String>> {
        let names = match self.output.axes {
            DerivedAxisLayout::DropLeading => source.into_iter().skip(1).collect(),
            DerivedAxisLayout::ReplaceLeading { name, .. } => {
                let mut names = Vec::with_capacity(source.len());
                names.push(name.to_owned());
                names.extend(source.into_iter().skip(1));
                names
            }
        };
        if names.len() != self.output.shape.len() {
            return Err(error("Derived axes do not match the output shape"));
        }
        Ok(names)
    }

    pub(crate) fn transform_coordinate_axes(
        &self,
        source: Vec<CoordinateAxis>,
    ) -> Result<Vec<CoordinateAxis>> {
        let axes = match self.output.axes {
            DerivedAxisLayout::DropLeading => source.into_iter().skip(1).collect(),
            DerivedAxisLayout::ReplaceLeading { name, length } => {
                let mut axes = Vec::with_capacity(source.len());
                axes.push(CoordinateAxis {
                    name: name.to_owned(),
                    length,
                    variable: None,
                    units: None,
                    first: None,
                    last: None,
                });
                axes.extend(source.into_iter().skip(1));
                axes
            }
        };
        if axes.len() != self.output.shape.len() {
            return Err(error("Derived axes do not match the output shape"));
        }
        Ok(axes)
    }

    fn context<'a>(&'a self, file: &'a File) -> DerivedContext<'a> {
        DerivedContext {
            file,
            source: self.recipe.source(),
            source_shape: &self.source_shape,
            source_numeric: self.source_numeric,
        }
    }
}

fn validate_region_bounds(shape: &[usize], start: &[usize], count: &[usize]) -> Result<usize> {
    if start.len() != shape.len()
        || count.len() != shape.len()
        || count.contains(&0)
        || start
            .iter()
            .zip(count)
            .zip(shape)
            .any(|((&first, &length), &total)| first >= total || length > total - first)
    {
        return Err(error("Invalid derived region bounds"));
    }
    let total = count
        .iter()
        .try_fold(1_usize, |total, &length| total.checked_mul(length))
        .ok_or_else(|| error("Derived region size overflow"))?;
    if total > REGION_VALUE_LIMIT {
        return Err(error("Derived region exceeds the compiled region limit"));
    }
    Ok(total)
}

impl File {
    pub fn derived_views(&self) -> Vec<DerivedRecipe> {
        self.derived.clone()
    }

    /// Already discovered, configured RGB presentations involving this source,
    /// including the automatic three-band image fallback when applicable.
    /// Spatial compatibility was established during registration; choosing a
    /// presentation does not repeat discovery or read source samples. Explicit
    /// recipes outside the configured presets remain usable by canonical path.
    pub fn rgb_presentations(&self, source: &str, presets: &[RgbPreset]) -> Vec<DerivedRecipe> {
        let fallback = matches!(self.format, FileFormat::Envi | FileFormat::GeoTiff)
            .then(|| self.dataset_info(source).ok())
            .flatten()
            .filter(|info| info.numeric && info.shape.len() == 3 && info.shape[0] == 3)
            .map(|_| DerivedRecipe::rgb(source, [0, 1, 2]));
        self.derived
            .iter()
            .filter(|recipe| {
                fallback.as_ref() == Some(recipe)
                    || matches!(recipe.operation_id(), "rgb_named" | "rgb_product")
                        && presets.iter().any(|preset| {
                            recipe
                                .arguments()
                                .first()
                                .is_some_and(|label| label == preset.label())
                        })
            })
            .filter(|recipe| {
                recipe
                    .rgb_channels()
                    .is_some_and(|channels| channels.iter().any(|(path, _)| path == source))
            })
            .cloned()
            .collect()
    }

    pub fn derived_plan(&self, recipe: &DerivedRecipe) -> Result<DerivedPlan> {
        if let Some(plan) = self.derived_plan_cache.borrow().as_ref() {
            if plan.recipe() == recipe {
                return Ok((**plan).clone());
            }
        }
        let plan = DerivedPlan::compile(self, recipe, builtin_registry())?;
        *self.derived_plan_cache.borrow_mut() = Some(Arc::new(plan.clone()));
        Ok(plan)
    }

    /// Only recognize a recipe beneath an actual dataset. Native groups with
    /// similarly named children retain their ordinary file interpretation.
    pub fn derived_recipe(&self, path: &str) -> Option<DerivedRecipe> {
        let recipe = DerivedRecipe::from_path(path)?;
        let known_source = self
            .derived_plan_cache
            .borrow()
            .as_ref()
            .is_some_and(|plan| plan.recipe().source() == recipe.source());
        if !known_source {
            self.dataset_info(recipe.source()).ok()?;
        }
        Some(recipe)
    }

    /// Original cubes participating in a scalar source or registered RGB view.
    /// This deliberately does not infer registration from sibling names.
    pub fn spectrum_sources(&self, path: &str) -> Result<Vec<String>> {
        let Some(recipe) = self.derived_recipe(path) else {
            self.dataset_info(path)?;
            return Ok(vec![path.to_owned()]);
        };
        self.derived_plan(&recipe)?;
        let sources = match recipe.operation_id() {
            "rgb" | "rgb_named" => vec![recipe.source().to_owned()],
            "rgb_product" => rgb::decode_product_channels(&recipe.arguments()[1..])?
                .into_iter()
                .map(|(source, _)| source)
                .collect(),
            _ => {
                return Err(error(
                    "This derived operation does not identify a native spectrum",
                ))
            }
        };
        let mut unique = Vec::new();
        for source in sources {
            if !unique.contains(&source) {
                unique.push(source);
            }
        }
        Ok(unique)
    }

    pub fn derived_semantics(&self, path: &str) -> Option<DerivedSemantics> {
        self.derived_recipe(path)
            .and_then(|recipe| recipe.semantics())
    }

    pub fn derived_component_count(&self, path: &str) -> Result<usize> {
        let recipe = self
            .derived_recipe(path)
            .ok_or_else(|| error("Not a derived dataset"))?;
        self.derived_plan(&recipe)?.component_count()
    }

    pub fn derived_component_region(
        &self,
        path: &str,
        component: usize,
        start: &[usize],
        count: &[usize],
    ) -> Result<Region> {
        let recipe = self
            .derived_recipe(path)
            .ok_or_else(|| error("Not a derived dataset"))?;
        self.derived_plan(&recipe)?
            .component_region(self, component, start, count)
    }

    pub(crate) fn derived_geolocation(
        &self,
        plan: &DerivedPlan,
        geolocation: Option<Geolocation>,
    ) -> Result<Option<Geolocation>> {
        plan.derive_geolocation(self, geolocation)
    }

    /// Add just a recipe to this session's tree. Reopening its path can evaluate
    /// it without registration; workers do not need a materialized copy.
    pub fn add_derived_view(&mut self, recipe: DerivedRecipe) -> Result<String> {
        let plan = self.derived_plan(&recipe)?;
        let info = self.derived_info(&recipe)?;
        let path = recipe.path();
        fn entry_mut<'a>(entry: &'a mut Entry, path: &str) -> Option<&'a mut Entry> {
            if entry.path == path {
                return Some(entry);
            }
            entry
                .children
                .iter_mut()
                .find_map(|child| entry_mut(child, path))
        }
        let root_level = recipe.placed_at_root();
        let parent_path = if root_level {
            "/"
        } else {
            recipe.source().rsplit_once('/').map_or("/", |(parent, _)| {
                if parent.is_empty() {
                    "/"
                } else {
                    parent
                }
            })
        };
        let group_path = if root_level {
            format!("{MARKER}views")
        } else {
            format!("{}{}views", recipe.source(), MARKER)
        };
        if !self.derived_groups.contains(&group_path) && self.native_path_exists(&group_path) {
            return Err(error(format!(
                "Cannot add derived views: {group_path} is a native file object"
            )));
        }
        // Raster metadata groups are backend-owned virtual groups. A native
        // HDF5 group merely named 'Derived' must keep its original children.
        let raster_group = matches!(
            self.format,
            FileFormat::Enmap | FileFormat::Envi | FileFormat::GeoTiff
        )
        .then(|| format!("{parent_path}/derived"));
        let parent = entry_mut(&mut self.tree, parent_path)
            .ok_or_else(|| error("The source parent is outside the visible tree"))?;
        let existing = parent.children.iter().position(|entry| {
            matches!(entry.kind, Kind::Group)
                && if root_level {
                    entry.path == group_path
                } else {
                    self.derived_groups.contains(&entry.path)
                        || raster_group.as_deref() == Some(entry.path.as_str())
                }
        });
        let group_index = if let Some(index) = existing {
            index
        } else {
            self.derived_groups.insert(group_path.clone());
            parent.children.push(Entry {
                name: "Derived".into(),
                path: group_path,
                kind: Kind::Group,
                is_dimension_scale: false,
                children: Vec::new(),
            });
            parent.children.len() - 1
        };
        let group = &mut parent.children[group_index];
        if !group.children.iter().any(|entry| entry.path == path) {
            group.children.push(Entry {
                name: plan.label(),
                path: path.clone(),
                kind: Kind::Dataset {
                    shape: info.shape,
                    numeric: true,
                },
                is_dimension_scale: false,
                children: Vec::new(),
            });
        }
        if !self.derived.contains(&recipe) {
            self.derived.push(recipe);
        }
        Ok(path)
    }

    pub(crate) fn derived_info(&self, recipe: &DerivedRecipe) -> Result<DatasetInfo> {
        let plan = self.derived_plan(recipe)?;
        let shape = plan.shape().to_vec();
        let elements = shape
            .iter()
            .try_fold(1_u128, |total, &length| total.checked_mul(length as u128))
            .ok_or_else(|| error("Derived shape overflow"))?;
        Ok(DatasetInfo {
            shape,
            elements,
            byte_size: elements
                .checked_mul(8)
                .ok_or_else(|| error("Derived size overflow"))?,
            datatype: "float64".into(),
            numeric: true,
            storage_layout: "Virtual (on demand)".into(),
            chunk_shape: None,
            compression: "None".into(),
            stored_byte_size: Some(0),
        })
    }

    pub(crate) fn derived_region(
        &self,
        recipe: &DerivedRecipe,
        start: &[usize],
        count: &[usize],
    ) -> Result<Region> {
        let plan = self.derived_plan(recipe)?;
        plan.region(self, start, count)
    }

    pub(crate) fn derived_attributes(&self, recipe: &DerivedRecipe) -> Result<Vec<AttributeValue>> {
        let plan = self.derived_plan(recipe)?;
        plan.attributes(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct DoubleBandOperation;

    impl DerivedOperationHandler for DoubleBandOperation {
        fn id(&self) -> &'static str {
            "double_band"
        }

        fn arity(&self) -> usize {
            1
        }

        fn label(&self, arguments: &[String]) -> String {
            format!("Double band {}", arguments[0])
        }

        fn semantics(&self) -> DerivedSemantics {
            DerivedSemantics::Scalar
        }

        fn validate(
            &self,
            context: &DerivedContext<'_>,
            arguments: &[String],
        ) -> Result<DerivedOutput> {
            let [band] = decimal_arguments::<1>(arguments)?;
            context.require_band_cube()?;
            context.require_band(band)?;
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
            _count: &[usize],
        ) -> Result<Region> {
            let [band] = decimal_arguments::<1>(arguments)?;
            let count = [_count[0], _count[1]];
            let region =
                context.read_band_from(context.source, band, [start[0], start[1]], count)?;
            let missing = region
                .values
                .iter()
                .zip(&region.missing)
                .map(|(value, missing)| *missing || !value.is_finite())
                .collect::<Vec<_>>();
            let data = region
                .values
                .into_iter()
                .zip(&missing)
                .map(|(value, missing)| if *missing { f64::NAN } else { value * 2.0 })
                .collect();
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
            Ok(Vec::new())
        }
    }

    static DOUBLE_BAND: DoubleBandOperation = DoubleBandOperation;

    #[test]
    fn registry_accepts_a_new_operation_without_changing_file_or_app_code() {
        let dir =
            std::env::temp_dir().join(format!("h5jive-derived-registry-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("cube.bsq");
        std::fs::write(
            dir.join("cube.hdr"),
            "ENVI\nsamples = 2\nlines = 1\nbands = 2\ndata type = 5\nbyte order = 0\n",
        )
        .unwrap();
        std::fs::write(
            &path,
            [1.0_f64, 2.0, 5.0, 7.0]
                .into_iter()
                .flat_map(f64::to_le_bytes)
                .collect::<Vec<_>>(),
        )
        .unwrap();
        let file = File::open(&path).unwrap();
        let mut registry = DerivedRegistry::empty();
        registry.register(&DOUBLE_BAND);
        let path = format!("/cube/data/@h5jive/double_band/1");
        let recipe = DerivedRecipe::from_path_in(&path, &registry).unwrap();
        let plan = DerivedPlan::compile(&file, &recipe, &registry).unwrap();
        assert_eq!(plan.shape(), [1, 2]);
        assert_eq!(plan.semantics(), DerivedSemantics::Scalar);
        let region = plan.region(&file, &[0, 0], &[1, 2]).unwrap();
        assert_eq!(region.data, [10.0, 14.0]);
        drop(file);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
