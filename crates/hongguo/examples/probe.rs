//! Read-only smoke test. Counts and feature flags only, never log playback addresses.
use yingke_hongguo::{Category, Chart, Provider, Query};
#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let p = Provider::new()?;
    let mut queries = vec![
        Query::Home,
        Query::Category(Category::Real, String::new(), 1),
        Query::Search("家里家外".into(), 1),
        Query::Detail("7481108346636864536".into()),
        Query::Actor("7410703442743678232".into(), 1),
        Query::Detail("7530119479875882009".into()),
    ];
    queries.extend(Chart::ALL.into_iter().map(|c| Query::Rank(c, 1)));
    for q in queries {
        let label = match &q {
            Query::Home => "home",
            Query::Detail(_) => "detail",
            Query::Actor(..) => "actor",
            Query::Stars(..) => "stars",
            Query::Rank(r, _) => r.slug(),
            Query::Search(_, _) => "search",
            Query::Category(..) => "category",
        };
        match p.fetch(&q).await {
            Ok(page) => {
                println!(
                    "{label} items={} banners={} genres={} more={}",
                    page.items.len(),
                    page.banners.len(),
                    page.genres.len(),
                    page.more
                );
                if q == Query::Home {
                    for (tag, url) in [
                        ("cover", page.items.first().map(|s| s.cover.as_str())),
                        ("banner", page.banners.first().map(|s| s.wide.as_str())),
                    ] {
                        if let Some(x) = url {
                            println!("{tag} bytes={:?}", p.image(x).await.map(|b| b.len()));
                        }
                    }
                }
                if let Query::Detail(id) = q {
                    let s = &page.items[0];
                    println!(
                        "  total={} listed={:?} public_links={} people={} group={} player={:?}",
                        s.total,
                        s.accessible,
                        s.episodes.len(),
                        s.people.len(),
                        s.group.is_some(),
                        p.availability(&id).await
                    );
                    if let Some(other) = yingke_hongguo::candidate(&page) {
                        let found = p.fetch(&Query::Detail(other.id.clone())).await;
                        let shared = found.as_ref().ok().is_some_and(|p| {
                            p.items[0].group.is_some() && s.group == p.items[0].group
                        });
                        println!("  related={} same_group={shared}", page.related.len());
                    }
                }
            }
            Err(e) => println!("{label} unavailable {e}"),
        }
    }
    Ok(())
}
