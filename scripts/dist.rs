use std::{
    fs,
    io::{Error, Result},
    path::Path,
    process::{Command, ExitStatus, Stdio},
};

fn check(command: &Command, status: ExitStatus) -> Result<()> {
    if !status.success() {
        return Err(Error::other(format!("{command:?} failed with {status}")));
    }
    Ok(())
}

pub fn run(command: &mut Command) -> Result<()> {
    let status = command
        .status()
        .map_err(|e| Error::other(format!("{command:?}: {e}")))?;
    check(command, status)
}

pub fn output(command: &mut Command) -> Result<String> {
    let out = command
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| Error::other(format!("{command:?}: {e}")))?;
    check(command, out.status)?;
    String::from_utf8(out.stdout).map_err(Error::other)
}

pub fn archive(dir: &Path, prefix: &str, name: &str, files: &[&str]) -> Result<()> {
    let mut tar = Command::new("tar");
    tar.args([
        "--sort=name",
        "--numeric-owner",
        "--owner=0",
        "--group=0",
        "--mtime=@0",
        "--exclude=__pycache__",
        "--exclude=*.pyc",
    ])
    .arg(format!("--transform=s|^|{prefix}/|"))
    .args(["-cf", "-"])
    .args(files)
    .stdout(Stdio::piped());
    let mut child = tar.spawn()?;
    let compressed = run(Command::new("zstd")
        .args(["-q", "-T0", "-3", "-f", "-o"])
        .arg(dir.join(name))
        .stdin(child.stdout.take().expect("piped tar output")));
    let status = child.wait()?;
    compressed?;
    check(&tar, status)
}

pub fn digest(path: &Path) -> Result<String> {
    let digest = output(Command::new("sha256sum").arg(path))?;
    digest
        .split_whitespace()
        .next()
        .map(str::to_owned)
        .ok_or_else(|| Error::other("missing SHA-256 digest"))
}

pub fn checksums(dir: &Path, files: &[&str]) -> Result<()> {
    let sums = output(Command::new("sha256sum").current_dir(dir).args(files))?;
    fs::write(dir.join("SHA256SUMS"), sums)?;
    verify(dir)
}

pub fn verify(dir: &Path) -> Result<()> {
    run(Command::new("sha256sum")
        .current_dir(dir)
        .args(["--check", "SHA256SUMS"]))
}
