//! Shared backend adapters for the feature-gated data-source benchmark examples.
use super::Result;
use h5jive_data::File;
use hdf5_metno::{Hyperslab, SliceOrIndex};
use std::path::Path;

pub enum Reader {
    Native(hdf5_metno::File, hdf5_metno::Dataset),
    Pure(hdf5_pure::File, hdf5_pure::Dataset),
    Jive(Box<File>, String),
}

impl Reader {
    pub fn open_dataset(backend: &str, path: &Path, dataset_path: &str) -> Result<Self> {
        Ok(match backend {
            "hdf5-metno" => {
                let file = hdf5_metno::File::open(path)?;
                let dataset = file.dataset(dataset_path)?;
                Self::Native(file, dataset)
            }
            "hdf5-pure" => {
                let file = hdf5_pure::File::open(path)?;
                let dataset = file.dataset(dataset_path)?;
                Self::Pure(file, dataset)
            }
            "h5jive-data" => Self::Jive(Box::new(File::open(path)?), dataset_path.into()),
            _ => return Err(format!("unknown backend: {backend}").into()),
        })
    }

    pub fn region(&self, start: &[usize], count: &[usize]) -> Result<Vec<f64>> {
        match self {
            Self::Native(file, dataset) => {
                std::hint::black_box(file);
                let selection = Hyperslab::from(
                    start
                        .iter()
                        .zip(count)
                        .map(|(&first, &length)| SliceOrIndex::from(first..first + length))
                        .collect::<Vec<_>>(),
                );
                Ok(dataset
                    .read_slice::<f64, _, ndarray::IxDyn>(selection)?
                    .into_raw_vec_and_offset()
                    .0)
            }
            Self::Pure(file, dataset) => {
                std::hint::black_box(file);
                let start: Vec<u64> = start.iter().map(|&n| n as u64).collect();
                let count: Vec<u64> = count.iter().map(|&n| n as u64).collect();
                Ok(dataset.read_region::<f64>(
                    hdf5_pure::Hyperslab::starting_at(&start).with_count(&count),
                )?)
            }
            Self::Jive(file, path) => Ok(file.region(path, start, count)?.data),
        }
    }

    // The synthetic suite exercises full reads; the AVUELO worker uses bounded regions.
    #[allow(dead_code)]
    pub fn values(&self, limit: usize) -> Result<Vec<f64>> {
        match self {
            Self::Native(_, dataset) => Ok(dataset.read_raw::<f64>()?),
            Self::Pure(_, dataset) => Ok(dataset.read::<f64>()?),
            Self::Jive(file, path) => Ok(file.values(path, limit)?.data),
        }
    }
}
