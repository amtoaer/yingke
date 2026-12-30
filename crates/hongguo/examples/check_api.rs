//! A read-only, single-operation diagnostic for a configured business provider.
//! Reuses the application's production parser and media checks. It never starts
//! mpv, hits the public website as a fallback, or prints IDs, URLs or payloads.
use serde_json::{Value, json};
use std::process::ExitCode;
use yingke_hongguo::{Api, Category, Chart, DramaSource, Error, People, Query};

const HELP: &str = "用法  yingke-check ROOT OP [参数]
  search 关键词        搜索第一页
  catalog              真人剧分类第一页
  hot                  热播榜第一页
  stars                剧星榜第一页
  actor 演员ID         演员资料与作品
  series 剧ID          总集数和可选集号
  comments 剧ID 集号   指定集的弹幕计数
  play 剧ID 集号 [P]   检查播放许可和 MP4 文件头，P 为 480、720、1080 等
只对有权访问的业务服务使用，只输出摘要，退出码 0 表示通过，1 表示未通过，2 表示参数错误。";

fn failure(error: &Error) -> Value {
    let code = match error {
        Error::Busy => "RATE_LIMITED",
        Error::Empty => "EMPTY_RESPONSE",
        Error::Protected => "PROTECTED",
        Error::Authorization => "AUTH_REQUIRED",
        Error::Expired => "EXPIRED",
        Error::Unavailable => "UNAVAILABLE",
        Error::Shape => "INVALID_RESPONSE",
        Error::Status(_) => "HTTP",
        Error::Url => "INVALID_ADDRESS_OR_ID",
        Error::Network => "NETWORK",
        Error::Timeout => "TIMEOUT",
        Error::Official => "OFFICIAL_ONLY",
        Error::Limit => "TOO_LARGE",
        Error::Unsupported => "UNSUPPORTED",
        Error::App(_) => "APP_ERROR",
    };
    json!({"ok":false,"code":code,"message":error.to_string()})
}

async fn check(
    root: &str,
    query: Query,
    action: &str,
    n: u32,
    quality: u32,
) -> Result<Value, Error> {
    let api = Api::new(root)?;
    let page = api.page(&query).await?;
    if let Query::Detail(id) = query {
        let item = page.items.first().ok_or(Error::Shape)?;
        if action == "series" {
            let numbers: Vec<_> = item
                .episodes
                .iter()
                .enumerate()
                .map(|(i, e)| e.number(i))
                .collect();
            return Ok(
                json!({"ok":true,"total":item.total,"listed":numbers.len(),"first_numbers":&numbers[..numbers.len().min(32)],"cast":item.people.len()}),
            );
        }
        let i = item.episode_number(n).ok_or(Error::Unavailable)?;
        let ep = &item.episodes[i];
        if action == "comments" {
            let c = api.comments(&id, &ep.id).await?;
            return Ok(
                json!({"ok":true,"episode":n,"count":c.items.len(),"partial":c.partial,"truncated":c.truncated}),
            );
        }
        let s = api.stream(&id, ep, quality).await?;
        return Ok(
            json!({"ok":true,"episode":n,"width":s.width,"height":s.height,"seconds":s.seconds,
                         "quality":s.quality,"refreshed":s.refreshed,"checked":"mp4_init"}),
        );
    }
    Ok(
        json!({"ok":true,"items":page.items.len(),"actors":page.actors.len(),"actor":page.actor.is_some(),"genres":page.genres.len(),"more":page.more}),
    )
}
#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    if matches!(&args[..], ["-h" | "--help"]) {
        println!("{HELP}");
        return ExitCode::SUCCESS;
    }
    let invalid = || {
        eprintln!("{HELP}");
        ExitCode::from(2)
    };
    let [base, action, rest @ ..] = args.as_slice() else {
        return invalid();
    };
    let mut episode = 0;
    let mut quality = 0;
    let query = match (*action, rest) {
        ("search", [q]) => Query::Search(q.to_string(), 1),
        ("catalog", []) => Query::Category(Category::Real, String::new(), 1),
        ("hot", []) => Query::Rank(Chart::Hot, 1),
        ("stars", []) => Query::Stars(People::All, 1),
        ("actor", [id]) => Query::Actor(id.to_string(), 1),
        ("series", [id]) => Query::Detail(id.to_string()),
        ("comments" | "play", [id, num, opts @ ..]) => {
            match opts {
                [] => {}
                [q] if *action == "play" => {
                    let Some(q) = q.parse::<u32>().ok().filter(|q| (1..=4320).contains(q)) else {
                        return invalid();
                    };
                    quality = q;
                }
                _ => return invalid(),
            }
            let Some(num) = num.parse::<u32>().ok().filter(|n| (1..=100000).contains(n)) else {
                return invalid();
            };
            episode = num;
            Query::Detail(id.to_string())
        }
        _ => return invalid(),
    };
    match check(base, query, action, episode, quality).await {
        Ok(out) => {
            println!("{out}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            println!("{}", failure(&err));
            ExitCode::FAILURE
        }
    }
}
