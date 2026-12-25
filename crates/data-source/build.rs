use std::{env, path::Path, process::Command};

fn git_revision(root: &Path) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let revision = String::from_utf8(output.stdout).ok()?.trim().to_owned();
    if revision.is_empty() {
        return None;
    }
    let dirty = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["status", "--porcelain", "--untracked-files=no"])
        .output()
        .ok()
        .is_some_and(|output| output.status.success() && !output.stdout.is_empty());
    Some(if dirty {
        format!("{revision}-dirty")
    } else {
        revision
    })
}

fn main() {
    println!("cargo:rerun-if-env-changed=H5JIVE_SOURCE_REVISION");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    println!(
        "cargo:rerun-if-changed={}",
        root.join(".git/HEAD").display()
    );
    if let Ok(head) = std::fs::read_to_string(root.join(".git/HEAD")) {
        if let Some(reference) = head.trim().strip_prefix("ref: ") {
            println!(
                "cargo:rerun-if-changed={}",
                root.join(".git").join(reference).display()
            );
        }
    }
    // Recompute the dirty qualifier when tracked inputs change, not only HEAD.
    // Watching individual files avoids recursing into build/cache directories.
    if let Ok(files) = Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["ls-files", "-z"])
        .output()
    {
        if files.status.success() {
            for name in files
                .stdout
                .split(|byte| *byte == 0)
                .filter(|name| !name.is_empty())
            {
                if let Ok(name) = std::str::from_utf8(name) {
                    println!("cargo:rerun-if-changed={}", root.join(name).display());
                }
            }
        }
    }
    println!(
        "cargo:rerun-if-changed={}",
        root.join(".git/index").display()
    );
    let revision = env::var("H5JIVE_SOURCE_REVISION")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| git_revision(&root))
        .unwrap_or_else(|| "unknown".to_owned());
    println!("cargo:rustc-env=H5JIVE_SOURCE_REVISION={revision}");
}
