//! Publication of prepared native-spectrum samples without overwriting files.
use super::*;
use std::io::Write;

pub struct SpectrumCsvRow {
    pub source: String,
    pub band: usize,
    pub wavelength_nm: f64,
    pub value: Option<f64>,
    pub valid_count: usize,
    pub units: String,
    pub encoding: ValueEncoding,
    pub selection: String,
}

pub fn export_spectrum_csv(destination: &Path, rows: &[SpectrumCsvRow]) -> Result<()> {
    let destination = canonical_path(destination);
    let staged = StagedOutput::new(&destination, "spectrum", "csv")?;
    let mut output = std::io::BufWriter::new(
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(staged.path())
            .map_err(error)?,
    );
    writeln!(
        output,
        "source,band,wavelength_nm,value,valid_count,units,encoding,selection"
    )
    .map_err(error)?;
    let quote = |value: &str| format!("\"{}\"", value.replace('"', "\"\""));
    for row in rows {
        writeln!(
            output,
            "{},{},{},{},{},{},{},{}",
            quote(&row.source),
            row.band,
            row.wavelength_nm,
            row.value.map(|v| v.to_string()).unwrap_or_default(),
            row.valid_count,
            quote(&row.units),
            if row.encoding == ValueEncoding::Physical {
                "physical"
            } else {
                "stored"
            },
            quote(&row.selection)
        )
        .map_err(error)?;
    }
    output.flush().map_err(error)?;
    drop(output);
    staged.publish_new(&destination)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spectrum_csv_preserves_precision_missing_counts_quotes_and_refuses_overwrite() {
        let workspace = TempWorkspace::new("spectrum-export-test").unwrap();
        let path = workspace.path().join("spectrum.csv");
        let rows = vec![
            SpectrumCsvRow {
                source: "/cube,\"VNIR\"".into(),
                band: 1,
                wavelength_nm: 512.3456789012345,
                value: Some(0.12345678901234567),
                valid_count: 3,
                units: "W/m^2/sr/nm".into(),
                encoding: ValueEncoding::Physical,
                selection: "Rows 1..2, columns 2..5".into(),
            },
            SpectrumCsvRow {
                source: "/cube".into(),
                band: 2,
                wavelength_nm: 700.,
                value: None,
                valid_count: 0,
                units: String::new(),
                encoding: ValueEncoding::Stored,
                selection: "pixel".into(),
            },
        ];
        export_spectrum_csv(&path, &rows).unwrap();
        let csv = std::fs::read_to_string(&path).unwrap();
        assert!(csv.contains("\"/cube,\"\"VNIR\"\"\",1,512.3456789012345,0.12345678901234566,3"));
        assert!(csv.contains("\"/cube\",2,700,,0,\"\",stored,\"pixel\""));
        assert!(export_spectrum_csv(&path, &rows).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), csv);
        assert_eq!(std::fs::read_dir(workspace.path()).unwrap().count(), 1);
    }
}
