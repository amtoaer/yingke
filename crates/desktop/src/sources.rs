//! Desktop composition root for the optional authorized catalogue.
//! See docs/INTEGRATION.md for the JSON and in-process paths.
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
};
use yingke_core::Episode;
use yingke_hongguo::{
    Api, AppSource, Chart, CommentPage, DramaSource, Error, Page, Query, Service as HongguoService,
    Stream,
};

#[derive(Clone, Default)]
pub(crate) enum Source {
    #[default]
    Website,
    App {
        only: bool,
    },
    Api {
        root: String,
        only: bool,
    },
}

impl Source {
    pub(crate) fn isolated(&self) -> bool {
        matches!(
            self,
            Self::App { only: true } | Self::Api { only: true, .. }
        )
    }

    pub(crate) fn has_catalogue(&self) -> bool {
        !matches!(self, Self::Website)
    }

    pub(crate) fn charts(&self) -> &'static [Chart] {
        if self.isolated() {
            &[Chart::Hot, Chart::Real, Chart::Comic, Chart::Ai]
        } else {
            &Chart::ALL
        }
    }

    pub(crate) fn paths(&self, data: &Path, cache: &Path) -> (PathBuf, PathBuf) {
        let mode = match self {
            Self::Website => "website",
            Self::App { only: true } => "app",
            Self::App { only: false } => "mixed",
            Self::Api { root, only } => {
                let mut hash = DefaultHasher::new();
                (root.trim_end_matches('/'), *only).hash(&mut hash);
                let id = hash.finish();
                return (
                    data.join(format!("service-{id:016x}"))
                        .join("library.sqlite3"),
                    cache.join(format!("catalogue-{id:016x}")),
                );
            }
        };
        (
            data.join("library.sqlite3"),
            cache.join("catalogue-v3").join(mode),
        )
    }
}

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

pub(crate) fn connect(source: &Source, app_data: PathBuf) -> Result<Service, Error> {
    match source {
        Source::Website => HongguoService::new(None, false).map(Service::Api),
        Source::Api { root, only } => HongguoService::new(Some(root), *only).map(Service::Api),
        Source::App { only } => {
            HongguoService::with_source(Some(AppSource::new(app_data)?), *only).map(Service::App)
        }
    }
}
