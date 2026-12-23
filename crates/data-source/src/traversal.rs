//! Bounded, overflow-checked dataset traversal shared by data readers.

/// Multiply dataset dimensions, reporting a caller-specific overflow message.
pub fn checked_element_count(shape: &[usize], overflow: &str) -> Result<u64, String> {
    shape.iter().try_fold(1_u64, |total, &length| {
        total
            .checked_mul(length as u64)
            .ok_or_else(|| overflow.to_owned())
    })
}

/// Overflow-checked number of row-major rows before the trailing axis.
///
/// Callers must reject scalar shapes before requesting a row traversal.
pub fn checked_prefix_rows(shape: &[usize], overflow: &str) -> Result<usize, String> {
    let Some((_, prefix)) = shape.split_last() else {
        return Err("Row-major traversal requires at least one dimension".to_owned());
    };
    prefix.iter().try_fold(1_usize, |total, &length| {
        total.checked_mul(length).ok_or_else(|| overflow.to_owned())
    })
}

/// Visit row-major balanced tiles of at most `max_elements` values.
///
/// Scalar shapes visit once with empty offset and count slices. A shape with
/// any zero-length dimension has no elements and visits no tiles. Returning
/// `Ok(false)` from `visit` stops the traversal after the current tile.
pub fn for_each_tile(
    shape: &[usize],
    max_elements: usize,
    overflow: &str,
    mut visit: impl FnMut(&[usize], &[usize]) -> Result<bool, String>,
) -> Result<(), String> {
    if shape.is_empty() {
        visit(&[], &[])?;
        return Ok(());
    }
    if checked_element_count(shape, overflow)? == 0 {
        return Ok(());
    }
    let mut capacity = max_elements.max(1);
    let mut tile = vec![1; shape.len()];
    for axis in (0..shape.len()).rev() {
        tile[axis] = shape[axis].min(capacity.max(1));
        capacity = (capacity / tile[axis].max(1)).max(1);
    }
    let mut offset = vec![0; shape.len()];
    loop {
        let count = offset
            .iter()
            .enumerate()
            .map(|(axis, &start)| tile[axis].min(shape[axis] - start))
            .collect::<Vec<_>>();
        if !visit(&offset, &count)? {
            return Ok(());
        }
        let mut axis = shape.len();
        loop {
            if axis == 0 {
                return Ok(());
            }
            axis -= 1;
            offset[axis] += tile[axis];
            if offset[axis] < shape[axis] {
                break;
            }
            offset[axis] = 0;
        }
    }
}

/// Visit row-major last-axis chunks of at most `chunk_size` values.
///
/// Leading axes are iterated as flat rows in row-major order. `begin_row` runs
/// once before each row so callers can apply per-row cancellation, including
/// for zero-width rows where no chunk is read (matching existing search and
/// replacement loops). Returning `Ok(false)` from `visit` stops early.
pub fn for_each_row_chunk(
    shape: &[usize],
    chunk_size: usize,
    overflow: &str,
    mut begin_row: impl FnMut() -> Result<(), String>,
    mut visit: impl FnMut(&[usize], &[usize]) -> Result<bool, String>,
) -> Result<(), String> {
    let Some((&width, prefix)) = shape.split_last() else {
        return Err("Row-major traversal requires at least one dimension".to_owned());
    };
    let rows = checked_prefix_rows(shape, overflow)?;
    let chunk_size = chunk_size.max(1);
    for row in 0..rows {
        begin_row()?;
        let mut position = vec![0; prefix.len()];
        let mut remaining = row;
        for axis in (0..prefix.len()).rev() {
            position[axis] = remaining % prefix[axis];
            remaining /= prefix[axis];
        }
        for offset in (0..width).step_by(chunk_size) {
            let length = (width - offset).min(chunk_size);
            let mut start = position.clone();
            start.push(offset);
            let mut count = vec![1; shape.len()];
            *count.last_mut().expect("shape is not empty") = length;
            if !visit(&start, &count)? {
                return Ok(());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collect_tiles(shape: &[usize], max_elements: usize) -> Vec<(Vec<usize>, Vec<usize>)> {
        let mut tiles = Vec::new();
        for_each_tile(shape, max_elements, "overflow", |offset, count| {
            assert_eq!(offset.len(), shape.len());
            assert_eq!(count.len(), shape.len());
            assert!(count.iter().product::<usize>() <= max_elements.max(1));
            tiles.push((offset.to_vec(), count.to_vec()));
            Ok(true)
        })
        .unwrap();
        tiles
    }

    #[test]
    fn balanced_tiles_preserve_row_major_order_and_boundaries() {
        assert_eq!(
            collect_tiles(&[5, 6], 12),
            vec![
                (vec![0, 0], vec![2, 6]),
                (vec![2, 0], vec![2, 6]),
                (vec![4, 0], vec![1, 6]),
            ]
        );
        assert_eq!(
            collect_tiles(&[2, 3, 5], 4),
            vec![
                (vec![0, 0, 0], vec![1, 1, 4]),
                (vec![0, 0, 4], vec![1, 1, 1]),
                (vec![0, 1, 0], vec![1, 1, 4]),
                (vec![0, 1, 4], vec![1, 1, 1]),
                (vec![0, 2, 0], vec![1, 1, 4]),
                (vec![0, 2, 4], vec![1, 1, 1]),
                (vec![1, 0, 0], vec![1, 1, 4]),
                (vec![1, 0, 4], vec![1, 1, 1]),
                (vec![1, 1, 0], vec![1, 1, 4]),
                (vec![1, 1, 4], vec![1, 1, 1]),
                (vec![1, 2, 0], vec![1, 1, 4]),
                (vec![1, 2, 4], vec![1, 1, 1]),
            ]
        );
    }

    #[test]
    fn balanced_tiles_stop_early_when_requested() {
        let mut visited = 0;
        for_each_tile(&[5, 6], 12, "overflow", |_, _| {
            visited += 1;
            Ok(visited < 2)
        })
        .unwrap();
        assert_eq!(visited, 2);
    }

    #[test]
    fn balanced_tiles_handle_scalar_zero_and_overflow() {
        let mut scalar_visits = 0;
        for_each_tile(&[], 16, "overflow", |offset, count| {
            assert!(offset.is_empty());
            assert!(count.is_empty());
            scalar_visits += 1;
            Ok(true)
        })
        .unwrap();
        assert_eq!(scalar_visits, 1);

        let mut zero_visits = 0;
        for_each_tile(&[2, 0, 3], 16, "overflow", |_, _| {
            zero_visits += 1;
            Ok(true)
        })
        .unwrap();
        assert_eq!(zero_visits, 0);

        assert_eq!(
            for_each_tile(&[usize::MAX, 2], 16, "too large", |_, _| Ok(true)),
            Err("too large".to_owned())
        );
        assert_eq!(
            checked_element_count(&[usize::MAX, 2], "too large"),
            Err("too large".to_owned())
        );
    }

    #[test]
    fn row_chunks_preserve_order_chunk_boundaries_and_row_callbacks() {
        let mut rows = 0;
        let mut chunks = Vec::new();
        for_each_row_chunk(
            &[2, 3, 5],
            2,
            "too large",
            || {
                rows += 1;
                Ok(())
            },
            |start, count| {
                chunks.push((start.to_vec(), count.to_vec()));
                Ok(true)
            },
        )
        .unwrap();
        assert_eq!(rows, 6);
        assert_eq!(chunks.len(), 18);
        assert_eq!(chunks[0], (vec![0, 0, 0], vec![1, 1, 2]));
        assert_eq!(chunks[1], (vec![0, 0, 2], vec![1, 1, 2]));
        assert_eq!(chunks[2], (vec![0, 0, 4], vec![1, 1, 1]));
        assert_eq!(chunks[3], (vec![0, 1, 0], vec![1, 1, 2]));
        assert_eq!(chunks[15], (vec![1, 2, 0], vec![1, 1, 2]));
        assert_eq!(chunks[17], (vec![1, 2, 4], vec![1, 1, 1]));
    }

    #[test]
    fn row_chunks_reject_prefix_overflow_and_propagate_cancellation() {
        assert_eq!(
            for_each_row_chunk(
                &[usize::MAX, 2, 1],
                4,
                "too large",
                || Ok(()),
                |_, _| Ok(true),
            ),
            Err("too large".to_owned())
        );

        let mut began = 0;
        let cancelled = for_each_row_chunk(
            &[2, 5],
            2,
            "too large",
            || {
                began += 1;
                if began == 2 {
                    Err("cancelled".to_owned())
                } else {
                    Ok(())
                }
            },
            |_, _| Ok(true),
        );
        assert_eq!(cancelled, Err("cancelled".to_owned()));
        assert_eq!(began, 2);

        let mut visited = 0;
        let stopped = for_each_row_chunk(
            &[2, 5],
            2,
            "too large",
            || Ok(()),
            |_, _| {
                visited += 1;
                Ok(false)
            },
        );
        assert_eq!(stopped, Ok(()));
        assert_eq!(visited, 1);
    }

    #[test]
    fn row_chunks_call_row_boundaries_for_zero_width_rows() {
        let mut rows = 0;
        let mut chunks = 0;
        for_each_row_chunk(
            &[3, 0],
            4,
            "too large",
            || {
                rows += 1;
                Ok(())
            },
            |_, _| {
                chunks += 1;
                Ok(true)
            },
        )
        .unwrap();
        assert_eq!((rows, chunks), (3, 0));
    }
}
