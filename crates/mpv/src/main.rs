//! Only this process owns an mpv_handle. One worker = one immutable playback session.
//! FD 0 carries Wayland in embed mode, FD 1 is a private duplex control socket.
use anyhow::{Result, bail, ensure};
use libmpv2_sys as raw;
use std::{
    ffi::{CStr, CString, c_void},
    io,
    os::{fd::AsFd, unix::net::UnixStream},
    ptr,
    sync::mpsc::{self, Sender},
    thread,
    time::{Duration, Instant},
};
use yingke_core::{
    Media, https_url,
    ipc::{Command, Event, Message, Start, VideoOutput, recv, send},
    loopback_url,
};

enum Input {
    Ready,
    Control(Command),
    Closed,
}
struct Player {
    ptr: *mut raw::mpv_handle,
    // The callback address must remain stable until after mpv_terminate_destroy returns.
    _wake: Box<Sender<Input>>,
}
unsafe extern "C" fn wake(p: *mut c_void) {
    // SAFETY: p points to Player::_wake and no Rust reference mutates the sender.
    let _ = unsafe { &*p.cast::<Sender<Input>>() }.send(Input::Ready);
}
impl Drop for Player {
    fn drop(&mut self) {
        // SAFETY: only the event thread owns this handle and the sender still lives.
        unsafe {
            raw::mpv_set_wakeup_callback(self.ptr, None, ptr::null_mut());
            raw::mpv_terminate_destroy(self.ptr)
        };
    }
}
fn check(code: i32) -> Result<()> {
    if code < 0 {
        // SAFETY: mpv_error_string always returns a static, non-null C string.
        let msg = unsafe { CStr::from_ptr(raw::mpv_error_string(code)) }.to_string_lossy();
        bail!("mpv {code} · {msg}");
    }
    Ok(())
}
impl Player {
    fn new(args: &Start, signal: Sender<Input>) -> Result<Self> {
        // SAFETY: create a fresh handle and wrap it immediately to cover initialization errors.
        let ver = unsafe { raw::mpv_client_api_version() };
        ensure!(ver >> 16 == 2 && ver & 65535 >= 5, "libmpv 版本过低");
        let h = unsafe { raw::mpv_create() };
        ensure!(!h.is_null(), "无法创建 libmpv");
        let mut player = Player {
            ptr: h,
            _wake: Box::new(signal),
        };
        for (key, value) in [
            ("config", "no"),
            ("load-scripts", "no"),
            ("terminal", "no"),
            ("osc", "no"),
            ("osd-level", "0"),
            ("input-default-bindings", "no"),
            ("input-vo-keyboard", "no"),
            ("idle", "yes"),
            ("stop-screensaver", "no"),
            ("clipboard-backends", "vo"),
            ("ytdl", "no"),
            ("network-timeout", "12"),
            ("demuxer-max-bytes", "32MiB"),
            ("vd-lavc-threads", "1"),
            ("audio-file-auto", "no"),
            ("sub-auto", "no"),
            ("autoload-files", "no"),
            ("mute", if args.muted { "yes" } else { "no" }),
            ("pause", if args.pause { "yes" } else { "no" }),
            ("hwdec", args.decoder.option()),
        ] {
            player.option(key, value)?;
        }
        if matches!(args.source, Media::Https(_)) {
            player.option("tls-verify", "yes")?;
            if let Ok(path) = std::env::var("SSL_CERT_FILE")
                && std::path::Path::new(&path).is_file()
            {
                player.option("tls-ca-file", &path)?;
            }
        }
        if args.null_audio || args.output == VideoOutput::Test {
            player.option("ao", "null")?;
        }
        match args.output {
            VideoOutput::Embed => {
                player.option("vo", "gpu-next")?;
                player.option("gpu-api", "vulkan")?;
                player.option("gpu-context", "waylandvk")?;
            }
            VideoOutput::Window => {
                player.option("vo", "gpu-next")?;
            }
            VideoOutput::Test => {
                player.option("vo", "null")?;
                player.option("hwdec", "no")?;
            }
        }
        player.option("volume", &args.volume.clamp(0., 100.).to_string())?;
        player.option("speed", &args.speed.clamp(0.5, 3.).to_string())?;
        if args.position > 0.0 {
            player.option("start", &format!("{:.3}", args.position))?;
        }
        // SAFETY: h is exclusively managed here. The boxed channel outlives callback invocations.
        unsafe {
            check(raw::mpv_initialize(h))?;
            raw::mpv_set_wakeup_callback(h, Some(wake), ptr::from_mut(&mut *player._wake).cast());
        }
        for (n, k, f) in [
            (1, c"time-pos", raw::mpv_format_MPV_FORMAT_DOUBLE),
            (2, c"duration", raw::mpv_format_MPV_FORMAT_DOUBLE),
            (3, c"pause", raw::mpv_format_MPV_FORMAT_FLAG),
            (4, c"hwdec-current", raw::mpv_format_MPV_FORMAT_STRING),
            (5, c"frame-drop-count", raw::mpv_format_MPV_FORMAT_INT64),
        ] {
            // SAFETY: k is static and the requested property types match their readers below.
            check(unsafe { raw::mpv_observe_property(h, n, k.as_ptr(), f) })?;
        }
        Ok(player)
    }
    fn option(&self, key: &str, value: &str) -> Result<()> {
        let k = CString::new(key)?;
        let v = CString::new(value)?;
        // SAFETY: mpv copies the option while both strings are alive.
        check(unsafe { raw::mpv_set_option_string(self.ptr, k.as_ptr(), v.as_ptr()) })
            .map_err(|e| anyhow::anyhow!("{key} · {e}"))
    }
    fn command(&self, args: &[&str]) -> Result<()> {
        let strings = args
            .iter()
            .map(|a| CString::new(*a))
            .collect::<Result<Vec<_>, _>>()?;
        let mut list = strings.iter().map(|s| s.as_ptr()).collect::<Vec<_>>();
        list.push(ptr::null());
        // SAFETY: null-terminated pointers live through the call. No interpolation via a shell.
        check(unsafe { raw::mpv_command_async(self.ptr, 1, list.as_mut_ptr()) })
    }
    fn load(&self, source: &Media) -> Result<()> {
        let path = match source {
            Media::File(p) => {
                ensure!(
                    p.is_absolute() && p.is_file() && yingke_core::video(p),
                    "所选视频无法读取"
                );
                p.to_str()
                    .ok_or_else(|| anyhow::anyhow!("文件名无法表示为 UTF-8"))?
            }
            Media::Https(s) => {
                https_url(s)?;
                s.as_str()
            }
            Media::Loopback(s) => {
                loopback_url(s)?;
                s.as_str()
            }
            Media::Official(_) | Media::Catalogue { .. } => bail!("该资源需要使用官方播放器"),
        };
        self.command(&["loadfile", path, "replace"])
    }
    fn control(&self, cmd: Command) -> Result<bool> {
        match cmd {
            Command::Pause(on) => self.command(&["set", "pause", if on { "yes" } else { "no" }])?,
            Command::Mute(on) => self.command(&["set", "mute", if on { "yes" } else { "no" }])?,
            Command::Seek(t) => {
                self.command(&["seek", &t.max(0.).to_string(), "absolute+exact"])?
            }
            Command::Volume(v) => {
                self.command(&["set", "volume", &v.clamp(0., 100.).to_string()])?
            }
            Command::Speed(s) => self.command(&["set", "speed", &s.clamp(0.5, 3.).to_string()])?,
            Command::Stop => return Ok(false),
            Command::Open(_) => bail!("该播放会话已打开"),
        }
        Ok(true)
    }
    fn string(&self, key: &CStr) -> String {
        // SAFETY: mpv_get_property_string transfers this allocation to the caller.
        unsafe {
            let val = raw::mpv_get_property_string(self.ptr, key.as_ptr());
            if val.is_null() {
                return String::new();
            }
            let text = CStr::from_ptr(val).to_string_lossy().into_owned();
            raw::mpv_free(val.cast());
            text
        }
    }
    fn format(&self) -> Event {
        Event::Format {
            hw: self.string(c"hwdec-current"),
            pixel: self.string(c"video-out-params/pixelformat"),
            width: self.string(c"width").parse().unwrap_or(0),
            height: self.string(c"height").parse().unwrap_or(0),
        }
    }
    fn position(&self, t: f64) -> Event {
        Event::Position {
            seconds: t,
            audio: self
                .string(c"audio-pts")
                .parse::<f64>()
                .ok()
                .filter(|s| s.is_finite()),
        }
    }
    fn pump(
        &self,
        last: &mut Option<Instant>,
        emit: &mut impl FnMut(Event) -> Result<()>,
    ) -> Result<bool> {
        use raw::*;
        // SAFETY: event and payloads borrow the mpv client through the next wait_event call.
        // Values are copied immediately, checking event tag, property format, and pointer first.
        unsafe {
            loop {
                let e = &*mpv_wait_event(self.ptr, 0.);
                match e.event_id {
                    raw::mpv_event_id_MPV_EVENT_NONE => return Ok(true),
                    raw::mpv_event_id_MPV_EVENT_SHUTDOWN => return Ok(false),
                    raw::mpv_event_id_MPV_EVENT_FILE_LOADED => {
                        emit(Event::Loaded)?;
                        emit(self.format())?;
                    }
                    raw::mpv_event_id_MPV_EVENT_VIDEO_RECONFIG => emit(self.format())?,
                    raw::mpv_event_id_MPV_EVENT_PLAYBACK_RESTART => {
                        *last = None;
                        if let Ok(t) = self.string(c"time-pos").parse() {
                            emit(self.position(t))?;
                        }
                    }
                    raw::mpv_event_id_MPV_EVENT_COMMAND_REPLY => check(e.error)?,
                    raw::mpv_event_id_MPV_EVENT_QUEUE_OVERFLOW => bail!("播放器事件过载"),
                    raw::mpv_event_id_MPV_EVENT_END_FILE if !e.data.is_null() => {
                        let end = &*e.data.cast::<mpv_event_end_file>();
                        if end.reason == mpv_end_file_reason_MPV_END_FILE_REASON_EOF {
                            emit(Event::End)?;
                            return Ok(false);
                        }
                        if end.reason == mpv_end_file_reason_MPV_END_FILE_REASON_ERROR {
                            let message = match end.error {
                                raw::mpv_error_MPV_ERROR_LOADING_FAILED => {
                                    Some("片源加载失败，请检查文件或网络，稍后重试")
                                }
                                raw::mpv_error_MPV_ERROR_NOTHING_TO_PLAY => {
                                    Some("片源中没有可播放的内容")
                                }
                                raw::mpv_error_MPV_ERROR_UNKNOWN_FORMAT => {
                                    Some("无法识别视频格式，请检查片源")
                                }
                                _ => None,
                            };
                            if let Some(message) = message {
                                emit(Event::SourceError(message.into()))?;
                                return Ok(false);
                            }
                            check(end.error)?;
                            bail!("解码失败")
                        }
                        if end.reason != mpv_end_file_reason_MPV_END_FILE_REASON_REDIRECT {
                            return Ok(false);
                        }
                    }
                    raw::mpv_event_id_MPV_EVENT_PROPERTY_CHANGE if !e.data.is_null() => {
                        let prop = &*e.data.cast::<mpv_event_property>();
                        if prop.data.is_null() {
                            continue;
                        }
                        if prop.format == mpv_format_MPV_FORMAT_DOUBLE {
                            let n = *prop.data.cast::<f64>();
                            if n.is_finite()
                                && e.reply_userdata == 1
                                && last.is_none_or(|t| t.elapsed() >= Duration::from_millis(210))
                            {
                                *last = Some(Instant::now());
                                emit(self.position(n))?;
                            } else if n.is_finite() && e.reply_userdata == 2 {
                                emit(Event::Duration(n))?
                            }
                        } else if prop.format == mpv_format_MPV_FORMAT_FLAG && e.reply_userdata == 3
                        {
                            emit(Event::Pause(*prop.data.cast::<i32>() != 0))?;
                        } else if prop.format == mpv_format_MPV_FORMAT_STRING
                            && e.reply_userdata == 4
                        {
                            emit(self.format())?;
                        } else if prop.format == mpv_format_MPV_FORMAT_INT64
                            && e.reply_userdata == 5
                        {
                            emit(Event::Dropped(*prop.data.cast::<i64>()))?;
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}
fn run(
    mut read: UnixStream,
    id: u64,
    args: Start,
    mut emit: impl FnMut(Event) -> Result<()>,
) -> Result<()> {
    let (tx, rx) = mpsc::channel();
    let player = Player::new(&args, tx.clone())?;
    thread::spawn(move || {
        while let Ok(m) = recv::<Command>(&mut read) {
            if m.session != id {
                continue;
            }
            if tx.send(Input::Control(m.body)).is_err() {
                return;
            }
        }
        let _ = tx.send(Input::Closed);
    });
    player.load(&args.source)?;
    let mut last = None;
    while let Ok(signal) = rx.recv() {
        let keep = match signal {
            Input::Ready => player.pump(&mut last, &mut emit)?,
            Input::Control(cmd) => player.control(cmd)?,
            Input::Closed => false,
        };
        if !keep {
            break;
        }
    }
    Ok(())
}
fn main() -> Result<()> {
    ensure!(
        std::env::args().nth(1).as_deref() == Some("--worker"),
        "请从映刻启动播放进程"
    );
    let mut write = UnixStream::from(io::stdout().as_fd().try_clone_to_owned()?);
    write.set_write_timeout(Some(Duration::from_secs(3)))?;
    let message = recv::<Command>(&mut write)?;
    let id = message.session;
    let Command::Open(args) = message.body else {
        bail!("缺少播放参数")
    };
    let read = write.try_clone()?;
    let mut emit = |ev| {
        send(&mut write, &Message::new(id, ev))?;
        Ok(())
    };
    if let Err(error) = run(read, id, args, &mut emit) {
        emit(Event::Error(error.to_string()))?;
    }
    Ok(())
}
