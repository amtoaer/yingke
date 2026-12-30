//! An in-process catalogue with a deliberate gap and no playback permission.
//! No GUI, server, account, files or network calls are needed.
//! Run: cargo run --locked -p yingke-hongguo --example in_process
use yingke_core::{Comment, Episode, Media, Show};
use yingke_hongguo::{CommentPage, DramaSource, Error, Feed, Page, Query, Service, Stream};

const SERIES: &str = "9000000000000000001";
const FIRST: &str = "9000000000000000102";
const FOURTH: &str = "9000000000000000105";

#[derive(Clone)]
struct SampleCatalogue;

impl DramaSource for SampleCatalogue {
    async fn page(&self, query: &Query) -> Result<Page, Error> {
        let Query::Detail(id) = query else {
            return Err(Error::Unsupported);
        };
        if id != SERIES {
            return Err(Error::Unavailable);
        }
        let episodes = [(1, FIRST), (4, FOURTH)]
            .map(|(number, vid)| Episode {
                id: vid.into(),
                title: format!("第 {number} 集"),
                source: Media::Catalogue { number },
            })
            .to_vec();
        Ok(Page {
            source: Feed::Catalogue,
            items: vec![Show {
                id: id.clone(),
                title: "暮色列车 · 稀疏目录示例".into(),
                total: 4,
                episodes,
                ..Show::default()
            }],
            ..Page::default()
        })
    }
    async fn stream(&self, series: &str, ep: &Episode, _quality: u32) -> Result<Stream, Error> {
        // This source has a directory and timestamped comments only. An entry
        // in the directory conveys neither playback permission nor a URL.
        if series != SERIES || !matches!(ep.id.as_str(), FIRST | FOURTH) {
            return Err(Error::Unavailable);
        }
        Err(Error::Authorization)
    }
    async fn comments(&self, series: &str, episode: &str) -> Result<CommentPage, Error> {
        let items = match (series, episode) {
            (SERIES, FIRST) => Vec::new(),
            (SERIES, FOURTH) => vec![Comment {
                at: 1.5,
                text: "下一站见".into(),
            }],
            _ => return Err(Error::Unavailable),
        };
        Ok(CommentPage {
            items,
            truncated: false,
            partial: false,
        })
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Error> {
    // The same constructor is used by crates/desktop/src/sources.rs.
    let source = Service::with_source(Some(SampleCatalogue), true)?;
    let page = source.page(&Query::Detail(SERIES.into())).await?;
    let show = &page.items[0];
    assert_eq!(show.next_episode(0), None); // No automatic jump from 1 to 4.
    let index = show.episode_index(FOURTH).ok_or(Error::Unavailable)?;
    let ep = &show.episodes[index];
    assert_eq!(ep.number(index), 4);
    let notes = source.comments(&show.id, &ep.id).await?;
    assert_eq!(notes.items[0].at, 1.5);
    assert!(matches!(
        source.stream(&show.id, ep, 0).await,
        Err(Error::Authorization)
    ));
    println!("PASS in-process Rust source, 2/4 listed, no jump, timed comment, AUTH_REQUIRED");
    Ok(())
}
