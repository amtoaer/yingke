use crate::{
    bytevc2,
    dist::{output, run, verify},
    package::{self, BINS, DESKTOP, LINUX, NAME, TREES, dist},
    playback,
};
use anyhow::{Context, Result, bail, ensure};
use std::{
    fs, io,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::Command,
};

fn unpack(dir: &Path, file: &str, dest: &Path) -> Result<()> {
    run(Command::new("bsdtar")
        .arg("-xf")
        .arg(dir.join(file))
        .arg("-C")
        .arg(dest))?;
    Ok(())
}

fn compare(a: &Path, b: &Path) -> Result<()> {
    run(Command::new("diff")
        .args(["-qr", "-x", "__pycache__", "-x", "*.pyc"])
        .arg(a)
        .arg(b))?;
    Ok(())
}

fn private(name: &str) -> bool {
    matches!(
        name,
        ".git" | "target" | "device.json" | "profile.json" | ".netrc"
    ) || name.starts_with(".env")
        || name.contains(".sqlite")
        || [".key", ".pem", ".log", ".db", ".cookie", ".har"]
            .iter()
            .any(|s| name.ends_with(s))
}

fn inspect(root: &Path, sample: Option<&Path>) -> Result<Vec<PathBuf>> {
    let mut dirs = vec![root.to_owned()];
    let mut executables = Vec::new();
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            let name = entry.file_name();
            ensure!(
                !private(&name.to_string_lossy()),
                "unexpected file {}",
                path.display()
            );
            let kind = entry.file_type()?;
            if kind.is_dir() {
                dirs.push(path);
            } else if kind.is_file() {
                if let Some(ext) = path.extension().and_then(|ext| ext.to_str())
                    && matches!(
                        ext.to_ascii_lowercase().as_str(),
                        "mp4" | "mkv" | "webm" | "m4s"
                    )
                {
                    ensure!(
                        Some(path.as_path()) == sample,
                        "unexpected media {}",
                        path.display()
                    );
                }
                if entry.metadata()?.permissions().mode() & 0o111 != 0 {
                    executables.push(path);
                }
            }
        }
    }
    executables.sort();
    Ok(executables)
}

fn pair(root: &Path, bin: &Path, sample: Option<&Path>) -> Result<()> {
    ensure!(
        inspect(root, sample)? == BINS.map(|b| bin.join(b)),
        "unexpected executables in {}",
        root.display()
    );
    for name in BINS {
        run(Command::new("cmp")
            .arg(dist().join(name))
            .arg(bin.join(name)))?;
    }
    let app = bin.join("yingke");
    run(Command::new(&app).arg("--version"))?;
    let help = output(Command::new(&app).arg("--help"))?;
    ensure!(
        help.contains("--window")
            && help.contains("--hwdec")
            && !help.contains("--episode")
            && !help.contains("--search")
            && !help.contains("--api")
            && !help.contains("--app"),
        "unexpected CLI options"
    );
    let status = Command::new("grep")
        .args(["-aq", "YINGKE_FIXTURE_PORT"])
        .arg(app)
        .status()?;
    ensure!(
        status.code() == Some(1),
        "test fixture found or binary scan failed"
    );
    Ok(())
}

fn arch(stage: &Path, linux: &Path) -> Result<()> {
    match Command::new("makepkg").arg("--version").output() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            println!("SKIP Arch package (makepkg not installed)");
            return Ok(());
        }
        result => ensure!(result?.status.success(), "makepkg --version failed"),
    }
    let build = stage.join("build");
    let root = stage.join("arch");
    let xdg = stage.join("xdg");
    for dir in [&build, &root, &xdg] {
        fs::create_dir(dir)?;
    }
    let conf = stage.join("makepkg.conf");
    fs::copy(dist().join("PKGBUILD"), build.join("PKGBUILD"))?;
    let archive = format!("{LINUX}.tar.zst");
    symlink(dist().join(&archive).canonicalize()?, build.join(&archive))?;
    let mut config = fs::read_to_string("/etc/makepkg.conf")?;
    config.push_str("\nCOMPRESSZST=(zstd -c -T0 -3 -)\nPACKAGER=\"Yingke local build <build@localhost.invalid>\"\n");
    fs::write(&conf, config)?;
    run(Command::new("makepkg")
        .current_dir(&build)
        .env("XDG_CONFIG_HOME", xdg)
        .env("PKGDEST", &build)
        .env("BUILDDIR", &build)
        .env("SRCDEST", &build)
        .arg("--config")
        .arg(&conf)
        .args(["--nosign", "--noconfirm", "--clean", "--nocheck"]))?;
    let mut archives = Vec::new();
    for entry in fs::read_dir(&build)? {
        let file = entry?.file_name().to_string_lossy().into_owned();
        if file.starts_with(&format!("{NAME}-")) && file.ends_with(".pkg.tar.zst") {
            archives.push(file);
        }
    }
    let [file] = archives.as_slice() else {
        bail!("expected one Arch archive")
    };
    unpack(&build, file, &root)?;
    pair(&root, &root.join("usr/bin"), None)?;
    run(Command::new("desktop-file-validate")
        .arg(root.join("usr/share/applications").join(DESKTOP)))?;
    compare(
        &linux.join("licenses"),
        &root.join("usr/share/doc/yingke/licenses"),
    )?;
    fs::copy(build.join(file), dist().join(file))?;
    package::write_sums(Some(file))?;
    println!("PASS Arch binary pair and desktop entry");
    Ok(())
}

fn component(stage: &Path) -> Result<()> {
    let dir = dist().join("bytevc2");
    if !dir.is_dir() {
        return Ok(());
    }
    verify(&dir)?;
    let name = bytevc2::NAME;
    let linux = format!("{name}-linux-x86_64");
    unpack(&dir, &format!("{linux}.tar.zst"), stage)?;
    unpack(&dir, &format!("{name}-source.tar.zst"), stage)?;
    bytevc2::verify_converter(&stage.join(linux).join("yingke-bvc2-ffmpeg"))?;
    let source = stage.join(name);
    for path in bytevc2::BUILD_FILES.into_iter().chain([bytevc2::PATCH]) {
        compare(Path::new(path), &source.join(path))?;
    }
    let dir = source.join("build/bytevc2/x64");
    let sources = bytevc2::verify_sources(&dir)?;
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        ensure!(
            sources.contains(&path),
            "unexpected source {}",
            path.display()
        );
    }
    println!("PASS optional ByteVC2 component and sources");
    Ok(())
}

pub fn packages() -> Result<()> {
    fs::create_dir_all("target")?;
    let temp = tempfile::Builder::new()
        .prefix("archive-check.")
        .tempdir_in("target")?;
    let stage = temp.path();
    verify(dist())?;
    unpack(dist(), &format!("{LINUX}.tar.zst"), stage)?;
    unpack(dist(), &format!("{NAME}-source.tar.zst"), stage)?;
    let linux = stage.join(LINUX);
    let source = stage.join(NAME);
    let sample = "samples/暮色列车.mp4";
    for file in [
        "Cargo.toml",
        "Cargo.lock",
        "README.md",
        "LICENSE",
        ".cargo/config.toml",
        sample,
    ]
    .into_iter()
    .chain(TREES)
    {
        compare(Path::new(file), &source.join(file))?;
    }
    let status = Command::new("grep")
        .args([
            "-rIlE",
            "--",
            r"-----BEGIN .*PRIVATE KEY-----|/home/[^ /]+/|https?://[^[:space:]]+\.mp4\?",
        ])
        .arg(linux.join("docs"))
        .status()
        .context("scan release docs")?;
    ensure!(
        status.code() == Some(1),
        "private data found or docs scan failed"
    );
    pair(stage, &linux, Some(&source.join(sample)))?;
    run(Command::new("desktop-file-validate").arg(linux.join("packaging").join(DESKTOP)))?;
    ensure!(
        linux.join("licenses/LICENSE-Rune").is_file(),
        "missing Rune license"
    );
    for file in ["licenses/cargo-packages.txt", "licenses/cargo-notices.txt"] {
        ensure!(linux.join(file).metadata()?.len() > 0, "empty {file}");
        compare(&linux.join(file), &source.join(file))?;
    }
    playback::run_tests(
        &playback::filters(&["worker"])?,
        Some(&linux.join("yingke-mpv")),
    )?;
    println!("PASS Linux binary pair, worker playback and source archive");
    arch(stage, &linux)?;
    component(stage)
}

#[test]
fn archive_rejects_private_files_and_extra_media() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let sample = root.join("sample.mp4");
    fs::write(&sample, [])?;
    fs::create_dir(root.join("docs"))?;
    assert!(inspect(root, Some(&sample))?.is_empty());
    assert!(inspect(root, None).is_err());
    for file in [
        "clip.M4S",
        "data.sqlite3-wal",
        ".env.local",
        "device.json",
        "test.key",
    ] {
        let path = root.join("docs").join(file);
        fs::write(&path, [])?;
        assert!(inspect(root, Some(&sample)).is_err(), "{file}");
        fs::remove_file(path)?;
    }
    Ok(())
}
