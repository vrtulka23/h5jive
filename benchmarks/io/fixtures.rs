use super::{fs, json, Path, Result, Value};
use hdf5_metno::{plist::dataset_create::AllocTime, Extent, SimpleExtents};
use sha2::{Digest, Sha256};
use std::io::Read;

pub const UPSTREAM: &str = "f4fdfe647fd9fdd4795f8cf0634bc997cc6c1bf7";

pub struct Case {
    pub id: &'static str,
    pub shape: Vec<usize>,
    chunks: Vec<usize>,
    unlimited: usize,
    index: u32,
    pub item_bytes: usize,
    compressed: bool,
    pub slice: bool,
}

pub fn cases() -> Vec<Case> {
    let mut result = Vec::new();
    for (id, shape, chunks, compressed, slice) in [
        (
            "chunked_btree1_no_filter_1d",
            vec![1_000_000],
            vec![1000],
            false,
            false,
        ),
        (
            "chunked_btree1_no_filter_2d",
            vec![1000, 10_000],
            vec![100, 100],
            false,
            false,
        ),
        (
            "chunked_btree1_no_filter_2d_slice",
            vec![1000, 10_000],
            vec![100, 100],
            false,
            true,
        ),
        (
            "chunked_btree1_shuffle_deflate_1d",
            vec![1_000_000],
            vec![100_000],
            true,
            false,
        ),
    ] {
        result.push(Case {
            id,
            shape,
            chunks,
            unlimited: 0,
            index: 0,
            item_bytes: 8,
            compressed,
            slice,
        });
    }
    for (id, chunks, unlimited, index) in [
        ("chunked_single_chunk_no_filter_2d", vec![25_000, 4], 0, 1),
        ("chunked_implicit_no_filter_2d", vec![1000, 3], 0, 2),
        ("chunked_fixed_array_no_filter_2d", vec![1000, 3], 0, 3),
        ("chunked_fixed_array_paged_no_filter_2d", vec![1, 3], 0, 3),
        (
            "chunked_extensible_array_elements_no_filter_2d",
            vec![1000, 3],
            1,
            4,
        ),
        (
            "chunked_extensible_array_data_blocks_no_filter_2d",
            vec![100, 3],
            1,
            4,
        ),
        (
            "chunked_extensible_array_secondary_blocks_no_filter_2d",
            vec![3, 3],
            1,
            4,
        ),
        ("chunked_btree2_no_filter_2d", vec![1000, 3], 2, 5),
    ] {
        result.push(Case {
            id,
            shape: vec![25_000, 4],
            chunks,
            unlimited,
            index,
            item_bytes: 4,
            compressed: false,
            slice: false,
        });
    }
    result
}

impl Case {
    pub fn expected(&self) -> Vec<f64> {
        if self.slice {
            return (100..200).map(f64::from).collect();
        }
        (0..self.shape.iter().product())
            .map(|i| self.value(i) as f64)
            .collect()
    }

    fn value(&self, index: usize) -> i64 {
        if !self.compressed {
            return index as i64;
        }
        // SplitMix64, fixed seed 10. Keep integers exactly representable in f64,
        // so conversion differences cannot mask incorrect returned values.
        let mut value = (index as u64)
            .wrapping_add(10)
            .wrapping_add(0x9e3779b97f4a7c15);
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
        ((value ^ (value >> 31)) & ((1u64 << 53) - 1)) as i64
    }
}

pub fn generate(case: &Case, path: &Path) -> Result<Value> {
    let mut builder = hdf5_metno::File::with_options();
    builder.with_fcpl(|fcpl| fcpl.obj_track_times(false));
    if case.index == 0 {
        builder.with_fapl(|fapl| fapl.libver_earliest());
    } else {
        builder.with_fapl(|fapl| fapl.libver_v110());
    }
    let file = builder.create_excl(path)?;
    let shape = SimpleExtents::from_vec(
        case.shape
            .iter()
            .enumerate()
            .map(|(axis, &size)| {
                if axis < case.unlimited {
                    Extent::resizable(size)
                } else {
                    Extent::fixed(size)
                }
            })
            .collect(),
    );
    let dataset = if case.item_bytes == 8 {
        let mut builder = file
            .new_dataset::<i64>()
            .shape(shape)
            .chunk(case.chunks.as_slice());
        if case.compressed {
            builder = builder.shuffle().deflate(4);
        }
        let dataset = builder.create("dataset")?;
        dataset.write_raw(
            &(0..case.shape.iter().product())
                .map(|i| case.value(i))
                .collect::<Vec<_>>(),
        )?;
        dataset
    } else {
        let mut builder = file
            .new_dataset::<i32>()
            .shape(shape)
            .chunk(case.chunks.as_slice());
        if case.index == 2 {
            builder = builder.alloc_time(Some(AllocTime::Early));
        }
        let dataset = builder.create("dataset")?;
        dataset.write_raw(&(0..100_000).collect::<Vec<i32>>())?;
        dataset
    };
    let mut actual = u32::MAX;
    // SAFETY: the dataset owns a live identifier, the pointer is valid, and
    // the same HDF5 lock as the safe wrapper protects the native call.
    let status = hdf5_metno::sync::sync(|| unsafe {
        hdf5_metno_sys::h5d::H5Dget_chunk_index_type(dataset.id(), &mut actual)
    });
    if status < 0 || actual != case.index {
        return Err(format!(
            "{}: expected chunk index {}, found {actual}",
            case.id, case.index
        )
        .into());
    }
    file.flush()?;
    drop(dataset);
    drop(file);
    Ok(json!({
        "case": case.id, "sha256": digest(path)?, "file_bytes": fs::metadata(path)?.len(),
        "shape": case.shape, "chunks": case.chunks, "unlimited_leading_axes": case.unlimited,
        "chunk_index_type": actual, "stored_type": if case.item_bytes == 8 { "int64" } else { "int32" },
        "filters": if case.compressed { "shuffle,deflate(level=4)" } else { "none" },
        "selection": if case.slice { "[0:1,100:200]" } else { "all" },
        "values": if case.compressed { "SplitMix64(seed=10), low 53 bits" } else { "row-major index" },
    }))
}

pub fn digest(path: &Path) -> Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 128 * 1024];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    Ok(format!("{:x}", hash.finalize()))
}
