//! Test-only access to the actual calendar and product APIs for external checkers.
use h5jive_data::{canonical_path, cf::time::CfTimeAxis, File, ValueEncoding};
use serde_json::{json, Value};
use std::{io::Read, path::Path};

fn sizes(value: &Value) -> Result<Vec<usize>, String> {
    value
        .as_array()
        .ok_or("Expected dimension array")?
        .iter()
        .map(|v| {
            v.as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .ok_or("Invalid dimension".into())
        })
        .collect()
}

fn run(plan: Value) -> Result<Value, String> {
    if plan["kind"] == "calendar" {
        let mut results = Vec::new();
        for case in plan["cases"].as_array().ok_or("Missing calendar cases")? {
            let result = (|| {
                let axis = CfTimeAxis::parse(
                    case["units"].as_str().ok_or("Missing units")?,
                    case["calendar"].as_str().ok_or("Missing calendar")?,
                )?;
                let number = case["value"].as_f64().ok_or("Missing time value")?;
                let date = axis.decode(number)?;
                let limit = case["limit"]
                    .as_str()
                    .map(|s| axis.date_limit(s))
                    .transpose()?;
                Ok::<_, String>(
                    json!({"date": [date.year as f64, date.month as f64, date.day as f64, date.hour as f64, date.minute as f64, date.second as f64 + date.nanosecond as f64 / 1e9], "epoch_seconds": axis.epoch_seconds(number)?, "date_limit": limit}),
                )
            })();
            results.push(match result {
                Ok(value) => value,
                Err(error) => json!({"error": error}),
            });
        }
        return Ok(json!({"results": results}));
    }
    let input = canonical_path(Path::new(
        plan["input"].as_str().ok_or("Missing product input")?,
    ));
    let file = File::open(&input).map_err(|e| e.to_string())?;
    let mut results = Vec::new();
    for window in plan["windows"]
        .as_array()
        .ok_or("Missing product windows")?
    {
        let path = window["path"].as_str().ok_or("Missing dataset path")?;
        let start = sizes(&window["start"])?;
        let count = sizes(&window["count"])?;
        let encoding = if window["encoding"] == "stored" {
            ValueEncoding::Stored
        } else {
            ValueEncoding::Physical
        };
        let region = file
            .masked_region_with_encoding(path, &start, &count, encoding)
            .map_err(|e| e.to_string())?;
        let missing: Vec<_> = (0..region.data.len())
            .map(|i| region.is_missing(i))
            .collect();
        let values: Vec<_> = region
            .data
            .iter()
            .map(|v| v.is_finite().then_some(*v))
            .collect();
        results.push(json!({"path":path,"shape":region.shape,"values":values,"missing":missing}));
    }
    Ok(json!({"results":results}))
}

fn main() -> Result<(), String> {
    let mut input = String::new();
    std::io::stdin()
        .read_to_string(&mut input)
        .map_err(|e| e.to_string())?;
    let result = run(serde_json::from_str(&input).map_err(|e| e.to_string())?)?;
    println!(
        "{}",
        serde_json::to_string(&result).map_err(|e| e.to_string())?
    );
    Ok(())
}
