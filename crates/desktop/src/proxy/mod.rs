// Adapted from Mutsumi (MIT), see licenses/LICENSE-Mutsumi.
mod dmabuf;
mod drm;
mod surface;
mod xdg;

use std::{cell::RefCell, collections::HashMap, os::fd::OwnedFd, rc::Rc};

use wl_proxy::{
    baseline::Baseline,
    client::ClientHandler,
    global_mapper::GlobalMapper,
    object::{Object, ObjectCoreApi, ObjectRcUtils},
    protocols::{
        ObjectInterface,
        drm::wl_drm::WlDrm,
        fractional_scale_v1::{
            wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
            wp_fractional_scale_v1::WpFractionalScaleV1,
        },
        linux_dmabuf_v1::zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1,
        viewporter::wp_viewporter::WpViewporter,
        wayland::{
            wl_callback::WlCallback,
            wl_compositor::WlCompositor,
            wl_display::{WlDisplay, WlDisplayHandler},
            wl_registry::{WlRegistry, WlRegistryHandler},
            wl_subcompositor::WlSubcompositor,
            wl_surface::WlSurface,
        },
        xdg_shell::xdg_wm_base::XdgWmBase,
    },
    state::State,
};

use self::{
    dmabuf::{BufferInfo, DmabufHandler},
    drm::DrmHandler,
    surface::{
        CompositorHandler, FractionalScaleManagerHandler, SubcompositorHandler, ViewporterHandler,
    },
    xdg::{ToplevelEntry, WmBaseHandler},
};

enum ProxyEvent {
    ReleaseBuffer(u64),
    FrameDone {
        callback_batch_id: u64,
        time_ms: u32,
    },
}

fn send_proxy_event(tx: &flume::Sender<ProxyEvent>, event: ProxyEvent) {
    let _ = tx.send(event);
}

struct FrameCallbacks {
    callback_batch_id: u64,
    event_tx: flume::Sender<ProxyEvent>,
}

impl FrameCallbacks {
    fn done(self, time_ms: u32) {
        send_proxy_event(
            &self.event_tx,
            ProxyEvent::FrameDone {
                callback_batch_id: self.callback_batch_id,
                time_ms,
            },
        );
    }
}

pub struct DmabufPlane {
    pub fd: OwnedFd,
    pub offset: u32,
    pub stride: u32,
}

pub struct DmabufFrame {
    pub width: u32,
    pub height: u32,
    pub format: u32,
    pub modifier: u64,
    pub planes: Vec<DmabufPlane>,
    buffer_id: u64,
    event_tx: flume::Sender<ProxyEvent>,
}

impl Drop for DmabufFrame {
    fn drop(&mut self) {
        send_proxy_event(&self.event_tx, ProxyEvent::ReleaseBuffer(self.buffer_id));
    }
}

pub enum SurfaceContentUpdate {
    Unchanged,
    Frame(DmabufFrame),
    Clear,
}

pub struct SurfaceUpdate {
    content: SurfaceContentUpdate,
    frame_callbacks: Option<FrameCallbacks>,
}

impl SurfaceUpdate {
    pub fn into_content(self, origin: std::time::Instant) -> SurfaceContentUpdate {
        if let Some(callbacks) = self.frame_callbacks {
            callbacks.done(origin.elapsed().as_millis() as u32);
        }
        self.content
    }
}

pub struct Viewport {
    pub size: (i32, i32, f64),
    pub wake: rune::Waker,
}

/// A per-worker queue. The proxy must never block while the compositor owns
/// a frame. Displaced frames release their DMA-BUF and receive frame callbacks.
pub struct FrameSink {
    pub tx: flume::Sender<SurfaceUpdate>,
    pub evict: flume::Receiver<SurfaceUpdate>,
    pub wake: rune::Waker,
    pub start: std::time::Instant,
}
impl FrameSink {
    fn push(&self, mut update: SurfaceUpdate) {
        loop {
            match self.tx.try_send(update) {
                Ok(()) => {
                    (self.wake)();
                    break;
                }
                Err(flume::TrySendError::Full(v)) => {
                    update = v;
                    if let Ok(old) = self.evict.try_recv() {
                        old.into_content(self.start);
                    }
                }
                Err(flume::TrySendError::Disconnected(_)) => break,
            }
        }
    }
}

struct SharedState {
    scale: f64,
    allowed: std::collections::HashSet<(u32, u64)>,
    sink: FrameSink,
    viewport: (i32, i32),
    buffer_info: HashMap<u64, BufferInfo>,
    event_tx: flume::Sender<ProxyEvent>,
    frame_callbacks: HashMap<u64, Vec<Rc<WlCallback>>>,
    next_callback_batch_id: u64,
    toplevels: Vec<ToplevelEntry>,
    configure_serial: u32,
    fractional_scales: Vec<Rc<WpFractionalScaleV1>>,
    surfaces: Vec<Rc<WlSurface>>,
}

impl SharedState {
    fn configure_toplevels(&mut self, width: i32, height: i32) {
        for entry in &self.toplevels {
            entry.toplevel.send_configure(width, height, &[]);
            entry.xdg_surface.send_configure(self.configure_serial);
            self.configure_serial = self.configure_serial.wrapping_add(1);
        }
    }

    fn update_fractional_scales(&mut self, scale_120: u32) {
        for scale in &self.fractional_scales {
            scale.send_preferred_scale(scale_120);
        }

        let buffer_scale = (scale_120 as f64 / 120.0).ceil() as i32;
        for surface in &self.surfaces {
            if surface.version() >= 6 {
                surface.send_preferred_buffer_scale(buffer_scale);
            }
        }
    }
}

struct DisplayHandler {
    state: Rc<RefCell<SharedState>>,
}

impl WlDisplayHandler for DisplayHandler {
    fn handle_get_registry(&mut self, slf: &Rc<WlDisplay>, registry: &Rc<WlRegistry>) {
        slf.send_get_registry(registry);

        let mut mapper = GlobalMapper::default();
        let xdg_wm_base_client_name =
            mapper.add_synthetic_global(registry, ObjectInterface::XdgWmBase, 4);
        let viewporter_client_name =
            mapper.add_synthetic_global(registry, ObjectInterface::WpViewporter, 1);
        let fractional_scale_manager_client_name =
            mapper.add_synthetic_global(registry, ObjectInterface::WpFractionalScaleManagerV1, 1);

        registry.set_handler(RegistryHandler {
            mapper,
            state: Rc::clone(&self.state),
            xdg_wm_base_client_name,
            viewporter_client_name,
            fractional_scale_manager_client_name,
        });
    }
}

struct RegistryHandler {
    mapper: GlobalMapper,
    state: Rc<RefCell<SharedState>>,
    xdg_wm_base_client_name: u32,
    viewporter_client_name: u32,
    fractional_scale_manager_client_name: u32,
}

impl WlRegistryHandler for RegistryHandler {
    fn handle_global(
        &mut self,
        slf: &Rc<WlRegistry>,
        name: u32,
        interface: ObjectInterface,
        version: u32,
    ) {
        if interface == ObjectInterface::XdgWmBase
            || interface == ObjectInterface::WpViewporter
            || interface == ObjectInterface::WpFractionalScaleManagerV1
        {
            self.mapper.ignore_global(name);
        } else if interface == ObjectInterface::ZwpLinuxDmabufV1 {
            self.mapper
                .forward_global(slf, name, interface, version.min(4));
        } else {
            self.mapper.forward_global(slf, name, interface, version);
        }
    }

    fn handle_global_remove(&mut self, slf: &Rc<WlRegistry>, name: u32) {
        self.mapper.forward_global_remove(slf, name);
    }

    fn handle_bind(&mut self, slf: &Rc<WlRegistry>, name: u32, id: Rc<dyn Object>) {
        if name == self.xdg_wm_base_client_name {
            let wm_base = id.downcast::<XdgWmBase>();
            wm_base.set_forward_to_server(false);
            wm_base.set_handler(WmBaseHandler {
                state: Rc::clone(&self.state),
            });
        } else if name == self.viewporter_client_name {
            let viewporter = id.downcast::<WpViewporter>();
            viewporter.set_forward_to_server(false);
            viewporter.set_handler(ViewporterHandler);
        } else if name == self.fractional_scale_manager_client_name {
            let manager = id.downcast::<WpFractionalScaleManagerV1>();
            manager.set_forward_to_server(false);
            manager.set_handler(FractionalScaleManagerHandler {
                state: Rc::clone(&self.state),
            });
        } else {
            let compositor = id.try_downcast::<WlCompositor>();
            let subcompositor = id.try_downcast::<WlSubcompositor>();
            let dmabuf = id.try_downcast::<ZwpLinuxDmabufV1>();
            let drm = id.try_downcast::<WlDrm>();

            self.mapper.forward_bind(slf, name, &id);

            if let Some(compositor) = compositor {
                compositor.set_handler(CompositorHandler {
                    state: Rc::clone(&self.state),
                });
            } else if let Some(subcompositor) = subcompositor {
                subcompositor.set_handler(SubcompositorHandler);
            } else if let Some(dmabuf) = dmabuf {
                dmabuf.set_handler(DmabufHandler {
                    state: Rc::clone(&self.state),
                });
            } else if let Some(drm) = drm {
                drm.set_handler(DrmHandler {
                    state: Rc::clone(&self.state),
                });
            }
        }
    }
}

struct ClientHandlerImpl {
    state: std::rc::Weak<State>,
}

impl ClientHandler for ClientHandlerImpl {
    fn disconnected(self: Box<Self>) {
        tracing::debug!("wl-proxy-mpv: client disconnected");
        if let Some(state) = self.state.upgrade() {
            state.destroy();
        }
    }
}

fn handle_proxy_event(shared: &Rc<RefCell<SharedState>>, event: ProxyEvent) {
    match event {
        ProxyEvent::ReleaseBuffer(buffer_id) => {
            let shared = shared.borrow();
            if let Some(info) = shared.buffer_info.get(&buffer_id) {
                info.buffer.send_release();
            }
        }
        ProxyEvent::FrameDone {
            callback_batch_id,
            time_ms,
        } => {
            if let Some(callbacks) = shared
                .borrow_mut()
                .frame_callbacks
                .remove(&callback_batch_id)
            {
                for callback in callbacks {
                    callback.send_done(time_ms);
                    callback.delete_id();
                }
            }
        }
    }
}

fn handle_viewport_update(shared: &Rc<RefCell<SharedState>>, viewport: Viewport) {
    let mut state = shared.borrow_mut();
    let (width, height, scale) = viewport.size;
    state.sink.wake = viewport.wake;
    if state.viewport == (width, height) && state.scale == scale {
        return;
    }
    state.configure_toplevels(width, height);
    state.scale = scale;
    state.viewport = (width, height);
    state.update_fractional_scales((scale * 120.0).round() as u32);
}

async fn run_client(
    state: Rc<State>,
    shared: Rc<RefCell<SharedState>>,
    event_rx: flume::Receiver<ProxyEvent>,
    viewport_rx: flume::Receiver<Viewport>,
) {
    // SAFETY: the Rc owns a stable OwnedFd until deregistration.
    let poll_fd = match unsafe { tokio::io::unix::AsyncFd::register(Rc::clone(state.poll_fd())) } {
        Ok(fd) => fd,
        Err(e) => {
            tracing::error!("wl-proxy-mpv: failed to register poll fd: {e}");
            return;
        }
    };

    while state.is_not_destroyed() {
        if let Err(e) = state.dispatch_available() {
            tracing::error!("wl-proxy-mpv: dispatch failed: {e}");
            return;
        }

        if let Err(e) = state.before_poll() {
            tracing::error!("wl-proxy-mpv: failed to prepare poll: {e}");
            return;
        }

        tokio::select! {
            result = poll_fd.readable() => match result {
                Ok(mut guard) => guard.clear_ready(),
                Err(e) => {
                    tracing::error!("wl-proxy-mpv: failed to poll Wayland fd: {e}");
                    return;
                }
            },
            event = event_rx.recv_async() => match event {
                Ok(event) => handle_proxy_event(&shared, event),
                Err(_) => return,
            },
            viewport = viewport_rx.recv_async() => match viewport {
                Ok(mut viewport) => {
                    while let Ok(latest) = viewport_rx.try_recv() {
                        viewport = latest;
                    }
                    handle_viewport_update(&shared, viewport);
                }
                Err(_) => return,
            },
        }
    }
}

pub fn serve_client(
    socket: OwnedFd,
    upstream: String,
    formats: Vec<(u32, u64)>,
    sink: FrameSink,
    viewport_rx: flume::Receiver<Viewport>,
) {
    let state = match State::builder(Baseline::ALL_OF_THEM)
        .with_server_display_name(&upstream)
        .build()
    {
        Ok(state) => state,
        Err(e) => {
            tracing::error!("wl-proxy-mpv: failed to create state: {e}");
            return;
        }
    };
    // The viewport channel can close before the client disconnects on a
    // quick switch. Keep the destructor on this stack, outside wl-proxy's
    // object graph, so every return path breaks State's reference cycles.
    let _cleanup = state.create_destructor();
    let client = match state.add_client(&Rc::new(socket)) {
        Ok(client) => client,
        Err(e) => {
            tracing::error!("wl-proxy-mpv: failed to add client: {e}");
            return;
        }
    };
    client.set_handler(ClientHandlerImpl {
        state: Rc::downgrade(&state),
    });

    let (event_tx, event_rx) = flume::unbounded();
    let shared = Rc::new(RefCell::new(SharedState {
        sink,
        allowed: formats.into_iter().collect(),
        scale: 1.0,
        viewport: (960, 540),
        buffer_info: HashMap::new(),
        event_tx,
        frame_callbacks: HashMap::new(),
        next_callback_batch_id: 1,
        toplevels: Vec::new(),
        configure_serial: 1,
        fractional_scales: Vec::new(),
        surfaces: Vec::new(),
    }));
    client.display().set_handler(DisplayHandler {
        state: Rc::clone(&shared),
    });

    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .build()
    {
        Ok(runtime) => runtime,
        Err(e) => {
            tracing::error!("wl-proxy-mpv: failed to create runtime: {e}");
            return;
        }
    };
    runtime.block_on(run_client(state, shared, event_rx, viewport_rx));
}

#[cfg(test)]
mod tests {
    use super::{
        DmabufFrame, FrameCallbacks, FrameSink, ProxyEvent, SurfaceContentUpdate, SurfaceUpdate,
    };

    #[test]
    fn eviction_finishes_callbacks_and_only_releases_the_displaced_frame() {
        let (tx, frames) = flume::bounded(1);
        let sink = FrameSink {
            tx,
            evict: frames.clone(),
            wake: std::sync::Arc::new(|| {}),
            start: std::time::Instant::now(),
        };
        let (events, rx) = flume::unbounded();
        for id in [1, 2] {
            sink.push(SurfaceUpdate {
                content: SurfaceContentUpdate::Frame(DmabufFrame {
                    width: 1,
                    height: 1,
                    format: 0,
                    modifier: 0,
                    planes: vec![],
                    buffer_id: id,
                    event_tx: events.clone(),
                }),
                frame_callbacks: Some(FrameCallbacks {
                    callback_batch_id: id,
                    event_tx: events.clone(),
                }),
            });
        }
        assert!(matches!(
            rx.try_recv(),
            Ok(ProxyEvent::FrameDone {
                callback_batch_id: 1,
                ..
            })
        ));
        assert!(matches!(rx.try_recv(), Ok(ProxyEvent::ReleaseBuffer(1))));
        assert!(rx.is_empty());

        let frame = frames.try_recv().unwrap().into_content(sink.start);
        assert!(matches!(
            rx.try_recv(),
            Ok(ProxyEvent::FrameDone {
                callback_batch_id: 2,
                ..
            })
        ));
        assert!(rx.is_empty());
        drop(frame);
        assert!(matches!(rx.try_recv(), Ok(ProxyEvent::ReleaseBuffer(2))));
        assert!(rx.is_empty());
    }
}
