mod nested {
    pub(crate) fn forbidden() {
        let _ = hdf5_metno::File::open("fixture.h5");
    }
}
