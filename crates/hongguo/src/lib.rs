//! Public catalogue, artist and series data. Website availability is not a playback grant.
#![recursion_limit = "256"]
mod app;
mod bvc2;
pub mod cenc;
mod media;
mod play;
mod proxy;
mod service;
mod sign;
pub use app::AppSource;
pub use bvc2::prepare as prepare_bytevc2;
pub use bvc2::set_binary_path as set_bvc2_binary;
pub use play::{Codec, Stream};
pub use proxy::MediaProxy;
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use serde_json::Value;
pub use service::{CommentPage, DramaSource, Feed, People, Service};
#[cfg(feature = "test-fixture")]
#[path = "../tests/fixture/mod.rs"]
mod fixture;
#[cfg(feature = "test-fixture")]
pub use fixture::Fixture;
use std::{collections::HashSet, time::Duration};
use thiserror::Error;
use yingke_core::{Episode, Media, Person, Show};

const SITE: &str = "https://hongguoduanju.com";
#[derive(Error, Debug)]
pub enum Error {
    #[error("连接超时，请稍后重试")]
    Timeout,
    #[error("当前无法连接内容服务")]
    Network,
    #[error("内容服务暂不可用（HTTP {0}）")]
    Status(u16),
    #[error("内容格式已变化，请稍后重试")]
    Shape,
    #[error("响应超过大小上限")]
    Limit,
    #[error("无效的内容链接")]
    Url,
    #[error("此片源需要官方播放器")]
    Official,
    #[error("当前来源需要授权")]
    Authorization,
    #[error("当前来源没有提供这一项数据")]
    Unsupported,
    #[error("本集需要官方播放器或播放许可")]
    Protected,
    #[error("本集暂未开放播放")]
    Unavailable,
    #[error("播放地址已过期，请重新加载")]
    Expired,
    #[error("请求过于频繁，请稍后再试")]
    Busy,
    #[error("App 接口返回空响应，设备可能暂时受限；请稍后重试")]
    Empty,
    #[error("{0}")]
    App(String),
}
type Result<T> = std::result::Result<T, Error>;
fn net(e: reqwest::Error) -> Error {
    if e.is_timeout() {
        Error::Timeout
    } else {
        Error::Network
    }
}
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq, Serialize, Deserialize)]
pub enum Chart {
    Hot,
    New,
    Prestige,
    Search,
    Real,
    Comic,
    Ai,
}
impl Chart {
    pub const MAIN: [Self; 3] = [Self::Hot, Self::New, Self::Prestige];
    pub const ALL: [Self; 7] = [
        Self::Hot,
        Self::New,
        Self::Prestige,
        Self::Search,
        Self::Real,
        Self::Comic,
        Self::Ai,
    ];
    pub fn slug(self) -> &'static str {
        match self {
            Self::Hot => "hot-drama",
            Self::New => "new-drama",
            Self::Prestige => "prestige-drama",
            Self::Search => "hot-search-drama",
            Self::Real => "hot-real-drama",
            Self::Comic => "hot-comic-drama",
            Self::Ai => "hot-ai-drama",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Hot => "热播榜",
            Self::New => "新剧榜",
            Self::Prestige => "高分真人剧",
            Self::Search => "热搜榜",
            Self::Real => "真人剧热播",
            Self::Comic => "漫剧热播",
            Self::Ai => "AI 剧热播",
        }
    }
}
#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq, Serialize, Deserialize)]
pub enum Category {
    Real,
    Comic,
    Ai,
}
impl Category {
    pub const ALL: [Self; 3] = [Self::Real, Self::Comic, Self::Ai];
    pub fn slug(self) -> &'static str {
        match self {
            Self::Real => "real-drama",
            Self::Comic => "comic-drama",
            Self::Ai => "ai-drama",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Real => "真人剧",
            Self::Comic => "漫剧",
            Self::Ai => "AI 剧",
        }
    }
}
#[derive(Debug, Clone, Hash, Eq, PartialEq, Serialize, Deserialize)]
pub enum Query {
    Home,
    Rank(Chart, u32),
    Category(Category, String, u32),
    Detail(String),
    Actor(String, u32),
    Stars(People, u32),
    Search(String, u32),
}
pub fn valid_id(s: &str) -> bool {
    (6..=30).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())
}
/// Accept only an ID or an official public page. The original URL is never
/// navigated or sent to a search endpoint.
pub fn series_input(value: &str) -> Option<String> {
    let s = value.trim();
    if s.len() >= 15 && valid_id(s) {
        return Some(s.into());
    }
    let u = Url::parse(s).ok()?;
    if u.origin() != Url::parse(SITE).ok()?.origin()
        || !u.username().is_empty()
        || u.password().is_some()
    {
        return None;
    }
    let id = if u.path() == "/detail" {
        u.query_pairs()
            .find(|(k, _)| k == "series_id")?
            .1
            .to_string()
    } else {
        let path = u.path().trim_end_matches('/');
        let id = path.strip_prefix("/player/")?.split('/').next()?;
        public_player(id, path)?;
        id.to_string()
    };
    valid_id(&id).then_some(id)
}
pub fn official(id: &str) -> Option<String> {
    valid_id(id).then(|| format!("{SITE}/player/{id}"))
}
/// Only allow same-series HTML links rendered on the public detail page.
/// No query strings, hashes, path traversal, foreign hosts or media URLs.
pub fn public_player(id: &str, path: &str) -> Option<String> {
    if !valid_id(id) {
        return None;
    }
    let prefix = format!("/player/{id}");
    let rest = path.strip_prefix(&prefix)?;
    if !rest.is_empty() {
        let segment = rest.strip_prefix('/')?;
        if !(2..=128).contains(&segment.len())
            || !segment.starts_with('v')
            || !segment
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            return None;
        }
    }
    Some(format!("{SITE}{path}"))
}

fn public_episodes(item: &Show, bytes: &[u8]) -> Vec<Episode> {
    let Ok(page) = std::str::from_utf8(bytes) else {
        return vec![];
    };
    let mut seen = HashSet::new();
    let mut entries = page
        .split("<a ")
        .skip(1)
        .filter_map(|tag| {
            let (attrs, _) = tag.split_once('>')?;
            let attrs = format!(" {attrs}");
            let href = attrs.split_once(" href=\"")?.1.split_once('"')?.0;
            public_player(&item.id, href)?;
            let title = attrs.split_once(" title=\"")?.1.split_once('"')?.0;
            let n = title
                .rsplit_once(" 第")?
                .1
                .strip_suffix('集')?
                .parse::<u32>()
                .ok()?;
            if n == 0 || n > item.accessible.unwrap_or(item.total) || !seen.insert(n) {
                return None;
            }
            Some((
                n,
                Episode {
                    id: format!("public:{}:{n}", item.id),
                    title: format!("第 {n} 集"),
                    source: Media::Official(href.into()),
                },
            ))
        })
        .take(200)
        .collect::<Vec<_>>();
    entries.sort_by_key(|(n, _)| *n);
    entries.into_iter().map(|(_, ep)| ep).collect()
}
/// Some pages render related posters only in the public HTML, outside loaderData.
fn related_cards(id: &str, bytes: &[u8]) -> Vec<Show> {
    let Ok(page) = std::str::from_utf8(bytes) else {
        return vec![];
    };
    let mut seen = HashSet::new();
    fn attr<'a>(value: &'a str, name: &str) -> Option<&'a str> {
        value.split_once(name)?.1.split_once('"').map(|(x, _)| x)
    }
    page.split("<a ")
        .skip(1)
        .filter_map(|a| {
            let (tag, content) = a.split_once('>')?;
            let other = attr(tag, "href=\"/detail?series_id=")?;
            if !valid_id(other) || other == id || !seen.insert(other) {
                return None;
            }
            let body = content.split_once("</a>")?.0;
            let (title, cover) = body.split("<img ").skip(1).find_map(|pic| {
                let tag = pic.split_once('>')?.0;
                let name = attr(tag, "alt=\"")?.trim();
                if name.is_empty() || name.chars().count() > 140 {
                    return None;
                }
                let url = attr(tag, "src=\"")?.replace("&amp;", "&");
                if !trusted(&Url::parse(&url).ok()?) {
                    return None;
                }
                Some((name.replace("&amp;", "&").replace("&quot;", "\""), url))
            })?;
            let total = body
                .split_once(">共")
                .and_then(|(_, s)| s.split_once("集<"))
                .and_then(|(n, _)| n.parse().ok())
                .filter(|n| *n <= 100000)
                .unwrap_or(0);
            Some(Show {
                id: other.into(),
                title,
                cover,
                total,
                ..Default::default()
            })
        })
        .take(24)
        .collect()
}
/// A similar title may justify fetching metadata, never assigning group membership.
pub fn candidate(page: &Page) -> Option<&Show> {
    let item = page.items.first()?;
    item.group.as_ref()?;
    let prefix = item.title.chars().take(3).collect::<String>();
    if prefix.chars().count() < 2 {
        return None;
    }
    page.related
        .iter()
        .find(|r| r.id != item.id && r.title.starts_with(&prefix))
}
fn valid_slug(s: &str) -> bool {
    s.len() < 84
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
impl Query {
    fn url(&self) -> Result<Url> {
        let mut root = Url::parse(SITE).unwrap();
        match self {
            Self::Home => {}
            Self::Rank(c, page) => {
                root.set_path(&format!("/rank/{}", c.slug()));
                add_page(&mut root, *page)?;
            }
            Self::Category(c, topic, page) if valid_slug(topic) => {
                let mut path = format!("/category/{}", c.slug());
                if !topic.is_empty() {
                    path.push('/');
                    path.push_str(topic)
                }
                root.set_path(&path);
                add_page(&mut root, *page)?;
            }
            Self::Detail(id) if valid_id(id) => {
                root.set_path("/detail");
                root.query_pairs_mut().append_pair("series_id", id);
            }
            Self::Actor(id, 1) if valid_id(id) => root.set_path(&format!("/character/{id}")),
            Self::Search(q, n)
                if !q.trim().is_empty() && q.chars().count() <= 80 && *n > 0 && *n <= 50 =>
            {
                root.set_path("/api/search/result");
                root.query_pairs_mut()
                    .append_pair("aid", "8662")
                    .append_pair("query", q.trim())
                    .append_pair("page", &n.to_string());
            }
            _ => return Err(Error::Url),
        }
        Ok(root)
    }
}
fn add_page(url: &mut Url, page: u32) -> Result<()> {
    if !(1..=100).contains(&page) {
        return Err(Error::Url);
    }
    if page > 1 {
        url.query_pairs_mut().append_pair("page", &page.to_string());
    }
    Ok(())
}
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Page {
    #[serde(default)]
    pub sections: Vec<Vec<String>>,
    pub items: Vec<Show>,
    #[serde(default)]
    pub related: Vec<Show>,
    pub banners: Vec<Show>,
    pub actor: Option<Person>,
    #[serde(default)]
    pub actors: Vec<Person>,
    #[serde(default)]
    pub actor_total: Option<u32>,
    #[serde(default)]
    pub source: Feed,
    pub genres: Vec<(String, String)>,
    pub more: bool,
    pub note: String,
}
fn trusted(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.host_str().is_some_and(|h| {
            ["hongguoduanju.com", "byteimg.com", "fqnovelpic.com"]
                .iter()
                .any(|s| h == *s || h.ends_with(&format!(".{s}")))
        })
}
#[derive(Clone)]
pub struct Provider {
    client: Client,
    media: Client,
}
impl Provider {
    pub fn new() -> Result<Self> {
        let client = Client::builder()
            .user_agent("Yingke/0.2 (Linux; catalogue)")
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(12))
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                if attempt.previous().len() >= 4 || !trusted(attempt.url()) {
                    attempt.stop()
                } else {
                    attempt.follow()
                }
            }))
            .build()
            .map_err(net)?;
        let media = Client::builder()
            .user_agent("Yingke/0.2 (Linux; video)")
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(12))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(net)?;
        Ok(Self { client, media })
    }
    async fn bytes(&self, url: Url, max: usize) -> Result<Vec<u8>> {
        if !trusted(&url) {
            return Err(Error::Url);
        }
        let response = self.client.get(url).send().await.map_err(net)?;
        Self::body(response, max).await
    }
    async fn body(mut response: reqwest::Response, max: usize) -> Result<Vec<u8>> {
        if !response.status().is_success() {
            return Err(Error::Status(response.status().as_u16()));
        }
        if response.content_length().is_some_and(|n| n > max as u64) {
            return Err(Error::Limit);
        }
        let mut data = vec![];
        while let Some(chunk) = response.chunk().await.map_err(net)? {
            if data.len() + chunk.len() > max {
                return Err(Error::Limit);
            }
            data.extend_from_slice(&chunk);
        }
        Ok(data)
    }
    pub async fn fetch(&self, q: &Query) -> Result<Page> {
        let bytes = self.bytes(q.url()?, 4_000_000).await?;
        parse(q, &bytes)
    }
    pub async fn image(&self, src: &str) -> Result<Vec<u8>> {
        let u = Url::parse(src).map_err(|_| Error::Url)?;
        let bytes = self.bytes(u, 8_000_000).await?;
        image_bytes(bytes)
    }
    pub async fn availability(&self, id: &str) -> Result<Availability> {
        let u = Url::parse(&official(id).ok_or(Error::Url)?).map_err(|_| Error::Url)?;
        let data = router(&self.bytes(u, 4_000_000).await?)?;
        let view = &data["loaderData"]["player_(series_id)/page"];
        if text(&view["series_id"]) != id {
            return Err(Error::Shape);
        }
        let slots = view["accessibleEpisodeTargets"]
            .as_object()
            .map_or(0, |t| t.len());
        Ok(Availability {
            protected: view["protectedPlayback"].as_bool(),
            slots,
        })
    }
}
#[derive(Debug)]
pub struct Availability {
    pub protected: Option<bool>,
    pub slots: usize,
}
fn image_bytes(bytes: Vec<u8>) -> Result<Vec<u8>> {
    if bytes.starts_with(b"\xff\xd8\xff")
        || bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || bytes.get(8..12) == Some(b"WEBP")
    {
        Ok(bytes)
    } else {
        Err(Error::Shape)
    }
}
fn router(bytes: &[u8]) -> Result<Value> {
    let body = std::str::from_utf8(bytes).map_err(|_| Error::Shape)?;
    for (_, after) in body
        .match_indices("_ROUTER_DATA")
        .map(|(i, s)| (i, &body[i + s.len()..]))
    {
        let Some(s) = after.trim_start().strip_prefix('=') else {
            continue;
        };
        let s = s.trim_start();
        if !s.starts_with('{') {
            continue;
        }
        if let Some(Ok(obj)) = serde_json::Deserializer::from_str(s)
            .into_iter::<Value>()
            .next()
            && obj["loaderData"].is_object()
        {
            return Ok(obj);
        }
    }
    Err(Error::Shape)
}
fn text(v: &Value) -> String {
    if let Some(t) = v.as_str() {
        t.trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(4096)
            .collect()
    } else {
        v.as_u64().map(|v| v.to_string()).unwrap_or_default()
    }
}
fn pick(v: &Value, fields: &[&str]) -> String {
    fields
        .iter()
        .map(|key| text(&v[*key]))
        .find(|s| !s.is_empty())
        .unwrap_or_default()
}
fn count(v: &Value) -> Option<u32> {
    text(v).parse::<u32>().ok().filter(|n| *n <= 100000)
}
fn array(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or(&[])
}
fn person(v: &Value) -> Option<Person> {
    if v["is_label"] == true {
        return None;
    }
    let id = pick(v, &["celebrity_id", "person_id", "actor_id"]);
    let name = pick(v, &["nickname", "user_name", "name"]);
    if !valid_id(&id) || name.is_empty() {
        return None;
    }
    Some(Person {
        id,
        name,
        avatar: pick(v, &["avatar", "user_avatar"]),
        role: pick(v, &["sub_title", "description", "role", "intro"]),
    })
}
fn show(v: &Value) -> Option<Show> {
    let id = pick(v, &["series_id", "seriesId"]);
    let title = pick(v, &["series_name", "series_title", "title"]);
    if !valid_id(&id) || title.is_empty() {
        return None;
    }
    let mut tags = vec![];
    for key in ["tags", "category_list", "recommend_tags", "sub_title_list"] {
        for t in array(&v[key]) {
            let entry = if t.is_object() {
                pick(t, &["content", "name", "tag_name"])
            } else {
                text(t)
            };
            if !entry.is_empty() && !tags.contains(&entry) && tags.len() < 10 {
                tags.push(entry)
            }
        }
    }
    let group = text(&v["season_info"]["series_group_id"]);
    let total = count(&v["episode_cnt"])
        .or_else(|| count(&v["episodeCount"]))
        .or_else(|| count(&v["episode_count"]))
        .or_else(|| count(&v["series_episode_info"]["episode_total_cnt"]))
        .unwrap_or_default();
    Some(Show {
        id,
        title,
        tags,
        total,
        cover: pick(v, &["series_cover", "cover"]),
        wide: pick(v, &["background_cover_pc", "background_cover"]),
        intro: pick(v, &["series_intro", "description", "video_desc", "intro"]),
        accessible: count(&v["accessible_episode_cnt"]).or_else(|| count(&v["openEpisodeCount"])),
        group: valid_id(&group).then_some(group),
        people: array(&v["celebrities"])
            .iter()
            .filter_map(person)
            .take(60)
            .collect(),
        metric: pick(v, &["primaryMetricText", "scoreText", "heatText"]),
        episodes: vec![],
    })
}
fn parse(q: &Query, bytes: &[u8]) -> Result<Page> {
    let mut page = Page::default();
    if let Query::Search(key, _) = q {
        let v: Value = serde_json::from_slice(bytes).map_err(|_| Error::Shape)?;
        let raw = v["searchList"].as_array().ok_or(Error::Shape)?;
        page.items = raw
            .iter()
            .filter_map(|x| show(&x["video_data"]).or_else(|| show(x)))
            .collect();
        if !raw.is_empty() && page.items.is_empty() {
            return Err(Error::Shape);
        }
        page.items
            .retain(|s| s.matches(key) || s.intro.contains(key));
        page.more = v["hasMore"] == true && !page.items.is_empty();
        return Ok(page);
    }
    let root = router(bytes)?;
    let views = &root["loaderData"];
    let mut paged = &Value::Null;
    match q {
        Query::Home => {
            let x = &views["page"];
            page.banners = array(&x["bannerList"]).iter().filter_map(show).collect();
            page.sections = array(&x["homeSections"])
                .iter()
                .map(|group| {
                    array(&group["video_list"])
                        .iter()
                        .filter_map(show)
                        .map(|s| s.id)
                        .collect()
                })
                .collect();
            page.items = array(&x["homeSections"])
                .iter()
                .flat_map(|s| array(&s["video_list"]))
                .filter_map(show)
                .collect();
        }
        Query::Rank(chart, _) => {
            let view = &views[format!("rank_{}/page", chart.slug())];
            page.note = text(&view["updatedText"]);
            page.items = array(&view["content"]["rankList"])
                .iter()
                .filter_map(show)
                .collect();
            paged = &view["content"]["pagination"];
        }
        Query::Category(_, _, _) => {
            let view = &views["category_$"];
            page.genres = array(&view["selectorList"])
                .iter()
                .flat_map(|s| array(&s["items"]))
                .filter_map(|item| {
                    let slug = text(&item["selector_item_id"]);
                    let label = text(&item["show_name"]);
                    (!slug.is_empty() && valid_slug(&slug) && !label.is_empty())
                        .then_some((slug, label))
                })
                .collect();
            page.items = array(&view["recommendList"])
                .iter()
                .filter_map(show)
                .collect();
            paged = &view["pagination"];
        }
        Query::Detail(id) => {
            let view = &views["detail_page"];
            let mut s = show(&view["seriesDetail"])
                .filter(|s| &s.id == id)
                .ok_or(Error::Shape)?;
            s.metric = text(&view["seriesSocialInfo"]["hot_score_data"]["text"]);
            s.episodes = public_episodes(&s, bytes);
            page.related = related_cards(id, bytes);
            page.items = vec![s];
        }
        Query::Actor(id, 1) => {
            let view = &views["character_(id)/page"];
            if text(&view["person_id"]) != *id {
                return Err(Error::Shape);
            }
            let info = &view["userInfo"];
            page.actor = Some(Person {
                id: id.clone(),
                name: text(&info["user_name"]),
                avatar: text(&info["user_avatar"]),
                role: text(&info["description"]),
            });
            page.items = array(&view["videoList"]).iter().filter_map(show).collect();
        }
        Query::Actor(..) | Query::Stars(..) => return Err(Error::Unsupported),
        Query::Search(..) => unreachable!(),
    }
    page.more = count(&paged["pageNum"])
        .zip(count(&paged["totalPages"]))
        .is_some_and(|(a, b)| a < b);
    let mut seen = HashSet::new();
    page.items.retain(|s| seen.insert(s.id.clone()));
    if page.items.is_empty() && page.actor.is_none() && page.banners.is_empty() {
        return Err(Error::Shape);
    }
    Ok(page)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn id_and_access_are_separate() {
        let t = r#"window._ROUTER_DATA = {"loaderData":{"detail_page":{"seriesDetail":{"series_id":7727892487249386233,"series_name":"长安","episode_cnt":79,"accessible_episode_cnt":3,"celebrities":[{"celebrity_id":"87654321","nickname":"甲"}]}}}};ignored"#;
        let q = Query::Detail("7727892487249386233".into());
        let s = parse(&q, t.as_bytes()).unwrap().items.remove(0);
        assert_eq!(s.total, 79);
        assert_eq!(s.accessible, Some(3));
        assert_eq!(s.people.len(), 1);
        assert!(s.episodes.is_empty());
    }
    #[test]
    fn no_fallback_to_wrong_title() {
        let x = r#"_ROUTER_DATA={"loaderData":{"detail_page":{"seriesDetail":{"series_id":"234567","series_name":"wrong"}}}}"#;
        assert!(parse(&Query::Detail("123456".into()), x.as_bytes()).is_err());
        assert!(parse(&Query::Home, b"<div>offline</div>").is_err());
        assert!(
            Query::Category(Category::Real, "../".into(), 1)
                .url()
                .is_err()
        );
        assert!(!trusted(
            &Url::parse("https://byteimg.com.example.org").unwrap()
        ));
        assert!(official("0&&").is_none());
    }
    #[test]
    fn empty_is_not_error() {
        let q = Query::Search("陈".into(), 1);
        assert!(parse(&q, br#"{"searchList":[]}"#).unwrap().items.is_empty());
        assert!(parse(&q, br#"{}"#).is_err());
    }
    #[test]
    fn direct_public_pages_only() {
        let id = "7481108346636864536";
        for q in [
            id.into(),
            format!("{SITE}/detail?series_id={id}&ignored=value"),
            format!("{SITE}/player/{id}?from=a"),
        ] {
            assert_eq!(series_input(&q).as_deref(), Some(id));
        }
        for q in [
            format!("https://other.test/player/{id}"),
            format!("{SITE}/player/{id}/more"),
            format!("{SITE}/detail?series_id=bad"),
            "2026".into(),
        ] {
            assert!(series_input(&q).is_none());
        }
    }
    #[test]
    fn pages_and_actor_identity() {
        let q = Query::Category(Category::Real, "".into(), 2);
        assert!(q.url().unwrap().as_str().ends_with("?page=2"));
        let t = r#"_ROUTER_DATA={"loaderData":{"category_$":{"pagination":{"pageNum":2,"totalPages":3},"recommendList":[{"series_id":"999999999999999999999","series_name":"山河"},{"series_id":"999999999999999999999","series_name":"山河"}]}}}"#;
        let page = parse(&q, t.as_bytes()).unwrap();
        assert!(page.more);
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, "999999999999999999999");
        let t = r#"_ROUTER_DATA={"loaderData":{"character_(id)/page":{"person_id":"123456","userInfo":{"user_name":"张三"},"videoList":[]}}}"#;
        assert_eq!(
            parse(&Query::Actor("123456".into(), 1), t.as_bytes())
                .unwrap()
                .actor
                .unwrap()
                .name,
            "张三"
        );
        assert!(parse(&Query::Actor("987654".into(), 1), t.as_bytes()).is_err());
    }
    #[test]
    fn episode_links_come_from_public_anchors() {
        let page = r#"<a href="/player/123456">正片</a>
         <a href="/player/123456/vA-3_b" title="剧 第2集">第二集</a>
         <a href="/player/123456" title="剧 第1集">第一集</a>
         <a href="/player/123456/vC" title="剧 第4集">不可选</a>
         <a href="/player/654321/vD" title="剧 第3集">其他剧</a>
         <a href="/player/123456/v0?a=b" title="剧 第3集">附加参数</a>"#;
        let series = Show {
            id: "123456".into(),
            accessible: Some(3),
            total: 79,
            ..Default::default()
        };
        let entries = public_episodes(&series, page.as_bytes());
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].title, "第 1 集");
        assert!(public_player("123456", "/player/123456/../").is_none());
        assert!(public_player("123456", "/player/123456/vA-3_b").is_some());
    }
    #[test]
    fn recommendation_is_not_a_season() {
        let links = r#"<a class="card" href="/detail?series_id=123457"><img src="https://a.byteimg.com/x.jpg" alt="家里家外2"/><p>共111集</p></a>"#;
        let mut p = Page {
            related: related_cards("123456", links.as_bytes()),
            ..Default::default()
        };
        assert_eq!(p.related[0].total, 111);
        p.items.push(Show {
            id: "123456".into(),
            title: "家里家外".into(),
            ..Default::default()
        });
        assert!(candidate(&p).is_none());
        p.items[0].group = Some("987654".into());
        let related = candidate(&p).unwrap();
        assert!(related.group.is_none());
        assert_eq!(related.id, "123457");
    }
}
