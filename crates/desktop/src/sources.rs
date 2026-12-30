//! Desktop composition root for the optional authorized catalogue.
//! See docs/INTEGRATION.md for the JSON and in-process paths.
use std::path::PathBuf;
use yingke_core::Episode;
use yingke_hongguo::{
    Api, AppSource, CommentPage, DramaSource, Error, Page, Query, Service as HongguoService, Stream,
};

#[derive(Clone)]
pub(crate) enum Service {
    Api(HongguoService<Api>),
    App(HongguoService<AppSource>),
}

impl Service {
    pub(crate) fn isolated(&self) -> bool {
        match self {
            Self::Api(service) => service.isolated(),
            Self::App(service) => service.isolated(),
        }
    }
}

impl DramaSource for Service {
    async fn artwork(&self, src: &str) -> Result<Vec<u8>, Error> {
        match self {
            Self::Api(service) => service.artwork(src).await,
            Self::App(service) => service.artwork(src).await,
        }
    }
    async fn page(&self, query: &Query) -> Result<Page, Error> {
        match self {
            Self::Api(service) => service.page(query).await,
            Self::App(service) => service.page(query).await,
        }
    }
    async fn stream(&self, series: &str, episode: &Episode, quality: u32) -> Result<Stream, Error> {
        match self {
            Self::Api(service) => service.stream(series, episode, quality).await,
            Self::App(service) => service.stream(series, episode, quality).await,
        }
    }
    async fn comments(&self, series: &str, episode: &str) -> Result<CommentPage, Error> {
        match self {
            Self::Api(service) => service.comments(series, episode).await,
            Self::App(service) => service.comments(series, episode).await,
        }
    }
}

pub(crate) fn connect(
    root: Option<&str>,
    isolated: bool,
    app: bool,
    app_data: PathBuf,
) -> Result<Service, Error> {
    if app {
        let source = AppSource::new(app_data)?;
        return HongguoService::with_source(Some(source), isolated).map(Service::App);
    }
    let api = root.map(Api::new).transpose()?;
    HongguoService::with_source(api, isolated).map(Service::Api)
}
