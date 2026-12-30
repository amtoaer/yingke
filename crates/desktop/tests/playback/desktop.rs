use super::{
    APP, Process,
    pointer::Pointer,
    server::{Fault, SID, Server},
    sleep, worker_path,
};
use anyhow::{Context, Result, ensure};
use regex::Regex;
use rusqlite::{Connection, OpenFlags};
use std::{
    env,
    fs::{self, File},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

pub struct Desktop {
    _sway: Process,
    pub server: Server,
    pub pointer: Pointer,
    socket: PathBuf,
}

impl Desktop {
    pub fn new(fault: Fault) -> Result<Self> {
        Self::start(Server::new(fault)?, 800)
    }

    pub fn start(server: Server, height: u32) -> Result<Self> {
        let root = server.dir.path();
        for dir in ["cache", "config", "data"] {
            fs::create_dir(root.join(dir))?;
        }
        let config = root.join("sway.conf");
        fs::write(
            &config,
            format!(
                "font monospace 10\noutput * mode 1280x{height}\nxwayland disable\ndefault_border none\nseat seat0 fallback true\n"
            ),
        )?;
        let mut sway = isolated(&server, Path::new("sway"));
        sway.env("WLR_BACKENDS", "headless")
            .env("WLR_RENDERER", "gles2")
            .env("WLR_HEADLESS_OUTPUTS", "1")
            .env("WLR_LIBINPUT_NO_DEVICES", "1")
            .args(["--unsupported-gpu", "-c"])
            .arg(config)
            .stderr(File::create(root.join("sway.log"))?);
        let mut sway = Process(sway.spawn().context("start isolated Sway")?);
        let socket = root.join(format!(
            "sway-ipc.{}.{}.sock",
            root.metadata()?.uid(),
            sway.0.id()
        ));
        let display = root.join("wayland-1");
        let limit = Instant::now() + Duration::from_secs(15);
        while !socket.exists() || !display.exists() {
            ensure!(
                Instant::now() < limit && sway.0.try_wait()?.is_none(),
                "Sway failed to start: {}",
                fs::read_to_string(root.join("sway.log"))?
            );
            sleep(100);
        }
        let pointer = Pointer::new(&display, height)?;
        Ok(Self {
            _sway: sway,
            server,
            pointer,
            socket,
        })
    }

    pub fn command(&self, bin: &str) -> Command {
        let mut cmd = isolated(&self.server, Path::new(bin));
        cmd.env("WAYLAND_DISPLAY", "wayland-1")
            .env("SWAYSOCK", &self.socket);
        cmd
    }

    pub fn run(&self, bin: &str, args: &[&str]) -> Result<Vec<u8>> {
        let out = self
            .command(bin)
            .args(args)
            .output()
            .with_context(|| bin.to_owned())?;
        ensure!(
            out.status.success(),
            "{bin} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        Ok(out.stdout)
    }

    pub fn key(&self, key: &str) -> Result<()> {
        self.run(
            "wtype",
            &["-s", "90", "-P", key, "-s", "75", "-p", key, "-s", "80"],
        )?;
        Ok(())
    }

    pub fn db(&self) -> Result<Connection> {
        Ok(Connection::open_with_flags(
            self.server.dir.path().join("data/yingke/library.sqlite3"),
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?)
    }

    pub fn play(&self, ep: &str, args: &[&str]) -> Result<App<'_>> {
        self.launch(&[&["--show", SID, "--episode", ep], args].concat())
    }

    pub fn launch(&self, args: &[&str]) -> Result<App<'_>> {
        self.spawn(self.command(APP), args)
    }

    pub fn spawn(&self, mut cmd: Command, args: &[&str]) -> Result<App<'_>> {
        let log = self.server.dir.path().join("app.log");
        let output = File::create(&log)?;
        let child = cmd
            .arg("--null-audio")
            .args(args)
            .env("YINGKE_METRICS", "1")
            .stdout(output.try_clone()?)
            .stderr(output)
            .spawn()?;
        Ok(App {
            desktop: self,
            child: Process(child),
            log,
        })
    }
}

fn isolated(server: &Server, bin: &Path) -> Command {
    let mut cmd = server.command(bin);
    let root = server.dir.path();
    for name in [
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "NIRI_SOCKET",
        "SWAYSOCK",
        "WAYLAND_SOCKET",
        "DESKTOP_STARTUP_ID",
        "XDG_ACTIVATION_TOKEN",
        "XAUTHORITY",
        "DBUS_STARTER_ADDRESS",
        "FCITX_DBUS_ADDRESS",
    ] {
        cmd.env_remove(name);
    }
    if let Some(path) = env::var_os("SWAY_ROOT") {
        let usr = Path::new(&path).join("usr");
        let path = env::var_os("PATH").unwrap_or_default();
        cmd.env(
            "PATH",
            env::join_paths([usr.join("bin")].into_iter().chain(env::split_paths(&path))).unwrap(),
        )
        .env("LD_LIBRARY_PATH", usr.join("lib"));
    }
    cmd.env("XDG_RUNTIME_DIR", root)
        .env("XDG_DATA_HOME", root.join("data"))
        .env("XDG_CACHE_HOME", root.join("cache"))
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("XDG_SESSION_TYPE", "wayland")
        .env("XDG_CURRENT_DESKTOP", "sway")
        .env(
            "DBUS_SESSION_BUS_ADDRESS",
            format!("unix:path={}/bus", root.display()),
        )
        .env("PULSE_SERVER", format!("unix:{}/pulse", root.display()))
        .env("PIPEWIRE_REMOTE", "isolated-virtual");
    cmd
}

pub struct App<'a> {
    desktop: &'a Desktop,
    child: Process,
    log: PathBuf,
}
impl App<'_> {
    pub fn pid(&self) -> u32 {
        self.child.0.id()
    }

    pub fn worker(&self) -> Result<u32> {
        let pid = self.pid();
        let children = fs::read_to_string(format!("/proc/{pid}/task/{pid}/children"))?;
        let mut workers = children.split_whitespace().filter(|id| {
            fs::read_link(format!("/proc/{id}/exe")).is_ok_and(|exe| exe == worker_path())
        });
        let worker = workers
            .next()
            .context("missing sibling yingke-mpv")?
            .parse()?;
        ensure!(workers.next().is_none(), "more than one worker");
        Ok(worker)
    }

    pub fn log(&self) -> Result<String> {
        Ok(fs::read_to_string(&self.log)?)
    }

    pub fn wait(&mut self, pattern: &str) -> Result<String> {
        let re = Regex::new(pattern)?;
        let limit = Instant::now() + Duration::from_secs(40);
        loop {
            let log = self.log()?;
            if let Some(line) = log.lines().find(|s| re.is_match(s)) {
                println!("{line}");
                return Ok(line.into());
            }
            ensure!(
                Instant::now() < limit && self.child.0.try_wait()?.is_none(),
                "waiting for {pattern}\n{log}"
            );
            sleep(120);
        }
    }

    pub fn direct(&mut self, session: u32, ep: u32) -> Result<String> {
        self.wait(&format!(
            "player tick session={session} ep={ep} .*path=Direct"
        ))
    }

    pub fn close(self) -> Result<String> {
        self.desktop
            .run("swaymsg", &["-q", &format!("[pid={}] kill", self.pid())])?;
        self.finish()
    }

    pub fn finish(mut self) -> Result<String> {
        self.child.finish()?;
        let log = self.log()?;
        let root = self.desktop.server.dir.path();
        for forbidden in ["fixture-ref=", "https://127.0.0.1:", "panicked"] {
            ensure!(
                !log.contains(forbidden),
                "unexpected log content: {forbidden}"
            );
        }
        for entry in fs::read_dir(root.join("data/yingke"))? {
            let path = entry?.path();
            if !path.is_file() {
                continue;
            }
            let data = fs::read(path)?;
            for secret in ["fixture-ref=", "https://127.0.0.1:", "列车进站了"] {
                ensure!(
                    !data.windows(secret.len()).any(|s| s == secret.as_bytes()),
                    "unexpected persistent data: {secret}"
                );
            }
        }
        Ok(log)
    }
}
