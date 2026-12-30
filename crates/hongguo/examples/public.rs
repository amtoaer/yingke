//! A non-persistent catalogue / media capability check. No URLs in output.
use yingke_core::Media;
use yingke_hongguo::{Provider, Query};
#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let p = Provider::new()?;
    let id = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "7481108346636864536".into());
    let show = p.fetch(&Query::Detail(id.clone())).await?.items.remove(0);
    println!(
        "title={} total={} website={}",
        show.title,
        show.total,
        show.episodes.len()
    );
    for ep in show.episodes.iter().take(5) {
        if let Media::Official(path) = &ep.source {
            let n = ep.id.rsplit(':').next().unwrap().parse()?;
            match p.watch(&id, n, path).await {
                Ok(s) => println!(
                    "episode={n} public_mp4={}x{} duration={:.2}",
                    s.width, s.height, s.seconds
                ),
                Err(e) => {
                    println!("episode={n} {e}");
                    if matches!(e, yingke_hongguo::Error::Status(401 | 403 | 429)) {
                        break;
                    }
                }
            }
        }
    }
    Ok(())
}
