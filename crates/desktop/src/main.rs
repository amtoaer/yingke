mod bridge;
mod icons;
mod net;
mod playback;
mod proxy;
mod sources;
mod state;
mod theme;
mod ui;
mod worker_path;
use playback::Panel;
use rune::{App, AppSpec, ColorScheme, Key, KeyEvent, MediaKey, Tx};
use state::{Route, State};

fn on_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    use Key::*;
    let playing = s.route == Route::Player;
    match &event.key {
        Command('q' | 'w') => tx.close_window(),
        Command('o') => s.select(tx, false, None),
        Command('k') => {
            if playing {
                s.previous();
            }
            tx.focus_when_shown("search", true);
        }
        Command(',') => s.go(Route::Settings),
        Function(11) => tx.toggle_full_screen(),
        BrowserBack => s.previous(),
        BrowserForward => s.next(),
        Escape => {
            if s.search.focused || s.recent_open || s.drawer || s.delete_all {
                s.recent_open = false;
                s.drawer = false;
                s.delete_all = false;
                tx.blur();
            } else if playing && s.player.panel.take().is_some() {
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
            "d" => s.danmaku(),
            "f" => tx.toggle_full_screen(),
            "n" => s.step(1),
            "p" => s.step(-1),
            "i" => s.player.menu(Panel::Info),
            "?" => s.player.menu(Panel::Keys),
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
                "映刻 · 原生短剧客户端\n\n  yingke [视频文件、目录或 M3U 片单]\n  yingke --search 关键词 | --show 剧集ID | --local | --history\n  yingke --show 剧集ID [--episode 集号 | --continue]\n  yingke --stars | --actor 演员ID | --catalog\n\n  --api URL        使用获授权的业务服务并保留官网来源\n  --api-only URL   仅访问指定业务服务和它提供的媒体\n  --app            使用红果 App 匿名设备来源并保留官网来源\n  --app-only       仅使用红果 App 来源\n  --offline        仅使用本地目录和缓存\n  --paused         暂停起播\n  --null-audio     使用静音测试输出\n  --window         使用独立视频窗口\n  --hwdec MODE     auto / vulkan / nvdec / vaapi / no\n\n  Ctrl+O 打开文件    Ctrl+K 搜索    ? 快捷键"
            );
            return;
        }
    }
    let spec = AppSpec {
        min_size: Some((360., 340.)),
        setup: Some(State::setup),
        poll: Some(State::tick),
        on_key: Some(on_key),
        ..AppSpec::new("映刻", (1240., 796.), State::new, ui::view)
    };
    App::new(spec)
        .app_id("io.github.amtoaer.Yingke")
        .color_scheme(ColorScheme::System)
        .media_keys()
        .on_close(State::shutdown)
        .on_quit(State::shutdown)
        .on_open_files(|s, files, _| {
            if let Some(p) = files.first() {
                s.open(p, None, true)
            }
        })
        .run()
}
