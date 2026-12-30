use crate::{APP_ID, state::State};
use rune::{
    AppHandle, CloseResponse, SvgRasterOptions, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec, Tx,
    svg_rgba_with_options,
};

pub struct SystemTray {
    app: AppHandle<State>,
    icon: Tray,
    pub hidden: bool,
}

impl SystemTray {
    pub fn new(app: AppHandle<State>) -> Option<Self> {
        let (w, h, pixels) = svg_rgba_with_options(
            include_bytes!("../../../packaging/io.github.amtoaer.Yingke.svg"),
            &SvgRasterOptions::new(64),
        )
        .ok()?;
        let spec = TraySpec::new(APP_ID, "映刻", TrayIcon::rgba(w, h, pixels))
            .tooltip("映刻")
            .menu(vec![
                TrayItem::action("open", "显示映刻"),
                TrayItem::action("quit", "退出"),
            ]);
        let handle = app.clone();
        let icon = Tray::new(spec, move |event| {
            let token = match event {
                TrayEvent::Activate { token } => token,
                TrayEvent::Menu(id) if id == "open" => Tray::take_activation_token(),
                TrayEvent::Menu(id) if id == "quit" => return handle.quit(),
                TrayEvent::HostChanged(false) => {
                    return handle.update(|s, _| {
                        if let Some(tray) = &mut s.tray
                            && tray.hidden
                        {
                            tray.hidden = false;
                            tray.app.show();
                        }
                    });
                }
                _ => return,
            };
            handle.update(move |s, _| {
                if let Some(tray) = &mut s.tray {
                    tray.hidden = false;
                    tray.app.activate(token.unwrap_or_default());
                }
            });
        })
        .ok()?;
        Some(Self {
            app,
            icon,
            hidden: false,
        })
    }
}

impl State {
    pub fn close_request(&mut self, _: &mut Tx) -> CloseResponse {
        if let Some(tray) = &mut self.tray
            && tray.icon.host_shown() == Some(true)
        {
            tray.hidden = true;
            tray.app.hide();
            CloseResponse::Defer
        } else {
            CloseResponse::Close
        }
    }
}
