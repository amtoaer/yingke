use super::{
    APP, Process,
    desktop::Desktop,
    server::{Fault, SID},
    sleep,
};
use anyhow::{Context, Result, ensure};
use mpris_server::zbus::blocking::{Proxy, connection, proxy::Builder};
use std::{fs, process::Stdio, time::Instant};

fn session_bus(desk: &Desktop) -> Result<Process> {
    let root = desk.server.dir.path();
    let config = root.join("bus.conf");
    fs::write(
        &config,
        format!(
            r#"<busconfig>
      <type>session</type><listen>unix:path={}/bus</listen><auth>EXTERNAL</auth>
      <policy context="default"><allow send_destination="*" eavesdrop="true"/>
      <allow receive_sender="*" eavesdrop="true"/><allow own="*"/></policy>
    </busconfig>"#,
            root.display()
        ),
    )?;
    let bus = Process(
        desk.command("dbus-daemon")
            .args(["--nofork", "--config-file"])
            .arg(config)
            .spawn()?,
    );
    for _ in 0..50 {
        if root.join("bus").exists() {
            break;
        }
        sleep(100);
    }
    ensure!(root.join("bus").exists());
    Ok(bus)
}

fn media_proxies(desk: &Desktop) -> Result<(Proxy<'static>, Proxy<'static>)> {
    let address = format!("unix:path={}/bus", desk.server.dir.path().display());
    let conn = connection::Builder::address(address.as_str())?.build()?;
    let proxy = |interface| {
        Builder::<Proxy>::new(&conn)
            .destination("org.mpris.MediaPlayer2.yingke")?
            .path("/org/mpris/MediaPlayer2")?
            .interface(interface)?
            .uncached_properties(&["Position"])
            .build()
    };
    Ok((
        proxy("org.mpris.MediaPlayer2")?,
        proxy("org.mpris.MediaPlayer2.Player")?,
    ))
}

#[test]
#[ignore = "requires headless Sway and D-Bus"]
fn mpris() -> Result<()> {
    use mpris_server::zbus::zvariant::{OwnedObjectPath, OwnedValue};
    use std::collections::HashMap;

    let desk = Desktop::new(Fault::None)?;
    let _bus = session_bus(&desk)?;
    let mut app = desk.play("1", &["--paused"])?;
    app.direct(1, 1)?;
    let (root, player) = media_proxies(&desk)?;
    assert_eq!(
        root.get_property::<String>("DesktopEntry")?,
        "io.github.amtoaer.Yingke"
    );
    let metadata = || player.get_property::<HashMap<String, OwnedValue>>("Metadata");
    let first = metadata()?;
    let track = OwnedObjectPath::try_from(first["mpris:trackid"].try_clone()?)?;
    assert!(<&str>::try_from(&first["xesam:title"])?.contains("暮色列车"));
    assert!(i64::try_from(&first["mpris:length"])? > 20_000_000);
    assert!(!first.contains_key("xesam:url"));
    assert!(!player.get_property::<bool>("CanGoPrevious")?);
    assert!(player.get_property::<bool>("CanGoNext")?);
    assert_eq!(player.get_property::<String>("PlaybackStatus")?, "Paused");
    root.set_property("Fullscreen", true)?;
    player.set_property("Volume", 0.25)?;
    player.set_property("Rate", 1.5)?;
    player.call_method("SetPosition", &(&track, 6_000_000i64))?;
    app.wait(r"player tick session=1 ep=1 pos=6\..*pause=true")?;
    assert!(root.get_property::<bool>("Fullscreen")?);
    root.set_property("Fullscreen", false)?;
    assert_eq!(player.get_property::<f64>("Volume")?, 0.25);
    assert_eq!(player.get_property::<f64>("Rate")?, 1.5);
    player.call_method("Seek", &(-2_000_000i64,))?;
    app.wait(r"player tick session=1 ep=1 pos=4\..*pause=true")?;
    assert!(!root.get_property::<bool>("Fullscreen")?);
    player.call_method("Next", &())?;
    app.direct(2, 2)?;
    assert_ne!(metadata()?["mpris:trackid"], first["mpris:trackid"]);
    player.call_method("SetPosition", &(&track, 15_000_000i64))?;
    player.call_method("Play", &())?;
    app.wait(r"player tick session=2 ep=2 pos=[1-5]\..*pause=false")?;
    assert_eq!(player.get_property::<String>("PlaybackStatus")?, "Playing");
    assert!(player.get_property::<i64>("Position")? > 0);
    player.call_method("PlayPause", &())?;
    app.wait(r"player tick session=2 ep=2 pos=[1-9]\..*pause=true")?;
    assert_eq!(player.get_property::<String>("PlaybackStatus")?, "Paused");
    player.call_method("Previous", &())?;
    assert!(app.direct(3, 1)?.contains("pause=true"));
    assert_eq!(metadata()?["mpris:trackid"], first["mpris:trackid"]);
    player.call_method("Stop", &())?;
    for _ in 0..50 {
        if player.get_property::<String>("PlaybackStatus")? == "Stopped" {
            break;
        }
        sleep(50);
    }
    assert_eq!(player.get_property::<String>("PlaybackStatus")?, "Stopped");
    assert!(metadata()?.is_empty());
    assert!(!player.get_property::<bool>("CanPlay")?);
    root.call_method("Quit", &())?;
    app.finish()?;
    Ok(())
}

#[test]
#[ignore = "requires Swaybar and D-Bus"]
fn close_to_tray() -> Result<()> {
    let desk = Desktop::new(Fault::None)?;
    let _bus = session_bus(&desk)?;
    desk.run("swaymsg", &["-q", "bar traytest status_command -"])?;
    let mut app = desk.play("1", &["--paused"])?;
    app.direct(1, 1)?;
    let worker = app.worker()?;
    let wait_for_windows = |main, pip| -> Result<()> {
        for _ in 0..80 {
            let tree = desk.run("swaymsg", &["-t", "get_tree", "-r"])?;
            let tree = String::from_utf8_lossy(&tree);
            if tree.contains(r#""映刻""#) == main && tree.contains("映刻 · 小窗播放") == pip
            {
                return Ok(());
            }
            sleep(100);
        }
        anyhow::bail!("expected visible windows main={main} pip={pip}")
    };
    desk.run("swaymsg", &["-q", &format!("[pid={}] kill", app.pid())])?;
    wait_for_windows(false, false)?;
    assert_eq!(app.worker()?, worker);
    let (root, player) = media_proxies(&desk)?;
    player.call_method("Seek", &(5_000_000i64,))?;
    app.wait(r"player tick session=1 ep=1 pos=5\..*pause=true")?;
    root.call_method("Raise", &())?;
    wait_for_windows(true, false)?;
    desk.run("swaymsg", &["-q", &format!("[pid={}] kill", app.pid())])?;
    wait_for_windows(false, false)?;
    desk.pointer.click(1268, 789)?;
    wait_for_windows(true, false)?;
    desk.run("swaymsg", &["-q", &format!("[pid={}] kill", app.pid())])?;
    wait_for_windows(false, false)?;
    Process(desk.command(APP).spawn()?).finish()?;
    wait_for_windows(true, false)?;
    assert_eq!(app.worker()?, worker);
    desk.key("w")?;
    wait_for_windows(true, true)?;
    desk.run("swaymsg", &["-q", r#"[title="^映刻$"] kill"#])?;
    wait_for_windows(false, true)?;
    desk.pointer.click(428, 282)?;
    wait_for_windows(true, false)?;
    desk.key("space")?;
    app.wait("player tick session=1 ep=1 pos=[6-9].*pause=false .*path=Direct")?;
    assert_eq!(player.get_property::<String>("PlaybackStatus")?, "Playing");
    assert_eq!(app.worker()?, worker);
    desk.run(
        "wtype",
        &[
            "-M", "ctrl", "-s", "80", "-k", "w", "-s", "80", "-m", "ctrl",
        ],
    )?;
    wait_for_windows(false, false)?;
    desk.run("swaymsg", &["-q", "reload"])?;
    wait_for_windows(true, false)?;
    app.close()?;
    Ok(())
}

#[test]
#[ignore = "requires Fcitx5 Pinyin and D-Bus"]
fn pinyin() -> Result<()> {
    let desk = Desktop::new(Fault::None)?;
    let root = desk.server.dir.path();
    let mut app = desk.launch(&["--history"])?;
    desk.run("swaymsg", &["-q", "input * repeat_delay 3000"])?;
    fs::create_dir_all(root.join("config/fcitx5"))?;
    fs::write(
        root.join("config/fcitx5/profile"),
        "[Groups/0]
Name=Default
Default Layout=us
DefaultIM=pinyin

[Groups/0/Items/0]
Name=keyboard-us
Layout=

[Groups/0/Items/1]
Name=pinyin
Layout=

[GroupOrder]
0=Default
",
    )?;
    let _bus = session_bus(&desk)?;
    let _ime = Process(
        desk.command("fcitx5")
            .env("HOME", root)
            .args([
                "-D",
                "--disable",
                "all",
                "--enable",
                "keyboard,dbus,wayland,waylandim,punctuation,pinyin,classicui",
            ])
            .stderr(Stdio::null())
            .spawn()?,
    );
    for _ in 0..60 {
        if desk.run("fcitx5-remote", &["--check"]).is_ok() {
            break;
        }
        sleep(100);
    }
    sleep(1600);
    desk.run(
        "wtype",
        &[
            "-M", "ctrl", "-s", "80", "-k", "k", "-s", "80", "-m", "ctrl",
        ],
    )?;
    sleep(800);
    desk.run("fcitx5-remote", &["-o"])?;
    desk.run("fcitx5-remote", &["-s", "pinyin"])?;
    sleep(1000);
    for key in ["n", "i", "h", "a", "o", "space"] {
        desk.key(key)?;
    }
    sleep(800);
    assert_eq!(desk.server.count("search"), 0);
    desk.key("Return")?;
    app.wait("source=Catalogue entries=0")?;
    app.close()?;
    let recent: String =
        desk.db()?
            .query_row("SELECT json FROM prefs WHERE key='recent'", [], |r| {
                r.get(0)
            })?;
    assert_eq!(serde_json::from_str::<Vec<String>>(&recent)?, ["你好"]);
    Ok(())
}

#[test]
#[ignore = "requires grim and niri nested in headless Sway"]
fn nested_niri() -> Result<()> {
    let desk = Desktop::new(Fault::None)?;
    let root = desk.server.dir.path();
    let config = root.join("config.kdl");
    fs::write(
        &config,
        "prefer-no-csd\n\
         animations { off; }\n\
         layout { gaps 0; default-column-width { proportion 1.0; }; focus-ring { off; }; }\n\
         window-rule { tiled-state true; geometry-corner-radius 12; clip-to-geometry true; }\n",
    )?;
    let _nested = Process(
        desk.command("niri")
            .arg("-c")
            .arg(config)
            .stderr(Stdio::null())
            .spawn()?,
    );
    let mut socket = None;
    for _ in 0..150 {
        sleep(100);
        socket = fs::read_dir(root)?
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .find(|s| s.starts_with("niri.") && s.ends_with(".sock"));
        if socket.is_some() {
            break;
        }
    }
    let socket = socket.context("nested niri socket")?;
    let display = socket.split('.').nth(1).context("nested display")?;
    ensure!(display != "wayland-1" && root.join(display).exists());
    let mut command = desk.command(APP);
    command
        .env("NIRI_SOCKET", root.join(&socket))
        .env("WAYLAND_DISPLAY", display)
        .env("XDG_CURRENT_DESKTOP", "niri");
    let mut app = desk.spawn(command, &["--show", SID, "--episode", "1"])?;
    app.direct(1, 1)?;
    let niri = |args: &[&str]| -> Result<Vec<u8>> {
        let output = desk
            .command("niri")
            .env("NIRI_SOCKET", root.join(&socket))
            .args(["msg", "--json"])
            .args(args)
            .output()?;
        ensure!(output.status.success(), "niri {args:?} failed");
        Ok(output.stdout)
    };
    let focused = |title: &str| -> Result<serde_json::Value> {
        for _ in 0..50 {
            let window: serde_json::Value = serde_json::from_slice(&niri(&["focused-window"])?)?;
            if window["pid"] == app.pid() && window["title"] == title {
                return Ok(window);
            }
            sleep(100);
        }
        anyhow::bail!("waiting for focus on {title}")
    };
    let main = focused("映刻")?;
    assert_eq!(main["app_id"], "io.github.amtoaer.Yingke");
    desk.pointer.click(788, 30)?;
    let pip = focused("映刻 · 小窗播放")?;
    assert_eq!(pip["app_id"], main["app_id"]);
    assert_eq!(pip["is_floating"], true);
    assert_eq!(pip["layout"]["window_size"], serde_json::json!([320, 180]));
    let frame = || desk.run("grim", &["-t", "ppm", "-g", "500,330 280x140", "-"]);
    let first = frame()?;
    sleep(350);
    let mut previous = frame()?;
    ensure!(first != previous, "small window did not start playing");
    niri(&["action", "move-window-to-workspace", "2"])?;
    let start = Instant::now();
    let mut changed = start;
    while start.elapsed().as_secs() < 1 {
        let next = frame()?;
        if previous != next {
            changed = Instant::now();
            previous = next;
        }
        ensure!(
            changed.elapsed().as_millis() < 180,
            "small window stalled on workspace switch"
        );
        sleep(10);
    }
    let pip = focused("映刻 · 小窗播放")?;
    assert_ne!(pip["workspace_id"], main["workspace_id"]);
    for (from, to, size) in [
        ((791, 487), (871, 517), [400, 210]),
        ((489, 313), (449, 293), [440, 230]),
        ((871, 293), (791, 313), [360, 210]),
        ((449, 517), (469, 497), [340, 190]),
    ] {
        desk.pointer.drag_to(from, to)?;
        let resized = focused("映刻 · 小窗播放")?;
        assert_eq!(resized["layout"]["window_size"], serde_json::json!(size));
    }
    desk.pointer.click(488, 338)?;
    let restored = focused("映刻")?;
    assert_eq!(restored["id"], main["id"]);
    assert_eq!(restored["workspace_id"], main["workspace_id"]);
    for _ in 0..3 {
        desk.pointer.click(788, 30)?;
        let pip = focused("映刻 · 小窗播放")?;
        assert_eq!(pip["layout"]["window_size"], serde_json::json!([340, 190]));
        desk.pointer.click(498, 333)?;
        focused("映刻")?;
    }
    niri(&["action", "close-window", "--id", &main["id"].to_string()])?;
    app.finish()?;
    Ok(())
}
