use crate::{
    dist::{archive, checksums, digest, run},
    notices,
};
use anyhow::{Result, ensure};
use std::{fs, os::unix::fs::PermissionsExt, path::Path, process::Command};

pub fn dist() -> &'static Path {
    Path::new("dist")
}
pub const NAME: &str = concat!("yingke-", env!("CARGO_PKG_VERSION"));
pub const LINUX: &str = concat!("yingke-", env!("CARGO_PKG_VERSION"), "-linux-x86_64");
pub const BINS: [&str; 2] = ["yingke", "yingke-mpv"];
pub const DESKTOP: &str = "io.github.amtoaer.Yingke.desktop";
pub const TREES: [&str; 4] = ["crates", "assets", "scripts", "packaging"];

pub fn release() -> Result<()> {
    fs::create_dir_all(dist())?;
    run(Command::new("cargo")
        .env("CARGO_TARGET_DIR", "target")
        .args(["build", "--locked", "--release", "--workspace", "--bins"]))?;
    for name in BINS {
        let tmp = dist().join(format!("{name}.tmp"));
        run(Command::new("install")
            .arg("-m755")
            .arg(Path::new("target/release").join(name))
            .arg(&tmp))?;
        run(Command::new("strip").arg("--strip-unneeded").arg(&tmp))?;
        fs::rename(tmp, dist().join(name))?;
    }
    run(Command::new(dist().join("yingke")).arg("--version"))?;
    run(Command::new("ls")
        .arg("-lh")
        .args(BINS.map(|b| dist().join(b))))?;
    Ok(())
}

pub fn write_sums(arch: Option<&str>) -> Result<()> {
    let binary = format!("{LINUX}.tar.zst");
    let source = format!("{NAME}-source.tar.zst");
    let mut files = Vec::from(BINS);
    files.extend([binary.as_str(), source.as_str(), "PKGBUILD"]);
    files.extend(arch);
    checksums(dist(), &files)?;
    Ok(())
}

pub fn package() -> Result<()> {
    for name in BINS {
        let file = dist().join(name);
        ensure!(
            file.is_file() && file.metadata()?.permissions().mode() & 0o111 != 0,
            "missing executable {name}, run cargo xtask release"
        );
    }
    let desktop = format!("packaging/{DESKTOP}");
    run(Command::new("desktop-file-validate").arg(&desktop))?;
    notices::write()?;
    let binary = format!("{LINUX}.tar.zst");
    let mut files = vec![
        "README.md",
        "LICENSE",
        "Cargo.lock",
        "docs",
        "licenses",
        "packaging/io.github.amtoaer.Yingke.svg",
        &desktop,
        "-C",
        "dist",
    ];
    files.extend(BINS);
    archive(dist(), LINUX, &binary, &files)?;
    let source = format!("{NAME}-source.tar.zst");
    let mut files = vec![
        "README.md",
        "LICENSE",
        "docs",
        "Cargo.toml",
        "Cargo.lock",
        "rust-toolchain.toml",
        ".gitignore",
        ".cargo/config.toml",
        "licenses",
        "samples",
        "vendor",
    ];
    files.extend(TREES);
    archive(dist(), NAME, &source, &files)?;
    let hash = digest(&dist().join(&binary))?;
    let template = fs::read_to_string("packaging/PKGBUILD")?;
    ensure!(
        template.contains("'SKIP'"),
        "missing PKGBUILD checksum placeholder"
    );
    fs::write(
        dist().join("PKGBUILD"),
        template.replace("'SKIP'", &format!("'{hash}'")),
    )?;
    write_sums(None)?;
    run(Command::new("ls")
        .current_dir(dist())
        .arg("-lh")
        .args(BINS)
        .args([binary, source]))?;
    Ok(())
}
