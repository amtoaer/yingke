mod bridge;
mod icons;
mod mpris;
mod net;
mod playback;
mod proxy;
mod state;
mod theme;
mod tray;
mod ui;
use playback::Panel;
use rune::{App, AppSpec, CloseResponse, ColorScheme, Key, KeyEvent, MediaKey, Tx};
use state::{Options, Route, State};

const APP_ID: &str = "io.github.amtoaer.Yingke";

const PIP_WINDOW: &str = "pip";

fn toggle_full_screen(s: &mut State, tx: &mut Tx) {
    if let Some(window) = &s.pip {
        window.close();
        tx.in_window("main", |tx| tx.set_full_screen(true));
    } else {
        tx.toggle_full_screen();
    }
}

fn on_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    use Key::*;
    let playing = s.route == Route::Player;
    let pip = tx.window_key() == Some(PIP_WINDOW);
    match &event.key {
        Command('q') => tx.quit(),
        Command('w') => {
            if pip || s.close_request(tx) == CloseResponse::Close {
                tx.close_window()
            }
        }
        Command('k') if !pip => {
            if playing {
                s.previous();
            }
            tx.focus_when_shown("search", true);
        }
        Command(',') => s.go(Route::Settings),
        Function(11) => toggle_full_screen(s, tx),
        Escape | BrowserBack if pip => tx.close_window(),
        BrowserBack => s.previous(),
        BrowserForward => s.next(),
        Escape => {
            if s.search.focused || s.recent_open || s.drawer || s.delete_all {
                s.recent_open = false;
                s.drawer = false;
                s.delete_all = false;
                tx.blur();
            } else if playing && s.player.panel.take().is_some() {
            } else if let Some(window) = &s.pip {
                window.close();
            } else if s.full.get() {
                tx.set_full_screen(false);
            } else {
                s.previous();
            }
        }
        _ if tx.focused() == Some("search") => return false,
        Function(5) => s.reload(true),
        Text(v) if !playing && v == "?" => s.go(Route::Keys),
        Text(v) if !playing && v == "/" => {
            tx.focus("search", true);
        }
        _ if !playing => return false,
        _ if tx.key_repeat() && !matches!(event.key, Left | Right | Up | Down) => return true,
        Media(MediaKey::PlayPause) => s.toggle_play(),
        Media(MediaKey::Play) => s.pause(false),
        Media(MediaKey::Pause) => s.pause(true),
        Media(MediaKey::Stop) => s.previous(),
        Media(MediaKey::Next) | PageDown => s.step(1),
        Media(MediaKey::Previous) | PageUp => s.step(-1),
        Left | Media(MediaKey::Rewind) => s.seek(s.player.clock.time - 5.),
        Right | Media(MediaKey::FastForward) => s.seek(s.player.clock.time + 5.),
        Home => s.seek(0.),
        Up | Down => {
            s.set_volume(s.settings().volume + if matches!(event.key, Up) { 5. } else { -5. });
            s.persist();
            s.notify(format!("音量  {:.0}%", s.settings().volume))
        }
        Text(v) => match v.to_ascii_lowercase().as_str() {
            " " | "k" => s.toggle_play(),
            "m" => s.mute(),
            "w" => ui::toggle_pip(s, tx),
            "d" if s.pip.is_none() => s.danmaku(),
            "f" => toggle_full_screen(s, tx),
            "n" => s.step(1),
            "p" => s.step(-1),
            "i" if !pip => s.player.menu(Panel::Info),
            "?" if !pip => s.player.menu(Panel::Keys),
            "0" => s.seek(0.),
            "[" | "]" => {
                s.speed(s.settings().speed + if v == "[" { -0.25 } else { 0.25 });
                s.notify(format!("{} 倍速", s.settings().speed))
            }
            _ => return false,
        },
        _ => return false,
    }
    true
}
fn main() {
    if let Some(arg) = std::env::args_os().nth(1) {
        if arg == "--version" {
            println!("映刻 {} · Rune / libmpv", env!("CARGO_PKG_VERSION"));
            return;
        }
        if arg == "--help" || arg == "-h" {
            println!(
                "映刻 · 原生短剧客户端\n\n  yingke [选项]\n\n  --paused         暂停起播\n  --null-audio     使用静音测试输出\n  --window         使用独立视频窗口\n  --hwdec MODE     auto / vulkan / nvdec / vaapi / no\n\n  Ctrl+K 搜索    ? 快捷键"
            );
            #[cfg(feature = "test-fixture")]
            println!(
                "\n测试导航\n  yingke --search 关键词 | --show 剧集ID | --history\n  yingke --show 剧集ID [--episode 集号 | --continue]\n  yingke --stars | --actor 演员ID | --catalog"
            );
            return;
        }
    }
    let options = Options::parse();
    if !rune::single_instance(APP_ID) {
        return;
    }
    let spec = AppSpec {
        min_size: Some((360., 340.)),
        setup: Some(State::setup),
        poll: Some(State::tick),
        on_key: Some(on_key),
        ..AppSpec::without_init("映刻", (1240., 796.), ui::view)
    };
    rune::set_app_id(APP_ID);
    let app = App::new(spec);
    tray::SystemTray::follow_system(app.handle());
    let handle = app.handle();
    let main = app.handle();
    app.init_send(move || State::prepare(handle, options), |init| init())
        .on_window(move |window| {
            let window = window.clone();
            main.update(move |s, _| s.main_window = Some(window));
        })
        .color_scheme(ColorScheme::System)
        .media_keys()
        .on_reopen(|s, _, _| {
            s.activate_main(None);
            true
        })
        .on_close_request(State::close_request)
        .on_close(State::shutdown)
        .on_quit(State::shutdown)
        .run()
}
