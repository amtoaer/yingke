//! Route catalogue and playback requests between the Hongguo website and app.
use super::{AppSource, Chart, Error, Page, Provider, Query, Result, Stream};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use yingke_core::{Comment, Episode, Media};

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
    /// Only request artwork from a recognized origin.
    fn artwork(&self, _src: &str) -> impl Future<Output = Result<Vec<u8>>> + Send {
        std::future::ready(Err(Error::Unsupported))
    }
    fn page(&self, query: &Query) -> impl Future<Output = Result<Page>> + Send;
    fn next_page(&self, query: &Query, _source: Feed) -> impl Future<Output = Result<Page>> + Send {
        self.page(query)
    }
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
            Query::Stars(1) => {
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

#[derive(Clone)]
pub struct Service<App = AppSource, Web = Provider> {
    web: Web,
    app: App,
}
impl Service {
    pub fn new(app_data: PathBuf) -> Result<Self> {
        Ok(Self {
            web: Provider::new()?,
            app: AppSource::new(app_data)?,
        })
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
        match self.app.artwork(src).await {
            Err(Error::Unsupported) => self.web.artwork(src).await,
            result => result,
        }
    }
    async fn page(&self, q: &Query) -> Result<Page> {
        let app = &self.app;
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
                if let Ok(page) = &website {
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
                            show.total = show.total.max(web.total);
                            if web.episodes.len() > show.episodes.len() {
                                show.episodes = web.episodes;
                                show.accessible = web.accessible;
                                data.source = site.source;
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
    async fn next_page(&self, q: &Query, source: Feed) -> Result<Page> {
        match (q, source) {
            (Query::Search(..), Feed::Catalogue) => self.app.page(q).await,
            (Query::Search(..), Feed::Website) => self.web.page(q).await,
            _ => self.page(q).await,
        }
    }
    async fn stream(&self, series: &str, ep: &Episode, quality: u32) -> Result<Stream> {
        match ep.source {
            Media::Catalogue { .. } => self.app.stream(series, ep, quality).await,
            Media::Official(_) => self.web.stream(series, ep, quality).await,
            _ => Err(Error::Unsupported),
        }
    }
    async fn comments(&self, series: &str, episode: &str) -> Result<CommentPage> {
        self.app.comments(series, episode).await
    }
}
#[cfg(test)]
mod routing {
    use super::*;
    use yingke_core::Show;

    #[test]
    fn quota_and_denials_never_trigger_fallback() {
        for code in [401, 403, 404, 410, 429] {
            assert!(!permit_fallback(&Error::Status(code)));
        }
        assert!(!permit_fallback(&Error::Protected));
        assert!(permit_fallback(&Error::Status(503)));
        assert!(permit_fallback(&Error::Status(444)));
    }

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
        Service { web, app }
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
        let service = source(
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

        service.app = LocalSource(|_| Err(Error::Timeout));
        let page = service.page(&q).await.unwrap();
        assert_eq!(page.source, Feed::Website);
        assert_eq!(page.items[0].episodes.len(), 3);
        assert!(page.note.is_empty());
        assert!(!page.items[0].episodes_complete());

        service.app = LocalSource(|_| Ok(detail(2, 2, Feed::Catalogue)));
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
        assert_eq!(service.page(&q).await.unwrap().source, Feed::Website);
        service.web = LocalSource(|_| {
            let mut page = detail(3, 3, Feed::Website);
            page.items[0].episodes[2].id = "public:9000001:4".into();
            Ok(page)
        });
        service.app = LocalSource(|_| Ok(detail(4, 4, Feed::Catalogue)));
        assert_eq!(
            service.page(&q).await.unwrap().items[0].episode_number(4),
            Some(3)
        );
        service.app = LocalSource(unused);
        service.web = LocalSource(|_| Err(Error::Authorization));
        assert!(matches!(service.page(&q).await, Err(Error::Authorization)));
        service.web = LocalSource(|_| Err(Error::Busy));
        assert!(matches!(service.page(&q).await, Err(Error::Busy)));
    }
    #[tokio::test]
    async fn mismatched_series_are_rejected() {
        let q = Query::Detail("9000001".into());
        let mut service = source(
            LocalSource(|_| Ok(detail(3, 1, Feed::Website))),
            LocalSource(|_| {
                let mut other = detail(3, 3, Feed::Catalogue);
                other.items[0].id = "9000002".into();
                Ok(other)
            }),
        );
        assert!(matches!(service.page(&q).await, Err(Error::Shape)));
        service.web = LocalSource(|_| {
            let mut other = detail(3, 3, Feed::Website);
            other.items[0].id = "9000002".into();
            Ok(other)
        });
        service.app = LocalSource(unused);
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
    async fn search_continues_on_the_original_source_without_lookahead() {
        let mut service = source(
            LocalSource(|q| match q {
                Query::Search(_, 1) => Err(Error::Status(444)),
                _ => unused(q),
            }),
            LocalSource(|q| match q {
                Query::Search(_, 1) => Ok(Page {
                    more: true,
                    ..detail(1, 1, Feed::Catalogue)
                }),
                _ => unused(q),
            }),
        );
        let first = service
            .page(&Query::Search("晚霞".into(), 1))
            .await
            .unwrap();
        assert!(first.more);
        let next = Query::Search("晚霞".into(), 2);
        service.app = LocalSource(catalogue);
        assert_eq!(
            service.next_page(&next, first.source).await.unwrap().source,
            Feed::Catalogue
        );
        service.web = LocalSource(|_| Err(Error::Timeout));
        service.app = LocalSource(unused);
        assert!(matches!(
            service.next_page(&next, Feed::Website).await,
            Err(Error::Timeout)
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
    async fn app_respects_explicit_errors() {
        let s = source(
            LocalSource(|_| Ok(detail(3, 1, Feed::Website))),
            LocalSource(|_| Err(Error::Authorization)),
        );
        assert!(matches!(
            s.page(&Query::Detail("9000001".into())).await,
            Err(Error::Authorization)
        ));
        let s = source(
            LocalSource(|_| Ok(detail(3, 1, Feed::Website))),
            LocalSource(|_| Err(Error::Timeout)),
        );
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
