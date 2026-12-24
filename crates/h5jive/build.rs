use scinumtools3_build::{Config, RustType};
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::Command,
};

fn dip_sources(directory: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            dip_sources(&path, files)?;
        } else if path.extension().is_some_and(|extension| extension == "dip")
            || path.file_name().is_some_and(|name| name == "DIPfile")
        {
            files.push(path);
        }
    }
    Ok(())
}

fn format_dip_settings() -> Result<(), Box<dyn std::error::Error>> {
    let settings = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../settings");
    let mut files = Vec::new();
    for project in ["build", "runtime"] {
        let directory = settings.join(project);
        dip_sources(&directory, &mut files)?;
        println!("cargo:rerun-if-changed={}", directory.display());
    }
    files.sort();

    // Validate every source before writing, so a formatter error cannot leave
    // the settings project partly reformatted. Preserve unchanged timestamps.
    let mut changes = Vec::new();
    for path in files {
        let original = fs::read_to_string(&path)?;
        let formatted = scinumtools3::format_dip_file(&path)?;
        if formatted != original {
            changes.push((path, formatted));
        }
    }
    for (path, formatted) in changes {
        fs::write(path, formatted)?;
    }
    Ok(())
}

fn quoted_assignment(line: &str, key: &str) -> Option<String> {
    let rest = line.strip_prefix(key)?.trim_start();
    let rest = rest.strip_prefix('=')?.trim();
    let value = rest.strip_prefix('"')?;
    let (value, _) = value.rsplit_once('"')?;
    Some(value.to_owned())
}

fn recipe_schema_entries(
    dipfile: &Path,
) -> Result<Vec<(String, String)>, Box<dyn std::error::Error>> {
    let source = fs::read_to_string(dipfile)?;
    let mut entries = Vec::new();
    let mut current_name = None;
    let mut in_schemas = false;
    for line in source.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('?') || line.starts_with('!') {
            continue;
        }
        if line == "schemas[]" {
            in_schemas = true;
            current_name = None;
            continue;
        }
        if line.ends_with("[]") {
            in_schemas = false;
            current_name = None;
            continue;
        }
        if !in_schemas {
            continue;
        }
        if let Some(name) = quoted_assignment(line, "name") {
            current_name = Some(name);
        } else if let Some(file) = quoted_assignment(line, "file") {
            let name = current_name.take().ok_or_else(|| {
                format!("Recipe schema entry in {} has no name", dipfile.display())
            })?;
            entries.push((name, file));
        }
    }
    if entries.is_empty() {
        return Err(format!("No recipe schemas declared in {}", dipfile.display()).into());
    }
    Ok(entries)
}

fn generate_recipe_schemas() -> Result<(), Box<dyn std::error::Error>> {
    let recipes = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../settings/recipes");
    let dipfile = recipes.join("DIPfile");
    println!("cargo:rerun-if-changed={}", dipfile.display());
    let entries = recipe_schema_entries(&dipfile)?;
    let mut generated = format!(
        "const RECIPE_SCHEMAS: [(&str, &str); {}] = [\n",
        entries.len()
    );
    for (name, file) in entries {
        let schema = recipes.join(&file);
        if !schema.is_file() {
            return Err(format!("Recipe schema file does not exist: {}", schema.display()).into());
        }
        println!("cargo:rerun-if-changed={}", schema.display());
        generated.push_str(&format!(
            "    (\n        {name:?},\n        include_str!(concat!(\n            env!(\"CARGO_MANIFEST_DIR\"),\n            \"/../../settings/recipes/{file}\"\n        )),\n    ),\n"
        ));
    }
    generated.push_str("];\n");
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("compiled_recipe_schemas.rs"),
        generated,
    )?;
    Ok(())
}

#[cfg(unix)]
fn generate_settings_report() {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generate-settings-report.sh");
    let cheatsheet = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/dipl-cheatsheet.pdf");
    println!("cargo:rerun-if-changed={}", script.display());
    println!("cargo:rerun-if-changed={}", cheatsheet.display());

    match Command::new("sh").arg(&script).output() {
        Ok(output) if output.status.success() => {
            let message = String::from_utf8_lossy(&output.stdout);
            if !message.trim().is_empty() {
                println!("cargo:warning={}", message.trim());
            }
        }
        Ok(output) => {
            let message = String::from_utf8_lossy(&output.stderr);
            println!(
                "cargo:warning=Settings PDF generation failed: {}",
                message.trim()
            );
        }
        Err(error) => println!("cargo:warning=Settings PDF generation failed: {error}"),
    }
}

#[cfg(not(unix))]
fn generate_settings_report() {}

fn bundle_runtime_icon() -> io::Result<()> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../website/public/h5jive.png");
    println!("cargo:rerun-if-changed={}", source.display());
    fs::copy(
        source,
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("h5jive.png"),
    )?;
    Ok(())
}

fn embed_windows_icon() -> Result<(), Box<dyn std::error::Error>> {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return Ok(());
    }
    let target = env::var("TARGET")?;
    if !target.contains("windows-gnu") {
        return Ok(());
    }

    let icon_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let icon = icon_dir.join("h5jive.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let resource = out_dir.join("h5jive.rc");
    let object = out_dir.join("h5jive-icon.o");
    fs::write(
        &resource,
        format!(
            "1 ICON \"{}\"\n",
            icon.display().to_string().replace('\\', "\\\\")
        ),
    )?;

    let windres = env::var_os("WINDRES").unwrap_or_else(|| "windres".into());
    let output = Command::new(windres)
        .arg("-O")
        .arg("coff")
        .arg("-i")
        .arg(&resource)
        .arg("-o")
        .arg(&object)
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "windres failed while embedding the application icon: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
        .into());
    }
    println!("cargo:rustc-link-arg={}", object.display());
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    bundle_runtime_icon()?;
    embed_windows_icon()?;
    format_dip_settings()?;
    generate_recipe_schemas()?;
    generate_settings_report();
    Config::new("../../settings/build/DIPfile")
        .rust_struct("crate::app::plugins::PluginLayout")
        .const_name("PLUGIN_LAYOUT")
        .field("rail_width", "plugin_layout.rail_width", RustType::F32)
        .field(
            "button_height",
            "plugin_layout.button_height",
            RustType::F32,
        )
        .generate("compiled_settings.rs")?;
    Config::new("../../settings/build/DIPfile")
        .rust_struct("crate::app::settings::ResourceLimits")
        .const_name("RESOURCE_LIMITS")
        .field(
            "tree_max_depth",
            "resource_limits.tree_max_depth",
            RustType::Usize,
        )
        .field(
            "tree_max_objects",
            "resource_limits.tree_max_objects",
            RustType::Usize,
        )
        .field(
            "statistics_sample_values",
            "resource_limits.statistics_sample_values",
            RustType::Usize,
        )
        .field(
            "slice_max_cells",
            "resource_limits.slice_max_cells",
            RustType::Usize,
        )
        .field(
            "volume_preview_max_voxels",
            "resource_limits.volume_preview_max_voxels",
            RustType::Usize,
        )
        .field(
            "map_render_max_points",
            "resource_limits.map_render_max_points",
            RustType::Usize,
        )
        .generate("compiled_limits.rs")?;
    Config::new("../../settings/build/DIPfile")
        .rust_struct("crate::app::model::NoticeDisplay")
        .const_name("NOTICE_DISPLAY")
        .field("info_timeout", "notice_display.info_timeout", RustType::U64)
        .field(
            "success_timeout",
            "notice_display.success_timeout",
            RustType::U64,
        )
        .field(
            "warning_timeout",
            "notice_display.warning_timeout",
            RustType::U64,
        )
        .field("padding_x", "notice_display.padding_x", RustType::F32)
        .field("padding_y", "notice_display.padding_y", RustType::F32)
        .field("icon_width", "notice_display.icon_width", RustType::F32)
        .field("line_gap", "notice_display.line_gap", RustType::F32)
        .field("close_size", "notice_display.close_size", RustType::F32)
        .field("close_gap", "notice_display.close_gap", RustType::F32)
        .field("rounding", "notice_display.rounding", RustType::F32)
        .field("min_width", "notice_display.min_width", RustType::F32)
        .generate("compiled_notice_display.rs")?;
    let mut gui_spacing = Config::new("../../settings/build/DIPfile")
        .rust_struct("crate::app::shell::ui_style::GuiSpacing")
        .const_name("GUI_SPACING");
    for field in [
        "table_cell_padding_x",
        "table_cell_padding_y",
        "panel_padding_x",
        "panel_padding_y",
        "browser_panel_padding_x",
        "browser_panel_padding_y",
        "panel_gap",
        "control_inline_gap",
        "control_frame_padding_x",
        "control_frame_padding_y",
        "compact_item_spacing_x",
        "compact_item_spacing_y",
        "content_padding_x",
        "content_padding_y",
        "code_block_padding_x",
        "code_block_padding_y",
        "tip_section_gap",
        "plot_button_height",
        "plot_value_panel_width",
    ] {
        gui_spacing = gui_spacing.field(field, format!("gui_spacing.{field}"), RustType::F32);
    }
    gui_spacing.generate("compiled_gui_spacing.rs")?;
    Ok(())
}
