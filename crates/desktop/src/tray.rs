use crate::{APP_ID, icons::LOGO, state::State};
use rune::{
    AppHandle, CloseResponse, SvgRasterOptions, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec, Tx,
    svg_rgba_with_options,
};
use yingke_core::ThemeMode;

fn tray_icon(mode: ThemeMode, system_dark: bool) -> Option<TrayIcon> {
    let (bg, fg) = if mode.is_dark(!system_dark) {
        ("black", "white")
    } else {
        ("white", "black")
    };
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 22 22">
            <rect width="22" height="22" rx="5" fill="{bg}"/>
            <svg x="3" y="3" width="16" height="16" viewBox="0 0 {0} {0}" color="{fg}">{1}</svg>
        </svg>"#,
        LOGO.view, LOGO.body,
    );
    let (w, h, pixels) = svg_rgba_with_options(svg.as_bytes(), &SvgRasterOptions::new(64)).ok()?;
    Some(TrayIcon::rgba(w, h, pixels))
}

pub struct SystemTray {
    app: AppHandle<State>,
    icon: Tray,
    system_dark: bool,
    pub hidden: bool,
}

impl SystemTray {
    pub fn follow_system(app: AppHandle<State>) {
        rune::last_appearance(None, move |appearance| {
            let dark = appearance.dark.unwrap_or(true);
            app.update_if(move |s, _| {
                if let Some(tray) = &mut s.tray
                    && tray.system_dark != dark
                {
                    tray.system_dark = dark;
                    if s.lib.settings.tray_icon_mode == ThemeMode::System {
                        tray.set_mode(ThemeMode::System);
                    }
                }
                false
            });
        });
    }

    pub fn new(app: AppHandle<State>, mode: ThemeMode) -> Option<Self> {
        let spec = TraySpec::new(APP_ID, "映刻", tray_icon(mode, true)?)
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
                    return handle.update(|s, _| s.restore_from_tray());
                }
                _ => return,
            };
            handle.update(move |s, _| s.activate_main(token));
        })
        .ok()?;
        Some(Self {
            app,
            icon,
            system_dark: true,
            hidden: false,
        })
    }

    fn set_mode(&self, mode: ThemeMode) {
        if let Some(icon) = tray_icon(mode, self.system_dark)
            && let Err(e) = self.icon.set_icon(icon)
        {
            eprintln!("更新托盘图标失败 · {e}");
        }
    }
}

impl State {
    pub fn set_tray_icon_mode(&mut self, mode: ThemeMode) {
        self.lib.settings.tray_icon_mode = mode;
        if let Some(tray) = &self.tray {
            tray.set_mode(mode);
        }
        self.persist();
    }

    pub fn activate_main(&mut self, token: Option<String>) {
        if let Some(tray) = &mut self.tray {
            tray.hidden = false;
        }
        if let Some(window) = &self.main_window {
            window.activate(token.unwrap_or_default());
        }
    }

    pub fn restore_from_tray(&mut self) {
        if let Some(tray) = &mut self.tray
            && tray.hidden
        {
            tray.hidden = false;
            tray.app.show();
        }
    }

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_icons_contrast_the_logo_with_a_rounded_background() {
        let light = tray_icon(ThemeMode::Light, false).unwrap();
        let dark = tray_icon(ThemeMode::Dark, true).unwrap();
        assert_eq!(tray_icon(ThemeMode::System, true).unwrap(), light);
        assert_eq!(tray_icon(ThemeMode::System, false).unwrap(), dark);
        assert_eq!(tray_icon(ThemeMode::Light, true).unwrap(), light);
        assert_eq!(tray_icon(ThemeMode::Dark, false).unwrap(), dark);
        let size = light.width as usize;
        let (light, _) = light.rgba.as_chunks::<4>();
        let (dark, _) = dark.rgba.as_chunks::<4>();
        assert_eq!(light[0][3], 0);
        for (a, b) in light.iter().zip(dark) {
            assert_eq!(a[3], b[3]);
        }
        let white = [255; 4];
        let black = [0, 0, 0, 255];
        for (pixels, bg, fg) in [(light, white, black), (dark, black, white)] {
            let middle = &pixels[size / 2 * size..];
            assert_eq!(middle[size / 8], bg);
            assert_eq!(middle[size / 4], fg);
            assert_eq!(middle[size / 2], fg);
        }
    }
}
