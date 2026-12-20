#[cfg(test)]
mod tests {
    use hdf5_metno::File;

    #[test]
    fn fixture_test() {
        let _ = std::mem::size_of::<File>();
    }
}

use ndarray::Array1;

pub(crate) fn production_after_test() -> Array1<f64> {
    Array1::zeros(1)
}
