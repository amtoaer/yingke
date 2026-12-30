//! Application-level data, independent of Rune and of the media worker.
//! A source supplies readable catalogues, timestamped comments and granted streams.
//! The optional connector only consumes the read-only business JSON contract.
use super::{Chart, Error, Page, Provider, Query, Result, Stream, net, valid_id, valid_slug};
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use yingke_core::{Comment, Episode, Media};

mod decode;

#[derive(Clone, Copy, Debug, Default, Hash, Eq, PartialEq, Serialize, Deserialize)]
pub enum People {
    #[default]
    All,
    Men,
    Women,
}
impl People {
    pub const ALL: [Self; 3] = [Self::All, Self::Men, Self::Women];
    pub fn name(self) -> &'static str {
        match self {
            Self::All => "全部",
            Self::Men => "男演员",
            Self::Women => "女演员",
        }
    }
    fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Men => "male",
            Self::Women => "female",
        }
    }
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum Feed {
    #[default]
    Website,
    Catalogue,
    Cached,
}
pub struct CommentPage {
    pub items: Vec<Comment>,
    pub truncated: bool,
    pub partial: bool,
}
/// The public boundary of the player. Results contain no account material.
/// Resolving an episode must leave durable identity and viewing history untouched.
pub trait DramaSource: Send + Sync {
    /// Optional artwork. A configured source may decline an unrecognized origin.
    fn artwork(&self, _src: &str) -> impl Future<Output = Result<Vec<u8>>> + Send {
        std::future::ready(Err(Error::Unsupported))
    }
    fn page(&self, query: &Query) -> impl Future<Output = Result<Page>> + Send;
    fn stream(
        &self,
        series: &str,
        ep: &Episode,
        quality: u32,
    ) -> impl Future<Output = Result<Stream>> + Send;
    fn comments(
        &self,
        series: &str,
        episode: &str,
    ) -> impl Future<Output = Result<CommentPage>> + Send;
}

impl DramaSource for Provider {
    async fn artwork(&self, src: &str) -> Result<Vec<u8>> {
        self.image(src).await
    }
    async fn page(&self, q: &Query) -> Result<Page> {
        match q {
            Query::Stars(People::All, 1) => {
                let rank = self.fetch(&Query::Rank(Chart::Real, 1)).await?;
                let mut view = Page {
                    note: "官网按真人剧热度展示主演，未提供演员名次".into(),
                    ..Page::default()
                };
                for entry in rank.items.into_iter().take(5) {
                    match self.fetch(&Query::Detail(entry.id)).await {
                        Ok(r) => view.items.extend(r.items),
                        Err(e @ Error::Status(401 | 403 | 429)) => return Err(e),
                        Err(_) => {}
                    }
                }
                if view.items.is_empty() {
                    return Err(Error::Shape);
                }
                Ok(view)
            }
            Query::Stars(..) | Query::Actor(_, 2..) => Err(Error::Unsupported),
            _ => self.fetch(q).await,
        }
    }
    async fn stream(&self, series: &str, ep: &Episode, _quality: u32) -> Result<Stream> {
        let Media::Official(path) = &ep.source else {
            return Err(Error::Unsupported);
        };
        let number = ep.number(0);
        if ep.id != format!("public:{series}:{number}") {
            return Err(Error::Shape);
        }
        self.watch(series, number, path).await
    }
    async fn comments(&self, _: &str, _: &str) -> Result<CommentPage> {
        Err(Error::Unsupported)
    }
}

/// Only a caller-specified, authorized catalogue is queried. No implicit service
/// discovery, browser state, device registration or transfer of credentials.
#[derive(Clone)]
pub struct Api {
    base: Url,
    client: Client,
    media: Provider,
}
fn loopback(u: &Url) -> bool {
    matches!(u.host(),Some(url::Host::Ipv4(ip)) if ip.is_loopback())
        || matches!(u.host(),Some(url::Host::Ipv6(ip)) if ip.is_loopback())
        || u.host_str() == Some("localhost")
}
fn allowed_base(u: &Url) -> bool {
    (u.scheme() == "https" || (u.scheme() == "http" && loopback(u)))
        && u.host().is_some()
        && u.username().is_empty()
        && u.password().is_none()
        && u.query().is_none()
        && u.fragment().is_none()
}
fn http(code: u16) -> Error {
    match code {
        401 | 403 => Error::Authorization,
        429 => Error::Busy,
        404 => Error::Unavailable,
        410 => Error::Expired,
        _ => Error::Status(code),
    }
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
impl Api {
    /// Base is the service root, not a path to a media proxy.
    pub fn new(input: &str) -> Result<Self> {
        let base = Url::parse(&format!("{}/", input.trim().trim_end_matches('/')))
            .map_err(|_| Error::Url)?;
        if !allowed_base(&base) {
            return Err(Error::Url);
        }
        let mut builder = Client::builder()
            .user_agent("Yingke/0.2 (Linux; catalogue)")
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(12))
            .redirect(reqwest::redirect::Policy::none());
        if loopback(&base) {
            builder = builder.no_proxy()
        }
        Ok(Self {
            base,
            client: builder.build().map_err(net)?,
            media: Provider::new()?,
        })
    }
    async fn json(&self, route: &str, kv: &[(&str, &str)]) -> Result<Value> {
        let mut url = self
            .base
            .join(&format!("api/{route}"))
            .map_err(|_| Error::Url)?;
        if !kv.is_empty() {
            url.query_pairs_mut().extend_pairs(kv.iter().copied());
        }
        let res = self
            .client
            .get(url)
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(net)?;
        if !res.status().is_success() {
            return Err(http(res.status().as_u16()));
        }
        let bytes = Provider::body(res, 4_000_000).await?;
        let v: Value = serde_json::from_slice(&bytes).map_err(|_| Error::Shape)?;
        if !v.is_object() {
            return Err(Error::Shape);
        }
        if v["success"] == false && !(route.starts_with("danmaku/") && v["partial"] == true) {
            return Err(match v["code"].as_str() {
                Some("UNAUTHORIZED" | "AUTH_REQUIRED" | "FORBIDDEN") => Error::Authorization,
                Some("RATE_LIMITED") => Error::Busy,
                Some("EXPIRED") => Error::Expired,
                Some("NOT_FOUND" | "UNAVAILABLE") => Error::Unavailable,
                Some("DRM_PROTECTED" | "PROTECTED") => Error::Protected,
                _ => Error::Network,
            });
        }
        Ok(v)
    }
    async fn list(&self, category: &str, genre: &str, p: u32) -> Result<Page> {
        if !(1..=50).contains(&p) || !valid_slug(genre) {
            return Err(Error::Url);
        }
        let v = self
            .json(
                "catalog",
                &[
                    ("category", category),
                    ("genre", genre),
                    ("page", &p.to_string()),
                ],
            )
            .await?;
        decode::list(&v, p)
    }
    async fn person(&self, id: &str, p: u32) -> Result<Page> {
        if !valid_id(id) || !(1..=100).contains(&p) {
            return Err(Error::Url);
        }
        let offset = (p - 1) * 20;
        let who = self.json(&format!("actors/{id}"), &[]).await?;
        let works = self
            .json(
                &format!("actors/{id}/works"),
                &[("count", "20"), ("offset", &offset.to_string())],
            )
            .await?;
        decode::person_page(id, &who, &works, offset)
    }
}
impl DramaSource for Api {
    async fn artwork(&self, src: &str) -> Result<Vec<u8>> {
        let u = Url::parse(src).map_err(|_| Error::Url)?;
        if !u.username().is_empty() || u.password().is_some() || u.fragment().is_some() {
            return Err(Error::Url);
        }
        if u.origin() != self.base.origin() {
            return Err(Error::Unsupported);
        }
        let res = self.client.get(u).send().await.map_err(net)?;
        let bytes = Provider::body(res, 8_000_000).await?;
        super::image_bytes(bytes)
    }
    async fn page(&self, q: &Query) -> Result<Page> {
        match q {
            Query::Home => {
                let mut p = self.list("hot-drama", "", 1).await?;
                p.banners = p.items.iter().take(4).cloned().collect();
                p.more = false;
                Ok(p)
            }
            Query::Rank(chart @ (Chart::Hot | Chart::Real | Chart::Comic | Chart::Ai), p) => {
                self.list(chart.slug(), "", *p).await
            }
            Query::Rank(..) => Err(Error::Unsupported),
            Query::Category(cat, genre, p) => self.list(cat.slug(), genre, *p).await,
            Query::Search(term, p)
                if (1..=50).contains(p) && (1..=80).contains(&term.trim().chars().count()) =>
            {
                let v = self
                    .json(
                        "search",
                        &[("keyword", term.trim()), ("page", &p.to_string())],
                    )
                    .await?;
                decode::list(&v, *p)
            }
            Query::Detail(id) if valid_id(id) => {
                let v = self.json(&format!("series/{id}"), &[]).await?;
                decode::detail(&v, id)
            }
            Query::Stars(g, p) if (1..=50).contains(p) => {
                let v = self
                    .json(
                        "actors/ranking",
                        &[
                            ("gender", g.as_str()),
                            ("page", &p.to_string()),
                            ("limit", "20"),
                        ],
                    )
                    .await?;
                decode::stars(&v, *p, *g)
            }
            Query::Actor(id, p) => self.person(id, *p).await,
            _ => Err(Error::Url),
        }
    }
    async fn comments(&self, series: &str, episode: &str) -> Result<CommentPage> {
        ids(series, episode)?;
        let v = self
            .json(&format!("danmaku/{series}/{episode}"), &[])
            .await?;
        decode::comments(series, episode, &v)
    }
    async fn stream(&self, series: &str, ep: &Episode, quality: u32) -> Result<Stream> {
        ids(series, &ep.id)?;
        if !matches!(ep.source, Media::Catalogue { .. }) {
            return Err(Error::Unsupported);
        }
        let choice = if quality == 0 {
            "auto".to_string()
        } else {
            format!("{quality}p")
        };
        for retry in [false, true] {
            let v = match self
                .json(&format!("play/{}", ep.id), &[("quality", &choice)])
                .await
            {
                Err(Error::Expired) if !retry => continue,
                result => result?,
            };
            let mut stream = decode::stream(&self.base, series, &ep.id, &v, quality)?;
            let result = if stream
                .expires_at
                .is_some_and(|expires| expires <= now() + 3)
            {
                Err(Error::Expired)
            } else {
                self.media
                    .check_mp4(&stream.url)
                    .await
                    .map_err(|e| match e {
                        Error::Status(n) => http(n),
                        Error::Official => Error::Protected,
                        other => other,
                    })
            };
            if matches!(result, Err(Error::Expired)) && !retry {
                continue;
            }
            result?;
            stream.refreshed = retry;
            return Ok(stream);
        }
        Err(Error::Expired)
    }
}
fn ids(series: &str, episode: &str) -> Result<()> {
    if valid_id(series) && valid_id(episode) {
        Ok(())
    } else {
        Err(Error::Url)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Routing {
    WebsiteFirst,
    CatalogueFirst,
    Isolated,
}

#[derive(Clone)]
pub struct Service<App = Api, Web = Provider> {
    web: Web,
    app: Option<App>,
    routing: Routing,
}
impl Service {
    pub fn new(endpoint: Option<&str>, isolated: bool) -> Result<Self> {
        Self::with_source(endpoint.map(Api::new).transpose()?, isolated)
    }
}
impl<App: DramaSource> Service<App> {
    /// Prefer the website when it lists every episode of the requested series.
    pub fn website_first(app: App) -> Result<Self> {
        Ok(Self {
            web: Provider::new()?,
            app: Some(app),
            routing: Routing::WebsiteFirst,
        })
    }

    /// Inject an authorized in-process Rust implementation without changing the UI,
    /// SQLite or the player. A missing source never silently disables isolation.
    pub fn with_source(app: Option<App>, isolated: bool) -> Result<Self> {
        if isolated && app.is_none() {
            return Err(Error::Url);
        }
        Ok(Self {
            web: Provider::new()?,
            app,
            routing: if isolated {
                Routing::Isolated
            } else {
                Routing::CatalogueFirst
            },
        })
    }
}
impl<App, Web> Service<App, Web> {
    pub fn isolated(&self) -> bool {
        self.routing == Routing::Isolated
    }
}
fn permit_fallback(e: &Error) -> bool {
    // Never turn an explicit refusal, access challenge or quota into a retry.
    matches!(
        e,
        Error::Unsupported
            | Error::Network
            | Error::Timeout
            | Error::Shape
            | Error::Status(444 | 500..=599)
    )
}
impl<App: DramaSource, Web: DramaSource> DramaSource for Service<App, Web> {
    async fn artwork(&self, src: &str) -> Result<Vec<u8>> {
        if let Some(api) = &self.app {
            match api.artwork(src).await {
                Err(Error::Unsupported) if !self.isolated() => (),
                result => return result,
            }
        }
        if self.isolated() {
            return Err(Error::Unsupported);
        }
        self.web.artwork(src).await
    }
    async fn page(&self, q: &Query) -> Result<Page> {
        let Some(app) = &self.app else {
            return self.web.page(q).await;
        };
        if self.isolated() {
            return app.page(q).await;
        }
        match q {
            Query::Search(..) => {
                // A successful empty result is final. Match the source order of the app.
                match self.web.page(q).await {
                    Err(e) if permit_fallback(&e) => app.page(q).await,
                    result => result,
                }
            }
            Query::Detail(id) => {
                // Only combine records for the same series. Website episode links
                // are never attached to mobile IDs by ordinal or by name.
                let website = self.web.page(q).await;
                if let Err(e) = &website
                    && !permit_fallback(e)
                {
                    return website;
                }
                if self.routing == Routing::WebsiteFirst
                    && let Ok(page) = &website
                {
                    let [show] = page.items.as_slice() else {
                        return Err(Error::Shape);
                    };
                    if &show.id != id {
                        return Err(Error::Shape);
                    }
                    if show.episodes_complete() {
                        return website;
                    }
                }
                match app.page(q).await {
                    Ok(mut data) => {
                        let [show] = data.items.as_mut_slice() else {
                            return Err(Error::Shape);
                        };
                        if &show.id != id {
                            return Err(Error::Shape);
                        }
                        if let Ok(site) = website
                            && let Some(web) = site.items.into_iter().find(|x| &x.id == id)
                        {
                            if self.routing == Routing::WebsiteFirst {
                                show.total = show.total.max(web.total);
                                if web.episodes.len() > show.episodes.len() {
                                    show.episodes = web.episodes;
                                    show.accessible = web.accessible;
                                    data.source = site.source;
                                }
                            }
                            if !site.related.is_empty() {
                                data.related = site.related;
                            }
                            if show.group.is_none() {
                                show.group = web.group
                            }
                            if show.people.is_empty() {
                                show.people = web.people
                            }
                            if show.intro.is_empty() {
                                show.intro = web.intro
                            }
                            if show.cover.is_empty() {
                                show.cover = web.cover
                            }
                            if show.tags.is_empty() {
                                show.tags = web.tags
                            }
                            if show.metric.is_empty() {
                                show.metric = web.metric
                            }
                        }
                        Ok(data)
                    }
                    Err(e) if permit_fallback(&e) => website.or(Err(e)),
                    Err(e) => Err(e),
                }
            }
            Query::Home | Query::Rank(Chart::New | Chart::Prestige | Chart::Search, _) => {
                self.web.page(q).await
            }
            _ => match app.page(q).await {
                Err(e) if permit_fallback(&e) && matches!(q, Query::Rank(Chart::Hot, _)) => {
                    let Query::Rank(_, n) = q else { unreachable!() };
                    let mut p = app.page(&Query::Search("热播".into(), *n)).await?;
                    p.note = "总榜暂不可用，显示“热播”的搜索结果".into();
                    Ok(p)
                }
                other => other,
            },
        }
    }
    async fn stream(&self, series: &str, ep: &Episode, quality: u32) -> Result<Stream> {
        match ep.source {
            Media::Catalogue { .. } => {
                self.app
                    .as_ref()
                    .ok_or(Error::Authorization)?
                    .stream(series, ep, quality)
                    .await
            }
            Media::Official(_) if !self.isolated() => self.web.stream(series, ep, quality).await,
            _ => Err(Error::Unsupported),
        }
    }
    async fn comments(&self, series: &str, episode: &str) -> Result<CommentPage> {
        self.app
            .as_ref()
            .ok_or(Error::Unsupported)?
            .comments(series, episode)
            .await
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transport_rejects_credentials_and_ambiguous_base_urls() {
        for u in [
            "https://catalogue.example/library/",
            "http://localhost:8800/",
            "http://127.0.0.1:8800/",
            "http://[::1]/",
        ] {
            assert!(allowed_base(&Url::parse(u).unwrap()));
        }
        for u in [
            "http://catalogue.example/",
            "http://localhost.invalid/",
            "https://x.invalid/?a=1",
            "https://user@test.invalid",
            "https://x.invalid/#abc",
            "file:///tmp",
        ] {
            assert!(!allowed_base(&Url::parse(u).unwrap()));
        }
        assert!(matches!(Service::new(None, true), Err(Error::Url)));
    }
    #[test]
    fn quota_and_denials_never_trigger_fallback() {
        for code in [401, 403, 404, 410, 429] {
            assert!(!permit_fallback(&http(code)));
        }
        assert!(!permit_fallback(&Error::Protected));
        assert!(permit_fallback(&http(503)));
        assert!(permit_fallback(&http(444)));
    }
}
#[cfg(test)]
mod routing {
    use super::*;
    use yingke_core::Show;

    // A small in-process business provider also serves as a compiling example
    // of the trait boundary. No HTTP server, device state or player is needed.
    struct LocalSource(fn(&Query) -> Result<Page>);
    impl DramaSource for LocalSource {
        async fn page(&self, q: &Query) -> Result<Page> {
            (self.0)(q)
        }
        async fn stream(&self, _: &str, _: &Episode, _: u32) -> Result<Stream> {
            Err(Error::Unavailable)
        }
        async fn comments(&self, _: &str, _: &str) -> Result<CommentPage> {
            Err(Error::Unsupported)
        }
    }
    fn source(web: LocalSource, app: LocalSource) -> Service<LocalSource, LocalSource> {
        Service {
            web,
            app: Some(app),
            routing: Routing::CatalogueFirst,
        }
    }
    fn unused(_: &Query) -> Result<Page> {
        panic!("unexpected fallback")
    }
    fn empty(_: &Query) -> Result<Page> {
        Ok(Page::default())
    }
    fn catalogue(_: &Query) -> Result<Page> {
        Ok(Page {
            source: Feed::Catalogue,
            ..Page::default()
        })
    }
    fn detail(total: u32, listed: u32, feed: Feed) -> Page {
        let episodes = (1..=listed)
            .map(|number| {
                let (id, source) = if feed == Feed::Website {
                    (
                        format!("public:9000001:{number}"),
                        Media::Official(String::new()),
                    )
                } else {
                    (format!("9100{number:03}"), Media::Catalogue { number })
                };
                Episode {
                    id,
                    title: String::new(),
                    source,
                }
            })
            .collect();
        Page {
            source: feed,
            items: vec![Show {
                id: "9000001".into(),
                total,
                episodes,
                ..Default::default()
            }],
            ..Page::default()
        }
    }
    #[tokio::test]
    async fn builtin_home_and_hot_rank_keep_their_own_sources() {
        let mut service = source(
            LocalSource(|q| match q {
                Query::Home => empty(q),
                _ => unused(q),
            }),
            LocalSource(|q| match q {
                Query::Rank(Chart::Hot, 2) => Err(Error::Timeout),
                Query::Search(term, 2) if term == "热播" => catalogue(q),
                _ => unused(q),
            }),
        );
        service.routing = Routing::WebsiteFirst;
        assert_eq!(
            service.page(&Query::Home).await.unwrap().source,
            Feed::Website
        );
        let hot = service.page(&Query::Rank(Chart::Hot, 2)).await.unwrap();
        assert_eq!(hot.source, Feed::Catalogue);
        assert!(hot.note.contains("热播"));
    }
    #[tokio::test]
    async fn website_preview_does_not_truncate_the_episode_picker() {
        let mut service = source(
            LocalSource(|_| {
                let mut preview = detail(79, 3, Feed::Website);
                preview.items[0].tags.push("家庭".into());
                Ok(preview)
            }),
            LocalSource(|_| Ok(detail(79, 79, Feed::Catalogue))),
        );
        service.routing = Routing::WebsiteFirst;
        let q = Query::Detail("9000001".into());
        let page = service.page(&q).await.unwrap();
        let show = &page.items[0];
        assert_eq!(page.source, Feed::Catalogue);
        assert_eq!(show.tags, ["家庭"]);
        assert_eq!(show.episodes.len(), 79);
        assert_eq!(show.episode_number(4), Some(3));
        assert_eq!(show.episode_number(79), Some(78));
        assert!(
            show.episodes
                .iter()
                .all(|ep| matches!(ep.source, Media::Catalogue { .. }))
        );

        service.app = Some(LocalSource(|_| Err(Error::Timeout)));
        let page = service.page(&q).await.unwrap();
        assert_eq!(page.source, Feed::Website);
        assert_eq!(page.items[0].episodes.len(), 3);
        assert!(page.note.is_empty());
        assert!(!page.items[0].episodes_complete());

        service.app = Some(LocalSource(|_| Ok(detail(2, 2, Feed::Catalogue))));
        let page = service.page(&q).await.unwrap();
        assert_eq!(page.items[0].total, 79);
        assert_eq!(page.items[0].episodes.len(), 3);
        assert_eq!(page.source, Feed::Website);
        assert!(!page.items[0].episodes_complete());
    }
    #[tokio::test]
    async fn website_first_stops_on_complete_lists_and_denials() {
        let q = Query::Detail("9000001".into());
        let mut service = source(
            LocalSource(|_| Ok(detail(3, 3, Feed::Website))),
            LocalSource(unused),
        );
        service.routing = Routing::WebsiteFirst;
        assert_eq!(service.page(&q).await.unwrap().source, Feed::Website);
        service.web = LocalSource(|_| {
            let mut page = detail(3, 3, Feed::Website);
            page.items[0].episodes[2].id = "public:9000001:4".into();
            Ok(page)
        });
        service.app = Some(LocalSource(|_| Ok(detail(4, 4, Feed::Catalogue))));
        assert_eq!(
            service.page(&q).await.unwrap().items[0].episode_number(4),
            Some(3)
        );
        service.app = Some(LocalSource(unused));
        service.web = LocalSource(|_| Err(Error::Authorization));
        assert!(matches!(service.page(&q).await, Err(Error::Authorization)));
        service.web = LocalSource(|_| Err(Error::Busy));
        assert!(matches!(service.page(&q).await, Err(Error::Busy)));
    }
    #[tokio::test]
    async fn external_catalogue_keeps_priority_and_mismatched_series_are_rejected() {
        let q = Query::Detail("9000001".into());
        let mut service = source(
            LocalSource(|_| Ok(detail(3, 3, Feed::Website))),
            LocalSource(|_| Ok(detail(3, 3, Feed::Catalogue))),
        );
        assert_eq!(service.page(&q).await.unwrap().source, Feed::Catalogue);
        service.app = Some(LocalSource(|_| {
            let mut other = detail(3, 3, Feed::Catalogue);
            other.items[0].id = "9000002".into();
            Ok(other)
        }));
        assert!(matches!(service.page(&q).await, Err(Error::Shape)));
    }

    #[tokio::test]
    async fn search_preserves_empty_and_does_not_evade_denials() {
        let q = Query::Search("晚霞".into(), 1);
        for web in [
            LocalSource(empty),
            LocalSource(|_| Err(Error::Authorization)),
            LocalSource(|_| Err(Error::Busy)),
        ] {
            let _ = source(web, LocalSource(unused)).page(&q).await;
        }
        let s = source(
            LocalSource(|_| Err(Error::Status(444))),
            LocalSource(catalogue),
        );
        assert_eq!(s.page(&q).await.unwrap().source, Feed::Catalogue);
    }
    #[tokio::test]
    async fn isolated_never_visits_website() {
        let mut s = source(LocalSource(unused), LocalSource(catalogue));
        s.routing = Routing::Isolated;
        for q in [
            Query::Home,
            Query::Search("晚霞".into(), 1),
            Query::Detail("9000001".into()),
        ] {
            assert_eq!(s.page(&q).await.unwrap().source, Feed::Catalogue);
        }
        let ep = Episode {
            id: "public:9000001:1".into(),
            title: "一".into(),
            source: Media::Official("/player/9000001".into()),
        };
        assert!(matches!(
            s.stream("9000001", &ep, 0).await,
            Err(Error::Unsupported)
        ));
        assert!(matches!(
            s.artwork("https://example.invalid/poster.jpg").await,
            Err(Error::Unsupported)
        ));
    }
    #[tokio::test]
    async fn merge_only_metadata_for_same_series() {
        let web = LocalSource(|_| {
            Ok(Page {
                items: vec![Show {
                    id: "9000001".into(),
                    intro: "简介".into(),
                    episodes: vec![Episode {
                        id: "public:9000001:1".into(),
                        title: "一".into(),
                        source: Media::Official("/player/9000001".into()),
                    }],
                    ..Default::default()
                }],
                ..Default::default()
            })
        });
        let app = LocalSource(|_| {
            Ok(Page {
                source: Feed::Catalogue,
                items: vec![Show {
                    id: "9000001".into(),
                    episodes: vec![Episode {
                        id: "9000004".into(),
                        title: "四".into(),
                        source: Media::Catalogue { number: 4 },
                    }],
                    ..Default::default()
                }],
                ..Default::default()
            })
        });
        let s = source(web, app);
        let merged = s.page(&Query::Detail("9000001".into())).await.unwrap();
        let row = &merged.items[0];
        assert_eq!(row.intro, "简介");
        assert!(row.has_catalogue());
        assert_eq!(row.episodes.len(), 1);
        assert_eq!(row.episode_number(4), Some(0));
        assert_eq!(row.episode_number(1), None);
    }
    #[tokio::test]
    async fn mixed_source_respects_explicit_errors() {
        let s = source(
            LocalSource(empty),
            LocalSource(|_| Err(Error::Authorization)),
        );
        assert!(matches!(
            s.page(&Query::Detail("9000001".into())).await,
            Err(Error::Authorization)
        ));
        let s = source(LocalSource(empty), LocalSource(|_| Err(Error::Timeout)));
        let page = s.page(&Query::Detail("9000001".into())).await.unwrap();
        assert_eq!(page.source, Feed::Website);
        assert!(page.note.is_empty());
        let s = source(
            LocalSource(unused),
            LocalSource(|q| match q {
                Query::Rank(Chart::Hot, 1) => Err(Error::Timeout),
                Query::Search(k, 1) if k == "热播" => catalogue(q),
                _ => Err(Error::Busy),
            }),
        );
        assert!(
            s.page(&Query::Rank(Chart::Hot, 1))
                .await
                .unwrap()
                .note
                .contains("搜索")
        );
        assert!(matches!(
            s.page(&Query::Rank(Chart::Real, 1)).await,
            Err(Error::Busy)
        ));
    }
}
