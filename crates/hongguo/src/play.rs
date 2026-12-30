//! Resolve only explicitly published, free VideoObjects. Never derive a media
//! address from an episode ID or from the site's separate protected player.
use super::{Error, Provider, Result, SITE, array, count, net, public_player, router, text};
use reqwest::{Url, header};
use serde_json::Value;

/// Deliberately has no Serialize or Debug impl. The address lives for one open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Codec {
    #[default]
    H264,
    Hevc,
    ByteVc2,
}

pub struct Stream {
    pub url: String,
    pub width: u32,
    pub height: u32,
    pub seconds: f64,
    pub expires_at: Option<u64>,
    pub quality: u32,
    pub bytevc2_downgrade_from: Option<u32>,
    pub refreshed: bool,
    pub key: Option<[u8; 16]>,
    pub codec: Codec,
    pub user_agent: String,
    pub(crate) plan: Option<std::sync::Arc<crate::cenc::CencPlan>>,
    pub(crate) proxy: Option<crate::MediaProxy>,
}

impl Stream {
    pub fn protected(&self) -> bool {
        self.key.is_some()
    }
    pub fn bytevc2(&self) -> bool {
        self.codec == Codec::ByteVc2
    }
    pub fn take_proxy(&mut self) -> Option<crate::MediaProxy> {
        self.proxy.take()
    }
}

fn public_mp4(raw: &str, item: &str) -> Option<Url> {
    let url = Url::parse(raw).ok()?;
    if url.as_str() != raw
        || url.origin() != Url::parse(SITE).ok()?.origin()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !url.path().starts_with("/video/")
        || !url.path().ends_with(".mp4")
        || !url
            .path()
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-./".contains(&c))
        || !url.path_segments()?.any(|s| s == item)
    {
        return None;
    }
    Some(url)
}

fn public_offer(bytes: &[u8], series: &str, number: u32, path: &str) -> Result<Stream> {
    public_player(series, path).ok_or(Error::Url)?;
    let body = std::str::from_utf8(bytes).map_err(|_| Error::Shape)?;
    let data = router(bytes)?;
    let key = if path == format!("/player/{series}") {
        "player_(series_id)/page"
    } else {
        "player_(series_id)/(vid)/page"
    };
    let page = &data["loaderData"][key];
    let show = &page["seriesDetail"];
    if page["isSuccess"] != true
        || text(&page["series_id"]) != series
        || text(&show["series_id"]) != series
    {
        return Err(Error::Shape);
    }
    let offer = &page["publicVideoSeo"];
    if offer["available"] != true
        || count(&show["pay_type"]) != Some(0)
        || number == 0
        || count(&show["accessible_episode_cnt"]).is_none_or(|n| number > n)
        || text(&offer["seriesId"]) != series
    {
        return Err(Error::Official);
    }
    let item = offer["itemId"].as_str().ok_or(Error::Shape)?;
    let canonical = format!("/player/{series}/{item}");
    if public_player(series, &canonical).is_none()
        || page["vid"] != item
        || (number != 1 && path != canonical)
        || array(&show["vid_list"])
            .get((number - 1) as usize)
            .is_none_or(|s| s != item)
    {
        return Err(Error::Official);
    }
    for script in body.split("<script").skip(1) {
        let Some((attrs, rest)) = script.split_once('>') else {
            continue;
        };
        if !attrs.contains("type=\"application/ld+json\"") {
            continue;
        }
        let Some((json, _)) = rest.split_once("</script>") else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<Value>(json) else {
            continue;
        };
        let graph = array(&value["@graph"]);
        if value["isAccessibleForFree"] == false
            || graph.iter().any(|o| o["isAccessibleForFree"] == false)
        {
            return Err(Error::Official);
        }
        for obj in graph {
            if obj["@type"] != "VideoObject" || obj["url"] != format!("{SITE}{canonical}") {
                continue;
            }
            let Some(url) = obj["contentUrl"]
                .as_str()
                .and_then(|raw| public_mp4(raw, item))
            else {
                continue;
            };
            return Ok(Stream {
                url: url.into(),
                expires_at: None,
                quality: 0,
                bytevc2_downgrade_from: None,
                refreshed: false,
                width: count(&offer["width"]).unwrap_or_default(),
                height: count(&offer["height"]).unwrap_or_default(),
                seconds: offer["durationSeconds"].as_f64().unwrap_or_default(),
                key: None,
                codec: Codec::H264,
                user_agent: "Yingke/0.2 (Linux; video)".into(),
                plan: None,
                proxy: None,
            });
        }
    }
    Err(Error::Official)
}
impl Provider {
    /// Make one GET for a selected public episode, then a bounded, uncached
    /// range check. The subsequent playback is served directly to libmpv.
    pub async fn watch(&self, series: &str, number: u32, path: &str) -> Result<Stream> {
        let url =
            Url::parse(&public_player(series, path).ok_or(Error::Url)?).map_err(|_| Error::Url)?;
        let body = self.bytes(url, 4_000_000).await?;
        let stream = public_offer(&body, series, number, path)?;
        self.check_mp4(&stream.url).await?;
        Ok(stream)
    }
    pub(super) async fn check_mp4(&self, src: &str) -> Result<()> {
        const LIMIT: usize = 512 * 1024;
        let mut response = self
            .media
            .get(src)
            .header(header::RANGE, format!("bytes=0-{}", LIMIT - 1))
            .header(header::ACCEPT_ENCODING, "identity")
            .send()
            .await
            .map_err(net)?;
        let code = response.status().as_u16();
        if code != 206 && code != 200 {
            return Err(Error::Status(code));
        }
        if !response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|s| s.split(';').next() == Some("video/mp4"))
        {
            return Err(Error::Official);
        }
        let mut buf = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(net)? {
            buf.extend_from_slice(&chunk[..(LIMIT - buf.len()).min(chunk.len())]);
            if mp4_init(&buf)?.is_some() {
                return Ok(());
            }
            if buf.len() >= LIMIT {
                break;
            }
        }
        Err(Error::Official)
    }
}
/// ISO-BMFF with a complete fast-start moov. Fail closed on malformed, unknown
/// or fragmented initialization rather than handing arbitrary bytes to mpv.
fn mp4_init(buf: &[u8]) -> Result<Option<&[u8]>> {
    let mut at = 0;
    while at + 8 <= buf.len() {
        let size = u32::from_be_bytes(buf[at..at + 4].try_into().unwrap()) as usize;
        let tag = &buf[at + 4..at + 8];
        if size < 8 || (at == 0 && tag != b"ftyp") || matches!(tag, b"pssh" | b"mdat" | b"moof") {
            return Err(Error::Official);
        }
        if size > buf.len() - at {
            return Ok(None);
        }
        if tag == b"moov" {
            let init = &buf[at..at + size];
            if !init.windows(4).any(|tag| tag == b"vide")
                || init.windows(4).any(|v| {
                    matches!(
                        v,
                        b"encv" | b"enca" | b"pssh" | b"tenc" | b"cenc" | b"cbcs" | b"mvex"
                    )
                })
            {
                return Err(Error::Official);
            }
            return Ok(Some(init));
        }
        at += size
    }
    Ok(None)
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    const ID: &str = "9000000000000000001";
    const VID: &str = "vFixtureA";
    fn page() -> Value {
        json!({
            "isSuccess":true, "series_id":ID, "vid":VID,
            "seriesDetail":{"series_id":ID, "pay_type":0, "accessible_episode_cnt":1, "vid_list":[VID]},
            "publicVideoSeo":{"available":true,"seriesId":ID,"itemId":VID,"width":360,"height":640,"durationSeconds":34.5}
        })
    }
    fn object() -> Value {
        json!({"@type":"VideoObject","url":format!("{SITE}/player/{ID}/{VID}"),
               "contentUrl":format!("{SITE}/video/{VID}/sample.mp4"),"isAccessibleForFree":true})
    }
    fn resolve(page: Value, video: Value, n: u32) -> Result<Stream> {
        let loader = json!({"loaderData":{"player_(series_id)/page":page}});
        let ld = json!({"@graph":[video]});
        let html = format!(
            r#"<script>window._ROUTER_DATA = {loader};</script><script type="application/ld+json">{ld}</script>"#
        );
        public_offer(html.as_bytes(), ID, n, &format!("/player/{ID}"))
    }
    #[test]
    fn public_video_needs_a_matching_series_episode_and_free_offer() {
        let stream = resolve(page(), object(), 1).unwrap();
        assert_eq!(
            (stream.width, stream.height, stream.seconds),
            (360, 640, 34.5)
        );
        assert!(resolve(page(), object(), 2).is_err());
        let mut p = page();
        p["publicVideoSeo"]["available"] = json!(false);
        assert!(resolve(p, object(), 1).is_err());
        for (k, v) in [
            ("vid_list", json!(["vOther"])),
            ("pay_type", json!(1)),
            ("accessible_episode_cnt", json!(0)),
        ] {
            let mut p = page();
            p["seriesDetail"][k] = v;
            assert!(resolve(p, object(), 1).is_err());
        }
        for (k, v) in [
            ("isAccessibleForFree", json!(false)),
            ("contentUrl", json!(null)),
            ("url", json!(format!("{SITE}/player/{ID}/vOther"))),
            (
                "contentUrl",
                json!(format!("{SITE}/video/vOther/sample.mp4")),
            ),
            (
                "contentUrl",
                json!(format!("https://media.invalid/video/{VID}/sample.mp4")),
            ),
        ] {
            let mut obj = object();
            obj[k] = v;
            assert!(resolve(page(), obj, 1).is_err());
        }
    }
    fn atom(tag: &[u8], payload: &[u8]) -> Vec<u8> {
        [
            &((payload.len() + 8) as u32).to_be_bytes()[..],
            tag,
            payload,
        ]
        .concat()
    }
    #[test]
    fn fast_start_requires_complete_and_clear_video_init() {
        let start = atom(b"ftyp", b"mp42");
        let sample = [start.clone(), atom(b"moov", b"testvide")].concat();
        for i in 0..sample.len() {
            assert!(mp4_init(&sample[..i]).unwrap().is_none())
        }
        assert!(mp4_init(&sample).unwrap().is_some());
        for bad in [
            atom(b"moov", b"soun"),
            atom(b"moov", b"videencv"),
            atom(b"moov", b"videmvex"),
            atom(b"pssh", b""),
            atom(b"mdat", b""),
            atom(b"moof", b""),
        ] {
            assert!(mp4_init(&[start.clone(), bad].concat()).is_err());
        }
        assert!(mp4_init(&[0; 8]).is_err());
    }
}
