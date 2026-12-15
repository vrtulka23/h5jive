//! Reconcile retained CF links with the actual exported objects. Unsupported
//! dependency layouts fail before publication, rather than producing stale links.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

const LINKS: &[&str] = &[
    "coordinates",
    "bounds",
    "climatology",
    "grid_mapping",
    "ancillary_variables",
    "cell_measures",
    "formula_terms",
    "mesh",
    "geometry",
    "node_coordinates",
    "node_count",
    "part_node_count",
    "interior_ring",
    "quantization",
];

#[derive(Clone)]
struct Token {
    text: String,
    reference: bool,
    colon: bool,
}

fn tokens(attribute: &str, value: &str) -> Result<Vec<Token>, String> {
    let pairs = matches!(attribute, "cell_measures" | "formula_terms");
    let extended_mapping = attribute == "grid_mapping" && value.contains(':');
    let normalized = value.replace(':', ": ");
    let words = normalized.split_whitespace().collect::<Vec<_>>();
    if words.is_empty() {
        return Err(format!("CF {attribute} must not be empty"));
    }
    if pairs
        && (words.len() % 2 != 0
            || words
                .chunks_exact(2)
                .any(|p| !p[0].ends_with(':') || p[1].ends_with(':')))
    {
        return Err(format!("CF {attribute} requires label: variable pairs"));
    }
    if !pairs
        && !extended_mapping
        && !matches!(
            attribute,
            "coordinates" | "ancillary_variables" | "node_coordinates"
        )
        && words.len() != 1
    {
        return Err(format!("CF {attribute} must name one variable"));
    }
    if extended_mapping && !words[0].ends_with(':') {
        return Err(
            "Extended grid_mapping must start with a mapping variable followed by ':'".into(),
        );
    }
    Ok(words
        .into_iter()
        .enumerate()
        .map(|(index, word)| Token {
            text: word.trim_end_matches(':').to_owned(),
            reference: !pairs || index % 2 == 1,
            colon: word.ends_with(':'),
        })
        .collect())
}

fn canonical(path: &str) -> String {
    format!("/{}", path.trim_start_matches('/'))
}
fn resolve(file: &netcdf::File, owner: &str, name: &str) -> Result<String, String> {
    crate::cf::resolve_reference(&canonical(owner), name, |p| {
        file.variable(p.trim_start_matches('/')).is_some()
    })
}
fn relative(owner: &str, target: &str) -> String {
    if owner.rsplit_once('/').map(|p| p.0) == target.rsplit_once('/').map(|p| p.0) {
        target.rsplit('/').next().unwrap().to_owned()
    } else {
        target.to_owned()
    }
}

/// Include related numeric fields when they fit the existing common-grid
/// writer. Other dependency shapes are diagnosed by reconciliation below.
pub(super) fn expand(request: &SubsetRequest) -> Result<SubsetRequest, String> {
    let mut expanded = request.clone();
    if request.mode == SubsetMode::Mosaic {
        return Ok(expanded);
    }
    let mut series_metadata = BTreeMap::new();
    for product in &request.products {
        let file = netcdf::open(product).map_err(err)?;
        let available = inspect_subset_product_with_rules(product, &request.geolocation_rules)?;
        let mut visited = BTreeSet::new();
        let mut index = 0;
        while index < expanded.variables.len() {
            let selected = expanded.variables[index].clone();
            index += 1;
            if !visited.insert(canonical(&selected.path)) {
                continue;
            }
            let variable = file.variable(&selected.path).ok_or_else(|| {
                format!(
                    "Dependency {} is missing in {}",
                    selected.path,
                    display_path(product)
                )
            })?;
            if request.mode == SubsetMode::TimeSeries {
                for &attribute in LINKS {
                    let value = variable
                        .attribute_value(attribute)
                        .transpose()
                        .map_err(err)?;
                    let key = (selected.path.clone(), attribute.to_owned());
                    let text = format!("{value:?}");
                    if series_metadata
                        .get(&key)
                        .is_some_and(|expected| expected != &text)
                    {
                        return Err(format!("Combined series has different CF {attribute} relationships for {}; use native exports for differing layouts", selected.path));
                    }
                    series_metadata.insert(key, text);
                    if attribute == "grid_mapping" {
                        if let Some(Attr::Str(value)) = value {
                            for token in tokens(attribute, &value)?
                                .into_iter()
                                .filter(|t| t.reference && (t.colon || !value.contains(':')))
                            {
                                let path = resolve(&file, &selected.path, &token.text)?;
                                let crs = file
                                    .variable(path.trim_start_matches('/'))
                                    .ok_or("CRS variable missing")?;
                                let mut attrs = crs
                                    .attributes()
                                    .filter(|a| {
                                        !matches!(
                                            a.name(),
                                            "_FillValue" | "long_name" | "comment" | "history"
                                        )
                                    })
                                    .filter(|a| {
                                        a.name() != "standard_name"
                                            || !a.value().is_ok_and(|value| {
                                                attribute_has_placeholder_standard_name(&value)
                                            })
                                    })
                                    .map(|a| {
                                        Ok((
                                            a.name().to_owned(),
                                            format!("{:?}", a.value().map_err(err)?),
                                        ))
                                    })
                                    .collect::<Result<Vec<_>, String>>()?;
                                attrs.sort();
                                let key = (path, "CRS definition".into());
                                let text = format!("{attrs:?}");
                                if series_metadata
                                    .get(&key)
                                    .is_some_and(|expected| expected != &text)
                                {
                                    return Err("Combined series has different CRS grid_mapping definitions; no output was published".into());
                                }
                                series_metadata.insert(key, text);
                            }
                        }
                    }
                }
            }
            for name in ["ancillary_variables", "cell_measures"] {
                let Some(value) = variable.attribute_value(name) else {
                    continue;
                };
                let Attr::Str(value) = value.map_err(err)? else {
                    return Err(format!("{name} on {} must be text", selected.path));
                };
                for token in tokens(name, &value)?.into_iter().filter(|t| t.reference) {
                    let path = resolve(&file, &selected.path, &token.text)?;
                    if expanded
                        .variables
                        .iter()
                        .any(|v| canonical(&v.path) == path)
                    {
                        continue;
                    }
                    if let Some(dependency) = available
                        .iter()
                        .find(|v| canonical(&v.path) == path && v.shape == selected.shape)
                    {
                        expanded.variables.push(dependency.clone());
                    }
                }
            }
        }
    }
    Ok(expanded)
}

pub(super) fn bindings(
    out: &netcdf::File,
    choices: &[SubsetVariable],
    geo: Option<&Geolocation>,
    prefix: &str,
    time: &str,
    native: bool,
) -> BTreeMap<String, String> {
    let first = &choices[0];
    let mut pairs = vec![
        (first.latitude.clone(), format!("{prefix}latitude")),
        (first.longitude.clone(), format!("{prefix}longitude")),
    ];
    if let Some(path) = &first.time {
        pairs.push((path.clone(), format!("{prefix}{time}")));
    }
    if let Some(geo) = geo {
        for (path, name) in [
            (geo.latitude_bounds.as_ref(), "latitude_bounds"),
            (geo.longitude_bounds.as_ref(), "longitude_bounds"),
            (
                geo.scan_direction.as_ref().map(|s| &s.path),
                "scan_direction",
            ),
        ] {
            if let Some(path) = path.filter(|p| !p.is_empty()) {
                pairs.push((path.clone(), format!("{prefix}{name}")));
            }
        }
    }
    for (index, variable) in choices.iter().enumerate() {
        let name = variable.path.rsplit('/').next().unwrap();
        let name = if native && ["latitude", "longitude", "time"].contains(&name) {
            format!("field_{index}_{name}")
        } else {
            name.to_owned()
        };
        pairs.push((variable.path.clone(), format!("{prefix}{name}")));
    }
    pairs
        .into_iter()
        .filter(|(_, target)| out.variable(target.trim_start_matches('/')).is_some())
        .map(|(source, target)| (canonical(&source), canonical(&target)))
        .collect()
}

/// Preserve scalar CRS / auxiliary coordinates, rewrite paths, and reject
/// unsupported retained array dependencies. A final audit checks dimensions.
pub(super) fn reconcile(
    out: &mut netcdf::FileMut,
    source: &netcdf::File,
    mut bindings: BTreeMap<String, String>,
    prefix: &str,
) -> Result<(), String> {
    let mut queue = bindings
        .iter()
        .map(|(a, b)| (a.clone(), b.clone()))
        .collect::<Vec<_>>();
    let mut index = 0;
    while index < queue.len() {
        let (source_path, target_path) = queue[index].clone();
        index += 1;
        let attributes = {
            let target = out
                .variable(target_path.trim_start_matches('/'))
                .ok_or("Exported variable missing")?;
            LINKS
                .iter()
                .filter_map(|&name| target.attribute_value(name).map(|value| (name, value)))
                .map(|(name, value)| match value.map_err(err)? {
                    Attr::Str(value) => Ok((name, value)),
                    _ => Err(format!("CF {name} on {target_path} must be text")),
                })
                .collect::<Result<Vec<_>, String>>()?
        };
        for (attribute, value) in attributes {
            let mut rewritten = Vec::new();
            for mut token in tokens(attribute, &value)? {
                if token.reference {
                    // Coordinates and footprint names are deliberately generated
                    // by the writers; their output links are already authoritative.
                    if matches!(attribute, "coordinates" | "bounds")
                        && resolve(out, &target_path, &token.text).is_ok()
                    {
                        rewritten.push(format!(
                            "{}{}",
                            token.text,
                            if token.colon { ":" } else { "" }
                        ));
                        continue;
                    }
                    let original = resolve(source, &source_path, &token.text)?;
                    let target = if let Some(target) = bindings.get(&original) {
                        target.clone()
                    } else {
                        let variable = source
                            .variable(original.trim_start_matches('/'))
                            .ok_or("Referenced source variable missing")?;
                        let unit_length_grid_mapping = attribute == "grid_mapping"
                            && !variable.dimensions().is_empty()
                            && variable
                                .dimensions()
                                .iter()
                                .all(|dimension| dimension.len() == 1);
                        if !variable.dimensions().is_empty() && !unit_length_grid_mapping {
                            return Err(format!("Cannot preserve CF {attribute} dependency {original}: its layout is outside this export's supported common-grid variables. No output was published."));
                        }
                        let base = original.rsplit('/').next().unwrap();
                        let mut name = format!("{prefix}{base}");
                        let mut suffix = 0;
                        while out.variable(name.trim_start_matches('/')).is_some() {
                            suffix += 1;
                            name = format!("{prefix}cf_dependency_{suffix}_{base}");
                        }
                        if attribute == "grid_mapping" {
                            if variable.attribute("grid_mapping_name").is_none() {
                                return Err(format!(
                                    "CRS dependency {original} has no grid_mapping_name"
                                ));
                            }
                            let mut target = out.add_variable::<i32>(&name, &[]).map_err(err)?;
                            for attr in variable.attributes().filter(|a| a.name() != "_FillValue") {
                                if attr.name() == "standard_name"
                                    && attr.value().is_ok_and(|value| {
                                        attribute_has_placeholder_standard_name(&value)
                                    })
                                {
                                    continue;
                                }
                                target
                                    .put_attribute(attr.name(), attr.value().map_err(err)?)
                                    .map_err(err)?;
                            }
                            target.put_value(0_i32, ()).map_err(err)?;
                        } else {
                            let values = physical_values(&variable, ..)?;
                            let mut target = out.add_variable::<f64>(&name, &[]).map_err(err)?;
                            copy_attrs(&variable, &mut target, &[])?;
                            target.put_values(&values, ..).map_err(err)?;
                        }
                        let name = canonical(&name);
                        bindings.insert(original.clone(), name.clone());
                        queue.push((original, name.clone()));
                        name
                    };
                    token.text = relative(&target_path, &target);
                }
                rewritten.push(format!(
                    "{}{}",
                    token.text,
                    if token.colon { ":" } else { "" }
                ));
            }
            out.variable_mut(target_path.trim_start_matches('/'))
                .ok_or("Exported variable missing")?
                .put_attribute(attribute, rewritten.join(" "))
                .map_err(err)?;
        }
    }
    Ok(())
}

/// Audit the completed file before its atomic publication. Relationships are
/// checked using real dimension IDs, so equal sizes do not mask wrong links.
pub(super) fn validate(path: &Path) -> Result<(), String> {
    let file = netcdf::open(path).map_err(err)?;
    let paths = all_variables(&file)?;
    let ids = crate::cf::dimensions::variable_dimensions(path, &paths)?;
    for path in &paths {
        let variable = file.variable(path).ok_or("Exported variable missing")?;
        let owner = canonical(path);
        for &attribute in LINKS {
            let Some(value) = variable.attribute_value(attribute) else {
                continue;
            };
            let Attr::Str(value) = value.map_err(err)? else {
                return Err(format!("CF {attribute} must be text"));
            };
            for token in tokens(attribute, &value)?
                .into_iter()
                .filter(|t| t.reference)
            {
                let target = resolve(&file, &owner, &token.text)?;
                let related = file
                    .variable(target.trim_start_matches('/'))
                    .ok_or("Exported dependency missing")?;
                let main_ids = &ids[&owner];
                let related_ids = &ids[&target];
                let compatible = if matches!(attribute, "bounds" | "climatology") {
                    let shape = variable
                        .dimensions()
                        .iter()
                        .map(|d| d.len())
                        .collect::<Vec<_>>();
                    let bounds = related
                        .dimensions()
                        .iter()
                        .map(|d| d.len())
                        .collect::<Vec<_>>();
                    crate::cf::bounds_shape_valid(&shape, &bounds)
                        && related_ids[..main_ids.len()] == *main_ids
                } else if attribute == "grid_mapping" && (token.colon || !value.contains(':')) {
                    related.attribute("grid_mapping_name").is_some()
                } else if matches!(
                    attribute,
                    "coordinates" | "ancillary_variables" | "cell_measures"
                ) || attribute == "grid_mapping"
                {
                    related_ids.iter().all(|id| main_ids.contains(id))
                } else {
                    true
                };
                if !compatible {
                    return Err(format!("CF {attribute} on {owner} references incompatible dimensions or metadata at {target}"));
                }
            }
        }
    }
    Ok(())
}
