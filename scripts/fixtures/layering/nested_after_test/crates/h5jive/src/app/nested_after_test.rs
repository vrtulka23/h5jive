mod production {
    #[cfg(test)]
    mod tests {
        use hdf5_metno::File;

        pub(crate) fn fixture_use(_: Option<File>) {}
    }

    pub(crate) fn forbidden() {
        let _ = ndarray::Array1::<f64>::zeros(1);
    }
}
