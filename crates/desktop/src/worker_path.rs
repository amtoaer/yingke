//! In the one-file package, keep libmpv in a separate process. Extract exactly
//! the paired executable to the app cache on first use. No download or shell.
use anyhow::{Result, ensure};
use std::path::PathBuf;

#[cfg(not(standalone))]
pub fn executable() -> Result<PathBuf> {
    let path = std::env::current_exe()?.with_file_name("yingke-mpv");
    ensure!(path.is_file(), "请将 yingke-mpv 放在映刻主程序旁");
    Ok(path)
}

#[cfg(standalone)]
pub fn executable() -> Result<PathBuf> {
    use anyhow::Context;
    const IMAGE: &[u8] = include_bytes!(env!("YINGKE_WORKER_PATH"));
    let dirs = directories::ProjectDirs::from("org", "yingke", "yingke")
        .context("无法确定播放器缓存目录")?;
    install(dirs.cache_dir().join("bin"), IMAGE)
}

#[cfg(bvc2_embedded)]
pub fn bvc2_executable() -> Result<Option<PathBuf>> {
    use anyhow::Context;
    const IMAGE: &[u8] = include_bytes!(env!("YINGKE_BVC2_FFMPEG_PATH"));
    let dirs = directories::ProjectDirs::from("org", "yingke", "yingke")
        .context("无法确定播放器缓存目录")?;
    Ok(Some(install_named(
        dirs.cache_dir().join("bin"),
        IMAGE,
        "yingke-bvc2-ffmpeg",
    )?))
}

#[cfg(not(bvc2_embedded))]
pub fn bvc2_executable() -> Result<Option<PathBuf>> {
    Ok(None)
}

#[cfg(any(test, standalone, bvc2_embedded))]
fn install(dir: PathBuf, bytes: &[u8]) -> Result<PathBuf> {
    install_named(dir, bytes, "yingke-mpv")
}

#[cfg(any(test, standalone, bvc2_embedded))]
fn install_named(dir: PathBuf, bytes: &[u8], name: &str) -> Result<PathBuf> {
    use std::{
        fs,
        io::Write,
        os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    };
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)?;
    let meta = dir.symlink_metadata()?;
    // SAFETY: getuid has no arguments or preconditions.
    ensure!(
        meta.is_dir() && meta.uid() == unsafe { libc::getuid() } && meta.mode() & 0o022 == 0,
        "播放组件缓存目录权限不安全"
    );
    let path = dir.join(format!("{name}-{}", env!("CARGO_PKG_VERSION")));
    if let Ok(info) = path.symlink_metadata()
        && info.is_file()
        && info.len() == bytes.len() as u64
        && info.permissions().mode() & 0o777 == 0o700
        && fs::read(&path).is_ok_and(|b| b == bytes)
    {
        return Ok(path);
    }
    let tmp = dir.join(format!(
        ".install-{}-{}",
        std::process::id(),
        yingke_store::now()
    ));
    let mut f = fs::OpenOptions::new()
        .write(true)
        .mode(0o700)
        .create_new(true)
        .open(&tmp)?;
    let result = (|| -> std::io::Result<()> {
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, &path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result?;
    Ok(path)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replace_only_our_cache_entry() {
        let dir = std::env::temp_dir().join(format!(
            "yingke-install-{}-{}",
            std::process::id(),
            yingke_store::now()
        ));
        let path = install(dir.clone(), b"sample").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"sample");
        install(dir.clone(), b"edited").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"edited");
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}
