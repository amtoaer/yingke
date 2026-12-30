//! App catalogue, series details and cast.
//! SPDX-License-Identifier: GPL-3.0-only
use reqwest::Method;
use serde_json::{Value, json};
use std::{collections::HashSet, time::Duration};
use yingke_core::{Episode, Media, Person, Show};

use super::{AppSource, CatalogCursor, gzip_json, nonempty, text};
use crate::service::{Feed, People};
use crate::sign::{
    SearchCursor, SignedRequest, now_ms, sign_playback_v5, signed_metadata, signed_search,
};
use crate::{Error, Page, Result};

const VIDEO_DETAIL_API: &str =
    "https://api5-normal-sinfonlineb.fqnovel.com/novel/player/video_detail/v1/";
const APP_DETAIL_UA: &str = "okhttp/4.12.0";

impl AppSource {
    pub(super) async fn page_search(&self, keyword: &str, page: u32) -> Result<Page> {
        if keyword.is_empty() || keyword.chars().count() > 80 || !(1..=50).contains(&page) {
            return Err(Error::Url);
        }
        let profile = self.profile("73932", "7.3.9.32").await?;
        let cursor = if page == 1 {
            None
        } else {
            self.inner
                .searches
                .lock()
                .await
                .get(&(keyword.to_string(), page))
                .cloned()
        };
        let signed = signed_search(
            keyword,
            page,
            cursor.as_ref(),
            &profile,
            &self.inner.process,
        );
        let payload = self.send(signed, Method::GET, 2 * 1024 * 1024).await?;
        let (items, next) = search_results(&payload, keyword)?;
        let more = next.is_some() && page < 50;
        if let Some(cursor) = next {
            self.inner
                .searches
                .lock()
                .await
                .insert((keyword.to_owned(), page + 1), cursor);
        }
        Ok(Page {
            items,
            source: Feed::Catalogue,
            more,
            ..Default::default()
        })
    }

    pub(super) async fn page_catalog(
        &self,
        category: &str,
        genre: &str,
        page: u32,
    ) -> Result<Page> {
        let (req_scene, select_genre) = match category {
            "real-drama" => ("default", "short_play"),
            "comic-drama" => ("comic_series", "comic_series"),
            "ai-drama" => ("ai_series", "ai_series"),
            _ => return Err(Error::Unsupported),
        };
        let key = (category.to_string(), genre.to_string(), page);
        let cursor = if page == 1 {
            CatalogCursor::default()
        } else {
            self.inner
                .catalogs
                .lock()
                .await
                .get(&key)
                .cloned()
                .ok_or_else(|| Error::App("App 分页游标已失效，请重新加载第 1 页".into()))?
        };
        let body = serde_json::to_vec(&json!({
            "filter_ids": "",
            "req_scene": req_scene,
            "offset": cursor.offset,
            "need_selector_panel": page == 1,
            "limit": 15,
            "select_items": {
                "genre": [select_genre],
                "sort": ["hot_score"],
                "category_dim_theme": if genre.is_empty() { Vec::<String>::new() } else { vec![genre.to_string()] },
                "category_dim_role": [], "category_dim_epoch": [], "gender": [], "online_time": [], "creation_status": []
            },
            "session_id": cursor.session_id,
            "req_type": if page == 1 { "default" } else { "only_content" },
            "client_req_type": 3
        }))
        .map_err(|_| Error::Shape)?;
        let profile = self.profile("73532", "7.3.5.32").await?;
        let signed = signed_metadata(
            "/reading/distribution/category/landpage/v/",
            &[],
            Some(&body),
            &profile,
            &self.inner.process,
        )
        .ok_or(Error::Shape)?;
        let payload = self.send(signed, Method::POST, 4 * 1024 * 1024).await?;
        let data = &payload["data"];
        let rows = data["video_data"].as_array().ok_or(Error::Shape)?;
        let content_types: &[i64] = if category == "real-drama" {
            &[1]
        } else {
            &[1004]
        };
        let items = cards(rows, content_types);
        if !rows.is_empty() && items.is_empty() {
            return Err(Error::Shape);
        }
        let mut genres = Vec::new();
        if let Some(selectors) = data["selector_rows"].as_array()
            && let Some(themes) = selectors.iter().find(|r| r["type"] == "category_dim_theme")
        {
            for item in themes["items"].as_array().into_iter().flatten() {
                let slug = text(&item["selector_item_id"]);
                let label = clean_title(&text(&item["show_name"]));
                if slug.starts_with("cate_")
                    && slug[5..].bytes().all(|b| b.is_ascii_digit())
                    && !label.is_empty()
                    && !genres.iter().any(|(s, _)| s == &slug)
                {
                    genres.push((slug, label));
                }
            }
        }
        let more = data["has_more"] == true;
        let next_offset = data["next_offset"].as_u64().unwrap_or(cursor.offset);
        let session_id = text(&data["session_id"]);
        if more {
            self.inner.catalogs.lock().await.insert(
                (category.to_string(), genre.to_string(), page + 1),
                CatalogCursor {
                    offset: next_offset,
                    session_id,
                },
            );
        }
        Ok(Page {
            items,
            genres,
            more: more && page < 50,
            source: Feed::Catalogue,
            ..Default::default()
        })
    }

    pub(super) async fn page_rank(&self, category: &str, page: u32) -> Result<Page> {
        let (selected, sub_selected) = match category {
            "hot-drama" => ("all", "ranklist_hot_play_sc"),
            "hot-real-drama" => ("human", "human_hot_play"),
            "hot-comic-drama" => ("comic_series_rank", "comic_series_hot_play"),
            "hot-ai-drama" => ("ai_playlet", "ai_playlet_hot_play"),
            _ => return Err(Error::Unsupported),
        };
        let key = (category.to_string(), String::new(), page);
        let cursor = if page == 1 {
            CatalogCursor::default()
        } else {
            self.inner
                .catalogs
                .lock()
                .await
                .get(&key)
                .cloned()
                .ok_or_else(|| Error::App("App 分页游标已失效，请重新加载第 1 页".into()))?
        };
        let values = vec![
            ("tab_type", "18".into()),
            ("client_req_type", "2".into()),
            ("client_template", "2".into()),
            ("background_selected_items", String::new()),
            ("category_id", "0".into()),
            ("limit", "20".into()),
            ("cell_sub_id", "0".into()),
            ("gender", "2".into()),
            ("cell_id", "7470092475068071998".into()),
            ("selected_items", selected.into()),
            ("sub_selected_items", sub_selected.into()),
            ("panel_selected_items", String::new()),
            ("offset", cursor.offset.to_string()),
            ("session_id", cursor.session_id.clone()),
            ("filter_ids", String::new()),
            ("unlimited_selector_change_type", "0".into()),
        ];
        let profile = self.profile("73532", "7.3.5.32").await?;
        let signed = signed_metadata(
            "/reading/bookapi/bookmall/cell/change/v",
            &values,
            None,
            &profile,
            &self.inner.process,
        )
        .ok_or(Error::Shape)?;
        let payload = self.send(signed, Method::GET, 4 * 1024 * 1024).await?;
        let view = &payload["data"]["cell_view"];
        let cell_data = view["cell_data"].as_array().ok_or(Error::Shape)?;
        let content_types: &[i64] = match category {
            "hot-drama" => &[1, 1004],
            "hot-real-drama" => &[1],
            _ => &[1004],
        };
        let items = rank_cards(cell_data, content_types);
        let more = payload["data"]["has_more"] == true || view["has_more"] == true;
        let next_offset = payload["data"]["next_offset"]
            .as_u64()
            .or_else(|| view["next_offset"].as_u64())
            .unwrap_or(cursor.offset);
        let session_id = nonempty(text(&payload["data"]["session_id"]))
            .or_else(|| nonempty(text(&view["session_id"])))
            .unwrap_or_default();
        if more {
            self.inner.catalogs.lock().await.insert(
                (category.to_string(), String::new(), page + 1),
                CatalogCursor {
                    offset: next_offset,
                    session_id,
                },
            );
        }
        Ok(Page {
            items,
            more: more && page < 50,
            source: Feed::Catalogue,
            ..Default::default()
        })
    }

    pub(super) async fn page_stars(&self, people: People, page: u32) -> Result<Page> {
        let key = (people.name().to_string(), page);
        let cursor = if page == 1 {
            CatalogCursor::default()
        } else {
            self.inner
                .stars
                .lock()
                .await
                .get(&key)
                .cloned()
                .ok_or_else(|| Error::App("App 分页游标已失效，请重新加载第 1 页".into()))?
        };
        let values = vec![
            ("tab_type", if page == 1 { "26" } else { "18" }.to_string()),
            ("client_req_type", "2".into()),
            ("client_template", "2".into()),
            ("cell_id", "7470092475068071998".into()),
            ("cell_sub_id", "0".into()),
            ("selected_items", "ranklist_celebrity".into()),
            ("sub_selected_items", "ranklist_series_actor".into()),
            ("category_id", "0".into()),
            ("gender", "2".into()),
            ("limit", "20".into()),
            ("offset", cursor.offset.to_string()),
            ("session_id", cursor.session_id.clone()),
            ("background_selected_items", String::new()),
            ("panel_selected_items", String::new()),
            ("filter_ids", String::new()),
            ("unlimited_selector_change_type", "0".into()),
        ];
        let profile = self.profile("73532", "7.3.5.32").await?;
        let signed = signed_metadata(
            "/reading/bookapi/bookmall/cell/change/v",
            &values,
            None,
            &profile,
            &self.inner.process,
        )
        .ok_or(Error::Shape)?;
        let payload = self.send(signed, Method::GET, 4 * 1024 * 1024).await?;
        let view = &payload["data"]["cell_view"];
        let cells = view["cell_data"].as_array().ok_or(Error::Shape)?;
        let mut actors = Vec::new();
        for (index, item) in cells
            .iter()
            .flat_map(|cell| cell["ugc_user_data"].as_array().into_iter().flatten())
            .enumerate()
        {
            let base = &item["user_info"]["base_info"];
            let name = clean_title(&text(&base["user_name"]));
            let id = nonempty(text(&base["actor_id_str"]))
                .or_else(|| nonempty(text(&item["user_info"]["user_id"])))
                .unwrap_or_default();
            if id.is_empty() || name.is_empty() {
                continue;
            }
            let intro = clean_title(&text(&item["intro"]));
            let gender = infer_gender(&intro);
            let keep = match people {
                People::All => true,
                People::Men => gender == "male",
                People::Women => gender == "female",
            };
            if !keep {
                continue;
            }
            let rank = (page - 1) * 20 + index as u32 + 1;
            let change = &item["rank_change_data"];
            let arrow = match change["rank_change_type"].as_i64() {
                Some(1) => format!(" ↑{}", change["ChangeNum"].as_i64().unwrap_or(0).max(0)),
                Some(2) => format!(" ↓{}", change["ChangeNum"].as_i64().unwrap_or(0).max(0)),
                _ => String::new(),
            };
            actors.push(Person {
                id,
                name,
                avatar: normalize_cover(&text(&base["user_avatar"])).unwrap_or_default(),
                role: format!("#{rank}{arrow}"),
            });
        }
        let more = payload["data"]["has_more"] == true;
        let next_offset = payload["data"]["next_offset"]
            .as_u64()
            .unwrap_or(cursor.offset);
        let session_id = text(&payload["data"]["session_id"]);
        if more {
            self.inner.stars.lock().await.insert(
                (people.name().to_string(), page + 1),
                CatalogCursor {
                    offset: next_offset,
                    session_id,
                },
            );
        }
        Ok(Page {
            actors,
            more: more && page < 50,
            source: Feed::Catalogue,
            ..Default::default()
        })
    }

    pub(super) async fn page_actor(&self, id: &str, page: u32) -> Result<Page> {
        if !crate::valid_id(id) || !(1..=100).contains(&page) {
            return Err(Error::Url);
        }
        let profile = self.profile("73532", "7.3.5.32").await?;
        let detail = self
            .send(
                signed_metadata(
                    "/reading/user/celebrity/homepage/v1/",
                    &[("encrypted_celebrity_id", id.to_string())],
                    None,
                    &profile,
                    &self.inner.process,
                )
                .ok_or(Error::Shape)?,
                Method::GET,
                2 * 1024 * 1024,
            )
            .await?;
        let info = &detail["data"]["celebrity_info"];
        if !info.is_object() {
            return Err(Error::Unavailable);
        }
        let offset = (page - 1) * 20;
        let works = self
            .send(
                signed_metadata(
                    "/reading/user/celebrity/works/v1/",
                    &[
                        ("encrypted_celebrity_ids", id.to_string()),
                        ("offset", offset.to_string()),
                        ("count", "20".into()),
                        ("req_scene", "0".into()),
                    ],
                    None,
                    &profile,
                    &self.inner.process,
                )
                .ok_or(Error::Shape)?,
                Method::GET,
                4 * 1024 * 1024,
            )
            .await?;
        let mut page_data = Page {
            source: Feed::Catalogue,
            actor: Some(Person {
                id: id.to_string(),
                name: clean_title(&text(&info["nickname"])),
                avatar: normalize_cover(&text(&info["avatar"])).unwrap_or_default(),
                role: clean_title(&text(&info["intro"])),
            }),
            ..Default::default()
        };
        for row in info["related_celebrities"].as_array().into_iter().flatten() {
            let related_id = text(&row["celebrity_id"]);
            let name = clean_title(&text(&row["nickname"]));
            if !related_id.is_empty() && !name.is_empty() && related_id != id {
                page_data.actors.push(Person {
                    id: related_id,
                    name,
                    avatar: normalize_cover(&text(&row["avatar"])).unwrap_or_default(),
                    role: clean_title(&text(&row["intro"])),
                });
            }
        }
        let actor_works = &works["data"]["works"][id];
        let rows = actor_works["video_list"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        for row in rows {
            let series_id = text(&row["series_id"]);
            let title = clean_title(&text(&row["title"]));
            if series_id.is_empty() || title.is_empty() {
                continue;
            }
            page_data.items.push(Show {
                id: series_id,
                title,
                cover: normalize_cover(&text(&row["cover"])).unwrap_or_default(),
                intro: clean_title(&text(&row["video_desc"])),
                total: row["episode_cnt"].as_u64().unwrap_or_default() as u32,
                ..Default::default()
            });
        }
        page_data.actor_total = actor_works["total_count"].as_u64().map(|n| n as u32);
        page_data.more =
            actor_works["has_more"] == true && page_data.items.len() >= 20 && page < 100;
        if page_data.actor_total.is_none() {
            page_data.actor_total = Some((offset + page_data.items.len() as u32).max(1));
        }
        Ok(page_data)
    }

    pub(super) async fn detail(&self, id: &str) -> Result<Page> {
        if !crate::valid_id(id) {
            return Err(Error::Url);
        }
        let device = self.device().await?;
        let compressed = gzip_json(&json!({
            "series_id": id,
            "biz_param": {
                "caller_scene": "single_col",
                "detail_page_version": 0,
                "from_video_id": "",
                "need_all_video_definition": false,
                "need_mp4_align": false,
                "source": 4,
                "video_id_type": 1
            }
        }))?;
        let values = vec![
            ("aid", "8662".into()),
            ("app_name", "novelread".into()),
            ("version_code", "74532".into()),
            ("version_name", "7.4.5.32".into()),
            ("update_version_code", "74532".into()),
            ("manifest_version_code", "74532".into()),
            ("os", "android".into()),
            ("ssmix", "a".into()),
            ("channel", "update_64".into()),
            ("device_platform", "android".into()),
            ("device_type", "25053RT47C".into()),
            ("device_brand", "Redmi".into()),
            ("os_version", "16".into()),
            ("os_api", "36".into()),
            ("ac", "wifi".into()),
            ("language", "zh".into()),
            ("host_abi", "arm64-v8a".into()),
            ("iid", device.iid),
            ("cdid", device.cdid),
            ("device_id", device.device_id),
        ];
        let signed = sign_playback_v5(
            VIDEO_DETAIL_API,
            &values,
            Some(&compressed),
            now_ms(),
            &self.inner.process,
        )
        .ok_or(Error::Shape)?;
        let mut headers = signed.headers;
        headers.push(("User-Agent".into(), APP_DETAIL_UA.into()));
        headers.push(("Accept".into(), "application/json".into()));
        headers.push(("Content-Encoding".into(), "gzip".into()));
        let request = SignedRequest {
            url: signed.url,
            headers,
            body: Some(compressed),
        };
        let response = match self
            .send(request.clone(), Method::POST, 8 * 1024 * 1024)
            .await
        {
            Ok(response) => response,
            Err(Error::Empty) => {
                tokio::time::sleep(Duration::from_millis(300)).await;
                self.send(request, Method::POST, 8 * 1024 * 1024).await?
            }
            Err(error) => return Err(error),
        };
        let business = response["Code"]
            .as_i64()
            .or_else(|| response["base_resp"]["StatusCode"].as_i64())
            .unwrap_or(0);
        if business != 0 {
            return Err(Error::App("App 详情接口拒绝请求".into()));
        }
        let video = &response["data"]["video_data"];
        if text(&video["series_id"]) != id {
            return Err(Error::Shape);
        }
        let rows = video["video_list"].as_array().ok_or(Error::Shape)?;
        if rows.is_empty() {
            return Err(Error::Shape);
        }
        let title = nonempty(text(&video["series_title"])).unwrap_or_else(|| "未命名短剧".into());
        let cover = normalize_cover(&text(&video["series_cover"]))
            .or_else(|| normalize_cover(&text(&video["cover_url"])))
            .or_else(|| {
                rows.first().and_then(|item| {
                    normalize_cover(&text(&item["cover_url"]))
                        .or_else(|| normalize_cover(&text(&item["series_cover"])))
                })
            })
            .unwrap_or_default();
        let mut episodes = Vec::new();
        let mut seen_ids = HashSet::new();
        let mut seen_numbers = HashSet::new();
        for (index, item) in rows.iter().enumerate() {
            let vid = text(&item["vid"]);
            if vid.len() > 30 || vid.is_empty() || !seen_ids.insert(vid.clone()) {
                return Err(Error::Shape);
            }
            if !item["series_id"].is_null() && text(&item["series_id"]) != id {
                return Err(Error::Shape);
            }
            let number = item["vid_index"]
                .as_u64()
                .filter(|n| *n > 0)
                .unwrap_or(index as u64 + 1) as u32;
            if !seen_numbers.insert(number) {
                return Err(Error::Shape);
            }
            let ep_title = text(&item["title"]);
            episodes.push(Episode {
                id: vid,
                title: if ep_title.is_empty() {
                    format!("第 {number} 集")
                } else {
                    ep_title
                },
                source: Media::Catalogue { number },
            });
        }
        episodes.sort_by_key(|e| e.number(0));
        if let Some(declared) = video["episode_cnt"].as_u64()
            && declared > episodes.len() as u64
        {
            return Err(Error::Shape);
        }
        let show = Show {
            id: id.to_string(),
            title,
            cover,
            intro: text(&video["series_intro"]).trim().to_string(),
            total: episodes.len() as u32,
            episodes,
            ..Default::default()
        };
        Ok(Page {
            items: vec![show],
            source: Feed::Catalogue,
            ..Default::default()
        })
    }
}

fn pick_text(value: &Value) -> Option<String> {
    nonempty(text(value))
}

fn clean_title(value: &str) -> String {
    let stripped = value
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'");
    stripped
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string()
}

fn normalize_cover(value: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    let url = reqwest::Url::parse(value).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str().unwrap_or_default();
    let trusted = ["fqnovelpic.com", "byteimg.com"]
        .iter()
        .any(|domain| host == *domain || host.ends_with(&format!(".{domain}")));
    if trusted && url.path().starts_with("/novel-pic/") {
        let base = url.path().split('~').next().unwrap_or(url.path());
        let lower = base.to_ascii_lowercase();
        let stripped = [".heic", ".jpeg", ".jpg", ".png", ".webp"]
            .iter()
            .find_map(|ext| {
                lower
                    .strip_suffix(ext)
                    .map(|_| &base[..base.len() - ext.len()])
            })
            .unwrap_or(base);
        return Some(format!(
            "https://p3-novel.byteimg.com{stripped}~tplv-shrink:640:0.image"
        ));
    }
    Some(value.to_string())
}

fn search_results(payload: &Value, keyword: &str) -> Result<(Vec<Show>, Option<SearchCursor>)> {
    let needle = keyword.to_lowercase();
    let tabs = payload["search_tabs"]
        .as_array()
        .or_else(|| payload["data"]["search_tabs"].as_array())
        .ok_or(Error::Shape)?;
    let tab = tabs
        .iter()
        .find(|t| t["tab_type"].as_i64() == Some(11))
        .or_else(|| tabs.iter().find(|t| t["tab_type"].as_i64() == Some(29)));
    let Some(tab) = tab else {
        return Err(Error::Shape);
    };
    let mut seen = HashSet::new();
    let mut items = Vec::new();
    let mut top_video_count = 0u32;
    let mut top_matched_count = 0u32;
    let mut trailing_unmatched = 0u32;
    for cell in tab["data"].as_array().into_iter().flatten() {
        let nested = cell["lynx_data"]
            .as_str()
            .and_then(|s| serde_json::from_str::<Value>(s).ok());
        let subcells = nested
            .as_ref()
            .and_then(|v| v["cell_data"].as_array())
            .or_else(|| cell["cell_data"].as_array());
        let candidates = std::iter::once((cell, false)).chain(
            subcells
                .into_iter()
                .flatten()
                .map(|subcell| (subcell, true)),
        );
        for (cell, nested) in candidates {
            let Some(video) = find_video(cell) else {
                continue;
            };
            let id = text(&video["series_id"]);
            let title = clean_title(
                &pick_text(&cell["search_high_light"]["title"]["text"])
                    .or_else(|| nonempty(text(&video["title"])))
                    .or_else(|| nonempty(text(&cell["cell_name"])))
                    .unwrap_or_default(),
            );
            if id.is_empty() || id.len() > 30 || title.is_empty() || !seen.insert(id.clone()) {
                continue;
            }
            let matched = matches_keyword(&needle, video, &title, cell);
            if !nested {
                top_video_count += 1;
                if matched {
                    top_matched_count += 1;
                    trailing_unmatched = 0;
                } else {
                    trailing_unmatched += 1;
                }
            }
            if !matched {
                continue;
            }
            items.push(Show {
                id,
                title,
                cover: normalize_cover(&text(&video["cover"])).unwrap_or_default(),
                intro: clean_title(
                    &nonempty(text(&video["series_intro"]))
                        .or_else(|| nonempty(text(&video["video_desc"])))
                        .or_else(|| nonempty(text(&cell["series_intro"])))
                        .unwrap_or_default(),
                ),
                total: video["episode_cnt"]
                    .as_u64()
                    .or_else(|| video["episode_count"].as_u64())
                    .unwrap_or_default() as u32,
                ..Default::default()
            });
        }
    }
    let reached_tail = items.is_empty()
        || trailing_unmatched >= 10
        || (trailing_unmatched >= 8 && top_matched_count * 4 <= top_video_count);
    let has_more = !reached_tail && tab["has_more"] == true;
    let next = has_more.then(|| SearchCursor {
        search_id: text(&tab["search_id"]),
        passback: text(&tab["passback"]),
        next_offset: tab["next_offset"].as_u64(),
    });
    Ok((items, next))
}

fn find_video(cell: &Value) -> Option<&Value> {
    let list = cell["video_data"].as_array()?;
    list.iter().find(|video| {
        let id = text(&video["series_id"]);
        !id.is_empty() && id.len() <= 30 && id.bytes().all(|b| b.is_ascii_digit())
    })
}

fn matches_keyword(needle: &str, video: &Value, title: &str, cell: &Value) -> bool {
    title.to_lowercase().contains(needle)
        || [
            &video["alias_name"],
            &video["series_intro"],
            &video["video_desc"],
            &video["tags"],
            &video["category_list"],
            &video["celebrities"],
            &cell["search_high_light"],
            &cell["series_intro"],
        ]
        .iter()
        .any(|v| text(v).to_lowercase().contains(needle))
        || video.to_string().to_lowercase().contains(needle)
        || cell.to_string().to_lowercase().contains(needle)
}

fn rank_cards(cells: &[Value], content_types: &[i64]) -> Vec<Show> {
    let rows = cells
        .iter()
        .flat_map(|cell| match &cell["video_data"] {
            Value::Array(items) => items.as_slice(),
            video @ Value::Object(_) => std::slice::from_ref(video),
            _ => &[],
        })
        .filter(|video| video["force_insert"] != true);
    cards(rows, content_types)
}

fn cards<'a>(rows: impl IntoIterator<Item = &'a Value>, content_types: &[i64]) -> Vec<Show> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for row in rows {
        let id = text(&row["series_id"]);
        let title = clean_title(&text(&row["title"])).trim().to_string();
        let title = if title.is_empty() {
            clean_title(
                &nonempty(text(&row["series_title"]))
                    .or_else(|| nonempty(text(&row["series_name"])))
                    .unwrap_or_default(),
            )
        } else {
            title
        };
        let content_type = row["content_type"].as_i64().unwrap_or_default();
        if id.is_empty()
            || id.len() > 30
            || title.is_empty()
            || !seen.insert(id.clone())
            || !content_types.contains(&content_type)
        {
            continue;
        }
        let mut tags = Vec::new();
        if let Some(list) = row["sub_title_list"].as_array() {
            for item in list.iter().take(4) {
                let tag = clean_title(&text(&item["content"]));
                if !tag.is_empty() && !tags.contains(&tag) {
                    tags.push(tag);
                }
            }
        }
        out.push(Show {
            id,
            title,
            cover: normalize_cover(&text(&row["cover"])).unwrap_or_default(),
            intro: clean_title(
                &nonempty(text(&row["video_desc"]))
                    .or_else(|| nonempty(text(&row["series_intro"])))
                    .unwrap_or_default(),
            ),
            total: row["episode_cnt"].as_u64().unwrap_or_default() as u32,
            tags,
            ..Default::default()
        });
    }
    out
}

fn infer_gender(intro: &str) -> &'static str {
    if intro.contains("女演员")
        || intro.contains("女艺人")
        || intro.contains("女歌手")
        || intro.contains("女模")
    {
        return "female";
    }
    if intro.contains("男演员")
        || intro.contains("男艺人")
        || intro.contains("男歌手")
        || intro.contains("男模")
    {
        return "male";
    }
    "all"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rank_cards_skip_unranked_inserts_before_deduplication() {
        let mut cells: Vec<_> = (1..=20)
            .map(|n| {
                json!({"video_data": [{
                    "series_id": n, "title": format!("第{n}名"), "content_type": 1
                }]})
            })
            .collect();
        cells.insert(
            9,
            json!({"video_data": {
                "series_id": 20, "title": "插入推荐", "content_type": 1,
                "force_insert": true, "disable_cover_rank_tag": true
            }}),
        );
        cells.insert(
            4,
            json!({"video_data": [{
                "series_id": 21, "title": "榜外推荐", "content_type": 1,
                "force_insert": true, "disable_cover_rank_tag": true
            }]}),
        );

        let items = rank_cards(&cells, &[1]);
        assert_eq!(items.len(), 20);
        assert_eq!(items[9].title, "第10名");
        assert_eq!(items[19].title, "第20名");
    }

    #[test]
    fn search_keeps_nested_matches_in_order_and_uses_the_selected_tabs_cursor() {
        let nested = json!({"cell_data": [
            {"video_data": [{"series_id": "11", "title": "abc 重复"}]},
            {"video_data": [{"series_id": "12", "title": "别名匹配", "alias_name": "Abc"}]},
            {"video_data": [{"series_id": "13", "title": "无关"}]}
        ]});
        let payload = json!({"data": {"search_tabs": [
            {"tab_type": 29, "data": []},
            {"tab_type": 11, "data": [{
                "video_data": [{"series_id": "11", "title": "abc"}],
                "lynx_data": nested.to_string()
            }], "has_more": true, "next_offset": 7}
        ]}});
        let (items, next) = search_results(&payload, "ABC").unwrap();
        assert_eq!(
            items
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            ["11", "12"]
        );
        assert_eq!(items[0].title, "abc");
        assert_eq!(next.unwrap().next_offset, Some(7));
        let (items, next) = search_results(&payload, "不存在").unwrap();
        assert!(items.is_empty());
        assert!(next.is_none());
    }
}
