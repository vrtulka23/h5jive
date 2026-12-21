//! Format-neutral tree lookup and attribute-value formatting.
use crate::Entry;

pub(super) fn find_entry<'a>(root: &'a Entry, path: &str) -> Option<&'a Entry> {
    if root.path == path {
        return Some(root);
    }
    root.children
        .iter()
        .find_map(|child| find_entry(child, path))
}

pub(super) fn format_strings<'a>(values: impl Iterator<Item = &'a str>) -> String {
    let values: Vec<&str> = values.take(65).collect();
    if values.len() == 1 {
        values[0].to_owned()
    } else {
        format!(
            "[{}{}]",
            values
                .iter()
                .take(64)
                .copied()
                .collect::<Vec<_>>()
                .join(", "),
            if values.len() > 64 { ", …" } else { "" }
        )
    }
}

pub(super) fn format_numbers(values: &[f64]) -> String {
    format_values(values)
}

pub(super) fn format_values<T: ToString>(values: &[T]) -> String {
    if values.len() == 1 {
        values[0].to_string()
    } else {
        format!(
            "[{}{}]",
            values
                .iter()
                .take(64)
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", "),
            if values.len() > 64 { ", …" } else { "" }
        )
    }
}
