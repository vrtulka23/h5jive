pub(crate) fn production_code() {}

#[cfg(test)]
mod tests {
    use hdf5_metno::File;
    use ndarray::Array1;

    mod nested {
        use netcdf::Dataset;

        pub(crate) fn fixture_use(_: Option<Dataset>) {}
    }

    #[test]
    fn backend_fixture_imports_are_allowed() {
        let _ = std::mem::size_of::<File>();
        let _ = Array1::<f64>::zeros(1);
        nested::fixture_use(None);
    }
}
