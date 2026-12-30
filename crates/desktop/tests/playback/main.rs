mod core;
mod desktop;
mod platform;
mod pointer;
mod server;
mod stress;
mod ui;
mod worker;

use anyhow::{Result, ensure};
use std::{
    path::{Path, PathBuf},
    process::Child,
    thread,
    time::{Duration, Instant},
};

const APP: &str = env!("CARGO_BIN_EXE_yingke");

fn worker_path() -> PathBuf {
    Path::new(APP).with_file_name("yingke-mpv")
}

struct Process(Child);
impl Process {
    fn finish(&mut self) -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(8);
        while self.0.try_wait()?.is_none() {
            ensure!(Instant::now() < deadline, "process did not close");
            thread::sleep(Duration::from_millis(50));
        }
        ensure!(self.0.wait()?.success(), "process failed");
        Ok(())
    }
}
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn sleep(ms: u64) {
    thread::sleep(Duration::from_millis(ms));
}

fn field(line: &str, key: &str) -> Result<f64> {
    let value = line
        .split_whitespace()
        .filter_map(|s| s.split_once('='))
        .find(|(k, _)| *k == key)
        .ok_or_else(|| anyhow::anyhow!("missing {key} in {line}"))?
        .1;
    Ok(value.parse()?)
}
