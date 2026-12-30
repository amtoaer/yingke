use anyhow::Result;
use std::{os::unix::net::UnixStream, path::Path, time::Instant};
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_pointer::{Axis, ButtonState},
        wl_registry::{self, WlRegistry},
    },
};
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1 as Manager,
    zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1 as Device,
};

struct State;
impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
delegate_noop!(State: ignore Manager);
delegate_noop!(State: ignore Device);

pub struct Pointer {
    conn: Connection,
    device: Device,
    start: Instant,
    height: u32,
}
impl Pointer {
    pub fn new(socket: &Path, height: u32) -> Result<Self> {
        let conn = Connection::from_socket(UnixStream::connect(socket)?)?;
        let (globals, queue) = registry_queue_init::<State>(&conn)?;
        let manager: Manager = globals.bind(&queue.handle(), 1..=1, ())?;
        let device = manager.create_virtual_pointer(None, &queue.handle(), ());
        conn.roundtrip()?;
        Ok(Self {
            conn,
            device,
            height,
            start: Instant::now(),
        })
    }

    pub fn motion(&self, x: u32, y: u32) -> Result<()> {
        self.device.motion_absolute(
            self.start.elapsed().as_millis() as u32,
            x,
            y,
            1280,
            self.height,
        );
        self.device.frame();
        self.conn.flush()?;
        super::sleep(80);
        Ok(())
    }

    pub fn scroll(&self, distance: f64) -> Result<()> {
        self.device.axis(
            self.start.elapsed().as_millis() as u32,
            Axis::VerticalScroll,
            distance,
        );
        self.device.frame();
        self.conn.flush()?;
        Ok(())
    }

    fn button(&self, state: ButtonState) -> Result<()> {
        self.device
            .button(self.start.elapsed().as_millis() as u32, 0x110, state);
        self.device.frame();
        self.conn.flush()?;
        super::sleep(150);
        Ok(())
    }

    pub fn click(&self, x: u32, y: u32) -> Result<()> {
        self.drag(x, x, y)
    }

    pub fn drag(&self, from: u32, to: u32, y: u32) -> Result<()> {
        self.drag_to((from, y), (to, y))
    }

    pub fn drag_to(&self, from: (u32, u32), to: (u32, u32)) -> Result<()> {
        self.motion(from.0, from.1)?;
        self.button(ButtonState::Pressed)?;
        if from != to {
            for step in 1..=6 {
                let at = |a: u32, b: u32| (a * (6 - step) + b * step) / 6;
                self.motion(at(from.0, to.0), at(from.1, to.1))?;
            }
        }
        self.button(ButtonState::Released)
    }
}
