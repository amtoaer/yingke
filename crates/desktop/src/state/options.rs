use super::Route;
use yingke_core::ipc::Decoder;
use yingke_hongguo::{Category, People};

#[derive(Clone, Copy)]
pub(super) enum Watch {
    Resume,
    Episode(u32),
}

#[derive(Default)]
pub struct Options {
    pub silent: bool,
    pub window: bool,
    pub metrics: bool,
    pub decoder: Option<Decoder>,
    pub page: Route,
    pub paused: bool,
    pub(super) watch: Option<Watch>,
}
impl Options {
    pub fn parse() -> Self {
        Self::from_args(std::env::args_os().skip(1)).unwrap_or_else(|| {
            eprintln!("不支持的启动参数。请使用 yingke --help 查看可用选项。");
            std::process::exit(2);
        })
    }
    fn from_args(mut args: impl Iterator<Item = std::ffi::OsString>) -> Option<Self> {
        let mut o = Self {
            metrics: std::env::var_os("YINGKE_METRICS").is_some(),
            ..Self::default()
        };
        while let Some(arg) = args.next() {
            match arg.to_str() {
                Some("--stars") => o.page = Route::Stars(People::All, 1),
                Some("--catalog") => o.page = Route::Library(Category::Real, String::new(), 1),
                Some("--actor") => {
                    if let Some(id) = args
                        .next()
                        .and_then(|v| v.into_string().ok())
                        .filter(|s| yingke_hongguo::valid_id(s))
                    {
                        o.page = Route::Actor(id, 1);
                    }
                }
                Some("--null-audio") => o.silent = true,
                Some("--window") => o.window = true,
                Some("--paused") => o.paused = true,
                Some("--continue") => o.watch = Some(Watch::Resume),
                Some("--episode") => {
                    o.watch = args
                        .next()
                        .and_then(|n| n.to_string_lossy().parse().ok())
                        .filter(|n| (1..=100000).contains(n))
                        .map(Watch::Episode)
                }
                Some("--hwdec") => {
                    o.decoder = args
                        .next()
                        .and_then(|v| Decoder::ALL.into_iter().find(|d| v == d.option()))
                }
                Some("--search") => {
                    if let Some(q) = args.next() {
                        let q = q.to_string_lossy();
                        if let Some(id) = yingke_hongguo::series_input(&q) {
                            o.page = Route::Detail(id);
                        } else if !q.contains("://") && !q.trim_start().starts_with('/') {
                            o.page = Route::Search(q.trim().chars().take(80).collect(), 1)
                        }
                    }
                }
                Some("--show") => {
                    if let Some(id) = args
                        .next()
                        .and_then(|s| s.into_string().ok())
                        .filter(|s| yingke_hongguo::valid_id(s))
                    {
                        o.page = Route::Detail(id)
                    }
                }
                Some("--history") => o.page = Route::History,
                _ => return None,
            }
        }
        Some(o)
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_file_arguments_and_removed_modes() {
        for args in [
            &["movie.mp4"][..],
            &["/tmp/series"],
            &["--", "list.m3u"],
            &["--local"],
            &["--offline"],
            &["--api", "https://example.test"],
            &["--api-only", "https://example.test"],
            &["--app"],
        ] {
            assert!(Options::from_args(args.iter().map(Into::into)).is_none());
        }
    }
}
