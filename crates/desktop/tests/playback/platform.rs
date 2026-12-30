use super::{
    APP, Process,
    desktop::Desktop,
    server::{Fault, SID},
    sleep,
};
use anyhow::{Context, Result, ensure};
use std::{fs, process::Stdio};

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

#[test]
#[ignore = "requires Swaybar and D-Bus"]
fn close_to_tray() -> Result<()> {
    let desk = Desktop::new(Fault::None)?;
    let _bus = session_bus(&desk)?;
    desk.run("swaymsg", &["-q", "bar traytest status_command -"])?;
    let mut app = desk.play("1", &["--paused"])?;
    app.direct(1, 1)?;
    let worker = app.worker()?;
    let wait_for_window = |visible| -> Result<()> {
        for _ in 0..80 {
            let tree = desk.run("swaymsg", &["-t", "get_tree", "-r"])?;
            if String::from_utf8_lossy(&tree).contains("io.github.amtoaer.Yingke") == visible {
                return Ok(());
            }
            sleep(100);
        }
        anyhow::bail!("expected window visible={visible}")
    };
    desk.run("swaymsg", &["-q", &format!("[pid={}] kill", app.pid())])?;
    wait_for_window(false)?;
    assert_eq!(app.worker()?, worker);
    desk.pointer.click(1268, 789)?;
    wait_for_window(true)?;
    desk.key("space")?;
    app.wait("player tick session=1 ep=1 pos=[1-9].*pause=false .*path=Direct")?;
    assert_eq!(app.worker()?, worker);
    desk.run(
        "wtype",
        &[
            "-M", "ctrl", "-s", "80", "-k", "w", "-s", "80", "-m", "ctrl",
        ],
    )?;
    wait_for_window(false)?;
    desk.run("swaymsg", &["-q", "reload"])?;
    wait_for_window(true)?;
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
#[ignore = "requires niri nested in headless Sway"]
fn nested_niri() -> Result<()> {
    let desk = Desktop::new(Fault::None)?;
    let root = desk.server.dir.path();
    let config = root.join("config.kdl");
    fs::write(
        &config,
        "animations { off; }\nlayout { gaps 0; default-column-width { proportion 1.0; }; focus-ring { off; }; }\n",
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
    let mut niri = desk.command("niri");
    let output = niri
        .env("NIRI_SOCKET", root.join(&socket))
        .args(["msg", "--json", "windows"])
        .output()?;
    let windows: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout)?;
    let own = windows
        .iter()
        .find(|win| win["pid"] == app.pid() && win["app_id"] == "io.github.amtoaer.Yingke")
        .context("test window")?;
    let status = desk
        .command("niri")
        .env("NIRI_SOCKET", root.join(&socket))
        .args([
            "msg",
            "action",
            "close-window",
            "--id",
            &own["id"].to_string(),
        ])
        .status()?;
    ensure!(status.success());
    app.finish()?;
    Ok(())
}
