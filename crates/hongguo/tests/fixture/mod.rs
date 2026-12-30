//! Loopback-only counterpart of tests/contract.py for isolated GUI tests.
use crate::{CommentPage, DramaSource, Error, Page, Provider, Query, Result, Stream, net};
use std::path::PathBuf;
use yingke_core::Episode;

#[derive(Clone)]
pub struct Fixture {
    port: u16,
    provider: Provider,
}

impl Fixture {
    pub fn new(_: PathBuf) -> Result<Self> {
        let port = std::env::var("YINGKE_FIXTURE_PORT")
            .ok()
            .and_then(|value| value.parse().ok())
            .ok_or(Error::Url)?;
        Ok(Self {
            port,
            provider: Provider::new()?,
        })
    }

    async fn get<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T> {
        let response = self
            .provider
            .media
            .get(format!("https://127.0.0.1:{}/{path}", self.port))
            .send()
            .await
            .map_err(net)?;
        match response.status().as_u16() {
            200 => response.json().await.map_err(|_| Error::Shape),
            403 => Err(Error::Authorization),
            404 => Err(Error::Unavailable),
            410 => Err(Error::Expired),
            423 => Err(Error::Protected),
            429 => Err(Error::Busy),
            n => Err(Error::Status(n)),
        }
    }
}

impl DramaSource for Fixture {
    async fn page(&self, query: &Query) -> Result<Page> {
        let key = serde_json::to_string(query).map_err(|_| Error::Shape)?;
        let query = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("q", &key)
            .finish();
        self.get(&format!("page?{query}")).await
    }
    async fn comments(&self, _: &str, episode: &str) -> Result<CommentPage> {
        Ok(CommentPage {
            items: self.get(&format!("comments/{episode}")).await?,
            truncated: false,
            partial: false,
        })
    }
    async fn stream(&self, _: &str, ep: &Episode, quality: u32) -> Result<Stream> {
        let path = format!("play/{}?quality={quality}", ep.id);
        let (request, refreshed) = match self.get::<u32>(&path).await {
            Err(Error::Expired) => (self.get(&path).await?, true),
            result => (result?, false),
        };
        let url = format!(
            "https://127.0.0.1:{}/clip.mp4?fixture-ref={}-{request}",
            self.port,
            ep.number(0)
        );
        self.provider.check_mp4(&url).await?;
        Ok(Stream {
            url,
            width: 1280,
            height: 720,
            seconds: 24.,
            quality: 720,
            bytevc2_downgrade_from: (quality == 1080).then_some(1080),
            refreshed,
            expires_at: None,
            key: None,
            codec: Default::default(),
            user_agent: String::new(),
            plan: None,
            proxy: None,
        })
    }
}
