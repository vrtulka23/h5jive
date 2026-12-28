//! Explicitly invoked evidence exporter; excluded from production compilation.
use super::*;
use h5jive_data::{canonical_path, export_spectrum_csv, SpectrumCsvRow, ValueEncoding};
use serde_json::{json, Value};
use std::path::Path;

#[test]
#[ignore = "external NumPy verifier supplies an independently generated input plan"]
fn export_numpy_spectrum_evidence() {
    let plan_path = std::env::var_os("H5JIVE_NUMPY_SPECTRUM_PLAN")
        .expect("External verifier must supply its plan");
    let plan: Value = serde_json::from_slice(&std::fs::read(plan_path).unwrap()).unwrap();
    let file = File::open(&canonical_path(Path::new(plan["input"].as_str().unwrap()))).unwrap();
    let mut results = Vec::new();
    for (index, item) in plan["selections"].as_array().unwrap().iter().enumerate() {
        let bounds: [usize; 4] =
            std::array::from_fn(|i| item["bounds"][i].as_u64().unwrap() as usize);
        let encoding = if item["encoding"] == "stored" {
            ValueEncoding::Stored
        } else {
            ValueEncoding::Physical
        };
        let data = load_spectrum(
            &file,
            &SpectrumRequest {
                path: plan["path"].as_str().unwrap().into(),
                pick: SpectrumPick::Image(bounds),
                encoding,
                max_bands: 1000,
                max_cells: SPECTRUM_CELL_CEILING,
            },
            &|| false,
        )
        .unwrap();
        let curves: Vec<_> = data.curves.iter().map(|curve| json!({"source":curve.source,"wavelengths":curve.wavelengths,"values":curve.values,"counts":curve.counts,"units":curve.units})).collect();
        let mut rows = Vec::new();
        for curve in &data.curves {
            for band in 0..curve.wavelengths.len() {
                rows.push(SpectrumCsvRow {
                    source: curve.source.clone(),
                    band,
                    wavelength_nm: curve.wavelengths[band],
                    value: curve.values[band],
                    valid_count: curve.counts[band],
                    units: curve.units.clone().unwrap_or_default(),
                    encoding,
                    selection: data.selection.clone(),
                });
            }
        }
        let csv = canonical_path(Path::new(plan["output"].as_str().unwrap()))
            .with_extension(format!("{index}.csv"));
        export_spectrum_csv(&csv, &rows).unwrap();
        results.push(json!({"curves":curves}));
    }
    std::fs::write(
        canonical_path(Path::new(plan["output"].as_str().unwrap())),
        serde_json::to_vec_pretty(&json!({"results":results})).unwrap(),
    )
    .unwrap();
}
