use crate::dist::run;
use anyhow::{Result, bail};
use std::{fs, path::Path, process::Command};

pub fn filters(suites: &[&str]) -> Result<Vec<String>> {
    let mut filters = Vec::new();
    let suites = if suites.is_empty() {
        &["core"][..]
    } else {
        suites
    };
    for &suite in suites {
        match suite {
            "core" => filters.extend(["core::".into(), "worker::".into()]),
            "worker" | "ui" | "platform" | "stress" => filters.push(format!("{suite}::")),
            "idle" | "soak" | "switch" => filters.push(format!("stress::{suite}")),
            _ => bail!("Unknown suite: {suite}"),
        }
    }
    Ok(filters)
}

pub fn run_tests(filters: &[String], worker: Option<&Path>) -> Result<()> {
    let mut build = Command::new("cargo");
    let mut test = Command::new("cargo");
    for cmd in [&mut build, &mut test] {
        cmd.env("CARGO_TARGET_DIR", "target/fixture");
    }
    run(build.args(["build", "--locked", "--release", "-p", "yingke-mpv"]))?;
    if let Some(worker) = worker {
        test.env("TEST_WORKER", worker);
    }
    run(test
        .args(["test", "--locked", "--release", "-p", "yingke-desktop"])
        .args(["--features", "test-fixture", "--test", "playback"])
        .args(["--", "--ignored", "--test-threads=1", "--nocapture"])
        .args(filters))?;
    Ok(())
}

fn probe(path: &Path) -> Result<()> {
    run(Command::new("ffprobe")
        .args(["-v", "error", "-show_entries"])
        .arg("stream=codec_name,width,height,r_frame_rate,sample_rate")
        .args(["-of", "compact"])
        .arg(path))?;
    Ok(())
}

fn needs_update(input: &Path, output: &Path) -> Result<bool> {
    if !output.try_exists()? {
        return Ok(true);
    }
    let saved = output.metadata()?;
    Ok(saved.len() == 0 || input.metadata()?.modified()? > saved.modified()?)
}

pub fn fixtures() -> Result<()> {
    let dir = Path::new("target/test-media");
    fs::create_dir_all(dir)?;
    let input = Path::new("samples/暮色列车.mp4");
    probe(input)?;
    for (codec, filter) in [
        ("h264", "scale=1920:1080,setsar=1"),
        ("hevc", "crop=404:720,scale=1080:1920,setsar=1"),
    ] {
        let clip = dir.join(format!("{codec}.mp4"));
        let long = dir.join(format!("{codec}-long.mp4"));
        if needs_update(input, &clip)? {
            run(Command::new("ffmpeg")
                .args(["-y", "-nostdin", "-loglevel", "error", "-i"])
                .arg(input)
                .args(["-t", "8", "-vf", filter, "-pix_fmt", "yuv420p"])
                .args([
                    "-c:v",
                    &format!("{codec}_nvenc"),
                    "-preset",
                    "p1",
                    "-g",
                    "24",
                ])
                .args([
                    "-b:v", "1800k", "-maxrate", "2M", "-bufsize", "4M", "-c:a", "copy",
                ])
                .arg(&clip))?;
        }
        probe(&clip)?;
        if needs_update(&clip, &long)? {
            run(Command::new("ffmpeg")
                .args(["-nostdin", "-y", "-loglevel", "error"])
                .args(["-stream_loop", "-1", "-i"])
                .arg(&clip)
                .args(["-t", "620", "-c", "copy", "-movflags", "+faststart"])
                .arg(long))?;
        }
    }
    Ok(())
}

#[test]
fn default_and_combined_suites() {
    assert_eq!(filters(&[]).unwrap(), ["core::", "worker::"]);
    assert_eq!(
        filters(&["core", "ui", "soak"]).unwrap(),
        ["core::", "worker::", "ui::", "stress::soak"]
    );
    assert!(filters(&["worker", "unknown"]).is_err());
}
