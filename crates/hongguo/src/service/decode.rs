//! Validate cross-record identity at the boundary. No raw server payload is
//! retained by the UI, web cache or SQLite.
use super::{CommentPage, Feed, People, loopback};
use crate::{
    Error, Page, Result, Stream, array, count, person, pick, show, text, valid_id, valid_slug,
};
use reqwest::Url;
use serde_json::Value;
use std::collections::HashSet;
use yingke_core::{Comment, Episode, Media, Person, Show};

fn page() -> Page {
    Page {
        source: Feed::Catalogue,
        ..Page::default()
    }
}
fn rows<'a>(v: &'a Value, name: &str) -> Result<&'a [Value]> {
    let r = v[name].as_array().ok_or(Error::Shape)?;
    if r.len() > 20_000 {
        return Err(Error::Limit);
    }
    Ok(r)
}
fn matches_number(v: &Value, expected: u32) -> Result<()> {
    if !v.is_null() && count(v) != Some(expected) {
        return Err(Error::Shape);
    }
    Ok(())
}
fn unique_shows(data: &[Value]) -> Result<Vec<Show>> {
    let mut seen = HashSet::new();
    let mut shows = Vec::new();
    for item in data
        .iter()
        .filter_map(show)
        .filter(|x| seen.insert(x.id.clone()))
        .take(200)
    {
        shows.push(item)
    }
    if shows.is_empty() && !data.is_empty() {
        return Err(Error::Shape);
    }
    Ok(shows)
}
fn people(v: &Value) -> Vec<Person> {
    let mut seen = HashSet::new();
    array(v)
        .iter()
        .filter_map(person)
        .filter(|s| seen.insert(s.id.clone()))
        .take(100)
        .collect()
}
fn more(v: &Value) -> bool {
    v["hasMore"] == true || v["has_more"] == true
}
pub(super) fn list(v: &Value, n: u32) -> Result<Page> {
    matches_number(&v["page"], n)?;
    let mut p = page();
    p.items = unique_shows(rows(v, "results")?)?;
    p.more = more(v) && n < 50 && !p.items.is_empty();
    let mut seen = HashSet::new();
    for row in array(&v["genres"]).iter().take(100) {
        let slug = text(&row["slug"]);
        let label = text(&row["label"]);
        if !slug.is_empty() && valid_slug(&slug) && !label.is_empty() && seen.insert(slug.clone()) {
            p.genres.push((slug, label))
        }
    }
    if v["fallback"] == true {
        p.note = "总榜暂不可用，显示“热播”的搜索结果".into()
    }
    Ok(p)
}
pub(super) fn detail(v: &Value, id: &str) -> Result<Page> {
    let mut s = show(v).filter(|s| s.id == id).ok_or(Error::Shape)?;
    let declared = count(&v["total"]).unwrap_or(s.total);
    let mut ids = HashSet::new();
    let mut ordinals = HashSet::new();
    let mut eps = vec![];
    for entry in rows(v, "episodes")? {
        let episode = text(&entry["vid"]);
        let number = count(&entry["vid_index"])
            .filter(|&n| n > 0 && (declared == 0 || n <= declared))
            .ok_or(Error::Shape)?;
        if !valid_id(&episode) || (!entry["series_id"].is_null() && text(&entry["series_id"]) != id)
        {
            return Err(Error::Shape);
        }
        if !ids.insert(episode.clone()) || !ordinals.insert(number) {
            return Err(Error::Shape);
        }
        let title = text(&entry["title"]);
        eps.push(Episode {
            id: episode,
            title: if title.is_empty() {
                format!("第 {number} 集")
            } else {
                title
            },
            source: Media::Catalogue { number },
        })
    }
    eps.sort_unstable_by_key(|e| e.number(0));
    let last = eps.last().ok_or(Error::Unavailable)?.number(0);
    s.episodes = eps;
    s.total = declared.max(last);
    s.metric = pick(&v["social_info"], &["hot_text", "rating"]);
    // A returned row means it exists, never that it is playable.
    s.accessible = None;
    let mut p = page();
    p.items = vec![s];
    if let Some(extra) = v["related"].as_array() {
        p.related = unique_shows(extra).unwrap_or_default();
        p.related.retain(|x| x.id != id)
    }
    Ok(p)
}
pub(super) fn stars(v: &Value, n: u32, g: People) -> Result<Page> {
    matches_number(&v["page"], n)?;
    if v["gender"].as_str().is_some_and(|s| s != g.as_str()) {
        return Err(Error::Shape);
    }
    let data = rows(v, "actors")?;
    let mut p = page();
    let mut seen = HashSet::new();
    for item in data.iter().take(100) {
        let Some(mut who) = person(item).filter(|w| seen.insert(w.id.clone())) else {
            continue;
        };
        let rank = count(&item["rank"]).filter(|r| *r != 0);
        let score = text(&item["score"]);
        let delta = count(&item["rank_change"]["num"]).unwrap_or_default();
        let change = match (count(&item["rank_change"]["type"]), delta) {
            (Some(1), d) if d > 0 => format!("↑{d}"),
            (Some(2), d) if d > 0 => format!("↓{d}"),
            _ => String::new(),
        };
        let metric = [
            rank.map(|r| format!("#{r}")).unwrap_or_default(),
            score,
            change,
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
        if !metric.is_empty() {
            who.role = metric
        }
        p.actors.push(who)
    }
    if p.actors.is_empty() && !data.is_empty() {
        return Err(Error::Shape);
    }
    p.more = more(v) && n < 50 && !p.actors.is_empty();
    let date = text(&v["rank_date"]);
    if !date.is_empty() {
        p.note = format!("统计日期  {date}")
    }
    Ok(p)
}
pub(super) fn person_page(id: &str, who: &Value, works: &Value, offset: u32) -> Result<Page> {
    let actor = person(&who["actor"])
        .filter(|a| a.id == id)
        .ok_or(Error::Shape)?;
    if text(&works["actor_id"]) != id {
        return Err(Error::Shape);
    }
    matches_number(&works["offset"], offset)?;
    let mut p = page();
    p.actor = Some(actor);
    p.actors = people(&who["actor"]["related_celebrities"]);
    p.actors.retain(|a| a.id != id);
    p.actor_total = count(&works["total_count"]);
    p.items = unique_shows(rows(works, "works")?)?;
    p.more = more(works) && !p.items.is_empty() && offset < 1980;
    Ok(p)
}
pub(super) fn comments(series: &str, ep: &str, v: &Value) -> Result<CommentPage> {
    if text(&v["series_id"]) != series || text(&v["episode_id"]) != ep {
        return Err(Error::Shape);
    }
    let mut seen = HashSet::new();
    let mut items = Vec::new();
    for raw in rows(v, "items")? {
        let Some(at) = raw["time"].as_f64().filter(|n| (0.0..=86400.0).contains(n)) else {
            continue;
        };
        let Some(t) = raw["text"].as_str().map(str::trim) else {
            continue;
        };
        if t.is_empty()
            || t.chars().count() > 100
            || t.chars().any(char::is_control)
            || !seen.insert(((at * 1000.).round() as u64, t))
        {
            continue;
        }
        items.push(Comment { at, text: t.into() });
    }
    items.sort_by(|x, y| x.at.total_cmp(&y.at));
    let truncated = items.len() > 4000 || v["truncated"] == true;
    items.truncate(4000);
    let partial = v["partial"] == true;
    if partial && items.is_empty() {
        return Err(Error::Network);
    }
    Ok(CommentPage {
        items,
        partial,
        truncated,
    })
}
fn available(record: &Value) -> bool {
    ["available", "playable"]
        .iter()
        .all(|key| record.get(*key).is_none_or(|x| x == true))
}
fn positive_clear(v: &Value) -> bool {
    let Some(obj) = v.as_object() else {
        return false;
    };
    // Fail closed for protection or an unknown grant. Grant metadata is never
    // treated as a request to process encrypted bytes.
    if obj.iter().any(|(k, x)| {
        let name = k.to_ascii_lowercase();
        (name.contains("key")
            || name.contains("protect")
            || name.contains("drm")
            || name.contains("encrypt"))
            && !x.is_null()
            && x != false
            && x != ""
    }) {
        return false;
    }
    v["encrypted"] == false || v["protected"] == false
}
fn allowed_media(base: &Url, url: &Url) -> bool {
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || !url.path().ends_with(".mp4")
    {
        return false;
    }
    if url.origin() == base.origin() {
        return true;
    }
    if base.scheme() == "http" && loopback(base) && loopback(url) && base.host() == url.host() {
        return true;
    }
    if url.port().is_some() || loopback(url) {
        return false;
    }
    // Image CDNs are not movie sources.
    url.origin() == Url::parse(crate::SITE).expect("constant site URL").origin()
}
fn quality(v: &Value) -> u32 {
    text(&v["quality"])
        .trim_end_matches(['p', 'P'])
        .parse::<u32>()
        .ok()
        .filter(|n| *n <= 4320)
        .unwrap_or_default()
}
pub(super) fn stream(
    base: &Url,
    series: &str,
    ep: &str,
    v: &Value,
    request: u32,
) -> Result<Stream> {
    if text(&v["vid"]) != ep || (!v["series_id"].is_null() && text(&v["series_id"]) != series) {
        return Err(Error::Shape);
    }
    if !available(v) {
        return Err(Error::Unavailable);
    }
    if !positive_clear(v) {
        return Err(Error::Protected);
    }
    let rows = std::iter::once(v).chain(array(&v["variants"]).iter().take(20));
    let mut choices = Vec::new();
    for x in rows {
        if !positive_clear(x)
            || !available(x)
            || (!x["vid"].is_null() && text(&x["vid"]) != ep)
            || (!x["series_id"].is_null() && text(&x["series_id"]) != series)
        {
            continue;
        }
        let Some(url) = x["url"]
            .as_str()
            .and_then(|s| Url::parse(s).ok())
            .filter(|u| allowed_media(base, u))
        else {
            continue;
        };
        let q = quality(x);
        let expires = if x["expires_at"].is_null() {
            &v["expires_at"]
        } else {
            &x["expires_at"]
        };
        let expires_at = if expires.is_null() {
            None
        } else {
            Some(
                text(expires)
                    .parse::<u64>()
                    .ok()
                    .filter(|n| *n < 100_000_000_000)
                    .ok_or(Error::Shape)?,
            )
        };
        choices.push(Stream {
            url: url.into(),
            width: count(&x["width"]).unwrap_or_default(),
            height: count(&x["height"]).unwrap_or_default(),
            seconds: x["duration"]
                .as_f64()
                .filter(|n| *n > 0.)
                .unwrap_or_default(),
            quality: q,
            expires_at,
            refreshed: false,
            key: None,
            codec: crate::Codec::H264,
            user_agent: "Yingke/0.2 (Linux; video)".into(),
            plan: None,
            proxy: None,
        });
        if request == 0 {
            break;
        }
    }
    choices
        .into_iter()
        .min_by_key(|s| (s.quality > request, s.quality.abs_diff(request)))
        .ok_or(Error::Url)
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const ID: &str = "9000000000000000001";
    const EP: &str = "9000000000000000105";
    const ACTOR: &str = "9000000000000000301";
    fn series() -> Value {
        json!({"series_id": ID, "series_title":"列车", "total": 6,
            "celebrities":[{"actor_id":ACTOR,"name":"车长"}],
            "episodes":[{"vid":EP, "vid_index":4},{"vid":"9000000000000000102","vid_index":1}]})
    }
    fn base() -> Url {
        Url::parse("https://media.example/library/").unwrap()
    }
    fn offer() -> Value {
        json!({"series_id":ID,"vid":EP,"url":"https://media.example/file.mp4?temporary=1",
               "encrypted":false, "expires_at":1900000000, "quality":"720p"})
    }
    #[test]
    fn sorted_but_never_renumbered() {
        let p = detail(&series(), ID).unwrap();
        let item = &p.items[0];
        assert_eq!(p.source, Feed::Catalogue);
        assert_eq!(item.episode_number(4), Some(1));
        assert_eq!(item.episodes[1].id, EP);
        assert_eq!(item.people[0].id, ACTOR);
        assert_eq!(item.next_episode(0), None);
        assert_eq!(item.episode_number(2), None);
        assert_eq!(item.accessible, None);
        assert_eq!(item.total, 6);
        assert!(item.has_catalogue());
        assert_eq!(
            yingke_core::Progress {
                episode_id: item.progress_id(1).unwrap().into_owned(),
                index: 3,
                position: 17.5,
                ..Default::default()
            }
            .resume(item),
            (1, 17.5)
        );
    }
    #[test]
    fn no_cross_series_or_duplicate_episodes() {
        assert!(matches!(detail(&series(), EP), Err(Error::Shape)));
        for (k, x) in [
            ("series_id", json!(EP)),
            ("vid_index", json!(4)),
            ("vid_index", json!(0)),
            ("vid", json!(EP)),
            ("vid", json!("junk")),
            ("vid_index", json!(7)),
        ] {
            let mut s = series();
            s["episodes"][1][k] = x;
            assert!(matches!(detail(&s, ID), Err(Error::Shape)));
        }
        let mut s = series();
        s["episodes"] = json!([]);
        assert!(matches!(detail(&s, ID), Err(Error::Unavailable)));
    }
    #[test]
    fn empty_and_damaged_results_differ() {
        let mut v = json!({"results":[], "page":1, "hasMore":true});
        let page = list(&v, 1).unwrap();
        assert!(page.items.is_empty() && !page.more);
        v["results"] = json!([{}]);
        assert!(matches!(list(&v, 1), Err(Error::Shape)));
        v["results"] = json!([series(), series()]);
        v["genres"] = json!([{"slug":"travel","label":"旅行"},{"slug":"../../","label":"invalid"}]);
        let p = list(&v, 1).unwrap();
        assert_eq!(p.items.len(), 1);
        assert_eq!(p.genres.len(), 1);
        assert!(p.more && p.items[0].episodes.is_empty());
        assert!(matches!(list(&v, 2), Err(Error::Shape)));
    }
    #[test]
    fn actor_rank_and_works_are_bound_to_request() {
        let actor =
            json!({"actor_id": ACTOR,"name":"林夏","rank":2,"rank_change":{"type":1,"num":3}});
        let r = json!({"actors":[actor],"gender":"female","page":1});
        assert!(matches!(stars(&r, 1, People::Men), Err(Error::Shape)));
        assert_eq!(stars(&r, 1, People::Women).unwrap().actors[0].role, "#2 ↑3");
        let who = json!({"actor":actor});
        let works = json!({"works":[series()],"actor_id":ACTOR,"offset":20,"total_count":21});
        assert!(matches!(
            person_page(ACTOR, &who, &works, 0),
            Err(Error::Shape)
        ));
        assert!(matches!(
            person_page(ID, &who, &works, 20),
            Err(Error::Shape)
        ));
        let p = person_page(ACTOR, &who, &works, 20).unwrap();
        assert_eq!(p.actor_total, Some(21));
        assert_eq!(p.items[0].id, ID);
    }
    #[test]
    fn comments_follow_media_time_and_identity() {
        let mut v = json!({"series_id":ID,"episode_id":EP,"partial":true,"items":[
            {"time":2.75,"text":"  天黑了 "},{"time":1,"text":"傍晚"},{"time":1,"text":"傍晚"},
            {"time":-2,"text":"test"},{"time":2,"text":"\n"},{"time":3,"text":"bad\ntext"}]});
        let p = comments(ID, EP, &v).unwrap();
        assert!(p.partial && !p.truncated);
        assert_eq!(p.items.len(), 2);
        assert_eq!(p.items[0].text, "傍晚");
        assert_eq!(p.items[1].text, "天黑了");
        assert_eq!(p.items[1].at, 2.75);
        assert!(matches!(comments(ID, ID, &v), Err(Error::Shape)));
        v["items"] = json!([]);
        assert!(matches!(comments(ID, EP, &v), Err(Error::Network)));
    }
    #[test]
    fn stream_must_be_explicitly_clear_and_authorized() {
        assert!(stream(&base(), ID, EP, &offer(), 0).is_ok());
        for (k, x) in [
            ("encrypted", json!(null)),
            ("encrypted", json!("false")),
            ("protected", json!(true)),
            ("drm", json!({"active":true})),
            ("available", json!(false)),
            ("playable", json!("false")),
            ("vid", json!(ID)),
            ("series_id", json!(EP)),
            ("expires_at", json!(1900000000000_i64)),
        ] {
            let mut record = offer();
            record[k] = x;
            assert!(stream(&base(), ID, EP, &record, 0).is_err(), "{k}");
        }
    }
    #[test]
    fn only_direct_authorized_media_origins() {
        for url in [
            "http://media.example/x.mp4",
            "file:///tmp/a.mp4",
            "https://media.example/x.m3u8",
            "https://media.example@evil.example/a.mp4",
            "https://user@media.example/a.mp4",
            "https://media.example:444/a.mp4",
            "https://byteimg.com/picture.mp4",
            "https://media.example/a.mp4#123",
            "https://127.0.0.1/a.mp4",
        ] {
            let mut record = offer();
            record["url"] = json!(url);
            assert!(matches!(
                stream(&base(), ID, EP, &record, 0),
                Err(Error::Url)
            ));
        }
    }
    #[test]
    fn quality_uses_only_matching_clear_variants() {
        let mut r = offer();
        r["variants"] = json!([
            {"url":"https://media.example/a.mp4","quality":"1080p","encrypted":true},
            {"url":"https://media.example/b.mp4","quality":"1080p","encrypted":false,"vid":ID},
            {"url":"https://media.example/c.mp4","quality":"480p","protected":false}
        ]);
        for (want, actual) in [(0, 720), (1080, 720), (540, 480), (480, 480), (360, 480)] {
            assert_eq!(stream(&base(), ID, EP, &r, want).unwrap().quality, actual);
        }
    }
}
