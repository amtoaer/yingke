use super::Route;
use yingke_core::ipc::Decoder;

#[derive(Clone, Copy)]
pub(super) enum Watch {
    Resume,
    #[cfg(any(test, feature = "test-fixture"))]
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
                Some("--null-audio") => o.silent = true,
                Some("--window") => o.window = true,
                Some("--paused") => o.paused = true,
                Some("--hwdec") => {
                    o.decoder = args
                        .next()
                        .and_then(|v| Decoder::ALL.into_iter().find(|d| v == d.option()))
                }
                #[cfg(feature = "test-fixture")]
                Some(arg) => o.fixture_arg(arg, &mut args)?,
                _ => return None,
            }
        }
        Some(o)
    }

    #[cfg(feature = "test-fixture")]
    fn fixture_arg(
        &mut self,
        arg: &str,
        args: &mut impl Iterator<Item = std::ffi::OsString>,
    ) -> Option<()> {
        use yingke_hongguo::Category;

        match arg {
            "--stars" => self.page = Route::Stars,
            "--catalog" => self.page = Route::Library(Category::Real, String::new()),
            "--history" => self.page = Route::History,
            "--actor" | "--show" => {
                if let Some(id) = args
                    .next()
                    .and_then(|v| v.into_string().ok())
                    .filter(|s| yingke_hongguo::valid_id(s))
                {
                    self.page = if arg == "--actor" {
                        Route::Actor(id)
                    } else {
                        Route::Detail(id)
                    };
                }
            }
            "--continue" => self.watch = Some(Watch::Resume),
            "--episode" => {
                self.watch = args
                    .next()
                    .and_then(|n| n.to_string_lossy().parse().ok())
                    .filter(|n| (1..=100000).contains(n))
                    .map(Watch::Episode)
            }
            "--search" => {
                if let Some(q) = args.next() {
                    let q = q.to_string_lossy();
                    if let Some(id) = yingke_hongguo::series_input(&q) {
                        self.page = Route::Detail(id);
                    } else if !q.contains("://") && !q.trim_start().starts_with('/') {
                        self.page = Route::Search(q.trim().chars().take(80).collect())
                    }
                }
            }
            _ => return None,
        }
        Some(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigation_and_episode_arguments_require_the_fixture() {
        for args in [
            &["--stars"][..],
            &["--catalog"],
            &["--actor", "9000001"],
            &["--history"],
            &["--search", "暮色列车"],
            &["--show", "9000001"],
            &["--continue"],
            &["--episode", "1"],
        ] {
            assert_eq!(
                Options::from_args(args.iter().map(Into::into)).is_some(),
                cfg!(feature = "test-fixture"),
                "{args:?}"
            );
        }
    }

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
