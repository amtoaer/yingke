//! Opt-in measurements. Only inspect the PIDs of this test's two processes.
use super::{
    desktop::{App, Desktop},
    field,
    server::{Fault, Server},
    sleep,
};
use anyhow::{Context, Result, ensure};
use std::{env, fs, path::Path, process::Command, time::Instant};

const MEDIA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/test-media");

fn media(codec: &str, switch: bool) -> Result<Desktop> {
    ensure!(
        matches!(codec, "h264" | "hevc"),
        "CODEC must be h264 or hevc"
    );
    let root = Path::new(MEDIA);
    let input = root.join(format!("{codec}-long.mp4"));
    let alt = root.join("hevc-long.mp4");
    let server = Server::with_media(Fault::None, &input, switch.then_some(alt.as_path()))
        .context("generate test media with cargo xtask fixtures")?;
    Desktop::start(server, 800)
}

fn fds(pid: u32) -> Result<usize> {
    Ok(fs::read_dir(format!("/proc/{pid}/fd"))?.count())
}

fn measure(app: &App<'_>, playing: bool) -> Result<()> {
    let seconds = env::var("SECONDS_TO_MEASURE")
        .unwrap_or_else(|_| "60".into())
        .parse::<u64>()?;
    ensure!((5..=600).contains(&seconds), "choose 5–600 seconds");
    let conf = |name| -> Result<f64> {
        Ok(
            String::from_utf8(Command::new("getconf").arg(name).output()?.stdout)?
                .trim()
                .parse()?,
        )
    };
    let hz = conf("CLK_TCK")?;
    let page = conf("PAGESIZE")?;
    let mut pids = vec![app.pid()];
    if playing {
        pids.push(app.worker()?);
    }
    let start = Instant::now();
    let mut initial = None;
    loop {
        let elapsed = start.elapsed().as_secs_f64();
        let (mut ticks, mut pages, mut descriptors) = (0., 0., 0);
        for pid in &pids {
            let data = fs::read_to_string(format!("/proc/{pid}/stat"))?;
            let values: Vec<_> = data
                .rsplit_once(')')
                .unwrap()
                .1
                .split_whitespace()
                .collect();
            ticks += values[11].parse::<f64>()? + values[12].parse::<f64>()?;
            pages += values[21].parse::<f64>()?;
            descriptors += fds(*pid)?;
        }
        let cpu = (ticks - *initial.get_or_insert(ticks)) * 100. / hz / elapsed.max(0.001);
        let rss = pages * page / 1048576.;
        println!("elapsed={elapsed:.2} cpu_pct={cpu:.2} rss_mib={rss:.1} fds={descriptors}");
        if let Ok(out) = Command::new("nvidia-smi")
            .args([
                "--query-gpu=power.draw,memory.used",
                "--format=csv,noheader,nounits",
            ])
            .output()
            && out.status.success()
        {
            println!(
                "board_watts, memory_mib: {}",
                String::from_utf8_lossy(&out.stdout).trim()
            );
        }
        if elapsed >= seconds as f64 {
            break;
        }
        sleep(((seconds as f64 - elapsed).min(30.) * 1000.).ceil() as u64);
    }
    Ok(())
}

#[test]
#[ignore = "opt-in idle measurement"]
fn idle() -> Result<()> {
    let desk = Desktop::new(Fault::None)?;
    let app = desk.launch(&["--history"])?;
    sleep(5000);
    measure(&app, false)?;
    assert!(!app.close()?.contains("player open"));
    Ok(())
}

#[test]
#[ignore = "opt-in steady-state measurement"]
fn soak() -> Result<()> {
    let codec = env::var("CODEC").unwrap_or_else(|_| "h264".into());
    let decoder = env::var("HWDEC").unwrap_or_else(|_| "auto".into());
    let desk = media(&codec, false)?;
    let mut app = desk.play("1", &["--hwdec", &decoder])?;
    app.direct(1, 1)?;
    sleep(3000);
    measure(&app, true)?;
    let log = app.close()?;
    let mut clocks = vec![];
    let mut rows = vec![];
    for line in log.lines().filter(|l| {
        l.starts_with("player tick session=1 ")
            && l.contains("path=Direct")
            && l.contains("pause=false")
            && !l.contains("audio=none")
    }) {
        let time = field(line, "pos")?;
        if time >= 3. {
            clocks.push((time - field(line, "audio")?).abs() * 1000.);
            rows.push(line);
        }
    }
    ensure!(rows.len() > 1, "insufficient Direct samples");
    let last = rows.last().unwrap();
    let span = |k| -> Result<f64> { Ok(field(last, k)? - field(rows[0], k)?) };
    let elapsed = span("pos")?;
    ensure!(elapsed > 0. && span("frames")? > 0. && !log.contains("session=2 "));
    clocks.sort_by(f64::total_cmp);
    println!(
        "{last}\nfps={:.2} drops={} p95_clock_diff_ms={:.1}",
        span("frames")? / elapsed,
        span("drops")?,
        clocks[clocks.len() * 95 / 100]
    );
    Ok(())
}

#[test]
#[ignore = "opt-in switching, scaling and seek stress"]
fn switch() -> Result<()> {
    let desk = media("h264", true)?;
    let mut app = desk.play("1", &[])?;
    let mut baseline = None;
    for i in 0..=20 {
        let ep = i % 2 + 1;
        let line = app.direct(i + 1, ep)?;
        let size = if ep == 1 { "1920x1080" } else { "1080x1920" };
        assert!(line.contains(size));
        let scale = [1., 1.25, 1.5, 2.][i as usize % 4];
        let mode = format!(
            "output HEADLESS-1 mode {}x{} scale {scale}",
            1280. * scale,
            800. * scale
        );
        desk.run("swaymsg", &["-q", &mode])?;
        sleep(400);
        let outputs: serde_json::Value =
            serde_json::from_slice(&desk.run("swaymsg", &["-t", "get_outputs", "-r"])?)?;
        assert_eq!(outputs[0]["scale"].as_f64(), Some(scale));
        assert_eq!(outputs[0]["rect"]["width"], 1280);
        assert_eq!(outputs[0]["rect"]["height"], 800);
        desk.key("Right")?;
        let mut advanced = false;
        for _ in 0..40 {
            sleep(150);
            let log = app.log()?;
            if let Some(last) = log
                .lines()
                .rev()
                .find(|s| s.starts_with("player tick ") && s.contains("path=Direct"))
                && field(last, "pos")? > field(&line, "pos")? + 4.
                && field(last, "frames")? > field(&line, "frames")?
            {
                advanced = true;
                break;
            }
        }
        ensure!(advanced, "seek failed at scale {scale}");
        let worker = app.worker()?;
        let parent = fds(app.pid())?;
        let total = parent + fds(worker)?;
        let (first, pid_fds, all_fds) = *baseline.get_or_insert((worker, parent, total));
        assert_eq!(first, worker);
        println!("switch={i} scale={scale} parent_fds={parent} fds={total}");
        if i == 20 {
            ensure!(
                parent <= pid_fds + 4 && total <= all_fds + 6,
                "descriptor growth"
            );
            break;
        }
        desk.key(if ep == 1 { "n" } else { "p" })?;
    }
    assert!(!app.close()?.contains("path=独立窗口"));
    Ok(())
}
