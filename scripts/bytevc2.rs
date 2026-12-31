use crate::dist::{archive, checksums, digest, output, run};
use std::{
    env, fs,
    io::{Error, Result},
    path::{Path, PathBuf},
    process::Command,
};

pub const NAME: &str = "yingke-bvc2-ffmpeg-0.2.1";
pub const PATCH: &str = "vendor/bytevc2/0001-add-bvc2-decoder.patch";
pub const BUILD_FILES: [&str; 3] = [
    "scripts/rebuild.rs",
    "scripts/bytevc2.rs",
    "scripts/dist.rs",
];

struct Source {
    repo: &'static str,
    commit: &'static str,
    sha256: &'static str,
}

const X264: Source = Source {
    repo: "mirror/x264",
    commit: "b35605ace3ddf7c1a5d67a2eb553f034aef41d55",
    sha256: "cd71a7515b0e9a012e1ac9b1f8415bebcaf6fc97d4db32286642ac4c0fbe24f9",
};
const FFMPEG: Source = Source {
    repo: "jellyfin/jellyfin-ffmpeg",
    commit: "f6e945886e17c2cf882143bd98222b1bd66ffe28",
    sha256: "05ed62f673ab735cf798870cd3eb31f3588286194fa4f000f2279e21059fd7d1",
};

impl Source {
    fn path(&self, dir: &Path) -> PathBuf {
        dir.join(format!("{}.tar.gz", self.commit))
    }

    fn verify(&self, path: &Path) -> Result<()> {
        if digest(path)? != self.sha256 {
            return Err(Error::other(format!(
                "SHA-256 mismatch: {}",
                path.display()
            )));
        }
        Ok(())
    }

    fn fetch(&self, dir: &Path, work: &Path) -> Result<()> {
        let path = self.path(dir);
        if path.is_file() {
            return self.verify(&path);
        }
        let temp = self.path(work);
        run(Command::new("curl")
            .arg("-fsSL")
            .arg(format!(
                "https://codeload.github.com/{}/tar.gz/{}",
                self.repo, self.commit
            ))
            .arg("-o")
            .arg(&temp))?;
        self.verify(&temp)?;
        fs::copy(temp, path)?;
        Ok(())
    }

    fn extract(&self, dir: &Path, dest: &Path) -> Result<()> {
        fs::create_dir(dest)?;
        run(Command::new("tar")
            .arg("-xzf")
            .arg(self.path(dir))
            .arg("-C")
            .arg(dest)
            .arg("--strip-components=1"))
    }
}

pub fn verify_converter(bin: &Path) -> Result<()> {
    let decoders = output(Command::new(bin).args(["-hide_banner", "-decoders"]))?;
    let encoders = output(Command::new(bin).args(["-hide_banner", "-encoders"]))?;
    if !decoders.contains(" bvc2 ")
        || !decoders.contains(" hevc ")
        || !encoders.contains(" libx264 ")
    {
        return Err(Error::other(
            "expected bvc2 and hevc decoders and libx264 encoder",
        ));
    }
    Ok(())
}

fn compile(dir: &Path, work: &Path) -> Result<()> {
    let prefix = work.join("x264-install");
    let x264 = work.join("x264");
    let ffmpeg = work.join("ffmpeg");
    let command = |name: &str, cwd: &Path| {
        let mut cmd = if cfg!(windows) && name == "./configure" {
            let mut bash = Command::new("bash");
            bash.arg(name);
            bash
        } else {
            Command::new(name)
        };
        cmd.current_dir(cwd);
        if cfg!(windows) {
            cmd.env("CC", "clang").env("CXX", "clang++");
        }
        cmd
    };
    X264.fetch(dir, work)?;
    FFMPEG.fetch(dir, work)?;
    X264.extract(dir, &x264)?;
    run(command("./configure", &x264)
        .arg(format!("--prefix={}", prefix.display()))
        .args(["--enable-static", "--disable-cli", "--disable-asm"]))?;
    run(command("make", &x264).arg("-j4"))?;
    run(command("make", &x264).arg("install"))?;

    FFMPEG.extract(dir, &ffmpeg)?;
    run(Command::new("patch")
        .current_dir(&ffmpeg)
        .arg("-p1")
        .stdin(fs::File::open(PATCH)?))?;
    let pkg_config = prefix.join("lib/pkgconfig");
    let mut configure = command("./configure", &ffmpeg);
    configure.env("PKG_CONFIG_PATH", &pkg_config).args([
        "--disable-everything",
        "--disable-doc",
        "--disable-debug",
        "--disable-autodetect",
        "--disable-asm",
        "--disable-ffplay",
        "--disable-ffprobe",
        "--enable-ffmpeg",
        "--enable-static",
        "--disable-shared",
        "--enable-protocol=file,pipe",
        "--enable-demuxer=mov",
        "--enable-muxer=mp4",
        "--enable-decoder=bvc2,hevc,aac",
        "--enable-parser=hevc",
        "--enable-encoder=libx264,aac",
        "--enable-libx264",
        "--enable-filter=scale,format,aresample",
        "--enable-gpl",
        "--enable-version3",
        "--pkg-config-flags=--static",
    ]);
    if cfg!(windows) {
        configure.args(["--cc=clang", "--cxx=clang++", "--extra-ldflags=-static"]);
    }
    run(&mut configure)?;
    let binary = format!("ffmpeg{}", env::consts::EXE_SUFFIX);
    run(command("make", &ffmpeg)
        .env("PKG_CONFIG_PATH", pkg_config)
        .args(["-j4", &binary]))?;
    let exe = ffmpeg.join(&binary);
    verify_converter(&exe)?;
    run(Command::new("install")
        .arg("-m755")
        .arg(exe)
        .arg(dir.join(format!("yingke-bvc2-{binary}"))))
}

pub fn verify_sources(dir: &Path) -> Result<[PathBuf; 2]> {
    let sources = [X264, FFMPEG];
    for src in &sources {
        src.verify(&src.path(dir))?;
    }
    Ok(sources.map(|src| src.path(dir)))
}

fn package(dir: &Path) -> Result<()> {
    let dist = Path::new("dist/bytevc2");
    fs::create_dir_all(dist)?;
    let linux = format!("{NAME}-linux-x86_64");
    let binary = format!("{linux}.tar.zst");
    let source = format!("{NAME}-source.tar.zst");
    archive(
        dist,
        &linux,
        &binary,
        &[
            "LICENSE",
            "licenses/README.md",
            "vendor/bytevc2/README.md",
            "-C",
            "build/bytevc2/x64",
            "yingke-bvc2-ffmpeg",
        ],
    )?;
    let [x264, ffmpeg] = verify_sources(dir)?;
    let mut files = vec!["LICENSE", "licenses/README.md", "vendor/bytevc2"];
    files.extend(BUILD_FILES);
    files.extend([x264.to_str().unwrap(), ffmpeg.to_str().unwrap()]);
    archive(dist, NAME, &source, &files)?;
    checksums(dist, &[&binary, &source])
}

pub fn build() -> Result<()> {
    let arch = match env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "x64",
        _ => return Err(Error::other("unsupported architecture")),
    };
    if !matches!(env::consts::OS, "linux" | "macos" | "windows") {
        return Err(Error::other("unsupported platform"));
    }
    let dir = Path::new("build/bytevc2").join(arch);
    fs::create_dir_all(&dir)?;
    let work = env::temp_dir().join(format!("yingke-bytevc2-{}", std::process::id()));
    fs::create_dir(&work)?;
    let result = compile(&dir, &work);
    let cleaned = fs::remove_dir_all(work);
    result?;
    cleaned?;
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        package(&dir)?;
    }
    Ok(())
}
