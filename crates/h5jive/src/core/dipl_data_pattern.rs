//! DIPL rendering, parsing, and semantic comparison for data patterns.

use h5jive_data::{
    canonical_path, check_dipl_data_pattern_with_snt, display_path,
    extract_classic_netcdf_data_pattern, extract_dipl_data_pattern_with_snt, DataPatternAttribute,
    DataPatternCheck, DataPatternDataset, DataPatternDimension, DataPatternFlags,
    DataPatternFormat, DataPatternGroup, DataPatternOptions, DataPatternType, DataPatternValue,
    DiplDataPattern,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

const HEADER_VERSION: &str = "1";
const MAX_REPORTED_DIFFERENCES: usize = 200;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DataPatternProvenance {
    pub fields: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParsedDataPattern {
    pub pattern: DiplDataPattern,
    pub provenance: DataPatternProvenance,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataPatternDifference {
    pub path: String,
    pub message: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DataPatternComparison {
    pub differences: Vec<DataPatternDifference>,
    pub truncated: bool,
}

impl DataPatternComparison {
    pub fn matches(&self) -> bool {
        self.differences.is_empty()
    }
}

pub fn render_data_pattern(pattern: &DiplDataPattern, source: &Path) -> String {
    let mut output = provenance_header(source);
    output.push_str("\n__data_pattern\n");
    output.push_str(&format!("  schema_version uint64 = {HEADER_VERSION}\n"));
    output.push_str(&format!(
        "  format str = {}\n",
        format_string(pattern.format.label())
    ));
    output.push_str(&format!(
        "  include_dataset_values bool = {}\n",
        pattern.options.include_dataset_values
    ));
    output.push_str(&format!(
        "  include_attributes bool = {}\n",
        pattern.options.include_attributes
    ));
    output.push_str(&format!(
        "  include_attribute_values bool = {}\n",
        pattern.options.include_attribute_values
    ));
    output.push_str(&format!(
        "  include_dimensions bool = {}\n",
        pattern.options.include_dimensions
    ));
    output.push_str(&format!(
        "  include_unlimited_dimensions bool = {}\n",
        pattern.options.include_unlimited_dimensions
    ));
    output.push_str(&format!(
        "  max_dataset_values uint64 = {}\n",
        pattern.options.max_dataset_values
    ));
    output.push_str(&format!(
        "  max_attribute_values uint64 = {}\n",
        pattern.options.max_attribute_values
    ));
    output.push('\n');
    render_flat_group_body(
        &pattern.root,
        &mut output,
        "",
        &[],
        pattern.options.include_unlimited_dimensions,
    );
    output
}

fn provenance_header(source: &Path) -> String {
    let source = canonical_path(source);
    let modified = std::fs::metadata(&source)
        .and_then(|metadata| metadata.modified())
        .ok()
        .map(format_utc)
        .unwrap_or_else(|| "unavailable".into());
    let mut output = String::new();
    output.push_str("?title \"H5Jive DIPL data pattern\"\n");
    output.push_str("?authors \"H5Jive\"\n");
    output.push_str(&format!(
        "?created {}\n",
        format_string(&format_utc(SystemTime::now()))
    ));
    output.push_str(&format!("?modified {}\n", format_string(&modified)));
    output.push_str(&format!(
        "?version {}\n",
        format_string(env!("CARGO_PKG_VERSION"))
    ));
    output.push_str(&format!("?url {}\n", format_string(&display_path(&source))));
    output
}

pub fn extract_data_pattern_document(
    path: &Path,
    options: DataPatternOptions,
) -> Result<String, String> {
    match extract_dipl_data_pattern_with_snt(path, options) {
        Ok(document) => Ok(with_h5jive_provenance(&document, path)),
        Err(snt_error) => match extract_classic_netcdf_data_pattern(path, options) {
            Ok(pattern) => Ok(render_data_pattern(&pattern, path)),
            Err(_) => Err(snt_error),
        },
    }
}

fn with_h5jive_provenance(document: &str, source: &Path) -> String {
    let body = document
        .split_inclusive('\n')
        .skip_while(|line| {
            let trimmed = line.trim();
            trimmed.is_empty() || trimmed.starts_with('?')
        })
        .collect::<String>();
    let mut output = provenance_header(source);
    output.push('\n');
    output.push_str(&body);
    output
}

#[derive(Default)]
struct HeaderState {
    provenance: DataPatternProvenance,
    version: Option<String>,
    format: Option<DataPatternFormat>,
    include_dataset_values: Option<bool>,
    include_attributes: Option<bool>,
    include_attribute_values: Option<bool>,
    include_dimensions: Option<bool>,
    include_unlimited_dimensions: Option<bool>,
    max_dataset_values: Option<usize>,
    max_attribute_values: Option<usize>,
}

impl HeaderState {
    fn parse_provenance(&mut self, text: &str) -> Result<(), String> {
        let (key, raw) = text
            .split_once(' ')
            .ok_or_else(|| format!("Metadata `{text}` is missing its value"))?;
        let value = parse_string(raw.trim())?;
        self.provenance
            .fields
            .insert(key.trim_start_matches('?').to_owned(), value);
        Ok(())
    }
}

fn take_data_pattern_header(
    nodes: &mut Vec<ParsedNode>,
    header: &mut HeaderState,
) -> Result<(), String> {
    let mut indices = nodes
        .iter()
        .enumerate()
        .filter_map(|(index, node)| (node.name == "__data_pattern").then_some(index));
    let Some(index) = indices.next() else {
        return Ok(());
    };
    if let Some(second) = indices.next() {
        return Err(format!(
            "Line {}: duplicate __data_pattern header; the first is on line {}",
            nodes[second].line_number, nodes[index].line_number
        ));
    }
    let node = nodes.remove(index);
    if !matches!(node.kind, ParsedNodeKind::Group) {
        return Err(format!(
            "Line {}: __data_pattern must be a group",
            node.line_number
        ));
    }
    let mut seen = BTreeSet::new();
    for child in node.children {
        if !seen.insert(child.name.clone()) {
            return Err(format!(
                "Line {}: duplicate __data_pattern field `{}`",
                child.line_number, child.name
            ));
        }
        if !child.children.is_empty() {
            return Err(format!(
                "Line {}: __data_pattern field `{}` cannot have children",
                child.line_number, child.name
            ));
        }
        let ParsedNodeKind::Value {
            shape: DeclaredShape::Scalar,
            value: ParsedValue::Scalar(value),
            ..
        } = &child.kind
        else {
            return Err(format!(
                "Line {}: __data_pattern field `{}` must be a scalar value",
                child.line_number, child.name
            ));
        };
        match child.name.as_str() {
            "schema_version" => match value {
                DataPatternValue::U64(version) => header.version = Some(version.to_string()),
                _ => {
                    return Err(format!(
                        "Line {}: __data_pattern.schema_version must be uint64",
                        child.line_number
                    ))
                }
            },
            "format" => match value {
                DataPatternValue::Str(format) => {
                    header.format =
                        Some(DataPatternFormat::from_label(format).ok_or_else(|| {
                            format!(
                                "Line {}: unknown data pattern format `{format}`",
                                child.line_number
                            )
                        })?)
                }
                _ => {
                    return Err(format!(
                        "Line {}: __data_pattern.format must be str",
                        child.line_number
                    ))
                }
            },
            "include_dataset_values" => {
                let DataPatternValue::Bool(value) = value else {
                    return Err(format!(
                        "Line {}: __data_pattern.include_dataset_values must be bool",
                        child.line_number
                    ));
                };
                header.include_dataset_values = Some(*value);
            }
            "include_attributes" => {
                let DataPatternValue::Bool(value) = value else {
                    return Err(format!(
                        "Line {}: __data_pattern.include_attributes must be bool",
                        child.line_number
                    ));
                };
                header.include_attributes = Some(*value);
            }
            "include_attribute_values" => {
                let DataPatternValue::Bool(value) = value else {
                    return Err(format!(
                        "Line {}: __data_pattern.include_attribute_values must be bool",
                        child.line_number
                    ));
                };
                header.include_attribute_values = Some(*value);
            }
            "include_dimensions" => {
                let DataPatternValue::Bool(value) = value else {
                    return Err(format!(
                        "Line {}: __data_pattern.include_dimensions must be bool",
                        child.line_number
                    ));
                };
                header.include_dimensions = Some(*value);
            }
            "include_unlimited_dimensions" => {
                let DataPatternValue::Bool(value) = value else {
                    return Err(format!(
                        "Line {}: __data_pattern.include_unlimited_dimensions must be bool",
                        child.line_number
                    ));
                };
                header.include_unlimited_dimensions = Some(*value);
            }
            "max_dataset_values" => {
                let DataPatternValue::U64(value) = value else {
                    return Err(format!(
                        "Line {}: __data_pattern.max_dataset_values must be uint64",
                        child.line_number
                    ));
                };
                header.max_dataset_values = Some(usize::try_from(*value).map_err(|_| {
                    format!(
                        "Line {}: __data_pattern.max_dataset_values exceeds this platform",
                        child.line_number
                    )
                })?);
            }
            "max_attribute_values" => {
                let DataPatternValue::U64(value) = value else {
                    return Err(format!(
                        "Line {}: __data_pattern.max_attribute_values must be uint64",
                        child.line_number
                    ));
                };
                header.max_attribute_values = Some(usize::try_from(*value).map_err(|_| {
                    format!(
                        "Line {}: __data_pattern.max_attribute_values exceeds this platform",
                        child.line_number
                    )
                })?);
            }
            _ => {
                return Err(format!(
                    "Line {}: unknown __data_pattern field `{}`",
                    child.line_number, child.name
                ))
            }
        }
    }
    Ok(())
}

pub fn parse_data_pattern(source: &str) -> Result<ParsedDataPattern, String> {
    let mut header = HeaderState::default();
    let mut nodes = Vec::new();
    for (index, raw) in source.lines().enumerate() {
        let line_number = index + 1;
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with('#') {
            continue;
        }
        let indent = raw.len() - raw.trim_start_matches(' ').len();
        if raw[..indent].contains('\t') || raw[indent..].starts_with('\t') {
            return Err(format!(
                "Line {line_number}: tabs are not valid DIPL indentation"
            ));
        }
        if indent % 2 != 0 {
            return Err(format!(
                "Line {line_number}: data pattern indentation must use multiples of two spaces"
            ));
        }
        if indent == 0 && nodes.is_empty() && trimmed.starts_with('?') {
            header
                .parse_provenance(trimmed)
                .map_err(|error| format!("Line {line_number}: {error}"))?;
            continue;
        }
        nodes.push(RawLine {
            line_number,
            indent,
            text: raw.trim().to_owned(),
        });
    }
    let mut cursor = 0;
    let mut parsed = parse_block(&nodes, &mut cursor, 0)?;
    if cursor != nodes.len() {
        return Err(format!(
            "Line {}: unexpected indentation",
            nodes[cursor].line_number
        ));
    }
    take_data_pattern_header(&mut parsed, &mut header)?;
    let HeaderState {
        provenance,
        version,
        format,
        include_dataset_values,
        include_attributes,
        include_attribute_values,
        include_dimensions,
        include_unlimited_dimensions,
        max_dataset_values,
        max_attribute_values,
    } = header;
    let version = version.ok_or_else(|| {
        "The selected file is not an H5Jive DIPL data pattern (missing __data_pattern header)"
            .to_owned()
    })?;
    if version != HEADER_VERSION {
        return Err(format!(
            "Unsupported DIPL data pattern version {version}; expected {HEADER_VERSION}"
        ));
    }
    let options = DataPatternOptions {
        include_dataset_values: include_dataset_values
            .ok_or_else(|| "Data pattern header is missing include-dataset-values".to_owned())?,
        include_attributes: include_attributes
            .ok_or_else(|| "Data pattern header is missing include-attributes".to_owned())?,
        include_attribute_values: include_attribute_values
            .ok_or_else(|| "Data pattern header is missing include-attribute-values".to_owned())?,
        include_dimensions: include_dimensions
            .ok_or_else(|| "Data pattern header is missing include-dimensions".to_owned())?,
        include_unlimited_dimensions: include_unlimited_dimensions.unwrap_or(false),
        max_dataset_values: max_dataset_values
            .ok_or_else(|| "Data pattern header is missing max-dataset-values".to_owned())?,
        max_attribute_values: max_attribute_values
            .ok_or_else(|| "Data pattern header is missing max-attribute-values".to_owned())?,
    };
    let format = format.ok_or_else(|| "Data pattern header is missing format".to_owned())?;
    let root = parsed_group(&parsed, options, format, "/", FlagTarget::Root)?;
    Ok(ParsedDataPattern {
        pattern: DiplDataPattern {
            format,
            options,
            root,
        },
        provenance,
    })
}

pub fn compare_data_pattern(
    expected: &DiplDataPattern,
    actual: &DiplDataPattern,
) -> DataPatternComparison {
    let mut comparison = DataPatternComparison::default();
    if expected.format != actual.format {
        comparison.push(
            "/",
            format!(
                "format differs: data pattern is {}, file is {}",
                expected.format.label(),
                actual.format.label()
            ),
        );
    }
    compare_groups(
        &expected.root,
        &actual.root,
        expected.options,
        "",
        &mut comparison,
    );
    comparison
}

pub fn compare_data_pattern_file(
    input: &Path,
    pattern: &Path,
) -> Result<DataPatternComparison, String> {
    match check_dipl_data_pattern_with_snt(input, pattern, MAX_REPORTED_DIFFERENCES) {
        Ok(check) => Ok(comparison_from_snt(check)),
        Err(snt_error) => {
            let source = match std::fs::read_to_string(pattern) {
                Ok(source) => source,
                Err(_) => return Err(snt_error),
            };
            let parsed = match parse_data_pattern(&source) {
                Ok(parsed) => parsed,
                Err(_) => return Err(snt_error),
            };
            let actual = match extract_classic_netcdf_data_pattern(input, parsed.pattern.options) {
                Ok(actual) => actual,
                Err(_) => return Err(snt_error),
            };
            Ok(compare_data_pattern(&parsed.pattern, &actual))
        }
    }
}

fn comparison_from_snt(check: DataPatternCheck) -> DataPatternComparison {
    DataPatternComparison {
        differences: check
            .differences
            .into_iter()
            .map(|difference| DataPatternDifference {
                path: normalize_snt_path(&difference.path),
                message: difference.message,
            })
            .collect(),
        truncated: check.truncated,
    }
}

fn normalize_snt_path(path: &str) -> String {
    if path.starts_with('/') {
        path.to_owned()
    } else {
        format!("/{path}")
    }
}

#[derive(Clone, Debug)]
struct RawLine {
    line_number: usize,
    indent: usize,
    text: String,
}

#[derive(Clone, Debug)]
struct ParsedNode {
    line_number: usize,
    name: String,
    path: Vec<String>,
    kind: ParsedNodeKind,
    children: Vec<ParsedNode>,
}

#[derive(Clone, Debug)]
enum ParsedNodeKind {
    Group,
    Tags(Vec<String>),
    Value {
        dtype: ParsedValueType,
        shape: DeclaredShape,
        value: ParsedValue,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FlagTarget {
    Root,
    Group,
    Dataset,
    Attribute,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ParsedValueType {
    Primitive(DataPatternType),
    Link,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum DeclaredShape {
    Scalar,
    Exact(Vec<u64>),
}

#[derive(Clone, Debug, PartialEq)]
enum ParsedValue {
    None,
    Scalar(DataPatternValue),
    Array(Vec<DataPatternValue>),
    Link(Vec<String>),
}

fn parse_block(
    lines: &[RawLine],
    cursor: &mut usize,
    indent: usize,
) -> Result<Vec<ParsedNode>, String> {
    let mut nodes = Vec::new();
    while *cursor < lines.len() {
        let line = &lines[*cursor];
        if line.indent < indent {
            break;
        }
        if line.indent > indent {
            return Err(format!(
                "Line {}: indentation jumps by more than one level",
                line.line_number
            ));
        }
        *cursor += 1;
        let mut node = parse_node_line(line)?;
        if *cursor < lines.len() && lines[*cursor].indent > indent {
            if lines[*cursor].indent != indent + 2 {
                return Err(format!(
                    "Line {}: indentation must increase by two spaces",
                    lines[*cursor].line_number
                ));
            }
            node.children = parse_block(lines, cursor, indent + 2)?;
        }
        if matches!(&node.kind, ParsedNodeKind::Tags(_)) && !node.children.is_empty() {
            return Err(format!(
                "Line {}: !tags cannot have child nodes",
                node.line_number
            ));
        }
        nodes.push(node);
    }
    Ok(nodes)
}

fn expand_parsed_paths(nodes: &[ParsedNode]) -> Result<Vec<ParsedNode>, String> {
    let mut expanded = Vec::new();
    for node in nodes {
        insert_parsed_node(&mut expanded, wrap_parsed_path(node.clone()))?;
    }
    Ok(expanded)
}

fn wrap_parsed_path(mut node: ParsedNode) -> ParsedNode {
    if node.path.len() <= 1 {
        return node;
    }
    let path = std::mem::take(&mut node.path);
    let leaf_name = path.last().cloned().unwrap_or_default();
    node.name = leaf_name.clone();
    node.path = vec![leaf_name];
    let mut current = node;
    for segment in path[..path.len() - 1].iter().rev() {
        current = ParsedNode {
            line_number: current.line_number,
            name: segment.clone(),
            path: vec![segment.clone()],
            kind: ParsedNodeKind::Group,
            children: vec![current],
        };
    }
    current
}

fn insert_parsed_node(nodes: &mut Vec<ParsedNode>, node: ParsedNode) -> Result<(), String> {
    let Some(existing) = nodes.iter_mut().find(|existing| existing.name == node.name) else {
        nodes.push(node);
        return Ok(());
    };
    match (&mut existing.kind, node.kind) {
        (ParsedNodeKind::Group, ParsedNodeKind::Group) => {
            existing.children.extend(node.children);
            Ok(())
        }
        _ => Err(format!(
            "Line {}: node `{}` conflicts with its declaration on line {}",
            node.line_number, node.name, existing.line_number
        )),
    }
}

fn parse_node_line(line: &RawLine) -> Result<ParsedNode, String> {
    let (name, remainder) = line
        .text
        .split_once(char::is_whitespace)
        .map_or((line.text.as_str(), ""), |(name, remainder)| {
            (name, remainder.trim())
        });
    if name.is_empty() {
        return Err(format!("Line {}: missing node name", line.line_number));
    }
    if name == "!tags" {
        return Ok(ParsedNode {
            line_number: line.line_number,
            name: name.to_owned(),
            path: vec![name.to_owned()],
            kind: ParsedNodeKind::Tags(
                parse_tags(remainder)
                    .map_err(|error| format!("Line {}: {error}", line.line_number))?,
            ),
            children: Vec::new(),
        });
    }
    let path = name
        .split('.')
        .map(|part| {
            if part.is_empty() {
                return Err(format!(
                    "Line {}: invalid empty node path segment",
                    line.line_number
                ));
            }
            decode_name(part).map_err(|error| format!("Line {}: {error}", line.line_number))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let name = path
        .last()
        .cloned()
        .ok_or_else(|| format!("Line {}: missing node name", line.line_number))?;
    if remainder.is_empty() {
        return Ok(ParsedNode {
            line_number: line.line_number,
            name,
            path,
            kind: ParsedNodeKind::Group,
            children: Vec::new(),
        });
    }
    let (type_text, value_text) = remainder.split_once(" = ").ok_or_else(|| {
        format!(
            "Line {}: expected `name type = value` or a group declaration",
            line.line_number
        )
    })?;
    let (dtype, shape) = parse_type(type_text.trim())
        .map_err(|error| format!("Line {}: {error}", line.line_number))?;
    let value = parse_value(dtype, shape.clone(), value_text.trim())
        .map_err(|error| format!("Line {}: {error}", line.line_number))?;
    Ok(ParsedNode {
        line_number: line.line_number,
        name,
        path,
        kind: ParsedNodeKind::Value {
            dtype,
            shape,
            value,
        },
        children: Vec::new(),
    })
}

fn parse_tags(text: &str) -> Result<Vec<String>, String> {
    if text.starts_with('[') {
        if !text.ends_with(']') {
            return Err("!tags array is missing its closing bracket".into());
        }
        split_array(&text[1..text.len() - 1])?
            .into_iter()
            .map(|tag| parse_string(&tag))
            .collect()
    } else if text.is_empty() {
        Err("!tags requires a tag name or an array of tag names".into())
    } else {
        Ok(vec![parse_string(text)?])
    }
}

fn parse_type(text: &str) -> Result<(ParsedValueType, DeclaredShape), String> {
    if text == "link" {
        return Ok((ParsedValueType::Link, DeclaredShape::Scalar));
    }
    let (type_name, shape_text) = if let Some(open) = text.find('[') {
        if !text.ends_with(']') {
            return Err(format!("Invalid DIPL type `{text}`"));
        }
        (&text[..open], Some(&text[open + 1..text.len() - 1]))
    } else {
        (text, None)
    };
    let dtype = DataPatternType::from_dipl_name(type_name)
        .map(|dtype| ParsedValueType::Primitive(dtype))
        .ok_or_else(|| format!("Unsupported data pattern datatype `{type_name}`"))?;
    let shape = match shape_text {
        None => DeclaredShape::Scalar,
        Some(shape) => {
            let dimensions = shape.split(',').map(str::trim).collect::<Vec<_>>();
            if dimensions.is_empty() || dimensions.iter().any(|dimension| dimension.is_empty()) {
                return Err(format!("Invalid DIPL shape `[{shape}]`"));
            }
            let values = dimensions
                .into_iter()
                .map(|dimension| {
                    dimension
                        .parse::<u64>()
                        .map_err(|_| format!("Invalid DIPL extent `{dimension}`"))
                })
                .collect::<Result<Vec<_>, _>>()?;
            DeclaredShape::Exact(values)
        }
    };
    Ok((dtype, shape))
}

fn parse_value(
    dtype: ParsedValueType,
    shape: DeclaredShape,
    text: &str,
) -> Result<ParsedValue, String> {
    if dtype == ParsedValueType::Link {
        let path = text
            .strip_prefix("{?")
            .and_then(|value| value.strip_suffix('}'))
            .ok_or_else(|| "A link value must use `{?absolute.path}`".to_owned())?;
        let parts = path
            .split('.')
            .map(decode_name)
            .collect::<Result<Vec<_>, _>>()?;
        if parts.is_empty() || parts.iter().any(String::is_empty) {
            return Err(format!("Invalid link target `{text}`"));
        }
        return Ok(ParsedValue::Link(parts));
    }
    let ParsedValueType::Primitive(dtype) = dtype else {
        unreachable!()
    };
    if text == "none" {
        return Ok(ParsedValue::None);
    }
    if text.starts_with('[') {
        if !text.ends_with(']') {
            return Err("Array value is missing its closing bracket".into());
        }
        let rank = match shape {
            DeclaredShape::Scalar => {
                return Err("A scalar declaration cannot contain an array value".into())
            }
            DeclaredShape::Exact(ref shape) => shape.len(),
        };
        let mut values = Vec::new();
        parse_nested_array(dtype, text, rank, &mut values)?;
        return Ok(ParsedValue::Array(values));
    }
    let value = parse_scalar(dtype, text)?;
    if !matches!(shape, DeclaredShape::Scalar) {
        return Err("An array declaration must use `none` or an array value".into());
    }
    Ok(ParsedValue::Scalar(value))
}

fn parse_nested_array(
    dtype: DataPatternType,
    text: &str,
    rank: usize,
    values: &mut Vec<DataPatternValue>,
) -> Result<(), String> {
    if rank == 0 {
        return Err("Array rank must be at least one".into());
    }
    let body = text
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
        .ok_or_else(|| "Array value must use [value, ...] syntax".to_owned())?;
    for value in split_array(body)? {
        if rank == 1 {
            if value.starts_with('[') {
                return Err("Array value has more dimensions than its declaration".into());
            }
            values.push(parse_scalar(dtype, &value)?);
        } else {
            parse_nested_array(dtype, &value, rank - 1, values)?;
        }
    }
    Ok(())
}

fn split_array(body: &str) -> Result<Vec<String>, String> {
    if body.trim().is_empty() {
        return Ok(Vec::new());
    }
    let mut values = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut escaped = false;
    let mut brackets = 0_usize;
    for character in body.chars() {
        if escaped {
            current.push(character);
            escaped = false;
            continue;
        }
        if quoted && character == '\\' {
            current.push(character);
            escaped = true;
            continue;
        }
        match character {
            '"' => {
                quoted = !quoted;
                current.push(character);
            }
            ',' if !quoted => {
                if brackets == 0 {
                    values.push(current.trim().to_owned());
                    current.clear();
                } else {
                    current.push(character);
                }
            }
            '[' if !quoted => {
                brackets += 1;
                current.push(character);
            }
            ']' if !quoted => {
                brackets = brackets
                    .checked_sub(1)
                    .ok_or_else(|| "Array value has an unexpected closing bracket".to_owned())?;
                current.push(character);
            }
            _ => current.push(character),
        }
    }
    if quoted {
        return Err("Unterminated string in array value".into());
    }
    if brackets != 0 {
        return Err("Array value has an unterminated nested array".into());
    }
    values.push(current.trim().to_owned());
    Ok(values)
}

fn parse_scalar(dtype: DataPatternType, text: &str) -> Result<DataPatternValue, String> {
    macro_rules! parse {
        ($ty:ty, $variant:ident) => {
            DataPatternValue::$variant(
                text.parse::<$ty>()
                    .map_err(|_| format!("`{text}` is not a valid {}", dtype.dipl_name()))?,
            )
        };
    }
    Ok(match dtype {
        DataPatternType::Bool => match text {
            "true" => DataPatternValue::Bool(true),
            "false" => DataPatternValue::Bool(false),
            _ => return Err(format!("`{text}` is not a valid bool")),
        },
        DataPatternType::I8 => parse!(i8, I8),
        DataPatternType::U8 => parse!(u8, U8),
        DataPatternType::I16 => parse!(i16, I16),
        DataPatternType::U16 => parse!(u16, U16),
        DataPatternType::I32 => parse!(i32, I32),
        DataPatternType::U32 => parse!(u32, U32),
        DataPatternType::I64 => parse!(i64, I64),
        DataPatternType::U64 => parse!(u64, U64),
        DataPatternType::F32 => parse!(f32, F32),
        DataPatternType::F64 => parse!(f64, F64),
        DataPatternType::Str => DataPatternValue::Str(parse_string(text)?),
    })
}

fn parse_string(text: &str) -> Result<String, String> {
    if !(text.starts_with('"') && text.ends_with('"') && text.len() >= 2) {
        return Err("String values must be double-quoted".into());
    }
    let mut result = String::new();
    let mut characters = text[1..text.len() - 1].chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            result.push(character);
            continue;
        }
        match characters.next() {
            Some('\\') => result.push('\\'),
            Some('"') => result.push('"'),
            Some('n') => result.push('\n'),
            Some('r') => result.push('\r'),
            Some('t') => result.push('\t'),
            Some('u') => {
                let mut code = 0_u32;
                for _ in 0..4 {
                    let digit = characters
                        .next()
                        .and_then(|character| character.to_digit(16))
                        .ok_or_else(|| "Invalid \\u escape in string".to_owned())?;
                    code = code * 16 + digit;
                }
                result.push(
                    char::from_u32(code)
                        .ok_or_else(|| "Invalid Unicode escape in string".to_owned())?,
                );
            }
            Some(character) => {
                return Err(format!("Unsupported string escape `\\{character}`"));
            }
            None => return Err("Unterminated string escape".into()),
        }
    }
    Ok(result)
}

fn apply_reserved_flag(
    flags: &mut DataPatternFlags,
    tag: &str,
    seen: &mut BTreeSet<String>,
    line_number: usize,
    target: FlagTarget,
    options: DataPatternOptions,
    format: DataPatternFormat,
) -> Result<(), String> {
    let slot = match tag {
        "optional" => &mut flags.optional,
        "required" => &mut flags.required,
        "allow-extra" => &mut flags.allow_extra,
        "ignore-value" => &mut flags.ignore_value,
        "ignore-attributes" => &mut flags.ignore_attributes,
        "ignore-dimensions" => &mut flags.ignore_dimensions,
        _ => return Ok(()),
    };
    if !seen.insert(tag.to_owned()) {
        return Err(format!(
            "Line {line_number}: duplicate matching flag `{tag}`"
        ));
    }
    *slot = true;
    validate_flag_applicability(*flags, target, options, format, line_number)
}

fn validate_flag_applicability(
    flags: DataPatternFlags,
    target: FlagTarget,
    options: DataPatternOptions,
    format: DataPatternFormat,
    line_number: usize,
) -> Result<(), String> {
    if flags.optional && flags.required {
        return Err(format!(
            "Line {line_number}: matching flags `optional` and `required` conflict"
        ));
    }
    if (flags.optional || flags.required) && target == FlagTarget::Root {
        return Err(format!(
            "Line {line_number}: the root group cannot be optional or required"
        ));
    }
    if flags.allow_extra && !matches!(target, FlagTarget::Root | FlagTarget::Group) {
        return Err(format!(
            "Line {line_number}: `allow-extra` applies only to a root or group node"
        ));
    }
    if flags.ignore_value && !matches!(target, FlagTarget::Dataset | FlagTarget::Attribute) {
        return Err(format!(
            "Line {line_number}: `ignore-value` applies only to a dataset or attribute"
        ));
    }
    if flags.ignore_value {
        let values_enabled = match target {
            FlagTarget::Dataset => options.include_dataset_values,
            FlagTarget::Attribute => options.include_attribute_values,
            FlagTarget::Root | FlagTarget::Group => false,
        };
        if !values_enabled {
            return Err(format!(
                "Line {line_number}: `ignore-value` is inapplicable because this value category is disabled in the data pattern header"
            ));
        }
    }
    if flags.ignore_attributes
        && !matches!(
            target,
            FlagTarget::Root | FlagTarget::Group | FlagTarget::Dataset
        )
    {
        return Err(format!(
            "Line {line_number}: `ignore-attributes` applies only to the root, a group, or a dataset"
        ));
    }
    if flags.ignore_attributes && !options.include_attributes {
        return Err(format!(
            "Line {line_number}: `ignore-attributes` is inapplicable because attributes are disabled in the data pattern header"
        ));
    }
    if flags.ignore_dimensions
        && !matches!(
            target,
            FlagTarget::Root | FlagTarget::Group | FlagTarget::Dataset
        )
    {
        return Err(format!(
            "Line {line_number}: `ignore-dimensions` applies only to the root, a group, or a dataset"
        ));
    }
    if flags.ignore_dimensions {
        if !options.include_dimensions {
            return Err(format!(
                "Line {line_number}: `ignore-dimensions` is inapplicable because dimensions are disabled in the data pattern header"
            ));
        }
        if !matches!(
            format,
            DataPatternFormat::Netcdf4 | DataPatternFormat::NetcdfClassic
        ) {
            return Err(format!(
                "Line {line_number}: `ignore-dimensions` applies only to NetCDF data patterns"
            ));
        }
    }
    Ok(())
}

fn parsed_tag_flags(
    node: &ParsedNode,
    target: FlagTarget,
    options: DataPatternOptions,
    format: DataPatternFormat,
) -> Result<DataPatternFlags, String> {
    let mut flags = DataPatternFlags::default();
    let mut seen = BTreeSet::new();
    apply_parsed_tags(
        &node.children,
        &mut flags,
        &mut seen,
        target,
        options,
        format,
    )?;
    Ok(flags)
}

fn apply_parsed_tags(
    children: &[ParsedNode],
    flags: &mut DataPatternFlags,
    seen: &mut BTreeSet<String>,
    target: FlagTarget,
    options: DataPatternOptions,
    format: DataPatternFormat,
) -> Result<(), String> {
    let mut directives = 0;
    for child in children {
        let ParsedNodeKind::Tags(tags) = &child.kind else {
            continue;
        };
        directives += 1;
        if directives > 1 {
            return Err(format!(
                "Line {}: a node may contain only one !tags directive",
                child.line_number
            ));
        }
        for tag in tags {
            apply_reserved_flag(flags, tag, seen, child.line_number, target, options, format)?;
        }
    }
    Ok(())
}

fn parsed_group_flags(
    nodes: &[ParsedNode],
    target: FlagTarget,
    options: DataPatternOptions,
    format: DataPatternFormat,
) -> Result<DataPatternFlags, String> {
    let mut flags = DataPatternFlags::default();
    let mut seen = BTreeSet::new();
    apply_parsed_tags(nodes, &mut flags, &mut seen, target, options, format)?;

    let mut flag_nodes = 0;
    for node in nodes.iter().filter(|node| node.name == "__flags") {
        flag_nodes += 1;
        if flag_nodes > 1 {
            return Err(format!(
                "Line {}: a group may contain only one __flags node",
                node.line_number
            ));
        }
        if !matches!(&node.kind, ParsedNodeKind::Group) {
            return Err(format!(
                "Line {}: __flags must be a group",
                node.line_number
            ));
        }
        let mut names = BTreeSet::new();
        for child in &node.children {
            let ParsedNodeKind::Value {
                dtype: ParsedValueType::Primitive(DataPatternType::Bool),
                shape: DeclaredShape::Scalar,
                value: ParsedValue::Scalar(DataPatternValue::Bool(value)),
            } = &child.kind
            else {
                return Err(format!(
                    "Line {}: __flags child `{}` must be a bool scalar",
                    child.line_number, child.name
                ));
            };
            if !names.insert(child.name.clone()) {
                return Err(format!(
                    "Line {}: duplicate __flags entry `{}`",
                    child.line_number, child.name
                ));
            }
            if !matches!(
                child.name.as_str(),
                "optional"
                    | "required"
                    | "allow-extra"
                    | "ignore-value"
                    | "ignore-attributes"
                    | "ignore-dimensions"
            ) {
                return Err(format!(
                    "Line {}: unknown __flags entry `{}`",
                    child.line_number, child.name
                ));
            }
            if *value {
                apply_reserved_flag(
                    &mut flags,
                    &child.name,
                    &mut seen,
                    child.line_number,
                    target,
                    options,
                    format,
                )?;
            }
        }
    }
    Ok(flags)
}

fn parsed_group(
    nodes: &[ParsedNode],
    options: DataPatternOptions,
    format: DataPatternFormat,
    path: &str,
    target: FlagTarget,
) -> Result<DataPatternGroup, String> {
    let expanded = expand_parsed_paths(nodes)?;
    let mut group = DataPatternGroup {
        flags: parsed_group_flags(&expanded, target, options, format)?,
        ..DataPatternGroup::default()
    };
    let mut seen = BTreeSet::new();
    for node in &expanded {
        if matches!(&node.kind, ParsedNodeKind::Tags(_)) || node.name == "__flags" {
            continue;
        }
        if !seen.insert(node.name.clone()) {
            return Err(format!(
                "Line {}: duplicate node `{}` under {}",
                node.line_number, node.name, path
            ));
        }
        match node.name.as_str() {
            "__attrs" => {
                if !options.include_attributes {
                    return Err(format!(
                        "Line {}: data pattern contains __attrs while attributes are disabled",
                        node.line_number
                    ));
                }
                group.attributes = parsed_attributes(node, options, format)?;
            }
            "__dims" => {
                if options.include_dimensions {
                    group.dimensions =
                        parsed_dimensions(node, options.include_unlimited_dimensions)?;
                }
            }
            _ if node.name.starts_with("__") => {
                return Err(format!(
                    "Line {}: unknown reserved node `{}`",
                    node.line_number, node.name
                ));
            }
            _ => match node.kind {
                ParsedNodeKind::Group => group.groups.push(h5jive_data::DataPatternGroupNode {
                    name: node.name.clone(),
                    group: parsed_group(
                        &node.children,
                        options,
                        format,
                        &join_path(path, &node.name),
                        FlagTarget::Group,
                    )?,
                }),
                ParsedNodeKind::Value { .. } => group
                    .datasets
                    .push(parsed_dataset(node, options, format, path)?),
                ParsedNodeKind::Tags(_) => unreachable!(),
            },
        }
    }
    Ok(group)
}

fn parsed_dataset(
    node: &ParsedNode,
    options: DataPatternOptions,
    format: DataPatternFormat,
    parent_path: &str,
) -> Result<DataPatternDataset, String> {
    let ParsedNodeKind::Value { dtype, .. } = &node.kind else {
        unreachable!()
    };
    let ParsedValueType::Primitive(dtype) = dtype else {
        return Err(format!(
            "Line {}: a dataset cannot be a link",
            node.line_number
        ));
    };
    let (shape, value) = parsed_value_parts(node, options.include_dataset_values)?;
    let path = join_path(parent_path, &node.name);
    let mut dataset = DataPatternDataset {
        name: node.name.clone(),
        dtype: *dtype,
        shape,
        value,
        dimensions: Vec::new(),
        attributes: Vec::new(),
        flags: parsed_tag_flags(node, FlagTarget::Dataset, options, format)?,
    };
    for child in &node.children {
        match child.name.as_str() {
            "!tags" => {}
            "__attrs" => {
                if !options.include_attributes {
                    return Err(format!(
                        "Line {}: dataset {} contains __attrs while attributes are disabled",
                        child.line_number, path
                    ));
                }
                dataset.attributes = parsed_attributes(child, options, format)?;
            }
            "__dims" => {
                if options.include_dimensions {
                    dataset.dimensions = parsed_dimension_links(child)?;
                }
            }
            _ => {
                return Err(format!(
                    "Line {}: unsupported child `{}` under dataset {}",
                    child.line_number, child.name, path
                ))
            }
        }
    }
    Ok(dataset)
}

fn parsed_attributes(
    node: &ParsedNode,
    options: DataPatternOptions,
    format: DataPatternFormat,
) -> Result<Vec<DataPatternAttribute>, String> {
    let mut attributes = Vec::new();
    let mut names = BTreeSet::new();
    for child in &node.children {
        if !names.insert(child.name.clone()) {
            return Err(format!(
                "Line {}: duplicate attribute `{}`",
                child.line_number, child.name
            ));
        }
        let ParsedNodeKind::Value { dtype, .. } = &child.kind else {
            return Err(format!(
                "Line {}: attribute `{}` must have a type and value",
                child.line_number, child.name
            ));
        };
        let ParsedValueType::Primitive(dtype) = dtype else {
            return Err(format!(
                "Line {}: attribute `{}` cannot be a link",
                child.line_number, child.name
            ));
        };
        let (shape, value) = parsed_value_parts(child, options.include_attribute_values)?;
        for grandchild in &child.children {
            if grandchild.name != "!tags" {
                return Err(format!(
                    "Line {}: unsupported child `{}` under attribute `{}`",
                    grandchild.line_number, grandchild.name, child.name
                ));
            }
        }
        attributes.push(DataPatternAttribute {
            name: child.name.clone(),
            dtype: *dtype,
            shape,
            value,
            flags: parsed_tag_flags(child, FlagTarget::Attribute, options, format)?,
        });
    }
    Ok(attributes)
}

fn parsed_dimensions(
    node: &ParsedNode,
    include_unlimited_dimensions: bool,
) -> Result<Vec<DataPatternDimension>, String> {
    let mut dimensions = Vec::new();
    let mut names = BTreeSet::new();
    for child in &node.children {
        if !names.insert(child.name.clone()) {
            return Err(format!(
                "Line {}: duplicate dimension `{}`",
                child.line_number, child.name
            ));
        }
        let ParsedNodeKind::Value {
            dtype: ParsedValueType::Primitive(dtype),
            shape,
            value,
        } = &child.kind
        else {
            return Err(format!(
                "Line {}: dimension `{}` must be a uint64 value",
                child.line_number, child.name
            ));
        };
        if *dtype != DataPatternType::U64 || *shape != DeclaredShape::Scalar {
            return Err(format!(
                "Line {}: dimension `{}` must be a uint64 scalar",
                child.line_number, child.name
            ));
        }
        let ParsedValue::Scalar(DataPatternValue::U64(size)) = value else {
            return Err(format!(
                "Line {}: dimension `{}` must have a size value",
                child.line_number, child.name
            ));
        };
        let mut unlimited = false;
        for grandchild in &child.children {
            match grandchild.name.as_str() {
                "unlimited" => {
                    if !include_unlimited_dimensions {
                        return Err(format!(
                            "Line {}: dimension `{}`.unlimited is disabled in the data pattern header",
                            grandchild.line_number, child.name
                        ));
                    }
                    let ParsedNodeKind::Value {
                        dtype: ParsedValueType::Primitive(DataPatternType::Bool),
                        shape: DeclaredShape::Scalar,
                        value: ParsedValue::Scalar(DataPatternValue::Bool(value)),
                    } = &grandchild.kind
                    else {
                        return Err(format!(
                            "Line {}: dimension `{}`.unlimited must be a bool scalar",
                            grandchild.line_number, child.name
                        ));
                    };
                    unlimited = *value;
                }
                _ => {
                    return Err(format!(
                        "Line {}: unsupported child `{}` under dimension `{}`",
                        grandchild.line_number, grandchild.name, child.name
                    ))
                }
            }
        }
        dimensions.push(DataPatternDimension {
            name: child.name.clone(),
            size: *size,
            unlimited,
        });
    }
    Ok(dimensions)
}

fn parsed_dimension_links(node: &ParsedNode) -> Result<Vec<Vec<String>>, String> {
    let mut dimensions = Vec::new();
    for child in &node.children {
        let ParsedNodeKind::Value {
            dtype: ParsedValueType::Link,
            value: ParsedValue::Link(path),
            ..
        } = &child.kind
        else {
            return Err(format!(
                "Line {}: dataset dimension `{}` must be a link",
                child.line_number, child.name
            ));
        };
        if !matches!(child.children.as_slice(), []) {
            return Err(format!(
                "Line {}: dimension link `{}` cannot have children",
                child.line_number, child.name
            ));
        }
        dimensions.push(path.clone());
    }
    Ok(dimensions)
}

fn parsed_value_parts(
    node: &ParsedNode,
    include_values: bool,
) -> Result<(Vec<u64>, Option<Vec<DataPatternValue>>), String> {
    let ParsedNodeKind::Value { shape, value, .. } = &node.kind else {
        unreachable!()
    };
    let shape = match shape {
        DeclaredShape::Scalar => Vec::new(),
        DeclaredShape::Exact(shape) => shape.clone(),
    };
    let count = shape.iter().try_fold(1usize, |total, &extent| {
        let extent = usize::try_from(extent).map_err(|_| "shape extent is too large")?;
        total
            .checked_mul(extent)
            .ok_or_else(|| "shape element count overflows this platform".to_owned())
    })?;
    let value = match value {
        ParsedValue::None => None,
        ParsedValue::Scalar(value) if shape.is_empty() => Some(vec![value.clone()]),
        ParsedValue::Array(values) if values.len() == count => (count != 0).then(|| values.clone()),
        ParsedValue::Scalar(_) => {
            return Err(format!(
                "Line {}: scalar value does not match the declared array shape",
                node.line_number
            ))
        }
        ParsedValue::Array(values) => {
            return Err(format!(
                "Line {}: value has {} elements but the shape requires {count}",
                node.line_number,
                values.len()
            ))
        }
        ParsedValue::Link(_) => {
            return Err(format!(
                "Line {}: link values are not valid dataset or attribute values",
                node.line_number
            ))
        }
    };
    if value.is_some() && !include_values {
        return Err(format!(
            "Line {}: data pattern contains a value while that value category is disabled in its header",
            node.line_number
        ));
    }
    Ok((shape, value))
}

fn compare_groups(
    expected: &DataPatternGroup,
    actual: &DataPatternGroup,
    options: DataPatternOptions,
    path: &str,
    comparison: &mut DataPatternComparison,
) {
    if options.include_attributes && !expected.flags.ignore_attributes {
        compare_attributes(
            &expected.attributes,
            &actual.attributes,
            options,
            &join_path(path, "__attrs"),
            comparison,
        );
    }
    if options.include_dimensions && !expected.flags.ignore_dimensions {
        compare_dimensions(
            &expected.dimensions,
            &actual.dimensions,
            options.include_unlimited_dimensions,
            &join_path(path, "__dims"),
            comparison,
        );
    }
    let expected_groups = expected
        .groups
        .iter()
        .map(|node| (node.name.as_str(), &node.group))
        .collect::<BTreeMap<_, _>>();
    let actual_groups = actual
        .groups
        .iter()
        .map(|node| (node.name.as_str(), &node.group))
        .collect::<BTreeMap<_, _>>();
    for name in expected_groups.keys() {
        let group_path = join_path(path, name);
        if let Some(actual_group) = actual_groups.get(name) {
            compare_groups(
                expected_groups[name],
                actual_group,
                options,
                &group_path,
                comparison,
            );
        } else if !expected_groups[name].flags.optional {
            comparison.push(&group_path, "group is missing from the file");
        }
    }
    for name in actual_groups.keys() {
        if !expected_groups.contains_key(name) && !expected.flags.allow_extra {
            comparison.push(
                &join_path(path, name),
                "extra group is not present in the data pattern",
            );
        }
    }
    let expected_datasets = expected
        .datasets
        .iter()
        .map(|dataset| (dataset.name.as_str(), dataset))
        .collect::<BTreeMap<_, _>>();
    let actual_datasets = actual
        .datasets
        .iter()
        .map(|dataset| (dataset.name.as_str(), dataset))
        .collect::<BTreeMap<_, _>>();
    for name in expected_datasets.keys() {
        let dataset_path = join_path(path, name);
        if let Some(actual_dataset) = actual_datasets.get(name) {
            compare_dataset(
                expected_datasets[name],
                actual_dataset,
                options,
                &dataset_path,
                comparison,
            );
        } else if !expected_datasets[name].flags.optional {
            comparison.push(&dataset_path, "dataset is missing from the file");
        }
    }
    for name in actual_datasets.keys() {
        if !expected_datasets.contains_key(name) && !expected.flags.allow_extra {
            comparison.push(
                &join_path(path, name),
                "extra dataset is not present in the data pattern",
            );
        }
    }
}

fn compare_dataset(
    expected: &DataPatternDataset,
    actual: &DataPatternDataset,
    options: DataPatternOptions,
    path: &str,
    comparison: &mut DataPatternComparison,
) {
    if expected.dtype != actual.dtype {
        comparison.push(
            path,
            format!(
                "datatype differs: data pattern has {}, file has {}",
                expected.dtype.dipl_name(),
                actual.dtype.dipl_name()
            ),
        );
    }
    if expected.shape != actual.shape {
        comparison.push(
            path,
            format!(
                "shape differs: data pattern has {:?}, file has {:?}",
                expected.shape, actual.shape
            ),
        );
    }
    if options.include_dataset_values && !expected.flags.ignore_value {
        compare_values(&expected.value, &actual.value, path, comparison);
    }
    if options.include_dimensions
        && !expected.flags.ignore_dimensions
        && expected.dimensions != actual.dimensions
    {
        comparison.push(
            path,
            format!(
                "NetCDF dimension associations differ: data pattern has {:?}, file has {:?}",
                expected.dimensions, actual.dimensions
            ),
        );
    }
    if options.include_attributes && !expected.flags.ignore_attributes {
        compare_attributes(
            &expected.attributes,
            &actual.attributes,
            options,
            &join_path(path, "__attrs"),
            comparison,
        );
    }
}

fn compare_attributes(
    expected: &[DataPatternAttribute],
    actual: &[DataPatternAttribute],
    options: DataPatternOptions,
    path: &str,
    comparison: &mut DataPatternComparison,
) {
    let expected = expected
        .iter()
        .map(|attribute| (attribute.name.as_str(), attribute))
        .collect::<BTreeMap<_, _>>();
    let actual = actual
        .iter()
        .map(|attribute| (attribute.name.as_str(), attribute))
        .collect::<BTreeMap<_, _>>();
    for name in expected.keys() {
        let attribute_path = join_path(path, name);
        let Some(actual_attribute) = actual.get(name) else {
            if !expected[name].flags.optional {
                comparison.push(&attribute_path, "attribute is missing from the file");
            }
            continue;
        };
        let expected_attribute = expected[name];
        if expected_attribute.dtype != actual_attribute.dtype {
            comparison.push(
                &attribute_path,
                format!(
                    "attribute datatype differs: data pattern has {}, file has {}",
                    expected_attribute.dtype.dipl_name(),
                    actual_attribute.dtype.dipl_name()
                ),
            );
        }
        if expected_attribute.shape != actual_attribute.shape {
            comparison.push(
                &attribute_path,
                format!(
                    "attribute shape differs: data pattern has {:?}, file has {:?}",
                    expected_attribute.shape, actual_attribute.shape
                ),
            );
        }
        if options.include_attribute_values && !expected_attribute.flags.ignore_value {
            compare_values(
                &expected_attribute.value,
                &actual_attribute.value,
                &attribute_path,
                comparison,
            );
        }
    }
    for name in actual.keys() {
        if !expected.contains_key(name) {
            comparison.push(
                &join_path(path, name),
                "extra attribute is not present in the data pattern",
            );
        }
    }
}

fn compare_dimensions(
    expected: &[DataPatternDimension],
    actual: &[DataPatternDimension],
    include_unlimited_dimensions: bool,
    path: &str,
    comparison: &mut DataPatternComparison,
) {
    let expected = expected
        .iter()
        .map(|dimension| (dimension.name.as_str(), dimension))
        .collect::<BTreeMap<_, _>>();
    let actual = actual
        .iter()
        .map(|dimension| (dimension.name.as_str(), dimension))
        .collect::<BTreeMap<_, _>>();
    for name in expected.keys() {
        let dimension_path = join_path(path, name);
        let Some(actual_dimension) = actual.get(name) else {
            comparison.push(&dimension_path, "dimension is missing from the file");
            continue;
        };
        let expected_dimension = expected[name];
        if expected_dimension.size != actual_dimension.size {
            comparison.push(
                &dimension_path,
                format!(
                    "dimension length differs: data pattern has {}, file has {}",
                    expected_dimension.size, actual_dimension.size
                ),
            );
        }
        if include_unlimited_dimensions
            && expected_dimension.unlimited != actual_dimension.unlimited
        {
            comparison.push(
                &dimension_path,
                format!(
                    "dimension unlimited flag differs: data pattern has {}, file has {}",
                    expected_dimension.unlimited, actual_dimension.unlimited
                ),
            );
        }
    }
    for name in actual.keys() {
        if !expected.contains_key(name) {
            comparison.push(
                &join_path(path, name),
                "extra dimension is not present in the data pattern",
            );
        }
    }
}

fn compare_values(
    expected: &Option<Vec<DataPatternValue>>,
    actual: &Option<Vec<DataPatternValue>>,
    path: &str,
    comparison: &mut DataPatternComparison,
) {
    match (expected, actual) {
        (Some(expected), Some(actual)) if values_equal(expected, actual) => {}
        (Some(expected), Some(actual)) => {
            let index = expected
                .iter()
                .zip(actual)
                .position(|(left, right)| !value_equal(left, right));
            match index {
                Some(index) => comparison.push(
                    path,
                    format!(
                        "value differs at element {index}: data pattern has {}, file has {}",
                        format_value(&expected[index]),
                        format_value(&actual[index])
                    ),
                ),
                None => comparison.push(
                    path,
                    format!(
                        "value length differs: data pattern has {}, file has {}",
                        expected.len(),
                        actual.len()
                    ),
                ),
            }
        }
        (Some(_), None) => comparison.push(path, "value is missing from the extracted file"),
        (None, _) => {}
    }
}

fn values_equal(left: &[DataPatternValue], right: &[DataPatternValue]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .all(|(left, right)| value_equal(left, right))
}

fn value_equal(left: &DataPatternValue, right: &DataPatternValue) -> bool {
    match (left, right) {
        (DataPatternValue::F32(left), DataPatternValue::F32(right)) => {
            left.to_bits() == right.to_bits() || (left.is_nan() && right.is_nan())
        }
        (DataPatternValue::F64(left), DataPatternValue::F64(right)) => {
            left.to_bits() == right.to_bits() || (left.is_nan() && right.is_nan())
        }
        _ => left == right,
    }
}

impl DataPatternComparison {
    fn push(&mut self, path: &str, message: impl Into<String>) {
        if self.differences.len() < MAX_REPORTED_DIFFERENCES {
            self.differences.push(DataPatternDifference {
                path: if path.is_empty() {
                    "/".into()
                } else {
                    path.into()
                },
                message: message.into(),
            });
        } else {
            self.truncated = true;
        }
    }
}

fn render_flat_group_body(
    group: &DataPatternGroup,
    output: &mut String,
    indent: &str,
    path: &[String],
    include_unlimited_dimensions: bool,
) {
    render_group_flags(&group.flags, output, indent);
    if !group.attributes.is_empty() {
        render_attributes(&group.attributes, output, indent);
    }
    if !group.dimensions.is_empty() {
        render_dimensions(
            &group.dimensions,
            output,
            indent,
            include_unlimited_dimensions,
        );
    }
    for child in &group.groups {
        let mut child_path = path.to_vec();
        child_path.push(child.name.clone());
        output.push_str(&format!("{}\n", encode_path(&child_path)));
        render_flat_group_body(
            &child.group,
            output,
            "  ",
            &child_path,
            include_unlimited_dimensions,
        );
    }
    for dataset in &group.datasets {
        let mut dataset_path = path.to_vec();
        dataset_path.push(dataset.name.clone());
        render_dataset_named(&encode_path(&dataset_path), dataset, output, "");
    }
}

fn render_attributes(attributes: &[DataPatternAttribute], output: &mut String, indent: &str) {
    output.push_str(&format!("{indent}__attrs\n"));
    let child_indent = format!("{indent}  ");
    for attribute in attributes {
        render_value_node(
            &attribute.name,
            attribute.dtype,
            &attribute.shape,
            attribute.value.as_deref(),
            output,
            &child_indent,
            attribute.flags,
        );
    }
}

fn render_group_flags(flags: &DataPatternFlags, output: &mut String, indent: &str) {
    let names = flag_names(flags);
    if names.is_empty() {
        return;
    }
    output.push_str(&format!("{indent}__flags\n"));
    let child_indent = format!("{indent}  ");
    for name in names {
        output.push_str(&format!("{child_indent}{name} bool = true\n"));
    }
}

fn render_dimensions(
    dimensions: &[DataPatternDimension],
    output: &mut String,
    indent: &str,
    include_unlimited_dimensions: bool,
) {
    output.push_str(&format!("{indent}__dims\n"));
    let child_indent = format!("{indent}  ");
    for dimension in dimensions {
        output.push_str(&format!(
            "{child_indent}{} uint64 = {}\n",
            encode_name(&dimension.name),
            dimension.size
        ));
        if include_unlimited_dimensions && dimension.unlimited {
            output.push_str(&format!("{child_indent}  unlimited bool = true\n"));
        }
    }
}

fn render_dataset_named(
    name: &str,
    dataset: &DataPatternDataset,
    output: &mut String,
    indent: &str,
) {
    render_value_node_named(
        name,
        dataset.dtype,
        &dataset.shape,
        dataset.value.as_deref(),
        output,
        indent,
        dataset.flags,
    );
    let child_indent = format!("{indent}  ");
    if !dataset.dimensions.is_empty() {
        output.push_str(&format!("{child_indent}__dims\n"));
        for (index, target) in dataset.dimensions.iter().enumerate() {
            let target = target
                .iter()
                .map(|part| encode_name(part))
                .collect::<Vec<_>>()
                .join(".");
            output.push_str(&format!("{child_indent}  {index} link = {{?{target}}}\n"));
        }
    }
    if !dataset.attributes.is_empty() {
        render_attributes(&dataset.attributes, output, &child_indent);
    }
}

fn render_value_node(
    name: &str,
    dtype: DataPatternType,
    shape: &[u64],
    value: Option<&[DataPatternValue]>,
    output: &mut String,
    indent: &str,
    flags: DataPatternFlags,
) {
    render_value_node_named(
        &encode_name(name),
        dtype,
        shape,
        value,
        output,
        indent,
        flags,
    );
}

fn render_value_node_named(
    name: &str,
    dtype: DataPatternType,
    shape: &[u64],
    value: Option<&[DataPatternValue]>,
    output: &mut String,
    indent: &str,
    flags: DataPatternFlags,
) {
    let declared_shape = if shape.is_empty() {
        dtype.dipl_name().to_owned()
    } else {
        format!(
            "{}[{}]",
            dtype.dipl_name(),
            shape
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(",")
        )
    };
    let value = match value {
        Some(values) if shape.is_empty() => values
            .first()
            .map(format_value)
            .unwrap_or_else(|| "none".to_owned()),
        Some(values) => format_array(values, shape),
        None => "none".to_owned(),
    };
    output.push_str(&format!("{indent}{name} {declared_shape} = {value}\n"));
    let tags = flag_names(&flags);
    if !tags.is_empty() {
        let child_indent = format!("{indent}  ");
        let tags = tags
            .into_iter()
            .map(format_string)
            .collect::<Vec<_>>()
            .join(", ");
        output.push_str(&format!("{child_indent}!tags [{tags}]\n"));
    }
}

pub(crate) fn flag_names(flags: &DataPatternFlags) -> Vec<&'static str> {
    [
        ("optional", flags.optional),
        ("required", flags.required),
        ("allow-extra", flags.allow_extra),
        ("ignore-value", flags.ignore_value),
        ("ignore-attributes", flags.ignore_attributes),
        ("ignore-dimensions", flags.ignore_dimensions),
    ]
    .into_iter()
    .filter_map(|(name, enabled)| enabled.then_some(name))
    .collect()
}

fn format_array(values: &[DataPatternValue], shape: &[u64]) -> String {
    if shape.contains(&0) {
        return "none".to_owned();
    }
    if shape.is_empty() {
        return values
            .first()
            .map(format_value)
            .unwrap_or_else(|| "none".to_owned());
    }
    if shape.len() == 1 {
        return format!(
            "[{}]",
            values
                .iter()
                .map(format_value)
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    let stride = shape[1..].iter().try_fold(1usize, |total, &extent| {
        usize::try_from(extent)
            .ok()
            .and_then(|extent| total.checked_mul(extent))
    });
    let Some(stride) = stride else {
        return format!(
            "[{}]",
            values
                .iter()
                .map(format_value)
                .collect::<Vec<_>>()
                .join(", ")
        );
    };
    format!(
        "[{}]",
        values
            .chunks(stride.max(1))
            .map(|chunk| format_array(chunk, &shape[1..]))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

fn format_value(value: &DataPatternValue) -> String {
    match value {
        DataPatternValue::Bool(value) => value.to_string(),
        DataPatternValue::I8(value) => value.to_string(),
        DataPatternValue::U8(value) => value.to_string(),
        DataPatternValue::I16(value) => value.to_string(),
        DataPatternValue::U16(value) => value.to_string(),
        DataPatternValue::I32(value) => value.to_string(),
        DataPatternValue::U32(value) => value.to_string(),
        DataPatternValue::I64(value) => value.to_string(),
        DataPatternValue::U64(value) => value.to_string(),
        DataPatternValue::F32(value) => value.to_string(),
        DataPatternValue::F64(value) => value.to_string(),
        DataPatternValue::Str(value) => format_string(value),
    }
}

fn format_string(value: &str) -> String {
    let mut output = String::from("\"");
    for character in value.chars() {
        match character {
            '\\' => output.push_str("\\\\"),
            '"' => output.push_str("\\\""),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            character if character.is_control() => {
                output.push_str(&format!("\\u{:04x}", character as u32))
            }
            character => output.push(character),
        }
    }
    output.push('"');
    output
}

fn encode_name(name: &str) -> String {
    if matches!(name, "__attrs" | "__dims" | "__flags" | "__data_pattern") || legal_name(name) {
        name.to_owned()
    } else {
        let mut encoded = String::from("__enc_");
        for byte in name.as_bytes() {
            encoded.push_str(&format!("{byte:02X}"));
        }
        encoded
    }
}

fn encode_path(path: &[String]) -> String {
    path.iter()
        .map(|part| encode_name(part))
        .collect::<Vec<_>>()
        .join(".")
}

pub(crate) fn decode_name(name: &str) -> Result<String, String> {
    if matches!(name, "__attrs" | "__dims" | "__flags" | "__data_pattern")
        || !name.starts_with("__")
    {
        return Ok(name.to_owned());
    }
    let hex = name
        .strip_prefix("__enc_")
        .ok_or_else(|| format!("Unknown reserved name `{name}`"))?;
    if hex.len() % 2 != 0 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(format!("Invalid encoded DIPL name `{name}`"));
    }
    let mut bytes = Vec::with_capacity(hex.len() / 2);
    for index in (0..hex.len()).step_by(2) {
        bytes.push(
            u8::from_str_radix(&hex[index..index + 2], 16)
                .map_err(|_| format!("Invalid encoded DIPL name `{name}`"))?,
        );
    }
    String::from_utf8(bytes).map_err(|_| format!("Encoded DIPL name `{name}` is not UTF-8"))
}

fn legal_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    if !(first.is_ascii_alphanumeric() || first == b'_') || name.starts_with("__") {
        return false;
    }
    bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

pub(crate) fn join_path(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        format!("/{}", encode_name(name))
    } else if parent == "/" {
        format!("/{}", encode_name(name))
    } else {
        format!("{parent}.{}", encode_name(name))
    }
}

pub(crate) fn hdf5_path(parent: &str, name: &str) -> String {
    if parent == "/" {
        format!("/{name}")
    } else {
        format!("{parent}/{name}")
    }
}

pub(crate) fn format_utc(time: SystemTime) -> String {
    let seconds = match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => duration.as_secs() as i64,
        Err(error) => -(error.duration().as_secs() as i64),
    };
    let days = seconds.div_euclid(86_400);
    let second_of_day = seconds.rem_euclid(86_400);
    let hour = second_of_day / 3_600;
    let minute = (second_of_day % 3_600) / 60;
    let second = second_of_day % 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

fn civil_from_days(days_since_epoch: i64) -> (i64, i64, i64) {
    let days = days_since_epoch + 719_468;
    let era = if days >= 0 { days } else { days - 146_096 } / 146_097;
    let day_of_era = days - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;
    use h5jive_data::{DataPatternGroupNode, DataPatternValue};
    use hdf5_metno::File as H5File;
    use std::{
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };

    fn temp_path(name: &str, extension: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "h5jive-core-data-pattern-{name}-{}-{stamp}.{extension}",
            std::process::id()
        ))
    }

    fn sample() -> DiplDataPattern {
        DiplDataPattern {
            format: DataPatternFormat::Netcdf4,
            options: DataPatternOptions {
                include_dataset_values: true,
                include_attributes: true,
                include_attribute_values: true,
                include_dimensions: true,
                include_unlimited_dimensions: true,
                max_dataset_values: 100,
                max_attribute_values: 100,
            },
            root: DataPatternGroup {
                flags: DataPatternFlags::default(),
                attributes: vec![DataPatternAttribute {
                    name: "title".into(),
                    dtype: DataPatternType::Str,
                    shape: vec![],
                    value: Some(vec![DataPatternValue::Str("demo \"file\"".into())]),
                    flags: DataPatternFlags::default(),
                }],
                dimensions: vec![DataPatternDimension {
                    name: "time".into(),
                    size: 2,
                    unlimited: true,
                }],
                groups: vec![DataPatternGroupNode {
                    name: "entry".into(),
                    group: DataPatternGroup {
                        flags: DataPatternFlags::default(),
                        attributes: Vec::new(),
                        dimensions: Vec::new(),
                        groups: Vec::new(),
                        datasets: vec![DataPatternDataset {
                            name: "temperature".into(),
                            dtype: DataPatternType::F32,
                            shape: vec![2, 2],
                            value: Some(vec![
                                DataPatternValue::F32(1.0),
                                DataPatternValue::F32(f32::NAN),
                                DataPatternValue::F32(f32::INFINITY),
                                DataPatternValue::F32(-0.0),
                            ]),
                            dimensions: vec![
                                vec!["__dims".into(), "time".into()],
                                vec!["__dims".into(), "time".into()],
                            ],
                            attributes: vec![DataPatternAttribute {
                                name: "units".into(),
                                dtype: DataPatternType::Str,
                                shape: vec![],
                                value: Some(vec![DataPatternValue::Str("K".into())]),
                                flags: DataPatternFlags::default(),
                            }],
                            flags: DataPatternFlags::default(),
                        }],
                    },
                }],
                datasets: Vec::new(),
            },
        }
    }

    fn test_options(
        include_dataset_values: bool,
        include_attributes: bool,
        include_attribute_values: bool,
        include_dimensions: bool,
    ) -> DataPatternOptions {
        DataPatternOptions {
            include_dataset_values,
            include_attributes,
            include_attribute_values,
            include_dimensions,
            include_unlimited_dimensions: false,
            max_dataset_values: 100,
            max_attribute_values: 100,
        }
    }

    fn test_source(format: DataPatternFormat, options: DataPatternOptions, body: &str) -> String {
        format!(
            "?title \"H5Jive DIPL data pattern\"\n?authors \"H5Jive\"\n?created \"2026-12-03T00:00:00Z\"\n?modified \"2026-12-03T00:00:00Z\"\n?version \"0.2.3\"\n?url \"sample.nc\"\n\n__data_pattern\n  schema_version uint64 = 1\n  format str = \"{}\"\n  include_dataset_values bool = {}\n  include_attributes bool = {}\n  include_attribute_values bool = {}\n  include_dimensions bool = {}\n  include_unlimited_dimensions bool = {}\n  max_dataset_values uint64 = {}\n  max_attribute_values uint64 = {}\n\n{body}",
            format.label(),
            options.include_dataset_values,
            options.include_attributes,
            options.include_attribute_values,
            options.include_dimensions,
            options.include_unlimited_dimensions,
            options.max_dataset_values,
            options.max_attribute_values,
        )
    }

    fn parse_test(
        format: DataPatternFormat,
        options: DataPatternOptions,
        body: &str,
    ) -> DiplDataPattern {
        parse_data_pattern(&test_source(format, options, body))
            .unwrap()
            .pattern
    }

    #[test]
    fn round_trip_preserves_structure_options_values_and_provenance() {
        let pattern = sample();
        let source = render_data_pattern(&pattern, Path::new("sample.nc"));
        assert!(source.starts_with("?title \"H5Jive DIPL data pattern\"\n"));
        assert!(source.contains("?created "));
        assert!(source.contains("?modified "));
        assert!(source.contains(&format!("?version \"{}\"\n", env!("CARGO_PKG_VERSION"))));
        assert!(source.contains("?url "));
        assert!(source.contains("__data_pattern\n"));
        assert!(source.contains("schema_version uint64 = 1"));
        assert!(source.contains("format str = \"netcdf4\""));
        assert!(!source.contains("?native"));
        assert!(!source.contains("# h5jive-dipl-data-pattern"));
        assert!(source.contains("temperature float32[2,2] = [[1, NaN], [inf, -0]]"));
        assert!(!source.contains("__shape"));
        let parsed = parse_data_pattern(&source).unwrap();
        assert_eq!(parsed.pattern, pattern);
        assert_eq!(parsed.provenance.fields.get("authors").unwrap(), "H5Jive");
        assert!(parsed.provenance.fields.contains_key("created"));
        assert!(parsed.provenance.fields.contains_key("url"));
    }

    #[test]
    fn nested_objects_use_full_dotted_paths_while_special_children_stay_nested() {
        let options = test_options(true, true, true, false);
        let pattern = parse_test(
            DataPatternFormat::Hdf5,
            options,
            "root\n  child\n    leaf uint8 = 1\n      __attrs\n        units str = \"K\"\n  one uint8 = 1\n  two uint8 = 2\n",
        );
        let source = render_data_pattern(&pattern, Path::new("sample.h5"));

        assert!(source.contains(
            "root\nroot.child\nroot.child.leaf uint8 = 1\n  __attrs\n    units str = \"K\"\nroot.one uint8 = 1\nroot.two uint8 = 2\n"
        ));
        assert!(!source.contains("\n  leaf uint8"));
        assert!(!source.contains("\n    one uint8"));

        let parsed = parse_data_pattern(&source).unwrap().pattern;
        assert!(compare_data_pattern(&pattern, &parsed).matches());
    }

    #[test]
    fn rendered_data_pattern_is_accepted_by_the_dipl_parser() {
        let source = render_data_pattern(&sample(), Path::new("sample.nc"));
        let formatted =
            scinumtools3::format_dip_source(&source, scinumtools3::FormatOptions::default())
                .unwrap();
        assert!(
            formatted.contains("temperature float32[2,2] = none")
                || formatted.contains("temperature float32[2,2] = [[1, NaN], [inf, -0]]")
        );
        let mut project = scinumtools3::Project::new().unwrap();
        project.add_source(&source).unwrap();
        project.parse().unwrap();

        let omitted = parse_test(
            DataPatternFormat::Netcdf4,
            test_options(false, false, false, false),
            "fixed float32[2,3] = none\n",
        );
        let rendered = render_data_pattern(&omitted, Path::new("sample.nc"));
        assert!(rendered.contains("fixed float32[2,3] = none"));
        assert!(!rendered.contains("__shape"));
        let mut project = scinumtools3::Project::new().unwrap();
        project.add_source(&rendered).unwrap();
        project.parse().unwrap();
        assert_eq!(
            parse_data_pattern(&rendered).unwrap().pattern.root.datasets[0].shape,
            vec![2, 3]
        );
    }

    #[test]
    fn zero_length_extents_round_trip_without_payload() {
        let options = test_options(false, true, true, false);
        let source = test_source(
            DataPatternFormat::Hdf5,
            options,
            "empty float32[0,3] = none\n  __attrs\n    description str[0] = none\n",
        );
        let pattern = parse_data_pattern(&source).unwrap().pattern;
        assert_eq!(pattern.root.datasets[0].shape, vec![0, 3]);
        assert_eq!(pattern.root.datasets[0].value, None);
        assert_eq!(pattern.root.datasets[0].attributes[0].shape, vec![0]);
        assert_eq!(pattern.root.datasets[0].attributes[0].value, None);

        let rendered = render_data_pattern(&pattern, Path::new("sample.h5"));
        assert!(rendered.contains("empty float32[0,3] = none"));
        assert!(rendered.contains("description str[0] = none"));
        assert!(!rendered.contains("__shape"));
        scinumtools3::format_dip_source(&rendered, scinumtools3::FormatOptions::default()).unwrap();
        let mut project = scinumtools3::Project::new().unwrap();
        project.add_source(&rendered).unwrap();
        project.parse().unwrap();
    }

    #[test]
    fn fixed_dimensions_omit_the_implicit_unlimited_flag() {
        let options = DataPatternOptions {
            include_unlimited_dimensions: true,
            ..test_options(false, false, false, true)
        };
        let expected = parse_test(
            DataPatternFormat::Netcdf4,
            options,
            "__dims\n  time uint64 = 2\n    unlimited bool = false\n",
        );
        let rendered = render_data_pattern(&expected, Path::new("sample.nc"));
        assert!(rendered.contains("time uint64 = 2"));
        assert!(!rendered.contains("unlimited bool"));
        let parsed = parse_data_pattern(&rendered).unwrap().pattern;
        assert!(compare_data_pattern(&expected, &parsed).matches());
    }

    #[test]
    fn unlimited_dimension_flags_are_optional_and_default_off() {
        let disabled = test_options(false, false, false, true);
        let expected = parse_test(
            DataPatternFormat::Netcdf4,
            disabled,
            "__dims\n  time uint64 = 2\ndata uint8 = none\n",
        );
        let mut actual = expected.clone();
        actual.root.dimensions[0].unlimited = true;
        assert!(compare_data_pattern(&expected, &actual).matches());
        let rendered = render_data_pattern(&expected, Path::new("sample.nc"));
        assert!(!rendered.contains("unlimited bool"));

        let disabled_flag = parse_data_pattern(&test_source(
            DataPatternFormat::Netcdf4,
            disabled,
            "__dims\n  time uint64 = 2\n    unlimited bool = true\ndata uint8 = none\n",
        ))
        .unwrap_err();
        assert!(disabled_flag.contains("disabled in the data pattern header"));

        let enabled = DataPatternOptions {
            include_unlimited_dimensions: true,
            ..disabled
        };
        let expected = parse_test(
            DataPatternFormat::Netcdf4,
            enabled,
            "__dims\n  time uint64 = 2\n    unlimited bool = true\ndata uint8 = none\n",
        );
        assert!(expected.root.dimensions[0].unlimited);
        let rendered = render_data_pattern(&expected, Path::new("sample.nc"));
        assert!(rendered.contains("unlimited bool = true"));
        let mut changed = expected.clone();
        changed.root.dimensions[0].unlimited = false;
        assert!(!compare_data_pattern(&expected, &changed).matches());
    }

    #[test]
    fn matching_flags_round_trip_through_native_dipl_properties_and_group_flags() {
        let mut pattern = sample();
        pattern.root.flags.allow_extra = true;
        pattern.root.flags.ignore_attributes = true;
        pattern.root.groups[0].group.flags.optional = true;
        pattern.root.attributes[0].flags.ignore_value = true;
        let dataset = &mut pattern.root.groups[0].group.datasets[0];
        dataset.flags.ignore_value = true;
        dataset.flags.ignore_dimensions = true;

        let source = render_data_pattern(&pattern, Path::new("sample.nc"));
        assert!(source.contains("__flags\n"));
        assert!(source.contains("allow-extra bool = true"));
        assert!(source.contains("optional bool = true"));
        assert!(source.contains("!tags [\"ignore-value\", \"ignore-dimensions\"]"));
        assert!(source.contains("!tags [\"ignore-value\"]"));
        let parsed = parse_data_pattern(&source).unwrap();
        assert_eq!(parsed.pattern, pattern);
        scinumtools3::format_dip_source(&source, scinumtools3::FormatOptions::default()).unwrap();
        let mut project = scinumtools3::Project::new().unwrap();
        project.add_source(&source).unwrap();
        project.parse().unwrap();
    }

    #[test]
    fn optional_nodes_may_be_missing_but_are_still_checked_when_present() {
        let options = test_options(true, false, false, false);
        let expected = parse_test(
            DataPatternFormat::Hdf5,
            options,
            "required uint8 = 1\noptional_data uint8 = 2\n  !tags [\"optional\"]\n",
        );
        let missing = parse_test(DataPatternFormat::Hdf5, options, "required uint8 = 1\n");
        assert!(compare_data_pattern(&expected, &missing).matches());

        let changed = parse_test(
            DataPatternFormat::Hdf5,
            options,
            "required uint8 = 1\noptional_data uint8 = 3\n",
        );
        let report = compare_data_pattern(&expected, &changed);
        assert!(!report.matches());
        assert!(report
            .differences
            .iter()
            .any(|difference| difference.path == "/optional_data"));
    }

    #[test]
    fn allow_extra_is_scoped_to_native_children_of_its_group() {
        let options = test_options(false, true, true, false);
        let expected = parse_test(
            DataPatternFormat::Hdf5,
            options,
            "entry\n  __flags\n    allow-extra bool = true\n  keep uint8 = none\n",
        );
        let scoped = parse_test(
            DataPatternFormat::Hdf5,
            options,
            "entry\n  keep uint8 = none\n  extra uint8 = none\n  child\n    deep uint8 = none\n",
        );
        assert!(compare_data_pattern(&expected, &scoped).matches());

        let root_extra = parse_test(
            DataPatternFormat::Hdf5,
            options,
            "entry\n  keep uint8 = none\nroot_extra\n  deep uint8 = none\n",
        );
        let report = compare_data_pattern(&expected, &root_extra);
        assert!(!report.matches());
        assert!(report.differences.iter().any(|difference| {
            difference.path == "/root_extra" && difference.message.contains("extra group")
        }));

        let expected_with_attribute = parse_test(
            DataPatternFormat::Hdf5,
            options,
            "entry\n  __flags\n    allow-extra bool = true\n  keep uint8 = none\n    __attrs\n      a uint8 = none\n",
        );
        let extra_attribute = parse_test(
            DataPatternFormat::Hdf5,
            options,
            "entry\n  keep uint8 = none\n    __attrs\n      a uint8 = none\n      b uint8 = none\n",
        );
        let report = compare_data_pattern(&expected_with_attribute, &extra_attribute);
        assert!(!report.matches());
        assert!(
            report.differences.iter().any(|difference| {
                difference.path == "/entry.keep.__attrs.b"
                    && difference.message.contains("extra attribute")
            }),
            "{report:?}"
        );
    }

    #[test]
    fn ignore_value_skips_dataset_and_attribute_payloads_only() {
        let options = test_options(true, true, true, false);
        let expected = parse_test(
            DataPatternFormat::Hdf5,
            options,
            "data uint8 = 1\n  !tags [\"ignore-value\"]\n  __attrs\n    units str = \"K\"\n      !tags [\"ignore-value\"]\n",
        );
        let changed = parse_test(
            DataPatternFormat::Hdf5,
            options,
            "data uint8 = 9\n  __attrs\n    units str = \"C\"\n",
        );
        assert!(compare_data_pattern(&expected, &changed).matches());

        let changed_shape = parse_test(
            DataPatternFormat::Hdf5,
            options,
            "data uint8[2] = [9, 10]\n  __attrs\n    units str = \"C\"\n",
        );
        assert!(!compare_data_pattern(&expected, &changed_shape).matches());
    }

    #[test]
    fn ignore_attributes_is_scoped_to_the_flagged_group_or_dataset() {
        let options = test_options(false, true, true, false);
        let expected_group = parse_test(
            DataPatternFormat::Hdf5,
            options,
            "entry\n  __flags\n    ignore-attributes bool = true\n  data uint8 = none\n",
        );
        let actual_group = parse_test(
            DataPatternFormat::Hdf5,
            options,
            "entry\n  __attrs\n    title str = \"different\"\n  data uint8 = none\n",
        );
        assert!(compare_data_pattern(&expected_group, &actual_group).matches());

        let expected_dataset = parse_test(
            DataPatternFormat::Hdf5,
            options,
            "entry\n  data uint8 = none\n    !tags [\"ignore-attributes\"]\n",
        );
        let actual_dataset = parse_test(
            DataPatternFormat::Hdf5,
            options,
            "entry\n  data uint8 = none\n    __attrs\n      extra str = \"ignored\"\n",
        );
        assert!(compare_data_pattern(&expected_dataset, &actual_dataset).matches());
    }

    #[test]
    fn ignore_dimensions_skips_netcdf_dimension_checks() {
        let options = DataPatternOptions {
            include_unlimited_dimensions: true,
            ..test_options(false, false, false, true)
        };
        let expected = parse_test(
            DataPatternFormat::Netcdf4,
            options,
            "__flags\n  ignore-dimensions bool = true\n__dims\n  time uint64 = 2\n    unlimited bool = false\ndata uint8 = none\n",
        );
        let changed = parse_test(
            DataPatternFormat::Netcdf4,
            options,
            "__dims\n  time uint64 = 5\n    unlimited bool = true\n  extra uint64 = 1\n    unlimited bool = false\ndata uint8 = none\n",
        );
        assert!(compare_data_pattern(&expected, &changed).matches());
    }

    #[test]
    fn invalid_flag_combinations_and_scopes_are_rejected() {
        let options = test_options(true, true, true, true);
        let conflict = parse_data_pattern(&test_source(
            DataPatternFormat::Hdf5,
            options,
            "data uint8 = 1\n  !tags [\"optional\", \"required\"]\n",
        ))
        .unwrap_err();
        assert!(conflict.contains("conflict"));

        let dataset_extra = parse_data_pattern(&test_source(
            DataPatternFormat::Hdf5,
            options,
            "data uint8 = 1\n  !tags [\"allow-extra\"]\n",
        ))
        .unwrap_err();
        assert!(dataset_extra.contains("allow-extra"));

        let group_ignore_value = parse_data_pattern(&test_source(
            DataPatternFormat::Hdf5,
            options,
            "entry\n  __flags\n    ignore-value bool = true\n",
        ))
        .unwrap_err();
        assert!(group_ignore_value.contains("ignore-value"));

        let attribute_ignore_attributes = parse_data_pattern(&test_source(
            DataPatternFormat::Hdf5,
            options,
            "data uint8 = none\n  __attrs\n    units str = \"K\"\n      !tags [\"ignore-attributes\"]\n",
        ))
        .unwrap_err();
        assert!(attribute_ignore_attributes.contains("ignore-attributes"));

        let hdf5_dimensions = parse_data_pattern(&test_source(
            DataPatternFormat::Hdf5,
            options,
            "__flags\n  ignore-dimensions bool = true\n",
        ))
        .unwrap_err();
        assert!(hdf5_dimensions.contains("NetCDF"));
    }

    #[test]
    fn comparison_is_strict_about_paths_and_selected_categories() {
        let expected = sample();
        let parsed = parse_data_pattern(&render_data_pattern(&expected, Path::new("sample.nc")))
            .unwrap()
            .pattern;
        assert!(compare_data_pattern(&expected, &parsed).matches());

        let mut extra = parsed.clone();
        extra.root.datasets.push(DataPatternDataset {
            name: "extra".into(),
            dtype: DataPatternType::U8,
            shape: vec![1],
            value: None,
            dimensions: Vec::new(),
            attributes: Vec::new(),
            flags: DataPatternFlags::default(),
        });
        let report = compare_data_pattern(&expected, &extra);
        assert!(!report.matches());
        assert!(report.differences.iter().any(|difference| {
            difference.path == "/extra" && difference.message.contains("extra dataset")
        }));

        let mut without_values = expected.clone();
        without_values.options.include_dataset_values = false;
        without_values.root.groups[0].group.datasets[0].value = None;
        let mut changed = without_values.clone();
        changed.root.groups[0].group.datasets[0].value = Some(vec![DataPatternValue::F32(9.0)]);
        assert!(compare_data_pattern(&without_values, &changed).matches());
    }

    #[test]
    fn encoded_names_round_trip() {
        for name in ["plain", "a.b", "temperature K", "ü", "__attrs", "0"] {
            assert_eq!(decode_name(&encode_name(name)).unwrap(), name);
        }
    }

    #[test]
    fn utc_conversion_handles_known_dates() {
        assert_eq!(format_utc(UNIX_EPOCH), "1970-01-01T00:00:00Z");
        assert_eq!(
            format_utc(UNIX_EPOCH + std::time::Duration::from_secs(1_704_067_199)),
            "2023-12-31T23:59:59Z"
        );
    }

    #[test]
    fn snt_document_uses_h5jive_provenance_and_parses_for_preview() {
        let path = temp_path("provenance", "h5");
        {
            let file = H5File::create(&path).unwrap();
            let group = file.create_group("observations").unwrap();
            let dataset = group
                .new_dataset::<f32>()
                .shape([2, 2])
                .create("temperature")
                .unwrap();
            dataset
                .write_raw(&[280.0_f32, 281.0, 282.0, 283.0])
                .unwrap();
            dataset
                .new_attr::<i16>()
                .create("quality")
                .unwrap()
                .write_scalar(&7)
                .unwrap();
        }
        let document = extract_data_pattern_document(
            &path,
            DataPatternOptions {
                include_dataset_values: true,
                ..DataPatternOptions::default()
            },
        )
        .unwrap();
        assert!(document.starts_with("?title \"H5Jive DIPL data pattern\"\n?authors \"H5Jive\"\n"));
        assert!(document.contains("?created "));
        assert!(document.contains("?modified "));
        assert!(document.contains(&format!("?version \"{}\"", env!("CARGO_PKG_VERSION"))));
        assert!(document.contains("?url "));
        assert!(!document.contains("SciNumTools"));
        assert!(document.contains("schema_version uint64 = 1"));
        assert!(document.contains("format str = \"hdf5\""));
        assert!(
            document.contains("observations.temperature float32[2,2] = [[280, 281], [282, 283]]")
        );

        let parsed = parse_data_pattern(&document).unwrap();
        assert_eq!(parsed.provenance.fields.get("authors").unwrap(), "H5Jive");
        let group = &parsed.pattern.root.groups[0];
        assert_eq!(group.name, "observations");
        let dataset = &group.group.datasets[0];
        assert_eq!(dataset.name, "temperature");
        assert_eq!(dataset.value.as_ref().unwrap().len(), 4);
        assert_eq!(dataset.attributes[0].name, "quality");
        assert_eq!(
            dataset.attributes[0].value,
            Some(vec![DataPatternValue::I16(7)])
        );
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn snt_comparison_reports_normalized_object_paths() {
        let expected = temp_path("compare-expected", "h5");
        let changed = temp_path("compare-changed", "h5");
        {
            let file = H5File::create(&expected).unwrap();
            let group = file.create_group("observations").unwrap();
            let dataset = group
                .new_dataset::<f32>()
                .shape([2, 2])
                .create("temperature")
                .unwrap();
            dataset.write_raw(&[1.0_f32, 2.0, 3.0, 4.0]).unwrap();
        }
        {
            let file = H5File::create(&changed).unwrap();
            let group = file.create_group("observations").unwrap();
            let dataset = group
                .new_dataset::<f32>()
                .shape([2, 2])
                .create("temperature")
                .unwrap();
            dataset.write_raw(&[1.0_f32, 2.0, 3.0, 9.0]).unwrap();
            group
                .new_dataset::<u8>()
                .shape([1])
                .create("extra")
                .unwrap();
        }
        let pattern_path = temp_path("compare-pattern", "dip");
        let document = extract_data_pattern_document(
            &expected,
            DataPatternOptions {
                include_dataset_values: true,
                ..DataPatternOptions::default()
            },
        )
        .unwrap();
        std::fs::write(&pattern_path, document).unwrap();

        assert!(compare_data_pattern_file(&expected, &pattern_path)
            .unwrap()
            .matches());
        let report = compare_data_pattern_file(&changed, &pattern_path).unwrap();
        assert!(!report.matches());
        assert!(report.differences.iter().any(|difference| {
            difference.path == "/observations.temperature"
                && difference.message.contains("value differs")
        }));
        assert!(report.differences.iter().any(|difference| {
            difference.path == "/observations.extra" && difference.message.contains("extra dataset")
        }));
        assert!(report
            .differences
            .iter()
            .all(|difference| difference.path.starts_with('/')));

        std::fs::remove_file(expected).unwrap();
        std::fs::remove_file(changed).unwrap();
        std::fs::remove_file(pattern_path).unwrap();
    }

    #[test]
    fn snt_profile_two_document_keeps_schemas_after_provenance() {
        #[repr(C)]
        #[derive(Clone, Copy, hdf5_metno::H5Type)]
        struct Particle {
            id: u64,
            mass: f32,
        }

        let path = temp_path("profile-two", "h5");
        let file = H5File::create(&path).unwrap();
        file.new_dataset::<Particle>()
            .shape([2])
            .create("particles")
            .unwrap();
        drop(file);

        let document = extract_data_pattern_document(&path, DataPatternOptions::default()).unwrap();
        assert!(document.starts_with("?title \"H5Jive DIPL data pattern\"\n"));
        assert!(!document.contains("SciNumTools"));
        let schema = document.find("$schema snt_record_1\n").unwrap();
        let header = document.find("__data_pattern\n").unwrap();
        assert!(schema < header);
        assert!(document.contains("schema_version uint64 = 2"));
        assert!(document.contains("complex_values str = \"metadata-only\""));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn legacy_comment_pattern_headers_are_not_accepted() {
        let path = temp_path("legacy-fallback", "h5");
        {
            let file = H5File::create(&path).unwrap();
            let group = file.create_group("observations").unwrap();
            let dataset = group
                .new_dataset::<f32>()
                .shape([2, 2])
                .create("temperature")
                .unwrap();
            dataset.write_raw(&[1.0_f32, 2.0, 3.0, 4.0]).unwrap();
        }
        let pattern_path = temp_path("legacy-pattern", "dip");
        let legacy = "# h5jive-dipl-data-pattern: 1\n\
             # format: hdf5\n\
             # include-dataset-values: true\n\
             # include-attributes: true\n\
             # include-attribute-values: true\n\
             # include-dimensions: true\n\
             # include-unlimited-dimensions: false\n\
             # max-dataset-values: 100000\n\
             # max-attribute-values: 100000\n\n\
             observations.temperature float32[2,2] = [[1, 2], [3, 4]]\n";
        std::fs::write(&pattern_path, legacy).unwrap();

        let error = parse_data_pattern(legacy).unwrap_err();
        assert!(error.contains("missing __data_pattern header"));
        assert!(compare_data_pattern_file(&path, &pattern_path).is_err());
        std::fs::remove_file(path).unwrap();
        std::fs::remove_file(pattern_path).unwrap();
    }
}
