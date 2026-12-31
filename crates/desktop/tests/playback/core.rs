use super::{
    desktop::Desktop,
    field,
    server::{Fault, SID},
    sleep,
};
use anyhow::{Result, ensure};
use serde_json::Value;
use std::time::Instant;

fn resume(desktop: &Desktop, ep: u32, saved: f64) -> Result<()> {
    let (id, position, done): (String, f64, bool) = desktop.db()?.query_row(
        "SELECT episode_id,position,done FROM progress WHERE show_id=? AND idx=?",
        (SID, ep - 1),
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    assert_eq!(id, format!("episode:{SID}:{ep}"));
    assert!(!done && (position - saved).abs() < 0.5);
    let mut app = desktop.launch(&["--show", SID, "--continue", "--paused"])?;
    let first = app.direct(1, ep)?;
    assert!(first.contains("pause=true") && (field(&first, "pos")? - saved).abs() < 0.5);
    app.close()?;
    Ok(())
}

fn brightness(desk: &Desktop) -> Result<f64> {
    let ppm = desk.run("grim", &["-t", "ppm", "-g", "110,310 700x244", "-"])?;
    let rgb = ppm.splitn(4, |&b| b == b'\n').nth(3).unwrap();
    Ok(rgb.iter().map(|&n| n as u64).sum::<u64>() as f64 / rgb.len() as f64)
}

#[test]
#[ignore = "requires headless Sway and grim"]
fn autoplay_and_resume() -> Result<()> {
    let desk = Desktop::new(Fault::Restricted)?;
    let mut app = desk.play("1", &[])?;
    app.direct(1, 1)?;
    let worker = app.worker()?;
    for _ in 0..50 {
        if desk.server.count("item 2-1") >= 2 {
            break;
        }
        sleep(100);
    }
    assert_eq!(desk.server.count("play 2"), 1);
    assert_eq!(desk.server.count("item 2-1"), 2);
    assert!(!app.log()?.contains("player eof"));
    desk.pointer.drag(512, 841, 736)?;
    let start = Instant::now();
    while !app.log()?.contains("player tick session=2 ") && start.elapsed().as_secs() < 6 {
        let level = brightness(&desk)?;
        ensure!(level > 30., "dark frame during autoplay: {level}");
    }
    app.wait("player eof session=1 ep=1 ")?;
    app.wait("player advance session=2 ep=2 .*path=Direct")?;
    app.wait("player tick session=2 ep=2 .*audio=[0-9].*path=Direct")?;
    assert_eq!(desk.server.count("item 2-1"), 2);
    app.wait("comments session=2 count=18")?;
    assert_eq!(app.worker()?, worker);
    desk.key("space")?;
    app.wait("session=2 ep=2 .*pause=true .*path=Direct")?;
    desk.pointer.drag(179, 431, 736)?;
    let line = app.wait(r"session=2 ep=2 pos=1[0-3]\..*pause=true .*path=Direct")?;
    app.close()?;
    let done: bool = desk
        .db()?
        .query_row("SELECT done FROM progress WHERE idx=0", [], |r| r.get(0))?;
    assert!(done);
    for ep in 1..=3 {
        assert_eq!(desk.server.count(&format!("play {ep}")), 1);
    }
    assert_eq!(desk.server.count("item 3-1"), 0);
    resume(&desk, 2, field(&line, "pos")?)?;
    assert!(desk.server.count("item 2-2") > 0);
    Ok(())
}

#[test]
#[ignore = "requires headless Sway"]
fn quality_change_and_manual_switch() -> Result<()> {
    let desk = Desktop::new(Fault::None)?;
    let mut app = desk.play("1", &["--paused"])?;
    app.direct(1, 1)?;
    let worker = app.worker()?;
    for ep in 2..=4 {
        desk.key("n")?;
        let first = app.direct(ep, ep)?;
        if ep == 4 && !first.contains("pause=true") {
            desk.key("space")?;
        }
        assert_eq!(app.worker()?, worker);
    }
    app.wait("stream source=catalogue session=4 ep=4 .*refreshed=true")?;
    app.wait("comments session=4 count=18")?;
    app.wait("session=4 ep=4 .*pause=true .*path=Direct")?;
    desk.pointer.drag(179, 431, 736)?;
    let line = app.wait(r"session=4 ep=4 pos=1[0-3]\..*pause=true .*path=Direct")?;
    desk.pointer.click(660, 768)?;
    sleep(650);
    desk.pointer.click(774, 305)?;
    app.wait("stream source=catalogue session=5 ep=4 .*quality=720")?;
    let next = app.direct(5, 4)?;
    let pos = field(&line, "pos")?;
    ensure!(next.contains("pause=true") && (field(&next, "pos")? - pos).abs() < 0.5);
    app.close()?;
    assert_eq!(desk.server.count("play 4"), 3);
    assert_eq!(desk.server.count("quality 1080"), 1);
    assert_eq!(desk.server.count("item 4-1"), 0);
    resume(&desk, 4, pos)
}

#[test]
#[ignore = "requires headless Sway"]
fn autoplay_off() -> Result<()> {
    let desk = Desktop::new(Fault::None)?;
    let mut app = desk.play("1", &["--paused"])?;
    app.direct(1, 1)?;
    desk.pointer.click(1016, 764)?;
    desk.key("space")?;
    desk.pointer.drag(512, 841, 736)?;
    app.wait("player eof session=1 ep=1 ")?;
    sleep(800);
    assert!(!app.close()?.contains("session=2"));
    assert_eq!(desk.server.count("play 2"), 0);
    Ok(())
}

#[test]
#[ignore = "requires headless Sway"]
fn protected_episode_and_errors() -> Result<()> {
    let desk = Desktop::new(Fault::Restricted)?;
    let mut app = desk.play("2", &[])?;
    app.direct(1, 2)?;
    desk.pointer.drag(512, 841, 736)?;
    app.wait("player eof session=1 ep=2 ")?;
    app.wait("stream unavailable session=2 ep=3 .*许可")?;
    assert!(!app.close()?.contains("player open session=2"));
    for (ep, reason) in [("5", "当前来源需要授权"), ("6", "请求过于频繁")] {
        let mut app = desk.play(ep, &[])?;
        app.wait(&format!("stream unavailable session=1 ep={ep} .*{reason}"))?;
        assert!(!app.close()?.contains("player open"));
    }
    for ep in [3, 5, 6] {
        assert_eq!(desk.server.count(&format!("play {ep}")), 1);
        assert_eq!(desk.server.count(&format!("item {ep}-1")), 0);
    }
    Ok(())
}

#[test]
#[ignore = "requires headless Sway"]
fn rejected_media() -> Result<()> {
    let desk = Desktop::new(Fault::MediaDenied)?;
    let mut app = desk.play("1", &[])?;
    app.wait("worker error .*片源加载失败")?;
    sleep(1500);
    let log = app.close()?;
    assert_eq!(log.matches("player open ").count(), 1);
    assert!(!log.contains("path=独立窗口"));
    assert_eq!(desk.server.count("item 1-1"), 2);
    assert_eq!(
        desk.db()?
            .query_row("SELECT count(*) FROM progress", [], |r| r.get::<_, i64>(0))?,
        0
    );
    Ok(())
}

#[test]
#[ignore = "requires headless Sway"]
fn worker_recovery() -> Result<()> {
    let desk = Desktop::new(Fault::None)?;
    let mut app = desk.play("1", &[])?;
    app.direct(1, 1)?;
    let worker = app.worker()?;
    desk.run("kill", &["-KILL", &worker.to_string()])?;
    app.wait("session=2 ep=1 .*audio=[0-9].*size=[1-9].*path=独立窗口")?;
    assert_ne!(worker, app.worker()?);
    app.close()?;
    Ok(())
}

#[test]
#[ignore = "requires headless Sway and grim"]
fn motion_with_comments() -> Result<()> {
    let desk = Desktop::new(Fault::None)?;
    let mut app = desk.play("1", &[])?;
    app.wait("comments session=1 count=18")?;
    app.wait(r"session=1 ep=1 pos=[5-7]\..*path=Direct")?;
    let start = Instant::now();
    let mut levels = vec![];
    while start.elapsed().as_secs() < 7 {
        let x = 150 + 60 * (levels.len() as u32 % 20).abs_diff(10);
        desk.pointer.motion(x, 410)?;
        levels.push(brightness(&desk)?);
    }
    levels.sort_by(f64::total_cmp);
    ensure!(
        levels.len() >= 24 && levels[0] > 30. && levels.last().unwrap() - levels[0] < 15.,
        "brightness {levels:?}"
    );
    app.wait(r"session=1 ep=1 pos=1[2-9]\..*path=Direct")?;
    app.close()?;
    Ok(())
}

#[test]
#[ignore = "requires headless Sway"]
fn playback_keys() -> Result<()> {
    let desk = Desktop::new(Fault::None)?;
    let mut app = desk.play("1", &[])?;
    app.direct(1, 1)?;
    desk.key("f")?;
    sleep(600);
    for key in ["Escape", "d", "bracketright", "Up", "m", "i", "i", "space"] {
        desk.key(key)?;
    }
    app.wait("session=1 ep=1 .*pause=true .*path=Direct")?;
    app.close()?;
    let settings: String =
        desk.db()?
            .query_row("SELECT json FROM prefs WHERE key='settings'", [], |r| {
                r.get(0)
            })?;
    let settings: yingke_core::Settings = serde_json::from_str(&settings)?;
    assert!(settings.muted && !settings.comments);
    assert_eq!(settings.volume, 60.);
    assert_eq!(settings.speed, 1.25);
    Ok(())
}

#[test]
#[ignore = "requires headless Sway and grim"]
fn picture_in_picture() -> Result<()> {
    fn pip(node: &Value) -> Option<&Value> {
        if node["name"] == "映刻 · 小窗播放" {
            return Some(node);
        }
        ["nodes", "floating_nodes"]
            .into_iter()
            .flat_map(|key| node[key].as_array().into_iter().flatten())
            .find_map(pip)
    }

    let desk = Desktop::new(Fault::None)?;
    let mut app = desk.play("1", &["--paused"])?;
    app.direct(1, 1)?;
    let worker = app.worker()?;
    let wait_for_pip = |size: Option<(u32, u32)>| -> Result<()> {
        let start = Instant::now();
        loop {
            let tree = serde_json::from_slice(&desk.run("swaymsg", &["-t", "get_tree", "-r"])?)?;
            match (pip(&tree), size) {
                (Some(window), Some((w, h))) => {
                    assert_eq!(window["type"], "floating_con");
                    if window["window_rect"]["width"] == w && window["window_rect"]["height"] == h {
                        return Ok(());
                    }
                }
                (None, None) => return Ok(()),
                _ => {}
            }
            ensure!(
                start.elapsed().as_secs() < 5,
                "waiting for small window {size:?}, found {:?}",
                pip(&tree).map(|window| &window["window_rect"])
            );
            sleep(80);
        }
    };

    desk.pointer.click(788, 30)?;
    let initial = Some((320, 180));
    wait_for_pip(initial)?;
    desk.pointer.motion(600, 400)?;
    desk.run("swaymsg", &["-q", "seat seat0 cursor press button3"])?;
    desk.run("swaymsg", &["-q", "seat seat0 cursor release button3"])?;
    wait_for_pip(None)?;
    desk.key("w")?;
    wait_for_pip(initial)?;
    let enlarged = Some((640, 340));
    desk.pointer.drag(796, 1116, 400)?;
    wait_for_pip(Some((640, 180)))?;
    desk.pointer.drag_to((650, 487), (650, 647))?;
    wait_for_pip(enlarged)?;
    desk.pointer.drag_to((1116, 647), (796, 487))?;
    wait_for_pip(initial)?;
    desk.pointer.drag_to((796, 487), (1116, 647))?;
    wait_for_pip(enlarged)?;
    desk.pointer.drag(590, 995, 590)?;
    app.wait(r"session=1 ep=1 pos=19\..*pause=true .*path=Direct")?;
    desk.key("d")?;
    desk.pointer.click(800, 622)?;
    app.wait("player eof session=1 ep=1 ")?;
    app.wait(r"session=2 ep=2 pos=[4-8]\..*path=Direct")?;
    wait_for_pip(enlarged)?;
    let frame = || desk.run("grim", &["-t", "ppm", "-g", "480,310 640x340", "-"]);
    let first = frame()?;
    sleep(350);
    ensure!(first != frame()?, "small window stopped presenting frames");
    assert!(!app.log()?.contains("comments session=2"));
    desk.key("Escape")?;
    wait_for_pip(None)?;
    app.wait("comments session=2 count=18")?;
    assert_eq!(app.worker()?, worker);

    desk.key("space")?;
    desk.pointer.click(1016, 764)?;
    desk.pointer.drag(512, 826, 736)?;
    desk.key("w")?;
    wait_for_pip(enlarged)?;
    desk.run("swaymsg", &["-q", "resize grow height 70 px"])?;
    wait_for_pip(Some((640, 410)))?;
    desk.key("space")?;
    app.wait("player eof session=2 ep=2 ")?;
    wait_for_pip(None)?;
    assert!(!app.close()?.contains("session=3"));
    let mut restarted = desk.play("1", &["--paused"])?;
    restarted.direct(1, 1)?;
    desk.key("w")?;
    wait_for_pip(Some((640, 410)))?;
    desk.key("Escape")?;
    wait_for_pip(None)?;
    restarted.close()?;
    Ok(())
}
