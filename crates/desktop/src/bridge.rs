use crate::proxy::{self, SurfaceContentUpdate, SurfaceUpdate};
use anyhow::{Result, ensure};
use rune::{
    NativeSurface, Waker,
    native_surface::{GpuFrame, linux},
};
use std::{
    env,
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::net::UnixStream,
    },
    process::{Child, Command as Process, Stdio},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};
use yingke_core::ipc::{self, Command, Decoder, Event, Message, Start, VideoOutput};

fn acquire_fence(dmabuf: &OwnedFd) -> std::io::Result<OwnedFd> {
    #[repr(C)]
    struct ExportSyncFile {
        flags: u32,
        fd: i32,
    }
    // linux/dma-buf.h: DMA_BUF_IOCTL_EXPORT_SYNC_FILE and DMA_BUF_SYNC_READ.
    let export = libc::_IOWR::<ExportSyncFile>(b'b' as u32, 2);
    let mut request = ExportSyncFile { flags: 1, fd: -1 };
    // SAFETY: the borrowed fd remains live, the request matches the kernel ABI.
    if unsafe { libc::ioctl(dmabuf.as_raw_fd(), export, &mut request) } < 0 {
        return Err(std::io::Error::last_os_error());
    }
    if request.fd < 0 {
        return Err(std::io::Error::other(
            "export returned an invalid sync file",
        ));
    }
    // SAFETY: on success the returned fd belongs exclusively to the caller.
    Ok(unsafe { OwnedFd::from_raw_fd(request.fd) })
}

fn push(screen: &NativeSurface, frame: proxy::DmabufFrame, n: u64) -> Result<()> {
    let [plane] = frame.planes.as_slice() else {
        anyhow::bail!("视频输出格式暂不支持")
    };
    let fence = acquire_fence(&plane.fd)?;
    let planes = vec![linux::DmabufPlane {
        fd: plane.fd.try_clone()?,
        offset: plane.offset,
        stride: plane.stride,
        modifier: frame.modifier,
    }];
    let buffer =
        linux::DmabufBuffer::from_planes(planes, [frame.width, frame.height], frame.format)
            .map_err(|e| anyhow::anyhow!("DMA-BUF · {e}"))?;
    let ready = linux::Dmabuf::new(Arc::new(buffer)).acquire_fence(fence);
    let gpu = GpuFrame::from_dmabuf(ready).on_release(move || drop(frame));
    screen
        .push_gpu_frame(gpu, n)
        .map_err(|e| anyhow::anyhow!("画面导入失败 · {e}"))?;
    Ok(())
}
pub struct Worker {
    pub session: u64,
    pub screen: NativeSurface,
    pub events: flume::Receiver<Message<Event>>,
    pub output: VideoOutput,
    decoder: Decoder,
    origin: Instant,
    write: UnixStream,
    child: Option<Child>,
    frames: flume::Receiver<SurfaceUpdate>,
    viewport: flume::Sender<(i32, i32, f64)>,
    pub started: Instant,
    current: (i32, i32, f64),
    frame_id: u64,
    pub count: u64,
    pub first_frame_ms: Option<u128>,
}
impl Worker {
    pub(crate) fn import_formats() -> Vec<(u32, u64)> {
        let mut formats = linux::import_formats();
        formats
            .retain(|(fmt, _)| matches!(&fmt.to_le_bytes(), b"AB24" | b"AR24" | b"XB24" | b"XR24"));
        formats
    }

    pub fn launch(session: u64, mut open: Start, wake: Waker, reuse: Option<Self>) -> Result<Self> {
        let started = Instant::now();
        let formats = Self::import_formats();
        if open.output == VideoOutput::Embed
            && (formats.is_empty() || env::var_os("WAYLAND_DISPLAY").is_none())
        {
            open.output = VideoOutput::Window;
        }
        let decoder = open.decoder;
        if let Some(mut worker) = reuse
            && worker.decoder == decoder
            && worker.output == open.output
            && !worker.events.is_disconnected()
        {
            worker.discard_frames();
            worker.session = session;
            if worker.send(Command::Open(open.clone())) {
                worker.started = started;
                worker.count = 0;
                worker.first_frame_ms = None;
                worker.screen = NativeSurface::new();
                return Ok(worker);
            }
        }
        let worker = env::current_exe()?.with_file_name("yingke-mpv");
        ensure!(worker.is_file(), "请将 yingke-mpv 放在映刻主程序旁");
        let mut command = Process::new(worker);
        let (mut write, stdio) = UnixStream::pair()?;
        write.set_write_timeout(Some(Duration::from_millis(100)))?;
        command
            .arg("--worker")
            .stdout(Stdio::from(OwnedFd::from(stdio)))
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .env_remove("WAYLAND_SOCKET");
        let (frame_sender, frames) = flume::bounded(2);
        let (viewport, view_recv) = flume::unbounded();
        if open.output == VideoOutput::Embed {
            let (display, client) = UnixStream::pair()?;
            let upstream = env::var("WAYLAND_DISPLAY")?;
            let sink = proxy::FrameSink {
                tx: frame_sender,
                evict: frames.clone(),
                wake: wake.clone(),
                start: started,
            };
            thread::Builder::new()
                .name("yingke-wayland".into())
                .spawn(move || {
                    proxy::serve_client(display.into(), upstream, formats, sink, view_recv)
                })?;
            command
                .env("WAYLAND_SOCKET", "0")
                .stdin(Stdio::from(OwnedFd::from(client)));
        }
        let output = open.output;
        let mut read = write.try_clone()?;
        let (evt, events) = flume::unbounded();
        thread::Builder::new()
            .name("yingke-events".into())
            .spawn(move || {
                while let Ok(m) = ipc::recv::<Event>(&mut read) {
                    if evt.send(m).is_err() {
                        return;
                    }
                    (wake)();
                }
                drop(evt);
                (wake)();
            })?;
        let mut child = command.spawn()?;
        drop(command);
        if let Err(e) = ipc::send(&mut write, &Message::new(session, Command::Open(open))) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e.into());
        }
        Ok(Self {
            session,
            screen: NativeSurface::new(),
            write,
            child: Some(child),
            frames,
            output,
            decoder,
            origin: started,
            events,
            started,
            viewport,
            current: (0, 0, 0.),
            frame_id: 0,
            count: 0,
            first_frame_ms: None,
        })
    }
    pub fn advance(&mut self, session: u64, open: Start) -> bool {
        self.session = session;
        self.started = Instant::now();
        self.count = 0;
        self.first_frame_ms = None;
        self.send(Command::Advance(open))
    }
    pub fn holding_frame(&self) -> bool {
        self.count == 0 && self.screen.last_import_path().is_some()
    }
    fn request_stop(&mut self) -> Option<Child> {
        let child = self.child.take()?;
        self.screen.clear();
        self.send(Command::Stop);
        let _ = self.write.shutdown(std::net::Shutdown::Both);
        Some(child)
    }
    pub fn shutdown(&mut self) {
        if let Some(child) = self.request_stop() {
            reap(child)
        }
    }
    pub fn send(&mut self, cmd: Command) -> bool {
        ipc::send(&mut self.write, &Message::new(self.session, cmd)).is_ok()
    }
    pub fn resize(&mut self, size: (i32, i32, f64)) {
        if self.current != size && self.output == VideoOutput::Embed {
            self.current = size;
            let _ = self.viewport.send(size);
        }
    }
    fn next_frame_update(&self) -> Option<SurfaceContentUpdate> {
        Some(self.frames.try_recv().ok()?.into_content(self.origin))
    }
    pub fn discard_frames(&self) {
        while self.next_frame_update().is_some() {}
    }
    pub fn drain(&mut self) -> Result<bool> {
        let mut current = None;
        while let Some(content) = self.next_frame_update() {
            match content {
                SurfaceContentUpdate::Frame(frame) => current = Some(frame),
                SurfaceContentUpdate::Clear => {
                    current = None;
                    if !self.holding_frame() {
                        self.screen.clear();
                    }
                }
                SurfaceContentUpdate::Unchanged => {}
            }
        }
        if let Some(frame) = current {
            self.count = self.count.wrapping_add(1);
            self.frame_id = self.frame_id.wrapping_add(1);
            push(&self.screen, frame, self.frame_id)?;
            self.first_frame_ms
                .get_or_insert_with(|| self.started.elapsed().as_millis());
            return Ok(true);
        }
        Ok(false)
    }
    pub fn path(&self) -> String {
        self.screen
            .last_import_path()
            .map(|p| format!("{p:?}"))
            .unwrap_or_else(|| {
                if self.output == VideoOutput::Window {
                    "独立窗口".into()
                } else {
                    "准备中".into()
                }
            })
    }
}
fn reap(mut child: Child) {
    for _ in 0..75 {
        if let Ok(Some(_)) = child.try_wait() {
            return;
        }
        thread::sleep(Duration::from_millis(20));
    }
    let _ = child.kill();
    let _ = child.wait();
}
impl Drop for Worker {
    fn drop(&mut self) {
        if let Some(child) = self.request_stop() {
            let _ = thread::Builder::new()
                .name("yingke-reap".into())
                .spawn(move || reap(child));
        }
    }
}
