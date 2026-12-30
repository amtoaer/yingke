use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::{
    collections::{BTreeSet, HashMap},
    fmt::Write,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Deserialize)]
struct Metadata {
    packages: Vec<Package>,
}

#[derive(Deserialize)]
struct Package {
    name: String,
    version: String,
    source: Option<String>,
    license: Option<String>,
    license_file: Option<PathBuf>,
    manifest_path: PathBuf,
}

fn license_files(package: &Package) -> Result<BTreeSet<PathBuf>> {
    const PREFIXES: [&str; 6] = [
        "LICENSE",
        "LICENCE",
        "COPYING",
        "NOTICE",
        "UNLICENSE",
        "COPYRIGHT",
    ];
    let root = package
        .manifest_path
        .parent()
        .context("missing package directory")?;
    let mut files = BTreeSet::new();
    if let Some(path) = &package.license_file {
        files.insert(root.join(path));
    }
    for entry in fs::read_dir(root).with_context(|| format!("read {}", root.display()))? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_uppercase();
        if PREFIXES.iter().any(|prefix| name.starts_with(prefix)) {
            files.insert(entry.path());
        }
    }
    Ok(files)
}

fn read_license(path: &Path) -> io::Result<Option<String>> {
    let metadata = match path.metadata() {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if !metadata.is_file() || metadata.len() >= 512_000 {
        return Ok(None);
    }
    let bytes = fs::read(path)?;
    let Ok(text) = str::from_utf8(&bytes) else {
        return Ok(None);
    };
    let text = text.trim();
    if text.is_empty() || text.contains('\0') {
        return Ok(None);
    }
    Ok(Some(text.replace("\r\n", "\n").replace('\r', "\n")))
}

fn generate(mut packages: Vec<Package>) -> Result<(String, String)> {
    packages.sort_by(|a, b| (&a.name, &a.version).cmp(&(&b.name, &b.version)));
    let mut rows = Vec::new();
    let mut texts = HashMap::new();
    for mut package in packages {
        let Some(mut source) = package.source.take() else {
            continue;
        };
        let name = format!("{} {}", package.name, package.version);
        if source.starts_with("registry+") {
            source = format!(
                "https://crates.io/crates/{}/{}",
                package.name, package.version
            );
        }
        let mut refs = Vec::new();
        for path in license_files(&package)? {
            let Some(text) =
                read_license(&path).with_context(|| format!("read {}", path.display()))?
            else {
                continue;
            };
            let next = texts.len() + 1;
            let (id, names) = texts.entry(text).or_insert_with(|| (next, Vec::new()));
            names.push(name.clone());
            refs.push(id.to_string());
        }
        let license = package
            .license
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or("see package");
        let refs = if refs.is_empty() {
            "see source".into()
        } else {
            refs.join(",")
        };
        rows.push(format!("{name} | {license} | {source} | {refs}"));
    }
    let index = format!(
        "Package | license | source | reference in cargo-notices.txt\n{}\n",
        rows.join("\n")
    );
    let mut texts: Vec<_> = texts.into_iter().collect();
    texts.sort_unstable_by_key(|(_, (id, _))| *id);
    let mut notices = String::new();
    for (text, (id, names)) in &texts {
        writeln!(
            notices,
            "\n\n===== {id} =====\n{}\n\n{text}",
            names.join(", ")
        )?;
    }
    println!("metadata {} distinct texts {}", rows.len(), texts.len());
    Ok((index, notices))
}

pub fn write() -> Result<()> {
    let output = Command::new("cargo")
        .args([
            "metadata",
            "--format-version=1",
            "--locked",
            "--offline",
            "--filter-platform=x86_64-unknown-linux-gnu",
        ])
        .output()
        .context("run cargo metadata")?;
    ensure!(
        output.status.success(),
        "cargo metadata failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let metadata: Metadata =
        serde_json::from_slice(&output.stdout).context("parse cargo metadata")?;
    let (index, notices) = generate(metadata.packages)?;
    fs::write("licenses/cargo-packages.txt", index).context("write package index")?;
    fs::write("licenses/cargo-notices.txt", notices).context("write license texts")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_references_for_shared_and_explicit_licenses() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::create_dir(root.join("a"))?;
        fs::create_dir(root.join("b"))?;
        fs::write(root.join("a/NOTICE"), "Additional terms")?;
        fs::write(root.join("a/Licence.md"), " Shared\r\ntext\r\n")?;
        fs::write(root.join("b/terms.txt"), "Shared\ntext")?;
        let packages = serde_json::from_value(serde_json::json!([
            {"name":"local", "version":"1", "manifest_path":"missing/Cargo.toml"},
            {"name":"b", "version":"2", "manifest_path":root.join("b/Cargo.toml"),
                "source":"git+example", "license_file":root.join("b/terms.txt")},
            {"name":"a", "version":"1", "manifest_path":root.join("a/Cargo.toml"),
                "source":"registry+example", "license":"MIT", "license_file":root.join("a/Licence.md")}
        ]))?;
        let (index, notices) = generate(packages)?;
        assert_eq!(
            index,
            "Package | license | source | reference in cargo-notices.txt\n\
            a 1 | MIT | https://crates.io/crates/a/1 | 1,2\n\
            b 2 | see package | git+example | 1\n"
        );
        assert_eq!(
            notices,
            "\n\n===== 1 =====\na 1, b 2\n\nShared\ntext\n\
            \n\n===== 2 =====\na 1\n\nAdditional terms\n"
        );
        Ok(())
    }

    #[test]
    fn unusable_files_leave_a_source_reference() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::write(root.join("COPYING"), [0xff])?;
        fs::write(root.join("LICENSE"), "binary\0data")?;
        fs::write(root.join("NOTICE"), "  \n")?;
        fs::write(root.join("UNLICENSE"), vec![b'x'; 512_000])?;
        fs::write(root.join("README"), "unrelated")?;
        let package = Package {
            name: "a".into(),
            version: "1".into(),
            source: Some("git+example".into()),
            license: None,
            license_file: Some(root.join("missing")),
            manifest_path: root.join("Cargo.toml"),
        };
        let (index, notices) = generate(vec![package])?;
        assert!(index.ends_with("a 1 | see package | git+example | see source\n"));
        assert!(notices.is_empty());
        Ok(())
    }
}
